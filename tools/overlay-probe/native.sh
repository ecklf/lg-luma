#!/bin/sh
set -eu
cd "$(dirname "$0")/../.."
ndk=$(realpath "${WEBOS_NDK:-.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot}")
cc="$ndk/bin/arm-webos-linux-gnueabi-gcc"
sysroot=$("$cc" -print-sysroot)
out="$PWD/.build/native-overlay"
mkdir -p "$out"

# The published SDL2 archives predate webosbrew/SDL-webOS#19.
rev=50a17c0539ff26ef571cc05d7c703af59ae68332
archive="$out/$rev.tar.gz"
if [ ! -f "$archive" ]; then
  curl -fsSL "https://codeload.github.com/webosbrew/SDL-webOS/tar.gz/$rev" -o "$archive.tmp"
  mv "$archive.tmp" "$archive"
fi
echo "e23567121840937f589db56afb51a1a3b54dcdab20ba8e98bddb9be8ee0f94d8  $archive" | sha256sum -c -
tar xzf "$archive" -C "$out"
src="$out/SDL-webOS-$rev"
scanner="$ndk/bin/wayland-scanner"
if [ -n "${NIX_CC:-}" ] && [ -f /etc/NIXOS ]; then
  # Run the SDK's host tool with Nix's loader, keeping its relative RPATH.
  printf '#!/bin/sh\nexec "%s" "%s" "$@"\n' "$(cat "$NIX_CC/nix-support/dynamic-linker")" "$scanner" > "$out/scanner"
  chmod +x "$out/scanner"
  scanner="$out/scanner"
fi
export PKG_CONFIG_PATH= PKG_CONFIG_SYSROOT_DIR="$sysroot"
export PKG_CONFIG_LIBDIR="$sysroot/usr/lib/pkgconfig:$sysroot/usr/share/pkgconfig"
cmake -S "$src" -B "$out/build" -DCMAKE_TOOLCHAIN_FILE="$ndk/share/buildroot/toolchainfile.cmake" \
  -DWAYLAND_SCANNER="$scanner" -DGAWK="$(command -v gawk)" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
  -DCMAKE_BUILD_TYPE=Release -DWEBOS=ON -DSDL_WEBOS_BROKEN_ABI=OFF -DSDL_STATIC=OFF -DSDL_CCACHE=OFF \
  -DSDL_OFFSCREEN=OFF -DSDL_DISKAUDIO=OFF -DSDL_DUMMYAUDIO=OFF -DSDL_DUMMYVIDEO=OFF -DSDL_KMSDRM=OFF
cmake --build "$out/build" --target SDL2 --parallel "${JOBS:-4}"

export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER="$cc"
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_RUSTFLAGS="-C target-cpu=cortex-a9 -C target-feature=+thumb-mode,-neon,-soft-float -C link-arg=--sysroot=$sysroot -C link-arg=-Wl,-rpath,\$ORIGIN/lib -L native=$out/build"
export CARGO_TARGET_DIR="$out/target"
export CC_armv7_unknown_linux_gnueabi="$cc"
export AR_armv7_unknown_linux_gnueabi="$ndk/bin/arm-webos-linux-gnueabi-ar"
export CFLAGS_armv7_unknown_linux_gnueabi="--sysroot=$sysroot"
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=/ PKG_CONFIG_LIBDIR="$out/pkgconfig"
mkdir -p "$PKG_CONFIG_LIBDIR"
printf 'Name: sdl2\nDescription: SDL-webOS overlay\nVersion: 2.30.12\nLibs: -L%s/build -lSDL2\n' "$out" > "$PKG_CONFIG_LIBDIR/sdl2.pc"
export CARGO_PROFILE_RELEASE_OPT_LEVEL=z
cargo build --locked --release --target armv7-unknown-linux-gnueabi -p luma -p luma-tv-helper --bin luma --bin luma-helper --features webos,native-probe
node tools/overlay-probe/package-native.mjs "$src"
