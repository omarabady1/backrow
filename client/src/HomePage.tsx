import { useEffect, useState, type FormEvent } from "react";
import { isRoomCode, MAX_NAME_LENGTH, type SessionSummary } from "@backrow/shared";
import { parseInviteLink, saveHostKey, saveName, savedName } from "./identity";
import { api } from "./desktop";
import { movieName } from "./format";
import { createRoom } from "./roomClient";
import { canRejoin, rejoinPath, startNeedsRights } from "./sessions";
import { StartAgain, partyLine } from "./SessionPage";
import { Icon, Lobby } from "./ui";

/** Home lists this many parties until the person asks for all of them. */
const SESSIONS_SHOWN = 4;

export function HomePage() {
  // On first launch, the person picks where movies go before anything else.
  const [firstFolder, setFirstFolder] = useState<string | null>(null);
  useEffect(() => {
    const app = api();
    void (async () => {
      if ((await app.settings()).downloadFolder === null) setFirstFolder(await app.downloadFolder());
    })().catch(() => undefined);
  }, []);
  if (firstFolder !== null) return <FolderSetup suggested={firstFolder} onDone={() => setFirstFolder(null)} />;
  return <Home />;
}

/** First launch: where BackRow keeps movies (a Temp and a Kept folder go inside). */
function FolderSetup({ suggested, onDone }: { suggested: string; onDone: () => void }) {
  const [folder, setFolder] = useState(suggested);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const choose = async () => {
    setError(null);
    const picked = await api().chooseFolder();
    if (picked) setFolder(picked);
  };
  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      await api().updateSettings({ downloadFolder: folder });
      onDone();
    } catch (e) {
      setError(`Can't use that folder: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  };

  return (
    <Lobby>
      <div>
        <h1>Where should movies go?</h1>
        <p className="lede">
          BackRow downloads each movie into a Temp folder here while you watch. The ones you keep move to a Kept folder
          next to it.
        </p>
      </div>
      <div className="folder-pick">
        <p className="path" title={folder}>
          {folder}
        </p>
        <button className="btn btn-out" onClick={() => void choose().catch((e: Error) => setError(e.message))}>
          Choose another folder
        </button>
      </div>
      <div className="actions">
        <button className="btn btn-pri btn-lg" disabled={busy} onClick={() => void confirm()}>
          {busy ? "Setting it up…" : "Use this folder"}
        </button>
      </div>
      <p className="lede fine">You can change it later in Downloads and settings.</p>
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
    </Lobby>
  );
}

function Home() {
  const [name, setName] = useState(savedName);
  const [link, setLink] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  async function startParty(event: FormEvent) {
    event.preventDefault();
    if (!name.trim()) return setError("Pick a name first, so your friends know who's hosting.");
    saveName(name.trim());
    setCreating(true);
    setError(null);
    try {
      const room = await createRoom();
      saveHostKey(room.code, room.hostKey);
      location.assign(`/r/${room.code}#t=${room.inviteToken}`);
    } catch (e) {
      setError(`Couldn't start a party: ${e instanceof Error ? e.message : String(e)}`);
      setCreating(false);
    }
  }

  function joinRoom(event: FormEvent) {
    event.preventDefault();
    const parsed = parseInviteLink(link.trim());
    if (!parsed || !isRoomCode(parsed.code) || !parsed.token) {
      return setError("That doesn't look like a BackRow invite link.");
    }
    if (name.trim()) saveName(name.trim());
    location.assign(`/r/${parsed.code}#t=${parsed.token}`);
  }

  return (
    <Lobby>
      <div>
        <h1>Movie night, in sync</h1>
        <p className="lede">
          BackRow plays one movie for you and a few friends at exactly the same moment. Anyone can pause or skip, and
          every chat message is stamped with the scene it was about.
        </p>
      </div>

      <form onSubmit={startParty}>
        <div className="field">
          <label htmlFor="name">Your name</label>
          <input
            id="name"
            className="input"
            value={name}
            maxLength={MAX_NAME_LENGTH}
            autoComplete="nickname"
            placeholder="What friends call you"
            onChange={(e) => setName(e.target.value)}
          />
        </div>
        <div className="actions">
          <button type="submit" className="btn btn-pri btn-lg" disabled={creating}>
            {creating ? "Opening the doors…" : "Start a party"}
          </button>
          <a className="btn btn-out btn-lg" href="/browse">
            Browse movies
          </a>
        </div>
      </form>

      <p className="or">or join one</p>

      <form onSubmit={joinRoom}>
        <div className="field">
          <label htmlFor="invite">Invite link</label>
          <div className="joined">
            <input
              id="invite"
              className="input"
              value={link}
              placeholder="Paste the link a friend sent you"
              onChange={(e) => setLink(e.target.value)}
            />
            <button type="submit" className="btn btn-out">
              Join
            </button>
          </div>
        </div>
      </form>
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
      <PastSessions />
      <p className="or">
        <a href="/downloads">Downloads and settings</a>
      </p>
    </Lobby>
  );
}

/** The parties this PC was in, newest first: rejoin one that's open, or start a closed one again. */
function PastSessions() {
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [all, setAll] = useState(false);
  useEffect(() => {
    api().sessions().then(setSessions, () => undefined);
  }, []);
  if (sessions.length === 0) return null;

  const remove = async (session: SessionSummary) => {
    if (!confirm("Remove this party and its saved chat from this PC?")) return;
    await api().removeSession(session.code);
    setSessions((list) => list.filter((s) => s.code !== session.code));
  };
  return (
    <section className="sessions" aria-labelledby="sessions-title">
      <h2 id="sessions-title">Your parties</h2>
      <ul>
        {(all ? sessions : sessions.slice(0, SESSIONS_SHOWN)).map((s) => (
          <li key={s.code}>
            <a className="session-link" href={`/s/${s.code}`} title="See the chat">
              <b>{movieName(s.source) ?? "No movie yet"}</b>
              <span className="num">{partyLine(s)}</span>
            </a>
            {canRejoin(s) ? (
              <a className="btn btn-out" href={rejoinPath(s)}>
                Rejoin
              </a>
            ) : startNeedsRights(s) ? (
              <a className="btn btn-out" href={`/s/${s.code}`}>
                Start again
              </a>
            ) : (
              s.source && <StartAgain session={s} small />
            )}
            <button className="icon-btn" aria-label="Remove from this PC" title="Remove from this PC" onClick={() => void remove(s)}>
              {Icon.close}
            </button>
          </li>
        ))}
      </ul>
      {!all && sessions.length > SESSIONS_SHOWN && (
        <button className="btn btn-text" onClick={() => setAll(true)}>
          Show all {sessions.length}
        </button>
      )}
    </section>
  );
}
