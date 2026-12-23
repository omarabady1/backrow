import "@fontsource/anton/latin-400.css";
import "@fontsource-variable/schibsted-grotesk/wght.css";
import "./website.css";
import { memo, useState, type FormEvent } from "react";
import { DOWNLOAD_URL } from "@backrow/shared";
import { barcode } from "./barcode";
import { INVITE_CODE_LENGTH, appLink, findParty, groupDigits, inviteDigits, type InviteLookup } from "./inviteCode";
import { FIRST_SECOND, Film } from "./websiteFilm";
import { HOMES, SEATS, type Home } from "./websitePeople";

const REPO = "https://github.com/omarabady1/backrow-app";
/** How long a chat message stays up in a room, in seconds of the film. */
const MESSAGE_SECONDS = 7;

const FEATURES = [
  {
    title: "Pick a movie",
    text: "Browse for something, then open a link or torrent you have the rights to. Or everyone plays the copy on their own PC.",
  },
  {
    title: "Send the code",
    text: "Eight digits in the group chat. Friends type it in and they’re watching. Nobody signs up for anything.",
  },
  {
    title: "Fight over the remote",
    text: "Everyone can pause, skip back or jump ahead, and it happens on every screen at once.",
  },
  {
    title: "Talk through it",
    text: "Every chat message is stamped with its scene. Tap the time and everyone goes back there.",
  },
  {
    title: "Wait for the slow one",
    text: "If someone’s connection stalls, the movie holds until they catch up.",
  },
  {
    title: "Read it your way",
    text: "Arabic or English subtitles, in your size and with your timing. Nobody else’s screen changes.",
  },
];

const clock = (second: number) => `41:${String(second).padStart(2, "0")}`;

/**
 * The website: BackRow runs as a Windows app, so the site offers the download, and an invite link
 * or code opens the party in the app. The page itself is a small party: six homes on one film,
 * and pausing in any of them pauses all of them.
 */
export function WebsitePage({ room }: { room: { code: string; token: string | null } | null }) {
  const [second, setSecond] = useState(FIRST_SECOND);
  const [playing, setPlaying] = useState(true);
  /** Which home paused it, or null for the big button. */
  const [pausedFrom, setPausedFrom] = useState<string | null>(null);

  const toggle = (place: string | null) => {
    setPlaying(!playing);
    setPausedFrom(place);
  };
  const paused = pausedFrom ? `Paused from the ${pausedFrom}` : "Paused";

  return (
    <div className="site" id="top">
      <Film playing={playing} onSecond={setSecond} />
      <header className="site-bar">
        <a href="#top" className="site-brand">
          <Mark />
          BackRow
        </a>
        <nav>
          <a href="#how">How it works</a>
          <a href="#install">Installing</a>
          {!room && <a href="#code">Use a code</a>}
        </nav>
      </header>

      <main>
        <div className="site-split">
          <div className="site-headline">
            {room ? (
              <h1>
                You’re in.
                <br />
                Grab a seat
              </h1>
            ) : (
              <h1>
                Movie night,
                <br />
                your place
                <br />
                &amp; theirs
              </h1>
            )}
            {room ? (
              <div className="site-actions">
                <a className="site-btn" href={appLink(room)}>
                  Open in BackRow
                </a>
                <a className="site-btn is-light" href={DOWNLOAD_URL}>
                  Download for Windows
                </a>
                <p>
                  A friend invited you to room <b>{room.code}</b>. New here? Download BackRow and install it, then come back
                  to this page and open the party.
                </p>
              </div>
            ) : (
              <div className="site-actions">
                <a className="site-btn" href={DOWNLOAD_URL}>
                  Download for Windows
                </a>
                <p>One movie, the same moment, wherever each of you is sitting.</p>
              </div>
            )}
          </div>

          {HOMES.map((home) => (
            <Room
              key={home.place}
              home={home}
              playing={playing}
              talking={second >= home.saysAt && second < home.saysAt + MESSAGE_SECONDS}
              onPress={() => toggle(home.place)}
            />
          ))}

          <div className="site-remote">
            <button onClick={() => toggle(null)} aria-label={playing ? "Pause for everyone" : "Play for everyone"}>
              <svg viewBox="0 0 20 20" aria-hidden="true">
                <path d={playing ? "M4 2h4v16H4zM12 2h4v16h-4z" : "M5 2l13 8-13 8z"} fill="currentColor" />
              </svg>
            </button>
            <div>
              <p className="site-status">{playing ? `All at ${clock(second)}` : paused}</p>
              <p>
                {playing
                  ? "Tap any room to pause it. Watch the others."
                  : `All six rooms stopped at ${clock(second)}. Anyone can press play.`}
              </p>
            </div>
            {/* The clock above changes every second, so only pausing and playing are read out. */}
            <p className="site-unseen" role="status">
              {playing ? "Playing in all six rooms" : `${paused}. All six rooms stopped.`}
            </p>
          </div>
        </div>

        {!room && <CodeTicket />}

        <section id="how" className="site-features" aria-label="How it works">
          {FEATURES.map((feature) => (
            <div key={feature.title}>
              <h2>{feature.title}</h2>
              <p>{feature.text}</p>
            </div>
          ))}
        </section>

        <SeatRow />

        <section id="install" className="site-install" aria-label="Installing">
          <p>
            Runs on Windows 10 and 11, and updates itself. If Windows says it protected your PC, choose More info, then Run
            anyway. That shows because the installer isn’t signed yet.
          </p>
          <a className="site-btn is-light" href={DOWNLOAD_URL}>
            Download for Windows
          </a>
        </section>
      </main>

      <footer className="site-footer">
        <a href={REPO}>Source code</a>
        <a href={`${REPO}/blob/main/PRIVACY.md`}>Privacy</a>
        <a href={`${REPO}#code-signing-policy`}>Code signing policy</a>
        <a href={`${REPO}/blob/main/LICENSE`}>MIT license</a>
      </footer>
    </div>
  );
}

