# mango-shell

![Rust](https://img.shields.io/badge/Rust-calloop%20%2B%20SCTK-orange?style=flat-square&logo=rust)
![Wayland](https://img.shields.io/badge/Wayland-wlr--layer--shell-blue?style=flat-square&logo=wayland)
![Compositor](https://img.shields.io/badge/MangoWM-0.19.13-7aa2f7?style=flat-square)
![Linux](https://img.shields.io/badge/Linux-Arch%20%7C%20Fedora%20%7C%20Debian%20%7C%20openSUSE-informational?style=flat-square&logo=linux)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-blue.svg?style=flat-square)](LICENSE)

A lightweight, **performance-tuned standalone Wayland Desktop Shell, Panel & Dock** for [MangoWM](https://github.com/mangowm/mango), written in **Rust** around a single `calloop` + `smithay-client-toolkit` event-loop daemon (`mango-shell-rs`). Combines minimal frosted-glass compositor blur, live adaptive GTK4/GTK3/Ghostty/Mako theming, folder accent tinting, workspace naming & drag-and-drop, multi-monitor Display/Scale/Night Light controls, PipeWire audio mixing, NetworkManager UI, desktop icons, and bundled MangoWM patches.

![mango-shell Frosted Glass, GTK4 Theme Sync & Edge Bar](docs/screenshots/hero-glass.webp)

---

## Screenshots

| Minimal Floating Bar & Neon Frosted Glass | Adaptive Glass & Design Control Center |
| :---: | :---: |
| ![Minimal Floating Bar & Neon Frosted Glass](docs/screenshots/glass-minimal.webp) | ![Vibrant Adaptive Glass & Design Panel](docs/screenshots/design-panel-pop.webp) |
| **Application Launcher Grid & Search** | **Display, Scale, Resolution & Night Light** |
| ![Application Launcher](docs/screenshots/apps.webp) | ![Display & Monitors Popup](docs/screenshots/display.webp) |
| **Fan & Thermal Curves (EC / hwmon)** | **Floating Vertical Edge Bar & Power Menu** |
| ![Fan & Thermal Control](docs/screenshots/fan.webp) | ![Floating Left Bar & Power Menu](docs/screenshots/vertical-bar.webp) |

---

## Performance & Architecture

Designed from the ground up in **Rust** for ultra-low idle CPU usage, instant input latency, and minimal memory overhead on multi-monitor 4K HiDPI desktops:

- **Single Event-Driven Daemon:** Built on `calloop`, `smithay-client-toolkit`, `tiny-skia`, `cosmic-text`, and `resvg` — no Electron, WebView, GTK widget tree, or heavyweight runtime processes behind the shell itself.
- **Zero-Poll Wayland & Compositor Sync:** Subscribes to MangoWM's persistent `mmsg -w` event stream and paces redraws strictly via `wl_surface::frame` callbacks (`frame_pending`), keeping idle CPU near `0%`.
- **Dirty-Tile Swizzle & Canvas Reuse:** Reuses offscreen `cached_canvas` surfaces across frames and updates Wayland SHM buffers incrementally with tile-level damage bitmasks (`rgba_pm_to_bgra_tiles`) instead of re-copying full 4K framebuffers.
- **Non-Blocking Background I/O:** NetworkManager scans, PipeWire introspection, `.ics` calendar sync, IMAP mail checks, DRM/DDC-CI probes, and thumbnail decoding run on dedicated background workers so UI clicks and animations never stutter.
- **Smart Animation Pacing & Memory Cap:** Procedural wallpaper micro-animations render only small affected strips (`wp_anim.rs`) and automatically pause during window moves/resizes; `mallopt(M_ARENA_MAX, 2)` caps glibc arena fragmentation under HiDPI workloads.
- **Zero Cursor-Warp Desktop Interactions:** **Minimize** and **Show Desktop** preserve your exact cursor position across multi-monitor HiDPI setups via `MinimizePositionTracker` and virtual pointer restoration.

---

## Features

### Edge Bar, Workspaces & Dock (`bar.rs`, `main.rs`)
- **Flexible Placement & Styles:** Dock the bar on **Top, Bottom, Left, or Right** monitor edges in **Full Width**, **Floating** (configurable outer margin & corner radius), or compact **Dock** mode.
- **Goth Corners & Auto-Hide:** Optional concave **Goth Corners** frame windows cleanly in Full Width mode; toggleable **Auto-Hide** reveals the bar automatically on edge hover or fullscreen triggers.
- **Custom Workspace Naming & Display:** Assign custom per-monitor names (right-click any workspace pill or open the *Layout & Workspaces* popover) and independently toggle **Workspace Names**, **Numbers**, **Per-Workspace App Icons**, **Layout Symbol** (`Tile`, `Monocle`, `Deck`, `Vertical`, `Right Tile`), and **Dividers**.
- **Drag-and-Drop Reordering:** Reorder workspaces (synced live into MangoWM tags) and reorder pinned/running dock icons via direct drag-and-drop.
- **Integrated Taskbar & Context Menu:** Optional **Workspace Isolation** per workspace, 3 **Dock Icon Styles** (`Icon`, `Pill`, `Active`), configurable dock size, icon scale, and pill border radius, plus a unified right-click menu (*Pin/Unpin*, *Launch New*, *Focus*, *Minimize*, *Close*, *Isolate Workspaces*).
- **Per-Monitor MPRIS Media & Quick Actions:**
  - Independent per-monitor **MPRIS Media Pill** (Previous / Play-Pause / Next) tied to windows on each screen.
  - **Audio:** Left-click mute toggle, right-click PipeWire mixer, scroll wheel `±5%` volume (up to `150%`).
  - **Display / Brightness:** Left-click Display & Night Light popup, scroll wheel `±5%` brightness.
  - **Power Profile / Wallpaper / Network / Layout:** Single-click quick actions (cycle power profile, open Design panel, open Network popover, open Layout/Workspaces) and right-click shortcuts (Power Profile popup, instant random wallpaper, `nm-connection-editor`, cycle window layout).
  - **Clock & Alerts:** Live unread notification badge + Do Not Disturb indicator, **Show Desktop** button, **Minimized Windows** restore menu, and live **Stop Recording** pill.

### 4-Tab Design, Glass & Widgets Control Center (`menu.rs`, `theme.rs`, `icons.rs`)
- **Wallpapers Tab:** **38 curated 4K raster wallpapers** + **12 tintable SVGs** rasterized with Floyd-Steinberg dithering (`scripts/render-svg-dither.py`, preventing gradient banding), thumbnail grid, live search with blinking caret, **Random** picker, **Custom Folder** chooser & reset, per-SVG Hue/Saturation tinting, **Wallpaper Dimming** slider, and optional hardware-friendly **Procedural Lofi Animations** (`FireplaceCabin`, `CozyRain`, `StarryNight`).
- **Colors & Glass Tab:** **Adaptive Wallpaper Palette** (automatic accent & tonal extraction via `wallpaper-theme.py`) or 12 manual presets; independent **Bar Opacity/Tone**, **Widget Opacity/Tone**, compositor **Blur Strength**, **Window Blur**, and **Window Opacity** synced directly into MangoWM (`window_sync_bar`); toggleable **Overlay Borders**, **Inner Borders**, and Auto/Custom border & text colors; **Colloid Folder Icon Accent Tinting** (`Original`, `Wallpaper Adaptive` updating live on wallpaper change, or custom presets); real-time theme & CSS synchronization across **mango-shell**, **GTK4** (`mango-wallpaper-colors.css`), **GTK3**, **Ghostty**, and **Mako**; one-click **Reset Defaults**.
- **Layout & Font Tab:** Live controls for Bar Edge/Style, Goth Corners, Auto-Hide, Dock Size & Icon Style/Radius, Window Border Radius, Inner & Outer Window Gaps, Horizontal & Vertical Widget Padding, Font Scale & Weight, UI Icon Scale, and App Icon Scale.
- **Widgets Tab:** Organized into **System & Hardware**, **Shell & Utilities**, and **Quick Actions** (*Displays*, *Audio*, *Network*, *Power*) with per-widget **Show/Hide** and **Label On / Icon Only** toggles, bulk controls, inline hardware status badges, and automatic bar auto-hide when sensors are absent.

### Launcher, System Popups & Universal Hardware Backends (`menu.rs`, `system.rs`, `gamma.rs`)
- **Application Launcher (`Super + Space`):** Switchable **Grid** (with or without app labels) and **List** views, frecency ranking, inline **math evaluator** (click result to copy), and instant local file search (`Desktop`, `Documents`, `Downloads`, with German XDG folder fallbacks).
- **Display & Monitors:** Dual **Brightness** backend supporting internal laptop `/sys/class/backlight/*` (`brightnessctl` / sysfs) and external **DDC/CI** (`ddcutil`), native **`wlr-gamma-control` Night Light** (`3500K Warm`, `4500K Dusk`, `5500K Mild` + Kelvin slider), multi-monitor selector, fractional **Scale presets** (`1x`, `1.25x`, `1.5x`, `2x`), live **DRM Resolution** switcher, and **Set Primary** persisted into `config.conf`.
- **NetworkManager (`nmcli`):** Wi-Fi radio toggle, network scan, signal strength bars, security indicators, inline password prompt, active IP & VPN badge, wired Ethernet connect/disconnect, and `nm-connection-editor` shortcut.
- **Audio (`PipeWire / WirePlumber`):** Master volume slider, mute toggle, output sink switcher, and per-application stream mute/controls.
- **Fan & Thermal Control:** Full GMKtec K12 EC fan control (`Auto (BIOS)`, *Custom Curve*, Fixed levels `0–5`, dual CPU & System RPM/temp) with automatic **generic Linux `hwmon`** read-only sensor fallback.
- **Power Profiles & Session Power Menu:** Multi-standard backend (`UPower.PowerProfiles`, `net.hadess.PowerProfiles`, ACPI `/sys/firmware/acpi/platform_profile`) plus unified rounded **Session & Power** menu (*Suspend*, *Log Out*, *Restart*, *Shut Down*).
- **Calendar, Agenda, Notification History & Email Alerts:** Monthly calendar & multi-feed `.ics` agenda (`calendar-urls.local.json`, gitignored) with `mako` pre-event notifications, interactive notification center (*Do Not Disturb*, click-to-focus, *Dismiss All*), and async IMAP unread alerts (`mail.local.json`, gitignored) + Gmail window-title fallback.

### Desktop Icons, Capture, Session Restore & Compositor Patches
- **Native Desktop Icons & 120 FPS Drag Ghost (`desktop.rs`):** Layer-shell desktop grid (`~/Desktop` / `~/Schreibtisch`) on the primary/first monitor with rubber-band selection, smooth cursor drag ghost, *New Folder*, *Open in Terminal*, *Copy/Cut/Paste*, *Duplicate*, *Sort by Name*, *Trash*, and *Empty Trash*.
- **Capture Overlay (`capture.rs`):** `Print` / `Super + Shift + S` screenshot (`grim` -> `~/Pictures/Screenshots` + clipboard) and screen recording (`wf-recorder` -> `~/Videos/Recordings`) across **Region**, **Monitor**, or **Window** scopes.
- **Session Save & Reboot Restore (`session.rs`):** Saves running apps, workspace assignments, monitor layout, tile ordering, floating/maximized state, and Ghostty working directories to gitignored `saved-session.json` with optional auto-restore.
- **Outer Hot Corners (`main.rs`):** Invisible `4×4 px` `Layer::Overlay` sensors on the outermost monitor corners (`550 ms` debounce) for 3×3 Workspace Overview (top corners) and cursor-preserving Show Desktop (bottom corners).
- **Frameless GPU WebApps (`webapps/install-webapps.sh`):** Optional standalone Wayland WebApp installer (YouTube, Gmail, Google Calendar, WhatsApp, Google Docs, Sheets, Slides) with Ozone Wayland & VA-API acceleration.
- **Bundled MangoWM Compositor Patches (`patches/`, `scripts/build-patched-mango.sh`):** **`mangowm-0.19.13-minimize-dir.patch`** (bar-edge-aware minimize slide directions) and **`mangowm-0.19.13-overview-workarea.patch`** (edge-to-edge 3×3 overview fitted to each monitor's work area across Top/Bottom/Left/Right bars, Floating/Dock styles, and Auto-Hide).

---

## Requirements

- [MangoWM](https://github.com/mangowm/mango) (`mango`, `mmsg`; optionally built with bundled shell patches via `--with-mango-patches`)
- **Rust** toolchain (`cargo` / `rustc`) to build `mango-shell-rs`
- Runtime utilities: `swaybg`, `mako`, `swayidle`, `wireplumber`, `pipewire`, `grim`, `wl-clipboard`, `wf-recorder`, `ddcutil`, `power-profiles-daemon`, `playerctl`, `lxqt-policykit`, `python3`, `imagemagick`, `xdg-utils`
- Optional: **Ghostty**, **Brave Origin / Brave / Chromium** (for WebApps). The custom **Colloid-Nord-Yaru-Blue** icon overlay and **Colloid-Grey-Dark-Nord** GTK3/GTK4 theme are bundled directly in [`dotfiles/`](dotfiles/) and deployed automatically by `./install.sh` (which also installs the upstream `Colloid-Nord` base icon theme).

---

## Quick Start & Safe Installation

> **Non-Destructive & Reversible by Design:** `mango-shell` never silently clobbers your existing desktop setup.
> - **Automatic Backups:** Before applying any theme, icon, Ghostty, Mako, WebApp, or `gsettings` change, [`install.sh`](install.sh) and [`scripts/restore-theme.sh`](scripts/restore-theme.sh) snapshot your existing files and original `gsettings` values into `~/.local/state/mango-shell/backups/<timestamp>/`.
> - **File-Level Precision:** Only the specific theme/config files managed by `mango-shell` are touched — unrelated files inside `~/.config/gtk-4.0`, `~/.config/ghostty/themes`, your browser profiles, and distro packages are left completely untouched.
> - **Choose Your Scope:** Pick **Full Setup**, **Shell Only (`--minimal`)** (installs packages & builds `mango-shell-rs` without altering any GTK/icon/Ghostty/Mako configs), or **Custom** component-by-component selection.

### Prerequisites

- A **Wayland** session running **[MangoWM](https://github.com/mangowm/mango)** (`mango`, `mmsg`; optionally built with the bundled workspace/minimize patches via `--with-mango-patches` or **Full Setup**)
- **Rust** toolchain (`cargo` / `rustc`) and standard Wayland desktop utilities (`install.sh` installs these automatically on supported distributions)

### Step 1 — Clone & Run the Interactive Installer

[`install.sh`](install.sh) auto-detects **Arch / CachyOS / EndeavourOS / Manjaro**, **Fedora / Nobara**, **Debian / Ubuntu / Pop!_OS / Linux Mint**, and **openSUSE (Tumbleweed / Leap)**:

```bash
git clone https://github.com/wilhelmpa/mango-shell.git ~/.config/mango
cd ~/.config/mango
./install.sh
```

When run in a terminal, `./install.sh` launches an interactive menu:

1. **Full mango-shell Setup (Recommended)** — Distro packages, `mango-shell-rs` release binary, patched MangoWM `0.19.13` (`/usr/local/bin`), `Colloid-Nord` + `Colloid-Nord-Yaru-Blue` icons, GTK3/GTK4/Ghostty/Mako themes + `gsettings` sync, and optional GPU WebApps.
2. **Shell Only (Minimal)** — Distro packages and Rust release build only. Leaves all your existing GTK/icon/terminal/notification configs and `gsettings` completely untouched.
3. **Custom Selection** — Prompt `[Y/n]` / `[y/N]` for every component individually.

For non-interactive / scripted installs:

```bash
./install.sh --full       # Non-interactive full setup (mirrors the reference desktop setup)
./install.sh --minimal    # Non-interactive shell-only install (no theme/icon/gsettings changes)
```

> **Note:** On Arch-based distros, install `mango` / `mangowm` first if not already present (for example via AUR: `paru -S mangowm-git`), or choose **Full Setup** / `--with-mango-patches` to compile patched MangoWM `0.19.13` directly into `/usr/local/bin` without overwriting `/usr/bin/mango`.

### Installer Options

| Flag | Description |
| :--- | :--- |
| `--interactive` | Force interactive mode selection (*Full* / *Minimal* / *Custom*) |
| `--full` | Non-interactive full setup (packages, build, patched MangoWM, icons, GTK/Ghostty/Mako, `gsettings`) |
| `--minimal`, `--shell-only` | Non-interactive minimal setup (packages + Rust build only; zero theme or `gsettings` changes) |
| `-y`, `--yes` | Run non-interactively with current flags |
| `--no-pkgs` | Skip system package installation |
| `--no-build` | Skip `cargo build --release` |
| `--no-icons` | Skip `Colloid-Nord` base icons & `Colloid-Nord-Yaru-Blue` overlay |
| `--no-gtk` | Skip GTK3/GTK4 configs & `Colloid-Grey-Dark-Nord` system theme |
| `--no-ghostty` | Skip Ghostty config & themes |
| `--no-mako` | Skip Mako notification daemon config |
| `--no-themes` | Skip all GTK, Ghostty, and Mako theme files (`--no-gtk --no-ghostty --no-mako`) |
| `--no-gsettings` | Skip GNOME/GTK `gsettings` updates |
| `--with-webapps` | Install frameless Wayland GPU WebApps (`brave-origin`, `brave-browser`, `chromium`, or `google-chrome`) |
| `--with-mango-patches` | Clone, patch, build, and install patched MangoWM `0.19.13` into `/usr/local/bin` via [`scripts/build-patched-mango.sh`](scripts/build-patched-mango.sh) |

### What `install.sh` Touches (and How `uninstall.sh` Reverts It)

| Component | Target Paths Modified | Existing User Data Safety | Reverted by `uninstall.sh` |
| :--- | :--- | :--- | :--- |
| **Rust Shell Binary** | `~/.config/mango/mango-shell-rs/target/release/mango-shell-rs` | Self-contained inside repo | Stopped cleanly; repo kept or removed with `--remove-repo` / `--purge` |
| **Patched MangoWM** | `/usr/local/bin/mango`, `/usr/local/bin/mmsg` | Leaves `/usr/bin/mango` package untouched | Removed if installed by `mango-shell` (or via `--remove-patched-mango`) |
| **Icons** | `~/.local/share/icons/Colloid-Nord*`, `Colloid-Nord-Yaru-Blue` | Pre-existing `Colloid-Nord*` themes are preserved and not deleted on uninstall | Restores pre-existing overlay backup; deletes newly added base icons only if `mango-shell` installed them |
| **GTK3 / GTK4 / Theme** | Managed files in `~/.config/gtk-3.0/`, `~/.config/gtk-4.0/`, `~/.local/share/themes/Colloid-Grey-Dark-Nord` | File-level backup; unrelated user files (e.g. custom CSS) are untouched | Exact pre-install files restored; newly added files removed |
| **Ghostty & Mako** | `~/.config/ghostty/config.ghostty`, `themes/Neutral *`, `~/.config/mako/config` | Existing configs backed up verbatim; other Ghostty themes untouched | Exact pre-install configs restored; newly added files removed |
| **`gsettings`** | `org.gnome.desktop.interface` (`color-scheme`, `gtk-theme`, `icon-theme`, fonts, `cursor-theme`), `TextEditor.recolor-window` | Previous values saved to `gsettings.tsv` before changing | Restored to exact previous values (or reset if previously unset) |
| **WebApps** *(opt-in)* | `~/.local/bin/*-webapp`, `~/.local/share/applications/*-webapp.desktop` | Browser profiles & user data are never modified | Removes launchers & `.desktop` files only; browser profiles always kept |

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

## Clean Uninstallation (Zero Traces)

[`uninstall.sh`](uninstall.sh) uses the backup snapshot in `~/.local/state/mango-shell/backups/latest` (`entries.tsv`, `gsettings.tsv`, `manifest.env`) to cleanly reverse what `install.sh` changed without deleting unrelated user files:

```bash
# 1. Preview every restore & removal action first (modifies nothing)
~/.config/mango/uninstall.sh --dry-run

# 2. Interactive uninstall (restores configs + gsettings, prompts before removing icons/binaries/repo)
~/.config/mango/uninstall.sh

# 3. Complete zero-trace removal (restores configs + gsettings, removes repo, backups, WebApp launchers & /usr/local/bin/mango)
~/.config/mango/uninstall.sh --purge
```

- **Safe by default:** `--remove-repo` and `--purge-backups` default to **No** in interactive mode and require explicit flags in `-y`/`--yes` mode.
- **Browser profiles stay safe:** Removing WebApps only deletes `~/.local/bin/*-webapp` and `~/.local/share/applications/*-webapp.desktop`; your browser profiles and logins are never touched.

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
├── install.sh                   # Interactive, backup-safe distro-agnostic installer (Arch, Fedora, Debian, openSUSE)
├── uninstall.sh                 # Backup-restoring, zero-trace uninstaller (--dry-run, --purge)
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
├── docs/screenshots/            # README showcase screenshots (WebP)
├── wallpapers/                  # 38 bundled 4K raster wallpapers + 12 tintable SVGs (wallpapers/svg/)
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
