#!/usr/bin/env bash
set -euo pipefail

# Standalone, reversible, distro-agnostic installer for mango-shell
# (Arch/CachyOS/Manjaro, Fedora/Nobara, Debian/Ubuntu/Mint, openSUSE).
REPO_DIR="$(cd -- "$(dirname -- "$0")" && pwd)"

INSTALL_PKGS=1
BUILD_SHELL=1
INSTALL_ICONS=1
INSTALL_GTK=1
INSTALL_GHOSTTY=1
INSTALL_MAKO=1
INSTALL_GSETTINGS=1
INSTALL_WEBAPPS=0
BUILD_MANGO_PATCHES=0

FORCE_INTERACTIVE=0
NONINTERACTIVE=0
EXPLICIT_FLAGS=0

usage() {
  cat <<'EOF'
Usage: ./install.sh [options]

Presets:
  --interactive          Prompt interactively to choose Full, Minimal, or Custom setup
  --full                 Full setup (packages, Rust build, patched MangoWM, icons, GTK/Ghostty/Mako)
  --minimal, --shell-only
                         Minimal setup (packages + Rust build only; keep existing themes & configs)
  -y, --yes              Run non-interactively with selected options

Components:
  --no-pkgs              Skip system package installation
  --no-build             Skip building mango-shell-rs
  --no-icons             Skip Colloid-Nord base icons & Colloid-Nord-Yaru-Blue overlay
  --no-gtk               Skip GTK3/GTK4 configs & Colloid-Grey-Dark-Nord theme
  --no-ghostty           Skip Ghostty config & themes
  --no-mako              Skip Mako notification config
  --no-themes            Skip GTK, Ghostty, and Mako themes (keep existing configs)
  --no-gsettings         Skip GNOME/GTK gsettings changes
  --with-webapps         Install frameless Wayland GPU WebApps (YouTube, Gmail, Calendar, WhatsApp, Docs/Sheets/Slides)
  --with-mango-patches   Clone, patch, build, and install patched mangowm 0.19.13 into /usr/local/bin
  -h, --help             Show this help
EOF
}

for arg in "$@"; do
  case "$arg" in
    --interactive) FORCE_INTERACTIVE=1 ;;
    --yes|-y) NONINTERACTIVE=1 ;;
    --full)
      NONINTERACTIVE=1
      INSTALL_PKGS=1
      BUILD_SHELL=1
      BUILD_MANGO_PATCHES=1
      INSTALL_ICONS=1
      INSTALL_GTK=1
      INSTALL_GHOSTTY=1
      INSTALL_MAKO=1
      INSTALL_GSETTINGS=1
      ;;
    --minimal|--shell-only)
      NONINTERACTIVE=1
      INSTALL_PKGS=1
      BUILD_SHELL=1
      BUILD_MANGO_PATCHES=0
      INSTALL_ICONS=0
      INSTALL_GTK=0
      INSTALL_GHOSTTY=0
      INSTALL_MAKO=0
      INSTALL_GSETTINGS=0
      INSTALL_WEBAPPS=0
      ;;
    --no-pkgs) INSTALL_PKGS=0; EXPLICIT_FLAGS=1 ;;
    --no-build) BUILD_SHELL=0; EXPLICIT_FLAGS=1 ;;
    --no-icons) INSTALL_ICONS=0; EXPLICIT_FLAGS=1 ;;
    --no-gtk) INSTALL_GTK=0; EXPLICIT_FLAGS=1 ;;
    --no-ghostty) INSTALL_GHOSTTY=0; EXPLICIT_FLAGS=1 ;;
    --no-mako) INSTALL_MAKO=0; EXPLICIT_FLAGS=1 ;;
    --no-themes)
      INSTALL_GTK=0
      INSTALL_GHOSTTY=0
      INSTALL_MAKO=0
      EXPLICIT_FLAGS=1
      ;;
    --no-gsettings) INSTALL_GSETTINGS=0; EXPLICIT_FLAGS=1 ;;
    --with-webapps) INSTALL_WEBAPPS=1; EXPLICIT_FLAGS=1 ;;
    --with-mango-patches) BUILD_MANGO_PATCHES=1; EXPLICIT_FLAGS=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $arg" >&2; usage >&2; exit 2 ;;
  esac
