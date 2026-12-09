#!/usr/bin/env bash
set -euo pipefail

# Distro-agnostic installer for GPU-accelerated frameless Brave/Chromium WebApps & browser wrapper.
# Supported browsers (in priority order): brave-origin, brave-browser, chromium, google-chrome.

find_browser() {
  local cand
  for cand in \
    /opt/brave.com/brave-origin/brave-origin \
    brave-origin \
    brave-origin-stable \
    /opt/brave.com/brave/brave-browser \
    brave-browser \
    brave \
    chromium \
    chromium-browser \
    google-chrome \
    google-chrome-stable; do
    if [ -x "$cand" ]; then
      printf '%s\n' "$cand"
      return 0
    elif command -v "$cand" >/dev/null 2>&1; then
      command -v "$cand"
      return 0
    fi
  done
  return 1
}

BROWSER_BIN="${MANGO_WEBAPP_BROWSER:-$(find_browser || true)}"
if [ -z "$BROWSER_BIN" ]; then
  echo "Kein unterstützter Browser (brave-origin, brave-browser, chromium, google-chrome) gefunden — WebApp-Installation übersprungen." >&2
  exit 1
fi

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
mkdir -p "$BIN_DIR" "$APP_DIR"

# Install GPU + Wayland wrapper for brave-origin if brave-origin is the detected browser
case "$BROWSER_BIN" in
  *brave-origin*)
    cat > "$BIN_DIR/brave-origin" <<EOF
#!/bin/sh
set -- "\$@"
has_pw=0
has_ozone=0
has_feat=0
for arg in "\$@"; do
    case "\$arg" in
        --password-store|--password-store=*) has_pw=1 ;;
        --ozone-platform|--ozone-platform=*|--ozone-platform-hint=*) has_ozone=1 ;;
        --enable-features|--enable-features=*) has_feat=1 ;;
    esac
done
set -- \\
    --ignore-gpu-blocklist \\
    --enable-gpu-rasterization \\
    --enable-zero-copy \\
    "\$@"
if [ "\$has_feat" -eq 0 ]; then
    set -- --enable-features=AcceleratedVideoDecodeLinuxGL,AcceleratedVideoDecodeLinuxZeroCopyGL,VaapiIgnoreDriverChecks "\$@"
fi
if [ "\$has_ozone" -eq 0 ]; then
    set -- --ozone-platform-hint=auto "\$@"
fi
if [ "\$has_pw" -eq 0 ]; then
    set -- --password-store=gnome-libsecret "\$@"
fi
exec "$BROWSER_BIN" "\$@"
EOF
    chmod +x "$BIN_DIR/brave-origin"
    ln -sf brave-origin "$BIN_DIR/brave-origin-stable"

    if [ -f /usr/share/applications/brave-origin.desktop ]; then
      cp -f /usr/share/applications/brave-origin.desktop "$APP_DIR/brave-origin.desktop"
      sed -i "s|/usr/bin/brave-origin-stable|$BIN_DIR/brave-origin|g" "$APP_DIR/brave-origin.desktop"
    fi
    ;;
esac

write_webapp() {
  local id="$1"
  local profile="$2"
  local url="$3"
  local origin="$4"
  local force_dark="$5"
  local name="$6"
  local comment="$7"
  local icon="$8"
  local categories="$9"
  local keywords="${10}"
  local wmclass="${11}"

  cat > "$BIN_DIR/$id" <<EOF
#!/bin/sh
set -eu
PROFILE_DIR="\$HOME/.config/$profile"
PREFS="\$PROFILE_DIR/Default/Preferences"
LOCAL_STATE="\$PROFILE_DIR/Local State"
mkdir -p "\$PROFILE_DIR/Default"
python3 - "\$PREFS" "\$LOCAL_STATE" "$origin" "$force_dark" <<'PY'
import json, os, sys, time
p, ls_path, origin, force_dark = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] == "1"
data = {}
if os.path.exists(p):
    try:
        with open(p, "r", encoding="utf-8") as f:
            data = json.load(f)
    except Exception:
        data = {}
changed = False
browser = data.setdefault("browser", {})
if browser.get("custom_chrome_frame") is not False:
    browser["custom_chrome_frame"] = False
    changed = True
if force_dark:
    theme = browser.setdefault("theme", {})
    if theme.get("color_scheme2") != 2:
        theme["color_scheme2"] = 2
        changed = True
gcm = data.setdefault("gcm", {})
if gcm.get("channel_status") is not True:
    gcm["channel_status"] = True
    changed = True
exc = data.setdefault("profile", {}).setdefault("content_settings", {}).setdefault("exceptions", {})
notifs = exc.setdefault("notifications", {})
autoblock = exc.get("permission_autoblocking_data")
now_win = str(int((time.time() + 11644473600) * 1_000_000))
entry = notifs.get(origin)
if not isinstance(entry, dict) or entry.get("setting") != 1 or "last_modified" not in entry:
    notifs[origin] = {"last_modified": now_win, "setting": 1}
    changed = True
