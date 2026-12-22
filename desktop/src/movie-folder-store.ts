import FSChunkStore from "fs-chunk-store";

/** What WebTorrent hands a chunk store, and how to pick the folder. */
export interface MovieFolderStoreOptions {
  torrent: { name: string };
  folderFor: (name: string) => string;
}

/**
 * WebTorrent's usual store, in a folder named after the torrent. A magnet link often doesn't carry
 * the name, so the folder can only be picked once the file list is here, which is when WebTorrent
 * makes its store.
 */
export class MovieFolderStore extends FSChunkStore {
  constructor(chunkLength: number, opts: MovieFolderStoreOptions) {
    super(chunkLength, { ...opts, path: opts.folderFor(opts.torrent.name) });
  }
}
