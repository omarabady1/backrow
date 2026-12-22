import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState, useSyncExternalStore, type FormEvent } from "react";
import {
  MAX_CHAT_LENGTH,
  MAX_SUBTITLE_OFFSET_SEC,
  MAX_NAME_LENGTH,
  expectedPosition,
  formatTime,
  type ChatMessage,
  type CloseReason,
  type DownloadEntry,
  type LastAction,
  type Member,
  type PlaybackSource,
} from "@backrow/shared";
import { inviteLink, roomIdentity, saveName, savedName } from "./identity";
import { RoomClient, type RoomSnapshot } from "./roomClient";
import { useVideoSync } from "./useVideoSync";
import { useSeekFeedback } from "./useSeekFeedback";
import { useMovieCopy, type CopyState } from "./useMovieCopy";
import { CopyCard } from "./CopyCard";
import { HostTools } from "./HostTools";
import { EpisodePanel } from "./EpisodePanel";
import { episodeCode, playingTitle, type Watch } from "./playing";
import { SourceSheet } from "./SourceSheet";
import { ChatLog } from "./ChatLog";
import { useBackButton } from "./backButton";
import { useSessionRecorder, useStartAgain } from "./sessions";
import { DownloadCard } from "./DownloadCard";
import { backrow } from "./desktop";
import { Player, type PlayerMedia } from "./player";
import { formatBytes, formatDownloaded, formatSpeed, movieName, sourceTitle } from "./format";
import { Avatar, Icon, Lobby, Mark, nameColor } from "./ui";
import { isSound, useMovieSubtitles, useStored, useSubtitleStyle, type Sound, type SubtitleChoice } from "./prefs";
import {
  SubtitleLayer,
  SubtitleMenu,
  checkSubtitleFile,
  choiceFor,
  choiceKey,
  choiceLabel,
  formatOffset,
  OFFSET_STEP_SEC,
  message as errorMessage,
  pickFor,
  useSubtitleSearch,
  useSubtitleTrack,
  type SubtitleRoom,
  type SubtitleTarget,
} from "./subtitles";

/** The skip buttons and arrow keys jump this far, for everyone. */
const SKIP_SEC = 10;
const VOLUME_STEP = 0.05;
/** The controls and the pointer hide after this long without the mouse moving over the playing movie. */
const IDLE_MS = 3000;
/** A click on the picture waits this long to see if it becomes a double-click. */
const DOUBLE_CLICK_MS = 250;
/** A new chat message floats over the picture this long, then slides away. */
const FLOAT_MS = 5000;
const FLOAT_OUT_MS = 350;

/** Clicks on buttons, links or forms over the picture aren't clicks on the picture. */
function onScreenControl(target: EventTarget): boolean {
  return Boolean((target as Element).closest("button, input, a, form, label, .subs-menu, .episodes-panel"));
}

const CLOSED: Record<CloseReason, { title: string; text: string }> = {
  ended: { title: "That's a wrap", text: "The host ended the party. Thanks for watching from the back row." },
  kicked: { title: "You've left the party", text: "The host removed you from this room." },
  full: { title: "Every seat is taken", text: "This room is full. Ask the host to make space, then open the link again." },
  badInvite: {
    title: "This ticket doesn't work",
    text: "The invite link isn't valid, or the party has already ended. Ask the host for a fresh link.",
  },
  replaced: { title: "You're watching in another tab", text: "This room is open in another tab, so this one stepped aside." },
  gone: {
    title: "This party has closed",
    text: "The host ended it, or nobody was in it for a week. Ask the host for a fresh link, or start a new party.",
  },
};

export function RoomPage({ code, tokenFromLink }: { code: string; tokenFromLink: string | null }) {
  const identity = useMemo(() => roomIdentity(code, tokenFromLink), [code, tokenFromLink]);
  const [name, setName] = useState<string | null>(() => savedName() || null);

  if (!identity.inviteToken) {
    return (
      <Lobby>
        <div>
          <h1>This link is missing a piece</h1>
          <p className="lede">The invite token is cut off. Ask the host to send the full link again.</p>
        </div>
        <div className="actions">
          <a className="btn btn-out btn-lg" href="/">
            Back to browsing
          </a>
        </div>
      </Lobby>
    );
  }
  if (!name) return <TakeASeat code={code} hosting={identity.hostKey !== null} onDone={setName} />;
  return <Room code={code} name={name} identity={{ ...identity, inviteToken: identity.inviteToken }} />;
}

function TakeASeat({ code, hosting, onDone }: { code: string; hosting: boolean; onDone: (name: string) => void }) {
  const [value, setValue] = useState("");
  function submit(event: FormEvent) {
    event.preventDefault();
    if (!value.trim()) return;
    saveName(value.trim());
    onDone(value.trim());
  }
  return (
    <Lobby>
      <div>
        <h1>Take a seat</h1>
        <p className="lede">
          {hosting ? (
            <>
              You're hosting room <b className="num">{code}</b>. Pick a name, so your friends know who invited them.
            </>
          ) : (
            <>
              You're invited to a BackRow party in room <b className="num">{code}</b>. Tell your friends who just walked
              in.
            </>
          )}
        </p>
      </div>
      <form onSubmit={submit}>
        <div className="field">
          <label htmlFor="seat-name">Your name</label>
          <input
            id="seat-name"
            className="input"
            autoFocus
            autoComplete="nickname"
            value={value}
            maxLength={MAX_NAME_LENGTH}
            placeholder="What friends call you"
            onChange={(e) => setValue(e.target.value)}
          />
        </div>
        <div className="actions">
          <button type="submit" className="btn btn-pri btn-lg" disabled={!value.trim()}>
            {hosting ? "Start the party" : "Join the party"}
          </button>
        </div>
      </form>
    </Lobby>
  );
}

