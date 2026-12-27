# Moving BackRow to Rust

BackRow was an Electron app until 0.2.0, and is this Rust one since 0.3.0. This is the list of what
the old one did, kept so nothing gets lost: `[x]` is here, `[ ]` isn't.

## 1. Browsing

- [x] Home, Movies, Shows and Anime, as rows of posters from the addons; Movies and Shows have a row
      per genre
- [x] A big title on top, one of the first ten of the first list
- [x] Rows load as they near the screen and bring more as they're scrolled; arrows move them along
- [x] Search across every addon, by kind
- [x] A title's page: backdrop, logo, facts, genres, story, people, seasons and episodes
- [x] Play goes to the episode played last on this PC, else the first one that's out
- [x] Addons: add by link, turn on and off, remove; Cinemeta comes with it
- [x] New here: the source that's playing, or was used last time, is marked and comes first
- [x] Choosing a source: each addon's sources as it answers, torrents and direct links, and the
      question about rights
- [x] Answers and pictures kept on disk (60 MB and 300 MB), and used when an addon is down
- [x] Playing a file from this PC from a title's page
- [x] New here: Home starts with what was begun and not finished, and the next episodes of shows
- [x] Leaving the movie comes back to the same spot
- [x] The mouse's back button, Alt+Left and Escape step back

## 2. Parties, downloads and settings

- [x] Join by invite link, start a room, invite friends while watching
- [x] New here: an 8-digit invite code beside the link (friends on 0.2.0 need the link)
- [x] Who's in the room, with their faces and how they're doing, and a button for it at the top
- [x] In step: play, pause, seek, waiting for someone who's loading
- [x] New here: a pause ends once everyone has pressed play, and the movie waits for someone whose
      connection drops. Carrying on without someone is gone
- [x] Chat with the movie's time, jump to a message's time, a pop-up while the chat is closed
- [x] Every movie gets a room of its own, so inviting friends is one press; with no internet for the
      room, it plays without one
- [x] Starting an empty party
- [x] Past parties: rejoin, start again, remove
- [x] Ending a party for everyone, and stopping the movie for everyone
- [x] Removing someone from the room. "Wait for everyone" is always on now
- [x] Keep or delete a movie when the party ends; deleted after 7 days without an answer
- [x] The downloads list: keep, show in folder, delete
- [x] Settings: name, movies folder, always keep, download speed, upload limit
- [x] Pausing the download from the player, and changing its speed there
- [x] "Their BackRow is out of date", and how everyone's copy and connection is doing
- [ ] Web seeds of torrents (librqbit has none)

## 3. In the player

- [x] Sound and subtitle tracks from the file, subtitle files from this PC
- [x] Volume, mute, full screen, keys
- [x] Finding subtitles online (Arabic and English), and sharing them with the room
- [x] The host's subtitle choice and timing for everyone
- [x] Subtitle timing, size, position and background; remembering the choice
- [x] New: subtitles from another copy of the movie are timed to this one by themselves
- [x] New here: pressing the line that's heard moves the subtitles there
- [x] Your own copy of the movie instead of the download: remembered, checked, with its own timing
- [x] The episode list in the player, and changing the source from the same spot
- [x] New here: buttons for the episodes before and after, and the time where the mouse is on the
      seek bar
- [x] New here: the next episode goes on with the same kind of subtitles and the same soundtrack
- [x] The host's tools: load a movie, pick a file, a link or a torrent
- [x] Direct links checked at every redirect, as the app does
- [x] Chat opened and closed over the movie the way the app does it

## 4. Becoming BackRow

- [x] Name, member ids, host keys, subtitle choices and last episodes, read straight from what the
      released app's window saved (Chromium's LevelDB), so no last Electron version is needed
- [x] Settings, downloads, parties and addons carried over from the released app, once. Its own
      folder is only read
- [x] Movies it downloaded carry on from what's there
- [x] `backrow://` invite links open the app, and a second start hands over to the first
- [x] Finding the room server by `server.json`
- [x] The installer, which the released app's updater takes as its next version
- [x] Updates
- [x] The release itself, 0.3.0, with the new website

Left out on purpose: the film stills of the old first screen, which is gone. The website has none either.
