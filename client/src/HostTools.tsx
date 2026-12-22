import { useState, type FormEvent } from "react";
import type { LocalFileInfo, PlaybackSource, TorrentInfo } from "@backrow/shared";
import { api } from "./desktop";
import type { RoomClient } from "./roomClient";
import { formatBytes } from "./format";
import { movieKey, saveCopy } from "./ownCopies";
import { isVideoFile } from "./torrentFiles";

/** The host's sheet: load a movie (torrent or link), room settings, and ending the party. */
export function HostTools({
  client,
  waitForBuffering,
  onDone,
}: {
  client: RoomClient;
  waitForBuffering: boolean;
  onDone: () => void;
}) {
  return (
    <>
      <section>
        <h2 id="host-title">Load a movie</h2>
        <p className="lede">It starts for everyone in the room at the same moment.</p>
        <TorrentPicker client={client} onDone={onDone} />
        <UrlPicker client={client} onDone={onDone} />
      </section>
      <section>
        <div className="row">
          <div>
            <label htmlFor="wait-buffering">
              <b>Wait for slow connections</b>
            </label>
            <p>Pause everyone while someone is still loading.</p>
          </div>
          <span className="switch">
            <input
              id="wait-buffering"
              type="checkbox"
              role="switch"
              checked={waitForBuffering}
              onChange={(e) => client.send({ type: "setWaitForBuffering", enabled: e.target.checked })}
            />
            <span />
          </span>
        </div>
      </section>
      <section>
        <div className="row">
          <div>
            <b>End the party</b>
            <p>Everyone leaves the room, and each person decides whether to keep their copy.</p>
          </div>
          <button
            className="btn btn-out btn-danger"
            onClick={() => {
              if (confirm("End the party for everyone?")) client.send({ type: "endRoom" });
            }}
          >
            End party
          </button>
        </div>
      </section>
    </>
  );
}

function UrlPicker({ client, onDone }: { client: RoomClient; onDone: () => void }) {
  const [url, setUrl] = useState("");
  function load(event: FormEvent) {
    event.preventDefault();
    if (!url.trim()) return;
    client.send({ type: "setSource", source: { kind: "url", url: url.trim() }, rightsConfirmed: false });
    onDone();
  }
  return (
    <form onSubmit={load}>
      <div className="field">
        <label htmlFor="video-url">Or a direct video link</label>
        <div className="joined">
          <input
            id="video-url"
            className="input"
            value={url}
            placeholder="https://… .mp4 or .webm"
            onChange={(e) => setUrl(e.target.value)}
          />
          <button type="submit" className="btn btn-out">
            Play link
          </button>
        </div>
      </div>
    </form>
  );
}

/**
 * Open a .torrent or paste a magnet, confirm the rights, pick the video file inside. A movie
 * already on this PC can go with it (it plays from here, and the torrent serves friends without
 * one) or play on its own (each friend then picks their own copy).
 */
