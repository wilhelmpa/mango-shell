#!/usr/bin/env bash
set -euo pipefail

# Standalone distro-agnostic setup script for mango-shell (Arch, Fedora, Debian/Ubuntu, openSUSE).
REPO_DIR="$(cd -- "$(dirname -- "$0")" && pwd)"
INSTALL_PKGS=1
BUILD_SHELL=1
INSTALL_WEBAPPS=0
INSTALL_ICONS=1
BUILD_MANGO_PATCHES=0

usage() {
  cat <<'EOF'
Usage: ./install.sh [options]
  --no-pkgs              Skip system package installation
  --no-build             Skip building mango-shell-rs
  --no-icons             Skip downloading Colloid-Nord base icon theme if missing
  --with-webapps         Also install frameless GPU WebApps (YouTube, Gmail, Calendar, WhatsApp, Docs/Sheets/Slides)
  --with-mango-patches   Also clone, patch, build and install patched mangowm 0.19.13 into /usr/local/bin
  -h, --help             Show this help
EOF
}

for arg in "$@"; do
  case "$arg" in
    --no-pkgs) INSTALL_PKGS=0 ;;
    --no-build) BUILD_SHELL=0 ;;
    --no-icons) INSTALL_ICONS=0 ;;
    --with-webapps) INSTALL_WEBAPPS=1 ;;
    --with-mango-patches) BUILD_MANGO_PATCHES=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

detect_distro() {
  if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    local ids="${ID:-} ${ID_LIKE:-}"
    case " $ids " in
      *" arch "*|*" archlinux "*|*" cachyos "*|*" endeavour "*|*" manjaro "*) printf 'arch\n'; return ;;
      *" fedora "*|*" rhel "*|*" centos "*|*" nobara "*) printf 'fedora\n'; return ;;
      *" debian "*|*" ubuntu "*|*" pop "*|*" linuxmint "*) printf 'debian\n'; return ;;
      *" opensuse "*|*" suse "*|*" tumbleweed "*|*" leap "*) printf 'opensuse\n'; return ;;
    esac
  fi
  if command -v pacman >/dev/null 2>&1; then printf 'arch\n'
  elif command -v dnf >/dev/null 2>&1; then printf 'fedora\n'
  elif command -v apt-get >/dev/null 2>&1; then printf 'debian\n'
  elif command -v zypper >/dev/null 2>&1; then printf 'opensuse\n'
  else printf 'unknown\n'
  fi
}

install_packages() {
  local distro="$1"
  echo "==> Detected distribution: $distro"
  case "$distro" in
    arch)
      sudo pacman -S --needed --noconfirm \
        rustup swaybg mako swayidle wireplumber pipewire grim wl-clipboard \
        wf-recorder glib2 ddcutil power-profiles-daemon playerctl networkmanager \
        lxqt-policykit python imagemagick xdg-user-dirs xdg-utils
      if ! command -v cargo >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        rustup default stable
      fi
      if ! command -v mango >/dev/null 2>&1; then
        echo "Note: 'mango' (MangoWM) may need to be installed from AUR, e.g.: paru -S mangowm-git"
      fi
      ;;
    fedora)
      sudo dnf install -y \
        cargo rust swaybg mako swayidle wireplumber pipewire grim wl-clipboard \
        wf-recorder glib2 ddcutil power-profiles-daemon playerctl NetworkManager \
        lxqt-policykit python3 ImageMagick xdg-user-dirs xdg-utils gtk4 gtk3
      ;;
    debian)
      sudo apt-get update
      sudo apt-get install -y \
        cargo rustc swaybg mako-notifier swayidle wireplumber pipewire \
        grim wl-clipboard wf-recorder libglib2.0-bin ddcutil \
        power-profiles-daemon playerctl network-manager lxqt-policykit python3 \
        imagemagick xdg-user-dirs xdg-utils libgtk-3-0
      ;;
    opensuse)
      sudo zypper install -y \
        cargo rust swaybg mako swayidle wireplumber pipewire grim wl-clipboard \
        glib2-tools ddcutil power-profiles-daemon playerctl NetworkManager \
        lxqt-policykit python3 ImageMagick xdg-user-dirs xdg-utils
      ;;
    *)
      echo "Unknown distribution — please install dependencies manually (see README.md)." >&2
      ;;
  esac
}

install_colloid_base_icons() {
  local base_dir="$HOME/.local/share/icons/Colloid-Nord"
  if [ -d "$base_dir" ]; then
    return 0
  fi
  if ! command -v git >/dev/null 2>&1; then
    echo "Note: git not found — skipping Colloid-Nord base icon download." >&2
    return 0
  fi
  echo "==> Installing Colloid-Nord base icon theme into ~/.local/share/icons/ ..."
  local tmp_dir
  tmp_dir="$(mktemp -d)"
  if git clone --depth 1 https://github.com/vinceliuice/Colloid-icon-theme.git "$tmp_dir/Colloid-icon-theme"; then
    mkdir -p "$HOME/.local/share/icons"
    (cd "$tmp_dir/Colloid-icon-theme" && ./install.sh -t default -s nord -d "$HOME/.local/share/icons") || true
  else
    echo "Warning: Failed to clone Colloid-icon-theme; custom Colloid-Nord-Yaru-Blue overlay will still be installed." >&2
  fi
  rm -rf "$tmp_dir"
}

if [ "$INSTALL_PKGS" -eq 1 ]; then
  install_packages "$(detect_distro)"
fi

if [ "$INSTALL_ICONS" -eq 1 ]; then
  install_colloid_base_icons
fi

echo "==> Setting permissions & restoring themes ..."
chmod +x "$REPO_DIR"/scripts/*.sh "$REPO_DIR"/scripts/*.py "$REPO_DIR"/scripts/mango-* 2>/dev/null || true
chmod +x "$REPO_DIR"/webapps/*.sh 2>/dev/null || true
"$REPO_DIR/scripts/restore-theme.sh"

if [ "$BUILD_SHELL" -eq 1 ]; then
  if command -v cargo >/dev/null 2>&1; then
    echo "==> Building mango-shell-rs (release) ..."
    (cd "$REPO_DIR/mango-shell-rs" && cargo build --release)
  else
    echo "Warning: cargo not found — please install Rust and run 'cargo build --release' in $REPO_DIR/mango-shell-rs." >&2
  fi
fi

if [ "$INSTALL_WEBAPPS" -eq 1 ]; then
  echo "==> Installing WebApps ..."
  "$REPO_DIR/webapps/install-webapps.sh" || true
fi

if [ "$BUILD_MANGO_PATCHES" -eq 1 ]; then
  echo "==> Building & installing patched mangowm 0.19.13 ..."
  "$REPO_DIR/scripts/build-patched-mango.sh"
fi

cat <<EOF

Installation complete!
Next steps:
  1. Check your monitors (wlr-randr or mmsg get all-monitors) and update monitor_rule in:
     $REPO_DIR/config.conf
  2. Optionally build & install the bundled MangoWM compositor patches (if not run with --with-mango-patches):
     "$REPO_DIR/scripts/build-patched-mango.sh"
  3. Reload compositor & start shell:
     mmsg dispatch reload_config
     "$REPO_DIR/scripts/mango-shell" restart
EOF
