import { useEffect, useRef, useState } from "react";
import {
  DRIFT_IGNORE_SEC,
  driftCorrection,
  expectedPosition,
  type PlaybackState,
} from "@backrow/shared";
import type { RoomClient } from "./roomClient";
import type { Player, PlayerMedia } from "./player";

const TICK_MS = 500;
/** Before playing, a converted file waits for this much video buffered ahead (or the whole file). */
export const READY_BUFFER_SEC = 30;
/** Report buffering only after a stall lasts this long, so short hiccups don't pause the room. */
const STALL_REPORT_MS = 2_000;
const RESEND_TICKS = 10;

/**
 * Makes the <video> follow the room: applies each new playback state, corrects drift
 * every tick, and tells the room when this player isn't ready: stalled while playing, or with
 * too little loaded while paused (see Player.readyToStart), so the room starts only when everyone can play.
 * A newly loaded movie starts by itself: the first copy that's ready presses play for the room,
 * which then waits for anyone still loading (unless the host turned that off).
 * media is what this person's copy plays from (null while it isn't available yet).
 * failed: this copy can't be played at all; the room hears so, and doesn't wait for it.
 * Returns whether the browser blocked playback until the person clicks something.
 */
export function useVideoSync(
  player: Player,
  client: RoomClient,
  playback: PlaybackState | null,
  media: PlayerMedia | null,
  failed: boolean,
): { autoplayBlocked: boolean; unblock: () => void } {
  const [autoplayBlocked, setAutoplayBlocked] = useState(false);
  const playbackRef = useRef(playback);

  // Apply each new authoritative state.
  useEffect(() => {
    playbackRef.current = playback;
    if (!playback) return;
    player.setMedia(media);
    if (!media) return;
    apply(player, playback, client.serverNow(), setAutoplayBlocked);
  }, [player, client, playback, media]);

  // Drift correction and stall reporting.
  useEffect(() => {
    let stalledSince: number | null = null;
    let reported = false;
    let failureReported = false;
    let ticks = 0;
    /** The room version this copy already pressed play for, so it presses once per new movie. */
    let autoStarted: number | null = null;
    const report = (isBuffering: boolean) => {
      reported = isBuffering;
      client.send({ type: "buffering", isBuffering });
    };

    const timer = window.setInterval(() => {
      const video = player.video;
      const state = playbackRef.current;
      if (!video || !state?.source) return;
      player.keepLoading();
      ticks++;
      if (failed) {
        // Repeated now and then, like buffering, so someone back after a while still says so.
        if (!failureReported || ticks % RESEND_TICKS === 0) client.send({ type: "buffering", isBuffering: false, failed: true });
        failureReported = true;
        return;
      }
      const stalled =
        state.status === "playing"
          ? // HAVE_FUTURE_DATA: enough to keep playing from here.
            video.readyState < HTMLMediaElement.HAVE_FUTURE_DATA && !player.loadedToEnd()
          : // Stopped, paused or waiting for others: ready once this copy can start.
            !player.readyToStart(READY_BUFFER_SEC);
      if (stalled) {
        stalledSince ??= performance.now();
        // Repeat now and then, so a reconnect (which resets it on the server) doesn't lose it.
        const due = !reported || ticks % RESEND_TICKS === 0;
        if (due && performance.now() - stalledSince >= STALL_REPORT_MS) report(true);
      } else {
        stalledSince = null;
        if (reported) report(false);
      }

      // Autoplay: a movie that was just loaded (nobody has played, paused or stopped it yet).
      if (!stalled && state.status === "idle" && state.lastAction?.kind === "source" && autoStarted !== state.version) {
        autoStarted = state.version;
        client.control("play", state.positionSec);
      }

      if (state.status !== "playing" || player.seeking) return;
      const expected = expectedPosition(state, client.serverNow());
      // A copy held back by its timing waits at its first frame until the room gets there.
      if (player.beforeStart(expected)) {
        if (!video.paused) video.pause();
        if (video.currentTime > 0.05) player.seek(0);
        return;
      }
      // A restarted conversion loads paused; carry on playing once it's there.
      if (video.paused) return void video.play().catch(() => undefined);
      const correction = driftCorrection(expected, player.time);
      if (correction.kind === "none") player.setRate(1);
      else if (correction.kind === "rate") player.setRate(correction.rate);
      else {
        player.setRate(1);
        player.seek(expected);
      }
    }, TICK_MS);

    return () => {
      window.clearInterval(timer);
      if (reported || failureReported) client.send({ type: "buffering", isBuffering: false });
    };
  }, [player, client, failed]);

  const unblock = () => {
    const state = playbackRef.current;
    setAutoplayBlocked(false);
    if (state) apply(player, state, client.serverNow(), setAutoplayBlocked);
  };

  return { autoplayBlocked, unblock };
}

function apply(
  player: Player,
  state: PlaybackState,
  serverNow: number,
  setAutoplayBlocked: (blocked: boolean) => void,
): void {
  const video = player.video;
  if (!video) return;
  const target = expectedPosition(state, serverNow);
  // While playing, small gaps are left to drift correction; when paused, everyone lands on the same frame.
  const tolerance = state.status === "playing" ? DRIFT_IGNORE_SEC : 0.01;
  if (Math.abs(player.time - target) > tolerance) player.seek(target);
  if (state.status === "playing") {
    player.setRate(1);
    if (player.beforeStart(target)) return;
    video.play().then(
      () => setAutoplayBlocked(false),
      (error: unknown) => {
        // Browsers refuse to start sound until the person has clicked on the page.
        if (error instanceof DOMException && error.name === "NotAllowedError") {
          setAutoplayBlocked(true);
        }
      },
    );
  } else {
    video.pause();
  }
}
