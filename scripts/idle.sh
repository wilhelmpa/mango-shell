#!/usr/bin/env bash
set -euo pipefail

# Requires swayidle (install via: sudo dnf install -y swayidle)
command -v swayidle >/dev/null 2>&1 || exit 0

pkill -x swayidle 2>/dev/null || true

exec swayidle -w \
    timeout 300 'mmsg dispatch sleep_monitor,DP-2; mmsg dispatch sleep_monitor,DP-3' \
    resume 'mmsg dispatch wakeup_monitor,DP-2; mmsg dispatch wakeup_monitor,DP-3'