function Room({
  code,
  name,
  identity,
}: {
  code: string;
  name: string;
  identity: { memberId: string; inviteToken: string; hostKey: string | null };
}) {
  const client = useMemo(
    () =>
      new RoomClient(code, {
        type: "join",
        inviteToken: identity.inviteToken,
        memberId: identity.memberId,
        name,
        ...(identity.hostKey && { hostKey: identity.hostKey }),
      }),
    [code, name, identity.inviteToken, identity.memberId, identity.hostKey],
  );
  useEffect(() => {
    client.start();
    return () => client.stop();
  }, [client]);
  const room = useSyncExternalStore(client.subscribe, client.getSnapshot);
  const videoRef = useRef<HTMLVideoElement>(null);
  const playerRef = useRef<HTMLElement>(null);
  const hostSheet = useRef<HTMLDialogElement>(null);
  const playback = room.playback;
  const source = playback?.source ?? null;
  const player = useMemo(() => new Player(videoRef), []);
  const copy = useMovieCopy(room.closedReason ? null : source, room.members, room.memberId, client, player);
  const movie = copy.state;
  const media: PlayerMedia | null = movie.status === "ready" ? movie.media : null;
  // An own copy of another release runs on its own clock; the player maps it to the room's.
  useEffect(() => player.setTiming(copy.timing), [player, copy.timing]);
  // A file the player can't read (a damaged download, an odd own copy) says so instead of loading forever.
  const [playError, setPlayError] = useState<string | null>(null);
  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    const onError = () => setPlayError("The player couldn't read this file.");
    const onLoad = () => setPlayError(null);
    const stopListening = player.listenForFailure(setPlayError);
    video.addEventListener("error", onError);
    video.addEventListener("loadstart", onLoad);
    return () => {
      video.removeEventListener("error", onError);
      video.removeEventListener("loadstart", onLoad);
      stopListening();
    };
  }, [player]);
  const failed = movie.status === "error" || (media !== null && playError !== null);
  const { autoplayBlocked, unblock } = useVideoSync(player, client, playback, media, failed);
  const retryPlay = () => {
    setPlayError(null);
    if (playback) player.retry(expectedPosition(playback, client.serverNow()));
  };
  const { pendingSec, loading, seekStarted } = useSeekFeedback(player, playback, client);
  const saveSession = useSessionRecorder(code, identity.inviteToken, room, client);
  useStartAgain(code, room, client);

  // This person's own sound and subtitles; none of it reaches the room.
  const [sound, setSound] = useStored<Sound>("backrow.sound", { volume: 1, muted: false }, isSound);
  const [subtitleStyle, setSubtitleStyle] = useSubtitleStyle();
  const target = useMemo<SubtitleTarget | null>(() => {
    if (!source) return null;
    const file = copy.file;
    if (source.kind === "url") {
      // Reading a link's own subtitle tracks would download the whole movie a second time, so they aren't offered.
      return {
        key: source.url,
        fileName: sourceTitle(source)!.name,
        file: file && { infoHash: file.id, fileIndex: file.index },
        about: source.about ?? null,
        embedded: [],
      };
    }
    // Subtitle choices are remembered per movie; tracks and the fingerprint come from the file this PC plays.
    return {
      key: source.kind === "torrent" ? `${source.infoHash}/${source.fileIndex}` : `f:${source.fileSize}:${source.fileName}`,
      fileName: file?.fileName ?? source.fileName,
      file: file && { infoHash: file.id, fileIndex: file.index },
      about: source.about ?? null,
      embedded: movie.status === "ready" ? (movie.info?.subtitles ?? []) : [],
    };
  }, [source, movie, copy.file]);
  const [subs, updateSubs] = useMovieSubtitles(target?.key ?? null);
  const subtitleRoom = useMemo<SubtitleRoom>(
    () => ({
      shared: room.subtitles,
      fetch: (id) => client.fetchSubtitle(id),
      share: (subtitle, text) => client.send({ type: "shareSubtitle", ...subtitle, text }),
    }),
    [room.subtitles, client],
  );
  const track = useSubtitleTrack(target, subs.choice, subtitleRoom);
  const [menuOpen, setMenuOpen] = useState(false);
  // The chat drawer over the player, for writing while the movie fills the screen.
  const [chatOpen, setChatOpen] = useState(false);
  const closeChat = useCallback(() => setChatOpen(false), []);
  // What this movie is, when the host picked it while browsing: they can play it from another source,
  // and a show's other episodes.
  const title = useMemo(() => (source && room.isHost && backrow ? playingTitle(source) : null), [source, room.isHost]);
  const { show } = title ?? {};
  const [episodesOpen, setEpisodesOpen] = useState(false);
  const closeEpisodes = useCallback(() => setEpisodesOpen(false), []);
  const [nextUp, setNextUp] = useState<Watch | null>(null);
  const chooseSource =
    title && title.id !== null
      ? () => {
          setEpisodesOpen(false);
          setMenuOpen(false);
          setChatOpen(false);
          setNextUp({ type: title.type, id: title.id!, title: title.title, show });
        }
      : null;
  const search = useSubtitleSearch(target, menuOpen);
  const closeMenu = useCallback(() => setMenuOpen(false), []);
  const clickTimer = useRef<number | undefined>(undefined);

  // Professional-player behavior: controls fade out while the movie plays and the mouse rests.
  // Moving the mouse, clicking or a shortcut key brings them back; resting on the controls keeps them.
  const [idle, setIdle] = useState(false);
  useEffect(() => {
    const el = playerRef.current;
    if (!el) return;
    let timer: number | undefined;
    let onControls = false;
    const wake = () => {
      setIdle(false);
      window.clearTimeout(timer);
      if (!onControls) timer = window.setTimeout(() => setIdle(true), IDLE_MS);
    };
    const onOver = (e: PointerEvent) => {
      onControls = Boolean((e.target as Element).closest(".deck, .subs-menu, .chat-drawer, .episodes-panel"));
      wake();
    };
    const onLeave = () => {
      window.clearTimeout(timer);
      onControls = false;
      setIdle(true);
    };
    el.addEventListener("pointermove", onOver);
    el.addEventListener("pointerdown", onOver);
    el.addEventListener("pointerleave", onLeave);
    window.addEventListener("keydown", wake);
    timer = window.setTimeout(() => setIdle(true), IDLE_MS);
    return () => {
      window.clearTimeout(timer);
      el.removeEventListener("pointermove", onOver);
      el.removeEventListener("pointerdown", onOver);
      el.removeEventListener("pointerleave", onLeave);
      window.removeEventListener("keydown", wake);
    };
  }, []);
  const [hud, setHud] = useState<{ text: string; id: number } | null>(null);
  const flash = (text: string) => setHud((h) => ({ text, id: (h?.id ?? 0) + 1 }));

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.volume = sound.volume;
    video.muted = sound.muted;
  }, [sound]);

  const status = playback?.status ?? "idle";
  const playing = status === "playing" || status === "waiting";
  const enabled = Boolean(source) && !room.closedReason;
  const togglePlay = () => client.control(playing ? "pause" : "play", player.time);
  // The playhead moves at once and the spinner shows until the room's copy of the seek arrives and plays.
  const seek = (sec: number) => {
    seekStarted(sec);
    client.control("seek", sec);
  };
  const skip = (by: number) => {
    // Presses in a row add up from where the last one is heading.
    const to = (pendingSec ?? player.time) + by;
    seek(Math.max(0, player.duration ? Math.min(player.duration, to) : to));
  };
  const changeVolume = (volume: number) => {
    const v = Math.round(Math.min(1, Math.max(0, volume)) * 100) / 100;
    setSound({ volume: v, muted: v === 0 });
    return v;
  };
  const toggleMute = () => setSound((s) => ({ volume: s.volume || 0.5, muted: !s.muted }));
  const toggleFullscreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void playerRef.current?.requestFullscreen();
  };
  const applyChoice = (choice: SubtitleChoice) =>
    updateSubs((prev) => ({ choice, last: choice.kind === "off" ? (prev.choice.kind === "off" ? prev.last : prev.choice) : choice }));
  // What the host picks, everyone gets (each friend can still change their own afterwards).
  const choose = (choice: SubtitleChoice) => {
    applyChoice(choice);
    if (room.isHost && source) client.send({ type: "pickSubtitle", pick: pickFor(choice) });
  };
  const addSubtitleFile = async (file: File) => {
    checkSubtitleFile(file);
    if (!backrow || !target) throw new Error("Subtitle files can be added in the BackRow app");
    const added = await backrow.addSubtitleFile(new Uint8Array(await file.arrayBuffer()), file.name);
    const choice: SubtitleChoice = { kind: "online", ...added };
    choose(choice);
    flash(`Subtitles: ${choiceLabel(choice, target.embedded)}`);
  };

  // Friends follow the host's picks; a downloaded file waits until the host's copy reaches the room.
  const followed = useRef<number | null>(null);
  useEffect(() => {
    const hostPick = room.subtitlePick;
    if (room.isHost || !hostPick || !target || followed.current === hostPick.n) return;
    const choice = choiceFor(hostPick.pick, room.subtitles);
    if (!choice) return;
    followed.current = hostPick.n;
    if (choiceKey(choice) === choiceKey(subs.choice)) return;
    applyChoice(choice);
    const host = room.members.find((m) => m.isHost)?.name ?? "The host";
    // Once per pick (the ref guards it), in answer to a message from the room.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    flash(choice.kind === "off" ? `${host} turned subtitles off` : `${host} turned on ${choiceLabel(choice, target.embedded)}`);
  });
  // The host's timing is everyone's timing too, like the host's pick.
  const shiftSubtitles = (offsetSec: number) => {
    const rounded = Math.round(Math.min(MAX_SUBTITLE_OFFSET_SEC, Math.max(-MAX_SUBTITLE_OFFSET_SEC, offsetSec)) * 1000) / 1000;
    updateSubs(() => ({ offsetSec: rounded }));
    if (room.isHost && source) client.send({ type: "shiftSubtitles", offsetSec: rounded });
    return rounded;
  };
  const followedShift = useRef<number | null>(null);
  useEffect(() => {
    const shift = room.subtitleShift;
    if (room.isHost || !shift || !target || followedShift.current === shift.n) return;
    followedShift.current = shift.n;
    if (shift.offsetSec === subs.offsetSec) return;
    updateSubs(() => ({ offsetSec: shift.offsetSec }));
    const host = room.members.find((m) => m.isHost)?.name ?? "The host";
    // Once per change (the ref guards it), in answer to a message from the room.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    flash(`${host} set subtitles ${formatOffset(shift.offsetSec).toLowerCase()}`);
  });

  // Keyboard shortcuts, while nobody is typing and no dialog is open.
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || document.querySelector("dialog[open]")) return;
    const el = e.target as HTMLElement;
    if (el instanceof HTMLTextAreaElement || el.isContentEditable) return;
    const onRange = el instanceof HTMLInputElement && el.type === "range";
    if (el instanceof HTMLInputElement && !onRange) return;
    const arrows = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"];
    if (onRange && arrows.includes(e.code)) return;
    const act = (fn: () => void) => {
      e.preventDefault();
      fn();
    };
    switch (e.code) {
      case "Space":
      case "KeyK":
        if (enabled) act(togglePlay);
        break;
      case "ArrowLeft":
      case "KeyJ":
        if (enabled) act(() => skip(-SKIP_SEC));
        break;
      case "ArrowRight":
      case "KeyL":
        if (enabled) act(() => skip(SKIP_SEC));
        break;
      case "ArrowUp":
      case "ArrowDown":
        act(() => {
          const v = changeVolume((sound.muted ? 0 : sound.volume) + (e.code === "ArrowUp" ? VOLUME_STEP : -VOLUME_STEP));
          flash(v === 0 ? "Muted" : `Volume ${Math.round(v * 100)}%`);
        });
        break;
      case "KeyM":
        act(() => {
          toggleMute();
          flash(sound.muted ? `Volume ${Math.round((sound.volume || 0.5) * 100)}%` : "Muted");
        });
        break;
      case "KeyF":
        act(toggleFullscreen);
        break;
      case "KeyC":
        if (!target) break;
        act(() => {
          if (subs.choice.kind !== "off") {
            choose({ kind: "off" });
            flash("Subtitles off");
          } else if (subs.last) {
            choose(subs.last);
            flash(`Subtitles: ${choiceLabel(subs.last, target.embedded)}`);
          } else setMenuOpen(true);
        });
        break;
      case "BracketLeft":
      case "BracketRight":
        if (subs.choice.kind === "off") break;
        act(() => {
          const sec = shiftSubtitles(subs.offsetSec + (e.code === "BracketRight" ? OFFSET_STEP_SEC : -OFFSET_STEP_SEC));
          flash(`Subtitles ${formatOffset(sec).toLowerCase()}`);
        });
        break;
    }
  });
  // Added once: swapped on every render, the listener would miss the key press that brings hidden controls back.
  useEffect(() => {
    const listener = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);

  // Back steps out of whatever is open, one thing at a time, and only then asks about leaving.
  const leaveSheet = useRef<HTMLDialogElement>(null);
  const [leaving, setLeaving] = useState(false);
  useBackButton(() => {
    if (room.closedReason) return location.assign("/");
    const sheet = document.querySelector<HTMLDialogElement>("dialog[open]");
    if (sheet) return sheet.close();
    if (menuOpen) return setMenuOpen(false);
    if (episodesOpen) return setEpisodesOpen(false);
    if (chatOpen) return setChatOpen(false);
    if (document.fullscreenElement) return void document.exitFullscreen();
    leaveSheet.current?.showModal();
  });
  const leave = async () => {
    setLeaving(true);
    await saveSession();
    await client.leave();
    location.assign("/");
  };

  // A room that has gone: what this PC saved of it, if anything, shows instead.
  useEffect(() => {
    if (room.closedReason !== "gone" || !backrow) return;
    void backrow.session(code).then((saved) => saved && location.replace(`/s/${code}`), () => undefined);
  }, [room.closedReason, code]);

  if (room.closedReason) {
    const closed = CLOSED[room.closedReason];
    return (
      <Lobby>
        <div>
          <h1>{closed.title}</h1>
          <p className="lede">{closed.text}</p>
        </div>
        {room.closedReason === "ended" && (room.chat.length > 0 || source) && <Recap room={room} />}
        {source?.kind === "torrent" && backrow && !copy.own && (
          <KeepOrDelete infoHash={source.infoHash} name={source.fileName} />
        )}
        <div className="actions">
          <a className="btn btn-pri btn-lg" href="/">
            Start another party
          </a>
        </div>
      </Lobby>
    );
  }

  const openHost = () => hostSheet.current?.showModal();

  return (
    <>
      <header className="bar">
        <Mark />
        <div className="crumb">
          <span className="slash" aria-hidden="true">
            /
          </span>
          <h1>
            Room <span className="num">{code}</span>
          </h1>
        </div>
        <div className="end">
          <Connection room={room} />
          {room.isHost && (
            <button className="btn btn-text hide-sm" onClick={openHost}>
              Host tools
            </button>
          )}
          <CopyInvite code={code} token={identity.inviteToken} />
          <button className="btn btn-text" onClick={() => leaveSheet.current?.showModal()}>
            Leave
          </button>
        </div>
      </header>

      <main className="stage">
        <section
          className={["player", idle && playing && !menuOpen && !chatOpen && !episodesOpen && "idle", chatOpen && "chatting"].filter(Boolean).join(" ")}
          ref={playerRef}
          aria-label="Player"
          onDragOver={(e) => {
            if (backrow && target && e.dataTransfer.types.includes("Files")) e.preventDefault();
          }}
          onDrop={(e) => {
            const file = e.dataTransfer.files[0];
            if (!file || !backrow || !target) return;
            e.preventDefault();
            addSubtitleFile(file).catch((error: unknown) => flash(errorMessage(error)));
          }}
        >
          <div
            className="screen"
            onClick={(e) => {
              // Click the picture to pause or play, double-click for fullscreen, like other players.
              // The click waits a moment, so a double-click doesn't also pause and play the room.
              if (onScreenControl(e.target)) return;
              window.clearTimeout(clickTimer.current);
              if (e.detail === 1 && enabled) clickTimer.current = window.setTimeout(togglePlay, DOUBLE_CLICK_MS);
            }}
            onDoubleClick={(e) => {
              if (onScreenControl(e.target)) return;
              window.clearTimeout(clickTimer.current);
              toggleFullscreen();
            }}
          >
            <video ref={videoRef} playsInline preload="auto" />
            <SubtitleLayer
              player={player}
              track={track}
              offsetSec={subs.offsetSec}
              look={subtitleStyle}
              fileClock={subs.choice.kind === "file"}
            />
            <ScreenOverlay
              isHost={room.isHost}
              source={source}
              movie={movie}
              pickOwn={copy.pickOwn}
              playError={media && playError}
              retry={retryPlay}
              autoplayBlocked={autoplayBlocked}
              unblock={unblock}
              openHost={openHost}
              loading={loading}
              waitingFor={
                status === "waiting"
                  ? room.members.filter((m) => m.buffering && m.connected && m.id !== room.memberId).map((m) => m.name)
                  : []
              }
              skipWaiting={() => client.send({ type: "skipWaiting" })}
              chooseSource={chooseSource}
            />
            <Toast action={playback?.lastAction ?? null} version={playback?.version ?? 0} />
            {hud && <Hud key={hud.id} text={hud.text} />}
            <ChatFloats messages={room.chat} selfId={room.memberId} now={() => client.serverNow()} />
          </div>
          {menuOpen && (
            <SubtitleMenu
              target={target}
              subs={subs}
              track={track}
              search={search}
              shared={room.subtitles}
              look={subtitleStyle}
              onChoose={choose}
              onOffset={shiftSubtitles}
              onLook={setSubtitleStyle}
              onAddFile={backrow && target ? addSubtitleFile : null}
              onClose={closeMenu}
            />
          )}
          {episodesOpen && title && show && (
            <EpisodePanel
              type={title.type}
              show={show}
              current={title.id}
              onPlay={(e) => {
                setEpisodesOpen(false);
                setNextUp({ type: title.type, id: e.id, title: `${show.name} ${episodeCode(e)}`, show });
              }}
              onClose={closeEpisodes}
            />
          )}
          <Chat
            client={client}
            messages={room.chat}
            onJump={seek}
            canJump={Boolean(source)}
            nowSec={() => (playback ? expectedPosition(playback, client.serverNow()) : 0)}
            drawer={{ open: chatOpen, onClose: closeChat }}
          />
          <Controls
            player={player}
            pendingSec={pendingSec}
            status={status}
            enabled={enabled}
            chat={room.chat}
            onSeek={seek}
            onTogglePlay={togglePlay}
            onSkip={skip}
            onStop={() => client.control("stop")}
            sound={sound}
            onVolume={changeVolume}
            onToggleMute={toggleMute}
            subtitlesOn={subs.choice.kind !== "off"}
            menuOpen={menuOpen}
            episodesOpen={episodesOpen}
            onToggleEpisodes={
              show
                ? () => {
                    setChatOpen(false);
                    setMenuOpen(false);
                    setEpisodesOpen((open) => !open);
                  }
                : null
            }
            onChooseSource={chooseSource}
            onToggleMenu={() => {
              setChatOpen(false);
              setMenuOpen((open) => !open);
            }}
            chatOpen={chatOpen}
            onToggleChat={() => {
              setMenuOpen(false);
              setChatOpen((open) => !open);
            }}
            onFullscreen={toggleFullscreen}
            title={sourceTitle(source)}
          />
        </section>

        <aside className="side">
          <People room={room} client={client} code={code} token={identity.inviteToken} />
          {source?.kind === "torrent" && !copy.own && (movie.status === "ready" || (movie.status === "preparing" && movie.reading)) && (
            <DownloadCard infoHash={source.infoHash} fileIndex={source.fileIndex} />
          )}
          {source && backrow && <CopyCard source={source} copy={copy} />}
          <Chat
            client={client}
            messages={room.chat}
            onJump={seek}
            canJump={Boolean(source)}
            nowSec={() => (playback ? expectedPosition(playback, client.serverNow()) : 0)}
          />
        </aside>
      </main>

      {(room.error || room.outdated) && (
        <p className="room-alert" role="alert">
          {room.error ?? "Your BackRow is out of date. Close it and open it again to update."}
        </p>
      )}

      <dialog className="sheet leave-sheet" ref={leaveSheet} aria-labelledby="leave-title">
        <h2 id="leave-title">Leave the party?</h2>
        <p className="lede">
          {room.isHost
            ? "The party stays open for a week after everyone goes, and you can come back to it from Join party. To close it for everyone, end it in Host tools."
            : "Everyone else keeps watching. You can rejoin from Join party while the party is open."}
        </p>
        <div className="actions">
          <button className="btn btn-pri" disabled={leaving} onClick={() => void leave()}>
            {leaving ? "Leaving…" : "Leave"}
          </button>
          <button className="btn btn-out" disabled={leaving} onClick={() => leaveSheet.current?.close()}>
            Stay
          </button>
        </div>
      </dialog>

      {nextUp && (
        <SourceSheet
          watch={nextUp}
          like={nextUp.id === title?.id ? null : title?.from}
          room={source}
          isSame={nextUp.id === title?.id}
          onPlay={(next) => {
            // The same movie carries on from where the room is; another episode starts at its beginning.
            const positionSec = nextUp.id === title?.id && playback ? expectedPosition(playback, client.serverNow()) : 0;
            client.send({ type: "setSource", source: next, rightsConfirmed: true, positionSec });
            setNextUp(null);
          }}
          onClose={() => setNextUp(null)}
        />
      )}

      {room.isHost && (
        <dialog className="sheet" ref={hostSheet} aria-labelledby="host-title">
          <button className="icon-btn sheet-close" aria-label="Close" onClick={() => hostSheet.current?.close()}>
            {Icon.close}
          </button>
          <HostTools
            client={client}
            waitForBuffering={room.settings.waitForBuffering}
            onDone={() => hostSheet.current?.close()}
          />
        </dialog>
      )}
    </>
  );
}

