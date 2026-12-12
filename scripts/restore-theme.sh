#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd -- "$(dirname -- "$0")/.." && pwd)"
DOTFILES_DIR="$REPO_DIR/dotfiles"

if [ ! -d "$DOTFILES_DIR" ]; then
  echo "Error: $DOTFILES_DIR not found." >&2
  exit 1
fi

mkdir -p \
  "$HOME/.config/gtk-4.0" \
  "$HOME/.config/gtk-3.0" \
  "$HOME/.local/share/themes" \
  "$HOME/.local/share/icons" \
  "$HOME/.config/ghostty/themes" \
  "$HOME/.config/mako"

# GTK4 configuration incl. Colloid-Grey-Nord theme & mango-wallpaper-colors.css
cp -a "$DOTFILES_DIR/gtk-4.0/." "$HOME/.config/gtk-4.0/"

# GTK3 configuration
cp -a "$DOTFILES_DIR/gtk-3.0/." "$HOME/.config/gtk-3.0/"

# GTK3/GTK4 system theme (Colloid-Grey-Dark-Nord)
rm -rf "$HOME/.local/share/themes/Colloid-Grey-Dark-Nord"
cp -a "$DOTFILES_DIR/themes/Colloid-Grey-Dark-Nord" "$HOME/.local/share/themes/"

# Colloid-Nord-Yaru-Blue folder & Files/Hermes icon overlay
ICON_DST="$HOME/.local/share/icons/Colloid-Nord-Yaru-Blue"
ICON_BACKUP="$HOME/.local/share/icons/.Colloid-Nord-Yaru-Blue-places-orig"
if [ -d "$DOTFILES_DIR/icons/Colloid-Nord-Yaru-Blue" ]; then
  mkdir -p "$ICON_DST"
  cp -a "$DOTFILES_DIR/icons/Colloid-Nord-Yaru-Blue/." "$ICON_DST/"
  if [ -d "$HOME/.local/share/icons/Colloid-Nord-Light" ]; then
    for ctx in actions categories devices emblems mimetypes; do
      if [ -d "$HOME/.local/share/icons/Colloid-Nord-Light/$ctx" ] && [ ! -e "$ICON_DST/$ctx" ] && [ ! -L "$ICON_DST/$ctx" ]; then
        ln -s "../Colloid-Nord-Light/$ctx" "$ICON_DST/$ctx"
      fi
    done
    mkdir -p "$ICON_DST/places" "$ICON_DST/apps"
    if [ -d "$HOME/.local/share/icons/Colloid-Nord-Light/places/symbolic" ] && [ ! -e "$ICON_DST/places/symbolic" ] && [ ! -L "$ICON_DST/places/symbolic" ]; then
      ln -s "../../Colloid-Nord-Light/places/symbolic" "$ICON_DST/places/symbolic"
    fi
    if [ -d "$HOME/.local/share/icons/Colloid-Nord-Light/apps/symbolic" ] && [ ! -e "$ICON_DST/apps/symbolic" ] && [ ! -L "$ICON_DST/apps/symbolic" ]; then
      ln -s "../../Colloid-Nord-Light/apps/symbolic" "$ICON_DST/apps/symbolic"
    fi
  fi
  if [ -d "$HOME/.local/share/icons/Colloid-Nord-Dark/status" ] && [ ! -e "$ICON_DST/status" ] && [ ! -L "$ICON_DST/status" ]; then
    ln -s "../Colloid-Nord-Dark/status" "$ICON_DST/status"
  fi
  for ctx in actions apps categories devices emblems mimetypes places status; do
    if [ -e "$ICON_DST/$ctx" ]; then
      for scale in 2x 3x; do
        if [ ! -e "$ICON_DST/$ctx@$scale" ] && [ ! -L "$ICON_DST/$ctx@$scale" ]; then
          ln -s "$ctx" "$ICON_DST/$ctx@$scale"
        fi
      done
    fi
  done
  if [ -d "$ICON_BACKUP" ]; then
    mkdir -p "$ICON_BACKUP/apps/scalable" "$ICON_BACKUP/apps/22"
    [ -f "$ICON_DST/apps/scalable/file-manager.svg" ] && cp -a "$ICON_DST/apps/scalable/file-manager.svg" "$ICON_BACKUP/apps/scalable/file-manager.svg"
    [ -f "$ICON_DST/apps/22/system-file-manager.svg" ] && cp -a "$ICON_DST/apps/22/system-file-manager.svg" "$ICON_BACKUP/apps/22/system-file-manager.svg"
  fi
