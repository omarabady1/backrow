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

if [ ! -d "$work/buildscripts/deps/mpv" ]; then
  rm -rf "$work"
  git init -q "$work"
  git -C "$work" fetch -q --depth 1 https://github.com/jarnedemeulemeester/libmpv-android "$commit"
  git -C "$work" checkout -q FETCH_HEAD
  cd "$work/buildscripts"
  sed -i 's/--enable-{gpl,version3}/--enable-version3/' scripts/ffmpeg.sh
  sed -i 's/-Dlibmpv=true/-Dlibmpv=true -Dgpl=false/' scripts/mpv.sh
  # Its own build leaves this out, and libmpv.so can't take it in then.
  sed -i 's/^make -j$cores no_test/CFLAGS="-O2 -fPIC" &/' scripts/mbedtls.sh
  grep -q fPIC scripts/mbedtls.sh
  mkdir -p sdk
  ln -s "${ANDROID_HOME:?}" sdk/android-sdk-linux
  IN_CI=1 ANDROID_HOME=$PWD/sdk/android-sdk-linux ./include/download-sdk.sh
  ./include/download-deps.sh
fi

cd "$work/buildscripts"
source include/depinfo.sh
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
  cp "$bin/sysroot/usr/lib/$triple/libc++_shared.so" "$to/"
  # FFmpeg says which license it was built under.
  strings "$to/libavcodec.so" | grep "license: LGPL version 3 or later$" || {
    echo "This FFmpeg isn't under the LGPL:" >&2
    strings "$to/libavcodec.so" | grep "GPL version" >&2
    exit 1
  }
done
