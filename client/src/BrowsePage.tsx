import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { MAX_SEARCH_LENGTH, imageUrl, type CatalogRow, type SearchResults, type TitleCard } from "@backrow/shared";
import { AddonsSheet } from "./AddonsSheet";
import { useBackButton } from "./backButton";
import { categoryRows, kindName, rowTitle, type Category } from "./catalog";
import { api } from "./desktop";
import { LibraryView } from "./LibraryView";
import { PartySheet } from "./PartySheet";
import { returnTo, savedPlace, savePlace, type Place, type View } from "./place";
import { message } from "./subtitles";
import { TitlePage } from "./TitlePage";
import { Icon, Mark } from "./ui";

/** Search runs once typing rests this long. */
const SEARCH_WAIT_MS = 350;
/** The big picture on top is one of this many titles from the first list. */
const FEATURED_FROM = 10;

const CATEGORIES: { id: Category; name: string; none: string }[] = [
  { id: "home", name: "Home", none: "There's nothing to browse yet. Turn on Cinemeta or add another addon." },
  { id: "movies", name: "Movies", none: "None of your addons has movie lists." },
  { id: "shows", name: "Shows", none: "None of your addons has show lists." },
  { id: "anime", name: "Anime", none: "None of your addons has anime lists." },
];

/**
 * The app's main screen. Finding a movie or show: rows of posters from the installed addons, and search. A title opens
 * over this page, so closing it comes back to the same spot, and so does leaving a party.
 */
