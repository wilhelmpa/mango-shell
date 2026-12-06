#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

RUNTIME="${XDG_RUNTIME_DIR:-/tmp}"
BUS_CACHE="$RUNTIME/mangobar-ddc-buses"
VAL_CACHE="$RUNTIME/mangobar-ddc-val"
LOCK_FILE="$RUNTIME/mangobar-ddc.lock"

get_buses() {
    if [ ! -s "$BUS_CACHE" ]; then
        ddcutil detect --brief 2>/dev/null \
            | awk '/I2C bus:/ { sub(/.*i2c-/, "", $NF); print $NF }' > "$BUS_CACHE.tmp" || true
        mv -f "$BUS_CACHE.tmp" "$BUS_CACHE"
    fi
    cat "$BUS_CACHE"
}

read_val() {
    if [ -s "$VAL_CACHE" ]; then
        local now mtime
        now=$(date +%s)
        mtime=$(stat -c %Y "$VAL_CACHE" 2>/dev/null || echo 0)
        if [ $((now - mtime)) -lt 25 ]; then
            cat "$VAL_CACHE"
            return
        fi
    fi
    local first_bus val
    first_bus=$(get_buses | head -n 1)
    if [ -z "$first_bus" ]; then
        echo "?"
        return
    fi
    val=$(ddcutil --bus "$first_bus" getvcp 10 --brief 2>/dev/null | awk '{print $4}')
    if [[ "$val" =~ ^[0-9]+$ ]]; then
        printf '%s\n' "$val" > "$VAL_CACHE"
        echo "$val"
    elif [ -s "$VAL_CACHE" ]; then
        cat "$VAL_CACHE"
    else
        echo "?"
    fi
}

apply_val() {
    local target="$1"
    (( target < 10 )) && target=10
    (( target > 100 )) && target=100
    printf '%s\n' "$target" > "$VAL_CACHE"
    "$SCRIPT_DIR/mango-bar" refresh brightness >/dev/null 2>&1 || true
    pkill -RTMIN+9 mangobar 2>/dev/null || true
    (
        flock -x 9
        local latest
        latest=$(cat "$VAL_CACHE" 2>/dev/null || echo "$target")
        while IFS= read -r bus; do
            [ -n "$bus" ] && ddcutil --bus "$bus" setvcp 10 "$latest" --noverify --sleep-multiplier .2 >/dev/null 2>&1 &
        done < <(get_buses)
        wait
    ) 9>"$LOCK_FILE" >/dev/null 2>&1 &
}

case "${1:-get}" in
    get)
        val=$(read_val)
        echo "☀ ${val}%"
        ;;
    up)
        step="${2:-5}"
        cur=$(read_val)
        [[ "$cur" =~ ^[0-9]+$ ]] || cur=50
        apply_val $((cur + step))
        ;;
    down)
        step="${2:-5}"
        cur=$(read_val)
        [[ "$cur" =~ ^[0-9]+$ ]] || cur=50
        apply_val $((cur - step))
        ;;
    set)
        val="${2:-80}"
        [[ "$val" =~ ^[0-9]+$ ]] && apply_val "$val"
        ;;
    menu)
        choice=$(printf '%s\n' "100%" "85%" "70%" "50%" "35%" "20%" \
            | fuzzel --dmenu --lines 6 --width 24 --prompt "Helligkeit  ")
        val="${choice%\%}"
        [[ "$val" =~ ^[0-9]+$ ]] && apply_val "$val"
        ;;
esac
