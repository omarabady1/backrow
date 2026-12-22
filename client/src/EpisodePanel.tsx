import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import type { Episode } from "@backrow/shared";
import { api } from "./desktop";
import { Episodes } from "./Episodes";
import { message } from "./subtitles";
import { Icon } from "./ui";

/** Space on a Play button and the arrows on the season list are for them, not for the movie. */
function keepKeys(e: ReactKeyboardEvent): void {
  if ([" ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(e.key) && !e.altKey && (e.target as Element).closest("button, select")) {
    e.stopPropagation();
  }
}

/** Over the player: every season and episode of the show that's playing, to switch without leaving. */
export function EpisodePanel({
  type,
  show,
  current,
  onPlay,
  onClose,
}: {
  type: string;
  show: { id: string; name: string };
  /** The id of the episode that's playing, when it's known. */
  current: string | null;
  onPlay: (episode: Episode) => void;
  onClose: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [episodes, setEpisodes] = useState<Episode[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const { id } = show;
  useEffect(() => {
    let live = true;
    api()
      .titleDetails(type, id)
      .then(
        (details) => live && setEpisodes(details.episodes),
        (e: unknown) => live && setError(message(e)),
      );
    return () => {
      live = false;
    };
  }, [type, id]);

  useEffect(() => {
    panel.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      onClose();
    };
    const onDown = (e: PointerEvent) => {
      // The mouse's back button closes the panel by itself (backButton.ts).
      if (e.button === 3 || e.button === 4) return;
      const el = e.target as Element;
      if (!panel.current?.contains(el) && !el.closest("[data-episodes-toggle]")) onClose();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onDown);
    };
  }, [onClose]);

  return (
    <div className="episodes-panel" ref={panel} role="dialog" aria-label={`Episodes of ${show.name}`} tabIndex={-1} onKeyDown={keepKeys}>
      <div className="episodes-panel-head">
        <b>{show.name}</b>
        <button className="icon-btn" aria-label="Close episodes" onClick={onClose}>
          {Icon.close}
        </button>
      </div>
      {error ? (
        <p className="alert" role="alert">
          {error}
        </p>
      ) : !episodes ? (
        <p className="note" role="status">
          Loading the episodes…
        </p>
      ) : episodes.length === 0 ? (
        <p className="note">Your addons list no episodes for this show.</p>
      ) : (
        <Episodes
          episodes={episodes}
          first={episodes.find((e) => e.id === current)?.season}
          current={current}
          onPlay={onPlay}
        />
      )}
    </div>
  );
}
