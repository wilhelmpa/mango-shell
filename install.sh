#!/usr/bin/env bash
set -euo pipefail

# Distro-agnostic setup script for mango-shell (Arch, Fedora, Debian/Ubuntu, openSUSE).
REPO_DIR="$(cd -- "$(dirname -- "$0")" && pwd)"
INSTALL_PKGS=1
BUILD_SHELL=1
INSTALL_WEBAPPS=0

usage() {
  cat <<'EOF'
Verwendung: ./install.sh [Optionen]
  --no-pkgs        Keine Systempakete installieren
  --no-build       mango-shell-rs nicht kompilieren
  --with-webapps   Zusätzlich rahmenlose GPU-WebApps (YouTube, Gmail, Calendar, WhatsApp, Docs/Sheets/Slides) installieren
  -h, --help       Diese Hilfe anzeigen
EOF
}

for arg in "$@"; do
  case "$arg" in
    --no-pkgs) INSTALL_PKGS=0 ;;
    --no-build) BUILD_SHELL=0 ;;
    --with-webapps) INSTALL_WEBAPPS=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unbekannte Option: $arg" >&2; usage >&2; exit 2 ;;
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
  echo "==> Erkannte Distribution: $distro"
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
        echo "Hinweis: 'mango' (MangoWM) ggf. noch über AUR installieren, z. B.: paru -S mangowm-git"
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
      echo "Unbekannte Distribution — bitte Abhängigkeiten manuell installieren (siehe README.md)." >&2
      ;;
  esac
}

if [ "$INSTALL_PKGS" -eq 1 ]; then
  install_packages "$(detect_distro)"
fi

echo "==> Berechtigungen & Themes einrichten ..."
chmod +x "$REPO_DIR"/scripts/*.sh "$REPO_DIR"/scripts/*.py "$REPO_DIR"/scripts/mango-* 2>/dev/null || true
chmod +x "$REPO_DIR"/webapps/*.sh 2>/dev/null || true
"$REPO_DIR/scripts/restore-theme.sh"

# Wallpaper-Zielverzeichnis (sprach- & distro-unabhängig via xdg-user-dir)
PIC_DIR=""
if command -v xdg-user-dir >/dev/null 2>&1; then
  PIC_DIR="$(xdg-user-dir PICTURES 2>/dev/null || true)"
fi
if [ -d "$HOME/Bilder/Wallpaper" ]; then
  WP_DEST="$HOME/Bilder/Wallpaper"
elif [ -n "$PIC_DIR" ]; then
  WP_DEST="$PIC_DIR/Wallpaper"
else
  WP_DEST="$HOME/Pictures/Wallpaper"
fi

if [ -d "$REPO_DIR/wallpapers" ]; then
  mkdir -p "$WP_DEST"
  cp -an "$REPO_DIR/wallpapers/"* "$WP_DEST/" 2>/dev/null || true
  echo "==> Wallpaper kopiert nach: $WP_DEST"
fi

if [ "$BUILD_SHELL" -eq 1 ]; then
  if command -v cargo >/dev/null 2>&1; then
    echo "==> Kompiliere mango-shell-rs (release) ..."
    (cd "$REPO_DIR/mango-shell-rs" && cargo build --release)
  else
    echo "Warnung: cargo nicht gefunden — bitte Rust installieren und 'cargo build --release' in $REPO_DIR/mango-shell-rs ausführen." >&2
  fi
fi

if [ "$INSTALL_WEBAPPS" -eq 1 ]; then
  echo "==> Installiere WebApps ..."
  "$REPO_DIR/webapps/install-webapps.sh" || true
fi

cat <<EOF

Installation abgeschlossen!
Nächste Schritte:
  1. Monitore prüfen (wlr-randr oder mmsg get all-monitors) und monitor_rule in:
     $REPO_DIR/config.conf
     anpassen.
  2. Falls noch nicht geschehen, das Colloid-Icon-Theme (z. B. Colloid-Nord-Yaru-Blue) nach ~/.local/share/icons/ legen.
  3. Shell & Compositor laden:
     mmsg dispatch reload_config
     "$REPO_DIR/scripts/mango-shell" restart
EOF
