import { spawn, type ChildProcess } from "node:child_process";
import { TEXT_SUBTITLE_CODECS, type ConvertVideo, type MediaInfo, type SubtitleStream } from "@backrow/shared";
import { HttpError } from "./errors.js";

/** Reading a file's header can wait on the torrent, but not forever. */
const PROBE_TIMEOUT_MS = 90_000;
/** At most this many conversions at once; the oldest is stopped to make room. */
const MAX_JOBS = 3;
/** Hardware H.264 encoders to try, best first: NVIDIA, Intel, AMD, then Windows' own. */
const H264_ENCODERS = ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf"];

/**
 * Plays files Chromium can't (MKV, AC-3 or DTS sound, old codecs) by converting them
 * with FFmpeg while they download. Usually only the container and the sound change and the
 * video is copied as it is, which costs almost no CPU. Seeking restarts the conversion at
 * the new spot, so nothing has to be converted ahead of time.
 */
export class Converter {
  private readonly probes = new Map<string, Promise<MediaInfo>>();
  private readonly jobs = new Set<ChildProcess>();
  private encoder: Promise<string | null> | null = null;

  constructor(private readonly ffmpeg: string) {}

  /** What's inside the file at inputUrl. Cached per key, since the file doesn't change. */
  probe(key: string, inputUrl: string): Promise<MediaInfo> {
    let probe = this.probes.get(key);
    if (!probe) {
      probe = this.readInfo(inputUrl);
      this.probes.set(key, probe);
      probe.catch(() => this.probes.delete(key));
    }
    return probe;
  }

  /** Streams the file from startSec as fragmented MP4, which the player plays as it arrives. */
  async stream(key: string, inputUrl: string, startSec: number, video: ConvertVideo): Promise<Response> {
    const info = await this.probe(key, inputUrl);
    const audio = info.audio.find((a) => a.isDefault) ?? info.audio[0];
    const args = ["-hide_banner", "-loglevel", "error", "-nostdin"];
    if (startSec > 0) args.push("-ss", startSec.toFixed(3));
    args.push("-i", inputUrl, "-map", "0:v:0?");
    if (audio) args.push("-map", `0:${audio.index}`);

    if (video === "copy") {
      args.push("-c:v", "copy");
      // Chrome wants HEVC in MP4 tagged hvc1.
      if (info.video?.codec === "hevc") args.push("-tag:v", "hvc1");
    } else {
      const encoder = await this.h264Encoder();
      if (!encoder) throw new HttpError(501, "This PC can't convert this video so it plays");
      // Hardware encoders want 8-bit 4:2:0; cap at 1080p to keep it fast.
      args.push("-vf", "scale='min(1920,iw)':-2,format=yuv420p", "-c:v", encoder, "-b:v", "8M");
    }
    // The player expects AAC sound (see mediaSourceType); anything else is converted.
    if (audio?.codec === "aac") args.push("-c:a", "copy");
    else if (audio) args.push("-c:a", "aac", "-b:a", "192k", "-ac", "2");

    args.push(
      // Keep the file's own timestamps in every fragment (all three options are needed), so a
      // stream restarted at a seek lands at the right time in the player's buffer.
      "-copyts",
      "-avoid_negative_ts",
      "disabled",
      "-movflags",
      "frag_keyframe+empty_moov+default_base_moof+frag_discont",
      "-sn",
      "-dn",
      "-f",
      "mp4",
      "pipe:1",
    );

    const job = this.start(args);
    const out = job.stdout!;
    // Reading pauses FFmpeg when the player has enough buffered; cancelling (a seek, or the
    // player going away) stops it. After that, late output from FFmpeg is dropped.
    let open = true;
    const body = new ReadableStream<Uint8Array>(
      {
        start(controller) {
          const close = () => {
            if (!open) return;
            open = false;
            controller.close();
          };
          out.on("data", (chunk: Buffer) => {
            if (!open) return;
            controller.enqueue(new Uint8Array(chunk));
            if ((controller.desiredSize ?? 1) <= 0) out.pause();
          });
          out.once("end", close);
          out.once("error", close);
          job.once("exit", () => setImmediate(close));
        },
        pull() {
          out.resume();
        },
        cancel() {
          open = false;
          job.kill();
        },
      },
      { highWaterMark: 4 * 1024 * 1024, size: (chunk) => chunk.byteLength },
    );
    return new Response(body, { headers: { "content-type": "video/mp4", "cache-control": "no-store" } });
  }

  /** Stops every conversion (the person left the party, or the app is quitting). */
  stopAll(): void {
    for (const job of this.jobs) job.kill();
  }

