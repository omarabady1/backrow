import { SAME_TIMING, type CopyTiming } from "@backrow/shared";

/** What the <video> plays: a file as it is, or the app's conversion of it. */
export type PlayerMedia =
  | { kind: "direct"; url: string }
  | {
      kind: "convert";
      /** Identifies the file, so the same media isn't reloaded. */
      key: string;
      /** The converted stream (fragmented MP4) starting at a time in the movie. */
      url: (startSec: number) => string;
      /** Its MediaSource type, from mediaSourceType(). */
      type: string;
      durationSec: number;
    };

/** Stop reading a conversion this far ahead of the playhead; FFmpeg and the torrent wait too. */
const MAX_AHEAD_SEC = 90;
/** On a full buffer, wait this long for the playhead to move on before trying again. */
const FULL_RETRY_MS = 500;
/** A conversion that keeps failing at the same spot is tried this many times, waiting longer each time. */
const MAX_FAILURES = 4;
const RETRY_BASE_MS = 1000;
/** Files can claim to be a little longer than their picture: nothing to load this near the end isn't a failure. */
const NEAR_END_SEC = 30;

/**
 * The room's view of the <video>: the movie's time and length, and seeking. Files the player
 * reads as they are play from their URL. Converted files are fed through a MediaSource: the
 * converter keeps the movie's timestamps, so each stream lands at its true place in the buffer.
 * A seek outside what's loaded starts a new stream there; earlier parts stay loaded.
 *
 * Times here are the room's, unless they say "file". A person's own copy of the movie can run
 * on a slightly different clock (a different release: see CopyTiming); the player maps between
 * the two, so the rest of the app only deals in the room's time.
 */
export class Player {
  private media: PlayerMedia | null = null;
  private feed: Feed | null = null;
  private attached: HTMLVideoElement | null = null;
  private timing: CopyTiming = SAME_TIMING;

  private failureListener: ((reason: string | null) => void) | null = null;

  constructor(private readonly ref: { readonly current: HTMLVideoElement | null }) {}

  /** Hears why a converted file can't be played, and null once it can again. Returns how to stop. */
  listenForFailure(listener: (reason: string | null) => void): () => void {
    this.failureListener = listener;
    return () => {
      if (this.failureListener === listener) this.failureListener = null;
    };
  }

  get video(): HTMLVideoElement | null {
    const video = this.ref.current;
    if (video && video !== this.attached) this.attached = video;
    return video;
  }

  /** Where the movie is, in the room's time. */
  get time(): number {
    return this.toRoom(this.fileTime);
  }

  /** Where this copy's file is (for subtitles read out of the file itself). */
  get fileTime(): number {
    return this.video?.currentTime ?? 0;
  }

  /** The movie's length, in the room's time. */
  get duration(): number {
    const d = this.fileDuration;
    return d > 0 ? this.toRoom(d) : 0;
  }

  private get fileDuration(): number {
    if (this.media?.kind === "convert") return this.media.durationSec;
    const d = this.video?.duration ?? 0;
    return Number.isFinite(d) ? d : 0;
  }

  /** How this copy lines up with the room (SAME_TIMING for the room's own file). */
  setTiming(timing: CopyTiming): void {
    this.timing = timing;
  }

  /** Whether the room is at a time before this copy's file starts (a copy held back at the start). */
  beforeStart(roomSec: number): boolean {
    return this.toFile(roomSec) < 0;
  }

  /** Plays at this speed relative to the room (1 keeps pace; drift correction nudges it). */
  setRate(rate: number): void {
    const video = this.video;
    if (video) video.playbackRate = rate * this.timing.scale;
  }

  private toFile(roomSec: number): number {
    return roomSec * this.timing.scale - this.timing.delaySec;
  }

  private toRoom(fileSec: number): number {
    return (fileSec + this.timing.delaySec) / this.timing.scale;
  }

  get seeking(): boolean {
    return Boolean(this.video?.seeking);
  }

  setMedia(media: PlayerMedia | null): void {
    const video = this.video;
    if (!video || sameMedia(media, this.media)) return;
    this.media = media;
    this.feed?.close();
    this.feed = null;
    if (!media) {
      video.removeAttribute("src");
      video.load();
    } else if (media.kind === "direct") {
      video.src = media.url;
    } else {
      this.feed = new Feed(video, media, (reason) => this.failureListener?.(reason));
    }
  }

