# BackRow on Android

The same app as on Windows, with screens of its own in Kotlin with Jetpack Compose. Everything else
is the Windows app's own Rust code. It isn't released yet.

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
- `compose/` is the screens. `Areas.kt` is the other end of `view/`, and a file such as `Movie.kt`
  has an area's data and commands.
- The movie is on a surface of its own under the screens. mpv draws picture and subtitles there, with
  the phone's video chip decoding. The subtitles use the phone's own fonts.
- mpv comes ready-made from
  [libmpv-android](https://github.com/jarnedemeulemeester/libmpv-android), a GPL build, so this app
  as a whole is under the GPL 3 for now. A released app under BackRow's own license needs an LGPL
  build.

## Build

With the Android SDK, the newest NDK, Rust and Gradle 9.9:

```sh
./build-rust.sh
gradle assembleRelease
```

The GitHub check "Android test app" does that, and goes through the app on an emulator with
`scripts/check.py`, with `engine/examples/friend.rs` as someone else in the party.