  private start(args: string[]): ChildProcess {
    while (this.jobs.size >= MAX_JOBS) {
      const oldest = this.jobs.values().next().value!;
      oldest.kill();
      this.jobs.delete(oldest);
    }
    const job = spawn(this.ffmpeg, args, { stdio: ["ignore", "pipe", "ignore"], windowsHide: true });
    this.jobs.add(job);
    job.once("exit", () => this.jobs.delete(job));
    job.once("error", () => this.jobs.delete(job));
    return job;
  }

  private readInfo(inputUrl: string): Promise<MediaInfo> {
    return new Promise((resolve, reject) => {
      // With no output named, FFmpeg prints the file's details and exits.
      const job = spawn(this.ffmpeg, ["-hide_banner", "-nostdin", "-i", inputUrl], {
        stdio: ["ignore", "ignore", "pipe"],
        windowsHide: true,
      });
      let text = "";
      job.stderr!.setEncoding("utf8").on("data", (chunk: string) => (text += chunk));
      const timer = setTimeout(() => job.kill(), PROBE_TIMEOUT_MS);
      job.once("error", (error) => {
        clearTimeout(timer);
        reject(new HttpError(500, `Couldn't run FFmpeg: ${error.message}`));
      });
      job.once("close", () => {
        clearTimeout(timer);
        const info = parseMediaInfo(text);
        if (info) resolve(info);
        else reject(new HttpError(422, "Couldn't read that video file"));
      });
    });
  }

  /** The first H.264 encoder that works on this PC, or null. */
  private h264Encoder(): Promise<string | null> {
    this.encoder ??= (async () => {
      for (const encoder of H264_ENCODERS) {
        const ok = await new Promise<boolean>((resolve) => {
          const job = spawn(
            this.ffmpeg,
            ["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "nullsrc=s=640x360:d=0.2", "-c:v", encoder, "-f", "null", "-"],
            { stdio: "ignore", windowsHide: true },
          );
          job.once("error", () => resolve(false));
          job.once("exit", (code) => resolve(code === 0));
        });
        if (ok) return encoder;
      }
      return null;
    })();
    return this.encoder;
  }
}

/** Reads FFmpeg's description of an input (what `ffmpeg -i file` prints). Null if it found no input. */
export function parseMediaInfo(text: string): MediaInfo | null {
  if (!/^Input #0/m.test(text)) return null;
  const d = /Duration: (\d+):(\d\d):(\d\d(?:\.\d+)?)/.exec(text);
  const info: MediaInfo = {
    durationSec: d ? Number(d[1]) * 3600 + Number(d[2]) * 60 + Number(d[3]) : null,
    video: null,
    audio: [],
    subtitles: [],
  };
  // e.g. "Stream #0:1[0x2](eng): Audio: eac3, 48000 Hz, 5.1(side), fltp, 640 kb/s (default)"
  const stream = /^\s*Stream #0:(\d+)(?:\[[^\]]*\])?(?:\(([^)]*)\))?: (Video|Audio|Subtitle): (\w+)(?: \(([^)]*)\))?(.*)$/;
  // A stream's own name sits in the metadata under it: "      title           : English SDH".
  const title = /^\s{6,}title\s*: (.+)$/;
  let subtitle: SubtitleStream | null = null;
  for (const line of text.split(/\r?\n/)) {
    const m = stream.exec(line);
    if (!m) {
      const t = title.exec(line);
      if (t && subtitle) subtitle.title = t[1]!.trim();
      else if (/^\s*(Stream|Input|Output) /.test(line)) subtitle = null;
      continue;
    }
    subtitle = null;
    const [, index, language, type, codec, profile, rest] = m;
    const lang = language && language !== "und" ? language : null;
    if (type === "Video") {
      // Cover art inside audio and some MKV files shows up as a one-picture video stream.
      if (info.video || rest!.includes("(attached pic)")) continue;
      // The brackets hold a profile ("Main 10") or, without one, a tag ("hvc1 / 0x31637668").
      info.video = { codec: codec!, profile: profile && !profile.includes(" / 0x") ? profile : null };
    } else if (type === "Audio") {
      info.audio.push({ index: Number(index), codec: codec!, language: lang, isDefault: line.includes("(default)") });
    } else {
      subtitle = {
        index: Number(index),
        codec: codec!,
        language: lang,
        title: null,
        isDefault: line.includes("(default)"),
        isForced: line.includes("(forced)"),
        isText: TEXT_SUBTITLE_CODECS.includes(codec!),
      };
      info.subtitles.push(subtitle);
    }
  }
  return info;
}
