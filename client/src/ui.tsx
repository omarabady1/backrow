import type { ReactNode } from "react";
import { lobbyStill } from "./stills";

/** The BackRow mark: the screen in red, a front row in grey, and the back row lit. */
export function Mark() {
  return (
    <span className="mark">
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <rect x="2" y="2" width="20" height="7" rx="2" fill="var(--accent)" />
        <rect x="3" y="12" width="5" height="4" rx="1.5" fill="#555" />
        <rect x="9.5" y="12" width="5" height="4" rx="1.5" fill="#555" />
        <rect x="16" y="12" width="5" height="4" rx="1.5" fill="#555" />
        <rect x="3" y="18" width="5" height="4" rx="1.5" fill="#fff" />
        <rect x="9.5" y="18" width="5" height="4" rx="1.5" fill="#fff" />
        <rect x="16" y="18" width="5" height="4" rx="1.5" fill="#fff" />
      </svg>
      <span className="mark-name">BackRow</span>
    </span>
  );
}

/** A stable hue per person, kept clear of the red that belongs to playback. */
function hueFor(id: string): number {
  let hash = 0;
  for (const ch of id) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  return 40 + (hash % 270);
}

export function Avatar({ id, name }: { id: string; name: string }) {
  const hue = hueFor(id);
  return (
    <span className="av" aria-hidden="true" style={{ background: `hsl(${hue} 28% 20%)`, color: `hsl(${hue} 70% 82%)` }}>
      {name.trim().charAt(0).toUpperCase() || "?"}
    </span>
  );
}

export function nameColor(id: string): string {
  return `hsl(${hueFor(id)} 70% 82%)`;
}

/** The lobby used outside a room: a film still across the full width, the task on a frosted panel over it. */
export function Lobby({ children }: { children: ReactNode }) {
  return (
    <div className="lobby-page">
      <figure className="still">
        <img src={lobbyStill.src} alt={lobbyStill.alt} />
        <figcaption title={lobbyStill.copyright}>{lobbyStill.film}</figcaption>
      </figure>
      <header className="bar">
        <Mark />
      </header>
      <main className="lobby">
        <section className="panel">{children}</section>
      </main>
    </div>
  );
}

export const Icon = {
  play: (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M8 5.5v13a1 1 0 0 0 1.5.86l11-6.5a1 1 0 0 0 0-1.72l-11-6.5A1 1 0 0 0 8 5.5z" />
    </svg>
  ),
  pause: (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    </svg>
  ),
  back: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
      <path d="M3 3v5h5" />
    </svg>
  ),
  forward: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M21 12a9 9 0 1 1-3-6.7L21 8" />
      <path d="M21 3v5h-5" />
    </svg>
  ),
  stop: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="6" y="6" width="12" height="12" rx="2" />
    </svg>
  ),
  fullscreen: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
    </svg>
  ),
  link: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1" />
      <path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
    </svg>
  ),
  volume: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" />
      <path d="M15.5 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11" />
    </svg>
  ),
  volumeLow: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" />
      <path d="M15.5 9a4 4 0 0 1 0 6" />
    </svg>
  ),
  muted: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 9.5v5h3.5L12 18.5v-13L7.5 9.5z" />
      <path d="M16 9.5l5 5M21 9.5l-5 5" />
    </svg>
  ),
  subtitles: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="3" y="5" width="18" height="14" rx="3" />
      <path d="M7 12.5h4M13.5 12.5H17M7 15.5h7" />
    </svg>
  ),
  chat: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z" />
    </svg>
  ),
  swap: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 8.5h15M15.5 5l3.5 3.5-3.5 3.5" />
      <path d="M20 16.5H5M8.5 13L5 16.5 8.5 20" />
    </svg>
  ),
  episodes: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 6h16M4 12h8M4 18h8" />
      <path d="M16 11.5v7l5-3.5z" />
    </svg>
  ),
  minus: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M6 12h12" />
    </svg>
  ),
  plus: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M6 12h12M12 6v12" />
    </svg>
  ),
  check: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M5 12.5l4.5 4.5L19 7.5" />
    </svg>
  ),
  settings: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 7h9M19 7h1M4 17h1M11 17h9" />
      <circle cx="16" cy="7" r="2.5" />
      <circle cx="8" cy="17" r="2.5" />
    </svg>
  ),
  search: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="11" cy="11" r="6.5" />
      <path d="M16 16l4.5 4.5" />
    </svg>
  ),
  left: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M14.5 5.5L8 12l6.5 6.5" />
    </svg>
  ),
  right: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M9.5 5.5L16 12l-6.5 6.5" />
    </svg>
  ),
  close: (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M6 6l12 12M18 6L6 18" />
    </svg>
  ),
};
