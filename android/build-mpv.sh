#!/usr/bin/env bash
# Builds mpv and FFmpeg for the app, without their GPL parts, and puts them where Gradle takes them
# from. Usage: build-mpv.sh [arm64-v8a] [x86_64]     (needs ANDROID_HOME)
#
# The build is libmpv-android's own, at one commit, which also says which version of each library it
# takes. On Ubuntu it needs autoconf, gperf, libtool, meson, nasm, ninja-build, pkg-config and
# python3-jinja2.
set -euo pipefail
cd "$(dirname "$0")"
commit=d36e3ce544d43d109941bccb61ba1b132676baf2
app=$PWD
work=$PWD/target/mpv
[ $# -gt 0 ] || set -- arm64-v8a x86_64

# Starts over when this file has changed.
if ! cmp -s "$app/build-mpv.sh" "$work/made-by"; then
  rm -rf "$work"
  git init -q "$work"
  git -C "$work" fetch -q --depth 1 https://github.com/jarnedemeulemeester/libmpv-android "$commit"
  git -C "$work" checkout -q FETCH_HEAD
  cd "$work/buildscripts"
  sed -i 's/--enable-{gpl,version3}/--enable-version3/' scripts/ffmpeg.sh
  sed -i 's/-Dlibmpv=true/-Dlibmpv=true -Dgpl=false/' scripts/mpv.sh
  # mbedTLS's own build leaves this out, and libmpv.so can't take it in then.
  sed -i 's/^make -j$cores no_test/CFLAGS="-O2 -fPIC" &/' scripts/mbedtls.sh
  # All from GitHub, which is reachable where the projects' own servers aren't.
  sed -i -e 's#https://code.videolan.org/videolan/dav1d#https://github.com/videolan/dav1d#' \
    -e 's#https://code.videolan.org/videolan/libplacebo#https://github.com/haasn/libplacebo#' \
    -e 's#https://gitlab.freedesktop.org/#https://github.com/#' \
    -e 's#https://gitlab.gnome.org/#https://github.com/#' \
    -e 's#https://curl.se/download/#https://github.com/curl/curl/releases/download/curl-${v_curl//./_}/#' \
    include/download-deps.sh
  # And Lua from Ubuntu, for the same reason.
  mkdir -p deps/lua
  curl -fsSL -o lua.tar.gz http://archive.ubuntu.com/ubuntu/pool/universe/l/lua5.2/lua5.2_5.2.4.orig.tar.gz
  echo "86fb7e23cbbddfcd92684e5f8017ff41c9112251d1656dbece415a97fad171c0  lua.tar.gz" | sha256sum -c --quiet
  tar -xzf lua.tar.gz -C deps/lua --strip-components=1
  mkdir -p sdk
  ln -s "${ANDROID_HOME:?}" sdk/android-sdk-linux
  ./include/download-deps.sh
  cp "$app/build-mpv.sh" "$work/made-by"
fi

cd "$work/buildscripts"
source include/depinfo.sh
if [ ! -d "$ANDROID_HOME/ndk/$v_ndk" ]; then
  yes | "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$ANDROID_HOME" "ndk;$v_ndk" > /dev/null || true
fi
bin=$PWD/sdk/android-sdk-linux/ndk/$v_ndk/toolchains/llvm/prebuilt/linux-x86_64
for abi in "$@"; do
  case "$abi" in
    arm64-v8a) arch=arm64 triple=aarch64-linux-android ;;
    x86_64) arch=x86_64 triple=x86_64-linux-android ;;
    *) echo "unknown ABI: $abi" >&2; exit 2 ;;
  esac
  ./build.sh --arch "$arch" mpv
  to=$app/compose/build/mpv/$abi
  rm -rf "$to"
  mkdir -p "$to"
  for library in mpv avcodec avdevice avfilter avformat avutil swresample swscale; do
    "$bin/bin/llvm-strip" --strip-unneeded -o "$to/lib$library.so" "prefix/$abi/lib/lib$library.so"
  done
  "$bin/bin/llvm-strip" --strip-unneeded -o "$to/libc++_shared.so" \
    "$bin/sysroot/usr/lib/$triple/libc++_shared.so"
  # FFmpeg says which license it was built under.
  strings "$to/libavcodec.so" | grep "license: LGPL version 3 or later$" || {
    echo "This FFmpeg isn't under the LGPL:" >&2
    strings "$to/libavcodec.so" | grep "GPL version" >&2
    exit 1
  }
done
