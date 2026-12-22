import type { TitleCard } from "@backrow/shared";
import type { Category } from "./catalog";

// Where the person was while browsing, so leaving a party brings them back there. A room is a page
// of its own, so it's noted as the browsing page goes, for as long as the window is open.

export type View = Category | "library";

export interface Place {
  view: View;
  search: string;
  /** The title that was open, and how far down its page. */
  open: TitleCard | null;
  openTop: number;
  /** How far down the page behind it: in pixels, and by the first row in view (rows above it can change height). */
  top: number;
  row: { key: string; top: number } | null;
  /** How far each row was scrolled sideways. */
  strips: Record<string, number>;
  /** The big picture on top, which is otherwise a new one each time. */
  featured: { key: string; card: TitleCard } | null;
}

const KEY = "backrow.place";

export function savedPlace(): Place | null {
  try {
    return JSON.parse(sessionStorage.getItem(KEY) ?? "null") as Place | null;
  } catch {
    return null;
  }
}

/** Notes the place as it is on the page now. */
export function savePlace(at: Pick<Place, "view" | "search" | "open" | "featured">): void {
  const strips = [...document.querySelectorAll<HTMLElement>("[data-row]")];
  const first = strips.find((s) => s.getBoundingClientRect().bottom > 0);
  const place: Place = {
    ...at,
    openTop: document.querySelector(".title-page")?.scrollTop ?? 0,
    top: window.scrollY,
    row: first && window.scrollY > 0 ? { key: first.dataset.row!, top: first.getBoundingClientRect().top } : null,
    strips: Object.fromEntries(strips.filter((s) => s.scrollLeft > 0).map((s) => [s.dataset.row!, s.scrollLeft])),
  };
  try {
    sessionStorage.setItem(KEY, JSON.stringify(place));
  } catch {
    // Storage full or blocked: browsing starts at the top again.
  }
}

/** Pictures and rows arriving move the page for this long at most. */
const SETTLE_MS = 5000;

/** Scrolls back to a place, and holds it there while the page fills in, until the person moves it. Returns a stop. */
export function returnTo({ top, row }: Place): () => void {
  if (top <= 0) return () => undefined;
  const go = () => {
    const strip = row && [...document.querySelectorAll<HTMLElement>("[data-row]")].find((s) => s.dataset.row === row.key);
    window.scrollTo(0, strip ? window.scrollY + strip.getBoundingClientRect().top - row.top : top);
  };
  const filling = new ResizeObserver(go);
  filling.observe(document.body);
  const stop = () => {
    filling.disconnect();
    window.clearTimeout(timer);
    for (const type of ["wheel", "pointerdown", "keydown"]) window.removeEventListener(type, onMove);
  };
  // Moving about in the title's own page leaves the one behind it alone.
  const onMove = (e: Event) => (e.target as Element).closest?.("dialog") || stop();
  const timer = window.setTimeout(stop, SETTLE_MS);
  for (const type of ["wheel", "pointerdown", "keydown"]) window.addEventListener(type, onMove);
  return stop;
}
