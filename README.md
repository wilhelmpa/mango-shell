# mango-shell

Eine schnelle, modulare Desktop-Shell in reinem **Rust** (`wayland-client` + `smithay-client-toolkit` + `tiny-skia` + `cosmic-text` + `resvg`) für **MangoWM** auf Wayland/Linux.

Ein einziger schlanker Daemon (`mango-shell-rs`, ~6,2 MB Release-Binary, 0 GTK/Qt-Abhängigkeiten) vereint Taskleiste, Dock, App-Launcher, Kalender & Benachrichtigungen, PipeWire-Audiomixer, MPRIS2-Mediensteuerung, natives Nachtlicht, ein 3-Tab-Design-&-Wallpaper-Panel mit nativem Bar-/Overlay-Blur, automatischem GTK4/GTK3/Ghostty-Farb-Sync, Screenshot-/Bildschirmaufnahme-Overlay, Desktop-Icons und Hot Corners — ausgeliefert inklusive vorkonfiguriertem Default-Preset (`shell-config.json`).

---

## Highlights & Features

### 1. Homogene Taskleiste & Dock (`src/bar.rs`, `src/tracker.rs`)
- **4-Kanten-Positionierung:** Flexibel platzierbar an **Unten**, **Oben**, **Links** oder **Rechts** mit automatischem horizontalem bzw. vertikalem Layout.
- **Einheitliche Typografie & Skalierung:** Einheitliche `theme.fg_main`-Text- und Icon-Farbe über alle Bar-Widgets (abgestimmt auf die Uhr), konfigurierbare `Schriftgröße` (`font_scale`), `Schriftgewicht` (`Inter` 4.1 `300–700`), `Icon-Größe` (`icon_scale`), `Dock-Größe` (`dock_size`) sowie Innen- und Randabstand (`Padding H` / `Rand V`).
- **Aufgeräumte Leisten-Reihenfolge:**
  - **Links:** `[Apps]` (Icon-Pill) → nahtloser segmentierter `[Workspace-Switcher]` → `[Layout]` → feine Trennlinie → `[Dock-Icons]` (Angepinnt + Laufend + Minimiert als homogene Colloid-Icons).
  - **Mitte:** Native `[MPRIS2-Mediensteuerung]` (Player-Status sowie Zurück / Play-Pause / Weiter) neben der klickbaren deutschen `[Uhrzeit / Datum]` mit `Do Not Disturb`-Punktindikator.
  - **Rechts:** `[Wallpaper / Design]` → `[Capture / REC]` → `[Lüfter]` → `[Power-Profil]` → `[Helligkeit / Nachtlicht]` → `[Audio]` → `[Power]`.
- **Vollbild-Auto-Reveal:** Bei Vollbild-Fenstern erscheint am Bildschirmrand automatisch ein `2 px` schmaler `mango-bar-trigger` (spart Hot Corners aus) und hebt die Bar per Hover in `Layer::Overlay`.
- **Dock & Fenster-Tracking:** Links-Klick fokussiert, minimiert oder stellt genau das geklickte Fenster wieder her; **Mittelklick** startet eine neue Instanz. `MinimizePositionTracker` sichert dabei Position, Größe und Tiling-Slot (`exchange_stack_client`). Rechts-Klick öffnet das Dock-Kontextmenü (Anpinnen/Lösen, Neues Fenster, Minimieren/Schließen, Workspace-Isolation).

### 2. Design- & Wallpaper-Panel (`src/menu.rs`)
Das Design-Panel (`Super + W` oder Klick auf die Design-/Wallpaper-Pill) bietet drei strukturierte Tabs mit Live-Vorschau:
- **`Wallpaper`:** Vorschaubilder-Raster mit direktem Wechsel (`swaybg`) sowie Zufalls-Wallpaper-Auswahl (auch per Rechtsklick auf die Pill).
- **`Farben & Glas`:**
  - Native Rust-Farbextraktion direkt aus dem aktuellen Wallpaper (`src/theme.rs`, Modus `Aus Wallpaper` oder manueller Farbton & Sättigung).
  - Schieberegler für `Hintergrund`-Deckkraft, `Widget-Deckkraft`, stufenlosen HSL-`Widget-Ton` (`-100% .. +100%`), **`Fenster-Deckkraft`** (`0–100 %`, inkl. **`Sync Bar`**-Button für 1:1-Kopplung mit `Hintergrund`) und `Blur-Stärke` (`1–15 px`).
  - **`EFFEKTE & RAHMEN`:** Unabhängige Schalter für **`Bar-Blur`** (`blur_enabled`), **`Fenster`**-Blur (`window_blur_enabled`), **`Außen`**-Rahmen (`overlay_border`) und **`Innen`**-Rahmen (`inner_border`) samt optionaler benutzerdefinierter Rahmenfarbe.
