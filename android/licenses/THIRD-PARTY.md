# What BackRow is made with

BackRow itself is under the MIT License: https://github.com/omarabady1/backrow

## The player

The player is mpv (https://mpv.io), with FFmpeg (https://ffmpeg.org), under the GNU Lesser General Public License, version 2.1 or later, and for some parts version 3. They're the files libmpv.so and libav*.so, libswresample.so and libswscale.so in the app. Both licenses are below, with the GNU General Public License that version 3 builds on.

BackRow builds them with android/build-mpv.sh, in its own repository. It names the versions of all the sources, and builds them again, changed if you like. The app loads them as separate files, so an app with your own build of them works the same.

- mpv's source: https://github.com/mpv-player/mpv
- FFmpeg's source: https://github.com/FFmpeg/FFmpeg
- How they're put together: https://github.com/jarnedemeulemeester/libmpv-android, under the MIT License

In libmpv.so and libavcodec.so are also:

- libass, https://github.com/libass/libass, ISC License
- libplacebo, https://github.com/haasn/libplacebo, LGPL 2.1 or later
- FriBidi, https://github.com/fribidi/fribidi, LGPL 2.1 or later
- HarfBuzz, https://github.com/harfbuzz/harfbuzz, MIT License
- FreeType, https://freetype.org, FreeType License. Portions of this software are copyright The FreeType Project (www.freetype.org). All rights reserved.
- Fontconfig, https://www.freedesktop.org/wiki/Software/fontconfig, MIT License
- libunibreak, https://github.com/adah1972/libunibreak, zlib License
- libxml2, https://gitlab.gnome.org/GNOME/libxml2, MIT License
- Lua 5.2, https://www.lua.org, MIT License
- dav1d, https://code.videolan.org/videolan/dav1d, BSD 2-Clause License
- Mbed TLS, https://github.com/Mbed-TLS/mbedtls, Apache License 2.0
- curl, https://curl.se, curl License

## The screens

Jetpack Compose and the other AndroidX libraries, and Kotlin's, are under the Apache License 2.0, which is below.

## Letters

Schibsted Grotesk, Anton and Lalezar are under the SIL Open Font License, which is below.

## Rust libraries