function Room({ home, playing, talking, onPress }: { home: Home; playing: boolean; talking: boolean; onPress: () => void }) {
  return (
    <button
      className="site-room"
      style={{ background: home.wall }}
      onClick={onPress}
      aria-label={`${playing ? "Pause" : "Play"} from the ${home.place}`}
    >
      <svg viewBox="0 0 320 240" preserveAspectRatio="xMidYMax meet" aria-hidden="true">
        <path d="M-800 204 h1920 v36 h-1920z" fill={home.floor} />
        <path d="M60 16 h200 v118 h-200z" fill="#2a070b" />
        <use href="#film" transform="translate(67.5 22) scale(.578)" />
        {home.shapes.map((shape) => (
          <path key={shape.d} {...shape} />
        ))}
      </svg>
      {talking && (
        <span className="site-message">
          <b>{clock(home.saysAt)}</b> {home.says}
        </span>
      )}
    </button>
  );
}

const PROBLEMS = {
  unknown: "No party has that code. Check it with your friend, or ask for a new one if the party ended.",
  "too-many": "That’s a lot of wrong codes. Wait 10 minutes, or ask your friend for the invite link.",
  offline: "BackRow couldn’t look that code up. Check your internet and try again.",
};

/** What's printed on the ticket. */
const TICKET_DETAILS = [
  ["Screen", "Yours"],
  ["Row", "Back"],
  ["Seat", "Comfiest"],
  ["Price", "Free"],
] as const;

