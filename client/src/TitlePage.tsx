import { useEffect, useMemo, useRef, useState } from "react";
import { imageUrl, type Episode, type PlaybackSource, type TitleCard, type TitleDetails } from "@backrow/shared";
import { useBackButton } from "./backButton";
import { TitleName } from "./BrowsePage";
import { episodeToPlay, lastEpisode } from "./catalog";
import { api } from "./desktop";
import { useScrollLock } from "./scrollLock";
import { SourceSheet, type Watch } from "./SourceSheet";
import { movieKey, saveCopy } from "./ownCopies";
import { startAgain } from "./sessions";
import { message } from "./subtitles";
import { Icon } from "./ui";

/** A movie or show, over the browse page: what it is, its episodes, and starting a party with a file of it. */
export function TitlePage({ card, onClose }: { card: TitleCard; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [details, setDetails] = useState<TitleDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => dialog.current?.showModal(), []);
  useBackButton(onClose);
  useScrollLock();
  useEffect(() => {
    let live = true;
    api()
      .titleDetails(card.type, card.id)
      .then(
        (d) => live && setDetails(d),
        (e: unknown) => live && setError(message(e)),
      );
    return () => {
      live = false;
    };
  }, [card]);

  // What the list already said shows at once; the details fill in the rest.
  const shown: TitleCard = {
    ...card,
    background: details?.background ?? card.background,
    logo: details?.logo ?? card.logo,
    year: details?.year ?? card.year,
    description: details?.description ?? card.description,
  };
  const [watch, setWatch] = useState<Watch | null>(null);
  const next = useMemo(() => episodeToPlay(details?.episodes ?? [], lastEpisode(card.id)), [details, card]);
  const playEpisode = (e: Episode) =>
    setWatch({ type: card.type, id: e.id, title: `${card.name} ${episodeCode(e)}`, showId: card.id });
  const facts = [shown.year, details?.runtime, details?.imdbRating && `IMDb ${details.imdbRating}`].filter(Boolean);

  return (
    <dialog ref={dialog} className="title-page" aria-label={card.name} onClose={onClose}>
      {shown.background && <img className="backdrop" src={imageUrl(shown.background)} alt="" />}
      <button className="icon-btn title-close" aria-label="Close" onClick={onClose}>
        {Icon.close}
      </button>
      <div className="title-body">
        <TitleName card={shown} level="h1" />
        {facts.length > 0 && <p className="title-facts num">{facts.join(" · ")}</p>}
        {details && details.genres.length > 0 && (
          <ul className="title-genres">
            {details.genres.map((g) => (
              <li className="pill" key={g}>
                {g}
              </li>
            ))}
          </ul>
        )}
        {shown.description && <p className="title-story">{shown.description}</p>}
        {!details && !error && (
          <p className="title-facts" role="status">
            Loading the details…
          </p>
        )}
        {error && (
          <p className="alert" role="alert">
            {error}
          </p>
        )}
        <StartParty
          episode={next}
          onPlay={
            details &&
            (() => (next ? playEpisode(next) : setWatch({ type: card.type, id: card.id, title: withYear(shown) })))
          }
        />
        {details && (details.directors.length > 0 || details.cast.length > 0) && (
          <dl className="title-people">
            {details.directors.length > 0 && (
              <div>
                <dt>{details.directors.length > 1 ? "Directors" : "Director"}</dt>
                <dd>{details.directors.join(", ")}</dd>
              </div>
            )}
            {details.cast.length > 0 && (
              <div>
                <dt>Cast</dt>
                <dd>{details.cast.join(", ")}</dd>
              </div>
            )}
          </dl>
        )}
        {details && details.episodes.length > 0 && (
          <Episodes
            episodes={details.episodes}
            first={next?.season}
            onPlay={playEpisode}
          />
        )}
        {details && <p className="title-source">Details from {details.addonName}</p>}
      </div>
      {watch && <SourceSheet watch={watch} onClose={() => setWatch(null)} />}
    </dialog>
  );
}

/** "Charade (1963)": also what subtitle search looks for. */
const withYear = (card: TitleCard) => (card.year ? `${card.name} (${card.year.slice(0, 4)})` : card.name);