- **`Layout & Schrift`:**
  - Leisten-Position (`Unten` / `Oben` / `Links` / `Rechts`), Schriftgröße, Schriftgewicht (`300–700`), Icon-Größe, Dock-Größe, `Padding H`, `Rand V` sowie eigene Schriftfarben für **`Schrift Normal`** (`fg_main`) und **`Schrift Grau`** (`fg_muted`) jeweils mit `Auto`, Presets und Regenbogen-Hue-Slider (inkl. GTK4/GTK3- & Ghostty-Sync).
  - **`FENSTERABSTÄNDE`:** Live-Regler für `Innenabstand` (`gappih` / `gappiv`) und `Außenabstand` (`gappoh` / `gappov`) von `0–24 px` mit direkter Aktualisierung von `config.conf` und `mmsg dispatch reload_config`.

### 3. Native Blur-Architektur & App-Integration (`src/theme.rs`, `src/render.rs`, `src/main.rs`)
- **Taskleiste (`mango-bar`):** Nativer, edge-clamped 3-Pass-Gaussian-Blur direkt auf dem Wallpaper-Ausschnitt (`0 %` GPU-Overhead, verhindert `libscenefx`-Bildschirmrand-Artefakte; `no_blur:1` auf `^mango-bar$`).
- **Popup-Overlays (`mango-menu`):** Dynamischer Echtzeit-Hintergrundblur über das Wayland-Protokoll `zwlr_screencopy_manager_v1` — pro geklicktem Monitor erfasst, über die volle Spaltenhöhe bis `760 px` für dynamisch wachsende Menüs (z. B. Audio/Kalender), mit `0,60×`-Gaussian-Blur, SDF-anti-aliasten `12 px`-Ecken (`clip_rounded_rect_aa`) und `no_blur:1` auf `^mango-menu$`.
- **Fenster-Glas & Farb-Sync:** Reine Hintergrund-Transparenz ohne globale Compositor-Fensteropazität (`focused_opacity=1.0`, `unfocused_opacity=1.0` — Text und Icons bleiben überall 100 % deckend), kombiniert mit MangoWMs dynamischem Live-Fenster-Blur (`blur=1`, `blur_optimized=0`) und dezenten Floating-Schatten. `src/theme.rs` synchronisiert automatisch Akzent-, Text- (`@wp_fg_main` / `@wp_fg_muted`) und Fenster-Deckkraftfarbe (`@wp_win_bg`) nach `~/.config/gtk-4.0/mango-wallpaper-colors.css` (für GTK4/GTK3) sowie `~/.config/ghostty/themes/Neutral Dark` (`background`, `foreground`) samt `background-opacity` in `config.ghostty` und Live-Reload per `SIGUSR2`.

### 4. Multi-Monitor Overlays, Kalender, Audio & Ergonomie (`src/menu.rs`, `src/main.rs`)
- **Wegklicken überall:** Vollflächige `mango-menu-backdrop`-Overlays auf **allen** Monitoren sowie Klicks auf leere Leistenflächen schließen offene Menüs und Capture-Overlays zuverlässig.
- **Einheitliche Cursor-Shapes & kein Cursor-Sprung:** Natives `ThemedPointer`-Cursor-Handling setzt kontextabhängig `Pointer`, `Default`, `Crosshair` (Capture) bzw. `Grabbing` (Drag-and-Drop); `warp_cursor=0` und `drag_warp_cursor=0` in `config.conf` verhindern unerwartete Zeigersprünge.
- **Maus-Ergonomie:** Fenster lassen sich zusätzlich zu `Super + Maus` direkt über die **Daumentaste (`btn_side`)** ohne `Super` verschieben.
- **Launcher (`Alt+Space` / `Super+Space`):** Fuzzy-App-Suche, Live-Taschenrechner (Ergebnis mit `Enter` in `wl-copy`), schnelle Dateisuche (`~/Schreibtisch`, `~/Dokumente`, `~/Downloads`) und Rechts-Klick-Pinning.
- **Kalender & Benachrichtigungen:** Monatskalender + Google-Kalender-`.ics`-1-Klick-Import aus der Zwischenablage (URLs werden lokal in der gitignorierten `~/.config/mango/calendar-urls.local.json` mit Rechten `0600` gespeichert) + `makoctl`-Benachrichtigungsverlauf + `Do Not Disturb`-Schalter.
- **Per-App Audio-Mixer:** Globale PipeWire-Ausgabe + individuelle App-Streams über `pw-dump` und `wpctl`.

