#!/usr/bin/env bash
# Rootless reconstruction of the verified Debian 13 cloud compiler environment.
# No Codex, no system installs, no private data. Only public pinned tools.
set -euo pipefail
if [[ $# != 1 || -z ${1:-} ]]; then
  echo "Usage: ${0##*/} NEW_TOOLCHAIN_DIRECTORY" >&2; exit 2
fi
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || exit 2
grep -Fxq VERSION_ID=13 /etc/os-release || grep -Fxq 'VERSION_ID="13"' /etc/os-release || { echo "Debian 13 required." >&2; exit 2; }
for t in apt-get dpkg-deb curl sha256sum git gcc g++ pkg-config realpath file; do
  command -v "$t" >/dev/null || { echo "Missing host tool: $t" >&2; exit 2; }
done
root=$(realpath -m -- "$1")
# pkg-config treats whitespace inside its sysroot value inconsistently.
[[ "$root" != *[[:space:]:]* ]] || { echo "Toolchain directory must not contain whitespace or a colon." >&2; exit 2; }
mkdir -- "$root"
root=$(cd -- "$root" && pwd -P)
mkdir -p "$root/apt"/{lists/partial,archives/partial,sourceparts,debs,sysroot} "$root"/{cargo,rustup}
cat >"$root/apt/sources.list" <<'SOURCES'
deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg check-valid-until=no] https://snapshot.debian.org/archive/debian/20261215T000000Z/ trixie main
deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg check-valid-until=no] https://snapshot.debian.org/archive/debian/20261215T000000Z/ trixie-updates main
deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg check-valid-until=no] https://snapshot.debian.org/archive/debian-security/20261215T000000Z/ trixie-security main
SOURCES
apt_options=(-o "Dir::Etc::sourcelist=$root/apt/sources.list" -o "Dir::Etc::sourceparts=$root/apt/sourceparts" -o "Dir::State::lists=$root/apt/lists" -o "Dir::Cache::archives=$root/apt/archives" -o Debug::NoLocking=true -o APT::Get::List-Cleanup=0)
apt-get "${apt_options[@]}" update
packages=(
  "binutils-mingw-w64-x86-64=2.44-3+12+b1"
  "cmake-data=3.31.6-2"
  "cmake=3.31.6-2"
  "fonts-dejavu-core=2.37-8"
  "fonts-noto-cjk=1:20240730+repack1-1"
  "g++-mingw-w64-x86-64-posix=14.2.0-19+27+b1"
  "gcc-mingw-w64-base=14.2.0-19+27+b1"
  "gcc-mingw-w64-x86-64-posix-runtime=14.2.0-19+27+b1"
  "gcc-mingw-w64-x86-64-posix=14.2.0-19+27+b1"
  "libasound2-dev=1.2.14-1+deb13u1"
  "libasound2-plugins=1.2.12-2+b1"
  "libasound2t64=1.2.14-1+deb13u1"
  "libbrotli-dev=1.1.0-2+deb13u1"
  "libbrotli1=1.1.0-2+deb13u1"
  "libbz2-1.0=1.0.8-6"
  "libbz2-dev=1.0.8-6"
  "libclang-19-dev=1:19.1.7-3+b1"
  "libclang-common-19-dev=1:19.1.7-3+b1"
  "libclang1-19=1:19.1.7-3+b1"
  "libdbus-1-3=1.16.6-0+deb13u1"
  "libdbus-1-dev=1.16.6-0+deb13u1"
  "libdrm-amdgpu1=2.4.124-2"
  "libdrm-intel1=2.4.124-2"
  "libdrm2=2.4.124-2"
  "libegl-dev=1.7.0-1+b2"
  "libegl1=1.7.0-1+b2"
  "libelf1t64=0.192-4"
  "libexpat1-dev=2.9.0-1~deb13u1"
  "libexpat1=2.9.0-1~deb13u1"
  "libffi-dev=3.4.8-2"
  "libffi8=3.4.8-2"
  "libfontconfig-dev=2.15.0-2.3"
  "libfontconfig1=2.15.0-2.3"
  "libfontenc1=1:1.1.8-1+b2"
  "libfreetype-dev=2.13.3+dfsg-1+deb13u2"
  "libfreetype6=2.13.3+dfsg-1+deb13u2"
  "libgl-dev=1.7.0-1+b2"
  "libgl1=1.7.0-1+b2"
  "libharfbuzz-cairo0=10.2.0-1+deb13u1"
  "libharfbuzz-dev=10.2.0-1+deb13u1"
  "libharfbuzz-gobject0=10.2.0-1+deb13u1"
  "libharfbuzz-icu0=10.2.0-1+deb13u1"
  "libharfbuzz0b=10.2.0-1+deb13u1"
  "libpipewire-0.3-0t64=1.4.2-1"
  "libpipewire-0.3-dev=1.4.2-1"
  "libpng-dev=1.6.48-1+deb13u6"
  "libpng16-16t64=1.6.48-1+deb13u6"
  "libpulse-dev=17.0+dfsg1-2+b1"
  "libpulse-mainloop-glib0=17.0+dfsg1-2+b1"
  "libpulse0=17.0+dfsg1-2+b1"
  "libpulsedsp=17.0+dfsg1-2+b1"
  "librhash1=1.4.5-1"
  "libspa-0.2-dev=1.4.2-1"
  "libssl-dev=3.5.10-1~deb13u1"
  "libssl3t64=3.5.10-1~deb13u1"
  "libudev-dev=257.13-1~deb13u1"
  "libudev1=257.13-1~deb13u1"
  "libuv1t64=1.50.0-2"
  "libvulkan-dev=1.4.309.0-1"
  "libvulkan1=1.4.309.0-1"
  "libwayland-bin=1.23.1-3"
  "libwayland-client0=1.23.1-3"
  "libwayland-cursor0=1.23.1-3"
  "libwayland-dev=1.23.1-3"
  "libwayland-egl1=1.23.1-3"
  "libwayland-server0=1.23.1-3"
  "libx11-6=2:1.8.12-1"
  "libx11-dev=2:1.8.12-1"
  "libx11-xcb-dev=2:1.8.12-1"
  "libx11-xcb1=2:1.8.12-1"
  "libxau-dev=1:1.0.11-1"
  "libxau6=1:1.0.11-1"
  "libxcb-dri3-0=1.17.0-2+b1"
  "libxcb-present0=1.17.0-2+b1"
  "libxcb-randr0-dev=1.17.0-2+b1"
  "libxcb-randr0=1.17.0-2+b1"
  "libxcb-render0-dev=1.17.0-2+b1"
  "libxcb-render0=1.17.0-2+b1"
  "libxcb-shape0-dev=1.17.0-2+b1"
  "libxcb-shape0=1.17.0-2+b1"
  "libxcb-shm0-dev=1.17.0-2+b1"
  "libxcb-shm0=1.17.0-2+b1"
  "libxcb-sync1=1.17.0-2+b1"
  "libxcb-xfixes0-dev=1.17.0-2+b1"
  "libxcb-xfixes0=1.17.0-2+b1"
  "libxcb-xkb-dev=1.17.0-2+b1"
  "libxcb-xkb1=1.17.0-2+b1"
  "libxcb1-dev=1.17.0-2+b1"
  "libxcb1=1.17.0-2+b1"
  "libxcursor-dev=1:1.2.3-1"
  "libxcursor1=1:1.2.3-1"
  "libxdmcp-dev=1:1.1.5-1"
  "libxdmcp6=1:1.1.5-1"
  "libxdo3=1:3.20160805.1-5.1"
  "libxext-dev=2:1.3.4-1+b3"
  "libxext6=2:1.3.4-1+b3"
  "libxfixes-dev=1:6.0.0-2+b4"
  "libxfixes3=1:6.0.0-2+b4"
  "libxfont2=1:2.0.6-1+deb13u1"
  "libxi-dev=2:1.8.2-1"
  "libxi6=2:1.8.2-1"
  "libxinerama-dev=2:1.1.4-3+b4"
  "libxinerama1=2:1.1.4-3+b4"
  "libxkbcommon-dev=1.7.0-2"
  "libxkbcommon-x11-0=1.7.0-2"
  "libxkbcommon-x11-dev=1.7.0-2"
  "libxkbcommon0=1.7.0-2"
  "libxrandr-dev=2:1.5.4-1+b3"
  "libxrandr2=2:1.5.4-1+b3"
  "libxrender-dev=1:0.9.12-1"
  "libxrender1=1:0.9.12-1"
  "libxshmfence1=1.3.3-1"
  "libzstd1=1.5.7+dfsg-1+deb13u1"
  "mesa-vulkan-drivers=25.0.7-2+deb13u1"
  "mingw-w64-common=12.0.0-5"
  "mingw-w64-x86-64-dev=12.0.0-5"
  "pulseaudio-utils=17.0+dfsg1-2+b1"
  "pulseaudio=17.0+dfsg1-2+b1"
  "x11proto-dev=2024.1-1"
  "xauth=1:1.1.2-1.1"
  "xdotool=1:3.20160805.1-5.1"
  "xserver-common=2:21.1.16-1.3+deb13u4"
  "xvfb=2:21.1.16-1.3+deb13u4"
  "zlib1g-dev=1:1.3.dfsg+really1.3.1-1+deb13u1"
  "zlib1g=1:1.3.dfsg+really1.3.1-1+deb13u1"
)
(
  cd "$root/apt/debs"
  apt-get "${apt_options[@]}" download "${packages[@]}"
  for deb in *.deb; do dpkg-deb -x "$deb" "$root/apt/sysroot"; done
)
# Exact official installer observed and checksum matched on 2026-12-22.
curl --fail --location --silent --show-error --max-time 120 https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init -o "$root/rustup-init"
printf '%s  %s\n' dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 "$root/rustup-init" | sha256sum --check
chmod +x "$root/rustup-init"
CARGO_HOME="$root/cargo" RUSTUP_HOME="$root/rustup" "$root/rustup-init" -y --no-modify-path --profile minimal --default-toolchain 1.100.1
cat >"$root/linux-env.sh" <<'ENV'
ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
export CARGO_HOME="$ROOT/cargo" RUSTUP_HOME="$ROOT/rustup" RUSTUP_TOOLCHAIN=1.100.1
SYSROOT="$ROOT/apt/sysroot"
export PATH="$CARGO_HOME/bin:$SYSROOT/usr/bin:$PATH"
export PKG_CONFIG_SYSROOT_DIR="$SYSROOT"
export PKG_CONFIG_PATH="$SYSROOT/usr/lib/x86_64-linux-gnu/pkgconfig:$SYSROOT/usr/share/pkgconfig"
export CPATH="$SYSROOT/usr/include:$SYSROOT/usr/include/x86_64-linux-gnu"
export LIBRARY_PATH="$SYSROOT/usr/lib/x86_64-linux-gnu"
export LD_LIBRARY_PATH="$SYSROOT/usr/lib/x86_64-linux-gnu"
export LIBCLANG_PATH="$SYSROOT/usr/lib/llvm-19/lib"
export BINDGEN_EXTRA_CLANG_ARGS="-isystem $SYSROOT/usr/lib/llvm-19/lib/clang/19/include -I$SYSROOT/usr/include -I$SYSROOT/usr/include/x86_64-linux-gnu"
export CARGO_NET_GIT_FETCH_WITH_CLI=true CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
ENV
source "$root/linux-env.sh"
rustup target add x86_64-pc-windows-gnu
rustc --version
cmake --version
pkg-config --cflags --libs alsa fontconfig xkbcommon wayland-client x11 libpipewire-0.3
printf 'int main(void) { return 0; }\n' >"$root/compiler-probe.c"
x86_64-w64-mingw32-gcc-posix "$root/compiler-probe.c" -o "$root/compiler-probe.exe"
file "$root/compiler-probe.exe"
printf 'Toolchain prepared. Source %s/linux-env.sh, then fetch the pinned application lock. No application was built or executed.\n' "$root"
