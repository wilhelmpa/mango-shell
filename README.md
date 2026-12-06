# mango-shell

Eine schnelle, modulare Desktop-Shell in reinem **Rust** (`wayland-client` + `smithay-client-toolkit` + `tiny-skia` + `cosmic-text` + `resvg`) für **MangoWM** auf Wayland/Linux.

Ein einziger schlanker Daemon (`mango-shell-rs`, ~5,8 MB Release-Binary, 0 GTK/Qt-Abhängigkeiten) vereint Taskleiste, Dock, App-Launcher, Kalender & Benachrichtigungen, PipeWire-Audiomixer, natives Nachtlicht, Screenshot-/Bildschirmaufnahme-Overlay, Desktop-Icons und Hot Corners in einem konsistenten, Wallpaper-getönten Colloid-Nord-Design.

---

## Highlights & Features

### 1. Homogene Taskleiste & Dock (`src/bar.rs`, `src/tracker.rs`)
- **Aufgeräumte Leisten-Reihenfolge:**
  - **Links:** `[Apps]` (26×26 Icon-Pill) → nahtloser segmentierter `[Workspace-Switcher]` (`22×22`-Kacheln im `26 px`-Container) → `[Layout]` (`26×26`) → feine Trennlinie → `[Dock-Icons]` (Angepinnt + Laufend + Minimiert als homogene Colloid-Icons).
  - **Mitte:** Klickbare deutsche `[Uhrzeit / Datum]` mit `Do Not Disturb`-Punktindikator.
  - **Rechts:** `[Wallpaper]` → `[Capture / REC]` → `[Lüfter]` → `[Power-Profil]` → `[Helligkeit / Nachtlicht]` → `[Audio]` → `[Power]`.
- **Vollbild-Auto-Reveal:** Bei Vollbild-Fenstern erscheint am unteren Rand automatisch ein `2 px` schmaler `mango-bar-trigger` (spart die Hot Corners links/rechts um `6 px` aus) und hebt die Bar per Hover in `Layer::Overlay`.
- **Dock & Fenster-Tracking:** Links-Klick fokussiert, minimiert oder stellt genau das geklickte Fenster wieder her; `MinimizePositionTracker` sichert dabei Position, Größe und Tiling-Slot (`exchange_stack_client`). Rechts-Klick öffnet das Dock-Kontextmenü (Anpinnen/Lösen, Neues Fenster, Minimieren/Schließen, Workspace-Isolation).

### 2. Multi-Monitor Overlays & Ergonomie (`src/menu.rs`, `src/main.rs`)
- **Wegklicken überall:** Vollflächige `mango-menu-backdrop`-Overlays auf **allen** Monitoren sowie Klicks auf leere Leistenflächen schließen offene Menüs und Capture-Overlays zuverlässig.
- **Einheitliche Cursor-Shapes:** Natives `ThemedPointer`-Cursor-Handling setzt kontextabhängig `Pointer`, `Default`, `Crosshair` (Capture) bzw. `Grabbing` (Drag-and-Drop).
- **Kein Cursor-Sprung:** `warp_cursor=0` und `drag_warp_cursor=0` in `config.conf` sorgen dafür, dass der Mauszeiger niemals unerwartet zu Fenstern springt.
- **Launcher (`Alt+Space` / `Super+Space`):** Fuzzy-App-Suche, Live-Taschenrechner (Ergebnis mit `Enter` in `wl-copy`), schnelle Dateisuche (`~/Schreibtisch`, `~/Dokumente`, `~/Downloads`) und Rechts-Klick-Pinning.
- **Kalender & Benachrichtigungen:** Monatskalender + `makoctl`-Benachrichtigungsverlauf + `Do Not Disturb`-Schalter.
- **Per-App Audio-Mixer:** Globale PipeWire-Ausgabe + individuelle App-Streams über `pw-dump` und `wpctl`.

### 3. Natives Nachtlicht (`src/gamma.rs`)
- Direkt über `zwlr_gamma_control_manager_v1` ohne externen Daemon (`wlsunset` nicht nötig).
- Farbtemperatur (`3000–6500 K`), Presets und Ein/Aus per Klick auf die Helligkeits-Pill; Einstellung wird in `~/.config/mango/shell-config.json` persistiert.

### 4. Screenshot- & Bildschirmaufnahme-Overlay (`src/capture.rs`)
- GNOME-inspiriertes `mango-capture`-Overlay (`Print`, `Super+Shift+S` oder Kamera-Pill) mit Auswahl für **Bereich**, **Monitor** oder **Fenster**:
  - **Foto:** direkt über `grim` + `wl-copy` in die Zwischenablage (und optional in `~/Bilder/Screenshots/`).
  - **Video:** Aufnahme über `wf-recorder` mit Live-`REC MM:SS`-Timer-Pill in der Leiste zum Stoppen.