function Connection({ room }: { room: RoomSnapshot }) {
  const open = room.connection === "open" && room.joined;
  const text = open
    ? room.roundTripMs !== null
      ? `In sync · ${room.roundTripMs} ms`
      : "In sync"
    : room.connection === "open"
      ? "Joining…"
      : "Reconnecting…";
  return (
    <span className={`conn num ${open ? "" : "wait"}`} role="status">
      {text}
    </span>
  );
}

function useCopy(text: string) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);
  return { copied, copy: () => void navigator.clipboard.writeText(text).then(() => setCopied(true)) };
}

function CopyInvite({ code, token }: { code: string; token: string }) {
  const { copied, copy } = useCopy(inviteLink(code, token));
  return (
    <button className="btn btn-out" onClick={copy}>
      {Icon.link}
      <span aria-live="polite">{copied ? "Link copied" : "Copy invite"}</span>
    </button>
  );
}

function ScreenOverlay({
  isHost,
  source,
  movie,
  pickOwn,
  playError,
  retry,
  autoplayBlocked,
  unblock,
  openHost,
  loading,
  waitingFor,
  skipWaiting,
  chooseSource,
}: {
  isHost: boolean;
  source: PlaybackSource | null;
  movie: CopyState;
  pickOwn: () => Promise<boolean>;
  /** Why the player gave up on this copy's file. */
  playError: string | null;
  retry: () => void;
  autoplayBlocked: boolean;
  unblock: () => void;
  openHost: () => void;
  loading: boolean;
  /** Friends the room is paused for while they load. */
  waitingFor: string[];
  /** Carry on without them. */
  skipWaiting: () => void;
  /** For the host, when the movie came from browsing. */
  chooseSource: (() => void) | null;
}) {
  const another = chooseSource && (
    <button className="btn btn-out" onClick={chooseSource}>
      Choose another source
    </button>
  );
  if (!source) {
    return (
      <div className="over">
        <h2>The screen is dark</h2>
        {isHost ? (
          <>
            <p>Load a torrent, a movie on your PC or a video link, and it starts for everyone at once.</p>
            <button className="btn btn-pri btn-lg" onClick={openHost}>
              Load a movie
            </button>
          </>
        ) : (
          <p>The host hasn't picked a movie yet. Grab a snack, it starts for everyone at once.</p>
        )}
      </div>
    );
  }
  if (source.kind === "file" && movie.status === "pick") {
    return <PickCopy fileName={source.fileName} fileSize={source.fileSize} isHost={isHost} pickOwn={pickOwn} />;
  }
  if (source.kind === "url" && movie.status === "preparing") {
    return (
      <div className="over">
        <h2>Opening the video</h2>
        <p>Asking its server for the start of it.</p>
        {another}
      </div>
    );
  }
  if (source.kind !== "url" && movie.status === "preparing") {
    const torrent = source.kind === "torrent";
    return (
      <div className="over">
        <h2>{movie.reading ? "Getting your copy ready" : movie.stillLooking ? "Still looking for people sharing it" : "Finding your copy"}</h2>
        <p>
          {movie.reading
            ? torrent
              ? "Getting the parts of the file the player needs first. On a torrent with few people sharing it, this can take a few minutes."
              : "Reading your file."
            : movie.stillLooking
              ? "Nobody sharing this movie has answered yet. BackRow keeps trying, and it starts as soon as someone does."
              : `Connecting to ${source.fileName} (${formatBytes(source.fileSize)}). It downloads to your PC while you watch.`}
        </p>
        {another}
      </div>
    );
  }
  if (movie.status === "error") {
    return (
      <div className="over">
        <h2>{source.kind === "file" ? "Your copy didn't start" : "The movie didn't start"}</h2>
        <p role="alert">{movie.error}</p>
        {another}
      </div>
    );
  }
  if (playError) {
    return (
      <div className="over">
        <h2>Your copy didn't play</h2>
        <p role="alert">
          {playError} {source.kind !== "url" && "You can pick another copy of the movie on your PC. "}
          Everyone else can keep watching.
        </p>
        <button className="btn btn-out" onClick={retry}>
          Try again
        </button>
        {another}
      </div>
    );
  }
  if (autoplayBlocked) {
    return (
      <div className="over">
        <button className="btn btn-pri btn-lg" onClick={unblock}>
          Join the playback
        </button>
        <p>Your browser needs one click before it plays sound.</p>
      </div>
    );
  }
  // This copy is loading the picture, or the room is paused while a friend's copy loads.
  if (loading || waitingFor.length > 0) {
    return (
      <div className="loading" role="status">
        <span className="spinner" aria-hidden="true" />
        <p>{!loading && waitingFor.length > 0 ? `Waiting for ${listNames(waitingFor)} to catch up` : <span className="sr-only">Loading</span>}</p>
        {!loading && waitingFor.length > 0 && (
          <button className="btn btn-out" onClick={skipWaiting}>
            Keep watching without {waitingFor.length === 1 ? waitingFor[0] : "them"}
          </button>
        )}
      </div>
    );
  }
  return null;
}

