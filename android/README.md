# BackRow on Android

The same app as on Windows, with screens of its own in Kotlin with Jetpack Compose. Everything else
is the Windows app's own Rust code.

## How it's put together

- `engine/` is the Rust part. `lib.rs` takes in the Windows app's files from `../rust/src`, so a fix
  there is a fix here. Four files stand in for what a phone does its own way: `folders`,
  `own_files`, `pictures` and `shell`. `app.rs` ties it all together, as `ui.rs` does on Windows, and
  `phone.rs` is Android's part.
- `engine/src/view/` is what the screens show and what they can ask for, in areas: the movie, the
  party, the subtitles and so on. Each area is a file that turns what the app knows into JSON, and
  takes commands like `{"do": "seek", "to": 12.5}`. Kotlin is told of an area only when its JSON
  changed.
- `shared/` is the Kotlin around it: calling Rust, the surface mpv draws on, and choosing a file.
  `MovieFolder.kt` has where movies are saved: Downloads/BackRow, which needs no permission since
  Android 11, or a folder the person picks, which can need one.
  `Sound.kt` has the movie give way to calls and pulled-out headphones, and follow their buttons.
- `Updates.kt` in `shared/` and `compose/` finds, downloads and installs newer versions, with the
  Windows app's own `releases.rs` doing the first two.
- `DownloadService.kt` keeps the app going, with a notification, while something the person asked
  for downloads. What a party downloads waits while the app isn't on screen.
- `Floating.kt` keeps the movie in a small window over other apps when the person leaves while it
  plays, so nobody else's stops. Closing that window or locking the phone stops it for everyone.
- `Fill.kt` has the movie fill a screen that's wider than it is. `rust/src/engine/fill.rs` keeps
  subtitles on screen then.
- `compose/` is the screens. `Areas.kt` is the other end of `view/`, and a file such as `Movie.kt`
  has an area's data and commands. `Skips.kt` is the button past the intro and the next episode.
- `Motion.kt` has the ways everything comes, goes and moves, at the Windows app's own pace.
- The movie is on a surface of its own under the screens. mpv draws picture and subtitles there, with
  the phone's video chip decoding. The subtitles use the phone's own fonts.
- `build-mpv.sh` builds mpv and FFmpeg, the way
  [libmpv-android](https://github.com/jarnedemeulemeester/libmpv-android) does but without their GPL
  parts, so the app can stay under BackRow's own license. The app shows what it's made with and under
  which licenses, from `licenses/`.

## Build

With the Android SDK, the newest NDK, Rust and Gradle 9.9:

```sh
./build-mpv.sh      # once; what it needs is at its top
./build-rust.sh
gradle assembleRelease
```

The GitHub check "Android app" does that, and goes through the app on an emulator with
`scripts/check.py`, with `engine/examples/friend.rs` as someone else in the party. `scripts/tour.py`
looks at it as a picky person would: every page on small and large phones and on their side, the back
button, leaving and coming back, dead sources, no internet, and the animations frame by frame.

`backrowVersion` in `gradle.properties` is the app's version. As it is, this makes the test app,
"BackRow test", which is signed with a key that's open to anyone, and installs beside the real one.
`-Preal` makes the real one, unsigned.

## Release

1. Raise `backrowVersion`, push to rust-rune-player, and wait for "Android app". It also goes through
   updating, with `scripts/try-update.py`, on Android 11, 14 and 16. Start "Android subtitles" too.
2. Bring main to that commit.
3. Start "Release Android" on main with that run's number, the version and what's new. It signs the
   app that run made and publishes it. With `publish` off it only tries signing.

The PC app and the website's Download button read the repository's latest release, so an Android
release is never marked as that. Each version is a release of its own, `android-v0.1.0`, and the
release `android` always has the newest one:

- `releases/download/android/BackRow.apk` is the link to give people.
- `releases/download/android/android.yml` is what the app reads to find a newer version.

A phone only updates an app signed with the same key. BackRow's was made with `scripts/make-key.ps1`:
it's on Omar's PC, and "Release Android" has a copy that only main can use. `release-key.sha256` says
which key it is. If the key is lost, everyone has to uninstall BackRow and start over.

For testing, `am start -n app.backrow/app.backrow.compose.MovieActivity --es updates ADDRESS` has the
app look for updates in another `android.yml`, when USB debugging is on.