  /** Loads the same file again from scratch, at a time in the room's movie. */
  retry(roomSec: number): void {
    const media = this.media;
    this.setMedia(null);
    this.setMedia(media);
    this.seek(roomSec);
  }

  /** Moves to a time in the room's movie. */
  seek(roomSec: number): void {
    const video = this.video;
    if (!video || !this.media) return;
    const sec = Math.max(0, this.toFile(roomSec));
    video.currentTime = sec;
    if (this.feed && !isLoaded(video, sec)) this.feed.load(sec);
  }

  /** Keeps a converted file loading at the playhead (called every tick). */
  keepLoading(): void {
    const video = this.video;
    if (!video || !this.feed || !this.feed.wantsMore()) return;
    const t = video.currentTime;
    if (!isLoaded(video, t) && t < this.fileDuration - 0.5) this.feed.load(t);
  }

  /** Seconds of the room's movie loaded ahead of the playhead. */
  bufferedAhead(): number {
    return this.video ? bufferedAhead(this.video) / this.timing.scale : 0;
  }

  /**
   * Whether this copy can start playing without stalling soon. A converted file loads ahead
   * while paused, so it waits for wantedSec buffered. A file played as it is loads at the
   * browser's pace: while paused, the browser stops after a short stretch (about 20 s) and
   * resumes once playing, so it is ready when the browser expects to play through.
   */
  readyToStart(wantedSec: number): boolean {
    const video = this.video;
    if (!video || !this.media) return false;
    if (this.loadedToEnd()) return true;
    // A very high-quality file fills the player's memory with less than that; it can't load more until it plays.
    if (this.feed) return this.bufferedAhead() >= wantedSec || this.feed.full;
    return video.readyState >= HTMLMediaElement.HAVE_ENOUGH_DATA;
  }

  /** Whether everything from the playhead to the end is loaded. */
  loadedToEnd(): boolean {
    const d = this.duration;
    return d > 0 && this.time + this.bufferedAhead() >= d - 0.5;
  }
}

function isLoaded(video: HTMLVideoElement, sec: number): boolean {
  for (let i = 0; i < video.buffered.length; i++) {
    if (video.buffered.start(i) <= sec + 0.1 && sec <= video.buffered.end(i) - 0.5) return true;
  }
  return false;
}

function sameMedia(a: PlayerMedia | null, b: PlayerMedia | null): boolean {
  if (!a || !b) return a === b;
  if (a.kind === "direct" && b.kind === "direct") return a.url === b.url;
  if (a.kind === "convert" && b.kind === "convert") return a.key === b.key;
  return false;
}

function bufferedAhead(video: HTMLVideoElement): number {
  const t = video.currentTime;
  for (let i = 0; i < video.buffered.length; i++) {
    if (video.buffered.start(i) <= t + 0.5 && video.buffered.end(i) >= t) return video.buffered.end(i) - t;
  }
  return 0;
}

/** A failure that trying again can't fix. */
class PermanentError extends Error {}

/** One converted file feeding a MediaSource, one stream at a time. */
class Feed {
  private readonly source = new MediaSource();
  private readonly url: string;
  private buffer: SourceBuffer | null = null;
  private stream: AbortController | null = null;
  /** Counts streams; an older stream stops at its next chunk. */
  private generation = 0;
  private closed = false;
  private reading = false;
  /** The player's memory is full of video still to be watched. */
  full = false;
  /** Failures in a row; MAX_FAILURES means it gave up (a seek still tries the new spot once). */
  private failures = 0;
  private retryAt = 0;

  constructor(
    private readonly video: HTMLVideoElement,
    private readonly media: Extract<PlayerMedia, { kind: "convert" }>,
    private readonly onFailure: (reason: string | null) => void,
  ) {
    this.url = URL.createObjectURL(this.source);
    video.src = this.url;
    this.source.addEventListener(
      "sourceopen",
      () => {
        if (this.closed) return;
        this.source.duration = media.durationSec;
        try {
          this.buffer = this.source.addSourceBuffer(media.type);
        } catch {
          return this.failed(new PermanentError("This PC can't play this kind of video."));
        }
        this.load(video.currentTime);
      },
      { once: true },
    );
  }