/** The room plays a file from the host's PC: each person picks their own copy of it. */
function PickCopy({
  fileName,
  fileSize,
  isHost,
  pickOwn,
}: {
  fileName: string;
  fileSize: number;
  isHost: boolean;
  pickOwn: () => Promise<boolean>;
}) {
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="over">
      <h2>{isHost ? "Pick your copy again" : "Pick your copy of the movie"}</h2>
      <p>
        {isHost
          ? `BackRow can't find ${fileName} where it was.`
          : `The host plays ${fileName} (${formatBytes(fileSize)}) from their PC. Pick your own copy; another release works too.`}
      </p>
      <button
        className="btn btn-pri btn-lg"
        onClick={() => pickOwn().catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)))}
      >
        Pick a file on my PC
      </button>
      {error && <p role="alert">{error}</p>}
    </div>
  );
}

function listNames(names: string[]): string {
  if (names.length > 2) return `${names[0]} and ${names.length - 1} others`;
  return names.join(" and ");
}

function Controls({
  player,
  pendingSec,
  status,
  enabled,
  chat,
  onSeek,
  onTogglePlay,
  onSkip,
  onStop,
  sound,
  onVolume,
  onToggleMute,
  subtitlesOn,
  menuOpen,
  onToggleMenu,
  episodesOpen,
  onToggleEpisodes,
  onChooseSource,
  chatOpen,
  onToggleChat,
  onFullscreen,
  title,
}: {
  player: Player;
  /** Where a seek this person made is heading, until the player gets there. */
  pendingSec: number | null;
  status: string;
  enabled: boolean;
  chat: ChatMessage[];
  onSeek: (sec: number) => void;
  onTogglePlay: () => void;
  onSkip: (by: number) => void;
  onStop: () => void;
  sound: Sound;
  onVolume: (volume: number) => void;
  onToggleMute: () => void;
  subtitlesOn: boolean;
  menuOpen: boolean;
  onToggleMenu: () => void;
  episodesOpen: boolean;
  /** Null when this isn't an episode the host picked from a show. */
  onToggleEpisodes: (() => void) | null;
  /** Null when the host didn't pick this movie while browsing. */
  onChooseSource: (() => void) | null;
  chatOpen: boolean;
  onToggleChat: () => void;
  onFullscreen: () => void;
  title: { name: string; meta: string } | null;
}) {
  const [time, setTime] = useState({ current: 0, duration: 0 });
  const [dragging, setDragging] = useState<number | null>(null);
  /** Where the pointer rests on the seek bar, as a share of its width. */
  const [hover, setHover] = useState<number | null>(null);

  useEffect(() => {
    const video = player.video;
    if (!video) return;
    const update = () => setTime({ current: player.time, duration: player.duration });
    const events = ["timeupdate", "seeking", "durationchange", "loadedmetadata", "emptied"];
    for (const name of events) video.addEventListener(name, update);
    return () => {
      for (const name of events) video.removeEventListener(name, update);
    };
  }, [player]);

  const playing = status === "playing" || status === "waiting";
  const shown = dragging ?? pendingSec ?? time.current;
  const pct = time.duration ? Math.min(100, (shown / time.duration) * 100) : 0;
  const commit = () => {
    if (dragging === null) return;
    onSeek(dragging);
    setDragging(null);
  };
  // The time under the pointer, or where a drag is, in a bubble over the seek bar.
  const peekPct = dragging !== null ? pct : hover !== null ? hover * 100 : null;
  const peekSec = dragging ?? (hover !== null ? Math.round(hover * time.duration) : 0);

  return (
    <div className="deck">
      <div
        className="track"
        onPointerMove={(e) => {
          const box = e.currentTarget.getBoundingClientRect();
          setHover(Math.min(1, Math.max(0, (e.clientX - box.left) / box.width)));
        }}
        onPointerLeave={() => setHover(null)}
      >
        <div className="rail" />
        <div className="fill" style={{ width: `${pct}%` }} />
        <div className="head" style={{ left: `${pct}%` }} />
        {time.duration > 0 &&
          chat.map((m) => (
            <span key={m.id} className="tick" style={{ left: `${Math.min(100, (m.movieTimeSec / time.duration) * 100)}%` }} />
          ))}
        <input
          type="range"
          min={0}
          max={time.duration || 0}
          step={1}
          disabled={!enabled}
          value={shown}
          onChange={(e) => setDragging(Number(e.target.value))}
          // Seek once the person lets go (mouse, touch or keyboard), not on every step of a drag.
          onPointerUp={commit}
          onKeyUp={commit}
          aria-label="Seek"
          aria-valuetext={formatTime(shown)}
        />
        {enabled && time.duration > 0 && peekPct !== null && (
          <span className="peek num" aria-hidden="true" style={{ left: `clamp(28px, ${peekPct}%, calc(100% - 28px))` }}>
            {formatTime(peekSec)}
          </span>
        )}
      </div>
      <div className="controls">
        <button
          className="play"
          disabled={!enabled}
          aria-label={playing ? "Pause for everyone" : "Play for everyone"}
          title={`${playing ? "Pause" : "Play"} for everyone (Space)`}
          onClick={onTogglePlay}
        >
          {playing ? Icon.pause : Icon.play}
        </button>
        <button
          className="icon-btn skip"
          disabled={!enabled}
          aria-label={`Back ${SKIP_SEC} seconds for everyone`}
          title={`Back ${SKIP_SEC} s for everyone (←)`}
          onClick={() => onSkip(-SKIP_SEC)}
        >
          {Icon.back}
        </button>
        <button
          className="icon-btn skip"
          disabled={!enabled}
          aria-label={`Forward ${SKIP_SEC} seconds for everyone`}
          title={`Forward ${SKIP_SEC} s for everyone (→)`}
          onClick={() => onSkip(SKIP_SEC)}
        >
          {Icon.forward}
        </button>
        <button className="icon-btn" disabled={!enabled} aria-label="Stop for everyone" title="Stop for everyone" onClick={onStop}>
          {Icon.stop}
        </button>
        <Volume sound={sound} onVolume={onVolume} onToggleMute={onToggleMute} />
        <span className="time num">
          <b>{formatTime(shown)}</b> / {formatTime(time.duration)}
        </span>
        <p className="now-showing">
          {status === "waiting" ? (
            "Waiting for everyone to catch up"
          ) : title ? (
            <>
              <b>{title.name}</b>
              {title.meta}
            </>
          ) : (
            "Nothing loaded yet"
          )}
        </p>
        {onChooseSource && (
          <button className="icon-btn" aria-label="Change source" aria-haspopup="dialog" title="Change source" onClick={onChooseSource}>
            {Icon.swap}
          </button>
        )}
        {onToggleEpisodes && (
          <button
            className="icon-btn toggle"
            data-episodes-toggle
            aria-label="Episodes"
            aria-expanded={episodesOpen}
            aria-haspopup="dialog"
            title="Episodes"
            onClick={onToggleEpisodes}
          >
            {Icon.episodes}
          </button>
        )}
        <button
          className={`icon-btn cc ${subtitlesOn ? "on" : ""}`}
          data-subtitle-toggle
          disabled={!enabled}
          aria-label="Subtitles"
          aria-expanded={menuOpen}
          aria-haspopup="dialog"
          title="Subtitles (C)"
          onClick={onToggleMenu}
        >
          {Icon.subtitles}
        </button>
        <button
          className="icon-btn toggle"
          aria-label="Chat"
          aria-expanded={chatOpen}
          title="Chat"
          onClick={onToggleChat}
        >
          {Icon.chat}
        </button>
        <button className="icon-btn" aria-label="Fullscreen" title="Fullscreen (F)" onClick={onFullscreen}>
          {Icon.fullscreen}
        </button>
      </div>
    </div>
  );
}

