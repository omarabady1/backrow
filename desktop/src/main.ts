import { app, BrowserWindow, dialog, ipcMain, protocol, shell, type IpcMainInvokeEvent, type OpenDialogOptions } from "electron";
import electronUpdater from "electron-updater";
import { appendFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";
import { APP_ORIGIN, DEEP_LINK_SCHEME, MAX_URL_LENGTH, deepLinkPath, type AppSettings, type TitleRef } from "@backrow/shared";
import { Addons } from "./addons.js";
import { endsDownloads, handleAppRequest } from "./app-protocol.js";
import { Converter } from "./convert.js";
import { HttpError } from "./errors.js";
import { findFfmpeg } from "./ffmpeg.js";
import { LinkFiles } from "./link-files.js";
import { LocalFiles, isId } from "./local-files.js";
import { Loopback } from "./loopback.js";
import { MediaFiles } from "./media-files.js";
import { resolveServerOrigin } from "./server-origin.js";
import { SessionStore } from "./sessions.js";
import { DownloadStore } from "./store.js";
import { SubtitleSearch } from "./subtitle-search.js";
import { EmbeddedSubtitles, OpenSubtitles } from "./subtitles.js";
import { TorrentEngine } from "./torrents.js";

const IDLE_CHECK_MS = 30_000;
const SWEEP_MS = 60 * 60_000;
/** Development: load the window from Vite and talk to the local room server. */
const DEV_RENDERER_URL = process.env.BACKROW_RENDERER_URL ?? null;
/** Built in from desktop/.env (see scripts/build.mjs); the environment overrides it in development. */
declare const __OPENSUBTITLES_KEY__: string;
const openSubtitlesKey = process.env.BACKROW_OPENSUBTITLES_KEY || __OPENSUBTITLES_KEY__ || null;

// The app's own scheme behaves like https (storage, fetch, streaming video), but serves only what this app answers.
protocol.registerSchemesAsPrivileged([
  { scheme: "app", privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true } },
]);

// In fullscreen, Chromium on Windows hands the video and the black bars of a wide movie to the
// system to draw (a power saving), and then doesn't draw page content that sits only over the
// bars: one-line subtitles in the bottom bar vanished whenever the controls hid. Turning off just
// the letterbox part wasn't enough, so the app draws everything itself, like any page.
app.commandLine.appendSwitch("disable-direct-composition");

/** Development: BACKROW_DATA_DIR runs a second, separate copy (its own downloads and settings). */
const dataDir = process.env.BACKROW_DATA_DIR ?? join(app.getPath("appData"), "BackRow");
app.setPath("userData", dataDir);

function log(message: string): void {
  const line = `${new Date().toISOString()} ${message}\n`;
  if (app.isPackaged) {
    try {
      appendFileSync(join(dataDir, "backrow.log"), line);
    } catch {
      // Nowhere to log to.
    }
  } else {
    process.stdout.write(line);
  }
}

function deepLinkFrom(argv: string[]): string | null {
  for (const arg of argv) {
    const path = deepLinkPath(arg);
    if (path) return path;
  }
  return null;
}

// A slip in the background must never freeze the app behind an error box: log it instead.
process.on("uncaughtException", (error) => log(`Uncaught: ${error.stack ?? error.message}`));
process.on("unhandledRejection", (reason) => log(`Unhandled: ${reason instanceof Error ? reason.stack : String(reason)}`));

// One BackRow at a time: a second launch (say, from an invite link) hands its link to the first.
if (!app.requestSingleInstanceLock()) {
  app.exit(0);
} else {
  void main().catch((error: unknown) => {
    log(`Failed to start: ${error instanceof Error ? error.stack : String(error)}`);
    app.exit(1);
  });
}

