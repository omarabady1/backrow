import "@fontsource/anton/latin-400.css";
import "@fontsource-variable/schibsted-grotesk/wght.css";
import "./website.css";
import { memo, useEffect, useRef, useState, type FormEvent, type ReactNode, type RefObject } from "react";
import { ANDROID_URL, WINDOWS_URL } from "@backrow/shared";
import { barcode, roomDigits } from "./barcode";
import {
  INVITE_CODE_LENGTH,
  appLink,
  findParty,
  groupDigits,
  inviteDigits,
  linkedRoom,
  type InviteLookup,
  type InvitedRoom,
} from "./inviteCode";
import { FIRST_SECOND, Film } from "./websiteFilm";
import { HOMES, SEATS, type Home } from "./websitePeople";

const REPO = "https://github.com/omarabady1/backrow";
/** How long a chat message stays up in a room, in seconds of the film. */
const MESSAGE_SECONDS = 7;

const WINDOWS = {
  system: "Windows",
  url: WINDOWS_URL,
  about:
    "Runs on Windows 10 and 11, and updates itself. If Windows says it protected your PC, choose More info, then Run anyway. That shows because the installer isn’t signed yet.",
};
const ANDROID = {
  system: "Android",
  url: ANDROID_URL,
  about:
    "Runs on Android 8 and newer, and updates itself. Android asks whether your browser may install apps. Allow it, then press Install.",
};
/** The app for what this page is open on comes first. */
const APPS = /Android/.test(navigator.userAgent) ? ([ANDROID, WINDOWS] as const) : ([WINDOWS, ANDROID] as const);
const [OWN_APP] = APPS;