/** This person's own volume: a mute button and a slider. */
function Volume({ sound, onVolume, onToggleMute }: { sound: Sound; onVolume: (v: number) => void; onToggleMute: () => void }) {
  const level = sound.muted ? 0 : sound.volume;
  return (
    <div className="volume">
      <button
        className="icon-btn"
        aria-label={sound.muted ? "Unmute" : "Mute"}
        title={`${sound.muted ? "Unmute" : "Mute"} (M)`}
        onClick={onToggleMute}
      >
        {level === 0 ? Icon.muted : level < 0.5 ? Icon.volumeLow : Icon.volume}
      </button>
      <div className="vol-track">
        <div className="rail" />
        <div className="fill" style={{ width: `${level * 100}%` }} />
        <input
          type="range"
          min={0}
          max={1}
          step={0.01}
          value={level}
          onChange={(e) => onVolume(Number(e.target.value))}
          aria-label="Volume, just for you"
          aria-valuetext={`${Math.round(level * 100)}%`}
        />
      </div>
    </div>
  );
}

/** A short note on the picture after a shortcut that only changes this person's player. */
function Hud({ text }: { text: string }) {
  const [shown, setShown] = useState(true);
  useEffect(() => {
    const timer = window.setTimeout(() => setShown(false), 1400);
    return () => window.clearTimeout(timer);
  }, []);
  return shown ? (
    <p className="hud num" role="status">
      {text}
    </p>
  ) : null;
}