async function main(): Promise<void> {
  // Invite links (backrow://…) open this app. In development, Windows must also be told the script.
  if (app.isPackaged) app.setAsDefaultProtocolClient(DEEP_LINK_SCHEME);
  else app.setAsDefaultProtocolClient(DEEP_LINK_SCHEME, process.execPath, [fileURLToPath(new URL("..", import.meta.url))]);

  let window: BrowserWindow | null = null;
  app.on("second-instance", (_event, argv) => {
    if (!window) return;
    if (window.isMinimized()) window.restore();
    window.focus();
    const path = deepLinkFrom(argv);
    if (path) window.webContents.send("open-path", path);
  });

  await app.whenReady();
  // Movies go to Videos\BackRow unless the person picks another folder; a second test copy
  // (BACKROW_DATA_DIR) keeps its own, so two copies never share files.
  const store = await DownloadStore.open(
    dataDir,
    process.env.BACKROW_DATA_DIR ? join(dataDir, "Movies") : join(app.getPath("videos"), "BackRow"),
  );
  const sessions = await SessionStore.open(dataDir);
  const addons = await Addons.open(dataDir);
  const engine = new TorrentEngine(store, (name) => log(`Party for "${name}" ended; waiting for keep or delete`), log);
  const localFiles = await LocalFiles.open(dataDir);
  const links = new LinkFiles((hostname) => addons.isOwnServer(hostname));
  const media = new MediaFiles(engine, localFiles, links, store);
  const loopback = new Loopback(media);
  await loopback.start();
  const ffmpeg = findFfmpeg(app.isPackaged ? process.resourcesPath : null);
  if (!ffmpeg) log("No FFmpeg: only MP4 and WebM files will play");
  const converter = ffmpeg ? new Converter(ffmpeg) : null;
  const embedded = ffmpeg
    ? new EmbeddedSubtitles(ffmpeg, (h) => media.dir(h), (h, i) => media.isDownloaded(h, i))
    : null;
  const subtitles = new SubtitleSearch(
    addons,
    new OpenSubtitles(openSubtitlesKey, `BackRow v${app.getVersion()}`),
    join(dataDir, "subtitles"),
    (h, i, start, length) => media.readBytes(h, i, start, length),
  );
  const rendererDir = fileURLToPath(new URL("./renderer/", import.meta.url));
  // Development: BACKROW_SERVER_ORIGIN uses a local room server.
  const serverOrigin = process.env.BACKROW_SERVER_ORIGIN ?? (await resolveServerOrigin(dataDir, log));
  ipcMain.on("serverOrigin", (event) => {
    event.returnValue = isAppUrl(event.senderFrame?.url ?? "") ? serverOrigin : null;
  });

  protocol.handle("app", (request) =>
    handleAppRequest(request, {
      media,
      converter,
      inputUrl: (infoHash, index) => loopback.url(infoHash, index),
      rendererDir,
      serverOrigin,
      image: (url) => addons.image(url),
    }),
  );

  // What the window may ask for (see preload.ts and BackRowApi).
  const handle = <A extends unknown[], R>(channel: string, fn: (...args: A) => Promise<R> | R) =>
    ipcMain.handle(channel, async (event: IpcMainInvokeEvent, ...args: unknown[]) => {
      if (!isAppFrame(event)) throw new Error("Not allowed");
      try {
        return await fn(...(args as A));
      } catch (error) {
        // Only the message crosses over; keep it readable.
        throw new Error(error instanceof Error ? error.message : String(error), { cause: error });
      }
    });
  handle("version", () => app.getVersion());
  handle("addTorrent", (source: unknown) => {
    if (typeof source === "string") return engine.add(source);
    if (source instanceof Uint8Array) return engine.add(source);
    throw new HttpError(400, "Send a magnet link or a .torrent file");
  });
  handle("fileStatus", (infoHash: unknown, index: unknown) => engine.status(hash(infoHash), fileIndex(index)));
  handle("mediaInfo", (infoHash: unknown, index: unknown) => {
    if (!converter) throw new HttpError(501, "This copy of BackRow can't read video files");
    const h = hash(infoHash);
    const i = fileIndex(index);
    return converter.probe(`${h}/${i}`, loopback.url(h, i));
  });
  handle("pickMovieFile", async () => {
    const options: OpenDialogOptions = {
      title: "Pick your copy of the movie",
      properties: ["openFile"],
      filters: [
        { name: "Movies", extensions: ["mkv", "mp4", "m4v", "webm", "avi", "mov"] },
        { name: "All files", extensions: ["*"] },
      ],
    };
    const result = window ? await dialog.showOpenDialog(window, options) : await dialog.showOpenDialog(options);
    const path = result.canceled ? null : result.filePaths[0];
    return path ? localFiles.add(path) : null;
  });
  handle("localFile", (id: unknown) => localFiles.info(localId(id)));
  handle("useOwnCopy", async (infoHash: unknown, index: unknown, id: unknown, magnet: unknown, fileSize: unknown) => {
    const h = hash(infoHash);
    const i = fileIndex(index);
    if (typeof magnet !== "string" || !magnet.startsWith("magnet:?") || magnet.length > 8192) throw new HttpError(400, "Bad magnet link");
    if (typeof fileSize !== "number" || !Number.isSafeInteger(fileSize) || fileSize < 0) throw new HttpError(400, "Bad file size");
    const copy = await localFiles.info(localId(id));
    if (!copy) throw new HttpError(404, "That movie file was moved or changed. Pick it again.");
    embedded?.forget(h);
    return engine.shareOwnCopy(h, i, { path: await localFiles.path(copy.id), size: copy.size }, { magnet, fileSize });
  });
  handle("release", (infoHash: unknown) => {
    const h = hash(infoHash);
    embedded?.forget(h);
    return engine.release(h);
  });
  handle("embeddedSubtitle", async (infoHash: unknown, index: unknown, stream: unknown) => {
    if (!converter || !embedded) throw new HttpError(501, "This copy of BackRow can't read video files");
    const h = hash(infoHash);
    const i = fileIndex(index);
    const url = loopback.url(h, i);
    const info = await converter.probe(`${h}/${i}`, url);
    return embedded.read(h, i, fileIndex(stream), url, info.subtitles);
  });
  handle("searchSubtitles", (fileName: unknown, file: unknown, about: unknown) => {
    if (typeof fileName !== "string" || !fileName || fileName.length > 500) throw new HttpError(400, "Bad file name");
    let target: { infoHash: string; fileIndex: number } | null = null;
    if (file !== null) {
      const f = (typeof file === "object" ? file : {}) as Record<string, unknown>;
      target = { infoHash: hash(f.infoHash), fileIndex: fileIndex(f.fileIndex) };
    }
    return subtitles.search(fileName, target, titleRef(about));
  });
  handle("downloadSubtitle", (id: unknown) => {
    if (typeof id !== "string") throw new HttpError(400, "Bad subtitle id");
    return subtitles.download(id);
  });
  handle("addSubtitleFile", (bytes: unknown, fileName: unknown) => {
    if (!(bytes instanceof Uint8Array)) throw new HttpError(400, "Send the file's bytes");
    if (typeof fileName !== "string" || fileName.length > 500) throw new HttpError(400, "Bad file name");
    return subtitles.add(bytes, fileName);
  });
  handle("downloads", () => [...store.downloads]);
  handle("decide", async (infoHash: unknown, keep: unknown) => {
    const h = hash(infoHash);
    if (typeof keep !== "boolean") throw new HttpError(400, "Say keep or delete");
    if (await engine.isActive(h)) throw new HttpError(409, "That download is still in use");
    const problem = await store.decide(h, keep);
    if (problem) log(problem);
    return { downloads: [...store.downloads], problem };
  });
  handle("pauseDownloads", (paused: unknown) => {
    if (typeof paused !== "boolean") throw new HttpError(400, "Say pause or resume");
    return engine.setPaused(paused);
  });
  handle("downloadFolder", () => store.folder);
  handle("chooseFolder", async () => {
    const options: OpenDialogOptions = {
      title: "Where should BackRow keep movies?",
      defaultPath: store.folder,
      properties: ["openDirectory", "createDirectory"],
    };
    const result = window ? await dialog.showOpenDialog(window, options) : await dialog.showOpenDialog(options);
    return result.canceled ? null : (result.filePaths[0] ?? null);
  });
  handle("reveal", (infoHash: unknown) => {
    const h = hash(infoHash);
    if (!store.downloads.some((d) => d.infoHash === h)) throw new HttpError(404, "No such download");
    void shell.openPath(store.downloadDir(h));
  });
  handle("settings", () => store.settings);
  handle("updateSettings", async (patch: unknown) => {
    const settings = await store.updateSettings(parseSettings(patch));
    engine.applySettings();
    return settings;
  });

  handle("sessions", () => sessions.list());
  handle("session", (code: unknown) => sessions.get(String(code)));
  handle("saveSession", (session: unknown) => sessions.save(session));
  handle("removeSession", (code: unknown) => sessions.remove(String(code)));

  handle("addons", () => addons.list());
  handle("addAddon", (link: unknown) => addons.add(shortText(link, 4096)));
  handle("removeAddon", (id: unknown) => addons.remove(shortText(id)));
  handle("setAddonEnabled", (id: unknown, enabled: unknown) => {
    if (typeof enabled !== "boolean") throw new HttpError(400, "Say on or off");
    return addons.setEnabled(shortText(id), enabled);
  });
  handle("catalogs", () => addons.catalogs());
  handle("catalogPage", (addonId: unknown, type: unknown, id: unknown, skip: unknown, genre: unknown) =>
    addons.catalogPage(shortText(addonId), shortText(type), shortText(id), fileIndex(skip), genre === null ? null : shortText(genre)),
  );
  handle("searchTitles", (query: unknown) => addons.search(shortText(query)));
  handle("streamAddons", (type: unknown, id: unknown) => addons.streamAddons(shortText(type), shortText(id)));
  handle("titleStreams", (addonId: unknown, type: unknown, id: unknown) =>
    addons.streams(shortText(addonId), shortText(type), shortText(id)),
  );
  handle("openLink", (url: unknown) => links.open(shortText(url, MAX_URL_LENGTH)));
  handle("titleDetails", (type: unknown, id: unknown) => addons.details(shortText(type), shortText(id)));

  window = createWindow(deepLinkFrom(process.argv) ?? "/");
  window.on("closed", () => (window = null));
  // Each screen is a page of its own, and one that's gone can't tidy up after itself.
  let shown: string | null = null;
  window.webContents.on("did-navigate", (_event, url) => {
    const ends = endsDownloads(shown, url);
    shown = url;
    if (!ends) return;
    converter?.stopAll();
    embedded?.stopAll();
    void engine.releaseAll().catch((e: Error) => log(e.message));
  });

  const idleTimer = setInterval(() => void engine.releaseIdle().catch((e: Error) => log(e.message)), IDLE_CHECK_MS);
  const sweep = () =>
    void store.sweep().then(
      (n) => n && log(`Deleted ${n} download(s) nobody kept`),
      (e: Error) => log(e.message),
    );
  sweep();
  const sweepTimer = setInterval(sweep, SWEEP_MS);

  if (app.isPackaged) {
    electronUpdater.autoUpdater.logger = { info: log, warn: log, error: log, debug: () => undefined };
    void electronUpdater.autoUpdater.checkForUpdatesAndNotify().catch((e: Error) => log(`Update check: ${e.message}`));
  }

  let quitting = false;
  app.on("window-all-closed", () => app.quit());
  app.on("before-quit", (event) => {
    if (quitting) return;
    event.preventDefault();
    quitting = true;
    clearInterval(idleTimer);
    clearInterval(sweepTimer);
    converter?.stopAll();
    embedded?.stopAll();
    loopback.close();
    // Quitting ends this person's parties: downloads then wait for a keep-or-delete answer.
    void (async () => {
      for (const entry of store.downloads) {
        if (entry.state === "active") await engine.release(entry.infoHash).catch(() => undefined);
      }
      await engine.destroy();
      app.exit(0);
    })();
  });
}

