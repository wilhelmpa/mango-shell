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
  "$HOME/.config/ghostty/themes" \
  "$HOME/.config/mako"

# GTK4 configuration incl. Colloid-Grey-Nord theme & mango-wallpaper-colors.css
cp -a "$DOTFILES_DIR/gtk-4.0/." "$HOME/.config/gtk-4.0/"

# GTK3 configuration
cp -a "$DOTFILES_DIR/gtk-3.0/." "$HOME/.config/gtk-3.0/"

# GTK3/GTK4 system theme (Colloid-Grey-Dark-Nord)
rm -rf "$HOME/.local/share/themes/Colloid-Grey-Dark-Nord"
cp -a "$DOTFILES_DIR/themes/Colloid-Grey-Dark-Nord" "$HOME/.local/share/themes/"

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

  if [ -d "$HOME/.local/share/icons/Colloid-Nord-Yaru-Blue" ] || [ -d "/usr/share/icons/Colloid-Nord-Yaru-Blue" ]; then
    gsettings set org.gnome.desktop.interface icon-theme 'Colloid-Nord-Yaru-Blue' || true
    COLLOID_SCALABLE="$HOME/.local/share/icons/Colloid-Nord-Yaru-Blue/apps/scalable"
    if [ -f "$COLLOID_SCALABLE/brave.svg" ] && [ ! -e "$COLLOID_SCALABLE/brave-origin.svg" ]; then
      ln -sf brave.svg "$COLLOID_SCALABLE/brave-origin.svg" || true
    fi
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
echo "  - Ghostty:$HOME/.config/ghostty/"
echo "  - Mako:   $HOME/.config/mako/config"
echo
echo "If MangoWM/mango-shell are already running, reload if needed:"
echo "  mmsg dispatch reload_config && \"\$HOME/.config/mango/scripts/mango-shell\" restart"