/** The ticket: type the code a friend sent, and the party opens in the app. Its number and barcode are that code. */
function CodeTicket() {
  const [digits, setDigits] = useState("");
  const [looking, setLooking] = useState(false);
  const [answer, setAnswer] = useState<InviteLookup | "short" | null>(null);

  const padded = digits.padEnd(INVITE_CODE_LENGTH, "0");
  const number = groupDigits(padded);

  const join = async (event: FormEvent) => {
    event.preventDefault();
    if (looking) return;
    if (digits.length < INVITE_CODE_LENGTH) return setAnswer("short");
    setLooking(true);
    const result = await findParty(digits);
    setLooking(false);
    setAnswer(result);
    if ("found" in result) location.assign(result.found);
  };

  return (
    <section id="code" className="site-ticket" aria-labelledby="ticket-title">
      <div>
        <div className="site-ticket-main">
          <p className="site-ticket-edge" aria-hidden="true">
            Admit one
          </p>
          <div>
            <p className="site-ticket-top" aria-hidden="true">
              <span>
                <Mark screen="#c81e27" back="#7d0f17" front="#2a070b" />
                BackRow
              </span>
              <span className="site-ticket-number">No. {number}</span>
            </p>
            <h2 id="ticket-title">Someone sent you a code?</h2>
            <dl aria-hidden="true">
              {TICKET_DETAILS.map(([name, value]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          </div>
        </div>
        <form onSubmit={(event) => void join(event)}>
          <div>
            <input
              inputMode="numeric"
              autoComplete="off"
              placeholder="0000 0000"
              aria-label="8-digit party code"
              aria-describedby="ticket-note"
              value={groupDigits(digits)}
              onChange={(event) => {
                setDigits(inviteDigits(event.target.value));
                setAnswer(null);
              }}
            />
            <button className="site-btn" aria-disabled={looking}>
              Join them
            </button>
          </div>
          <p id="ticket-note" role="status">
            {looking ? (
              "Finding the party…"
            ) : answer === null ? (
              "Type the 8 digits your friend sent you."
            ) : answer === "short" ? (
              `A code has 8 digits. This one has ${digits.length}.`
            ) : "found" in answer ? (
              <>
                Opening the party in BackRow. Nothing happening? <a href={DOWNLOAD_URL}>Download it</a>, then{" "}
                <a href={answer.found}>open the party</a>.
              </>
            ) : (
              PROBLEMS[answer.problem]
            )}
          </p>
          <Barcode digits={padded} />
        </form>
      </div>
    </section>
  );
}

function Barcode({ digits }: { digits: string }) {
  const { bars, width } = barcode(digits);
  return (
    <svg className="site-barcode" viewBox={`0 0 ${width} 10`} preserveAspectRatio="none" aria-hidden="true">
      {bars.map((bar) => (
        <rect key={bar.x} x={bar.x} width={bar.width} height="10" fill="#2a070b" />
      ))}
    </svg>
  );
}

/** A full row at the cinema. Tap someone and they turn out to have an opinion. */
const SeatRow = memo(function SeatRow() {
  const [picked, setPicked] = useState<number | null>(null);
  return (
    <div className="site-seats">
      {SEATS.map((seat, i) => (
        <div key={seat.says} className={i === (picked ?? 3) ? "is-picked" : undefined}>
          <button onClick={() => setPicked(i)} aria-label={`Friend in seat ${i + 1}`}>
            <svg viewBox="0 0 200 210" aria-hidden="true">
              <path d={seat.head} fill="#2a070b" />
              <path className="site-seat-back" d="M28 236 V104 q0 -44 44 -44 h56 q44 0 44 44 V236z" />
              <path className="site-seat-pad" d="M46 236 V108 q0 -30 30 -30 h48 q30 0 30 30 V236z" />
              <path
                d="M4 236 v-72 q0 -14 14 -14 h6 q14 0 14 14 v72z M162 236 v-72 q0 -14 14 -14 h6 q14 0 14 14 v72z"
                fill="#7d0f17"
              />
            </svg>
          </button>
          <p role="status">{i === picked && <span>{seat.says}</span>}</p>
        </div>
      ))}
    </div>
  );
});

/** The BackRow mark, a screen and two rows of seats, in the website's colours. */
function Mark({ screen = "#fff", back = "#f3a5a0", front = "#fff" }) {
  return (
    <svg width="30" height="30" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="2" y="2" width="20" height="7" rx="2" fill={screen} />
      {[3, 9.5, 16].map((x) => (
        <rect key={x} x={x} y="12" width="5" height="4" rx="1.5" fill={back} />
      ))}
      {[3, 9.5, 16].map((x) => (
        <rect key={x} x={x} y="18" width="5" height="4" rx="1.5" fill={front} />
      ))}
    </svg>
  );
}