function createWindow(path: string): BrowserWindow {
  const window = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 720,
    minHeight: 480,
    backgroundColor: "#000000",
    title: "BackRow",
    autoHideMenuBar: true,
    webPreferences: {
      preload: fileURLToPath(new URL("./preload.cjs", import.meta.url)),
      contextIsolation: true,
      sandbox: true,
      nodeIntegration: false,
      // A watch party starts playing when the room does, without a click first.
      autoplayPolicy: "no-user-gesture-required",
      // Minimized, Chromium would slow the app's timers to one a minute: it would answer the
      // room too rarely to stay in it, and fall out of sync.
      backgroundThrottling: false,
    },
  });
  window.removeMenu();
  // Links to other sites open in the person's browser; the window stays on the app.
  window.webContents.setWindowOpenHandler(({ url }) => {
    if (url.startsWith("https://")) void shell.openExternal(url);
    return { action: "deny" };
  });
  window.webContents.on("will-navigate", (event, url) => {
    if (!isAppUrl(url)) {
      event.preventDefault();
      if (url.startsWith("https://")) void shell.openExternal(url);
    }
  });
  // The app has no browser history: each screen says what the mouse's back button does there
  // (client/src/backButton.ts), so it can never drop someone out of a room or back into one.
  window.webContents.on("did-navigate", () => window.webContents.navigationHistory.clear());
  if (!app.isPackaged) {
    window.webContents.on("before-input-event", (_event, input) => {
      if (input.type === "keyDown" && input.key === "F12") window.webContents.toggleDevTools();
    });
  }
  void window.loadURL(new URL(path, DEV_RENDERER_URL ?? `${APP_ORIGIN}/`).href);
  return window;
}

