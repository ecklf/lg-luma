#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
ndk=$(realpath "${WEBOS_NDK:-.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot}")
# Use the caller's validated sysroot, including the relocated macOS SDK fallback.
sysroot=${1:-$("$ndk/bin/arm-webos-linux-gnueabi-gcc" -print-sysroot)}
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
mkdir -p "$out/lib"
cp -L "$out/build/libSDL2-2.0.so.0" "$out/lib/"
