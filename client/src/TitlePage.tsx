import { useEffect, useMemo, useRef, useState } from "react";
import { imageUrl, type Episode, type PlaybackSource, type TitleCard, type TitleDetails } from "@backrow/shared";
import { useBackButton } from "./backButton";
import { TitleName } from "./BrowsePage";
import { episodeToPlay, lastEpisode } from "./catalog";
import { api } from "./desktop";
import { Episodes } from "./Episodes";
import { episodeCode, savePlaying, type PlayingTitle, type Watch } from "./playing";
import { useScrollLock } from "./scrollLock";
import { SourceSheet } from "./SourceSheet";
import { movieKey, saveCopy } from "./ownCopies";
import { startAgain } from "./sessions";
import { message } from "./subtitles";
import { Icon } from "./ui";

/** A movie or show, over the browse page: what it is, its episodes, and starting a party with a file of it. */
export function TitlePage({
  card,
  top,
  onClose,
}: {
  card: TitleCard;
  /** How far down to be on the page, coming back to it. */
  top: number;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [details, setDetails] = useState<TitleDetails | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => dialog.current?.showModal(), []);
  // The page is long enough to scroll once the details are in.
  const returned = useRef(false);
  useEffect(() => {
    if (!details || returned.current) return;
    returned.current = true;
    dialog.current?.scrollTo(0, top);
  }, [details, top]);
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
    setWatch({ type: card.type, id: e.id, title: `${card.name} ${episodeCode(e)}`, show: { id: card.id, name: card.name } });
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
          title={
            next
              ? { type: card.type, id: null, title: card.name, show: { id: card.id, name: card.name }, from: null }
              : { type: card.type, id: card.id, title: withYear(shown), from: null }
          }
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
      {watch && <SourceSheet watch={watch} onPlay={(source) => startAgain({ source, positionSec: 0 })} onClose={() => setWatch(null)} />}
    </dialog>
  );
}

/** "Charade (1963)" */
const withYear = (card: TitleCard) => (card.year ? `${card.name} (${card.year.slice(0, 4)})` : card.name);

/** Plays the title from an addon, or picks a file on this PC and opens a room with it; friends then pick their own copies. */
function StartParty({
  episode,
  title,
  onPlay,
}: {
  episode: Episode | null;
  title: PlayingTitle;
  onPlay: (() => void) | null;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const aboutId = title.id ?? title.show?.id;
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
        // From a show's page it could be any episode; the file's name says which.
        ...(aboutId && { about: { type: title.type, id: aboutId } }),
      };
      saveCopy(movieKey(source)!, { id: copy.id, delaySec: 0 });
      savePlaying(source, title);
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
