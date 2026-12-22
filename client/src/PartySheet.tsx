import { useEffect, useRef, useState, type FormEvent } from "react";
import { isRoomCode, MAX_NAME_LENGTH, type SessionSummary } from "@backrow/shared";
import { useBackButton } from "./backButton";
import { api } from "./desktop";
import { movieName } from "./format";
import { parseInviteLink, saveHostKey, saveName, savedName } from "./identity";
import { createRoom } from "./roomClient";
import { useScrollLock } from "./scrollLock";
import { StartAgain, partyLine } from "./SessionPage";
import { canRejoin, rejoinPath, startNeedsRights } from "./sessions";
import { message } from "./subtitles";
import { Icon } from "./ui";

/** The sheet lists this many parties until the person asks for all of them. */
const SESSIONS_SHOWN = 4;

/** Into a party: a friend's by its invite link, one from before, or an empty room to load a movie in. */
export function PartySheet({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState(savedName);
  const [link, setLink] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  useEffect(() => dialog.current?.showModal(), []);
  useBackButton(onClose);
  useScrollLock();

  function joinRoom(event: FormEvent) {
    event.preventDefault();
    const parsed = parseInviteLink(link.trim());
    if (!parsed || !isRoomCode(parsed.code) || !parsed.token) {
      return setError("That doesn't look like a BackRow invite link.");
    }
    // Without a name, the room asks for one.
    if (name.trim()) saveName(name.trim());
    location.assign(`/r/${parsed.code}#t=${parsed.token}`);
  }

  async function startEmpty() {
    if (name.trim()) saveName(name.trim());
    setCreating(true);
    setError(null);
    try {
      const room = await createRoom();
      saveHostKey(room.code, room.hostKey);
      location.assign(`/r/${room.code}#t=${room.inviteToken}`);
    } catch (e) {
      setError(`Couldn't start a party: ${message(e)}`);
      setCreating(false);
    }
  }

  return (
    <dialog ref={dialog} className="sheet party-sheet" aria-labelledby="party-title" onClose={onClose}>
      <button className="icon-btn sheet-close" aria-label="Close" onClick={onClose}>
        {Icon.close}
      </button>
      <section>
        <h2 id="party-title">Join a party</h2>
        <form onSubmit={joinRoom}>
          <div className="field">
            <label htmlFor="invite">Invite link</label>
            <div className="joined">
              <input
                id="invite"
                className="input"
                autoFocus
                value={link}
                placeholder="Paste the link a friend sent you"
                onChange={(e) => setLink(e.target.value)}
              />
              <button type="submit" className="btn btn-pri" disabled={!link.trim()}>
                Join
              </button>
            </div>
          </div>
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
        </form>
        {error && (
          <p className="alert" role="alert">
            {error}
          </p>
        )}
      </section>
      <PastSessions />
      <section>
        <div className="row">
          <div>
            <b>Start an empty party</b>
            <p>Load a torrent, a video link or a movie on your PC once you're in.</p>
          </div>
          <button className="btn btn-out" disabled={creating} onClick={() => void startEmpty()}>
            {creating ? "Opening…" : "Start"}
          </button>
        </div>
      </section>
    </dialog>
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
