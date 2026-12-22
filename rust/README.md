# BackRow player test

A trial of BackRow's player in Rust, with [Rune](https://github.com/anomalyco/rune) drawing the
window and [mpv](https://mpv.io) playing the movie. It's one window: the movie edge to edge, with
subtitles, controls and chat over it, in step with a BackRow room. It is separate from the BackRow
app and doesn't touch its settings, downloads or rooms.

## Try it

Open `backrow-player.exe`, with `libmpv-2.dll` in the same folder. Windows warns about it because
it isn't signed: More info, then Run anyway.

- **Alone:** Open a movie, or drop one on the window. A subtitle file can be dropped on it too.
- **With friends:** Start a room and send them the invite, or paste an invite from BackRow. The
  room is a normal one, so friends can be in this player or in BackRow 0.2.0.
- **Torrents:** paste a magnet link, or open or drop a `.torrent` file. Pick the movie, say you have
  the rights to share it, and it plays while it downloads. In a room, everyone's player downloads
  it by itself. It uploads at most 50 KB/s.
- A torrent only runs while its movie is open. Leaving the room, opening something else or closing
  the player stops it, and the next time carries on from what's there. Files are kept in
  `Videos\BackRow player test` until you delete them.
- A movie file isn't sent to anyone: when the host opens one, friends open their own copy. A room's
  direct link plays too.

Keys: Space or K play and pause, ← → (J L) jump 10 seconds, for everyone. Just for you: ↑ ↓
volume, M mute, F full screen, C subtitles, T chat.

The line above the buttons says how the movie is decoded and shown. On Windows it should say
"shown by graphics card". For a torrent, it says how much is here, how fast it's coming and from how
many people.

## How it's put together

- `mpv.rs` loads libmpv when the player starts. mpv opens the file, decodes picture and sound
  (HEVC, AC-3 and DTS included), and draws the subtitles.
- `video.rs` gets mpv's picture into the window. On Windows mpv draws into its own Direct3D swap
  chain (`d3d11-output-mode=composition`) and the window shows it in a DirectComposition layer
  under Rune's, so no frame is copied. Elsewhere, or if that fails, mpv draws into memory and Rune
  uploads each frame.
- `torrents.rs` downloads one torrent at a time with [librqbit](https://github.com/ikatson/rqbit),
  what's being watched first. mpv reads it through a stream of its own (`backrow://torrent`), so
  there's no web server in between. It only connects outwards, so Windows' firewall doesn't ask.
- `room.rs` and `protocol.rs` speak to the room server, unchanged. `sync.rs` has the same rules as
  `shared/src/playback.ts`.
- `engine.rs` runs all of that on a thread of its own and hands the window a snapshot to draw.
- `ui.rs` is the window.

## Build

Rune has no releases, so `Cargo.toml` pins one commit of it. On Windows, with Rust and Visual
Studio's C++ build tools:

```powershell
cargo build --release
./scripts/fetch-mpv.ps1 -To target/release
```

On Linux it needs `libmpv2` and OpenSSL's headers. `cargo test` runs the checks.

The GitHub check "Rust player" builds it on Windows, opens it on the clips in `testdata`, plays one
as a torrent, and keeps the player and pictures of it.

For testing: `backrow-player [movie, .torrent file or magnet link] [--room] [--join LINK] [--name
NAME]`. `BACKROW_SERVER` picks another room server, `BACKROW_VIDEO=software` skips the graphics card
layer (`layer` insists on it), `BACKROW_MPV` sets mpv options (`ao=null,mute=yes`), `BACKROW_FOLDER`
moves the downloads, and `BACKROW_LOG=1` prints mpv's log. `cargo run --example share -- MOVIE
[KB_PER_SEC]` shares a movie as a torrent on this PC only.

Not here yet: torrents' web seeds, which BackRow also downloads from.