  /** Starts streaming from startSec, replacing the stream in progress. */
  load(startSec: number): void {
    if (!this.buffer || this.closed) return;
    const generation = ++this.generation;
    this.stream?.abort();
    const stream = (this.stream = new AbortController());
    this.reading = true;
    this.full = false;
    void this.run(Math.max(0, startSec), generation, stream.signal)
      .catch((error: unknown) => {
        if (generation === this.generation && !this.closed) this.failed(error);
      })
      .finally(() => {
        if (generation === this.generation) this.reading = false;
      });
  }

  /** Whether to start a stream if the playhead's spot isn't loaded: none is running, or due for a retry. */
  wantsMore(): boolean {
    return !this.reading && this.failures < MAX_FAILURES && performance.now() >= this.retryAt;
  }

  private failed(error: unknown): void {
    this.failures = error instanceof PermanentError ? MAX_FAILURES : Math.min(MAX_FAILURES, this.failures + 1);
    this.retryAt = performance.now() + RETRY_BASE_MS * 2 ** (this.failures - 1);
    if (this.failures === MAX_FAILURES) this.onFailure(error instanceof Error ? error.message : String(error));
  }

  private worked(): void {
    if (this.failures === 0) return;
    if (this.failures === MAX_FAILURES) this.onFailure(null);
    this.failures = 0;
    this.retryAt = 0;
  }

  close(): void {
    this.closed = true;
    this.generation++;
    this.stream?.abort();
    URL.revokeObjectURL(this.url);
  }

  private async run(startSec: number, generation: number, signal: AbortSignal): Promise<void> {
    const buffer = this.buffer!;
    const current = () => generation === this.generation && !this.closed;
    await idle(buffer);
    if (!current()) return;
    // A new stream starts with its own header; drop any half-appended fragment of the last one.
    if (this.source.readyState === "open") buffer.abort();
    const res = await fetch(this.media.url(startSec), { signal });
    // 501: this PC has no way to convert it, so trying again won't help.
    if (res.status === 501) throw new PermanentError(await res.text());
    if (!res.ok || !res.body) throw new Error(await res.text());
    const reader = res.body.getReader();
    try {
      for (;;) {
        // Let the playhead catch up before reading more.
        while (current() && bufferedAhead(this.video) > MAX_AHEAD_SEC) await sleep(1000);
        if (!current()) return;
        const { done, value } = await reader.read();
        if (done || !current()) {
          if (done && current()) {
            // FFmpeg reached the end of the movie. (A later seek's append reopens the source.)
            await idle(buffer);
            if (!current()) return;
            // FFmpeg stopped without getting anywhere: the file is damaged here, or can't be converted.
            if (!isLoaded(this.video, startSec) && startSec < this.media.durationSec - NEAR_END_SEC) {
              throw new Error("The video couldn't be converted for this PC.");
            }
            if (this.source.readyState === "open") this.source.endOfStream();
          }
          return;
        }
        await this.append(value, current);
        if (this.failures > 0 && isLoaded(this.video, startSec)) this.worked();
      }
    } finally {
      reader.cancel().catch(() => undefined);
    }
  }

  private async append(chunk: Uint8Array<ArrayBuffer>, current: () => boolean): Promise<void> {
    const buffer = this.buffer!;
    for (;;) {
      await idle(buffer);
      if (!current()) return;
      try {
        buffer.appendBuffer(chunk);
        await idle(buffer);
        this.full = false;
        return;
      } catch (error) {
        if (!(error instanceof DOMException && error.name === "QuotaExceededError")) throw error;
        // The browser drops what's been watched to make room, so this is all still ahead: wait for it to play.
        this.full = true;
        await sleep(FULL_RETRY_MS);
      }
    }
  }
}

function idle(buffer: SourceBuffer): Promise<void> {
  if (!buffer.updating) return Promise.resolve();
  return new Promise((resolve) => buffer.addEventListener("updateend", () => resolve(), { once: true }));
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