done

ask_yn() {
  local prompt="$1"
  local default="${2:-y}"
  local reply
  if [ "$default" = "y" ]; then
    read -r -p "$prompt [Y/n]: " reply || reply=""
    case "$reply" in
      [nN]|[nN][oO]) return 1 ;;
      *) return 0 ;;
    esac
  else
    read -r -p "$prompt [y/N]: " reply || reply=""
    case "$reply" in
      [yY]|[yY][eE][sS]) return 0 ;;
      *) return 1 ;;
    esac
  fi
}

run_interactive_menu() {
  echo
  echo "=========================================="
  echo "  mango-shell Interactive Setup"
  echo "=========================================="
  echo "  1) Full mango-shell Setup (Recommended)"
  echo "     - Distro packages + Rust release build"
  echo "     - Patched MangoWM 0.19.13 (/usr/local/bin)"
  echo "     - Colloid-Nord + Colloid-Nord-Yaru-Blue icons"
  echo "     - GTK3/GTK4, Ghostty & Mako themes (existing configs backed up)"
  echo "  2) Shell Only (Minimal)"
  echo "     - Distro packages + Rust release build only"
  echo "     - Keeps all existing themes, icons & app configs untouched"
  echo "  3) Custom Selection"
  echo "     - Pick each component individually"
  echo
  local choice
  read -r -p "Select setup mode [1/2/3] (default 1): " choice || choice="1"
  case "${choice:-1}" in
    1)
      INSTALL_PKGS=1
      BUILD_SHELL=1
      BUILD_MANGO_PATCHES=1
      INSTALL_ICONS=1
      INSTALL_GTK=1
      INSTALL_GHOSTTY=1
      INSTALL_MAKO=1
      INSTALL_GSETTINGS=1
      if ask_yn "Also install frameless GPU WebApps (YouTube, Gmail, Calendar, Office, WhatsApp)?" "n"; then
        INSTALL_WEBAPPS=1
      else
        INSTALL_WEBAPPS=0
      fi
      ;;
    2)
      INSTALL_PKGS=1
      BUILD_SHELL=1
      BUILD_MANGO_PATCHES=0
      INSTALL_ICONS=0
      INSTALL_GTK=0
      INSTALL_GHOSTTY=0
      INSTALL_MAKO=0
      INSTALL_GSETTINGS=0
      INSTALL_WEBAPPS=0
      ;;
    3)
      ask_yn "Install required system packages?" "y" && INSTALL_PKGS=1 || INSTALL_PKGS=0
      ask_yn "Compile mango-shell-rs (--release)?" "y" && BUILD_SHELL=1 || BUILD_SHELL=0
      ask_yn "Build & install patched MangoWM 0.19.13 into /usr/local/bin?" "y" && BUILD_MANGO_PATCHES=1 || BUILD_MANGO_PATCHES=0
      ask_yn "Install Colloid-Nord + Colloid-Nord-Yaru-Blue icons?" "y" && INSTALL_ICONS=1 || INSTALL_ICONS=0
      ask_yn "Apply GTK3/GTK4 configs & Colloid-Grey-Dark-Nord theme?" "y" && INSTALL_GTK=1 || INSTALL_GTK=0
      ask_yn "Apply Ghostty config & themes?" "y" && INSTALL_GHOSTTY=1 || INSTALL_GHOSTTY=0
      ask_yn "Apply Mako notification daemon config?" "y" && INSTALL_MAKO=1 || INSTALL_MAKO=0
      if [ "$INSTALL_GTK" -eq 1 ] || [ "$INSTALL_ICONS" -eq 1 ]; then
        ask_yn "Update GNOME/GTK gsettings (dark scheme, theme, icon-theme, fonts)?" "y" && INSTALL_GSETTINGS=1 || INSTALL_GSETTINGS=0
      else
        INSTALL_GSETTINGS=0
      fi
      ask_yn "Install frameless GPU WebApps?" "n" && INSTALL_WEBAPPS=1 || INSTALL_WEBAPPS=0
      ;;
    *)
      echo "Invalid selection: $choice" >&2
      exit 2
      ;;
  esac
  echo
}

