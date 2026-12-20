#!/bin/sh
set -eu

# Use the webOS NDK's ARM soft-float ABI and sysroot for Rust AND SDL linking.
ROOT=$(dirname "$(dirname "$(realpath "$0")")")
: "${WEBOS_NDK:=$ROOT/.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot}"
COMPILER=bin/arm-webos-linux-gnueabi-gcc
if [ ! -x "$WEBOS_NDK/$COMPILER" ]; then
  printf 'Missing webOS compiler: %s\n' "$WEBOS_NDK/$COMPILER" >&2
  printf '%s\n' 'Run `pnpm sdk` to install the local SDK, or correct your WEBOS_NDK override.' >&2
  exit 1
fi
# Identify the binary serving the paired page, even after an in-place update.
LUMA_REVISION=$(git -C "$ROOT" rev-parse --short=10 HEAD 2>/dev/null || echo local)
export LUMA_REVISION
WEBOS_NDK=$(realpath "$WEBOS_NDK")
CC="$WEBOS_NDK/$COMPILER"
SYSROOT=$("$CC" -print-sysroot)
# Some relocated macOS SDKs report a nonexistent compiler-relative sysroot.
if [ ! -f "$SYSROOT/usr/include/stdint.h" ]; then
  SYSROOT="$WEBOS_NDK/arm-webos-linux-gnueabi/sysroot"
fi
[ -f "$SYSROOT/usr/include/stdint.h" ] || { printf '%s\n' "Missing webOS sysroot headers: $SYSROOT" >&2; exit 1; }
node "$ROOT/tools/webos-runtime.mjs"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER="$CC"
# The target's soft-float *calling convention* is required by webOS, but its
# default software FP codegen is not. Match the NDK's ARMv7/VFP baseline while
# retaining the gnueabi ABI; keep NEON off for portable Rust scalar code.
# Cortex-A9 supports Thumb-2; use its denser instructions for the TV binaries.
export CARGO_PROFILE_RELEASE_OPT_LEVEL="${CARGO_PROFILE_RELEASE_OPT_LEVEL:-z}"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS="${CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS:-} -C target-cpu=cortex-a9 -C target-feature=+thumb-mode,-neon,-soft-float -C link-arg=--sysroot=$SYSROOT -C link-arg=-Wl,-rpath,\$ORIGIN/lib"
# An executable-only Home mount changes $ORIGIN to /usr/bin. These fallbacks must
# work before Rust startup; keep the installation list shared with native discovery.
while IFS= read -r directory; do
  export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS="$CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS -C link-arg=-Wl,-rpath,$directory/lib"
done < "$ROOT/tv/install-directories.txt"
export CC_armv7_unknown_linux_gnueabi="$CC"
export AR_armv7_unknown_linux_gnueabi="$WEBOS_NDK/bin/arm-webos-linux-gnueabi-ar"
export CFLAGS_armv7_unknown_linux_gnueabi="${CFLAGS_armv7_unknown_linux_gnueabi:-} --sysroot=$SYSROOT"
export PKG_CONFIG_ALLOW_CROSS=1
# Nix's desktop SDL pkg-config path must not leak into this ARM build.
export PKG_CONFIG_PATH=
# This metadata contains absolute paths to the verified cross-built SDL runtime,
# so pkg-config must not prepend the target sysroot to those build-host paths.
export PKG_CONFIG_SYSROOT_DIR=/
export PKG_CONFIG_LIBDIR="$ROOT/.build/sdl-webos/pkgconfig"
features=webos
if [ "${LUMA_SWITCHER:-}" = 1 ]; then
  features=webos,switcher
fi
exec cargo build --locked --manifest-path "$ROOT/Cargo.toml" --package luma --package luma-tv-helper --target armv7-unknown-linux-gnueabi --features "$features" --release