### 5. Natives Nachtlicht (`src/gamma.rs`)
- Direkt über `zwlr_gamma_control_manager_v1` ohne externen Daemon (`wlsunset` nicht nötig).
- Farbtemperatur (`3000–6500 K`), Presets und Ein/Aus per Klick auf die Helligkeits-Pill; Einstellung wird in `~/.config/mango/shell-config.json` persistiert.

### 6. Screenshot- & Bildschirmaufnahme-Overlay (`src/capture.rs`)
- GNOME-inspiriertes `mango-capture`-Overlay (`Print`, `Super+Shift+S` oder Kamera-Pill) mit Auswahl für **Bereich**, **Monitor** oder **Fenster**:
  - **Foto:** direkt über `grim` + `wl-copy` in die Zwischenablage (und optional in `~/Bilder/Screenshots/`).
  - **Video:** Aufnahme über `wf-recorder` mit Live-`REC MM:SS`-Timer-Pill in der Leiste zum Stoppen.

### 7. Desktop-Icons & Drag-Ghost (`src/desktop.rs`)
- Native `Layer::Bottom`-Oberfläche (`mango-desktop`) über die volle Bildschirmhöhe (inkl. voller `12`-Reihen-Rasterfläche bis direkt zur Taskleiste) auf dem Hauptmonitor (`DP-3`) mit `inotify`-Live-Synchronisation auf `~/Schreibtisch` und `~/.local/share/Trash/files`.
- **Virtuelle System-Icons:** `Persönlicher Ordner` (`user-home`) und `Papierkorb` (`user-trash` / `user-trash-full` live je nach Füllstand, inkl. „Papierkorb leeren“ im Rechts-Klick-Menü) — geschützt vor versehentlichem Löschen.
- **Drag & Drop & Zwischenablage:** Dateien/Ordner lassen sich im Raster frei anordnen, direkt in **Ordner / Home** (`gio move`) oder den **Papierkorb** (`gio trash`) ziehen (mit farblichem Drop-Ziel-Feedback) sowie per **Kopieren / Ausschneiden / Einfügen** (`Ctrl+C/X/V/A` und Rechts-Klick-Menü über `x-special/gnome-copied-files`, voll kompatibel zu Nautilus) verwalten. Beim Öffnen einer Datei auf dem Desktop wird automatisch der aktive Workspace auf `DP-3` fokussiert.
- **120 FPS Drag & Drop:** Das gezogene Icon fährt auf einem klick-durchlässigen `94×104` `mango-drag-ghost`-Overlay mit leerer Input-`Region`; die Desktop-Oberfläche selbst nutzt `wl_surface::frame`-VSync-Pacing, einen persistenten Canvas und Zero-Pixel-Skip im SHM-Transfer.

### 8. Hot Corners & „Desktop anzeigen“ (`src/main.rs`)
- **4 äußere Hot Corners (`mango-hotcorner`, 4×4 px Overlay-Trigger):**
  - **Oben links / oben rechts:** Globale Workspace-Übersicht (`toggleworkspaceoverview,all`).
  - **Unten links / unten rechts:** **Desktop anzeigen** — wechselt **ausschließlich auf dem ausgelösten Monitor** sauber mit Mangos nativer horizontaler Tag-Animation auf einen leeren Workspace (`UiIcon::Desktop`-Monitor-Symbol im Workspace-Switcher) und beim erneuten Auslösen exakt auf die zuvor aktiven Workspaces zurück, ohne laufende Fenster anzufassen oder flackern zu lassen.

---

## Standard-Preset (`shell-config.json`)