fi

# Ghostty configuration & themes
cp -a "$DOTFILES_DIR/ghostty/config.ghostty" "$HOME/.config/ghostty/config.ghostty"
cp -a "$DOTFILES_DIR/ghostty/themes/." "$HOME/.config/ghostty/themes/"

# Mako notification daemon
cp -a "$DOTFILES_DIR/mako/config" "$HOME/.config/mako/config"

if command -v gsettings >/dev/null 2>&1; then
  gsettings set org.gnome.desktop.interface color-scheme 'prefer-dark' || true
  gsettings set org.gnome.desktop.interface gtk-theme 'Colloid-Grey-Dark-Nord' || true
  gsettings set org.gnome.desktop.interface font-name 'Adwaita Sans 11' || true
  gsettings set org.gnome.desktop.interface document-font-name 'Adwaita Sans 12' || true
  gsettings set org.gnome.desktop.interface monospace-font-name 'Adwaita Mono 11' || true
  gsettings set org.gnome.desktop.interface cursor-theme 'Adwaita' || true
  gsettings set org.gnome.TextEditor recolor-window false 2>/dev/null || true

  if [ -d "$ICON_DST" ] || [ -d "/usr/share/icons/Colloid-Nord-Yaru-Blue" ]; then
    gsettings set org.gnome.desktop.interface icon-theme 'Colloid-Nord-Yaru-Blue' || true
    COLLOID_SCALABLE="$ICON_DST/apps/scalable"
    BASE_BRAVE="$HOME/.local/share/icons/Colloid-Nord/apps/scalable/brave.svg"
    if [ -f "$COLLOID_SCALABLE/brave.svg" ] && [ ! -e "$COLLOID_SCALABLE/brave-origin.svg" ]; then
      ln -sf brave.svg "$COLLOID_SCALABLE/brave-origin.svg" || true
    elif [ -f "$BASE_BRAVE" ] && [ ! -e "$COLLOID_SCALABLE/brave-origin.svg" ]; then
      ln -sf "../../../Colloid-Nord/apps/scalable/brave.svg" "$COLLOID_SCALABLE/brave-origin.svg" || true
    fi
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$ICON_DST" >/dev/null 2>&1 || true
    command -v gtk4-update-icon-cache >/dev/null 2>&1 && gtk4-update-icon-cache -f -t "$ICON_DST" >/dev/null 2>&1 || true
  else
    echo "Note: Icon theme 'Colloid-Nord-Yaru-Blue' not found — install it into ~/.local/share/icons/ if needed."
  fi
fi

if command -v makoctl >/dev/null 2>&1 && pgrep -x mako >/dev/null 2>&1; then
  makoctl reload >/dev/null 2>&1 || true
fi

echo "Theme restoration complete:"
echo "  - GTK4:   $HOME/.config/gtk-4.0/"
echo "  - GTK3:   $HOME/.config/gtk-3.0/"
echo "  - Theme:  $HOME/.local/share/themes/Colloid-Grey-Dark-Nord"
echo "  - Icons:  $ICON_DST"
echo "  - Ghostty:$HOME/.config/ghostty/"
echo "  - Mako:   $HOME/.config/mako/config"
echo
echo "If MangoWM/mango-shell are already running, reload if needed:"
echo "  mmsg dispatch reload_config && \"\$HOME/.config/mango/scripts/mango-shell\" restart"
