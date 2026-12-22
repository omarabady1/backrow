import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  MAX_RELEASE_LENGTH,
  MAX_SUBTITLE_CHARS,
  activeCues,
  lineDirection,
  parseSubtitles,
  parseReleaseName,
  releaseLabel,
  type Cue,
  type SharedSubtitle,
  type SubtitlePick,
  type SubtitleLanguage,
  type SubtitleResult,
  type SubtitleStream,
  type TitleRef,
} from "@backrow/shared";
import { backrow } from "./desktop";
import type { Player } from "./player";
import type { MovieSubtitles, SubtitleBackground, SubtitleChoice, SubtitlePosition, SubtitleSize, SubtitleStyle } from "./prefs";
import { SUBTITLE_BACKGROUNDS, SUBTITLE_POSITIONS, SUBTITLE_SIZES } from "./prefs";
import { Icon } from "./ui";

/** Ask again for a track inside the file this often while the file is still downloading. */
const GROWING_POLL_MS = 10_000;

/** The playing movie, as far as subtitles care. */
export interface SubtitleTarget {
  /** Names the file, for remembering choices. */
  key: string;
  fileName: string;
  /** For a torrent: lets the app read tracks inside it and match it by fingerprint. */
  file: { infoHash: string; fileIndex: number } | null;
  /** The movie or episode, when it was picked while browsing; otherwise the file's name has to tell. */
  about: TitleRef | null;
  /** Tracks inside the file (empty until FFmpeg has read it, or when it can't). */
  embedded: SubtitleStream[];
}

export type TrackState =
  | { status: "off" }
  | { status: "loading" }
  /** Read so far; a track inside a file that's still downloading keeps growing. */
  | { status: "ready"; cues: Cue[]; growing: boolean }
  | { status: "error"; error: string };

export function choiceKey(choice: SubtitleChoice): string {
  return choice.kind === "off" ? "off" : choice.kind === "file" ? `file:${choice.stream}` : `online:${choice.id}`;
}

/** The host's choice, as the room passes it on. */
export function pickFor(choice: SubtitleChoice): SubtitlePick {
  return choice.kind === "online" ? { kind: "shared", id: choice.id } : choice;
}

/** The host's pick as this app's choice; null while the picked file isn't shared in the room yet. */
export function choiceFor(pick: SubtitlePick, shared: SharedSubtitle[]): SubtitleChoice | null {
  if (pick.kind !== "shared") return pick;
  const s = shared.find((x) => x.id === pick.id);
  return s ? { kind: "online", id: s.id, language: s.language, release: s.release } : null;
}

/** Subtitle files a person may add: what the player can read, at a size subtitles come in. */
const ADDABLE = /\.(srt|vtt)$/i;
const MAX_ADDED_FILE_BYTES = 2 * 1024 * 1024;

/** Checks a file someone added before the app reads it. */
export function checkSubtitleFile(file: File): void {
  if (!ADDABLE.test(file.name)) throw new Error("Pick an .srt or .vtt subtitle file");
  if (file.size > MAX_ADDED_FILE_BYTES) throw new Error("That file is too big to be subtitles");
}

/** The subtitle files shared in the room, so a file is downloaded once for everyone. */
export interface SubtitleRoom {
  shared: SharedSubtitle[];
  fetch(id: string): Promise<string | null>;
  share(subtitle: Omit<SharedSubtitle, "sharedBy">, text: string): void;
}

export function message(error: unknown): string {
  return error instanceof Error ? error.message.replace(/^Error invoking remote method '[^']+': (Error: )?/, "") : String(error);
}

/**
 * The cues of the chosen subtitles. An online pick comes from the room when someone there has
 * already downloaded it; otherwise this PC downloads it and shares it with the room.
 */
