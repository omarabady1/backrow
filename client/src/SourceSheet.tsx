import { useEffect, useRef, useState } from "react";
import type { PlaybackSource, StreamAddon, TitleStream, TitleStreams } from "@backrow/shared";
import { useBackButton } from "./backButton";
import { saveLastEpisode } from "./catalog";
import { api } from "./desktop";
import { infoHashOf, savePlayingShow, similarStream, type PickedFrom } from "./playing";
import { useScrollLock } from "./scrollLock";
import { message } from "./subtitles";
import { chooseFile } from "./torrentFiles";
import { Icon } from "./ui";

/** A movie or episode to watch: type and id as addons know it, and the name the room shows. */
export interface Watch {
  type: string;
  id: string;
  title: string;
  /** The show an episode belongs to. */
  show?: { id: string; name: string };
}

type Answer = TitleStreams | { error: string };

/** Where a movie or episode can be watched, as the person's addons say. */
export function SourceSheet({
  watch,
  like = null,
  inUse = null,
  onPlay,
  onClose,
}: {
  watch: Watch;
  /** Where the episode before came from: a source like it is chosen to begin with. */
  like?: PickedFrom | null;
  /** The torrent that's playing in the room now: giving up on a source must not stop it. */
  inUse?: string | null;
  /** Plays the source, in a new room or in the one that's open. */
  onPlay: (source: PlaybackSource) => Promise<void> | void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [addons, setAddons] = useState<StreamAddon[] | null>(null);
  const [answers, setAnswers] = useState<Record<string, Answer>>({});
  const [picked, setPicked] = useState<TitleStream | null>(null);
  const [rights, setRights] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The try to play that counts; closing the sheet or choosing another source ends it. */
  const attempt = useRef<TitleStream | null>(null);
  useEffect(() => dialog.current?.showModal(), []);
  useBackButton(onClose);
  useScrollLock();

  useEffect(() => {
    let live = true;
    const { type, id } = watch;
    api()
      .streamAddons(type, id)
      .then(
        (list) => {
          if (!live) return;
          setAddons(list);
          // Each addon's sources show as soon as it answers.
          for (const addon of list) {
            const set = (answer: Answer) => live && setAnswers((all) => ({ ...all, [addon.id]: answer }));
            api()
              .titleStreams(addon.id, type, id)
              .then(set, (e: unknown) => set({ error: message(e) }));
          }
        },
        (e: unknown) => live && setError(message(e)),
      );
    return () => {
      live = false;
      stopTrying(attempt, inUse);
    };
  }, [watch, inUse]);

  const likely = like && answers[like.addonId];
  const chosen = picked ?? (likely && "streams" in likely ? similarStream(likely.streams, like) : null);

  const play = async (stream: TitleStream) => {
    let playing = false;
    attempt.current = stream;
    setBusy(true);
    setError(null);
    try {
      const source = await roomSource(stream, watch.title, inUse);
      if (attempt.current !== stream) return;
      if (watch.show) {
        const addonId = Object.keys(answers).find((id) => {
          const answer = answers[id]!;
          return "streams" in answer && answer.streams.includes(stream);
        })!;
        const from = { addonId, group: stream.group, infoHash: infoHashOf(stream), name: stream.name };
        saveLastEpisode(watch.show.id, watch.id);
        savePlayingShow(source, { type: watch.type, ...watch.show, episodeId: watch.id, from });
      }
      // The room has it now, so closing the sheet mustn't stop it.
      attempt.current = null;
      playing = true;
      await onPlay(source);
    } catch (e) {
      if (attempt.current !== stream && !playing) return;
      attempt.current = null;
      setError(message(e));
      setBusy(false);
    }
  };

  const choose = (stream: TitleStream) => {
    stopTrying(attempt, inUse);
    setBusy(false);
    setError(null);
    setPicked(stream);
  };

  return (
    <dialog
      ref={dialog}
      className="sheet source-sheet"
      aria-labelledby="sources-title"
      onClose={(e) => {
        // It sits inside the title page's dialog, which closes on its own "close" event.
        e.stopPropagation();
        onClose();
      }}
    >
      <button className="icon-btn sheet-close" aria-label="Close" onClick={onClose}>
        {Icon.close}
      </button>
      <section>
        <h2 id="sources-title">{watch.title}</h2>
        {addons?.length === 0 ? (
          <p className="lede">
            None of your addons supplies video for this. Close this and use a file on your PC, or add an addon that does under Addons.
          </p>
        ) : (
          <div className="sources">
            {addons?.map((addon) => (
              <AddonSources key={addon.id} addon={addon} answer={answers[addon.id]} chosen={chosen} onChoose={choose} />
            ))}
            {!addons && !error && (
              <p className="note" role="status">
                Looking for sources…
              </p>
            )}
          </div>
        )}
        {chosen && (
          <label className="check">
            <input type="checkbox" checked={rights} onChange={(e) => setRights(e.target.checked)} />I have the rights to share and
            watch this.
          </label>
        )}
        {busy && chosen?.source.kind === "torrent" && (
          <p className="lede" role="status">
            This can take a minute or more when few people share it. You can choose another source meanwhile.
          </p>
        )}
        {error && (
          <p className="alert" role="alert">
            {error}
          </p>
        )}
        {chosen && (
          <div className="actions">
            <button className="btn btn-pri" disabled={busy || !rights} onClick={() => void play(chosen)}>
              {busy ? (chosen.source.kind === "torrent" ? "Finding people sharing it…" : "Opening your room…") : "Play"}
            </button>
          </div>
        )}
      </section>
    </dialog>
  );
}

function AddonSources({
  addon,
  answer,
  chosen,
  onChoose,
}: {
  addon: StreamAddon;
  answer: Answer | undefined;
  chosen: TitleStream | null;
  onChoose: (stream: TitleStream) => void;
}) {
  let body;
  if (!answer) {
    body = (
      <p className="note" role="status">
        Asking {addon.name}…
      </p>
    );
  } else if ("error" in answer) {
    body = <p className="note">{answer.error}</p>;
  } else {
    body = (
      <>
        {answer.streams.map((stream, i) => (
          <label key={i} className="file">
            <input type="radio" name="source" checked={chosen === stream} onChange={() => onChoose(stream)} />
            <span className="source-text">
              <b>{stream.name}</b>
              {stream.description && <small>{stream.description}</small>}
            </span>
            <span className="file-meta">{stream.source.kind === "torrent" ? "Torrent" : "Direct"}</span>
          </label>
        ))}
        {answer.streams.length === 0 && answer.unplayable === 0 && <p className="note">Nothing for this one.</p>}
        {answer.unplayable > 0 && (
          <p className="note">
            {answer.unplayable} {answer.streams.length > 0 ? "more " : ""}
            {answer.unplayable === 1 ? "source isn't" : "sources aren't"} in a form BackRow can play.
          </p>
        )}
      </>
    );
  }
  return (
    <div role="group" aria-label={addon.name}>
      <h3>{addon.name}</h3>
      <div className="files">{body}</div>
    </div>
  );
}

/** Ends a try to play. A torrent stops looking for people at once, so it isn't in the next one's way. */
function stopTrying(attempt: { current: TitleStream | null }, inUse: string | null): void {
  const infoHash = attempt.current && infoHashOf(attempt.current);
  attempt.current = null;
  if (infoHash && infoHash !== inUse) void api().release(infoHash).catch(() => undefined);
}

/** What the room plays. A torrent has to be opened first, to know its files. */
async function roomSource({ source }: TitleStream, title: string, inUse: string | null): Promise<PlaybackSource> {
  if (source.kind === "url") return { kind: "url", url: source.url, title };
  const info = await api().addTorrent(source.magnet);
  const file = chooseFile(info.files, source);
  if (!file) {
    if (info.infoHash !== inUse) void api().release(info.infoHash).catch(() => undefined);
    throw new Error("There's no video in that torrent. Try another source.");
  }
  return {
    kind: "torrent",
    magnet: info.magnet,
    infoHash: info.infoHash,
    fileIndex: file.index,
    fileName: file.name.split(/[\\/]/).pop() ?? file.name,
    fileSize: file.length,
  };
}
