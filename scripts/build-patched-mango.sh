#!/usr/bin/env bash
set -euo pipefail

# Build and install mangowm 0.19.13 into /usr/local/bin with the minimize_direction
# patch (leaves the distribution /usr/bin/mango RPM untouched).

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PATCH_FILE="$REPO_DIR/patches/mangowm-0.19.13-minimize-dir.patch"
MANGO_TAG="0.19.13"

if [ ! -f "$PATCH_FILE" ]; then
    echo "Error: patch file not found at $PATCH_FILE" >&2
    exit 1
fi

if command -v dnf >/dev/null 2>&1; then
    DEPS=(
        git meson ninja-build gcc pkgconf-pkg-config
        scenefx-devel wlroots-devel wayland-devel wayland-protocols-devel
        libinput-devel libxkbcommon-devel pixman-devel pcre2-devel
        libdrm-devel libxcb-devel xcb-util-wm-devel cjson-devel
        pango-devel cairo-devel libglvnd-devel
    )
    MISSING=()
    for pkg in "${DEPS[@]}"; do
        if ! rpm -q "$pkg" >/dev/null 2>&1; then
            MISSING+=("$pkg")
        fi
    done
    if [ "${#MISSING[@]}" -gt 0 ]; then
        echo "Installing missing Fedora build dependencies: ${MISSING[*]}"
        sudo dnf install -y "${MISSING[@]}"
    fi
elif command -v pacman >/dev/null 2>&1; then
    echo "Checking Arch build dependencies (ensure meson, ninja, scenefx, wlroots are installed)."
fi

WORKDIR="$(mktemp -d)"
cleanup() {
    rm -rf "$WORKDIR"
}
trap cleanup EXIT

echo "Cloning mangowm $MANGO_TAG..."
git clone --branch "$MANGO_TAG" --depth 1 https://github.com/mangowm/mango.git "$WORKDIR/mango"
cd "$WORKDIR/mango"

echo "Applying patch: $(basename "$PATCH_FILE")"
git apply --check "$PATCH_FILE"
git apply "$PATCH_FILE"

echo "Configuring meson build..."
meson setup build --prefix=/usr/local --buildtype=release
echo "Compiling with ninja..."
ninja -C build

echo "Installing mango and mmsg to /usr/local/bin..."
sudo install -m 755 build/mango /usr/local/bin/mango
sudo install -m 755 build/mmsg /usr/local/bin/mmsg

echo
echo "Done: /usr/local/bin/mango and /usr/local/bin/mmsg installed."
echo "Restart your Wayland session (log out / reboot) to run the patched /usr/local/bin/mango."
echo "Once active, mango-shell will automatically sync minimize_direction with your bar edge."