function describe(action: LastAction): [string | null, string] {
  const who = action.name ?? "Someone";
  const at = formatTime(action.positionSec);
  switch (action.kind) {
    case "play":
      return [who, ` pressed play at ${at}`];
    case "pause":
      return [who, ` paused at ${at}`];
    case "seek":
      return [who, ` skipped to ${at}`];
    case "stop":
      return [who, " stopped the movie"];
    case "source":
      return [who, " loaded a new movie"];
    case "wait":
      return [null, `Waiting for ${who} to catch up`];
    case "resume":
      return [null, "Everyone's caught up, playing"];
    case "empty":
      return [null, `Paused at ${at} when everyone left`];
  }
}

/** Shows who did what for a few seconds after each change. */
function Toast({ action, version }: { action: LastAction | null; version: number }) {
  const [expired, setExpired] = useState<number | null>(null);
  useEffect(() => {
    const timer = window.setTimeout(() => setExpired(version), 4000);
    return () => window.clearTimeout(timer);
  }, [version]);
  if (!action || expired === version) return null;
  const [who, what] = describe(action);
  return (
    <p className="toast num" role="status" key={version}>
      {who && <b>{who}</b>}
      {what}
    </p>
  );
}

function memberState(m: Member, source: PlaybackSource | null): { text: string; buffering: boolean } {
  if (!m.connected) return { text: "Stepped out", buffering: false };
  // A movie from the host's PC waits for each friend to pick their own copy.
  if (m.buffering && source?.kind === "file" && !m.copy) return { text: "Picking a copy", buffering: true };
  if (m.failed) return { text: "Can't play it", buffering: true };
  if (m.buffering) return { text: "Catching up", buffering: true };
  return { text: "Watching", buffering: false };
}

