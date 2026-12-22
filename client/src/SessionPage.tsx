import { useEffect, useState } from "react";
import { formatTime, type SavedSession } from "@backrow/shared";
import { ChatLog } from "./ChatLog";
import { api } from "./desktop";
import { movieName } from "./format";
import { savedMemberId } from "./identity";
import { canRejoin, rejoinPath, startAgain, startNeedsRights } from "./sessions";
import { Lobby } from "./ui";

/** A party this PC was in: its chat to read, and the way back in (or a new start from the same spot). */
export function SessionPage({ code }: { code: string }) {
  const [session, setSession] = useState<SavedSession | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api().session(code).then(setSession, (e: Error) => setError(e.message));
  }, [code]);

  if (session === undefined && !error) return <Lobby>{null}</Lobby>;
  if (!session) {
    return (
      <Lobby>
        <div>
          <h1>Nothing saved for this party</h1>
          <p className="lede">{error ?? "It may have been removed from this PC."}</p>
        </div>
        <div className="actions">
          <a className="btn btn-out btn-lg" href="/">
            Back to browsing
          </a>
        </div>
      </Lobby>
    );
  }

  const open = canRejoin(session);
  const remove = async () => {
    if (!confirm("Remove this party and its saved chat from this PC?")) return;
    await api().removeSession(code);
    location.assign("/");
  };

  return (
    <Lobby>
      <div>
        <h1>{movieName(session.source) ?? "A party without a movie"}</h1>
        <p className="lede num">{partyLine(session)}</p>
        <p className="lede fine">
          {open
            ? "The party is still open. Rejoin to pick up with everyone where the movie is now."
            : "This party has closed. Start it again to watch from where it stopped, with a new invite link for your friends."}
        </p>
      </div>
      <div className="actions">
        {open ? (
          <a className="btn btn-pri btn-lg" href={rejoinPath(session)}>
            Rejoin
          </a>
        ) : (
          session.source && <StartAgain session={session} />
        )}
      </div>
      <section className="card chat saved-chat">
        <h2>
          Chat <small className="num">{messageCount(session.chat.length)}</small>
        </h2>
        {session.chat.length > 0 ? (
          <ChatLog messages={session.chat} />
        ) : (
          <p className="empty">Nobody wrote anything in this one.</p>
        )}
      </section>
      <p className="or">
        <a href="/">Back to browsing</a>
        <button className="btn btn-text btn-danger" onClick={() => void remove().catch((e: Error) => setError(e.message))}>
          Remove from this PC
        </button>
      </p>
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
    </Lobby>
  );
}

/** Starts the party again in a new room, after the rights confirmation where one is needed. */
export function StartAgain({ session, small }: { session: Omit<SavedSession, "chat">; small?: boolean }) {
  const needsRights = startNeedsRights(session);
  const [rights, setRights] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const start = async () => {
    setBusy(true);
    setError(null);
    try {
      await startAgain(session);
    } catch (e) {
      setError(`Couldn't start it again: ${e instanceof Error ? e.message : String(e)}`);
      setBusy(false);
    }
  };
  return (
    <div className="start-again">
      {needsRights && (
        <label className="check">
          <input type="checkbox" checked={rights} onChange={(e) => setRights(e.target.checked)} />I have the rights to share
          and watch this.
        </label>
      )}
      <button
        className={small ? "btn btn-out" : "btn btn-pri btn-lg"}
        disabled={busy || (needsRights && !rights)}
        onClick={() => void start()}
      >
        {busy ? "Opening the doors…" : small ? "Start again" : "Start again from here"}
      </button>
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** When, who else was there, and where the movie stopped. */
export function partyLine(session: Omit<SavedSession, "chat">): string {
  const self = savedMemberId(session.code);
  const others = session.people.filter((p) => p.id !== self).map((p) => p.name);
  const date = new Date(session.lastSeenAt).toLocaleString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
  return [
    date,
    others.length > 0 ? `with ${others.join(", ")}` : "just you",
    session.source && `stopped at ${formatTime(session.positionSec)}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function messageCount(n: number): string {
  return n === 1 ? "1 message" : `${n} messages`;
}
