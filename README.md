# BackRow

Private watch parties for a few friends. BackRow is a Windows app: each person's copy streams
the movie (a torrent the host has the rights to, or a direct video link) and plays it in sync with
everyone else. The server only carries rooms, sync and chat; no video goes through it.

## Layout

- `shared/` message types, the app's bridge API (`desktop.ts`) and helpers used by every part
- `server/` Cloudflare Worker: `POST /api/rooms`, invite codes (`POST /api/invites` gives a room's,
  `GET /api/invites/<8 digits>` looks one up), the room WebSocket at `/ws/<CODE>`, `/healthz`,
  and the website. Each room is a Durable Object (`room.ts`); its rules live in `room-core.ts`,
  which has no Cloudflare APIs so it's tested in plain Node.
- `client/` React + Vite: the app's window, and, in a normal browser, the website (download page;
  invite links offer "Open in BackRow")
- `desktop/` the Electron app: WebTorrent, FFmpeg conversion, keep-or-delete, the installer

## How sync works

The room's Durable Object owns one playback state (status, position, server time, version).
Anyone's play, pause, seek or stop goes to the room, which bumps the version and broadcasts
the new state to everyone. Clients estimate the server clock from ping/pong, follow the
expected position, nudge the playback rate for drift under 2 s, and seek beyond that. Anyone
stalled for over 2 s makes the room wait (the host can turn this off, and anyone can choose to keep
watching without them). A copy that can't be played at all doesn't hold the room. The app pings
every 10 s; the room lets go of anyone silent for 30 s, and the app reconnects after two pings
without an answer, since a connection can die without closing. Chat messages are stamped
with the room's movie time, and tapping a time seeks everyone there.

## The desktop app

The window loads the web app from `app://backrow/`, which the app answers itself (no port is
open to other programs). The window reaches the app only through `window.backrow`
(`BackRowApi` in `shared/src/desktop.ts`, wired in `desktop/src/preload.ts`).

- **Torrents.** WebTorrent runs in the main process over TCP. `app://backrow/media/stream/<infoHash>/<file>`
  serves a file with seeking while it downloads; pieces come in playback order, the rest follows.
  Upload is capped (50 KB/s by default).
- **Conversion.** Files Chromium can't play (MKV, AVI, AC-3 or DTS sound) play through
  `app://backrow/media/convert/…`: FFmpeg repackages them as fragmented MP4, copying the video and
  converting only the sound, unless the video codec itself can't be decoded on this PC (then a
  hardware H.264 encoder re-encodes it). A seek outside what's loaded restarts FFmpeg there.
  FFmpeg reads the torrent through a loopback server on a random port with a random token.
- **Keep or delete.** Each torrent downloads into its own folder in the movies folder
  (`Videos\BackRow` until another is picked) and stays there, so playing it again carries on from
  what's already downloaded. When a party ends, each person keeps or deletes their copy (closing
  screen, or under Downloads and settings). Unanswered downloads are deleted after 7 days unless
  "Always keep" is on. Data lives in `%APPDATA%\BackRow`.
- **Subtitles** are each person's own, drawn by the player over the picture (size and timing
  offset adjustable). Text tracks inside a torrent file are read by one FFmpeg pass into
  `Subtitles/` next to the download, growing as the file downloads. Arabic and English search
  (`subtitle-search.ts`) asks for the exact movie or episode by its IMDb id, from what was picked
  while browsing or else from the file's name. It goes to Stremio's OpenSubtitles addon, which needs
  no key, and to the OpenSubtitles API when the app is built with one (`BACKROW_OPENSUBTITLES_KEY`
  in `desktop/.env`, see `.env.example`); downloads from the latter are limited to 5 a day per
  person. Long anime are also looked up by their full episode count. Downloads are kept in
  `%APPDATA%\BackRow\subtitles`.