/** "S01E02", the way subtitle search knows episodes. */
const episodeCode = (e: Episode) => `S${String(e.season).padStart(2, "0")}E${String(e.episode).padStart(2, "0")}`;

/** Plays the title from an addon, or picks a file on this PC and opens a room with it; friends then pick their own copies. */
function StartParty({ episode, onPlay }: { episode: Episode | null; onPlay: (() => void) | null }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const start = async () => {
    setBusy(true);
    setError(null);
    try {
      const copy = await api().pickMovieFile();
      if (!copy) return setBusy(false);
      // Friends compare their copy's length with this one's.
      const media = await api()
        .mediaInfo(copy.id, 0)
        .catch(() => null);
      const source: PlaybackSource = {
        kind: "file",
        fileName: copy.name,
        fileSize: copy.size,
        durationSec: media?.durationSec ?? null,
      };
      saveCopy(movieKey(source)!, { id: copy.id, delaySec: 0 });
      await startAgain({ source, positionSec: 0 });
    } catch (e) {
      setError(`Couldn't start a party: ${message(e)}`);
      setBusy(false);
    }
  };
  return (
    <div className="title-start">
      <div className="actions">
        {onPlay && (
          <button className="btn btn-pri btn-lg" disabled={busy} onClick={onPlay}>
            {episode ? `Play S${episode.season} E${episode.episode}` : "Play"}
          </button>
        )}
        <button className={`btn btn-lg ${onPlay ? "btn-out" : "btn-pri"}`} disabled={busy} onClick={() => void start()}>
          {busy ? "Opening the doors…" : "Use a file on your PC"}
        </button>
      </div>
      <p>
        {episode ? "Play an episode from an addon, or pick one on your PC." : "Play it from an addon, or pick it on your PC."} It opens in
        a room of your own. Watch alone, or send friends the invite link at any point.
      </p>
      {error && (
        <p className="alert" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}

/** The episodes, a season at a time, beginning with the season the Play button is at. */
function Episodes({ episodes, first, onPlay }: { episodes: Episode[]; first?: number; onPlay: (episode: Episode) => void }) {
  const seasons = useMemo(() => {
    const all = [...new Set(episodes.map((e) => e.season))];
    // Season 0 is the specials; they go last.
    return [...all.filter((s) => s > 0), ...all.filter((s) => s === 0)];
  }, [episodes]);
  const [season, setSeason] = useState(first ?? seasons[0]!);
  return (
    <section className="episodes" aria-labelledby="episodes-title">
      <div className="episodes-head">
        <h2 id="episodes-title">Episodes</h2>
        {seasons.length > 1 && (
          <select className="select" aria-label="Season" value={season} onChange={(e) => setSeason(Number(e.target.value))}>
            {seasons.map((s) => (
              <option key={s} value={s}>
                {seasonName(s)}
              </option>
            ))}
          </select>
        )}
      </div>
      <ol>
        {episodes
          .filter((e) => e.season === season)
          .map((e) => (
            <EpisodeRow key={e.id} episode={e} onPlay={() => onPlay(e)} />
          ))}
      </ol>
    </section>
  );
}

const seasonName = (season: number) => (season === 0 ? "Specials" : `Season ${season}`);

function EpisodeRow({ episode, onPlay }: { episode: Episode; onPlay: () => void }) {
  const [failed, setFailed] = useState(false);
  return (
    <li>
      <span className="episode-art">
        {episode.thumbnail && !failed ? (
          <img src={imageUrl(episode.thumbnail)} alt="" loading="lazy" onError={() => setFailed(true)} />
        ) : (
          <span className="num">{episode.episode}</span>
        )}
      </span>
      <div>
        <h3>
          <span className="num">{episode.episode}.</span> {episode.name ?? `Episode ${episode.episode}`}
        </h3>
        {episode.releasedAt !== null && (
          <p className="title-facts num">
            {new Date(episode.releasedAt).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" })}
          </p>
        )}
        {episode.overview && <p className="episode-story">{episode.overview}</p>}
      </div>
      <button
        className="btn btn-out btn-sm"
        aria-label={`Play episode ${episode.episode}${episode.name ? `, ${episode.name}` : ""}`}
        onClick={onPlay}
      >
        Play
      </button>
    </li>
  );
}
