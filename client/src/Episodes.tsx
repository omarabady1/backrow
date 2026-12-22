import { useEffect, useMemo, useRef, useState } from "react";
import { imageUrl, type Episode } from "@backrow/shared";

/** A show's episodes, a season at a time, beginning with the given season. */
export function Episodes({
  episodes,
  first,
  current = null,
  onPlay,
}: {
  episodes: Episode[];
  first?: number;
  /** The id of the episode that's playing. */
  current?: string | null;
  onPlay: (episode: Episode) => void;
}) {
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
            <EpisodeRow key={e.id} episode={e} playing={e.id === current} onPlay={() => onPlay(e)} />
          ))}
      </ol>
    </section>
  );
}

const seasonName = (season: number) => (season === 0 ? "Specials" : `Season ${season}`);

function EpisodeRow({ episode, playing, onPlay }: { episode: Episode; playing: boolean; onPlay: () => void }) {
  const [failed, setFailed] = useState(false);
  const row = useRef<HTMLLIElement>(null);
  useEffect(() => {
    const list = row.current?.parentElement;
    // Only the list moves: scrollIntoView would move the page too.
    if (playing && list) list.scrollTop += row.current!.getBoundingClientRect().top - list.getBoundingClientRect().top;
  }, [playing]);
  return (
    <li ref={row} aria-current={playing || undefined}>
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
      {playing ? (
        <span className="pill">Playing</span>
      ) : (
        <button
          className="btn btn-out btn-sm"
          aria-label={`Play episode ${episode.episode}${episode.name ? `, ${episode.name}` : ""}`}
          onClick={onPlay}
        >
          Play
        </button>
      )}
    </li>
  );
}