function isAppUrl(url: string): boolean {
  return url.startsWith(`${APP_ORIGIN}/`) || (DEV_RENDERER_URL !== null && url.startsWith(DEV_RENDERER_URL));
}

function isAppFrame(event: IpcMainInvokeEvent): boolean {
  return isAppUrl(event.senderFrame?.url ?? "");
}

function hash(value: unknown): string {
  if (typeof value !== "string" || !/^[0-9a-f]{40}$/.test(value)) throw new HttpError(400, "Bad torrent id");
  return value;
}

function localId(value: unknown): string {
  if (typeof value !== "string" || !isId(value)) throw new HttpError(400, "Bad file id");
  return value;
}

/** What the window says is playing; null when it doesn't know. */
function titleRef(value: unknown): TitleRef | null {
  if (typeof value !== "object" || value === null) return null;
  const { type, id } = value as Record<string, unknown>;
  return { type: shortText(type), id: shortText(id) };
}

function fileIndex(value: unknown): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) throw new HttpError(400, "Bad file number");
  return value;
}

function shortText(value: unknown, max = 500): string {
  if (typeof value !== "string" || value.length > max) throw new HttpError(400, "That's too long");
  return value;
}

function parseSettings(body: unknown): Partial<AppSettings> {
  if (typeof body !== "object" || body === null) throw new HttpError(400, "Expected settings");
  const input = body as Record<string, unknown>;
  const patch: Partial<AppSettings> = {};
  if (input.uploadLimitKBps !== undefined) {
    const kbps = input.uploadLimitKBps;
    if (typeof kbps !== "number" || !Number.isFinite(kbps) || kbps < 1 || kbps > 1_000_000) {
      throw new HttpError(400, "Upload limit must be at least 1 KB/s");
    }
    patch.uploadLimitKBps = Math.round(kbps);
  }
  if (input.downloadLimitKBps !== undefined) {
    const kbps = input.downloadLimitKBps;
    if (typeof kbps !== "number" || !Number.isFinite(kbps) || kbps < 0 || kbps > 1_000_000) {
      throw new HttpError(400, "Download limit must be 0 (no limit) or more");
    }
    patch.downloadLimitKBps = Math.round(kbps);
  }
  if (input.downloadFolder !== undefined) {
    const folder = input.downloadFolder;
    if (typeof folder !== "string" || !isAbsolute(folder) || folder.length > 400) {
      throw new HttpError(400, "Pick a folder on this PC");
    }
    patch.downloadFolder = folder;
  }
  if (input.alwaysKeep !== undefined) {
    if (typeof input.alwaysKeep !== "boolean") throw new HttpError(400, "alwaysKeep must be true or false");
    patch.alwaysKeep = input.alwaysKeep;
  }
  return patch;
}