if [ "$FORCE_INTERACTIVE" -eq 1 ]; then
  if [ -t 0 ]; then
    run_interactive_menu
  else
    echo "Warning: --interactive requested without a TTY; proceeding with current options." >&2
  fi
elif [ "$NONINTERACTIVE" -eq 0 ] && [ "$EXPLICIT_FLAGS" -eq 0 ] && [ -t 0 ]; then
  run_interactive_menu
fi

STATE_BACKUPS_DIR="$HOME/.local/state/mango-shell/backups"
BACKUP_DIR=""
NEED_BACKUP=0
if [ "$INSTALL_ICONS" -eq 1 ] || [ "$INSTALL_GTK" -eq 1 ] || [ "$INSTALL_GHOSTTY" -eq 1 ] || [ "$INSTALL_MAKO" -eq 1 ] || [ "$INSTALL_WEBAPPS" -eq 1 ] || [ "$BUILD_MANGO_PATCHES" -eq 1 ]; then
  NEED_BACKUP=1
  BACKUP_DIR="$STATE_BACKUPS_DIR/$(date +%Y%m%d-%H%M%S)"
  mkdir -p "$BACKUP_DIR/files" "$STATE_BACKUPS_DIR"
  touch "$BACKUP_DIR/entries.tsv" "$BACKUP_DIR/gsettings.tsv" "$BACKUP_DIR/manifest.env"
  ln -sfn "$BACKUP_DIR" "$STATE_BACKUPS_DIR/latest"
fi

set_manifest_var() {
  local key="$1"
  local val="$2"
  [ -n "$BACKUP_DIR" ] || return 0
  local mf="$BACKUP_DIR/manifest.env"
  if [ -f "$mf" ] && grep -q "^${key}=" "$mf"; then
    local tmp="${mf}.tmp"
    grep -v "^${key}=" "$mf" > "$tmp" || true
    mv "$tmp" "$mf"
  fi
  printf '%s=%q\n' "$key" "$val" >> "$mf"
}

backup_entry() {
  local rel="$1"
  [ -n "$BACKUP_DIR" ] || return 0
  local log="$BACKUP_DIR/entries.tsv"
  if awk -F'\t' -v p="$rel" '$1 == p { found=1; exit } END { exit !found }' "$log" 2>/dev/null; then
    return 0
  fi
  local src="$HOME/$rel"
  if [ -e "$src" ] || [ -L "$src" ]; then
    local dst="$BACKUP_DIR/files/$rel"
    mkdir -p "$(dirname "$dst")"
    cp -a "$src" "$dst"
    printf '%s\t1\n' "$rel" >> "$log"
  else
    printf '%s\t0\n' "$rel" >> "$log"
  fi
}

if [ "$NEED_BACKUP" -eq 1 ]; then
  set_manifest_var "CREATED_AT" "$(date -Is)"
  set_manifest_var "REPO_DIR" "$REPO_DIR"
fi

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
  local icons_root="$HOME/.local/share/icons"
  if [ -d "$icons_root/Colloid-Nord" ]; then
    set_manifest_var "INSTALLED_ICONS_BASE" "0"
    return 0
  fi
  if ! command -v git >/dev/null 2>&1; then
    echo "Note: git not found — skipping Colloid-Nord base icon download." >&2
    set_manifest_var "INSTALLED_ICONS_BASE" "0"
    return 0
  fi
  echo "==> Installing Colloid-Nord base icon theme into ~/.local/share/icons/ ..."
  local tmp_dir
  tmp_dir="$(mktemp -d)"
  if git clone --depth 1 https://github.com/vinceliuice/Colloid-icon-theme.git "$tmp_dir/Colloid-icon-theme"; then
    mkdir -p "$icons_root"
    (cd "$tmp_dir/Colloid-icon-theme" && ./install.sh -t default -s nord -d "$icons_root") || true
    if [ -d "$icons_root/Colloid-Nord" ] || [ -d "$icons_root/Colloid-Nord-Light" ] || [ -d "$icons_root/Colloid-Nord-Dark" ]; then
      set_manifest_var "INSTALLED_ICONS_BASE" "1"
    else
      set_manifest_var "INSTALLED_ICONS_BASE" "0"
    fi
  else
    echo "Warning: Failed to clone Colloid-icon-theme; custom Colloid-Nord-Yaru-Blue overlay will still be installed." >&2
    set_manifest_var "INSTALLED_ICONS_BASE" "0"
  fi
  rm -rf "$tmp_dir"
}