export function useSubtitleTrack(target: SubtitleTarget | null, choice: SubtitleChoice, room: SubtitleRoom): TrackState {
  const key = target ? `${target.key}|${choiceKey(choice)}` : "none";
  const [state, setState] = useState<{ key: string; track: TrackState }>({ key: "", track: { status: "off" } });
  const file = target?.file ?? null;
  const infoHash = file?.infoHash ?? null;
  const fileIndex = file?.fileIndex ?? null;
  const stream = choice.kind === "file" ? choice.stream : null;
  const online = choice.kind === "online" ? choice : null;
  const onlineId = online?.id ?? null;
  const language = online?.language ?? null;
  const release = online?.release ?? null;
  // The shared list changes as people pick subtitles; that alone shouldn't reload this one.
  const roomRef = useRef(room);
  useEffect(() => {
    roomRef.current = room;
  });

  useEffect(() => {
    if (!backrow || (stream === null && onlineId === null)) return;
    const api = backrow;
    let cancelled = false;
    let timer: number | undefined;
    const set = (track: TrackState) => !cancelled && setState({ key, track });

    if (onlineId !== null && language !== null && release !== null) {
      void (async () => {
        const inRoom = () => roomRef.current.shared.some((s) => s.id === onlineId);
        const fromRoom = inRoom() ? await roomRef.current.fetch(onlineId) : null;
        const text = fromRoom ?? (await api.downloadSubtitle(onlineId));
        set({ status: "ready", cues: parseSubtitles(text), growing: false });
        if (!inRoom() && text.length <= MAX_SUBTITLE_CHARS) {
          roomRef.current.share({ id: onlineId, language, release: release.slice(0, MAX_RELEASE_LENGTH) }, text);
        }
      })().catch((error: unknown) => set({ status: "error", error: message(error) }));
    } else if (infoHash !== null && fileIndex !== null && stream !== null) {
      const poll = () =>
        api.embeddedSubtitle(infoHash, fileIndex, stream).then(
          ({ text, complete }) => {
            set({ status: "ready", cues: parseSubtitles(text), growing: !complete });
            if (!complete && !cancelled) timer = window.setTimeout(poll, GROWING_POLL_MS);
          },
          (error: unknown) => set({ status: "error", error: message(error) }),
        );
      void poll();
    }
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [key, infoHash, fileIndex, stream, onlineId, language, release]);

  if (choice.kind === "off" || !target) return { status: "off" };
  if (!backrow) return { status: "error", error: "Subtitles work in the BackRow app." };
  if (choice.kind === "file" && !target.file) return { status: "off" };
  return state.key === key ? state.track : { status: "loading" };
}

export type SearchState =
  | { status: "idle" }
  | { status: "searching" }
  | { status: "done"; results: SubtitleResult[] }
  | { status: "error"; error: string };

/** Online results for the playing movie; searches once per movie, the first time it's wanted. */
export function useSubtitleSearch(target: SubtitleTarget | null, wanted: boolean): SearchState {
  const [state, setState] = useState<{ key: string; search: SearchState }>({ key: "", search: { status: "idle" } });
  const key = target?.key ?? "";
  const fileName = target?.fileName ?? "";
  const infoHash = target?.file?.infoHash ?? null;
  const fileIndex = target?.file?.fileIndex ?? null;
  const type = target?.about?.type ?? null;
  const id = target?.about?.id ?? null;
  // A search that failed runs again the next time the menu opens.
  const settled = state.key === key && (state.search.status === "searching" || state.search.status === "done");
  const inFlight = useRef<string | null>(null);
  const failed = useRef<string | null>(null);

  useEffect(() => {
    if (!wanted) {
      failed.current = null;
      return;
    }
    if (!key || settled || inFlight.current === key || failed.current === key || !backrow) return;
    inFlight.current = key;
    // Answers are labelled with their movie, so one that arrives after the movie changed is ignored.
    const set = (search: SearchState) => setState({ key, search });
    void Promise.resolve().then(() => set({ status: "searching" }));
    const file = infoHash !== null && fileIndex !== null ? { infoHash, fileIndex } : null;
    backrow
      .searchSubtitles(fileName, file, type !== null && id !== null ? { type, id } : null)
      .then(
        (results) => set({ status: "done", results }),
        (error: unknown) => {
          failed.current = key;
          set({ status: "error", error: message(error) });
        },
      )
      .finally(() => {
        if (inFlight.current === key) inFlight.current = null;
      });
  }, [wanted, key, settled, fileName, infoHash, fileIndex, type, id]);

  if (!backrow) return { status: "error", error: "Subtitle search works in the BackRow app." };
  return state.key === key ? state.search : { status: "idle" };
}

/** Draws the current line over the picture, following the video's own clock. */
export function SubtitleLayer({
  player,
  track,
  offsetSec,
  look,
  fileClock,
}: {
  player: Player;
  track: TrackState;
  offsetSec: number;
  look: SubtitleStyle;
  /** The track was read out of this copy's own file, so it follows the file's clock, not the room's. */
  fileClock: boolean;
}) {
  const cues = track.status === "ready" ? track.cues : null;
  const [showing, setShowing] = useState<Cue[]>([]);
  // The picture's height over its width, so lines can sit on the picture rather than in its black bars.
  const [aspect, setAspect] = useState<number | null>(null);

  useEffect(() => {
    if (!cues) return;
    let frame = 0;
    let last: Cue[] = [];
    let lastAspect: number | null = null;
    const tick = () => {
      const now = activeCues(cues, (fileClock ? player.fileTime : player.time) - offsetSec);
      if (now.length !== last.length || now.some((c, i) => c !== last[i])) {
        last = now;
        setShowing(now);
      }
      const video = player.video;
      const ratio = video?.videoWidth ? video.videoHeight / video.videoWidth : null;
      if (ratio !== lastAspect) {
        lastAspect = ratio;
        setAspect(ratio);
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [cues, player, offsetSec, fileClock]);

  if (!cues || showing.length === 0) return null;
  const lines = (cues: Cue[]) =>
    cues.flatMap((cue, c) =>
      cue.lines.map((runs, l) => (
        <p key={`${c}-${l}`} dir={lineDirection(runs.map((r) => r.text).join(""))}>
          <span>{runs.map((run, r) => (run.italic ? <i key={r}>{run.text}</i> : <span key={r}>{run.text}</span>))}</span>
        </p>
      )),
    );
  const top = showing.filter((c) => c.top);
  const bottom = showing.filter((c) => !c.top);
  const classes = `subtitle subtitle-${look.size} subtitle-bg-${look.background}`;
  return (
    <>
      {top.length > 0 && <div className={`${classes} subtitle-top`}>{lines(top)}</div>}
      {bottom.length > 0 && (
        <div className={`${classes} subtitle-at-${look.position}`} style={aspect ? ({ "--aspect": aspect } as CSSProperties) : undefined}>
          {lines(bottom)}
        </div>
      )}
    </>
  );
}

type Tab = "file" | SubtitleLanguage;

const LANGUAGE_NAMES = new Intl.DisplayNames(["en"], { type: "language" });

function languageName(code: string | null): string | null {
  if (!code) return null;
  try {
    const name = LANGUAGE_NAMES.of(code);
    return name && name !== code ? name : code;
  } catch {
    return code;
  }
}

/** "English SDH", "Arabic · Forced", "Track 4" */
export function streamLabel(stream: SubtitleStream): { name: string; meta: string } {
  const language = languageName(stream.language);
  const name = stream.title ?? language ?? `Track ${stream.index}`;
  const meta = [
    stream.title && language && !stream.title.toLowerCase().includes(language.toLowerCase()) ? language : null,
    stream.isForced ? "Forced" : null,
    stream.isDefault ? "Default" : null,
    stream.isText ? null : "Picture subtitles, can't be shown",
  ].filter(Boolean);
  return { name, meta: meta.join(" · ") };
}

/** What's on, in a few words, for the menu's heading and the shortcut hints. */
export function choiceLabel(choice: SubtitleChoice, embedded: SubtitleStream[]): string {
  if (choice.kind === "off") return "Off";
  if (choice.kind === "online") return `${choice.language === "ar" ? "Arabic" : "English"} · ${choice.release}`;
  const stream = embedded.find((s) => s.index === choice.stream);
  return stream ? streamLabel(stream).name : `Track ${choice.stream}`;
}

function compactCount(n: number): string {
  return new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(n);
}

/** Each press of the timing buttons (or [ and ]) moves subtitles this far. */
export const OFFSET_STEP_SEC = 0.05;

export function formatOffset(sec: number): string {
  if (Math.abs(sec) < 0.005) return "On time";
  return `${Math.abs(sec).toFixed(2)} s ${sec > 0 ? "later" : "earlier"}`;
}

const SIZE_LABELS: Record<SubtitleSize, { short: string; name: string }> = {
  small: { short: "S", name: "Small" },
  medium: { short: "M", name: "Medium" },
  large: { short: "L", name: "Large" },
};
const POSITION_LABELS: Record<SubtitlePosition, string> = { bottom: "Bottom", picture: "On picture", high: "Higher" };
const BACKGROUND_LABELS: Record<SubtitleBackground, string> = { none: "Outline", box: "Box" };

/** One row of subtitle look choices: a label and a few buttons. */
function LookChoice<T extends string>({
  id,
  label,
  options,
  value,
  name,
  onPick,
}: {
  id: string;
  label: string;
  options: T[];
  value: T;
  name: (option: T) => ReactNode;
  onPick: (option: T) => void;
}) {
  return (
    <div className="subs-setting">
      <span id={id}>{label}</span>
      <div className="segmented small" role="radiogroup" aria-labelledby={id}>
        {options.map((o) => (
          <button key={o} role="radio" aria-checked={value === o} onClick={() => onPick(o)}>
            {name(o)}
          </button>
        ))}
      </div>
    </div>
  );
}

/** Size, position and background of this person's subtitles: in the subtitle menu and in settings. */
export function SubtitleLookFields({ look, onLook }: { look: SubtitleStyle; onLook: (look: SubtitleStyle) => void }) {
  return (
    <>
      <LookChoice
        id="subs-size"
        label="Size"
        options={SUBTITLE_SIZES}
        value={look.size}
        name={(s) => (
          <>
            {SIZE_LABELS[s].short}
            <span className="sr-only">{SIZE_LABELS[s].name}</span>
          </>
        )}
        onPick={(size) => onLook({ ...look, size })}
      />
      <LookChoice
        id="subs-position"
        label="Position"
        options={SUBTITLE_POSITIONS}
        value={look.position}
        name={(p) => POSITION_LABELS[p]}
        onPick={(position) => onLook({ ...look, position })}
      />
      <LookChoice
        id="subs-background"
        label="Background"
        options={SUBTITLE_BACKGROUNDS}
        value={look.background}
        name={(b) => BACKGROUND_LABELS[b]}
        onPick={(background) => onLook({ ...look, background })}
      />
    </>
  );
}

/** The subtitle menu: tracks inside the file, Arabic and English from OpenSubtitles, timing and look. */
export function SubtitleMenu({
  target,
  subs,
  track,
  search,
  shared,
  look,
  onChoose,
  onOffset,
  onLook,
  onAddFile,
  onClose,
}: {
  target: SubtitleTarget | null;
  subs: MovieSubtitles;
  track: TrackState;
  search: SearchState;
  /** Subtitle files friends already downloaded: free to pick. */
  shared: SharedSubtitle[];
  look: SubtitleStyle;
  onChoose: (choice: SubtitleChoice) => void;
  onOffset: (sec: number) => void;
  onLook: (look: SubtitleStyle) => void;
  /** Null when files can't be added (outside the app). */
  onAddFile: ((file: File) => Promise<void>) | null;
  onClose: () => void;
}) {
  const { choice } = subs;
  const embedded = target?.embedded ?? [];
  // Open where the current subtitles are; with none, at the file's own tracks if it has any.
  const [tab, setTab] = useState<Tab>(() =>
    choice.kind === "online" ? choice.language : choice.kind === "file" || embedded.some((s) => s.isText) ? "file" : "ar",
  );
  const ref = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const [adding, setAdding] = useState<{ busy: boolean; error: string | null }>({ busy: false, error: null });
  const addFile = (file: File | undefined) => {
    if (!file || !onAddFile) return;
    setAdding({ busy: true, error: null });
    onAddFile(file).then(
      () => setAdding({ busy: false, error: null }),
      (error: unknown) => setAdding({ busy: false, error: message(error) }),
    );
  };

  useEffect(() => {
    // Focus the menu itself, so Tab moves through it and Escape closes it.
    ref.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    const onDown = (e: PointerEvent) => {
      // The mouse's back button closes the menu by itself (backButton.ts), one step at a time.
      if (e.button === 3 || e.button === 4) return;
      const el = e.target as Element;
      if (!ref.current?.contains(el) && !el.closest("[data-subtitle-toggle]")) onClose();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onDown);
    };
  }, [onClose]);

  const options = (language: SubtitleLanguage) => onlineOptions(language, shared, search);
  const counts: Record<Tab, number | null> = {
    file: embedded.length,
    ar: search.status === "done" || shared.length ? options("ar").length : null,
    en: search.status === "done" || shared.length ? options("en").length : null,
  };
  const tabs: { id: Tab; label: string }[] = [
    { id: "file", label: "In the file" },
    { id: "ar", label: "Arabic" },
    { id: "en", label: "English" },
  ];
  const loadingThis = (c: SubtitleChoice) => track.status === "loading" && choiceKey(c) === choiceKey(choice);
  const title = target ? releaseLabel(parseReleaseName(target.fileName)) : "";

  return (
    <div className="subs-menu" ref={ref} role="dialog" aria-label="Subtitles" tabIndex={-1}>
      <div className="subs-head">
        <h2>Subtitles</h2>
        <div className="subs-actions">
          {onAddFile && (
            <button
              className="btn btn-text"
              disabled={adding.busy}
              title="Add an .srt or .vtt file from this PC (or drop one on the player)"
              onClick={() => fileInput.current?.click()}
            >
              {adding.busy ? "Adding…" : "Add a file"}
            </button>
          )}
          {choice.kind !== "off" && (
            <button className="btn btn-text" onClick={() => onChoose({ kind: "off" })}>
              Turn off
            </button>
          )}
        </div>
        <input
          ref={fileInput}
          type="file"
          accept=".srt,.vtt"
          hidden
          onChange={(e) => {
            addFile(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      {adding.error && (
        <p className="subs-note alert" role="alert">
          {adding.error}
        </p>
      )}

      <div className="segmented" role="tablist" aria-label="Where subtitles come from">
        {tabs.map((t) => (
          <button key={t.id} role="tab" aria-selected={tab === t.id} onClick={() => setTab(t.id)}>
            {t.label}
            {counts[t.id] !== null && <span className="num">{counts[t.id]}</span>}
          </button>
        ))}
      </div>

      <div className="subs-list" role="tabpanel">
        {tab === "file" ? (
          embedded.length === 0 ? (
            <p className="subs-note">
              {target?.file
                ? "This file has no subtitles of its own. Try Arabic or English."
                : "Subtitles inside a file can only be read from torrents."}
            </p>
          ) : (
            <ul>
              {embedded.map((s) => {
                const c: SubtitleChoice = { kind: "file", stream: s.index };
                const label = streamLabel(s);
                const on = choice.kind === "file" && choice.stream === s.index;
                return (
                  <li key={s.index}>
                    <button className="subs-row" aria-pressed={on} disabled={!s.isText} onClick={() => onChoose(c)}>
                      <span className="subs-text">
                        <b dir="auto">{label.name}</b>
                        {label.meta && <small>{label.meta}</small>}
                      </span>
                      <RowState on={on} loading={loadingThis(c)} />
                    </button>
                  </li>
                );
              })}
            </ul>
          )
        ) : (
          <OnlineList
            options={options(tab)}
            search={search}
            language={tab}
            title={title || "this movie"}
            choice={choice}
            loading={loadingThis}
            onChoose={onChoose}
          />
        )}
      </div>

      {track.status === "error" && (
        <p className="subs-note alert subs-error" role="alert">
          {track.error}
        </p>
      )}
      {track.status === "ready" && track.growing && (
        <p className="subs-note subs-error">Reading the rest as the movie downloads. Later lines appear as it arrives.</p>
      )}

      <div className="subs-foot">
        <div className="subs-setting">
          <span>Timing</span>
          <div className="stepper">
            <button className="icon-btn" aria-label="Show subtitles earlier" onClick={() => onOffset(subs.offsetSec - OFFSET_STEP_SEC)}>
              {Icon.minus}
            </button>
            <button
              className="stepper-value num"
              title="Back to on time"
              aria-label={`Subtitle timing: ${formatOffset(subs.offsetSec)}. Reset`}
              onClick={() => onOffset(0)}
            >
              {formatOffset(subs.offsetSec)}
            </button>
            <button className="icon-btn" aria-label="Show subtitles later" onClick={() => onOffset(subs.offsetSec + OFFSET_STEP_SEC)}>
              {Icon.plus}
            </button>
          </div>
        </div>
        <SubtitleLookFields look={look} onLook={onLook} />
      </div>
    </div>
  );
}

/** One row of the Arabic or English list: a search result, a file a friend shared, or both. */
interface OnlineOption {
  id: string;
  language: SubtitleLanguage;
  release: string;
  result: SubtitleResult | null;
  sharedBy: string | null;
}

/** Files friends shared come first (they're free), then the search results. */
function onlineOptions(language: SubtitleLanguage, shared: SharedSubtitle[], search: SearchState): OnlineOption[] {
  const results = search.status === "done" ? search.results.filter((r) => r.language === language) : [];
  const byId = new Map(results.map((r) => [r.id, r]));
  const sharedHere = shared.filter((s) => s.language === language);
  const sharedIds = new Set(sharedHere.map((s) => s.id));
  return [
    ...sharedHere.map((s) => ({ id: s.id, language, release: s.release, result: byId.get(s.id) ?? null, sharedBy: s.sharedBy })),
    ...results.filter((r) => !sharedIds.has(r.id)).map((r) => ({ id: r.id, language, release: r.release, result: r, sharedBy: null })),
  ];
}

function OnlineList({
  options,
  search,
  language,
  title,
  choice,
  loading,
  onChoose,
}: {
  options: OnlineOption[];
  search: SearchState;
  language: SubtitleLanguage;
  title: string;
  choice: SubtitleChoice;
  loading: (c: SubtitleChoice) => boolean;
  onChoose: (c: SubtitleChoice) => void;
}) {
  const status =
    search.status === "searching" || search.status === "idle" ? (
      <p className="subs-note">Searching OpenSubtitles…</p>
    ) : search.status === "error" ? (
      <p className="subs-note alert" role="alert">
        {search.error}
      </p>
    ) : options.length === 0 ? (
      <p className="subs-note">
        No {language === "ar" ? "Arabic" : "English"} subtitles found for {title}.
      </p>
    ) : null;
  return (
    <>
      {options.length > 0 && (
        <ul>
          {options.map((o) => {
            const c: SubtitleChoice = { kind: "online", id: o.id, language: o.language, release: o.release };
            const on = choice.kind === "online" && choice.id === o.id;
            const r = o.result;
            const meta = [
              o.sharedBy ? (o.id.startsWith("u") ? `Added by ${o.sharedBy}` : `${o.sharedBy} has it, free to use`) : null,
              r?.matchesFile ? "Made for this file" : null,
              r?.filedAs ? `Listed as ${r.filedAs}` : null,
              r && r.downloads !== null ? `${compactCount(r.downloads)} downloads` : null,
              r?.hearingImpaired ? "Hearing impaired" : null,
              r?.isLimited && !o.sharedBy ? "Daily limit" : null,
            ].filter(Boolean);
            return (
              <li key={o.id}>
                <button className="subs-row" aria-pressed={on} title={o.release} onClick={() => onChoose(c)}>
                  <span className="subs-text">
                    <b>{o.release}</b>
                    <small className={o.sharedBy || r?.matchesFile ? "match" : ""}>{meta.join(" · ")}</small>
                  </span>
                  <RowState on={on} loading={loading(c)} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {status}
      {options.length > 0 && (
        <p className="subs-note fine">
          From OpenSubtitles, closest to your file first. Your pick is shared with the room.
          {options.some((o) => o.result?.isLimited && !o.sharedBy) && " Ones marked Daily limit use 1 of your 5 downloads a day."}
        </p>
      )}
    </>
  );
}

function RowState({ on, loading }: { on: boolean; loading: boolean }) {
  if (loading) return <span className="subs-state">Loading…</span>;
  return on ? <span className="subs-state on">{Icon.check}</span> : null;
}
