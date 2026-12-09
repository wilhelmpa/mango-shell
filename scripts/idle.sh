#!/usr/bin/env bash
set -euo pipefail

# Requires swayidle (and mmsg/python3 for dynamic monitor discovery)
command -v swayidle >/dev/null 2>&1 || exit 0

pkill -x swayidle 2>/dev/null || true

monitor_cmd() {
    local action="$1"
    printf 'command -v mmsg >/dev/null 2>&1 && for m in $(mmsg get all-monitors 2>/dev/null | python3 -c "import json,sys; print(\\\" \\\".join(m.get(\\\"name\\\",\\\"\\\") for m in json.load(sys.stdin).get(\\\"monitors\\\",[])))" 2>/dev/null); do mmsg dispatch %s,"$m" >/dev/null 2>&1 || true; done' "$action"
}

exec swayidle -w \
    timeout 300 "$(monitor_cmd sleep_monitor)" \
    resume "$(monitor_cmd wakeup_monitor)"