const FEATURES = [
  {
    title: "Pick a movie",
    text: "Browse for something, then open a link or torrent you have the rights to. Or everyone plays their own copy of it.",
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

/** How long the stub takes to be torn off and drop, before the browser asks about opening the app. */
const TEAR_MS = 650;

/** How long the ticket takes to come, until it only has to settle. */
const COMING_MS = 1150;

/** Whether this much of something is on screen: right now, or `once` it has been. */
function useOnScreen(ref: RefObject<Element | null>, amount: number, once = false) {
  const [on, setOn] = useState(false);
  useEffect(() => {
    const watcher = new IntersectionObserver(
      ([entry]) => {
        const there = entry!.isIntersecting;
        if (there || !once) setOn(there);
        if (there && once) watcher.disconnect();
      },
      { threshold: amount },
    );
    watcher.observe(ref.current!);
    return () => watcher.disconnect();
  }, [ref, amount, once]);
  return on;
}

/** How long a page that's still busy may keep the ticket waiting. */
const WAIT_MS = 1500;

/**
 * True soon after `when` is: once the letters are there and the browser draws without gaps. A phone
 * that's still drawing a page it just opened would skip the ticket's movement altogether.
 */
function useSteady(when: boolean) {
  const [steady, setSteady] = useState(false);
  useEffect(() => {
    if (!when) return;
    let hasLetters = false;
    void document.fonts.ready.then(() => (hasLetters = true));
    let inTime = 0;
    let began: number | null = null;
    let last = 0;
    let frame = requestAnimationFrame(function step(now) {
      began ??= now;
      inTime = now > began && now - last < 40 ? inTime + 1 : 0;
      last = now;
      if ((hasLetters && inTime >= 6) || now - began > WAIT_MS) setSteady(true);
      else frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [when]);
  return steady;
}

/**
 * The website: BackRow is an app for Windows and Android, so the site offers the downloads, and an
 * invite link or code opens the party in the app. The page itself is a small party: six homes on one film,
 * and pausing in any of them pauses all of them.
 */
export function WebsitePage({ room }: { room: InvitedRoom | null }) {
  const [second, setSecond] = useState(FIRST_SECOND);
  const [playing, setPlaying] = useState(true);
  /** Which home paused it, or null for the big button. */
  const [pausedFrom, setPausedFrom] = useState<string | null>(null);
  const rooms = useRef<HTMLDivElement>(null);
  const roomsShow = useOnScreen(rooms, 0);
  /** The film rests while the ticket moves, so that a phone has time for that. */
  const [ticketMoves, setTicketMoves] = useState(room !== null);

  const toggle = (place: string | null) => {
    setPlaying(!playing);
    setPausedFrom(place);
  };
  const paused = pausedFrom ? `Paused from the ${pausedFrom}` : "Paused";

  return (
    <div className="site" id="top">
      <Film playing={playing && roomsShow && !ticketMoves} onSecond={setSecond} />
      <header className="site-bar">
        <a href="#top" className="site-brand">
          <Mark screen="#c81e27" back="#7d3a3c" front="#fff" />
          BackRow
        </a>
        <nav>
          <a href="#how">How it works</a>
          <a href="#install">Installing</a>
          {!room && <a href="#code">Use a code</a>}
        </nav>
      </header>

      <main>
        {room && <InviteTicket room={room} onMoves={setTicketMoves} />}

        <div className="site-split" ref={rooms}>
          <div className="site-headline">
            <Headline as={room ? "h2" : "h1"}>
              Movie night,
              <br />
              your place
              <br />
              &amp; theirs
            </Headline>
            <div className="site-actions">
              {!room && (
                <div>
                  {APPS.map((app) => (
                    <a key={app.system} className={app === OWN_APP ? "site-btn" : "site-btn is-dark"} href={app.url}>
                      Download for {app.system}
                    </a>
                  ))}
                </div>
              )}
              <p>One movie, the same moment, wherever each of you is sitting.</p>
            </div>
          </div>

          {HOMES.map((home) => (
            <Room
              key={home.place}
              home={home}
              playing={playing}
              pausedHere={!playing && pausedFrom === home.place}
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

        {!room && <CodeTicket onMoves={setTicketMoves} />}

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
          {APPS.map((app) => (
            <div key={app.system}>
              <a className="site-btn is-light" href={app.url}>
                Download for {app.system}
              </a>
              <p>{app.about}</p>
            </div>
          ))}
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

interface RoomProps {
  home: Home;
  playing: boolean;
  pausedHere: boolean;
  talking: boolean;
  onPress: () => void;
}

function Room({ home, playing, pausedHere, talking, onPress }: RoomProps) {
  return (
    <button
      className="site-room"
            onClick={onPress}
      aria-label={`${playing ? "Pause" : "Play"} from the ${home.place}`}
    >
      <svg viewBox="0 0 320 240" preserveAspectRatio="xMidYMax meet" aria-hidden="true">
        <path d="M-800 204 h1920 v36 h-1920z" fill="#1f090d" />
        <circle cx="160" cy="75" r="190" fill="url(#film-glow)" />
        <path d="M60 16 h200 v118 h-200z" fill="#000" />
        <use href="#film" transform="translate(67.5 22) scale(.578)" />
        {home.shapes.map((shape) => (
          <path key={shape.d} {...shape} />
        ))}
        <g className={pausedHere ? "site-paused is-on" : "site-paused"}>
          <circle cx="160" cy="72" r="26" fill="#fff" />
          <path d="M150 60h7v24h-7z M163 60h7v24h-7z" fill="#2a070b" />
        </g>
      </svg>
      <span className={talking ? "site-message is-on" : "site-message"}>
        <b>{clock(home.saysAt)}</b> {home.says}
      </span>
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

function Headline({ as: Tag, className, id, children }: { as: "h1" | "h2"; className?: string; id?: string; children: ReactNode }) {
  return (
    <Tag className={className} id={id}>
      {children}
    </Tag>
  );
}

interface TicketProps {
  id?: string;
  title: ReactNode;
  titleAs: "h1" | "h2";
  number: string;
  /** What the barcode says, an even number of digits. */
  digits: string;
  /** Torn off, the stub drops, and `after` is in its place. */
  torn: boolean;
  /** Told when it starts moving, and when it has. */
  onMoves: (moves: boolean) => void;
  stub: ReactNode;
  after: ReactNode;
}

/**
 * The ticket. As in the phone app it slides out from under the edge above it once it's on screen,
 * and its stub folds out along the tear.
 */
function Ticket({ id, title, titleAs, number, digits, torn, onMoves, stub, after }: TicketProps) {
  const place = useRef<HTMLElement>(null);
  const out = useSteady(useOnScreen(place, 0.35, true));
  useEffect(() => {
    if (!out) return;
    onMoves(true);
    const done = setTimeout(() => onMoves(false), COMING_MS);
    return () => clearTimeout(done);
  }, [out, torn, onMoves]);
  return (
    <section
      id={id}
      ref={place}
      className={`site-ticket${out ? " is-out" : ""}${torn ? " is-torn" : ""}`}
      aria-labelledby="ticket-title"
    >
      <div className="site-ticket-whole">
        <div className="site-ticket-main">
          <div className="site-ticket-paper">
            <p className="site-ticket-edge" aria-hidden="true">
              Admit one
            </p>
            <div>
              <p className="site-ticket-top" aria-hidden="true">
                <span>
                  <Mark screen="#c81e27" back="#7d0f17" front="#2a070b" />
                  BackRow
                </span>
                <span className="site-ticket-number">{number}</span>
              </p>
              <Headline as={titleAs} className="site-ticket-title" id="ticket-title">
                {title}
              </Headline>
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
        </div>
        <div className="site-ticket-after" role="status">
          {torn && after}
        </div>
        <div className="site-ticket-stub" inert={torn}>
          <div className="site-ticket-paper">
            {stub}
            <Barcode digits={digits} />
          </div>
        </div>
      </div>
    </section>
  );
}

/** What's left to do once the stub is off. */
function Opening({ link, children }: { link: string; children?: ReactNode }) {
  return (
    <>
      <p className="site-ticket-title">Enjoy the movie</p>
      <p>
        Opening the party in BackRow. Nothing happening? <a href={OWN_APP.url}>Download it</a>, then{" "}
        <a href={link}>open the party</a>.
      </p>
      {children}
    </>
  );
}

const openLater = (link: string) => setTimeout(() => location.assign(link), TEAR_MS);

/** A window that gets this much shorter at once made room for a keyboard, not for the address bar. */
const KEYBOARD_PX = 120;

/**
 * On a phone the ticket folds with scrolling, so one that's still half folded is scrolled open for
 * typing: when its field is entered, and again if the keyboard then takes its room from the page.
 */
function keepOpenFor(input: HTMLInputElement) {
  const ticket = input.closest("section")!;
  const open = () => {
    const isHalfFolded = ticket.getBoundingClientRect().bottom > innerHeight + 1;
    if (isHalfFolded && matchMedia("(max-width: 860px)").matches) ticket.scrollIntoView({ block: "center" });
  };
  let height = innerHeight;
  const onResize = () => {
    if (innerHeight < height - KEYBOARD_PX) open();
    height = innerHeight;
  };
  open();
  addEventListener("resize", onResize);
  input.addEventListener("blur", () => removeEventListener("resize", onResize), { once: true });
}

/** Type the code a friend sent, or paste their link, and the party opens in the app. Its number and barcode are that code. */
function CodeTicket({ onMoves }: { onMoves: (moves: boolean) => void }) {
  const [digits, setDigits] = useState("");
  const [linked, setLinked] = useState<InvitedRoom | null>(null);
  const [looking, setLooking] = useState(false);
  const [answer, setAnswer] = useState<InviteLookup | "short" | null>(null);

  const padded = digits.padEnd(INVITE_CODE_LENGTH, "0");
  const found = answer !== null && answer !== "short" && "found" in answer ? answer.found : null;

  const join = async (event: FormEvent) => {
    event.preventDefault();
    if (looking || found) return;
    if (!linked && digits.length < INVITE_CODE_LENGTH) return setAnswer("short");
    setLooking(true);
    const result = linked ? { found: appLink(linked) } : await findParty(digits);
    setLooking(false);
    setAnswer(result);
    if ("found" in result) openLater(result.found);
  };

  const startOver = () => {
    setDigits("");
    setLinked(null);
    setAnswer(null);
  };

  return (
    <Ticket
      id="code"
      titleAs="h2"
      title="Someone sent you a code?"
      number={linked ? `Room ${linked.code}` : `No. ${groupDigits(padded)}`}
      digits={linked ? roomDigits(linked.code) : padded}
      torn={found !== null}
      onMoves={onMoves}
      after={
        found && (
          <Opening link={found}>
            <button className="site-btn" onClick={startOver}>
              Use another code
            </button>
          </Opening>
        )
      }
      stub={
        <form onSubmit={(event) => void join(event)}>
          <div>
            <input
              inputMode="numeric"
              autoComplete="off"
              placeholder="0000 0000"
              aria-label="8-digit party code, or an invite link"
              aria-describedby="ticket-note"
              value={linked ? linked.code : groupDigits(digits)}
              onFocus={(event) => keepOpenFor(event.currentTarget)}
              onChange={(event) => {
                const room = linkedRoom(event.target.value);
                setLinked(room);
                // Taking a character off a pasted link takes the whole link off.
                setDigits(room || (linked && /[A-Z]/.test(event.target.value)) ? "" : inviteDigits(event.target.value));
                setAnswer(null);
              }}
            />
            <button className="site-btn" aria-disabled={looking}>
              Join them
            </button>
          </div>
          <p id="ticket-note" role="status">
            {looking
              ? "Finding the party…"
              : linked
                ? "That’s your friend’s link. Join them to open the party."
                : answer === "short"
                  ? `A code has 8 digits. This one has ${digits.length}.`
                  : answer !== null && "problem" in answer
                    ? PROBLEMS[answer.problem]
                    : "Type the 8 digits your friend sent you, or paste their link."}
          </p>
        </form>
      }
    />
  );
}

/** The ticket of someone who opened an invite link: it's already theirs. */
function InviteTicket({ room, onMoves }: { room: InvitedRoom; onMoves: (moves: boolean) => void }) {
  const [torn, setTorn] = useState(false);
  const link = appLink(room);
  return (
    <Ticket
      titleAs="h1"
      title={
        <>
          You’re in.
          <br />
          Grab a seat
        </>
      }
      number={`Room ${room.code}`}
      digits={roomDigits(room.code)}
      torn={torn}
      onMoves={onMoves}
      after={<Opening link={link} />}
      stub={
        <>
          <button
            className="site-btn"
            onClick={() => {
              setTorn(true);
              openLater(link);
            }}
          >
            Open in BackRow
          </button>
          <p>
            New here? <a href={OWN_APP.url}>Download BackRow for {OWN_APP.system}</a> and install it, then come back to this
            page and open the party.
          </p>
        </>
      }
    />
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

/** A full row at the cinema: they sit up one by one once you get there. Tap someone and they turn out to have an opinion. */
const SeatRow = memo(function SeatRow() {
  const [picked, setPicked] = useState<number | null>(null);
  const row = useRef<HTMLDivElement>(null);
  const here = useOnScreen(row, 0.5, true);
  return (
    <div className={here ? "site-seats is-here" : "site-seats"} ref={row}>
      {SEATS.map((seat, i) => (
        <div key={seat.says} className={i === (picked ?? 3) ? "is-picked" : undefined}>
          <button onClick={() => setPicked(i)} aria-label={`Friend in seat ${i + 1}`}>
            <svg viewBox="0 0 200 210" aria-hidden="true">
              <path className="site-seat-head" style={{ animationDelay: `${i * 90}ms` }} d={seat.head} />
              <path className="site-seat-back" d="M28 236 V104 q0 -44 44 -44 h56 q44 0 44 44 V236z" />
              <path className="site-seat-pad" d="M46 236 V108 q0 -30 30 -30 h48 q30 0 30 30 V236z" />
              <path
                d="M4 236 v-72 q0 -14 14 -14 h6 q14 0 14 14 v72z M162 236 v-72 q0 -14 14 -14 h6 q14 0 14 14 v72z"
                className="site-seat-arms"
              />
            </svg>
          </button>
          <p role="status">{i === picked && <span>{seat.says}</span>}</p>
        </div>
      ))}
    </div>
  );
});

/** The BackRow mark, a screen and two rows of seats, in colours for what it's on. */
function Mark({ screen, back, front }: { screen: string; back: string; front: string }) {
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
