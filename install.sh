#!/usr/bin/env bash
set -euo pipefail

# Distro-agnostic setup script for mango-shell (Arch, Fedora, Debian/Ubuntu, openSUSE).
REPO_DIR="$(cd -- "$(dirname -- "$0")" && pwd)"
INSTALL_PKGS=1
BUILD_SHELL=1
INSTALL_WEBAPPS=0

usage() {
  cat <<'EOF'
Usage: ./install.sh [options]
  --no-pkgs        Skip system package installation
  --no-build       Skip building mango-shell-rs
  --with-webapps   Also install frameless GPU WebApps (YouTube, Gmail, Calendar, WhatsApp, Docs/Sheets/Slides)
  -h, --help       Show this help
EOF
}

for arg in "$@"; do
  case "$arg" in
    --no-pkgs) INSTALL_PKGS=0 ;;
    --no-build) BUILD_SHELL=0 ;;
    --with-webapps) INSTALL_WEBAPPS=1 ;;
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
        wf-recorder glib2 ddcutil power-profiles-daemon playerctl \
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
        wf-recorder glib2 ddcutil power-profiles-daemon playerctl \
        lxqt-policykit python3 ImageMagick xdg-user-dirs xdg-utils gtk4 gtk3
      ;;
    debian)
      sudo apt-get update
      sudo apt-get install -y \
        cargo rustc swaybg mako-notifier swayidle wireplumber pipewire \
        grim wl-clipboard wf-recorder libglib2.0-bin ddcutil \
        power-profiles-daemon playerctl lxqt-policykit python3 \
        imagemagick xdg-user-dirs xdg-utils libgtk-3-0
      ;;
    opensuse)
      sudo zypper install -y \
        cargo rust swaybg mako swayidle wireplumber pipewire grim wl-clipboard \
        glib2-tools ddcutil power-profiles-daemon playerctl \
        lxqt-policykit python3 ImageMagick xdg-user-dirs xdg-utils
      ;;
    *)
      echo "Unknown distribution — please install dependencies manually (see README.md)." >&2
      ;;
  esac
}

if [ "$INSTALL_PKGS" -eq 1 ]; then
  install_packages "$(detect_distro)"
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

cat <<EOF

Installation complete!
Next steps:
  1. Check your monitors (wlr-randr or mmsg get all-monitors) and update monitor_rule in:
     $REPO_DIR/config.conf
  2. If not already installed, place your Colloid icon theme (e.g. Colloid-Nord-Yaru-Blue) in ~/.local/share/icons/.
  3. Reload compositor & start shell:
     mmsg dispatch reload_config
     "$REPO_DIR/scripts/mango-shell" restart
EOF