function TorrentPicker({ client, onDone }: { client: RoomClient; onDone: () => void }) {
  const [magnet, setMagnet] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [own, setOwn] = useState<LocalFileInfo | null>(null);
  const [rights, setRights] = useState(false);
  const [info, setInfo] = useState<TorrentInfo | null>(null);
  const [fileIndex, setFileIndex] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const hasTorrent = Boolean(file || magnet.trim());

  /** Loads the movie for everyone; this PC plays its own copy of it when one was picked. */
  function play(source: PlaybackSource) {
    const key = movieKey(source);
    if (key) saveCopy(key, { id: own?.id ?? null, delaySec: 0 });
    client.send({ type: "setSource", rightsConfirmed: rights, source });
    setInfo(null);
    setOwn(null);
    onDone();
  }

  async function pickOwn() {
    setError(null);
    try {
      const picked = await api().pickMovieFile();
      if (picked) setOwn(picked);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  /** Just the file on this PC, no torrent: friends each pick their own copy. */
  async function playOwnOnly(copy: LocalFileInfo) {
    setBusy(true);
    setError(null);
    try {
      // Friends compare their copy's length with this one's.
      const media = await api()
        .mediaInfo(copy.id, 0)
        .catch(() => null);
      play({ kind: "file", fileName: copy.name, fileSize: copy.size, durationSec: media?.durationSec ?? null });
    } finally {
      setBusy(false);
    }
  }

  async function open(event: FormEvent) {
    event.preventDefault();
    if (!hasTorrent) {
      if (own) return void playOwnOnly(own);
      return setError("Choose a .torrent file, paste a magnet link or pick a movie on your PC.");
    }
    if (!rights) return setError("Tick the box to confirm you have the rights first.");
    setBusy(true);
    setError(null);
    setInfo(null);
    try {
      const source = file ? new Uint8Array(await file.arrayBuffer()) : magnet.trim();
      const result = await api().addTorrent(source);
      setInfo(result);
      const videos = result.files.filter(isVideoFile);
      const biggest = [...videos].sort((a, b) => b.length - a.length)[0];
      // The file the same size as the copy on this PC is most likely the same movie.
      const same = own ? videos.find((f) => f.length === own.size) : undefined;
      setFileIndex((same ?? biggest)?.index ?? null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  function load() {
    const chosen = info?.files.find((f) => f.index === fileIndex);
    if (!info || !chosen) return;
    play({
      kind: "torrent",
      magnet: info.magnet,
      infoHash: info.infoHash,
      fileIndex: chosen.index,
      fileName: chosen.name.split(/[\\/]/).pop() ?? chosen.name,
      fileSize: chosen.length,
    });
  }

  if (info) {
    return (
      <fieldset className="files">
        <legend>Which file in {info.name}?</legend>
        {info.files.map((f) => (
          <label key={f.index} className="file">
            <input type="radio" name="torrent-file" checked={fileIndex === f.index} onChange={() => setFileIndex(f.index)} />
            <span className="file-name">{f.name}</span>
            <span className="file-meta num">
              {formatBytes(f.length)}
              {!isVideoFile(f) && " · not a video"}
            </span>
          </label>
        ))}
        <div className="actions">
          <button className="btn btn-pri" disabled={fileIndex === null} onClick={load}>
            Play for everyone
          </button>
          <button className="btn btn-text" onClick={() => setInfo(null)}>
            Back
          </button>
        </div>
      </fieldset>
    );
  }

  return (
    <form onSubmit={open}>
      <div className="field">
        <label htmlFor="magnet">Torrent</label>
        <div className="joined">
          <input
            id="magnet"
            className="input"
            value={magnet}
            placeholder={file ? file.name : "Paste a magnet link"}
            onChange={(e) => {
              setMagnet(e.target.value);
              setFile(null);
            }}
          />
          <label className="btn btn-out file-btn">
            .torrent file
            <input
              type="file"
              accept=".torrent"
              className="sr-only"
              onChange={(e) => {
                setFile(e.target.files?.[0] ?? null);
                setMagnet("");
              }}
            />
          </label>
        </div>
      </div>
      <div className="field">
        <label htmlFor="own-copy">Already on your PC?</label>
        <div className="joined">
          <input id="own-copy" className="input" readOnly value={own ? `${own.name} · ${formatBytes(own.size)}` : ""} placeholder="Optional" />
          {own ? (
            <button type="button" className="btn btn-out" onClick={() => setOwn(null)}>
              Clear
            </button>
          ) : (
            <button type="button" className="btn btn-out" onClick={() => void pickOwn()}>
              Pick a file
            </button>
          )}
        </div>
        <p className="hint">
          {!own
            ? "Play your own copy instead of downloading. Friends can use theirs, even another release."
            : hasTorrent
              ? "It plays from your PC. Friends without it download the torrent, and if your file is the torrent's exact file, they get it from you too."
              : "Friends pick their own copy of it. Add a torrent too, and friends without one can download it."}
        </p>
      </div>
      {hasTorrent && (
        <label className="check">
          <input type="checkbox" checked={rights} onChange={(e) => setRights(e.target.checked)} />I have the rights to share
          and watch this.
        </label>
      )}
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
      <div className="actions">
        <button type="submit" className="btn btn-pri" disabled={busy}>
          {busy ? (hasTorrent ? "Finding the files…" : "Reading your file…") : hasTorrent || !own ? "Open torrent" : "Play for everyone"}
        </button>
      </div>
    </form>
  );
}
