#!/usr/bin/env bash
# Builds the Rust part of both test apps, and puts it where Gradle takes it from.
# Usage: build-rust.sh [arm64-v8a] [x86_64]     (needs ANDROID_NDK_LATEST_HOME)
set -euo pipefail
cd "$(dirname "$0")"
bin="${ANDROID_NDK_LATEST_HOME:?}/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ $# -gt 0 ] || set -- arm64-v8a x86_64

for abi in "$@"; do
  case "$abi" in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown ABI: $abi" >&2; exit 2 ;;
  esac
  under="${target//-/_}"
  export "CC_$under=$bin/${target}26-clang" "CXX_$under=$bin/${target}26-clang++"
  export "AR_$under=$bin/llvm-ar" "RANLIB_$under=$bin/llvm-ranlib"
  export "CARGO_TARGET_${under^^}_LINKER=$bin/${target}26-clang"
  cargo build --release --locked --lib --target "$target" -p backrow-phone -p backrow-rune
  mkdir -p "compose/build/rust/$abi" "rune/app/build/rust/$abi"
  cp "target/$target/release/libbackrow_phone.so" "compose/build/rust/$abi/"
  cp "target/$target/release/libbackrow_rune.so" "rune/app/build/rust/$abi/"
done

rune=$(cargo metadata --format-version 1 --locked | jq -r '.packages[] | select(.name == "rune") | .manifest_path')
rm -rf rune/app/build/rune-host
mkdir -p rune/app/build/rune-host
cp -r "$(dirname "$rune")/android/src/main/java/." rune/app/build/rune-host/