if isinstance(autoblock, dict) and isinstance(autoblock.get(origin), dict):
    setting = autoblock[origin].get("setting")
    if isinstance(setting, dict) and "Notifications" in setting:
        setting.pop("Notifications", None)
        if not setting:
            autoblock.pop(origin, None)
        changed = True
if changed:
    with open(p, "w", encoding="utf-8") as f:
        json.dump(data, f, separators=(",", ":"))
ls = {}
if os.path.exists(ls_path):
    try:
        with open(ls_path, "r", encoding="utf-8") as f:
            ls = json.load(f)
    except Exception:
        ls = {}
orig = ls.setdefault("brave", {}).setdefault("origin", {})
if orig.get("free_tier_accepted") is not True:
    orig["free_tier_accepted"] = True
    with open(ls_path, "w", encoding="utf-8") as f:
        json.dump(ls, f, separators=(",", ":"))
PY
TARGET_URL="$url"
if [ \$# -gt 0 ]; then
  case "\$1" in
    http://*|https://*) TARGET_URL="\$1"; shift ;;
  esac
fi
exec "$BROWSER_BIN" \\
  --user-data-dir="\$PROFILE_DIR" \\
  --password-store=gnome-libsecret \\
  --ozone-platform=wayland \\
  --disable-features=WaylandWindowDecorations \\
  --ignore-gpu-blocklist \\
  --enable-gpu-rasterization \\
  --enable-zero-copy \\
  --enable-features=AcceleratedVideoDecodeLinuxGL,AcceleratedVideoDecodeLinuxZeroCopyGL,VaapiIgnoreDriverChecks \\
  --no-first-run \\
  --no-default-browser-check \\
  --app="\$TARGET_URL" \\
  "\$@"
EOF
  chmod +x "$BIN_DIR/$id"

  cat > "$APP_DIR/$id.desktop" <<EOF
[Desktop Entry]
Version=1.0
Name=$name
Comment=$comment
Exec=$BIN_DIR/$id %u
Icon=$icon
Type=Application
Categories=$categories
Keywords=$keywords
StartupWMClass=$wmclass
Terminal=false
SingleMainWindow=true
X-GNOME-UsesNotifications=true
EOF
}

write_webapp "youtube-webapp" "youtube-webapp" "https://www.youtube.com" "https://www.youtube.com:443,*" "1" \
  "YouTube" "YouTube Web App (frameless)" "youtube" "AudioVideo;Video;Network;" "YouTube;Video;Music;Stream;" "brave-www.youtube.com__-Default"

write_webapp "gmail-webapp" "gmail-webapp" "https://mail.google.com" "https://mail.google.com:443,*" "0" \
  "Gmail" "Gmail Web App (frameless)" "gmail" "Network;Email;" "Gmail;Mail;Google Mail;Email;" "brave-mail.google.com__-Default"

write_webapp "google-calendar-webapp" "gmail-webapp" "https://calendar.google.com" "https://calendar.google.com:443,*" "1" \
  "Google Kalender" "Google Kalender Web App (frameless)" "google-calendar" "Office;Calendar;Network;" "Calendar;Kalender;Google Calendar;Termine;" "brave-calendar.google.com__-Default"

write_webapp "whatsapp-webapp" "whatsapp-webapp" "https://web.whatsapp.com" "https://web.whatsapp.com:443,*" "0" \
  "WhatsApp" "WhatsApp Web App (frameless)" "whatsapp" "Network;InstantMessaging;Chat;" "WhatsApp;Chat;Messenger;" "brave-web.whatsapp.com__-Default"

write_webapp "google-docs-webapp" "google-office-webapp" "https://docs.google.com/document/" "https://docs.google.com:443,*" "0" \
  "Google Docs" "Google Docs Web App (frameless)" "google-docs" "Office;WordProcessor;Network;" "Docs;Text;Document;Google;" "brave-docs.google.com__document_-Default"

write_webapp "google-sheets-webapp" "google-office-webapp" "https://docs.google.com/spreadsheets/" "https://docs.google.com:443,*" "0" \
  "Google Tabellen" "Google Sheets Web App (frameless)" "google-sheets" "Office;Spreadsheet;Network;" "Sheets;Tabellen;Spreadsheet;Google;" "brave-docs.google.com__spreadsheets_-Default"

write_webapp "google-slides-webapp" "google-office-webapp" "https://docs.google.com/presentation/" "https://docs.google.com:443,*" "0" \
  "Google Präsentationen" "Google Slides Web App (frameless)" "google-slides" "Office;Presentation;Network;" "Slides;Presentation;Präsentationen;Google;" "brave-docs.google.com__presentation_-Default"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

echo "WebApps installiert mit Browser: $BROWSER_BIN"
