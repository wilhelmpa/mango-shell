# mango-shell

A lightweight, GPU-conscious **standalone Wayland Desktop Shell** for [MangoWM](https://github.com/mangowm/mango), written in **Rust** around a single `calloop` + `smithay-client-toolkit` event-loop daemon (`mango-shell-rs`) paired with bundled compositor patches, custom 4K wallpapers, GTK3/GTK4/Ghostty/Mako theme synchronization, and frameless GPU WebApps.

---

## Features

- **Edge Bar (`bar.rs`)**
  - Configurable placement on **Top, Bottom, Left, or Right** monitor edges.
  - Three bar styles: **Full Width**, **Floating** (configurable margin and corner radius), and **Dock** (compact pill).
  - Workspace switcher with **drag-and-drop reordering** synchronized to MangoWM, custom workspace names, optional workspace numbers, optional per-workspace app icons, and layout indicator (`Tile`, `Monocle`, `Deck`, `Vertical`, `Right Tile`).
  - Integrated media pill (MPRIS Play/Pause, Next, Previous), **Show Desktop** button, cursor-preserving window minimize/restore (`mango-shell minimize` / `restore-minimized`), notification dot on the clock pill, and minimized window indicator.
- **Design & Glass Panel (`menu.rs`, `theme.rs`)**
  - 4-tab control center (*Wallpapers*, *Colors & Glass*, *Layout & Font*, *Widgets*) with live previews and persistence in `shell-config.json` & `theme.json`.
  - Per-widget bar configuration (*Widgets* tab) with independent **Show/Hide** and **Label On/Icon Only** toggles (icon-only by default).
  - Dynamic symbolic status icons across Power Mode, Brightness (low/half/full sun), Audio (mute/low/mid/high speaker), Fan (off/normal/mid/high), and Network (Ethernet, Wi-Fi signal bars, Offline).
  - Real-time glass tuning (Bar Opacity, Surface Opacity, Bar Scrim, plus compositor blur noise/brightness/saturation synced with MangoWM).
  - **Adaptive**, **Dark**, and **Light** modes with 12 accent presets synced automatically across `mango-shell-rs`, **GTK4**, **GTK3**, **Ghostty**, and **Mako**.
  - Built-in **Colloid folder icon accent tinting** (original, adaptive wallpaper color, or custom hue/presets) and live `gtk-4.0` CSS color tokens.
  - Toggleable **Hot Corners** (top-left Overview, top-right Capture) and window border radius / gap synchronization.
- **Bundled 4K Wallpapers & Live Animations (`wp_anim.rs`)**
  - **32 curated 4K wallpapers** bundled in `wallpapers/` (cozy lofi scenes, alpine mist, Nordic grain, obsidian architecture) plus **12 tintable SVG sources** in `wallpapers/svg/` rendered via `scripts/render-svg-dither.py` with Floyd-Steinberg dithering to prevent gradient banding.
  - Optional hardware-friendly procedural animated overlays for lofi scenes (flickering fireplace, steam, ambient rain/glow) and adaptive accent extraction via `scripts/wallpaper-theme.py`.
- **Launcher, Search & System Popups (`menu.rs`, `system.rs`)**
  - Application launcher (`Super + Space`) with frecency sorting, inline math evaluator, and fast user file search (`Desktop`, `Documents`, `Downloads` — including German XDG folder fallbacks).
  - Native **NetworkManager (`nmcli`)** popover (Wi-Fi toggle, scan, active IP/VPN badge, inline password prompt, wired Ethernet connect, and `nm-connection-editor` shortcut), **PipeWire / WirePlumber** audio sink & app stream mixer, Display & Night Light popover with **Brightness slider** (`10–100%`) + native `wlr-gamma-control` **Night Light** (`gamma.rs`), K12 / ACPI fan control (`Auto (BIOS)`, `Custom Curve`, Fixed `0–5`), `power-profiles-daemon` switcher, and power menu.
- **Calendar, Agenda & Email Notifications (`system.rs`, `scripts/mail-check.py`)**
  - Interactive monthly calendar & upcoming agenda popup powered by private `.ics` feeds (`calendar-urls.local.json`, gitignored).
  - Desktop notifications (`mako`) before events (*"Event in 10 min"* / *"Event starting now"*) and unread counter alerts across multiple IMAP accounts (`mail.local.json`, gitignored).
- **Native Desktop Icons & 120 FPS Drag Ghost (`desktop.rs`)**
  - Layer-shell desktop icon canvas (`~/Desktop` with `~/Schreibtisch` fallback) supporting rubber-band selection, keyboard/mouse drag repositioning, and context actions (New Folder, Open in Terminal, Copy/Duplicate, Trash, Open With).
- **Capture Overlay (`capture.rs`)**
  - Region, Monitor, or Window screenshots (`grim` -> `~/Pictures/Screenshots`) and screen recordings (`wf-recorder` -> `~/Videos/Recordings`) with instant clipboard copy and desktop alerts (`Print` / `Super + Shift + S`).
- **Session Save & Reboot Restore (`session.rs`)**
  - Captures open apps, workspace assignments, monitor layout, floating/maximized state, and Ghostty working directories into gitignored `saved-session.json` so sessions rebuild cleanly across restarts.
- **Frameless GPU WebApps (`webapps/install-webapps.sh`)**
  - Installer for standalone Chromium/Brave Wayland WebApps (YouTube, Gmail, Google Calendar, WhatsApp, Google Docs, Sheets, Slides) with Ozone Wayland & VA-API hardware acceleration flags.
- **Bundled MangoWM Compositor Patches (`patches/`, `scripts/build-patched-mango.sh`)**
  - **`mangowm-0.19.13-minimize-dir.patch`**: Bar-edge-aware minimize animations synchronized with `mango-shell` bar placement (`bottom`, `top`, `left`, `right`).
  - **`mangowm-0.19.13-overview-workarea.patch`**: Fits the 3×3 workspace overview edge-to-edge into each monitor's usable work area (`mon->w`) with full cell/camera projection — automatically adapting to bar position (**Top / Bottom / Left / Right**), bar style (**Full / Floating / Dock**), and **Auto-Hide** (`exclusive_zone = 0`).

---

## Requirements

- [MangoWM](https://github.com/mangowm/mango) (`mango`, `mmsg`; optionally built with bundled shell patches via `--with-mango-patches`)
- **Rust** toolchain (`cargo` / `rustc`) to build `mango-shell-rs`
- Runtime utilities: `swaybg`, `mako`, `swayidle`, `wireplumber`, `pipewire`, `grim`, `wl-clipboard`, `wf-recorder`, `ddcutil`, `power-profiles-daemon`, `playerctl`, `lxqt-policykit`, `python3`, `imagemagick`, `xdg-utils`
- Optional: **Ghostty**, **Brave Origin / Brave / Chromium** (for WebApps), **Colloid-Nord-Yaru-Blue** icons in `~/.local/share/icons/`

---

## Installation

`install.sh` auto-detects **Arch / CachyOS / EndeavourOS / Manjaro**, **Fedora / Nobara**, **Debian / Ubuntu / Mint**, and **openSUSE**:

```bash
git clone https://github.com/wilhelmpa/mango-shell.git ~/.config/mango
cd ~/.config/mango
./install.sh
```

Useful installer flags:

| Flag | Description |
| :--- | :--- |
| `--no-pkgs` | Skip distro package installation |
| `--no-build` | Skip `cargo build --release` |
| `--no-icons` | Skip downloading Colloid-Nord base icons if missing |
| `--with-webapps` | Also install GPU frameless WebApps (`brave-origin`, `brave-browser`, `chromium`, or `google-chrome`) |
| `--with-mango-patches` | Also clone, patch, build, and install patched MangoWM `0.19.13` into `/usr/local/bin` via `scripts/build-patched-mango.sh` |

To build and install only the patched MangoWM compositor binary (automatically cleaning up temporary build dependencies on Fedora):

```bash
~/.config/mango/scripts/build-patched-mango.sh
```

After installation:

1. Check your monitor output names and resolutions (`wlr-randr` or `mmsg get all-monitors`) and adjust `monitor_rule` in [`config.conf`](config.conf).
2. Reload MangoWM and restart the shell daemon:

```bash
mmsg dispatch reload_config
~/.config/mango/scripts/mango-shell restart
```

---

## Local Configuration (Gitignored)

Sensitive and machine-local configs are excluded in [`.gitignore`](.gitignore) so you can safely push customizations:

- **Calendar ICS feeds** — `~/.config/mango/calendar-urls.local.json`:
  ```json
  [
    { "name": "Personal", "url": "https://calendar.google.com/calendar/ical/.../basic.ics", "color": "#88c0d0" }
  ]
  ```
- **IMAP Unread Mail Alerts** — `~/.config/mango/mail.local.json`:
  ```json
  [
    {
      "name": "Gmail",
      "host": "imap.gmail.com",
      "port": 993,
      "user": "you@example.com",
      "password": "app-password"
    }
  ]
  ```
- **Saved Desktop Session** — `~/.config/mango/saved-session.json` (managed automatically from the Power/Session menu).

---

## Keybindings (`config.conf`)

| Shortcut | Action |
| :--- | :--- |
| `Super + Space` | Open Application Launcher / Search |
| `Super + Return` / `Alt + Return` | Open Ghostty Terminal |
| `Super + B` | Open Brave Browser (`brave-origin`) |
| `Super + F` | Open Files (`nautilus`) |
| `Super + T` | Open Text Editor (`gnome-text-editor`) |
| `Super + Tab` | Toggle Workspace Overview |
| `Super + Left` / `Super + Right` | Switch Workspace Left / Right |
| `Ctrl + 1..9` | Jump to Workspace 1–9 |
| `Alt + 1..9` | Move Focused Window to Workspace 1–9 |
| `Super + Q` / `Alt + F4` | Close Focused Window |
| `Alt + V` / `Alt + \` | Toggle Floating Mode |
| `Alt + A` / `Alt + F` | Toggle Maximize / Fullscreen |
| `Super + H` / `Super + I` | Minimize Window |
| `Super + Shift + H` / `Super + Alt + H` | Restore Last / Open Minimized Menu |
| `Super + N` | Cycle Window Layout |
| `Super + W` | Open Wallpaper Switcher |
| `Print` / `Super + Shift + S` | Open Capture Overlay (Screenshot / Recording) |
| `Super + Escape` | Open Power Menu |
| `XF86Audio*` / `XF86MonBrightness*` | PipeWire Volume, MPRIS Media & DDC/CI Brightness |

Trackpad gestures (`3-finger` workspace swipe/overview, `4-finger` directional focus & overview pinch) and mouse bindings (`Super + Left/Right Click` move/resize) are configured in [`config.conf`](config.conf).

---

## Shell Daemon CLI (`scripts/mango-shell`)

```bash
~/.config/mango/scripts/mango-shell daemon            # Start daemon if not running
~/.config/mango/scripts/mango-shell restart           # Rebuild-safe clean restart (--no-restore)
~/.config/mango/scripts/mango-shell toggle <menu>     # apps | network | wallpaper | audio | display | fan | powerprofile | calendar | minimized | power | layout
~/.config/mango/scripts/mango-shell capture           # Open capture overlay
~/.config/mango/scripts/mango-shell show-desktop      # Toggle desktop visibility (cursor-preserving)
~/.config/mango/scripts/mango-shell minimize [id]     # Minimize active or target window without cursor warp
~/.config/mango/scripts/mango-shell restore-minimized [id] # Restore minimized window without cursor warp
~/.config/mango/scripts/mango-shell reload-theme      # Re-apply theme & folder accent CSS/icons
```

---

## Repository Structure

```text
.
├── config.conf                  # MangoWM compositor, monitor, blur, gesture & keybind config
├── install.sh                   # Standalone distro-agnostic installer (Arch, Fedora, Debian, openSUSE)
├── patches/
│   ├── mangowm-0.19.13-minimize-dir.patch      # Bar-edge-aware minimize animation patch
│   └── mangowm-0.19.13-overview-workarea.patch # Work-area 3x3 overview layout & projection patch
├── shell-config.json            # Bar edge, radius, spacing, hot corners, Night Light & workspace names
├── theme.json                   # Theme mode, glass opacities & accent color tokens
├── mango-shell-rs/
│   ├── Cargo.toml               # Rust workspace manifest (SCTK, calloop, tiny-skia, cosmic-text, resvg)
│   └── src/
│       ├── main.rs              # Daemon entry, Unix socket IPC, bar/menu/desktop coordination & alerts
│       ├── bar.rs               # Layer-shell edge panel renderer & workspace drag-and-drop
│       ├── menu.rs              # Popups, 4-tab Design & Widgets panel, network, calendar, audio, fan & power menus
│       ├── capture.rs           # Screenshot & screen recording overlay (grim / wf-recorder)
│       ├── desktop.rs           # Desktop icon grid, rubber-band selection & drag-ghost surface
│       ├── gamma.rs             # Native wlr-gamma-control Night Light controller
│       ├── icons.rs             # Icon theme lookup, SVG/PNG decoding & accent folder recoloring
│       ├── render.rs            # Software tiny-skia & cosmic-text rendering primitives
│       ├── session.rs           # Layout/window/terminal capture & reboot-safe session restore
│       ├── system.rs            # Audio, brightness, fans, file search, ICS calendar & IMAP alerts
│       ├── theme.rs             # Palette engine & live GTK3/GTK4/Ghostty/Mako synchronization
│       ├── tracker.rs           # Persistent window event listener (mmsg -w) & state cache
│       └── wp_anim.rs           # Hardware-conscious procedural lofi wallpaper animations
├── scripts/
│   ├── mango-shell              # Daemon control & IPC wrapper script
│   ├── mango-bar / mango-menu   # Legacy compatibility shims delegating to mango-shell
│   ├── build-patched-mango.sh   # Automated builder & installer for patched MangoWM 0.19.13
│   ├── restore-theme.sh         # Restores bundled GTK3/GTK4/Ghostty/Mako dotfiles & gsettings
│   ├── wallpaper.sh             # Wallpaper setter, random cycler & theme hook (swaybg)
│   ├── wallpaper-theme.py       # Adaptive color extraction from active wallpaper
│   ├── render-svg-dither.py     # Banding-free 4K SVG rasterizer with Floyd-Steinberg dithering
│   ├── mail-check.py            # Async-friendly IMAP unread checker for bar notifications
│   ├── audio-menu.sh            # Standalone PipeWire output fuzzel menu fallback
│   ├── brightness.sh            # DDC/CI + internal backlight brightness controller
│   ├── fan-status.sh            # ACPI / laptop fan RPM & mode reader
│   ├── idle.sh                  # DPMS & idle timeout manager (swayidle)
│   ├── power-menu.sh            # Standalone fuzzel power menu fallback
│   └── power-profile.sh         # power-profiles-daemon CLI & fuzzel wrapper
├── dotfiles/                    # Tracked GTK3, GTK4, Colloid-Grey-Dark-Nord, Colloid-Nord-Yaru-Blue icons, Ghostty & Mako configs
├── wallpapers/                  # 32 bundled 4K raster wallpapers + 12 tintable SVGs (wallpapers/svg/)
└── webapps/
    └── install-webapps.sh       # Frameless Wayland GPU WebApp installer
```