### 5. Desktop-Icons & Drag-Ghost (`src/desktop.rs`)
- Native `Layer::Bottom`-Oberfläche (`mango-desktop`) über die volle Bildschirmhöhe (inkl. voller `12`-Reihen-Rasterfläche bis direkt zur Taskleiste) auf dem Hauptmonitor (`DP-3`) mit `inotify`-Live-Synchronisation auf `~/Schreibtisch` und `~/.local/share/Trash/files`.
- **Virtuelle System-Icons:** `Persönlicher Ordner` (`user-home`) und `Papierkorb` (`user-trash` / `user-trash-full` live je nach Füllstand, inkl. „Papierkorb leeren“ im Rechts-Klick-Menü) — geschützt vor versehentlichem Löschen.
- **Drag & Drop & Zwischenablage:** Dateien/Ordner lassen sich im Raster frei anordnen, direkt in **Ordner / Home** (`gio move`) oder den **Papierkorb** (`gio trash`) ziehen (mit farblichem Drop-Ziel-Feedback) sowie per **Kopieren / Ausschneiden / Einfügen** (`Ctrl+C/X/V/A` und Rechts-Klick-Menü über `x-special/gnome-copied-files`, voll kompatibel zu Nautilus) verwalten. Beim Öffnen einer Datei auf dem Desktop wird automatisch der aktive Workspace auf `DP-3` fokussiert.
- **120 FPS Drag & Drop:** Das gezogene Icon fährt auf einem klick-durchlässigen `94×104` `mango-drag-ghost`-Overlay mit leerer Input-`Region`; die Desktop-Oberfläche selbst nutzt `wl_surface::frame`-VSync-Pacing, einen persistenten Canvas und Zero-Pixel-Skip im SHM-Transfer.

### 6. Hot Corners & „Desktop anzeigen“ (`src/main.rs`)
- **4 äußere Hot Corners (`mango-hotcorner`, 4×4 px Overlay-Trigger):**
  - **Oben links / oben rechts:** Globale Workspace-Übersicht (`toggleworkspaceoverview,all`).
  - **Unten links / unten rechts:** **Desktop anzeigen** — wechselt **ausschließlich auf dem ausgelösten Monitor** sauber mit Mangos nativer horizontaler Tag-Animation auf einen leeren Workspace (`UiIcon::Desktop`-Monitor-Symbol im Workspace-Switcher) und beim erneuten Auslösen exakt auf die zuvor aktiven Workspaces zurück, ohne laufende Fenster anzufassen oder flackern zu lassen.

---

## Projektstruktur

```text
.
├── config.conf                  # MangoWM-Hauptkonfiguration (Keybinds, Layer-Rules, Theme)
├── theme.json                   # Aktuelle Wallpaper-abgeleitete Farbpalette
├── scripts/
│   ├── mango-shell              # CLI / Daemon-Wrapper (daemon, restart, toggle, open, capture, show-desktop, close, quit)
│   ├── mango-bar                # Symlink/Wrapper -> mango-shell
│   ├── mango-menu               # Wrapper -> mango-shell
│   ├── brightness.sh            # Hintergrundbeleuchtung (ddcutil / backlight)
│   ├── fan-status.sh            # Lüfter-/Temperaturprofil-Abfrage & Steuerung
│   ├── power-profile.sh         # powerprofilesctl-Wrapper
│   ├── wallpaper.sh             # Wallpaper-Verwaltung (swaybg + Theme-Sync)
│   └── wallpaper-theme.py       # Dynamische Farbextraktion in theme.json
└── mango-shell-rs/
    ├── Cargo.toml
    ├── Cargo.lock
    └── src/
        ├── main.rs              # Wayland-Event-Loop, Layer-Shell, Backdrops, Cursor, Hot Corners, Show Desktop
        ├── bar.rs               # Homogene Taskleiste, Segmented Workspaces, Dock & Status-Pills
        ├── menu.rs              # Alle Popup-Menüs (Apps/Calc, Kalender, Audio, Display, Layout, Power, Kontextmenüs)
        ├── desktop.rs           # Desktop-Icons (~/Schreibtisch + Home/Trash), inotify-Watcher, Drag-Ghost-Renderer
        ├── capture.rs           # Screenshot- & Video-Overlay (grim / wf-recorder)
        ├── gamma.rs             # Natives zwlr_gamma_control_v1 Nachtlicht
        ├── icons.rs             # Vektor-UI-Icons + Colloid-SVG/PNG-IconResolver
        ├── render.rs            # tiny-skia Canvas, TextEngine (cosmic-text) & optimierter SHM-Transfer
        ├── system.rs            # MangoWM-IPC (mmsg), PipeWire, Mako, Config & Mathe-Parser
        ├── tracker.rs           # MinimizePositionTracker mit Batch-Koordination
        └── theme.rs             # Theme-Loader (theme.json)
```

---

## Wichtige Tastenkürzel

| Kürzel | Aktion |
| --- | --- |
| `Super + Space` / `Alt + Space` | App-Launcher / Rechner / Dateisuche |
| `Super + Tab` | Workspace-Übersicht (auch obere äußere Hot Corners) |
| `Print` / `Super + Shift + S` | Screenshot- & Aufnahme-Overlay (`mango-capture`) |
| `Super + W` | Wallpaper-Auswahl (`Super + Rechtsklick` auf Pill = Zufall) |
| `Super + Escape` | Power-Menü |
| `Super + H` / `Super + Shift + H` | Fenster minimieren / wiederherstellen |
| `Alt + Q` | Aktives Fenster schließen |

---

## Abhängigkeiten & Build

**Laufzeit:**
- `mango` (`MangoWM`, `mmsg`), `swaybg`, `mako` (`makoctl`)
- `wireplumber` / `pipewire` (`pw-dump`, `wpctl`)
- `grim`, `wl-clipboard` (`wl-copy`), optional `wf-recorder` (Bildschirmvideos)
- `glib2` (`gio` für `.desktop`-Starts & Papierkorb), `ddcutil` (Monitorhelligkeit), `power-profiles-daemon` (`powerprofilesctl`)
- **Colloid**-Icon-Theme (`~/.local/share/icons/Colloid-Grey-Dark` o. ä.)

**Kompilieren & Starten:**
```bash
cd ~/.config/mango/mango-shell-rs
cargo build --release

# Daemon neu starten
~/.config/mango/scripts/mango-shell restart
```
