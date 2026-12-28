# The BackRow app

BackRow's Windows app, in Rust, with [Rune](https://github.com/anomalyco/rune) drawing the window and
[mpv](https://mpv.io) playing the movie. It replaced the Electron app in 0.3.0; `MOVE.md` lists what
that one did and what isn't here yet. To use BackRow, get the installer from
[the releases](https://github.com/omarabady1/backrow/releases).

## Try a build

A copy that wasn't installed, such as one GitHub built from a commit, runs beside the installed
BackRow, in folders of its own.

Open `backrow-player.exe`, with `libmpv-2.dll` in the same folder. Windows warns about it because
it isn't signed: More info, then Run anyway.

`Test party.cmd` beside it opens two windows, you and a friend with separate settings, for trying a
party on one PC.

- **Browse:** Home, Movies, Shows and Anime, or search. The lists come from addons; Cinemeta is
  there from the start, and Addons adds others by their link. Those you had in
  BackRow 0.2.0 come over the first time this opens.
- **Continue watching:** Home starts with what you began and didn't finish. A press carries on from
  the same spot: in its party while that's open, and else in a new one. A show whose episode you
  finished offers the next one. The cross on a card takes it off the row. It shows once a minute has
  been watched, and goes when only the credits are left.
- **My List:** the button on a title's page puts it aside for later, on a page of its own
  with the newest first, behind My List beside Addons. The same button, or the cross on its poster there, takes it off.
- **Watch:** Play on a title's page lists the sources your addons have for it. Or use a file on your
  PC. The source that's playing, or that you used last time, is marked and comes first. The arrow in
  the player's corner goes back to where you were, as do the mouse's back button and Alt+Left.
- **Shows:** the list button in the player has every season and episode of the show, and the buttons
  before it play the previous and the next one, from a source like this one's. The first time in a
  show it asks about the rights; if nothing like this source is found, you choose. The arrows beside
  them change the source, and carry on from the same spot. All of these are for the host.
- **Skipping:** a button comes up over the movie while its intro, recap or credits play, and goes past
  them for everyone, whoever presses it. When they are comes from TheIntroDB, which people fill in
  together, so many titles have no button. In an episode's credits, or at its end when nobody knows
  where those are, the host sees the next one coming and it starts after 10 seconds, unless they press
  "Not now". Settings has a switch for each.
- **With friends:** every movie gets a room of its own, with an 8-digit invite code at the top; a
  click copies it. The seats beside it open the row of who's here, which also has the link, for
  friends on BackRow 0.2.0. Join a party takes either, and lists the parties you were in: rejoin
  one, start a closed one again, or read its chat. It asks for your name first, and nobody gets in
  without one. The ticket slides in and folds open, and its stub is torn off once you're in. The room is a normal one, so friends can be in this app or in BackRow 0.2.0. Host
  tools ends the party; the cross by a name removes them.
- **Together:** nobody watches without the others. Anyone can pause, and the movie goes on once
  everyone has pressed play; the paused screen shows who has. BackRow 0.2.0 says it in words, and
  its play button counts too. When someone's copy is loading, or their connection drops, the movie
  waits for them. After 30 seconds without them it stays paused until they're back, or the host
  removes them. While the host is the one who's gone, anyone can remove people.
- **Subtitles:** the button in the player, with what's in the file and what OpenSubtitles has in
  Arabic and English, closest to your file first. Files beside the movie are found too, and you can
  add one. What's picked is shared with the room, and the host's pick and timing go for everyone.
  Size, position and background are your own, and remembered. The other episodes of a show go on
  with the language and kind you picked in the last one, or with none, and with its soundtrack; ones
  from OpenSubtitles are looked for by themselves. Subtitles that were made for another
  copy of the movie are timed to this one by themselves: by the movie's own subtitles, or by when
  people speak in it. When little of it is here yet, a few other subtitles for it help, in any
  language, and ones that don't fit the movie are changed for ones that do. That's all worked out on
  this PC, and "Match the movie" turns it off. When they're still off, "Press the line you hear" lists
  their lines around now: a press moves them all there, and the speech around it does the rest.
- **Your own movies and torrents:** drop a movie, a subtitle file or a `.torrent` file on the window,
  or open one, a magnet link or a direct link under Join a party. Host tools does the same for
  everyone in the room, who download a torrent by themselves. Pressing how much is here opens the
  download: pause it, limit its speed, or use a copy that's on your PC already instead.
- **Downloads:** a title's page and each episode have a Download button. It shows how far it is, and
  can be paused or cancelled. It goes on while you browse or watch, also after closing the app and
  opening it again, and what's here so far can be played meanwhile. The Downloads page, from the top
  corner, has everything that's on this PC, to play or delete.
- A torrent that you only watch, without downloading it, runs while its movie is open. Leaving the
  movie or closing the app stops it, and the next time carries on from what's there. Each movie has
  its own folder in `Videos\BackRow` (`Videos\BackRow player test` for a copy that wasn't
  installed), and is deleted 7 days after its party unless you keep it.
- A movie file isn't sent to anyone: when the host opens one, friends open their own copy.

Keys: Space or K play and pause, ← → (J L) jump 10 seconds, S skips the intro, for everyone. Just for
you: ↑ ↓ volume, M mute, F full screen, C subtitles, [ and ] subtitle timing, T chat, Escape to leave
it.
A click on the movie plays and pauses, a third of a second later than the button: it waits to see if
it's a double-click, which fills the screen without pausing anyone.
Pointing at the seek bar shows the time there.
Full screen closes the chat and the row of people, and leaving it brings them back.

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
- `torrents.rs` downloads torrents with [librqbit](https://github.com/ikatson/rqbit), what's being
  watched first. mpv reads it through a stream of its own (`backrow://torrent`), so
  there's no web server in between. It only connects outwards, so Windows' firewall doesn't ask.
- `room.rs` and `protocol.rs` speak to the room server, unchanged. `sync.rs` keeps the movie where
  the room is.
- `subtitles.rs` reads and writes subtitle files and keeps what was chosen, `subtitle_search.rs`
  finds them online, and `release.rs` reads file names. `links.rs` checks and reads direct links,
  through another stream of its own. `copies.rs` remembers people's own copies.
- `show_picks.rs` finds the subtitles and soundtrack of an episode that are most like the ones picked
  in another.
- `timekeeper.rs` times subtitles to the movie. `movie_index.rs` reads from the file when its own
  subtitles are said, `listen.rs` finds speech in the sound with a second mpv, and `align.rs` finds
  what goes with either best: a late start, another frame rate, a scene that's missing. Once a
  person pressed the line they heard, only around there. `others.rs` goes by other subtitles for the
  movie that fit it already.
- `library.rs` keeps the list of downloads and the settings, and `parties.rs` the parties this PC was
  in, both in the released app's formats. `playing.rs` knows which title a source was picked for.
- `downloads.rs` keeps the movies and episodes that were asked for, and saves the ones that come from
  a direct link. `engine/saved.rs` starts, pauses and deletes them.
- `engine.rs` runs all of that on a thread of its own and hands the window a snapshot to draw, with
  the subtitles in `engine/captions.rs` and own copies in `engine/own_copy.rs`.
- `addons.rs` asks the addons, with `addon_parse.rs` reading their answers, `web.rs` fetching and
  `disk_cache.rs` keeping them. `catalog.rs` decides which lists a screen shows.
- `folders.rs` knows where things are kept. Installed (`Uninstall BackRow.exe` is beside it), that's
  BackRow's own folders; otherwise "BackRow player test". `carry_over.rs` brings over what BackRow
  0.2.0 kept, with `local_storage.rs` reading its window's part, and `movie_files.rs` finds the
  movies it downloaded.
- `identity.rs` is what Windows knows the app by, `server.rs` finds the room server, and `updates.rs`
  gets new versions, when installed, and runs their installer on closing.
- `skips.rs` finds out when the intro and credits are, and says when to offer to skip them and when the
  next episode starts. `skips_view.rs` has the buttons for it.
- `watching.rs` remembers how far the movies and shows that were started got.
- `my_list.rs` keeps what was put aside for later, and `my_list_view.rs` has its screen and button.
- `browse.rs` is what the browsing screens know and do, `pictures.rs` their posters, and
  `browse_view.rs` how they look, `join_view.rs` the page for joining a party. `ticket.rs` is
  the ticket on it, and how it moves.
- `ui.rs` is the window, `player.rs` what's over the movie, `player_panels.rs` what opens over it
  (episodes, the download, the host's tools), `people_view.rs` who's in the room, the chat and the
  invite, `captions_view.rs` the subtitle menu, `lines_view.rs` the list of lines to press in it,
  `downloads_view.rs` the download buttons and the page of downloads, `settings_view.rs` the
  settings, and `widgets.rs` the pieces they use.
- The look is the website's at night: its red, pink and dark wine, all named in `widgets.rs`, and the
  fonts in `fonts/` (Schibsted Grotesk, Anton, and Lalezar for Arabic headings; SIL Open Font
  License).

## Build

Rune has no releases, so `Cargo.toml` pins one commit of it. On Windows, with Rust and Visual
Studio's C++ build tools:

```powershell
cargo build --release
./scripts/fetch-mpv.ps1 -To target/release
```

On Linux it needs `libmpv2` and OpenSSL's headers. `cargo test` runs the checks.

`./scripts/make-installer.ps1 -Player FOLDER -To setup` makes `BackRow-Setup.exe` from a folder with
the program and libmpv in it, with electron-builder, as BackRow 0.2.0's was made. That's why 0.2.0
takes it as an update. `latest.yml` beside it is what the app reads to find a new version.

`./scripts/try-update.ps1` installs 0.2.0, updates it to that installer, and checks what came over,
invite links, this app's own update and uninstalling. It changes the PC it runs on, so it's for
GitHub's machine.

The GitHub check "Rust player" builds it on Windows, opens the browsing screens and the clips in
`testdata`, plays one as a torrent, and keeps the player and pictures of it.

It then goes through the features as a person would, with `scripts/check-features.ps1`: it presses
buttons by the names that screen readers get, and checks what comes of it, alone and with a friend.
`scripts/stand-in.mjs` gives it a show to play, and makes the room server answer late. A new feature
gets a part of its own there. To try one on Windows before it goes to `rust-rune-player`, push it to
a branch named `try-something`; a push that only changes those two scripts uses the last player that
was built, which takes 5 minutes.

For testing: `BACKROW_OLD_FOLDER` is where to carry over from, `BACKROW_UPDATES` where to look for
updates. `backrow-player [movie, .torrent file or magnet link] [--room] [--join LINK] [--name
NAME]`. `BACKROW_SERVER` picks another room server, `BACKROW_VIDEO=software` skips the graphics card
layer (`layer` insists on it), `BACKROW_MPV` sets mpv options (`ao=null,mute=yes`), `BACKROW_FOLDER`
moves the downloads and data, and `BACKROW_LOG=1` prints mpv's log. `cargo run --example share -- MOVIE
[KB_PER_SEC]` shares a movie as a torrent on this PC only.

Not here yet: torrents' web seeds, which BackRow also downloads from.
