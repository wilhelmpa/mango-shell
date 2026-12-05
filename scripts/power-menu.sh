#!/usr/bin/env bash
set -euo pipefail

choice=$(printf '%s\n' \
    "⏻   Herunterfahren" \
    "↻   Neustarten" \
    "☾   Standby" \
    "⇥   Abmelden (Mango)" \
    | fuzzel --dmenu --hide-prompt --minimal-lines --lines 4 --width 26 \
        --horizontal-pad 20 --vertical-pad 16 --line-height 34)

case "$choice" in
    *Herunterfahren*) systemctl poweroff ;;
    *Neustarten*)     systemctl reboot ;;
    *Standby*)        systemctl suspend ;;
    *Abmelden*)       mmsg dispatch quit ;;
esac
