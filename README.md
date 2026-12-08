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
├── shell-config.json            # Persistiertes Default-Preset für Bar, Design-Panel, Blur & Abstände
├── theme.json                   # Aktuelle Wallpaper-abgeleitete Farbpalette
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

## Installation

Alle Skripte und Konfigurationsdateien verwenden dynamisch `$HOME` bzw. skript-relative Pfade — es ist kein fester Benutzername eingetragen.

### 1. Abhängigkeiten installieren

**Build- & Laufzeit-Abhängigkeiten:**
- **Compositor & Basis:** `mango` (`MangoWM`, `mmsg`), Rust (`cargo`, `rustc`), `swaybg`, `mako` (`makoctl`), `swayidle`
- **Audio & Medien:** `wireplumber`, `pipewire` (`pw-dump`, `wpctl`), optional `playerctl` (MPRIS2-Steuerung)
- **Capture & Zwischenablage:** `grim`, `wl-clipboard` (`wl-copy`), optional `wf-recorder` (Bildschirmvideos)
- **System & Hardware:** `glib2` (`gio` für `.desktop`-Starts & Papierkorb), `ddcutil` (Monitorhelligkeit), `power-profiles-daemon` (`powerprofilesctl`), `lxqt-policykit` (oder ein Polkit-Agent)
- **Schrift & Icons:** **Inter** (v4.x empfohlen für variable Gewichte `300–700`) und das **Colloid**-Icon-Theme (z. B. `~/.local/share/icons/Colloid-Grey-Dark`)

**Beispiel für Fedora:**
```bash
sudo dnf install -y \
  cargo rust swaybg mako swayidle wireplumber pipewire \
  grim wl-clipboard wf-recorder glib2 ddcutil \
  power-profiles-daemon playerctl lxqt-policykit
```
*(Unter Arch/Debian/anderen Distros die entsprechenden Paketnamen inkl. `mangowm`/`mango` aus dem Paketmanager bzw. AUR/Quelltext installieren.)*

### 2. Repository nach `~/.config/mango` klonen

```bash
# Bestehende Mango-Konfiguration ggf. sichern
[ -d ~/.config/mango ] && mv ~/.config/mango ~/.config/mango.bak

git clone https://github.com/wilhelmpa/mango-shell.git ~/.config/mango
chmod +x ~/.config/mango/scripts/*
```

### 3. `mango-shell-rs` bauen

```bash
cd ~/.config/mango/mango-shell-rs
cargo build --release
```

### 4. GTK4/GTK3-Theme, Ghostty & Mako wiederherstellen

Mit dem beiliegenden Restore-Skript wird das komplette visuelle Setup (`GTK4` inkl. `colloid-grey-nord`, `GTK3`, `Colloid-Grey-Dark-Nord`, `Ghostty`, `Mako` sowie passende `gsettings`) 1:1 installiert:

```bash
~/.config/mango/scripts/restore-theme.sh
```

`mango-shell-rs` aktualisiert danach bei jedem Farb-, Blur-, Opacity- oder Rahmenwechsel automatisch:
- `~/.config/gtk-4.0/mango-wallpaper-colors.css` (`@wp_bg`, `@wp_win_bg`, `@wp_card_bg`, `@wp_dialog`, `@wp_fg_main`, `@wp_fg_muted` usw.)
- `~/.config/ghostty/themes/Neutral Dark` sowie `background-opacity` in `~/.config/ghostty/config.ghostty` (Live-Reload per `SIGUSR2`)

### 5. Monitore & Wallpaper anpassen

- **Monitore:** In [`config.conf`](config.conf) die `monitor_rule`-Zeilen (und ggf. die Output-Namen in [`scripts/idle.sh`](scripts/idle.sh)) an die eigenen Anschlüsse anpassen (ermittelbar über `wlr-randr` oder `mmsg -g -o`).
- **Wallpaper:** Eigene Hintergrundbilder in `~/Pictures/Wallpaper`, `~/Bilder/Wallpaper` oder `~/Wallpapers` ablegen (alternativ `MANGO_WALLPAPER_DIR` setzen).

### 6. Starten & Konfig neu laden

```bash
# MangoWM-Konfiguration neu laden (oder MangoWM neu starten)
mmsg dispatch reload_config

# Shell-Daemon starten bzw. neu starten
~/.config/mango/scripts/mango-shell restart
```