- **Browsing.** The app opens on lists, search and title pages from addons that speak the
  [Stremio addon protocol](https://github.com/Stremio/stremio-addon-sdk/blob/master/docs/protocol.md).
  Cinemeta comes with the app; others are added by link. The main process does all the talking
  (`addons.ts`), only over https to public hosts unless the addon you added is itself on your own
  network (`safe-fetch.ts`), and keeps answers and posters in `%APPDATA%\BackRow\cache`.
- **Video from addons.** An addon that supplies video offers sources for a movie or episode: direct
  links and torrents. The person picks one and confirms the rights, and it opens in a new room, so
  watching alone and starting a party are the same thing. The host can change to another
  source from the player, which carries on from the same spot, and during a show switch season and
  episode, all in the same room; which title a room is playing is kept on their PC only. BackRow comes with no such addon. Every
  app reads a direct link itself (`link-files.ts`), so MKV and DTS play and a dropped connection
  resumes. HLS and DASH streams, and links that need special headers, aren't supported.
- **Player shortcuts.** Space or K play/pause, ← → (J L) jump 10 s, for everyone. Just for you:
  ↑ ↓ volume, M mute, F fullscreen, C subtitles on/off, [ ] subtitles earlier/later.
- **Invite links** are `https://<site>/r/CODE#t=TOKEN`. The site offers to open
  `backrow://r/CODE#t=TOKEN`, which the app registers. The Rust version also has **invite codes**:
  8 digits that stand for a room and its token (`invite-core.ts`). Ten wrong ones from one network
  within 10 minutes and it has to wait; a code nobody used for 30 days goes.
- **Updates.** The installer (`BackRow-Setup.exe`, NSIS, per user) and `latest.yml` are published to
  the public `omarabady1/backrow` releases; the app checks them on start (electron-updater).

FFmpeg is the LGPL build from BtbN/FFmpeg-Builds, shipped as a separate `ffmpeg.exe`.

## Commands

```
npm install
node node_modules/electron/install.js   # downloads Electron's runtime once (npm blocks it)
npm run fetch-ffmpeg -w desktop   # downloads FFmpeg into desktop/vendor once
npm run build                 # shared + the web app
npm run dev:server            # Worker on :8790
npm run dev:desktop           # the app (set BACKROW_SERVER_ORIGIN and VITE_SERVER_ORIGIN
                              # to http://localhost:8790 to use the local server)
npm test                      # build + vitest
npm run lint
npm run typecheck
npm run dist:desktop          # desktop/release/BackRow-Setup.exe
npm run release:desktop       # builds and publishes a release from this PC (needs GH_TOKEN)
```

Releases normally come from GitHub Actions (`.github/workflows/release.yml`): set the version in
`desktop/package.json`, commit, and push a matching tag such as `v0.2.0`.

## Deploy (Cloudflare Workers, free plan, no card)

```
npx wrangler login   # once, opens the browser to approve
npm run deploy       # builds and publishes to https://backrow.<your-subdomain>.workers.dev
```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Every installer is built by GitHub Actions from this repository's source (`.github/workflows/release.yml`)
and published to [omarabady1/backrow releases](https://github.com/omarabady1/backrow/releases). Only
BackRow's own files are signed; FFmpeg (the LGPL build from BtbN/FFmpeg-Builds) ships inside the
installer as its upstream binary.

Team roles:

- Committers and reviewers: [Omar Abady (@omarabady1)](https://github.com/omarabady1)
- Approvers: [Omar Abady (@omarabady1)](https://github.com/omarabady1)

Changes from people outside the team come in as pull requests and are reviewed before merging.
Every signing request is approved by hand.

## Privacy

BackRow has no accounts or analytics. It talks to the BackRow room server, other BitTorrent peers
for the movie being played, OpenSubtitles when you search for subtitles, and GitHub to check for
updates. Details in [PRIVACY.md](PRIVACY.md).

## License

[MIT](LICENSE). FFmpeg is licensed separately under the LGPL (its license ships next to `ffmpeg.exe`).