function People({ room, client, code, token }: { room: RoomSnapshot; client: RoomClient; code: string; token: string }) {
  const { copied, copy } = useCopy(inviteLink(code, token));
  const here = room.members.filter((m) => m.connected).length;
  return (
    <section className="card">
      <h2>
        In the room <small className="num">{here === 1 ? "1 here" : `${here} here`}</small>
      </h2>
      <ul className="people">
        {room.members.map((m) => {
          const state = memberState(m, room.playback?.source ?? null);
          return (
            <li key={m.id} className={m.connected ? "" : "off"}>
              <Avatar id={m.id} name={m.name} />
              <div className="who">
                <span>
                  {m.name}
                  {m.id === room.memberId && " (you)"}
                </span>
                {m.isHost && <span className="pill">Host</span>}
                {m.outdated && (
                  <span className="pill" title="Their BackRow is out of date, so some things may not work for them">
                    Old version
                  </span>
                )}
                {m.copy?.own && (
                  <span className="pill" title="Watching a copy from their own PC">
                    Own copy
                  </span>
                )}
              </div>
              {m.stats ? (
                <span
                  className="state num"
                  title={`${formatSpeed(m.stats.downloadBps)} down · ${m.stats.bufferedSec} s ready ahead · ${m.stats.peers} peers`}
                >
                  {Math.round(m.stats.progress * 100)}% · {state.buffering ? <em className="buffering">{state.text}</em> : `${m.stats.bufferedSec} s ahead`}
                </span>
              ) : (
                <span className={`state ${state.buffering ? "buffering" : ""}`}>{state.text}</span>
              )}
              {room.isHost && m.id !== room.memberId && (
                <button
                  className="btn btn-text remove"
                  aria-label={`Remove ${m.name}`}
                  onClick={() => {
                    if (confirm(`Remove ${m.name} from the party?`)) client.send({ type: "kick", memberId: m.id });
                  }}
                >
                  Remove
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {room.members.length <= 1 && (
        <div className="invite-empty">
          <p>Just you so far. Send the invite link to fill the row.</p>
          <div>
            <button className="btn btn-out" onClick={copy}>
              {Icon.link}
              {copied ? "Link copied" : "Copy invite link"}
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

function Chat({
  client,
  messages,
  onJump,
  canJump,
  nowSec,
  drawer,
}: {
  client: RoomClient;
  messages: ChatMessage[];
  onJump: (sec: number) => void;
  canJump: boolean;
  nowSec: () => number;
  /** Set when this copy is the drawer that slides over the player. */
  drawer?: { open: boolean; onClose: () => void };
}) {
  const [text, setText] = useState("");
  const list = useRef<HTMLUListElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const open = drawer?.open;
  useEffect(() => {
    if (open) input.current?.focus({ preventScroll: true });
  }, [open]);
  useEffect(() => {
    const el = list.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages.length]);
  function submit(event: FormEvent) {
    event.preventDefault();
    if (!text.trim()) return;
    client.send({ type: "chat", text: text.trim() });
    setText("");
  }
  return (
    <section
      className={drawer ? `chat chat-drawer${drawer.open ? " open" : ""}` : "card chat"}
      aria-label={drawer ? "Chat" : undefined}
      inert={drawer ? !drawer.open : undefined}
      onKeyDown={(e) => {
        if (drawer && e.key === "Escape") drawer.onClose();
      }}
    >
      <h2>
        Chat
        {drawer ? (
          <button type="button" className="icon-btn" aria-label="Close chat" title="Close chat" onClick={drawer.onClose}>
            {Icon.close}
          </button>
        ) : (
          <small>{canJump ? "tap a time to take everyone there" : "stamped with the movie time"}</small>
        )}
      </h2>
      {messages.length === 0 ? (
        <p className="empty">No messages yet. Everything you send is stamped with the scene it's about.</p>
      ) : (
        <ChatLog messages={messages} ref={list} onJump={canJump ? onJump : null} />
      )}
      <form className="compose" onSubmit={submit}>
        <div className="joined">
          <input
            ref={input}
            className="input"
            value={text}
            maxLength={MAX_CHAT_LENGTH}
            placeholder={`Message at ${formatTime(nowSec())}`}
            aria-label="Message"
            onChange={(e) => setText(e.target.value)}
          />
          <button type="submit" className="btn btn-pri">
            Send
          </button>
        </div>
      </form>
    </section>
  );
}

/**
 * A friend's new message floats in over the bottom right of the picture and slides back out, so
 * it's seen in fullscreen. Only the newest floats; one that was already there when this opened doesn't.
 */
function ChatFloats({ messages, selfId, now }: { messages: ChatMessage[]; selfId: string | null; now: () => number }) {
  const newest = messages.findLast((m) => m.memberId !== selfId);
  return (
    <div className="chat-floats" aria-hidden="true">
      {newest && <ChatFloat key={newest.id} message={newest} now={now} />}
    </div>
  );
}

function ChatFloat({ message, now }: { message: ChatMessage; now: () => number }) {
  // Only a message that just arrived floats; one from before this person joined doesn't.
  const [phase, setPhase] = useState<"in" | "out" | "gone">(() => (now() - message.sentAt < FLOAT_MS ? "in" : "gone"));
  useEffect(() => {
    if (phase === "gone") return;
    const timer = window.setTimeout(() => setPhase(phase === "in" ? "out" : "gone"), phase === "in" ? FLOAT_MS : FLOAT_OUT_MS);
    return () => window.clearTimeout(timer);
  }, [phase]);
  if (phase === "gone") return null;
  return (
    <div className={phase === "out" ? "chat-float out" : "chat-float"}>
      <Avatar id={message.memberId} name={message.name} />
      <div>
        <b style={{ color: nameColor(message.memberId) }}>{message.name}</b>
        <p>{message.text}</p>
      </div>
    </div>
  );
}

/** What the night added up to, from the room as it was when it closed. */
function Recap({ room }: { room: RoomSnapshot }) {
  const title = movieName(room.playback?.source ?? null);
  const people = room.members.length;
  const messages = room.chat.length;
  return (
    <ul className="recap">
      {title && (
        <li>
          <span>Tonight's screening</span>
          <b>{title}</b>
        </li>
      )}
      <li>
        <span>In the row</span>
        <b className="num">{people === 1 ? "1 person" : `${people} people`}</b>
      </li>
      <li>
        <span>Chat</span>
        <b className="num">{messages === 1 ? "1 message" : `${messages} messages`}</b>
      </li>
    </ul>
  );
}

/** After the room closes: keep this PC's copy, finished or not, or delete it now. */
function KeepOrDelete({ infoHash, name }: { infoHash: string; name: string }) {
  const [entry, setEntry] = useState<DownloadEntry | null>(null);
  const [done, setDone] = useState<string | null>(null);
  useEffect(() => {
    if (!backrow) return;
    const api = backrow;
    let live = true;
    // The download stops first, so what the list says about it is final.
    api
      .release(infoHash)
      .catch(() => undefined)
      .then(() => api.downloads())
      .then(
        (all) => live && setEntry(all.find((d) => d.infoHash === infoHash) ?? null),
        () => undefined,
      );
    return () => {
      live = false;
    };
  }, [infoHash]);
  async function choose(keep: boolean) {
    try {
      await backrow!.decide(infoHash, keep);
      setDone(keep ? "Kept. You'll find it under Downloads and settings." : "Deleted from this PC.");
    } catch (e) {
      setDone(e instanceof Error ? e.message : String(e));
    }
  }
  // Nothing was downloaded, or it's kept already.
  if (!entry || (entry.state === "kept" && !done)) return null;
  const size = [formatBytes(entry.sizeBytes), formatDownloaded(entry.progress)].filter(Boolean).join(", ");
  return (
    <div className="keep">
      <h2>Keep your copy?</h2>
      <p className="lede">
        <b>{name}</b> ({size}) is on this PC. {done ?? "If you don't choose, it's deleted in 7 days."}
      </p>
      {!done && (
        <div className="actions">
          <button className="btn btn-pri" onClick={() => void choose(true)}>
            Keep it
          </button>
          <button className="btn btn-out" onClick={() => void choose(false)}>
            Delete now
          </button>
        </div>
      )}
    </div>
  );
}
