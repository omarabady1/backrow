# BackRow

Private watch parties for a few friends. Everyone watches the same movie at the same moment, each on
their own PC or Android phone.

**[Download BackRow for Windows](https://github.com/omarabady1/backrow/releases/latest/download/BackRow-Setup.exe)**
· **[Download BackRow for Android](https://github.com/omarabady1/backrow/releases/download/android/BackRow.apk)**
· [Website](https://backrow.abadyapps.workers.dev) · [All versions](https://github.com/omarabady1/backrow/releases)

It runs on Windows 10 and 11 and on Android 8 or newer, is free, and updates itself. If Windows says
it protected your PC, choose More info, then Run anyway: the installer isn't signed yet. Android asks
whether your browser may install apps: allow it, then press Install.

## What it does

- **Stays in sync.** Anyone can pause or skip, for everyone, and the movie goes on once everyone has
  pressed play. When someone's copy is loading or their connection drops, it waits for them.
- **Invites with a code.** Send friends the 8-digit code or the link. Nobody needs an account.
- **Chat over the movie.** Every message has the movie's time on it.
- **Subtitles.** Uses the ones in the file, finds Arabic and English ones on OpenSubtitles, or opens
  your own. What the host picks goes for everyone, and the size and position are up to each person.
- **Subtitles that time themselves.** Ones made for another copy of the movie line up with yours, by
  its own subtitles or by the speech in it. That's worked out on your PC or phone, and in a party everyone
  gets the same timing. When it can't tell, press the line you just heard and they move there.
- **Movies, shows and anime to browse.** The lists come from addons, and you choose which ones to use.
  Home keeps what you haven't finished, and shows have buttons for the previous and next episode.
- **Skips the intro.** A button goes past an episode's intro, recap or credits, for everyone, where
  [TheIntroDB](https://theintrodb.org) knows when they are. The next episode then starts by itself.
- **Plays what you have.** A torrent, a direct video link, or a file of your own (each friend opens
  their own copy of it). BackRow comes with no movies, and the host confirms having the rights to
  what they share.

## Start a party

1. Install BackRow and pick a movie, or open one of your own.
2. Send your friends the code at the top of the window.
3. They install BackRow, press Join a party, and type their name and the code.

## How it works

Each person's copy of BackRow gets the movie by itself and plays it with [mpv](https://mpv.io). The
server only carries rooms, sync and chat; no video goes through it. The rest of this page is for
people who want to read, build or run the code.

## Layout

- `rust/` the Windows app, in Rust. Its [README](rust/README.md) says how to use, build and test it.
- `android/` the Android app, in Kotlin with Jetpack Compose on the Windows app's Rust code. Its
  [README](android/README.md) says how it's put together, built and released.
- `server/` the room server, a Cloudflare Worker in TypeScript: `POST /api/rooms`, invite codes
  (`POST /api/invites` gives a room's, `GET /api/invites/<8 digits>` looks one up), the room
  WebSocket at `/ws/<CODE>`, `/healthz`, and the website. Each room is a Durable Object (`room.ts`);
  its rules live in `room-core.ts`, which has no Cloudflare APIs so it's tested in plain Node.
- `client/` the website, in React: the download, and the page that opens an invite in the app
- `shared/` the room's messages, for the server, and the two addresses the website needs. The app has
  its own copy of the messages in `rust/src/protocol.rs`, so change both.

BackRow up to 0.2.0 was an Electron app. Its code is in this repository's history, up to commit
`bd35014`. People who still have it can join the same rooms, and it updates itself to the Rust app.

## How sync works

The room's Durable Object owns one playback state (status, position, server time, version).
Anyone's play, pause, seek or stop goes to the room, which bumps the version and broadcasts
the new state to everyone. Clients estimate the server clock from ping/pong, follow the
expected position, nudge the playback rate for drift under 2 s, and seek beyond that. Nobody
watches without the others: after a pause the movie goes on once everyone has pressed play, and
the room waits for anyone whose copy is loading or whose connection dropped. A copy that can't be
played holds the room until it can, or until that person is removed. The app pings
every 10 s; the room lets go of anyone silent for 30 s, and the app reconnects after two pings
without an answer, since a connection can die without closing. Chat messages are stamped
with the room's movie time, and tapping a time seeks everyone there.

## Invites

- **Codes** are 8 digits that stand for a room and its token (`invite-core.ts`). Ten wrong ones from
  one network within 10 minutes and it has to wait; a code nobody used for 30 days goes.
- **Links** are `https://<site>/r/CODE#t=TOKEN`. The site offers to open `backrow://r/CODE#t=TOKEN`,
  which the app registers.

## Commands

For the website and the room server (the app's are in [rust/README.md](rust/README.md#build)):

```
npm install
npm run build                 # shared + the website
npm run dev:server            # the room server and the built website on :8790
npm run dev:client            # the website, reloading as you change it
npm test                      # vitest
npm run lint
npm run typecheck
```

## Deploy (Cloudflare Workers, free plan, no card)

```
npx wrangler login   # once, opens the browser to approve
npm run deploy       # builds and publishes to https://backrow.<your-subdomain>.workers.dev
```

## Code signing policy

The installer isn't signed yet, so Windows may warn about it.

Every installer is built by GitHub Actions from this repository's source
(`.github/workflows/rust-player.yml`) and published, as built, to
[its releases](https://github.com/omarabady1/backrow/releases) (`.github/workflows/release.yml`). mpv ships inside it
as its upstream library.

Team roles:

- Committers and reviewers: [Omar Abady (@omarabady1)](https://github.com/omarabady1)
- Approvers: [Omar Abady (@omarabady1)](https://github.com/omarabady1)

Changes from people outside the team come in as pull requests and are reviewed before merging.
Every release is approved by hand.

## Privacy

BackRow has no accounts or analytics. It talks to the BackRow room server, other BitTorrent peers
for the movie being played, the addons you browse with, OpenSubtitles when you search for subtitles,
TheIntroDB for when openings and credits are, and GitHub to check for updates. Details in [PRIVACY.md](PRIVACY.md).

## License

[MIT](LICENSE). What the installer carries has its own licenses, in `rust/installer/licenses` and
[THIRD-PARTY.md](rust/installer/THIRD-PARTY.md).