Das mitgelieferte `shell-config.json` enthält die aktuellen Standardwerte für Bar, Typografie, Glas-Effekte und Fensterabstände (private Kalender-URLs werden getrennt und lokal in `calendar-urls.local.json` gespeichert und per `.gitignore` ausgeschlossen):
- **Bar & Layout:** `bar_edge: "bottom"`, `dock_size: 25`, `dock_workspace_isolated: true`, `widget_padding: 7` (`Padding H`), `widget_padding_v: 5` (`Rand V`), `window_gap_inner: 8`, `window_gap_outer: 8`.
- **Typografie & Icons:** `font_scale: 100`, `icon_scale: 100`, `font_weight: 500`, `fg_main_custom: true` (`#ffffff`), `fg_muted_custom: true` (`#bdbdbd`).
- **Farben & Glas:** `tonal_from_wallpaper: false`, `bar_tone: -100`, `bar_opacity: 60`, `widget_tone: 100`, `widget_opacity: 10`, `window_sync_bar: true`, `blur_enabled: true`, `window_blur_enabled: true`, `blur_strength: 15`, `overlay_border: false`, `inner_border: false`.

---

## Projektstruktur

```text
.
├── config.conf                  # MangoWM-Hauptkonfiguration (Keybinds, Layer-Rules, Blur, Gaps, Schatten)
├── install.sh                   # Distro-agnostisches Setup-Skript (Arch, Fedora, Debian/Ubuntu, openSUSE)
├── shell-config.json            # Persistiertes Default-Preset für Bar, Design-Panel, Blur & Abstände
├── theme.json                   # Aktuelle Wallpaper-abgeleitete Farbpalette
├── wallpapers/                  # 32 mitgelieferte 4K-Wallpaper (3840×2560, inkl. Lofi-, Grain- & Abstract-Motive)
├── webapps/
│   └── install-webapps.sh       # Optionaler Installer für rahmenlose GPU-WebApps (Brave Origin/Brave/Chromium)
├── dotfiles/                    # Komplettes GTK4/GTK3-, Ghostty- & Mako-Setup für 1:1-Wiederherstellung
│   ├── gtk-4.0/                 # gtk.css, mango-wallpaper-colors.css, settings.ini & colloid-grey-nord/
│   ├── gtk-3.0/                 # gtk.css & settings.ini
│   ├── themes/                  # Colloid-Grey-Dark-Nord GTK-Theme
│   ├── ghostty/                 # config.ghostty & themes/ (Neutral Dark / Neutral Light)
│   └── mako/                    # Benachrichtigungs-Daemon-Konfiguration (config)
├── scripts/
│   ├── mango-shell              # CLI / Daemon-Wrapper (daemon, restart, toggle, open, capture, show-desktop, close, quit)
│   ├── mango-bar                # Symlink/Wrapper -> mango-shell
│   ├── mango-menu               # Wrapper -> mango-shell
│   ├── restore-theme.sh         # Stellt GTK4/GTK3-Theme, Ghostty, Mako & gsettings 1:1 wieder her
│   ├── brightness.sh            # Hintergrundbeleuchtung (ddcutil / backlight)
│   ├── fan-status.sh            # Lüfter-/Temperaturprofil-Abfrage & Steuerung
│   ├── power-profile.sh         # powerprofilesctl-Wrapper
│   ├── idle.sh                  # Idle-/Standby-Steuerung
│   ├── wallpaper.sh             # Wallpaper-Verwaltung (swaybg + Theme-Sync)
│   └── wallpaper-theme.py       # Optionales Legacy-/Fallback-Skript (Theme-Extraktion nun nativ in theme.rs)
└── mango-shell-rs/
    ├── Cargo.toml
    ├── Cargo.lock
    └── src/
        ├── main.rs              # Wayland-Event-Loop, Layer-Shell, Backdrops, Cursor, Hot Corners, Show Desktop
        ├── bar.rs               # Homogene Taskleiste, Segmented Workspaces, MPRIS2, Dock & Status-Pills
        ├── menu.rs              # Popup-Menüs (Apps/Calc, Kalender/.ics, Design-Panel 3 Tabs, Audio, Display, Layout, Power)
        ├── desktop.rs           # Desktop-Icons (~/Schreibtisch + Home/Trash), inotify-Watcher, Drag-Ghost-Renderer
        ├── capture.rs           # Screenshot- & Video-Overlay (grim / wf-recorder)
        ├── gamma.rs             # Natives zwlr_gamma_control_v1 Nachtlicht
        ├── icons.rs             # Vektor-UI-Icons + Colloid-SVG/PNG-IconResolver
        ├── render.rs            # tiny-skia Canvas, SDF-AA-Clips, TextEngine (cosmic-text) & optimierter SHM-Transfer
        ├── system.rs            # MangoWM-IPC (mmsg), PipeWire, MPRIS2, Mako, Config-Sync & Mathe-Parser
        ├── tracker.rs           # MinimizePositionTracker mit Batch-Koordination
        └── theme.rs             # Native Wallpaper-Farbextraktion, Bar-/Screencopy-Blur & GTK4/GTK3/Ghostty-Sync
```

