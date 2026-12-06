#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

DEST="org.freedesktop.UPower.PowerProfiles"
OBJ="/org/freedesktop/UPower/PowerProfiles"
IFACE="org.freedesktop.UPower.PowerProfiles"

get_profile() {
    busctl get-property "$DEST" "$OBJ" "$IFACE" ActiveProfile 2>/dev/null | awk -F'"' '{print $2}'
}

set_profile() {
    busctl set-property "$DEST" "$OBJ" "$IFACE" ActiveProfile s "$1"
    "$SCRIPT_DIR/mango-bar" refresh powerprofile >/dev/null 2>&1 || true
    pkill -RTMIN+8 mangobar 2>/dev/null || true
}

case "${1:-status}" in
    status)
        case "$(get_profile)" in
            performance) echo "⚡ Perf" ;;
            balanced)    echo "◐ Bal" ;;
            power-saver) echo "○ Eco" ;;
            *)           echo "◐ ?" ;;
        esac
        ;;
    cycle)
        case "$(get_profile)" in
            power-saver) set_profile balanced ;;
            balanced)    set_profile performance ;;
            *)           set_profile power-saver ;;
        esac
        ;;
    menu)
        cur="$(get_profile)"
        m_perf="   ⚡ Leistung (Performance)"
        m_bal="   ◐ Ausgeglichen (Balanced)"
        m_eco="   ○ Energiesparen (Eco)"
        case "$cur" in
            performance) m_perf="●  ⚡ Leistung (Performance)" ;;
            balanced)    m_bal="●  ◐ Ausgeglichen (Balanced)" ;;
            power-saver) m_eco="●  ○ Energiesparen (Eco)" ;;
        esac
        choice=$(printf '%s\n' "$m_perf" "$m_bal" "$m_eco" \
            | fuzzel --dmenu --hide-prompt --minimal-lines --lines 3 --width 30 \
                --horizontal-pad 20 --vertical-pad 16 --line-height 34)
        case "$choice" in
            *Performance*) set_profile performance ;;
            *Balanced*)    set_profile balanced ;;
            *Eco*)         set_profile power-saver ;;
        esac
        ;;
esac
