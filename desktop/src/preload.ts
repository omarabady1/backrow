import { contextBridge, ipcRenderer } from "electron";
import type { BackRowApi } from "@backrow/shared";

// The window's only way into the app: window.backrow, a fixed set of calls (see BackRowApi).
const api: BackRowApi = {
  serverOrigin: ipcRenderer.sendSync("serverOrigin") as string,
  version: () => ipcRenderer.invoke("version"),
  addTorrent: (source) => ipcRenderer.invoke("addTorrent", source),
  fileStatus: (infoHash, fileIndex) => ipcRenderer.invoke("fileStatus", infoHash, fileIndex),
  mediaInfo: (infoHash, fileIndex) => ipcRenderer.invoke("mediaInfo", infoHash, fileIndex),
  release: (infoHash) => ipcRenderer.invoke("release", infoHash),
  pickMovieFile: () => ipcRenderer.invoke("pickMovieFile"),
  localFile: (id) => ipcRenderer.invoke("localFile", id),
  useOwnCopy: (infoHash, fileIndex, localId, room) =>
    ipcRenderer.invoke("useOwnCopy", infoHash, fileIndex, localId, room.magnet, room.fileSize),
  downloads: () => ipcRenderer.invoke("downloads"),
  decide: (infoHash, keep) => ipcRenderer.invoke("decide", infoHash, keep),
  pauseDownloads: (paused) => ipcRenderer.invoke("pauseDownloads", paused),
  downloadFolder: () => ipcRenderer.invoke("downloadFolder"),
  chooseFolder: () => ipcRenderer.invoke("chooseFolder"),
  reveal: (infoHash) => ipcRenderer.invoke("reveal", infoHash),
  settings: () => ipcRenderer.invoke("settings"),
  updateSettings: (patch) => ipcRenderer.invoke("updateSettings", patch),
  embeddedSubtitle: (infoHash, fileIndex, stream) => ipcRenderer.invoke("embeddedSubtitle", infoHash, fileIndex, stream),
  searchSubtitles: (fileName, file, about) => ipcRenderer.invoke("searchSubtitles", fileName, file, about),
  downloadSubtitle: (id) => ipcRenderer.invoke("downloadSubtitle", id),
  addSubtitleFile: (bytes, fileName) => ipcRenderer.invoke("addSubtitleFile", bytes, fileName),
  sessions: () => ipcRenderer.invoke("sessions"),
  session: (code) => ipcRenderer.invoke("session", code),
  saveSession: (session) => ipcRenderer.invoke("saveSession", session),
  removeSession: (code) => ipcRenderer.invoke("removeSession", code),
  addons: () => ipcRenderer.invoke("addons"),
  addAddon: (link) => ipcRenderer.invoke("addAddon", link),
  removeAddon: (id) => ipcRenderer.invoke("removeAddon", id),
  setAddonEnabled: (id, enabled) => ipcRenderer.invoke("setAddonEnabled", id, enabled),
  catalogs: () => ipcRenderer.invoke("catalogs"),
  catalogPage: (row, skip) => ipcRenderer.invoke("catalogPage", row.addonId, row.type, row.id, skip, row.genre ?? null),
  searchTitles: (query) => ipcRenderer.invoke("searchTitles", query),
  titleDetails: (type, id) => ipcRenderer.invoke("titleDetails", type, id),
  streamAddons: (type, id) => ipcRenderer.invoke("streamAddons", type, id),
  titleStreams: (addonId, type, id) => ipcRenderer.invoke("titleStreams", addonId, type, id),
  openLink: (url) => ipcRenderer.invoke("openLink", url),
  onOpenPath: (listener) => {
    const handler = (_event: unknown, path: unknown) => {
      if (typeof path === "string") listener(path);
    };
    ipcRenderer.on("open-path", handler);
    return () => ipcRenderer.off("open-path", handler);
  },
};

contextBridge.exposeInMainWorld("backrow", api);
