# BackRow on Android: a test app

A small app to try before a real Android version is built, with its screens in Kotlin with Jetpack
Compose. It starts or joins a party, with the 8-digit code BackRow on a PC uses, and plays a movie
from the phone, a direct link, or a sample that comes along (1080p HEVC with AC-3 sound and Arabic
subtitles). There are no torrents, addons, chat or online subtitles.

## How it's put together

- `compose/` is the screens.
- `engine/` is the rest, in Rust: `engine.rs` keeps the movie where the room is, and
  `phone.rs` is Android's part. The room, its messages, the clock and mpv are the Windows app's own
  files from `../rust/src`.
- `shared/` is the Kotlin between them: the surface mpv draws on, and choosing a file.
- The movie is on a surface of its own under the screens. mpv draws picture and subtitles there, with
  the phone's video chip decoding. The subtitles use the phone's own fonts.
- mpv comes ready-made from
  [libmpv-android](https://github.com/jarnedemeulemeester/libmpv-android), a GPL build, so this test
  app as a whole is under the GPL 3. A released app under BackRow's own license needs an LGPL build.

## Build

With the Android SDK, the newest NDK, Rust and Gradle 9.9:

```sh
./build-rust.sh
gradle assembleRelease
```

The GitHub check "Android test app" does that, and goes through the app on an emulator with
`scripts/check.py`: alone, and in a party with `engine/examples/friend.rs`.