if [ "$INSTALL_PKGS" -eq 1 ]; then
  install_packages "$(detect_distro)"
fi

if [ "$INSTALL_ICONS" -eq 1 ]; then
  install_colloid_base_icons
fi

echo "==> Setting script permissions ..."
chmod +x "$REPO_DIR"/scripts/*.sh "$REPO_DIR"/scripts/*.py "$REPO_DIR"/scripts/mango-* 2>/dev/null || true
chmod +x "$REPO_DIR"/webapps/*.sh 2>/dev/null || true

if [ "$INSTALL_ICONS" -eq 1 ] || [ "$INSTALL_GTK" -eq 1 ] || [ "$INSTALL_GHOSTTY" -eq 1 ] || [ "$INSTALL_MAKO" -eq 1 ]; then
  echo "==> Applying selected themes & backing up existing configs ..."
  restore_args=(--backup-dir "$BACKUP_DIR")
  [ "$INSTALL_GTK" -eq 0 ] && restore_args+=(--no-gtk)
  [ "$INSTALL_ICONS" -eq 0 ] && restore_args+=(--no-icons)
  [ "$INSTALL_GHOSTTY" -eq 0 ] && restore_args+=(--no-ghostty)
  [ "$INSTALL_MAKO" -eq 0 ] && restore_args+=(--no-mako)
  [ "$INSTALL_GSETTINGS" -eq 0 ] && restore_args+=(--no-gsettings)
  "$REPO_DIR/scripts/restore-theme.sh" "${restore_args[@]}"
fi

if [ "$BUILD_SHELL" -eq 1 ]; then
  if command -v cargo >/dev/null 2>&1; then
    echo "==> Building mango-shell-rs (release) ..."
    (cd "$REPO_DIR/mango-shell-rs" && cargo build --release)
  else
    echo "Warning: cargo not found — please install Rust and run 'cargo build --release' in $REPO_DIR/mango-shell-rs." >&2
  fi
fi

if [ "$INSTALL_WEBAPPS" -eq 1 ]; then
  echo "==> Backing up existing WebApp entries & installing WebApps ..."
  for id in \
    youtube-webapp gmail-webapp google-calendar-webapp \
    whatsapp-webapp google-docs-webapp google-sheets-webapp google-slides-webapp; do
    backup_entry ".local/bin/$id"
    backup_entry ".local/share/applications/$id.desktop"
  done
  backup_entry ".local/bin/brave-origin"
  backup_entry ".local/bin/brave-origin-stable"
  backup_entry ".local/share/applications/brave-origin.desktop"
  if "$REPO_DIR/webapps/install-webapps.sh"; then
    set_manifest_var "INSTALLED_WEBAPPS" "1"
  else
    set_manifest_var "INSTALLED_WEBAPPS" "0"
  fi
fi

if [ "$BUILD_MANGO_PATCHES" -eq 1 ]; then
  had_local_mango=0
  [ -e /usr/local/bin/mango ] && had_local_mango=1
  echo "==> Building & installing patched mangowm 0.19.13 ..."
  if "$REPO_DIR/scripts/build-patched-mango.sh"; then
    if [ "$had_local_mango" -eq 0 ]; then
      set_manifest_var "INSTALLED_PATCHED_MANGO" "1"
    else
      set_manifest_var "INSTALLED_PATCHED_MANGO" "0"
    fi
  fi
fi

cat <<EOF

Installation complete!
EOF
if [ -n "$BACKUP_DIR" ]; then
  cat <<EOF
  - Existing configs & gsettings were backed up to:
    $BACKUP_DIR
  - To revert cleanly at any time, run:
    $REPO_DIR/uninstall.sh
EOF
fi
cat <<EOF

Next steps:
  1. Works plug-and-play on single- and multi-monitor setups; adjust scale, resolution,
     or primary monitor anytime in the Display popup (or monitor_rule in $REPO_DIR/config.conf).
  2. Reload compositor & start shell:
     mmsg dispatch reload_config
     "$REPO_DIR/scripts/mango-shell" restart
EOF
