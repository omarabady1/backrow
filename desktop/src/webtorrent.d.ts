// The parts of WebTorrent 3 BackRow uses. The package ships no types.
declare module "webtorrent" {
  import type { EventEmitter } from "node:events";

  export interface TorrentFile {
    readonly name: string;
    readonly path: string;
    readonly length: number;
    readonly downloaded: number;
    readonly progress: number;
    readonly done: boolean;
    select(priority?: number): void;
    deselect(): void;
    [Symbol.asyncIterator](opts?: { start?: number; end?: number }): AsyncIterator<Uint8Array> &
      AsyncIterable<Uint8Array>;
  }

  export interface Torrent extends EventEmitter {
    readonly infoHash: string;
    readonly name: string;
    readonly magnetURI: string;
    readonly files: TorrentFile[];
    readonly ready: boolean;
    readonly downloaded: number;
    readonly downloadSpeed: number;
    readonly uploadSpeed: number;
    readonly numPeers: number;
    /** Web seeds: servers that host the files over HTTP. */
    readonly urlList: string[];
    /** The .torrent file's bytes, once the file list is known. */
    readonly torrentFile: Uint8Array | null;
    /** Which pieces are on this PC and checked. */
    readonly bitfield: { get(index: number): boolean };
    /** Stops connecting to new peers and turns away any that find it (connected ones carry on). */
    pause(): void;
    /** Finds peers; null once the torrent is removed. */
    readonly discovery: { tracker: { update(): void } | null } | null;
    resume(): void;
    addWebSeed(url: string): void;
    removePeer(id: string): void;
  }

  export interface AddOptions {
    path?: string;
    deselect?: boolean;
    /** Trackers to use on top of the torrent's own. */
    announce?: string[];
    /** A chunk store class to use instead of files under path, and options passed to it. */
    store?: new (chunkLength: number, opts: never) => unknown;
    storeOpts?: Record<string, unknown>;
  }

  export default class WebTorrent extends EventEmitter {
    static readonly WEBRTC_SUPPORT: boolean;
    constructor(opts?: { uploadLimit?: number; utp?: boolean; dht?: boolean; webSeeds?: boolean });
    readonly torrents: Torrent[];
    /** The DHT, false when turned off. */
    readonly dht: { lookup(infoHash: string, done?: () => void): void } | false | null;
    add(torrentId: string | Uint8Array, opts?: AddOptions): Torrent;
    get(torrentId: string): Promise<Torrent | null>;
    remove(torrentId: string | Torrent, opts?: { destroyStore?: boolean }): Promise<void>;
    throttleUpload(rate: number): void;
    /** Bytes a second; 0 stops downloading, -1 is no limit. */
    throttleDownload(rate: number): void;
    destroy(cb?: (err?: Error) => void): void;
  }
}

declare module "fs-chunk-store" {
  /** WebTorrent's usual store: the torrent's files, under path. */
  export default class FSChunkStore {
    constructor(chunkLength: number, opts: { path: string });
  }
}

declare module "parse-torrent" {
  export interface ParsedTorrent {
    infoHash: string;
    name?: string;
    announce?: string[];
    urlList?: string[];
    /** Known once the torrent's file list is (from a .torrent file, not a bare magnet link). */
    files?: { path: string; length: number; offset: number }[];
    length?: number;
    pieceLength?: number;
    pieces?: string[];
  }
  export default function parseTorrent(torrentId: string | Uint8Array): Promise<ParsedTorrent>;
  export function toMagnetURI(parsed: ParsedTorrent): string;
}
