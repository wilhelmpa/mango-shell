#!/usr/bin/env bash
set -euo pipefail

DEV="/sys/class/ec_gmktec_k12"

if [ ! -r "$DEV/fan1/mode" ] || [ ! -r "$DEV/fan2/mode" ]; then
    echo "❂ —"
    exit 0
fi

temp="—"
if [ -r "$DEV/temp1/temp" ]; then
    t_raw="$(<"$DEV/temp1/temp")"
    if [[ "$t_raw" =~ ^[0-9]+$ ]] && (( t_raw >= 10 && t_raw < 120 )); then
        temp="${t_raw}°C"
    fi
fi

m1="$(<"$DEV/fan1/mode")"
m2="$(<"$DEV/fan2/mode")"
l1="$(cat "$DEV/fan1/level" 2>/dev/null || true)"
l2="$(cat "$DEV/fan2/level" 2>/dev/null || true)"

if [ "$m1" = "auto" ] && [ "$m2" = "auto" ]; then
    echo "❂ ${temp} · Auto"
elif [ "$m1" = "curve" ] && [ "$m2" = "curve" ]; then
    echo "❂ ${temp} · Curve"
elif [ "$m1" = "fixed" ] && [ "$m2" = "fixed" ] && [ -n "$l1" ] && [ "$l1" = "$l2" ]; then
    echo "❂ ${temp} · S${l1}"
else
    echo "❂ ${temp}"
fi
