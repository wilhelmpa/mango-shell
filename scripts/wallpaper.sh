#!/usr/bin/env bash
set -euo pipefail

STATE_FILE="/home/wilhelmpa/.config/mango/current-wallpaper"
WALLPAPER_DIR="/home/wilhelmpa/Bilder/Wallpaper"
DEFAULT_WP="/home/wilhelmpa/Bilder/Wallpaper/os-x-mountain-lion-5120x3200-24070.jpg"
LOCK_FILE="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/mango-wallpaper.lock"

apply_wallpaper() {
    local target="${1:-}"
    if [ -z "$target" ] || [ ! -f "$target" ]; then
        echo "Wallpaper nicht gefunden: $target" >&2
        return 1
    fi

    local resolved
    resolved="$(realpath "$target")"

    exec 9>"$LOCK_FILE"
    flock -w 5 9

    mkdir -p "$(dirname "$STATE_FILE")"
    printf '%s\n' "$resolved" > "$STATE_FILE"

    local old_pids
    old_pids="$(pgrep -x swaybg || true)"

    setsid -f /usr/bin/swaybg -i "$resolved" -m fill </dev/null >/dev/null 2>&1 9>&-
    sleep 0.25

    if [ -n "$old_pids" ]; then
        # shellcheck disable=SC2086
        kill $old_pids 2>/dev/null || true
    fi

    exec 9>&-

    if [ ! -f "/home/wilhelmpa/.config/mango/disable-wallpaper-theme" ] && [ -x "/home/wilhelmpa/.config/mango/scripts/wallpaper-theme.py" ]; then
        setsid -f /home/wilhelmpa/.config/mango/scripts/wallpaper-theme.py apply "$resolved" </dev/null >/dev/null 2>&1
    fi
}

first_fallback_wp() {
    if [ -f "$DEFAULT_WP" ]; then
        printf '%s\n' "$DEFAULT_WP"
        return 0
    fi
    find "$WALLPAPER_DIR" -maxdepth 1 -type f \
        \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \) \
        | sort | head -n 1
}

get_current_wp() {
    if [ -f "$STATE_FILE" ]; then
        local saved
        saved="$(tr -d '\r\n' < "$STATE_FILE")"
        if [ -n "$saved" ] && [ -f "$saved" ]; then
            printf '%s\n' "$saved"
            return 0
        fi
    fi
    first_fallback_wp
}

cmd="${1:-get}"
case "$cmd" in
    set)
        apply_wallpaper "${2:-}"
        ;;
    restore)
        wp="$(get_current_wp)"
        if [ -n "$wp" ]; then
            apply_wallpaper "$wp"
        fi
        ;;
    get)
        get_current_wp
        ;;
    random)
        cur="$(get_current_wp || true)"
        cur_real=""
        if [ -n "$cur" ] && [ -e "$cur" ]; then
            cur_real="$(realpath "$cur")"
        fi
        mapfile -t candidates < <(
            find "$WALLPAPER_DIR" -maxdepth 1 -type f \
                \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \) \
                | sort
        )
        if [ "${#candidates[@]}" -eq 0 ]; then
            echo "Keine Wallpaper in $WALLPAPER_DIR gefunden." >&2
            exit 1
        fi
        filtered=()
        for f in "${candidates[@]}"; do
            if [ "${#candidates[@]}" -gt 1 ] && [ "$(realpath "$f")" = "$cur_real" ]; then
                continue
            fi
            filtered+=("$f")
        done
        if [ "${#filtered[@]}" -eq 0 ]; then
            filtered=("${candidates[@]}")
        fi
        pick="$(printf '%s\n' "${filtered[@]}" | shuf -n 1)"
        apply_wallpaper "$pick"
        ;;
    *)
        echo "Usage: wallpaper.sh {set <path>|restore|get|random}" >&2
        exit 2
        ;;
esac
