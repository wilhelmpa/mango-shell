# mango-shell

![Rust](https://img.shields.io/badge/Rust-calloop%20%2B%20SCTK-orange?style=flat-square&logo=rust)
![Wayland](https://img.shields.io/badge/Wayland-wlr--layer--shell-blue?style=flat-square&logo=wayland)
![Compositor](https://img.shields.io/badge/MangoWM-0.19.13-7aa2f7?style=flat-square)
![Linux](https://img.shields.io/badge/Linux-Arch%20%7C%20Fedora%20%7C%20Debian%20%7C%20openSUSE-informational?style=flat-square&logo=linux)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-blue.svg?style=flat-square)](LICENSE)

A lightweight, GPU-conscious **standalone Wayland Desktop Shell, Panel & Dock** for [MangoWM](https://github.com/mangowm/mango), written in **Rust** around a single `calloop` + `smithay-client-toolkit` event-loop daemon (`mango-shell-rs`). Combines a configurable layer-shell bar & workspace switcher, app launcher, multi-monitor Display/Scale/Night Light controls, PipeWire audio mixer, NetworkManager UI, desktop icons, compositor blur/theme sync, custom 4K wallpapers, and bundled MangoWM patches.

---

## Features

- **Edge Bar (`bar.rs`)**
  - Configurable placement on **Top, Bottom, Left, or Right** monitor edges.
  - Three bar styles: **Full Width**, **Floating** (configurable margin and corner radius), and **Dock** (compact pill).
  - Workspace switcher with **drag-and-drop reordering** synchronized to MangoWM, custom workspace names, optional workspace numbers, optional per-workspace app icons, and layout indicator (`Tile`, `Monocle`, `Deck`, `Vertical`, `Right Tile`).
  - Integrated media pill (MPRIS Play/Pause, Next, Previous), **Show Desktop** button, cursor-preserving window minimize/restore (`mango-shell minimize` / `restore-minimized`), notification dot on the clock pill, and minimized window indicator.
- **Design & Glass Panel (`menu.rs`, `theme.rs`)**
  - 4-tab control center (*Wallpapers*, *Colors & Glass*, *Layout & Font*, *Widgets*) with live previews and persistence in `shell-config.json` & `theme.json`.
  - Per-widget bar configuration (*Widgets* tab, grouped into *System & Hardware*, *Shell & Utilities*, and *Quick Actions*) with independent **Show/Hide** and **Label On/Icon Only** toggles plus automatic hardware detection (unavailable Brightness, Power Profile, or Fan pills auto-hide from the bar without errors).
  - Dynamic symbolic status icons across Power Mode, Brightness (low/half/full sun), Audio (mute/low/mid/high speaker), Fan (off/normal/mid/high), and Network (Ethernet, Wi-Fi signal bars, Offline).
  - Real-time glass tuning (Bar Opacity, Surface Opacity, Bar Scrim, plus compositor blur noise/brightness/saturation synced with MangoWM).
  - **Adaptive**, **Dark**, and **Light** modes with 12 accent presets synced automatically across `mango-shell-rs`, **GTK4**, **GTK3**, **Ghostty**, and **Mako**.
  - Built-in **Colloid folder icon accent tinting** (original, adaptive wallpaper color, or custom hue/presets) and live `gtk-4.0` CSS color tokens.
  - Outer **Hot Corners** (top-left/top-right 3×3 Workspace Overview, bottom-left/bottom-right Show Desktop) and window border radius / gap synchronization.
- **Bundled 4K Wallpapers & Live Animations (`wp_anim.rs`)**
  - **32 curated 4K wallpapers** bundled in `wallpapers/` (cozy lofi scenes, alpine mist, Nordic grain, obsidian architecture) plus **12 tintable SVG sources** in `wallpapers/svg/` rendered via `scripts/render-svg-dither.py` with Floyd-Steinberg dithering to prevent gradient banding.
  - Optional hardware-friendly procedural animated overlays for lofi scenes (flickering fireplace, steam, ambient rain/glow) and adaptive accent extraction via `scripts/wallpaper-theme.py`.
- **Launcher, Search & System Popups (`menu.rs`, `system.rs`)**
  - Application launcher (`Super + Space`) with frecency sorting, inline math evaluator, and fast user file search (`Desktop`, `Documents`, `Downloads` — including German XDG folder fallbacks).
  - Native **NetworkManager (`nmcli`)** popover (Wi-Fi toggle, scan, active IP/VPN badge, inline password prompt, wired Ethernet connect, and `nm-connection-editor` shortcut), **PipeWire / WirePlumber** audio sink & app stream mixer, **Display & Monitors** popover (internal `/sys/class/backlight/*` & DDC/CI **Brightness slider**, native `wlr-gamma-control` **Night Light**, per-monitor **Scale presets**, **DRM resolution switcher**, and **Set Primary** persisted to `config.conf`), K12 EC / generic `hwmon` thermal & fan status/control, multi-standard power profile switcher (`UPower`, `power-profiles-daemon`, ACPI `platform_profile`), and unified rounded context & power menus.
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
- Optional: **Ghostty**, **Brave Origin / Brave / Chromium** (for WebApps). The custom **Colloid-Nord-Yaru-Blue** icon overlay and **Colloid-Grey-Dark-Nord** GTK3/GTK4 theme are bundled directly in [`dotfiles/`](dotfiles/) and deployed automatically by `./install.sh` (which also installs the upstream `Colloid-Nord` base icon theme).

---

## Quick Start & Installation

### Prerequisites

- A **Wayland** session running **[MangoWM](https://github.com/mangowm/mango)** (`mango`, `mmsg`; optionally built with the bundled workspace/minimize patches via `--with-mango-patches`)
- **Rust** toolchain (`cargo` / `rustc`) and standard Wayland desktop utilities (`install.sh` installs these automatically on supported distributions)

### Step 1 — Clone & Run the Automated Installer

[`install.sh`](install.sh) auto-detects **Arch / CachyOS / EndeavourOS / Manjaro**, **Fedora / Nobara**, **Debian / Ubuntu / Pop!_OS / Linux Mint**, and **openSUSE (Tumbleweed / Leap)**, installs required packages, fetches the base **Colloid-Nord** icon theme (if missing), deploys GTK3/GTK4/Ghostty/Mako theme dotfiles, and compiles `mango-shell-rs --release`:

```bash
git clone https://github.com/wilhelmpa/mango-shell.git ~/.config/mango
cd ~/.config/mango
./install.sh
```

> **Note:** On Arch-based distros, install `mango` / `mangowm` first if not already present (for example via AUR: `paru -S mangowm-git`), or pass `--with-mango-patches` to compile patched MangoWM `0.19.13` directly into `/usr/local/bin`.

### Installer Options

| Flag | Description |
| :--- | :--- |
| `--no-pkgs` | Skip system package installation (use existing system tools) |
| `--no-build` | Skip `cargo build --release` |
| `--no-icons` | Skip downloading the base `Colloid-Nord` icon theme if missing |
| `--with-webapps` | Also install frameless Wayland GPU WebApps (`brave-origin`, `brave-browser`, `chromium`, or `google-chrome`) |
| `--with-mango-patches` | Also clone, patch, build, and install patched MangoWM `0.19.13` into `/usr/local/bin` via [`scripts/build-patched-mango.sh`](scripts/build-patched-mango.sh) |

To build and install only the patched MangoWM compositor binary (automatically cleaning up temporary build dependencies on Fedora):

```bash
~/.config/mango/scripts/build-patched-mango.sh
```

### Step 2 — Displays & Single-/Multi-Monitor Setup (Optional)

- `mango-shell` works **plug-and-play** on both single-monitor and multi-monitor setups without manual configuration — desktop icons automatically attach to your configured primary monitor or the first connected display.
- To change resolution, fractional scaling (`1x`, `1.25x`, `1.5x`, `2x`), or **Primary** display from the UI, open the **Display & Monitors** popup (via the Display pill or *Widgets → Quick Actions → Displays*). Changes are applied live via `mmsg` and saved to [`config.conf`](config.conf).
- You can also inspect outputs (`wlr-randr` or `mmsg get all-monitors`) and uncomment/adapt the example `monitor_rule` lines in [`config.conf`](config.conf).

### Step 3 — Reload & Start the Shell

```bash
mmsg dispatch reload_config
~/.config/mango/scripts/mango-shell restart
```

> **Automatic Hardware Detection:** On laptops, desktops without DDC/CI (`ddcutil`), or systems without EC fan control / `power-profiles-daemon`, `mango-shell` detects available backends automatically (`/sys/class/backlight/*`, DDC/CI, `UPower` / `net.hadess.PowerProfiles` / ACPI `platform_profile`, K12 EC / generic Linux `hwmon`) and hides unsupported status pills cleanly from the bar instead of showing errors.

### Updating

```bash
cd ~/.config/mango
git pull
(cd mango-shell-rs && cargo build --release)
./scripts/mango-shell restart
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

## Hot Corners

`mango-shell` places invisible `4×4 px` `Layer::Overlay` corner sensors (`sync_hot_corners` in [`main.rs`](mango-shell-rs/src/main.rs)) at the **outer corners** of your display layout with a `550 ms` debounce cooldown:

| Corner | Monitor Placement | Action |
| :--- | :--- | :--- |
| **Top-Left** | Leftmost monitor (or single display) | Toggle **3×3 Workspace Overview** (`mmsg dispatch toggleworkspaceoverview,all`) |
| **Top-Right** | Rightmost monitor (or single display) | Toggle **3×3 Workspace Overview** (`mmsg dispatch toggleworkspaceoverview,all`) |
| **Bottom-Left** | Leftmost monitor (or single display) | Toggle **Show Desktop** on that monitor |
| **Bottom-Right** | Rightmost monitor (or single display) | Toggle **Show Desktop** on that monitor |

- On multi-monitor setups, sensors only attach to the **outermost** left and right monitor edges (`min_x` / `max_x`) so moving your pointer across inner screen boundaries never accidentally triggers a hot corner.
- Triggering **Show Desktop** moves windows cleanly out of view without moving/warping the mouse cursor (`show_desktop_tags` / `MinimizePositionTracker`).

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
├── LICENSE                      # GNU General Public License v3.0 (GPL-3.0)
├── THIRD_PARTY_LICENSES.md      # Attribution & licenses for bundled Colloid (GPL-3.0) and Yaru (CC BY-SA 4.0) assets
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
│       ├── system.rs            # Hardware capability detection, monitors, audio, brightness, fans, file search, ICS calendar & IMAP alerts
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
│   ├── brightness.sh            # Internal backlight (/sys/class/backlight) + DDC/CI brightness controller
│   ├── fan-status.sh            # K12 EC & generic Linux hwmon fan/temperature reader
│   ├── idle.sh                  # DPMS & idle timeout manager (swayidle)
│   ├── power-menu.sh            # Standalone fuzzel power menu fallback
│   └── power-profile.sh         # Multi-standard power profile CLI (UPower / hadess / ACPI platform_profile)
├── dotfiles/                    # Tracked GTK3, GTK4, Colloid-Grey-Dark-Nord, Colloid-Nord-Yaru-Blue icons, Ghostty & Mako configs
├── wallpapers/                  # 32 bundled 4K raster wallpapers + 12 tintable SVGs (wallpapers/svg/)
└── webapps/
    └── install-webapps.sh       # Frameless Wayland GPU WebApp installer
```

---

## License & Third-Party Attribution

`mango-shell` is licensed under the **[GNU General Public License v3.0 (GPL-3.0)](LICENSE)**.

Bundled and automatically installed third-party theme assets follow their upstream open-source licenses (see [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) for full details and modification notes):

- **Colloid GTK & Icon Theme** (`dotfiles/themes/Colloid-Grey-Dark-Nord`, `dotfiles/gtk-4.0/colloid-grey-nord`, `Colloid-Nord` base icons): **GNU GPL-3.0** by [vinceliuice](https://github.com/vinceliuice).
- **Ubuntu Yaru Icons** (Yaru Blue Dark `places` & matching file-manager icons adapted in `dotfiles/icons/Colloid-Nord-Yaru-Blue`): **CC BY-SA 4.0** by Canonical Ltd. / Ubuntu Yaru Team ([ubuntu/yaru](https://github.com/ubuntu/yaru)).

---

**Keywords:** `wayland` · `wayland-desktop-shell` · `mangowm` · `mango` · `rust` · `smithay-client-toolkit` · `calloop` · `layer-shell` · `wayland-bar` · `wayland-panel` · `desktop-environment` · `night-light` · `pipewire` · `networkmanager` · `multi-monitor` · `hot-corners` · `gtk4-theming` · `lofi-wallpapers` · `linux-desktop` · `dotfiles`