---

## Wichtige Tastenkürzel & Maussteuerung

| Kürzel / Eingabe | Aktion |
| --- | --- |
| `Super + Space` / `Alt + Space` | App-Launcher / Rechner / Dateisuche |
| `Super + Tab` | Workspace-Übersicht (auch obere äußere Hot Corners) |
| `Print` / `Super + Shift + S` | Screenshot- & Aufnahme-Overlay (`mango-capture`) |
| `Super + W` | Design- & Wallpaper-Panel (`Rechtsklick` auf Pill = Zufalls-Wallpaper) |
| `Super + Escape` | Power-Menü |
| `Super + H` / `Super + Shift + H` | Fenster minimieren / wiederherstellen |
| `Alt + Q` | Aktives Fenster schließen |
| `Daumentaste (btn_side)` / `Super + Maus` | Fenster frei verschieben |

---

## Installation (Arch, Fedora, Debian/Ubuntu, openSUSE)

Alle Skripte verwenden dynamisch `$HOME`, `xdg-user-dir` bzw. relative Pfade — es ist kein fester Benutzername oder Distributions-Pfad eingetragen. Das Repository enthält bereits alle **32 nativen 4K-Wallpaper** (`wallpapers/`), alle **GTK4/GTK3/Colloid/Ghostty/Mako-Dotfiles** (`dotfiles/`) sowie den gesamten **Rust-Quellcode**.

### Schnellstart (Empfohlen)

```bash
# Bestehende Konfiguration ggf. sichern
[ -d ~/.config/mango ] && mv ~/.config/mango ~/.config/mango.bak

git clone https://github.com/wilhelmpa/mango-shell.git ~/.config/mango
cd ~/.config/mango
chmod +x install.sh
./install.sh              # oder: ./install.sh --with-webapps
```

`install.sh` erkennt automatisch **Arch / CachyOS / EndeavourOS (`pacman`)**, **Fedora / Nobara (`dnf`)**, **Debian / Ubuntu (`apt`)** und **openSUSE (`zypper`)**, installiert alle benötigten Pakete, stellt GTK4/GTK3/Ghostty/Mako 1:1 wieder her, kopiert alle 32 mitgelieferten 4K-Wallpaper nach `$(xdg-user-dir PICTURES)/Wallpaper` und kompiliert `mango-shell-rs` (`--release`).

*Optionen für `./install.sh`:* `--with-webapps` (richtet zusätzlich GPU-optimierte, rahmenlose WebApps für YouTube, Gmail, Google Kalender, WhatsApp, Docs, Sheets & Slides über Brave Origin/Brave/Chromium ein), `--no-pkgs` (ohne Paketmanager-Aufruf), `--no-build` (ohne Rust-Build).

*(Hinweis für Arch Linux: Falls `mango` / MangoWM nicht im Basis-Repo liegt, vorab aus dem AUR installieren, z. B. `paru -S mangowm-git`.)*

### Manuelle Schritte / Hinweise

1. **GTK4/GTK3-Theme, Ghostty & Mako separat wiederherstellen:** `~/.config/mango/scripts/restore-theme.sh`
2. **Icons:** Optional das **Colloid**-Icon-Theme (`Colloid-Nord-Yaru-Blue` / `Colloid-Nord-*`) nach `~/.local/share/icons/` legen.
3. **Monitore prüfen:** In [`config.conf`](config.conf) die `monitor_rule`-Zeilen an die eigenen Anschlüsse anpassen (ermittelbar über `wlr-randr` oder `mmsg get all-monitors`); [`scripts/idle.sh`](scripts/idle.sh) erkennt Monitore automatisch dynamisch.
4. **Live neu laden:**
   ```bash
   mmsg dispatch reload_config
   ~/.config/mango/scripts/mango-shell restart
   ```