export function BrowsePage() {
  // Where the person was before a party. It counts until they move on.
  const [place, setPlace] = useState(savedPlace);
  const [openTop, setOpenTop] = useState(place?.openTop ?? 0);
  const [lists, setLists] = useState<{ rows: CatalogRow[]; failed: string[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<TitleCard | null>(place?.open ?? null);
  const [managing, setManaging] = useState(false);
  const [joining, setJoining] = useState(false);
  const [view, setView] = useState<View>(place?.view ?? "home");
  const [input, setInput] = useState(place?.search ?? "");
  const featured = useRef<Place["featured"]>(null);
  const { query, results, searchError } = useSearch(input);
  const searchRef = useRef<HTMLInputElement>(null);

  const load = useCallback(() => {
    api()
      .catalogs()
      .then(
        (found) => {
          setLists(found);
          setError(null);
        },
        (e: unknown) => setError(message(e)),
      );
  }, []);
  useEffect(load, [load]);

  // The page is full once the lists are in; until then there's nowhere to scroll to.
  const loaded = lists !== null;
  useEffect(() => (place && loaded ? returnTo(place) : undefined), [place, loaded]);
  useEffect(() => {
    const note = () => savePlace({ view, search: input, open, featured: featured.current });
    window.addEventListener("pagehide", note);
    return () => window.removeEventListener("pagehide", note);
  }, [view, input, open]);

  const show = (next: View) => {
    setInput("");
    if (next !== view) setPlace(null);
    setView(next);
    window.scrollTo(0, 0);
  };

  // Back closes what's open first (titles and sheets handle their own), then the search, then goes to Home.
  useBackButton(() => {
    if (input) setInput("");
    else if (view !== "home") show("home");
  });

  const category = view === "library" ? null : CATEGORIES.find((c) => c.id === view)!;
  const rows = useMemo(() => (view === "library" ? [] : categoryRows(lists?.rows ?? [], view)), [lists, view]);
  const severalAddons = new Set(rows.map((r) => r.addonId)).size > 1;

  return (
    <div className="browse">
      <header className="bar browse-bar">
        <Mark />
        <nav className="browse-nav" aria-label="Browse">
          {CATEGORIES.map(({ id, name }) => (
            <button key={id} aria-current={view === id && !input.trim() ? "page" : undefined} onClick={() => show(id)}>
              {name}
            </button>
          ))}
        </nav>
        <div className="browse-search" role="search">
          {Icon.search}
          <input
            ref={searchRef}
            className="input"
            type="text"
            aria-label="Search movies and shows"
            placeholder="Search movies and shows"
            value={input}
            maxLength={MAX_SEARCH_LENGTH}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setInput("")}
          />
          {input && (
            <button
              className="icon-btn"
              aria-label="Clear search"
              onClick={() => {
                setInput("");
                searchRef.current?.focus();
              }}
            >
              {Icon.close}
            </button>
          )}
        </div>
        <div className="end">
          <button className="btn btn-pri" onClick={() => setJoining(true)}>
            Join party
          </button>
          <button className="btn btn-out" onClick={() => setManaging(true)}>
            Addons
          </button>
          <button
            className="icon-btn"
            aria-label="Downloads and settings"
            title="Downloads and settings"
            aria-current={view === "library" ? "page" : undefined}
            onClick={() => show("library")}
          >
            {Icon.settings}
          </button>
        </div>
      </header>

      <main>
        {input.trim() ? (
          <SearchView query={query} results={results} error={searchError} onOpen={setOpen} />
        ) : !category ? (
          <LibraryView />
        ) : (
          <>
            {rows[0] && (
              <Featured
                key={rowKey(rows[0])}
                row={rows[0]}
                kept={place?.featured?.key === rowKey(rows[0]) ? place.featured.card : null}
                shownRef={featured}
                onOpen={setOpen}
              />
            )}
            {rows.map((row) => (
              <Row key={rowKey(row)} row={row} left={place?.strips[rowKey(row)] ?? 0} showAddon={severalAddons} onOpen={setOpen} />
            ))}
            {lists && lists.failed.length > 0 && (
              <div className="browse-note" role="status">
                <p>Couldn't reach {lists.failed.join(" and ")}.</p>
                <button className="btn btn-out" onClick={load}>
                  Try again
                </button>
              </div>
            )}
            {lists && rows.length === 0 && lists.failed.length === 0 && (
              <div className="browse-note">
                <p>{category.none}</p>
                <button className="btn btn-pri" onClick={() => setManaging(true)}>
                  Open addons
                </button>
              </div>
            )}
            {error && (
              <div className="browse-note" role="alert">
                <p>{error}</p>
                <button className="btn btn-out" onClick={load}>
                  Try again
                </button>
              </div>
            )}
          </>
        )}
      </main>

      {open && (
        <TitlePage
          key={`${open.type}|${open.id}`}
          card={open}
          top={openTop}
          onClose={() => {
            setOpenTop(0);
            setOpen(null);
          }}
        />
      )}
      {managing && <AddonsSheet onChange={load} onClose={() => setManaging(false)} />}
      {joining && <PartySheet onClose={() => setJoining(false)} />}
    </div>
  );
}

const rowKey = (row: CatalogRow) => `${row.addonId}|${row.type}|${row.id}|${row.genre ?? ""}`;

function useSearch(input: string): { query: string; results: SearchResults | null; searchError: string | null } {
  const [found, setFound] = useState<{ query: string; results: SearchResults | null; error: string | null }>({
    query: "",
    results: null,
    error: null,
  });
  const query = input.trim();
  useEffect(() => {
    if (!query) return;
    let live = true;
    const timer = window.setTimeout(() => {
      api()
        .searchTitles(query)
        .then(
          (results) => live && setFound({ query, results, error: null }),
          (e: unknown) => live && setFound({ query, results: null, error: message(e) }),
        );
    }, SEARCH_WAIT_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [query]);
  const current = found.query === query;
  return { query, results: current ? found.results : null, searchError: current ? found.error : null };
}

function SearchView({
  query,
  results,
  error,
  onOpen,
}: {
  query: string;
  results: SearchResults | null;
  error: string | null;
  onOpen: (card: TitleCard) => void;
}) {
  if (error) {
    return (
      <p className="browse-note alert" role="alert">
        {error}
      </p>
    );
  }
  if (!results) {
    return (
      <div className="browse-note" role="status">
        <span className="spinner" />
        <span className="sr-only">Searching…</span>
      </div>
    );
  }
  return (
    <>
      {results.groups.map(({ type, titles }) => (
        <section className="shelf" key={type}>
          <h2>{kindName(type)}</h2>
          <ul className="poster-grid">
            {titles.map((card) => (
              <li key={card.id}>
                <Poster card={card} onOpen={onOpen} />
              </li>
            ))}
          </ul>
        </section>
      ))}
      {results.groups.length === 0 && results.failed.length === 0 && (
        <p className="browse-note" role="status">
          Nothing found for “{query}”.
        </p>
      )}
      {results.failed.length > 0 && (
        <p className={`browse-note ${results.groups.length > 0 ? "fine" : ""}`} role="status">
          {results.failed.join(" and ")} didn't answer{results.groups.length > 0 ? "" : ", so there's nothing to show"}.
        </p>
      )}
    </>
  );
}

/** One title from the first list, large, with its backdrop. */
function Featured({
  row,
  kept,
  shownRef,
  onOpen,
}: {
  row: CatalogRow;
  /** The one from before a party, to come back to. */
  kept: TitleCard | null;
  shownRef: { current: Place["featured"] };
  onOpen: (card: TitleCard) => void;
}) {
  const [card, setCard] = useState(kept);
  useEffect(() => {
    if (card) shownRef.current = { key: rowKey(row), card };
  }, [card, row, shownRef]);
  useEffect(() => {
    if (kept) return;
    let live = true;
    api()
      .catalogPage(row, 0)
      .then(
        ({ titles }) => {
          const good = titles.slice(0, FEATURED_FROM).filter((t) => t.background && t.description);
          if (live) setCard(good[Math.floor(Math.random() * good.length)] ?? null);
        },
        () => undefined,
      );
    return () => {
      live = false;
    };
  }, [row, kept]);
  if (!card) return null;
  return (
    <section className="featured">
      <img className="backdrop" src={imageUrl(card.background!)} alt="" />
      <div className="featured-text">
        <TitleName card={card} level="h1" />
        <p>{card.description}</p>
        <button className="btn btn-pri btn-lg" onClick={() => onOpen(card)}>
          See details
        </button>
      </div>
    </section>
  );
}

/** The title's own logo when there is one, else its name. */
export function TitleName({ card, level: Heading }: { card: TitleCard; level: "h1" | "h2" }) {
  const [failed, setFailed] = useState(false);
  return (
    <Heading className="title-name">
      {card.logo && !failed ? (
        <img src={imageUrl(card.logo)} alt={card.name} onError={() => setFailed(true)} />
      ) : (
        card.name
      )}
    </Heading>
  );
}

/** A row of posters. It loads when it nears the screen, and brings more as it's scrolled. */
function Row({
  row,
  left,
  showAddon,
  onOpen,
}: {
  row: CatalogRow;
  /** How far along to begin, coming back to it. */
  left: number;
  showAddon: boolean;
  onOpen: (card: TitleCard) => void;
}) {
  const [titles, setTitles] = useState<TitleCard[]>([]);
  const [next, setNext] = useState<number | null>(0);
  const [failed, setFailed] = useState(false);
  const loading = useRef(false);
  const shelf = useRef<HTMLElement>(null);
  const strip = useRef<HTMLUListElement>(null);
  const end = useRef<HTMLLIElement>(null);

  const more = useCallback(async () => {
    if (next === null || loading.current) return;
    loading.current = true;
    try {
      const page = await api().catalogPage(row, next);
      const known = new Set(titles.map((t) => `${t.type}|${t.id}`));
      const fresh = page.titles.filter((t) => !known.has(`${t.type}|${t.id}`));
      setTitles([...titles, ...fresh]);
      // An addon that ignores "from number N on" sends the same titles forever.
      setNext(fresh.length > 0 ? page.next : null);
      setFailed(false);
    } catch {
      setFailed(true);
    } finally {
      loading.current = false;
    }
  }, [row, next, titles]);

  // The first page as the row nears the screen, later ones as the end of the strip nears its edge.
  const started = titles.length > 0;
  useEffect(() => {
    if (started && left > 0) strip.current?.scrollTo({ left, behavior: "instant" });
  }, [started, left]);
  useEffect(() => {
    const target = started ? end.current : shelf.current;
    if (!target || failed || next === null) return;
    const seen = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && void more(), {
      root: started ? strip.current : null,
      rootMargin: started ? "0px 800px" : "400px 0px",
    });
    seen.observe(target);
    return () => seen.disconnect();
  }, [started, failed, next, more]);

  const scroll = (by: 1 | -1) => strip.current?.scrollBy({ left: by * strip.current.clientWidth * 0.85, behavior: "smooth" });

  // A list with nothing in it isn't worth a row.
  if (next === null && !started) return null;
  return (
    <section className="shelf" ref={shelf}>
      <div className="shelf-head">
        <h2>
          {rowTitle(row)} {showAddon && <small>{row.addonName}</small>}
        </h2>
        <div className="shelf-arrows">
          <button className="icon-btn" aria-label={`Scroll ${rowTitle(row)} back`} onClick={() => scroll(-1)}>
            {Icon.left}
          </button>
          <button className="icon-btn" aria-label={`Scroll ${rowTitle(row)} on`} onClick={() => scroll(1)}>
            {Icon.right}
          </button>
        </div>
      </div>
      <ul className="poster-strip" ref={strip} data-row={rowKey(row)}>
        {titles.map((card) => (
          <li key={`${card.type}|${card.id}`}>
            <Poster card={card} onOpen={onOpen} />
          </li>
        ))}
        {!started && !failed && Array.from({ length: 10 }, (_, i) => <li key={i} className="poster-wait" aria-hidden="true" />)}
        {failed && (
          <li className="strip-failed">
            <p>{row.addonName} didn't answer.</p>
            <button className="btn btn-out" onClick={() => void more()}>
              Try again
            </button>
          </li>
        )}
        <li ref={end} className="strip-end" aria-hidden="true" />
      </ul>
    </section>
  );
}

function Poster({ card, onOpen }: { card: TitleCard; onOpen: (card: TitleCard) => void }) {
  const [failed, setFailed] = useState(false);
  const label = useMemo(() => (card.year ? `${card.name} (${card.year})` : card.name), [card]);
  return (
    <button className="poster" title={label} onClick={() => onOpen(card)}>
      <span className="poster-art">
        {card.poster && !failed ? (
          <img src={imageUrl(card.poster)} alt="" loading="lazy" onError={() => setFailed(true)} />
        ) : (
          <span className="poster-blank">{card.name}</span>
        )}
      </span>
      <b>{card.name}</b>
      <small className="num">{card.year ?? "\u00a0"}</small>
    </button>
  );
}
