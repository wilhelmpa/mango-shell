mod bar;
mod capture;
mod desktop;
mod gamma;
mod icons;
mod menu;
mod render;
mod session;
mod system;
mod theme;
mod tracker;
mod wp_anim;

use crate::bar::{
    collect_visible_tags, focus_monitor_tag, handle_bar_click, handle_bar_scroll,
    handle_bar_workspace_scroll, render_bar, BarSharedStatus, DockItem, DockState, HitRect,
    PillAction,
};
use crate::capture::{
    run_photo_capture, start_video_recording, stop_video_recording, CaptureEvent, CaptureKind,
    CaptureState,
};
use crate::desktop::{start_desktop_watcher, DesktopClickOutcome, DesktopState};
use crate::gamma::GammaManager;
use crate::menu::{
    BgMessage, MenuAnchor, MenuEventResult, MenuKind, MenuState, MENU_MARGIN_SIDE,
};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    apply_mango_geometry_config, apply_mango_window_style, bar_float_margin, bar_thickness,
    control_media, format_clock, get_all_clients, get_all_monitors, is_dnd_enabled, launch_app,
    load_desktop_apps, match_app_for_client, match_media_player_client, mmsg_dispatch,
    mmsg_dispatch_sync, read_all_media_statuses, read_audio_label, read_fan_state, run_capture,
    running_mango_supports_minimize_direction, save_shell_config, script_path,
    select_media_for_key, select_media_for_monitor, sync_mango_minimize_direction, BarEdge,
    BarStyle, ClientInfo, MediaStatus, MonitorState,
};
use chrono::Timelike;
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::{self, ZwlrVirtualPointerManagerV1},
    zwlr_virtual_pointer_v1::{self, ZwlrVirtualPointerV1},
};
use wayland_protocols::wp::single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::{
    self, WpSinglePixelBufferManagerV1,
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::{self, WpViewport},
    wp_viewporter::{self, WpViewporter},
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::{self, ZwlrScreencopyManagerV1},
};
use crate::theme::{load_effective_theme, load_effective_theme_with_sync, MenuBlurBackdrop, Theme};
use crate::tracker::MinimizePositionTracker;

use calloop::channel::{self, Sender as CalloopSender};
use calloop::generic::Generic;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, Interest, LoopSignal, Mode, PostAction};
use calloop_wayland_source::WaylandSource;
use serde::Deserialize;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle, WEnum};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers};
use smithay_client_toolkit::seat::pointer::{
    CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::raw::RawPool;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm,
};

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const BTN_LEFT: u32 = 272;
const BTN_RIGHT: u32 = 273;
const BTN_MIDDLE: u32 = 274;
const M_ARENA_MAX: i32 = -8;

extern "C" {
    fn mallopt(param: i32, val: i32) -> i32;
    fn malloc_trim(pad: usize) -> i32;
}

#[derive(Clone, Debug)]
enum AppEvent {
    SocketCmd(String),
}

#[derive(Deserialize)]
struct AllMonitorsStream {
    monitors: Vec<MonitorState>,
}

struct BarTriggerSurface {
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    configured: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HotCornerAction {
    WorkspaceOverview,
    ShowDesktop,
}

struct HotCornerSurface {
    connector: String,
    anchor: Anchor,
    action: HotCornerAction,
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    configured: bool,
}

struct BarSurface {
    output: wl_output::WlOutput,
    connector: String,
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    scale: i32,
    configured: bool,
    hits: Vec<HitRect>,
    dock_items: Vec<DockItem>,
    workspace_icons: std::collections::BTreeMap<i32, Vec<String>>,
    hover_idx: Option<usize>,
    dirty: bool,
    fullscreen_active: bool,
    fullscreen_revealed: bool,
    auto_hide_revealed: bool,
    reveal_hide_at: Option<Instant>,
    trigger: Option<BarTriggerSurface>,
    frame_pending: bool,
    frame_sent_at: Option<Instant>,
}

struct MenuOverlay {
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    scale: i32,
    configured: bool,
    dirty: bool,
    frame_pending: bool,
    frame_sent_at: Option<Instant>,
}

struct BackdropOverlay {
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    configured: bool,
}

struct CaptureOverlay {
    layer: LayerSurface,
    pool: SlotPool,
    state: CaptureState,
    configured: bool,
    dirty: bool,
    frame_pending: bool,
    frame_sent_at: Option<Instant>,
}

struct DesktopOverlay {
    output: wl_output::WlOutput,
    connector: String,
    layer: LayerSurface,
    pool: SlotPool,
    scale: i32,
    configured: bool,
    dirty: bool,
    state: DesktopState,
    cached_canvas: Option<Canvas>,
    frame_pending: bool,
    frame_sent_at: Option<Instant>,
}

struct DesktopDragGhost {
    entry_idx: usize,
    layer: LayerSurface,
    pool: SlotPool,
    scale: i32,
    configured: bool,
    drawn: bool,
    x: i32,
    y: i32,
}

struct RecordingProc {
    child: Child,
    started: Instant,
    path: String,
}

struct ScreencopyBufData;
struct SinglePixelBufData;

struct DockDragState {
    bar_sid: u32,
    connector: String,
    item: DockItem,
    start_pos: (f32, f32),
    cur_idx: usize,
    dragging: bool,
    reordered: bool,
}

struct WorkspaceDragState {
    bar_sid: u32,
    connector: String,
    tag: i32,
    start_pos: (f32, f32),
    preview_order: Vec<i32>,
    dragging: bool,
    reordered: bool,
}

use crate::wp_anim::{render_anim_region, AnimRegionSpec};

struct WallpaperAnimOverlay {
    output: wl_output::WlOutput,
    connector: String,
    spec: AnimRegionSpec,
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    pool: SlotPool,
    pixmap: Option<tiny_skia::Pixmap>,
    left: i32,
    top: i32,
    log_w: u32,
    log_h: u32,
    buf_w: u32,
    buf_h: u32,
    buf_scale: u32,
    configured: bool,
    has_committed: bool,
    prev_nonempty_tiles: Vec<bool>,
    prev2_nonempty_tiles: Vec<bool>,
    frame_pending: bool,
    frame_sent_at: Option<Instant>,
}

struct WallpaperDimOverlay {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    viewport: WpViewport,
    width: u32,
    height: u32,
    configured: bool,
    last_dim: Option<u8>,
    buf: Option<wl_buffer::WlBuffer>,
}

struct PendingMenuCapture {
    gen_id: u64,
    kind: MenuKind,
    saved_desktop_pos: Option<(i32, i32)>,
    target_output: wl_output::WlOutput,
    w: u32,
    h: u32,
    cap_w: u32,
    cap_h: u32,
    scale: i32,
    frame: ZwlrScreencopyFrameV1,
    buf_format: Option<wl_shm::Format>,
    buf_w: u32,
    buf_h: u32,
    buf_stride: u32,
    y_invert: bool,
    raw_pool: Option<RawPool>,
    wl_buf: Option<wl_buffer::WlBuffer>,
    copied: bool,
}

enum PointerTarget {
    Bar(u32), // wl_surface protocol id
    BarTrigger(String),
    HotCorner,
    Desktop,
    Capture,
    Menu,
    Backdrop,
}

struct AppState {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor_state: CompositorState,
    shm_state: Shm,
    layer_shell: LayerShell,

    qh: QueueHandle<Self>,
    loop_signal: LoopSignal,
    stop: Arc<AtomicBool>,

    theme: Theme,
    text: TextEngine,
    status: BarSharedStatus,
    media_players: Vec<MediaStatus>,
    last_media_per_monitor: HashMap<String, String>,
    monitors_data: HashMap<String, MonitorState>,
    clients: Vec<ClientInfo>,
    bars: Vec<BarSurface>,
    dock_drag: Option<DockDragState>,
    ws_drag: Option<WorkspaceDragState>,
    dock_unpinned_order: Vec<i64>,
    wallpaper_anims: Vec<WallpaperAnimOverlay>,
    anim_bgra_cache: Vec<(crate::wp_anim::AnimRegionKind, u32, u32, Vec<u8>, Vec<bool>)>,
    anim_tick_counter: u64,
    anim_start: Instant,
    anim_pause_until: Instant,
    wallpaper_dims: Vec<WallpaperDimOverlay>,
    hot_corners: Vec<HotCornerSurface>,
    last_hot_corner: Instant,
    show_desktop_tags: HashMap<String, (Vec<i32>, i32, bool, Instant)>,
    show_desktop_minimized: HashMap<String, Vec<i64>>,
    seen_brave_ids: HashSet<i64>,
    gamma: GammaManager,

    desktop: Option<DesktopOverlay>,
    drag_ghost: Option<DesktopDragGhost>,
    desktop_menu_pos: Option<(i32, i32)>,
    capture_overlay: Option<CaptureOverlay>,
    recording: Option<RecordingProc>,

    menu: MenuState,
    menu_overlay: Option<MenuOverlay>,
    backdrop_overlays: Vec<BackdropOverlay>,

    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<ThemedPointer>,
    current_cursor: CursorIcon,
    pointer_target: Option<PointerTarget>,
    pointer_pos: (f32, f32),
    ws_scroll_accum: f64,
    last_ws_scroll: Instant,

    bg_tx: CalloopSender<BgMessage>,
    inflight_status: Arc<Mutex<HashSet<String>>>,
    pending_trim: bool,
    #[allow(dead_code)]
    vpointer_mgr: Option<ZwlrVirtualPointerManagerV1>,
    vpointer: Option<ZwlrVirtualPointerV1>,
    screencopy_mgr: Option<ZwlrScreencopyManagerV1>,
    viewporter: Option<WpViewporter>,
    single_pixel_mgr: Option<WpSinglePixelBufferManagerV1>,
    pending_menu_capture: Option<PendingMenuCapture>,
    capture_gen: u64,
    cal_notified_date: chrono::NaiveDate,
    cal_notified_keys: HashSet<String>,
    last_gmail_title_unread: Option<u32>,
}

impl AppState {
    fn sock_path() -> PathBuf {
        let rt = std::env::var("XDG_RUNTIME_DIR")
            .unwrap_or_else(|_| "/run/user/1000".to_string());
        PathBuf::from(rt).join("mango-shell.sock")
    }

    fn focused_scale(&self) -> i32 {
        let active_name = self
            .monitors_data
            .values()
            .find(|m| m.active)
            .map(|m| m.name.as_str());
        if let Some(an) = active_name {
            if let Some(b) = self.bars.iter().find(|b| b.connector == an) {
                return b.scale.max(1);
            }
        }
        self.bars.first().map(|b| b.scale.max(1)).unwrap_or(2)
    }

    fn evaluate_calendar_alerts(&mut self) {
        let now = chrono::Local::now();
        let today = now.date_naive();
        if today != self.cal_notified_date {
            self.cal_notified_date = today;
            self.cal_notified_keys.clear();
        }
        let now_mins = (now.hour() * 60 + now.minute()) as i32;
        let (alerts, soon) = crate::system::collect_due_calendar_alerts(
            &self.menu.cal_events,
            today,
            now_mins,
            &self.cal_notified_keys,
        );
        if !alerts.is_empty() {
            for al in &alerts {
                crate::system::send_desktop_notification(
                    "Google Calendar",
                    "google-calendar-webapp",
                    &al.title,
                    &al.body,
                );
                self.cal_notified_keys.insert(al.key.clone());
            }
            crate::system::save_cal_notified_keys(today, &self.cal_notified_keys);
            let tx = self.bg_tx.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(250));
                let _ = tx.send(BgMessage::NotifSummary(
                    is_dnd_enabled(),
                    crate::system::list_mako_history().len(),
                ));
            });
        }
        if self.status.has_calendar_soon != soon {
            self.status.has_calendar_soon = soon;
            self.mark_all_bars_dirty();
            self.redraw_dirty_bars();
        }
    }

    fn request_status_refresh(&self, target: &str) {
        let list: &[&str] = if target == "all" {
            &["fan", "powerprofile", "brightness", "audio", "network", "media"]
        } else {
            &[target]
        };
        for &t in list {
            if !matches!(t, "fan" | "powerprofile" | "brightness" | "audio" | "network" | "media") {
                continue;
            }
            {
                let Ok(mut set) = self.inflight_status.lock() else {
                    continue;
                };
                if !set.insert(t.to_string()) {
                    continue;
                }
            }
            let key = t.to_string();
            let tx = self.bg_tx.clone();
            let inflight = Arc::clone(&self.inflight_status);
            thread::spawn(move || {
                if key == "media" {
                    let ms = read_all_media_statuses();
                    if let Ok(mut set) = inflight.lock() {
                        set.remove(&key);
                    }
                    let _ = tx.send(BgMessage::MediaPlayers(ms));
                    return;
                }
                if key == "network" {
                    let net = crate::system::read_bar_network_status();
                    if let Ok(mut set) = inflight.lock() {
                        set.remove(&key);
                    }
                    let _ = tx.send(BgMessage::NetworkBarStatus(net));
                    return;
                }
                let val = match key.as_str() {
                    "fan" => run_capture(&script_path("fan-status.sh"), &[]),
                    "powerprofile" => run_capture(&script_path("power-profile.sh"), &["status"]),
                    "brightness" => run_capture(&script_path("brightness.sh"), &["get"]),
                    "audio" => Some(read_audio_label()),
                    _ => None,
                };
                if let Ok(mut set) = inflight.lock() {
                    set.remove(&key);
                }
                if let Some(v) = val {
                    if !v.is_empty() {
                        let _ = tx.send(BgMessage::BarStatus(key, v));
                    }
                }
            });
        }
    }

    fn media_for_monitor(&self, connector: &str) -> Option<MediaStatus> {
        select_media_for_monitor(
            &self.media_players,
            &self.clients,
            connector,
            self.last_media_per_monitor.get(connector).map(|s| s.as_str()),
        )
        .cloned()
    }

    fn trigger_media_action(&mut self, action: &str, connector: Option<&str>) {
        let preferred = if let Some(conn) = connector {
            let picked = self.media_for_monitor(conn);
            if let Some(ref m) = picked {
                self.last_media_per_monitor
                    .insert(conn.to_string(), m.bus_name.clone());
            }
            picked
        } else {
            let focused_conn = self
                .monitors_data
                .values()
                .find(|m| m.active)
                .map(|m| m.name.as_str());
            select_media_for_key(
                &self.media_players,
                &self.clients,
                focused_conn,
                &self.last_media_per_monitor,
            )
            .cloned()
        }
        .map(|m| m.bus_name);

        let act = action.to_string();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            control_media(preferred.as_deref(), &act);
            thread::sleep(Duration::from_millis(120));
            let _ = tx.send(BgMessage::MediaPlayers(read_all_media_statuses()));
            thread::sleep(Duration::from_millis(400));
            let _ = tx.send(BgMessage::MediaPlayers(read_all_media_statuses()));
        });
    }

    fn build_dock_items(&self, connector: &str) -> Vec<DockItem> {
        let mon_opt = self.monitors_data.get(connector);
        let active_tag = mon_opt.and_then(|m| m.tags.iter().find(|t| t.is_active).map(|t| t.index));
        let isolated = self.menu.shell_config.dock_workspace_isolated;

        let filtered_clients: Vec<&ClientInfo> = self
            .clients
            .iter()
            .filter(|c| {
                if c.monitor != connector {
                    return false;
                }
                if c.is_minimized {
                    return true;
                }
                if !isolated {
                    return true;
                }
                active_tag.map_or(true, |at| c.tags.is_empty() || c.tags.contains(&at))
            })
            .collect();

        let mut used_cids: HashSet<i64> = HashSet::new();
        let mut items: Vec<DockItem> = Vec::new();

        for pinned_id in self.menu.shell_config.pinned_for_monitor(connector) {
            let app_opt = self
                .menu
                .apps_cache
                .iter()
                .find(|a| a.desktop_id.eq_ignore_ascii_case(pinned_id));

            let mut matched_any = false;
            for c in &filtered_clients {
                if used_cids.contains(&c.id) {
                    continue;
                }
                let matches = if let Some(app) = app_opt {
                    let tail = c.appid.rsplit('.').next().unwrap_or(&c.appid);
                    (!app.wm_class_low.is_empty() && app.wm_class_low == c.appid.to_lowercase())
                        || app.desktop_id.eq_ignore_ascii_case(&c.appid)
                        || app.desktop_id.rsplit('.').next().unwrap_or("").eq_ignore_ascii_case(tail)
                } else {
                    c.appid.eq_ignore_ascii_case(pinned_id)
                };
                if matches {
                    used_cids.insert(c.id);
                    matched_any = true;
                    let state = if c.is_minimized {
                        DockState::Minimized
                    } else if c.is_focused {
                        DockState::Focused
                    } else {
                        DockState::Running
                    };
                    items.push(DockItem {
                        client_id: Some(c.id),
                        desktop_id: Some(pinned_id.clone()),
                        icon_name: app_opt
                            .map(|a| a.icon_name.clone())
                            .unwrap_or_else(|| c.appid.clone()),
                        state,
                        is_pinned: true,
                        tag: c.tags.first().copied(),
                    });
                }
            }

            if !matched_any {
                if let Some(app) = app_opt {
                    items.push(DockItem {
                        client_id: None,
                        desktop_id: Some(app.desktop_id.clone()),
                        icon_name: app.icon_name.clone(),
                        state: DockState::Pinned,
                        is_pinned: true,
                        tag: None,
                    });
                }
            }
        }

        let mut unpinned: Vec<&ClientInfo> = filtered_clients
            .into_iter()
            .filter(|c| !used_cids.contains(&c.id))
            .collect();
        unpinned.sort_by_key(|c| {
            self.dock_unpinned_order
                .iter()
                .position(|&id| id == c.id)
                .unwrap_or(usize::MAX)
        });

        for c in unpinned {
            let app_opt = match_app_for_client(&self.menu.apps_cache, &c.appid);
            let did = app_opt.map(|a| a.desktop_id.clone());
            let is_pinned = did
                .as_deref()
                .map(|d| self.menu.shell_config.is_pinned_on_monitor(connector, d))
                .unwrap_or(false);
            let state = if c.is_minimized {
                DockState::Minimized
            } else if c.is_focused {
                DockState::Focused
            } else {
                DockState::Running
            };
            items.push(DockItem {
                client_id: Some(c.id),
                desktop_id: did,
                icon_name: app_opt
                    .map(|a| a.icon_name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| c.appid.clone()),
                state,
                is_pinned,
                tag: c.tags.first().copied(),
            });
        }

        items
    }

    fn build_workspace_icons(&self, connector: &str) -> std::collections::BTreeMap<i32, Vec<String>> {
        let mut sorted: Vec<&ClientInfo> = self
            .clients
            .iter()
            .filter(|c| c.monitor == connector)
            .collect();
        sorted.sort_by_key(|c| {
            let prio = if c.is_focused {
                0u8
            } else if !c.is_minimized {
                1u8
            } else {
                2u8
            };
            let order_pos = self
                .dock_unpinned_order
                .iter()
                .position(|&id| id == c.id)
                .unwrap_or(usize::MAX);
            (prio, order_pos, c.id)
        });
        let mut map: std::collections::BTreeMap<i32, Vec<String>> = std::collections::BTreeMap::new();
        for c in sorted {
            let icon_name = match_app_for_client(&self.menu.apps_cache, &c.appid)
                .map(|a| a.icon_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| c.appid.clone());
            if icon_name.is_empty() {
                continue;
            }
            for &tag in &c.tags {
                let entry = map.entry(tag).or_default();
                if entry.len() < 3 && !entry.iter().any(|x| x.eq_ignore_ascii_case(&icon_name)) {
                    entry.push(icon_name.clone());
                }
            }
        }
        map
    }

    fn rebuild_all_docks(&mut self) {
        self.dock_unpinned_order
            .retain(|id| self.clients.iter().any(|c| c.id == *id));
        let items_per_bar: Vec<(Vec<DockItem>, std::collections::BTreeMap<i32, Vec<String>>)> = self
            .bars
            .iter()
            .map(|b| (self.build_dock_items(&b.connector), self.build_workspace_icons(&b.connector)))
            .collect();
        for (bar, (items, ws_icons)) in self.bars.iter_mut().zip(items_per_bar) {
            if bar.dock_items != items || bar.workspace_icons != ws_icons {
                bar.dock_items = items;
                bar.workspace_icons = ws_icons;
                bar.dirty = true;
            }
        }
    }

    fn sync_fullscreen_triggers(&mut self) {
        let edge = self.menu.shell_config.bar_edge;
        let auto_hide = self.menu.shell_config.bar_auto_hide;
        for i in 0..self.bars.len() {
            let conn = self.bars[i].connector.clone();
            let active_tag = self
                .monitors_data
                .get(&conn)
                .and_then(|m| m.tags.iter().find(|t| t.is_active).map(|t| t.index));
            let has_fs = self.clients.iter().any(|c| {
                c.monitor == conn
                    && c.is_fullscreen
                    && !c.is_minimized
                    && active_tag.map_or(true, |at| c.tags.is_empty() || c.tags.contains(&at))
            });
            self.bars[i].fullscreen_active = has_fs;
            if !has_fs && self.bars[i].fullscreen_revealed {
                self.bars[i].fullscreen_revealed = false;
                if !self.bars[i].auto_hide_revealed {
                    self.bars[i].layer.set_layer(Layer::Top);
                    self.bars[i].layer.commit();
                }
            }
            let want_trigger = has_fs || auto_hide;
            if want_trigger {
                if self.bars[i].trigger.is_none() {
                    if let Ok(tpool) = SlotPool::new(3840 * 4 * 4, &self.shm_state) {
                        let tsurf = self.compositor_state.create_surface(&self.qh);
                        let tlayer = self.layer_shell.create_layer_surface(
                            &self.qh,
                            tsurf,
                            Layer::Overlay,
                            Some("mango-bar-trigger"),
                            Some(&self.bars[i].output),
                        );
                        let (anc, m_top, m_right, m_bot, m_left, tw, th) = match edge {
                            BarEdge::Bottom => (Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT, 0, 12, 0, 12, 0u32, 2u32),
                            BarEdge::Top => (Anchor::TOP | Anchor::LEFT | Anchor::RIGHT, 0, 12, 0, 12, 0, 2),
                            BarEdge::Left => (Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM, 12, 0, 12, 0, 2, 0),
                            BarEdge::Right => (Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM, 12, 0, 12, 0, 2, 0),
                        };
                        tlayer.set_anchor(anc);
                        tlayer.set_margin(m_top, m_right, m_bot, m_left);
                        tlayer.set_size(tw, th);
                        tlayer.set_exclusive_zone(-1);
                        tlayer.set_keyboard_interactivity(KeyboardInteractivity::None);
                        tlayer.commit();
                        self.bars[i].trigger = Some(BarTriggerSurface {
                            layer: tlayer,
                            pool: tpool,
                            width: tw,
                            height: th,
                            configured: false,
                        });
                    }
                }
            } else {
                self.bars[i].trigger = None;
                self.bars[i].reveal_hide_at = None;
                if self.bars[i].fullscreen_revealed || self.bars[i].auto_hide_revealed {
                    self.bars[i].fullscreen_revealed = false;
                    self.bars[i].auto_hide_revealed = false;
                    self.bars[i].layer.set_layer(Layer::Top);
                    self.bars[i].layer.commit();
                    self.bars[i].dirty = true;
                }
            }
        }
    }

    fn apply_bar_surface_config(
        layer: &LayerSurface,
        edge: BarEdge,
        thick: u32,
        style: BarStyle,
        gap_outer: u8,
        goth_corners: bool,
        border_radius: u8,
        auto_hide: bool,
    ) {
        let m = bar_float_margin(style, gap_outer);
        let ear_r = if goth_corners && style == BarStyle::Full {
            border_radius.min(24) as u32
        } else {
            0
        };
        let surf_thick = thick + ear_r;
        match edge {
            BarEdge::Bottom => {
                layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                layer.set_size(0, surf_thick);
                layer.set_margin(0, m, m, m);
            }
            BarEdge::Top => {
                layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
                layer.set_size(0, surf_thick);
                layer.set_margin(m, m, 0, m);
            }
            BarEdge::Left => {
                layer.set_anchor(Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM);
                layer.set_size(surf_thick, 0);
                layer.set_margin(m, 0, m, m);
            }
            BarEdge::Right => {
                layer.set_anchor(Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM);
                layer.set_size(surf_thick, 0);
                layer.set_margin(m, m, m, 0);
            }
        }
        layer.set_exclusive_zone(if auto_hide { 0 } else { thick as i32 });
        layer.commit();
    }

    fn menu_layer_anchor_margin(
        edge: BarEdge,
        thick: u32,
        style: BarStyle,
        gap_outer: u8,
        m_anchor: MenuAnchor,
    ) -> (Anchor, i32, i32, i32, i32) {
        let m = bar_float_margin(style, gap_outer);
        let gap_m = (thick as i32) + m + 8;
        let side_m = MENU_MARGIN_SIDE.max(m);
        match (edge, m_anchor) {
            (BarEdge::Bottom, MenuAnchor::Left) => (Anchor::BOTTOM | Anchor::LEFT, 0, 0, gap_m, side_m),
            (BarEdge::Bottom, MenuAnchor::Center) => (Anchor::BOTTOM, 0, 0, gap_m, 0),
            (BarEdge::Bottom, MenuAnchor::Right) => (Anchor::BOTTOM | Anchor::RIGHT, 0, side_m, gap_m, 0),
            (BarEdge::Top, MenuAnchor::Left) => (Anchor::TOP | Anchor::LEFT, gap_m, 0, 0, side_m),
            (BarEdge::Top, MenuAnchor::Center) => (Anchor::TOP, gap_m, 0, 0, 0),
            (BarEdge::Top, MenuAnchor::Right) => (Anchor::TOP | Anchor::RIGHT, gap_m, side_m, 0, 0),
            (BarEdge::Left, MenuAnchor::Left) => (Anchor::TOP | Anchor::LEFT, side_m, 0, 0, gap_m),
            (BarEdge::Left, MenuAnchor::Center) => (Anchor::LEFT, 0, 0, 0, gap_m),
            (BarEdge::Left, MenuAnchor::Right) => (Anchor::BOTTOM | Anchor::LEFT, 0, 0, side_m, gap_m),
            (BarEdge::Right, MenuAnchor::Left) => (Anchor::TOP | Anchor::RIGHT, side_m, gap_m, 0, 0),
            (BarEdge::Right, MenuAnchor::Center) => (Anchor::RIGHT, 0, gap_m, 0, 0),
            (BarEdge::Right, MenuAnchor::Right) => (Anchor::BOTTOM | Anchor::RIGHT, 0, gap_m, side_m, 0),
        }
    }

    fn backdrop_margins(edge: BarEdge, thick: u32, style: BarStyle, gap_outer: u8) -> (i32, i32, i32, i32) {
        let t = (thick as i32) + bar_float_margin(style, gap_outer);
        match edge {
            BarEdge::Bottom => (0, 0, t, 0),
            BarEdge::Top => (t, 0, 0, 0),
            BarEdge::Left => (0, 0, 0, t),
            BarEdge::Right => (0, t, 0, 0),
        }
    }

    fn reconfigure_all_bars(&mut self) {
        let edge = self.menu.shell_config.bar_edge;
        let style = self.menu.shell_config.bar_style;
        let gap_outer = self.menu.shell_config.window_gap_outer;
        let goth_corners = self.menu.shell_config.goth_corners;
        let border_radius = self.menu.shell_config.border_radius;
        let auto_hide = self.menu.shell_config.bar_auto_hide;
        let thick = bar_thickness(
            edge,
            self.menu.shell_config.dock_size,
            self.menu.shell_config.widget_padding_v,
        );
        for bar in &mut self.bars {
            Self::apply_bar_surface_config(
                &bar.layer,
                edge,
                thick,
                style,
                gap_outer,
                goth_corners,
                border_radius,
                auto_hide,
            );
            bar.trigger = None;
            bar.fullscreen_active = false;
            bar.auto_hide_revealed = auto_hide && self.menu.kind.is_some();
            if !auto_hide && !bar.fullscreen_revealed {
                bar.layer.set_layer(Layer::Top);
                bar.layer.commit();
            }
            bar.dirty = true;
        }
        self.sync_fullscreen_triggers();
        let desk_res = if auto_hide {
            0
        } else {
            thick + (bar_float_margin(style, gap_outer) as u32)
        };
        if let Some(ref mut d) = self.desktop {
            d.state.set_bar_layout(edge, desk_res);
            d.dirty = true;
        }
        self.request_desktop_redraw();

        let (bt, br, bb, bl) = Self::backdrop_margins(edge, thick, style, gap_outer);
        for bo in &self.backdrop_overlays {
            bo.layer.set_margin(bt, br, bb, bl);
            bo.layer.commit();
        }
        if let (Some(kind), Some(ref mo)) = (self.menu.kind, self.menu_overlay.as_ref()) {
            if kind != MenuKind::DesktopContext {
                let (anc, mt, mr, mb, ml) =
                    Self::menu_layer_anchor_margin(edge, thick, style, gap_outer, kind.anchor());
                mo.layer.set_anchor(anc);
                mo.layer.set_margin(mt, mr, mb, ml);
                mo.layer.commit();
            }
        }
        self.redraw_dirty_bars();
        thread::spawn(move || sync_mango_minimize_direction(edge));
    }

    fn redraw_trigger(tr: &mut BarTriggerSurface) {
        if !tr.configured || tr.width == 0 || tr.height == 0 {
            return;
        }
        let pw = tr.width as i32;
        let ph = tr.height as i32;
        let Ok((buf, data)) = tr.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        for px in data.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 1;
        }
        let surf = tr.layer.wl_surface();
        surf.set_buffer_scale(1);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.commit();
    }

    fn redraw_hot_corner(hc: &mut HotCornerSurface) {
        if !hc.configured || hc.width == 0 || hc.height == 0 {
            return;
        }
        let pw = hc.width as i32;
        let ph = hc.height as i32;
        let Ok((buf, data)) = hc.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        for px in data.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 1;
        }
        let surf = hc.layer.wl_surface();
        surf.set_buffer_scale(1);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.commit();
    }

    fn sync_hot_corners(&mut self) {
        if self.bars.is_empty() {
            self.hot_corners.clear();
            return;
        }
        let mut left_idx = 0usize;
        let mut right_idx = 0usize;
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        for (idx, b) in self.bars.iter().enumerate() {
            let x = self
                .monitors_data
                .get(&b.connector)
                .map(|m| m.x)
                .unwrap_or(idx as i32 * 10000);
            if x < min_x {
                min_x = x;
                left_idx = idx;
            }
            if x > max_x {
                max_x = x;
                right_idx = idx;
            }
        }
        let desired = [
            (
                left_idx,
                self.bars[left_idx].connector.clone(),
                Anchor::TOP | Anchor::LEFT,
                HotCornerAction::WorkspaceOverview,
            ),
            (
                left_idx,
                self.bars[left_idx].connector.clone(),
                Anchor::BOTTOM | Anchor::LEFT,
                HotCornerAction::ShowDesktop,
            ),
            (
                right_idx,
                self.bars[right_idx].connector.clone(),
                Anchor::TOP | Anchor::RIGHT,
                HotCornerAction::WorkspaceOverview,
            ),
            (
                right_idx,
                self.bars[right_idx].connector.clone(),
                Anchor::BOTTOM | Anchor::RIGHT,
                HotCornerAction::ShowDesktop,
            ),
        ];
        if self.hot_corners.len() == desired.len()
            && self
                .hot_corners
                .iter()
                .zip(desired.iter())
                .all(|(hc, (_, conn, anc, act))| {
                    hc.connector == *conn && hc.anchor == *anc && hc.action == *act
                })
        {
            return;
        }

        self.hot_corners.clear();
        for (bar_idx, conn, anchor, action) in desired {
            let Ok(pool) = SlotPool::new(16 * 16 * 4, &self.shm_state) else {
                continue;
            };
            let surf = self.compositor_state.create_surface(&self.qh);
            let layer = self.layer_shell.create_layer_surface(
                &self.qh,
                surf,
                Layer::Overlay,
                Some("mango-hotcorner"),
                Some(&self.bars[bar_idx].output),
            );
            layer.set_anchor(anchor);
            layer.set_margin(0, 0, 0, 0);
            layer.set_size(4, 4);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.commit();
            self.hot_corners.push(HotCornerSurface {
                connector: conn,
                anchor,
                action,
                layer,
                pool,
                width: 4,
                height: 4,
                configured: false,
            });
        }
    }

    fn trigger_hot_corner(&mut self, connector: &str, action: HotCornerAction) {
        if self.menu.kind.is_some() {
            self.close_menu();
        }
        match action {
            HotCornerAction::WorkspaceOverview => {
                mmsg_dispatch(&["toggleworkspaceoverview,all"]);
            }
            HotCornerAction::ShowDesktop => {
                self.toggle_show_desktop(connector);
            }
        }
    }

    fn warp_cursor_to(&self, x: f64, y: f64) {
        let Some(ref vp) = self.vpointer else {
            return;
        };
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for m in self.monitors_data.values() {
            if m.width > 0 && m.height > 0 {
                min_x = min_x.min(m.x);
                min_y = min_y.min(m.y);
                max_x = max_x.max(m.x + m.width);
                max_y = max_y.max(m.y + m.height);
            }
        }
        if min_x == i32::MAX {
            min_x = 0;
            min_y = 0;
            max_x = 3840;
            max_y = 1280;
        }
        let x_ext = (max_x - min_x).max(1) as u32;
        let y_ext = (max_y - min_y).max(1) as u32;
        let rx = (x - min_x as f64).round().clamp(0.0, (x_ext - 1) as f64) as u32;
        let ry = (y - min_y as f64).round().clamp(0.0, (y_ext - 1) as f64) as u32;
        vp.motion_absolute(0, rx, ry, x_ext, y_ext);
        vp.frame();
    }

    fn send_restore_cursor(tx: &CalloopSender<BgMessage>, saved_pos: Option<(f64, f64)>) {
        if let Some((cx, cy)) = saved_pos {
            let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
            thread::sleep(Duration::from_millis(16));
            let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
            thread::sleep(Duration::from_millis(45));
            let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
        }
    }

    fn minimize_keep_cursor(&self, cid_opt: Option<i64>) {
        let saved_pos = crate::system::get_cursor_pos();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            if let Some(cid) = cid_opt {
                mmsg_dispatch_sync(&["minimized", &format!("client,{cid}")]);
            } else {
                mmsg_dispatch_sync(&["minimized"]);
            }
            Self::send_restore_cursor(&tx, saved_pos);
        });
    }

    fn restore_minimized_ids(&self, cids: Vec<i64>) {
        let saved_pos = crate::system::get_cursor_pos();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            for cid in cids {
                mmsg_dispatch_sync(&["restore_minimized", &format!("client,{cid}")]);
            }
            Self::send_restore_cursor(&tx, saved_pos);
        });
    }

    fn restore_minimized_keep_cursor(&self, cid_opt: Option<i64>) {
        let saved_pos = crate::system::get_cursor_pos();
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            if let Some(cid) = cid_opt {
                mmsg_dispatch_sync(&["restore_minimized", &format!("client,{cid}")]);
            } else {
                mmsg_dispatch_sync(&["restore_minimized"]);
            }
            Self::send_restore_cursor(&tx, saved_pos);
        });
    }

    fn toggle_show_desktop(&mut self, connector: &str) {
        let saved_pos = crate::system::get_cursor_pos();
        let tx = self.bg_tx.clone();
        let all_monitors = get_all_monitors();
        let Some(mon) = all_monitors.iter().find(|m| m.name == connector) else {
            return;
        };
        let prev_active_mon = all_monitors.iter().find(|m| m.active).map(|m| m.name.clone());
        let min_mon_x = all_monitors.iter().map(|m| m.x).min().unwrap_or(0);
        let is_right_mon = all_monitors.len() > 1 && mon.x > min_mon_x;
        let cur_active: Vec<i32> = mon
            .tags
            .iter()
            .filter(|t| t.is_active)
            .map(|t| t.index)
            .collect();

        if let Some((saved_tags, desktop_tag, used_carousel_wrap, _)) =
            self.show_desktop_tags.remove(connector)
        {
            let still_on_desktop = cur_active.as_slice() == [desktop_tag]
                && mon
                    .tags
                    .iter()
                    .find(|t| t.index == desktop_tag)
                    .map_or(true, |t| t.client_count == 0);
            if still_on_desktop && !saved_tags.is_empty() {
                let conn = connector.to_string();
                let prev_mon = prev_active_mon;
                let tx_branch = tx.clone();
                thread::spawn(move || {
                    if prev_mon.as_deref() != Some(conn.as_str()) {
                        mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                    }
                    if used_carousel_wrap && saved_tags.len() == 1 {
                        mmsg_dispatch_sync(&[if is_right_mon {
                            "viewtoright,0"
                        } else {
                            "viewtoleft,0"
                        }]);
                    } else {
                        mmsg_dispatch_sync(&[&format!("view,{}", saved_tags[0])]);
                        for &extra in saved_tags.iter().skip(1) {
                            mmsg_dispatch_sync(&[&format!("toggleview,{extra}")]);
                        }
                    }
                    if let Some(pm) = prev_mon {
                        if pm != conn {
                            mmsg_dispatch_sync(&[&format!("focusmon,{pm}")]);
                        }
                    }
                    Self::send_restore_cursor(&tx_branch, saved_pos);
                });
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                return;
            }
        }

        if let Some(saved_ids) = self.show_desktop_minimized.remove(connector) {
            let to_restore: Vec<i64> = saved_ids
                .into_iter()
                .filter(|id| {
                    self.clients
                        .iter()
                        .any(|c| c.id == *id && c.is_minimized)
                })
                .collect();
            if !to_restore.is_empty() {
                let conn = connector.to_string();
                let prev_mon = prev_active_mon;
                let tx_branch = tx.clone();
                thread::spawn(move || {
                    for cid in to_restore {
                        mmsg_dispatch_sync(&["restore_minimized", &format!("client,{cid}")]);
                    }
                    if let Some(pm) = prev_mon {
                        if pm != conn {
                            mmsg_dispatch_sync(&[&format!("focusmon,{pm}")]);
                        }
                    }
                    Self::send_restore_cursor(&tx_branch, saved_pos);
                });
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                return;
            }
        }

        // Only switch to an empty workspace if the current workspace(s) on this monitor have windows
        let has_windows = mon.tags.iter().any(|t| t.is_active && t.client_count > 0);
        if !has_windows {
            return;
        }
        let cur_first = cur_active.first().copied().unwrap_or(1);
        let max_tag = mon.tags.iter().map(|t| t.index).max().unwrap_or(9);

        let target_opt = if is_right_mon {
            mon.tags
                .iter()
                .find(|t| !t.is_active && t.client_count == 0 && t.index < cur_first)
                .map(|t| (t.index, false))
                .or_else(|| {
                    if cur_active.as_slice() == [1]
                        && mon
                            .tags
                            .iter()
                            .find(|t| t.index == max_tag)
                            .map_or(false, |t| !t.is_active && t.client_count == 0)
                    {
                        Some((max_tag, true))
                    } else {
                        None
                    }
                })
        } else {
            mon.tags
                .iter()
                .rev()
                .find(|t| !t.is_active && t.client_count == 0 && t.index > cur_first)
                .map(|t| (t.index, false))
                .or_else(|| {
                    if cur_active.as_slice() == [max_tag]
                        && mon
                            .tags
                            .iter()
                            .find(|t| t.index == 1)
                            .map_or(false, |t| !t.is_active && t.client_count == 0)
                    {
                        Some((1, true))
                    } else {
                        None
                    }
                })
        };
        let Some((empty_tag, use_carousel_wrap)) = target_opt else {
            let vis_ids: Vec<i64> = self
                .clients
                .iter()
                .filter(|c| c.monitor == connector && c.is_visible && !c.is_minimized)
                .map(|c| c.id)
                .collect();
            if !vis_ids.is_empty() {
                self.show_desktop_minimized
                    .insert(connector.to_string(), vis_ids.clone());
                let conn = connector.to_string();
                let prev_mon = prev_active_mon;
                let slide_dir = if is_right_mon { "right" } else { "left" };
                let supports_dir = running_mango_supports_minimize_direction();
                let tx_branch = tx.clone();
                thread::spawn(move || {
                    for cid in vis_ids {
                        if supports_dir {
                            mmsg_dispatch_sync(&[&format!("minimized,{slide_dir},client,{cid}")]);
                        } else {
                            mmsg_dispatch_sync(&["minimized", &format!("client,{cid}")]);
                        }
                    }
                    if let Some(pm) = prev_mon {
                        if pm != conn {
                            mmsg_dispatch_sync(&[&format!("focusmon,{pm}")]);
                        }
                    }
                    Self::send_restore_cursor(&tx_branch, saved_pos);
                });
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
            }
            return;
        };

        self.show_desktop_tags.insert(
            connector.to_string(),
            (cur_active, empty_tag, use_carousel_wrap, Instant::now()),
        );
        let conn = connector.to_string();
        let prev_mon = prev_active_mon;
        let tx_branch = tx;
        thread::spawn(move || {
            if prev_mon.as_deref() != Some(conn.as_str()) {
                mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
            }
            if use_carousel_wrap {
                if is_right_mon {
                    mmsg_dispatch_sync(&["viewtoleft,0"]);
                } else {
                    mmsg_dispatch_sync(&["viewtoright,0"]);
                }
            } else {
                mmsg_dispatch_sync(&[&format!("view,{empty_tag}")]);
            }
            if let Some(pm) = prev_mon {
                if pm != conn {
                    mmsg_dispatch_sync(&[&format!("focusmon,{pm}")]);
                }
            }
            Self::send_restore_cursor(&tx_branch, saved_pos);
        });
        self.mark_all_bars_dirty();
        self.redraw_dirty_bars();
    }

    fn prepare_desktop_launch(&mut self) {
        let Some(conn) = self.desktop.as_ref().map(|d| d.connector.clone()) else {
            return;
        };
        self.show_desktop_minimized.remove(&conn);
        if let Some((saved_tags, _dt, used_carousel_wrap, _)) =
            self.show_desktop_tags.remove(&conn)
        {
            if used_carousel_wrap && saved_tags.len() == 1 {
                let min_x = self.monitors_data.values().map(|m| m.x).min().unwrap_or(0);
                let is_right = self.monitors_data.len() > 1
                    && self.monitors_data.get(&conn).map_or(false, |m| m.x > min_x);
                mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                mmsg_dispatch_sync(&[if is_right {
                    "viewtoright,0"
                } else {
                    "viewtoleft,0"
                }]);
            } else if let Some(&first) = saved_tags.first() {
                mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                mmsg_dispatch_sync(&[&format!("view,{first}")]);
                for &extra in saved_tags.iter().skip(1) {
                    mmsg_dispatch_sync(&[&format!("toggleview,{extra}")]);
                }
            } else {
                mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
            }
            self.mark_all_bars_dirty();
            self.redraw_dirty_bars();
        } else {
            mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
        }
    }

    fn sync_mango_window_style(&self) {
        let cfg = &self.menu.shell_config;
        let blur_en = if cfg.window_sync_bar {
            cfg.blur_enabled
        } else {
            cfg.window_blur_enabled
        };
        let strength = cfg.blur_strength;
        let sync_border = cfg.window_sync_bar;
        let border_on = cfg.overlay_border;
        let b = self.theme.border;
        let f = self.theme.border_focus;
        let border_rgba = [b.r, b.g, b.b, b.a];
        let focus_rgba = [f.r, f.g, f.b, f.a];
        thread::spawn(move || {
            apply_mango_window_style(blur_en, strength, sync_border, border_on, border_rgba, focus_rgba)
        });
    }

    fn sync_folder_accent(&self) {
        let from_wp = self.menu.shell_config.folder_accent_from_wallpaper;
        let wp_path = if self.menu.current_wp.is_empty() {
            crate::system::get_current_wallpaper()
        } else {
            self.menu.current_wp.clone()
        };
        let custom = self.menu.shell_config.folder_accent_custom || from_wp;
        let mut hue = self.menu.shell_config.folder_accent_hue;
        let mut sat = self.menu.shell_config.folder_accent_sat;
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            if from_wp {
                let (wh, ws) = crate::theme::current_wallpaper_tonal_hs(&wp_path).unwrap_or((34, 78));
                hue = wh;
                sat = ws;
            }
            if crate::system::apply_folder_accent_theme(custom, hue, sat) {
                let _ = tx.send(BgMessage::FolderIconsUpdated);
            }
        });
    }

    fn apply_wallpaper_dim_to_index(&mut self, idx: usize, force: bool) {
        let dim = self.menu.shell_config.wallpaper_dim.min(85);
        let Some(ref sp_mgr) = self.single_pixel_mgr else {
            return;
        };
        let Some(wd) = self.wallpaper_dims.get_mut(idx) else {
            return;
        };
        if !wd.configured || wd.width == 0 || wd.height == 0 {
            return;
        }
        if !force && wd.last_dim == Some(dim) {
            return;
        }
        let alpha_u32 = (((dim as f64) / 100.0) * (u32::MAX as f64)).round() as u32;
        let new_buf = sp_mgr.create_u32_rgba_buffer(0, 0, 0, alpha_u32, &self.qh, SinglePixelBufData);
        wd.viewport.set_destination(wd.width as i32, wd.height as i32);
        let surf = wd.layer.wl_surface();
        surf.attach(Some(&new_buf), 0, 0);
        surf.damage_buffer(0, 0, 1, 1);
        surf.commit();
        if let Some(old) = wd.buf.replace(new_buf) {
            old.destroy();
        }
        wd.last_dim = Some(dim);
    }

    fn create_wallpaper_dim_for_output(&mut self, output: &wl_output::WlOutput) {
        let Some(ref vp_mgr) = self.viewporter else {
            return;
        };
        let qh = self.qh.clone();
        let dsurf = self.compositor_state.create_surface(&qh);
        if let Ok(empty_region) = Region::new(&self.compositor_state) {
            dsurf.set_input_region(Some(empty_region.wl_region()));
        }
        let dlayer = self.layer_shell.create_layer_surface(
            &qh,
            dsurf,
            Layer::Background,
            Some("mango-wallpaper-dim"),
            Some(output),
        );
        dlayer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        dlayer.set_margin(0, 0, 0, 0);
        dlayer.set_exclusive_zone(-1);
        dlayer.set_keyboard_interactivity(KeyboardInteractivity::None);
        dlayer.set_size(0, 0);
        let viewport = vp_mgr.get_viewport(dlayer.wl_surface(), &qh, ());
        dlayer.commit();
        self.wallpaper_dims.push(WallpaperDimOverlay {
            output: output.clone(),
            layer: dlayer,
            viewport,
            width: 0,
            height: 0,
            configured: false,
            last_dim: None,
            buf: None,
        });
    }

    fn active_anim_scene(&self) -> Option<crate::wp_anim::AnimScene> {
        let wp = if !self.menu.current_wp.is_empty() {
            self.menu.current_wp.clone()
        } else {
            crate::system::get_current_wallpaper()
        };
        crate::wp_anim::AnimScene::from_wallpaper_path(&wp)
    }

    fn monitor_logical_size(&self, connector: &str, output: &wl_output::WlOutput) -> (u32, u32) {
        if !connector.is_empty() {
            if let Some(m) = self.monitors_data.get(connector) {
                if m.width > 0 && m.height > 0 {
                    return (m.width as u32, m.height as u32);
                }
            }
        }
        if let Some(bar) = self.bars.iter().find(|b| b.output.id() == output.id()) {
            if bar.width > 0 && !bar.connector.is_empty() {
                if let Some(m) = self.monitors_data.get(&bar.connector) {
                    if m.width > 0 && m.height > 0 {
                        return (m.width as u32, m.height as u32);
                    }
                }
            }
        }
        (1920, 1280)
    }

    fn monitor_scale(&self, output: &wl_output::WlOutput) -> u32 {
        self.output_state
            .info(output)
            .map(|i| i.scale_factor.max(1) as u32)
            .or_else(|| {
                self.bars
                    .iter()
                    .find(|b| b.output.id() == output.id())
                    .map(|b| b.scale.max(1) as u32)
            })
            .unwrap_or(2)
    }

    fn is_opaque_appid(appid: &str) -> bool {
        let low = appid.to_ascii_lowercase();
        low == "brave-browser"
            || low.starts_with("brave-")
            || low.contains("chromium")
            || low.contains("google-chrome")
            || low.contains("firefox")
            || low == "mpv"
            || low == "vlc"
            || low == "org.gnome.totem"
    }

    fn is_region_occluded(&self, wa: &WallpaperAnimOverlay) -> bool {
        let Some(mon) = self.monitors_data.get(&wa.connector) else {
            return false;
        };
        let wa_area = (wa.log_w as i64) * (wa.log_h as i64);
        if wa_area <= 0 {
            return false;
        }
        let active_tag = mon.tags.iter().find(|t| t.is_active).map(|t| t.index);
        let rx0 = mon.x + wa.left;
        let ry0 = mon.y + wa.top;
        let rx1 = rx0 + wa.log_w as i32;
        let ry1 = ry0 + wa.log_h as i32;
        self.clients.iter().any(|c| {
            if c.monitor != wa.connector
                || c.is_minimized
                || !active_tag.map_or(true, |at| c.tags.is_empty() || c.tags.contains(&at))
                || !(c.is_fullscreen || !c.is_floating || Self::is_opaque_appid(&c.appid))
            {
                return false;
            }
            let ix0 = rx0.max(c.x);
            let iy0 = ry0.max(c.y);
            let ix1 = rx1.min(c.x + c.width);
            let iy1 = ry1.min(c.y + c.height);
            ix1 > ix0
                && iy1 > iy0
                && ((ix1 - ix0) as i64 * (iy1 - iy0) as i64) * 100 >= wa_area * 85
        })
    }

    fn rgba_pm_to_bgra_tiles(
        src: &[u8],
        dst: &mut [u8],
        w: u32,
        h: u32,
        tiles: &mut Vec<bool>,
    ) {
        const TILE: usize = 128;
        let wu = w as usize;
        let hu = h as usize;
        let cols = (wu + TILE - 1) / TILE;
        let rows = (hu + TILE - 1) / TILE;
        let total = cols * rows;
        tiles.clear();
        tiles.resize(total, false);
        let row_bytes = wu * 4;
        for (py, (src_row, dst_row)) in src
            .chunks_exact(row_bytes)
            .zip(dst.chunks_exact_mut(row_bytes))
            .take(hu)
            .enumerate()
        {
            let tr = (py / TILE) * cols;
            for (tx, (src_tile, dst_tile)) in src_row
                .chunks(TILE * 4)
                .zip(dst_row.chunks_mut(TILE * 4))
                .enumerate()
            {
                let mut alpha_or = 0u8;
                for (sp, dp) in src_tile.chunks_exact(4).zip(dst_tile.chunks_exact_mut(4)) {
                    alpha_or |= sp[3];
                    dp[0] = sp[2];
                    dp[1] = sp[1];
                    dp[2] = sp[0];
                    dp[3] = sp[3];
                }
                if alpha_or != 0 {
                    tiles[tr + tx] = true;
                }
            }
        }
    }

    fn emit_sparse_tile_damage(
        surf: &wl_surface::WlSurface,
        w: u32,
        h: u32,
        cur: &[bool],
        prev1: &[bool],
        prev2: &[bool],
    ) {
        const TILE: i32 = 128;
        let cols = (w as usize + 127) / 128;
        let rows = (h as usize + 127) / 128;
        for ty in 0..rows {
            let y_px = (ty as i32) * TILE;
            let tile_h = (h as i32 - y_px).min(TILE);
            let row_base = ty * cols;
            let mut tx = 0usize;
            while tx < cols {
                let idx = row_base + tx;
                let dirty = cur.get(idx).copied().unwrap_or(true)
                    || prev1.get(idx).copied().unwrap_or(false)
                    || prev2.get(idx).copied().unwrap_or(false);
                if !dirty {
                    tx += 1;
                    continue;
                }
                let start_tx = tx;
                tx += 1;
                while tx < cols {
                    let nidx = row_base + tx;
                    let nd = cur.get(nidx).copied().unwrap_or(true)
                        || prev1.get(nidx).copied().unwrap_or(false)
                        || prev2.get(nidx).copied().unwrap_or(false);
                    if !nd {
                        break;
                    }
                    tx += 1;
                }
                let x_px = (start_tx as i32) * TILE;
                let x_end = ((tx as i32) * TILE).min(w as i32);
                surf.damage_buffer(x_px, y_px, x_end - x_px, tile_h);
            }
        }
    }

    fn create_wallpaper_anim_for_output(
        &mut self,
        output: &wl_output::WlOutput,
        connector: &str,
        spec: AnimRegionSpec,
    ) {
        let (mon_w, mon_h) = self.monitor_logical_size(connector, output);
        let mon_scale = self.monitor_scale(output);
        let (left, top, log_w, log_h, buf_w, buf_h, buf_scale) =
            spec.buffer_dims(mon_w, mon_h, mon_scale);
        let Ok(pool) = SlotPool::new((buf_w * buf_h * 4 * 2).max(16_384) as usize, &self.shm_state) else {
            return;
        };
        let qh = self.qh.clone();
        let surf = self.compositor_state.create_surface(&qh);
        if let Ok(empty_region) = Region::new(&self.compositor_state) {
            surf.set_input_region(Some(empty_region.wl_region()));
        }
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            surf,
            Layer::Background,
            Some("mango-wallpaper-anim"),
            Some(output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_margin(top, 0, 0, left);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(log_w, log_h);
        let need_vp = buf_w != log_w * buf_scale || buf_h != log_h * buf_scale;
        let viewport = if need_vp {
            self.viewporter
                .as_ref()
                .map(|vp| vp.get_viewport(layer.wl_surface(), &qh, ()))
        } else {
            None
        };
        layer.commit();
        self.wallpaper_anims.push(WallpaperAnimOverlay {
            output: output.clone(),
            connector: connector.to_string(),
            spec,
            layer,
            viewport,
            pool,
            pixmap: tiny_skia::Pixmap::new(buf_w, buf_h),
            left,
            top,
            log_w,
            log_h,
            buf_w,
            buf_h,
            buf_scale,
            configured: false,
            has_committed: false,
            prev_nonempty_tiles: Vec::new(),
            prev2_nonempty_tiles: Vec::new(),
            frame_pending: false,
            frame_sent_at: None,
        });
    }

    fn sync_wallpaper_anim(&mut self) {
        self.recreate_wallpaper_anim(false);
    }

    fn recreate_wallpaper_anim(&mut self, force_recreate: bool) {
        let scene = if self.menu.shell_config.wallpaper_anim_enabled {
            self.active_anim_scene()
        } else {
            None
        };
        if scene.is_none() || force_recreate {
            for mut wa in self.wallpaper_anims.drain(..) {
                if let Some(vp) = wa.viewport.take() {
                    vp.destroy();
                }
            }
            self.anim_bgra_cache.clear();
            if scene.is_none() {
                return;
            }
        }
        let Some(scene) = scene else {
            return;
        };
        let mut outputs: Vec<(wl_output::WlOutput, String)> = Vec::with_capacity(self.bars.len());
        for b in &self.bars {
            if !outputs.iter().any(|(o, _)| o.id() == b.output.id()) {
                outputs.push((b.output.clone(), b.connector.clone()));
            }
        }
        let regions = scene.regions();
        self.wallpaper_anims.retain_mut(|wa| {
            let keep = outputs.iter().any(|(o, _)| o.id() == wa.output.id())
                && regions.iter().any(|r| r.kind == wa.spec.kind);
            if !keep {
                if let Some(vp) = wa.viewport.take() {
                    vp.destroy();
                }
            }
            keep
        });
        let mut added = false;
        for (out, conn) in outputs {
            for &spec in regions {
                if !self
                    .wallpaper_anims
                    .iter()
                    .any(|wa| wa.output.id() == out.id() && wa.spec.kind == spec.kind)
                {
                    self.create_wallpaper_anim_for_output(&out, &conn, spec);
                    added = true;
                }
            }
        }
        if added && !force_recreate {
            self.recreate_wallpaper_dims_only();
        }
    }

    fn tick_wallpaper_anim(&mut self) {
        let Some(scene) = self.active_anim_scene() else {
            return;
        };
        if !self.menu.shell_config.wallpaper_anim_enabled || self.wallpaper_anims.is_empty() {
            return;
        }
        if Instant::now() < self.anim_pause_until {
            return;
        }
        self.anim_tick_counter = self.anim_tick_counter.wrapping_add(1);
        if scene == crate::wp_anim::AnimScene::StarryNight && (self.anim_tick_counter % 2) != 0 {
            return;
        }

        let wp_fallback: String;
        let wp_path: &str = if !self.menu.current_wp.is_empty() {
            &self.menu.current_wp
        } else {
            wp_fallback = crate::system::get_current_wallpaper();
            &wp_fallback
        };
        let t = self.anim_start.elapsed().as_secs_f32();

        let eligible: Vec<bool> = self
            .wallpaper_anims
            .iter()
            .map(|wa| {
                wa.configured
                    && wa.buf_w > 0
                    && wa.buf_h > 0
                    && !self.is_region_occluded(wa)
                    && !(wa.frame_pending
                        && wa
                            .frame_sent_at
                            .map_or(false, |st| st.elapsed() < Duration::from_millis(160)))
            })
            .collect();

        if !eligible.iter().any(|&ok| ok) {
            return;
        }

        let mut key_counts: Vec<((crate::wp_anim::AnimRegionKind, u32, u32), usize)> = Vec::new();
        for (i, wa) in self.wallpaper_anims.iter().enumerate() {
            if !eligible[i] {
                continue;
            }
            let key = (wa.spec.kind, wa.buf_w, wa.buf_h);
            if let Some((_, cnt)) = key_counts.iter_mut().find(|(k, _)| *k == key) {
                *cnt += 1;
            } else {
                key_counts.push((key, 1));
            }
        }

        let mut rendered_this_tick: Vec<usize> = Vec::new();
        let qh = &self.qh;
        for (i, wa) in self.wallpaper_anims.iter_mut().enumerate() {
            if !eligible[i] {
                continue;
            }
            let key = (wa.spec.kind, wa.buf_w, wa.buf_h);
            let share_count = key_counts
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, c)| *c)
                .unwrap_or(1);
            let need_bytes = (wa.buf_w as usize) * (wa.buf_h as usize) * 4;
            let Ok((buf, dst)) = wa.pool.create_buffer(
                wa.buf_w as i32,
                wa.buf_h as i32,
                (wa.buf_w * 4) as i32,
                wl_shm::Format::Argb8888,
            ) else {
                continue;
            };
            if dst.len() < need_bytes {
                continue;
            }

            let mut cur_tiles = std::mem::take(&mut wa.prev2_nonempty_tiles);
            if share_count <= 1 {
                let Some(ref mut pm) = wa.pixmap else {
                    wa.prev2_nonempty_tiles = cur_tiles;
                    continue;
                };
                render_anim_region(wa.spec.kind, wp_path, pm, t);
                Self::rgba_pm_to_bgra_tiles(pm.data(), &mut dst[..need_bytes], wa.buf_w, wa.buf_h, &mut cur_tiles);
            } else {
                let slot_idx = if let Some(pos) = self
                    .anim_bgra_cache
                    .iter()
                    .position(|(k, w, h, _, _)| *k == key.0 && *w == key.1 && *h == key.2)
                {
                    pos
                } else {
                    self.anim_bgra_cache
                        .push((key.0, key.1, key.2, Vec::new(), Vec::new()));
                    self.anim_bgra_cache.len() - 1
                };
                if !rendered_this_tick.contains(&slot_idx) {
                    let Some(ref mut pm) = wa.pixmap else {
                        wa.prev2_nonempty_tiles = cur_tiles;
                        continue;
                    };
                    render_anim_region(wa.spec.kind, wp_path, pm, t);
                    let px_bytes = pm.data();
                    let entry = &mut self.anim_bgra_cache[slot_idx];
                    if entry.3.len() != px_bytes.len() {
                        entry.3.resize(px_bytes.len(), 0);
                    }
                    Self::rgba_pm_to_bgra_tiles(
                        px_bytes,
                        &mut entry.3,
                        wa.buf_w,
                        wa.buf_h,
                        &mut entry.4,
                    );
                    rendered_this_tick.push(slot_idx);
                }
                let entry = &self.anim_bgra_cache[slot_idx];
                dst[..need_bytes].copy_from_slice(&entry.3[..need_bytes]);
                cur_tiles.clear();
                cur_tiles.extend_from_slice(&entry.4);
            }

            let surf = wa.layer.wl_surface();
            if wa.buf_w == wa.log_w * wa.buf_scale && wa.buf_h == wa.log_h * wa.buf_scale {
                surf.set_buffer_scale(wa.buf_scale as i32);
            } else {
                if let Some(ref vp) = wa.viewport {
                    vp.set_destination(wa.log_w as i32, wa.log_h as i32);
                }
                surf.set_buffer_scale(1);
            }
            let _ = buf.attach_to(surf);
            if wa.has_committed
                && wa.buf_w * wa.buf_h > 250_000
                && wa.prev_nonempty_tiles.len() == cur_tiles.len()
            {
                Self::emit_sparse_tile_damage(
                    surf,
                    wa.buf_w,
                    wa.buf_h,
                    &cur_tiles,
                    &wa.prev_nonempty_tiles,
                    &wa.prev2_nonempty_tiles,
                );
            } else {
                surf.damage_buffer(0, 0, wa.buf_w as i32, wa.buf_h as i32);
            }
            wa.prev2_nonempty_tiles = std::mem::take(&mut wa.prev_nonempty_tiles);
            wa.prev_nonempty_tiles = cur_tiles;
            wa.has_committed = true;

            surf.frame(qh, surf.clone());
            surf.commit();
            wa.frame_pending = true;
            wa.frame_sent_at = Some(Instant::now());
        }
    }

    fn recreate_wallpaper_dims_only(&mut self) {
        let mut outputs: Vec<wl_output::WlOutput> = Vec::with_capacity(self.bars.len());
        for b in &self.bars {
            if !outputs.iter().any(|o| o.id() == b.output.id()) {
                outputs.push(b.output.clone());
            }
        }
        for mut wd in self.wallpaper_dims.drain(..) {
            if let Some(b) = wd.buf.take() {
                b.destroy();
            }
            wd.viewport.destroy();
        }
        for out in outputs {
            self.create_wallpaper_dim_for_output(&out);
        }
    }

    fn recreate_wallpaper_dims(&mut self) {
        // Recreate anim & dim surfaces so they always sit above any newly spawned swaybg
        self.recreate_wallpaper_anim(true);
        self.recreate_wallpaper_dims_only();
    }

    fn update_wallpaper_dims(&mut self) {
        for i in 0..self.wallpaper_dims.len() {
            self.apply_wallpaper_dim_to_index(i, false);
        }
    }

    fn mark_all_bars_dirty(&mut self) {
        for b in &mut self.bars {
            b.dirty = true;
        }
    }

    fn redraw_dirty_bars(&mut self) {
        let edge = self.menu.shell_config.bar_edge;
        let dock_size = self.menu.shell_config.dock_size;
        let drag_state = self
            .dock_drag
            .as_ref()
            .filter(|d| d.dragging)
            .map(|d| (d.bar_sid, d.cur_idx));
        let ws_drag_state = self
            .ws_drag
            .as_ref()
            .filter(|d| d.dragging)
            .map(|d| (d.bar_sid, d.tag, d.preview_order.clone()));
        for bar in &mut self.bars {
            if !bar.configured || !bar.dirty || bar.width == 0 || bar.height == 0 {
                continue;
            }
            if edge.is_vertical() && bar.width >= bar.height {
                continue;
            }
            if !edge.is_vertical() && bar.height >= bar.width {
                continue;
            }
            if bar.frame_pending
                && bar
                    .frame_sent_at
                    .map_or(false, |t| t.elapsed() < Duration::from_millis(80))
            {
                continue;
            }
            bar.dirty = false;
            if self.menu.shell_config.bar_auto_hide
                && !bar.auto_hide_revealed
                && self.menu.kind.is_none()
            {
                if let Ok((buf, data)) = bar.pool.create_buffer(1, 1, 4, wl_shm::Format::Argb8888) {
                    data.fill(0);
                    bar.hits.clear();
                    let surf = bar.layer.wl_surface();
                    if let Ok(region) = Region::new(&self.compositor_state) {
                        surf.set_input_region(Some(region.wl_region()));
                    }
                    surf.set_buffer_scale(1);
                    let _ = buf.attach_to(surf);
                    surf.damage_buffer(0, 0, 1, 1);
                    surf.frame(&self.qh, surf.clone());
                    surf.commit();
                    bar.frame_pending = true;
                    bar.frame_sent_at = Some(Instant::now());
                }
                continue;
            }
            let mon_data = self
                .monitors_data
                .get(&bar.connector)
                .cloned()
                .unwrap_or(MonitorState {
                    name: bar.connector.clone(),
                    active: false,
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    scale: 1.0,
                    layout_symbol: "T".to_string(),
                    hide_clients: 0,
                    tags: Vec::new(),
                });
            let show_desk_tag = self
                .show_desktop_tags
                .get(&bar.connector)
                .map(|(_, dt, _, _)| *dt);
            let style = self.menu.shell_config.bar_style;
            let bar_margin = bar_float_margin(style, self.menu.shell_config.window_gap_outer).max(0) as u32;
            let blur_strip = if self.menu.shell_config.blur_enabled {
                let wp = if !self.menu.current_wp.is_empty() {
                    self.menu.current_wp.clone()
                } else {
                    crate::system::get_current_wallpaper()
                };
                crate::theme::get_bar_blur_strip(
                    &wp,
                    mon_data.width.max(1) as u32,
                    mon_data.height.max(1) as u32,
                    bar.width,
                    bar.height,
                    edge,
                    bar_margin,
                    bar_margin,
                    self.menu.shell_config.blur_strength,
                    self.menu.shell_config.wallpaper_dim,
                )
            } else {
                None
            };
            let blur_ref = blur_strip
                .as_ref()
                .map(|s| (s.width, s.height, s.premul_rgba.as_slice()));
            let bar_sid = bar.layer.wl_surface().id().protocol_id();
            let dragging_dock = drag_state
                .filter(|&(sid, _)| sid == bar_sid)
                .map(|(_, idx)| idx);
            let dragging_ws = ws_drag_state
                .as_ref()
                .filter(|(sid, _, _)| *sid == bar_sid)
                .map(|(_, tag, _)| *tag);
            let default_ws_order = [1, 2, 3, 4, 5, 6, 7, 8, 9];
            let ws_order: &[i32] = ws_drag_state
                .as_ref()
                .filter(|(sid, _, _)| *sid == bar_sid)
                .map(|(_, _, ord)| ord.as_slice())
                .unwrap_or(&default_ws_order);
            let bar_media = select_media_for_monitor(
                &self.media_players,
                &self.clients,
                &bar.connector,
                self.last_media_per_monitor
                    .get(&bar.connector)
                    .map(|s| s.as_str()),
            );
            let Some(rendered) = render_bar(
                bar.width,
                bar.height,
                edge,
                style,
                self.menu.shell_config.border_radius,
                self.menu.shell_config.window_gap_outer,
                self.menu.shell_config.goth_corners,
                dock_size,
                self.menu.shell_config.dock_icon_style,
                self.menu.shell_config.dock_icon_radius,
                self.menu.shell_config.widget_padding,
                self.menu.shell_config.widget_padding_v,
                self.menu.shell_config.inner_border,
                self.menu.shell_config.overlay_border,
                blur_ref,
                bar.scale,
                &self.theme,
                &mut self.text,
                &mut self.menu.icon_resolver,
                &mon_data,
                &self.menu.shell_config.workspace_names,
                &ws_order,
                self.menu.shell_config.workspace_show_names,
                self.menu.shell_config.workspace_show_numbers,
                self.menu.shell_config.workspace_show_icons,
                self.menu.shell_config.workspace_show_layout,
                self.menu.shell_config.workspace_show_dividers,
                &bar.dock_items,
                &bar.workspace_icons,
                &self.status,
                &self.menu.shell_config.bar_widgets,
                bar_media,
                bar.hover_idx,
                show_desk_tag,
                dragging_dock,
                dragging_ws,
            ) else {
                continue;
            };
            bar.hits = rendered.hits;
            let pw = rendered.canvas.pixmap.width() as i32;
            let ph = rendered.canvas.pixmap.height() as i32;
            let Ok((buf, data)) = bar.pool.create_buffer(
                pw,
                ph,
                pw * 4,
                wl_shm::Format::Argb8888,
            ) else {
                continue;
            };
            rendered.canvas.write_wl_argb8888(data);
            let surf = bar.layer.wl_surface();
            if let Some((rx, ry, rw, rh)) = rendered.capsule_rect {
                if let Ok(region) = Region::new(&self.compositor_state) {
                    region.add(rx, ry, rw, rh);
                    surf.set_input_region(Some(region.wl_region()));
                }
            } else {
                surf.set_input_region(None);
            }
            surf.set_buffer_scale(bar.scale);
            let _ = buf.attach_to(surf);
            surf.damage_buffer(0, 0, pw, ph);
            surf.frame(&self.qh, surf.clone());
            surf.commit();
            bar.frame_pending = true;
            bar.frame_sent_at = Some(Instant::now());
        }
    }

    fn open_menu(&mut self, kind: MenuKind, preferred_connector: Option<&str>) {
        let saved_target = if kind == MenuKind::DockContext {
            self.menu.dock_target.clone()
        } else {
            None
        };
        let saved_desktop_path = if kind == MenuKind::DesktopContext {
            self.menu.desktop_target_path.clone()
        } else {
            None
        };
        let saved_desktop_pos = if kind == MenuKind::DesktopContext {
            self.desktop_menu_pos.take()
        } else {
            None
        };
        self.close_menu();
        if saved_target.is_some() {
            self.menu.dock_target = saved_target;
        }
        if saved_desktop_path.is_some() {
            self.menu.desktop_target_path = saved_desktop_path;
        }
        self.close_capture();
        if kind == MenuKind::Display {
            let parsed_bri = self
                .status
                .brightness
                .split_whitespace()
                .find_map(|tok| tok.strip_suffix('%').and_then(|s| s.parse::<u8>().ok()))
                .unwrap_or(self.menu.brightness_pct)
                .clamp(10, 100);
            self.menu.brightness_pct = parsed_bri;
            self.menu.brightness_dirty_apply = false;
        }
        self.menu.open(kind, &self.bg_tx);

        let target_bar = preferred_connector
            .and_then(|conn| self.bars.iter().find(|b| b.connector == conn))
            .or_else(|| {
                if kind == MenuKind::DesktopContext {
                    self.desktop
                        .as_ref()
                        .and_then(|d| self.bars.iter().find(|b| b.connector == d.connector))
                } else {
                    self.monitors_data
                        .values()
                        .find(|m| m.active)
                        .and_then(|m| self.bars.iter().find(|b| b.connector == m.name))
                }
            })
            .or_else(|| self.bars.first());

        self.menu.target_connector = target_bar.map(|b| b.connector.clone()).unwrap_or_default();
        self.menu.media = self.media_for_monitor(&self.menu.target_connector);

        let target_output = target_bar.map(|b| b.output.clone());
        let scale = target_bar
            .map(|b| b.scale.max(1))
            .unwrap_or_else(|| self.focused_scale());
        let (mon_w, mon_h) = target_bar
            .and_then(|b| self.monitors_data.get(&b.connector))
            .map(|m| (m.width.max(1), m.height.max(1)))
            .unwrap_or((1920, 1280));

        // Render menu layout pass to know exact logical dimensions
        let w = kind.width();
        let h = if let Some(c) = self.menu.render(scale, &self.theme, &mut self.text) {
            c.pixmap.height() / (scale as u32)
        } else {
            240
        };

        if self.menu.shell_config.blur_enabled {
            if let (Some(mgr), Some(out)) = (self.screencopy_mgr.clone(), target_output.clone()) {
                let edge = self.menu.shell_config.bar_edge;
                let thick = bar_thickness(
                    edge,
                    self.menu.shell_config.dock_size,
                    self.menu.shell_config.widget_padding_v,
                );
                let (anc, mt, mr, mb, ml) = if kind == MenuKind::DesktopContext {
                    if let Some((dx, dy)) = saved_desktop_pos {
                        let (dw, dh) = self
                            .desktop
                            .as_ref()
                            .map(|d| (d.state.width as i32, d.state.height as i32))
                            .unwrap_or((mon_w, mon_h));
                        let left = dx.clamp(8, (dw - w as i32 - 8).max(8));
                        let top = dy.clamp(8, (dh - h as i32 - 8).max(8));
                        (Anchor::TOP | Anchor::LEFT, top, 0, 0, left)
                    } else {
                        Self::menu_layer_anchor_margin(
                            edge,
                            thick,
                            self.menu.shell_config.bar_style,
                            self.menu.shell_config.window_gap_outer,
                            MenuAnchor::Left,
                        )
                    }
                } else {
                    Self::menu_layer_anchor_margin(
                        edge,
                        thick,
                        self.menu.shell_config.bar_style,
                        self.menu.shell_config.window_gap_outer,
                        kind.anchor(),
                    )
                };
                let raw_x = if anc.contains(Anchor::LEFT) {
                    ml
                } else if anc.contains(Anchor::RIGHT) {
                    mon_w - (w as i32) - mr
                } else {
                    (mon_w - (w as i32)) / 2
                };
                let cap_x = raw_x.clamp(0, (mon_w - 1).max(0));
                let cap_w = (w as i32).clamp(1, (mon_w - cap_x).max(1));
                let (cap_y, cap_h) = if kind != MenuKind::DesktopContext && edge == BarEdge::Bottom {
                    // Capture full column above bottom bar so dynamically growing menus (Audio/Calendar) slice 1:1
                    let col_h = (mon_h - mb).min(760).max(h as i32).min(mon_h);
                    let cy = (mon_h - mb - col_h).clamp(0, (mon_h - 1).max(0));
                    let ch = col_h.clamp(1, (mon_h - cy).max(1));
                    (cy, ch)
                } else if kind != MenuKind::DesktopContext && edge == BarEdge::Top {
                    let cy = mt.clamp(0, (mon_h - 1).max(0));
                    let ch = (mon_h - cy).min(760).max(h as i32).clamp(1, (mon_h - cy).max(1));
                    (cy, ch)
                } else {
                    let raw_y = if anc.contains(Anchor::TOP) {
                        mt
                    } else if anc.contains(Anchor::BOTTOM) {
                        mon_h - (h as i32) - mb
                    } else {
                        (mon_h - (h as i32)) / 2
                    };
                    let cy = raw_y.clamp(0, (mon_h - 1).max(0));
                    let ch = (h as i32).clamp(1, (mon_h - cy).max(1));
                    (cy, ch)
                };

                self.capture_gen = self.capture_gen.wrapping_add(1);
                let gen_id = self.capture_gen;
                let frame = mgr.capture_output_region(
                    0,
                    &out,
                    cap_x,
                    cap_y,
                    cap_w,
                    cap_h,
                    &self.qh,
                    gen_id,
                );
                self.pending_menu_capture = Some(PendingMenuCapture {
                    gen_id,
                    kind,
                    saved_desktop_pos,
                    target_output: out,
                    w,
                    h,
                    cap_w: cap_w as u32,
                    cap_h: cap_h as u32,
                    scale,
                    frame,
                    buf_format: None,
                    buf_w: 0,
                    buf_h: 0,
                    buf_stride: 0,
                    y_invert: false,
                    raw_pool: None,
                    wl_buf: None,
                    copied: false,
                });
                return;
            }
        }

        self.finish_open_menu(kind, saved_desktop_pos, target_output, w, h, scale);
    }

    fn finish_open_menu(
        &mut self,
        kind: MenuKind,
        saved_desktop_pos: Option<(i32, i32)>,
        target_output: Option<wl_output::WlOutput>,
        w: u32,
        h: u32,
        scale: i32,
    ) {
        // Backdrop windows across ALL monitors (38px above bottom to keep taskbar clickable)
        self.spawn_backdrops(None);

        if let Ok(mpool) = SlotPool::new((w * scale as u32 * h * scale as u32 * 4).max(16_384) as usize, &self.shm_state) {
            let msurf = self.compositor_state.create_surface(&self.qh);
            let mlayer = self.layer_shell.create_layer_surface(
                &self.qh,
                msurf,
                Layer::Overlay,
                Some("mango-menu"),
                target_output.as_ref(),
            );
            let edge = self.menu.shell_config.bar_edge;
            let thick = bar_thickness(
                edge,
                self.menu.shell_config.dock_size,
                self.menu.shell_config.widget_padding_v,
            );
            if kind == MenuKind::DesktopContext {
                if let Some((dx, dy)) = saved_desktop_pos {
                    let (dw, dh) = self
                        .desktop
                        .as_ref()
                        .map(|d| (d.state.width as i32, d.state.height as i32))
                        .unwrap_or((1920, 1280));
                    let left = dx.clamp(8, (dw - w as i32 - 8).max(8));
                    let top = dy.clamp(8, (dh - h as i32 - 8).max(8));
                    mlayer.set_anchor(Anchor::TOP | Anchor::LEFT);
                    mlayer.set_margin(top, 0, 0, left);
                } else {
                    let (anc, mt, mr, mb, ml) = Self::menu_layer_anchor_margin(
                        edge,
                        thick,
                        self.menu.shell_config.bar_style,
                        self.menu.shell_config.window_gap_outer,
                        MenuAnchor::Left,
                    );
                    mlayer.set_anchor(anc);
                    mlayer.set_margin(mt, mr, mb, ml);
                }
            } else {
                let (anc, mt, mr, mb, ml) = Self::menu_layer_anchor_margin(
                    edge,
                    thick,
                    self.menu.shell_config.bar_style,
                    self.menu.shell_config.window_gap_outer,
                    kind.anchor(),
                );
                mlayer.set_anchor(anc);
                mlayer.set_margin(mt, mr, mb, ml);
            }
            mlayer.set_exclusive_zone(-1);
            mlayer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            mlayer.set_size(w, h);
            mlayer.commit();
            self.menu_overlay = Some(MenuOverlay {
                layer: mlayer,
                pool: mpool,
                width: w,
                height: h,
                scale,
                configured: false,
                dirty: true,
                frame_pending: false,
                frame_sent_at: None,
            });
        }
    }

    fn spawn_backdrops(&mut self, exclude_connector: Option<&str>) {
        self.backdrop_overlays.clear();
        let edge = self.menu.shell_config.bar_edge;
        let thick = bar_thickness(
            edge,
            self.menu.shell_config.dock_size,
            self.menu.shell_config.widget_padding_v,
        );
        let (mt, mr, mb, ml) = Self::backdrop_margins(
            edge,
            thick,
            self.menu.shell_config.bar_style,
            self.menu.shell_config.window_gap_outer,
        );
        for bar in &self.bars {
            if exclude_connector == Some(bar.connector.as_str()) {
                continue;
            }
            let Ok(bpool) = SlotPool::new(16_384, &self.shm_state) else {
                continue;
            };
            let bsurf = self.compositor_state.create_surface(&self.qh);
            let blayer = self.layer_shell.create_layer_surface(
                &self.qh,
                bsurf,
                Layer::Overlay,
                Some("mango-menu-backdrop"),
                Some(&bar.output),
            );
            blayer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            blayer.set_margin(mt, mr, mb, ml);
            blayer.set_exclusive_zone(-1);
            blayer.set_keyboard_interactivity(KeyboardInteractivity::None);
            blayer.set_size(0, 0);
            blayer.commit();
            self.backdrop_overlays.push(BackdropOverlay {
                layer: blayer,
                pool: bpool,
                width: 0,
                height: 0,
                configured: false,
            });
        }
    }

    fn close_menu(&mut self) {
        if let Some(mut cap) = self.pending_menu_capture.take() {
            if let Some(wb) = cap.wl_buf.take() {
                wb.destroy();
            }
            cap.frame.destroy();
        }
        self.menu.close();
        if let Some(mo) = self.menu_overlay.take() {
            drop(mo);
        }
        if self.capture_overlay.is_none() {
            self.backdrop_overlays.clear();
        }
        if matches!(self.pointer_target, Some(PointerTarget::Menu | PointerTarget::Backdrop)) {
            self.pointer_target = None;
        }
        for bar in &mut self.bars {
            let on_this_bar = matches!(
                self.pointer_target,
                Some(PointerTarget::Bar(id)) if id == bar.layer.wl_surface().id().protocol_id()
            );
            if (bar.fullscreen_revealed || (self.menu.shell_config.bar_auto_hide && bar.auto_hide_revealed))
                && !on_this_bar
            {
                bar.reveal_hide_at = Some(Instant::now() + Duration::from_millis(380));
            }
        }
        self.pending_trim = true;
        unsafe {
            malloc_trim(0);
        }
    }

    fn open_capture(&mut self, preferred_mon: Option<&str>) {
        self.close_menu();
        self.close_capture();
        let target_conn = preferred_mon
            .map(|s| s.to_string())
            .or_else(|| self.monitors_data.values().find(|m| m.active).map(|m| m.name.clone()))
            .or_else(|| self.bars.first().map(|b| b.connector.clone()))
            .unwrap_or_else(|| "DP-3".to_string());
        let Some(bar_idx) = self
            .bars
            .iter()
            .position(|b| b.connector == target_conn)
            .or_else(|| if self.bars.is_empty() { None } else { Some(0) })
        else {
            return;
        };
        let bar_conn = self.bars[bar_idx].connector.clone();
        self.spawn_backdrops(Some(&bar_conn));
        let bar = &self.bars[bar_idx];
        let mon_data = self.monitors_data.get(&bar.connector);
        let mon_x = mon_data.map(|m| m.x).unwrap_or(0);
        let mon_y = mon_data.map(|m| m.y).unwrap_or(0);
        let lw = mon_data.filter(|m| m.width > 0).map(|m| m.width as u32).unwrap_or(bar.width.max(1920));
        let lh = mon_data.filter(|m| m.height > 0).map(|m| m.height as u32).unwrap_or(1280);
        let sc = bar.scale.max(1);

        let Ok(cpool) = SlotPool::new((lw * sc as u32 * lh * sc as u32 * 4).max(16_384) as usize, &self.shm_state) else {
            return;
        };
        let csurf = self.compositor_state.create_surface(&self.qh);
        let clayer = self.layer_shell.create_layer_surface(
            &self.qh,
            csurf,
            Layer::Overlay,
            Some("mango-capture"),
            Some(&bar.output),
        );
        clayer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        clayer.set_margin(0, 0, 0, 0);
        clayer.set_exclusive_zone(-1);
        clayer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        clayer.set_size(0, 0);
        clayer.commit();

        let cstate = CaptureState::new(
            bar.connector.clone(),
            mon_x,
            mon_y,
            lw,
            lh,
            sc,
            self.clients.clone(),
        );
        self.capture_overlay = Some(CaptureOverlay {
            layer: clayer,
            pool: cpool,
            state: cstate,
            configured: false,
            dirty: true,
            frame_pending: false,
            frame_sent_at: None,
        });
    }

    fn close_capture(&mut self) {
        if let Some(co) = self.capture_overlay.take() {
            drop(co);
        }
        if self.menu_overlay.is_none() {
            self.backdrop_overlays.clear();
        }
        if matches!(self.pointer_target, Some(PointerTarget::Capture | PointerTarget::Backdrop)) {
            self.pointer_target = None;
        }
        unsafe {
            malloc_trim(0);
        }
    }

    fn request_capture_redraw(&mut self) {
        let should_draw = if let Some(ref mut co) = self.capture_overlay {
            co.dirty = true;
            !co.frame_pending
                || co
                    .frame_sent_at
                    .map_or(true, |t| t.elapsed() >= Duration::from_millis(80))
        } else {
            false
        };
        if should_draw {
            self.redraw_capture();
        }
    }

    fn redraw_capture(&mut self) {
        let Some(ref mut co) = self.capture_overlay else {
            return;
        };
        if !co.configured {
            co.dirty = true;
            return;
        }
        co.dirty = false;
        let Some(canvas) = co.state.render(&self.theme, &mut self.text) else {
            return;
        };
        let pw = canvas.pixmap.width() as i32;
        let ph = canvas.pixmap.height() as i32;
        let Ok((buf, data)) = co.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        canvas.write_wl_argb8888(data);
        let surf = co.layer.wl_surface();
        surf.set_buffer_scale(co.state.scale);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.frame(&self.qh, surf.clone());
        co.frame_pending = true;
        co.frame_sent_at = Some(Instant::now());
        surf.commit();
    }

    fn handle_capture_event(&mut self, ev: CaptureEvent) {
        match ev {
            CaptureEvent::None => {}
            CaptureEvent::Redraw => {
                self.request_capture_redraw();
            }
            CaptureEvent::Cancel => {
                self.close_capture();
            }
            CaptureEvent::Execute {
                monitor,
                mon_x,
                mon_y,
                scope,
                kind,
                rect,
                with_audio,
            } => {
                self.close_capture();
                match kind {
                    CaptureKind::Photo => {
                        run_photo_capture(monitor, mon_x, mon_y, scope, rect);
                    }
                    CaptureKind::Video => {
                        if let Some(prev) = self.recording.take() {
                            stop_video_recording(prev.child, prev.path);
                        }
                        if let Ok((child, path)) =
                            start_video_recording(&monitor, mon_x, mon_y, scope, rect, with_audio)
                        {
                            self.recording = Some(RecordingProc {
                                child,
                                started: Instant::now(),
                                path,
                            });
                            self.status.recording_secs = Some(0);
                            self.mark_all_bars_dirty();
                            self.redraw_dirty_bars();
                        }
                    }
                }
            }
        }
    }

    fn stop_recording(&mut self) {
        if let Some(rec) = self.recording.take() {
            stop_video_recording(rec.child, rec.path);
        }
        if self.status.recording_secs.is_some() {
            self.status.recording_secs = None;
            self.mark_all_bars_dirty();
            self.redraw_dirty_bars();
        }
    }

    fn request_desktop_redraw(&mut self) {
        let should_draw = if let Some(ref mut d) = self.desktop {
            d.dirty = true;
            !d.frame_pending
                || d.frame_sent_at
                    .map_or(true, |t| t.elapsed() >= Duration::from_millis(80))
        } else {
            false
        };
        if should_draw {
            self.redraw_desktop();
        }
    }

    fn redraw_desktop(&mut self) {
        let Some(ref mut d) = self.desktop else {
            return;
        };
        if !d.configured {
            d.dirty = true;
            return;
        }
        d.dirty = false;
        let lw = d.state.width.max(1);
        let lh = d.state.height.max(1);
        let sc = d.scale.max(1);
        let need_new = d.cached_canvas.as_ref().map_or(true, |c| {
            c.scale != sc
                || c.pixmap.width() != lw * (sc as u32)
                || c.pixmap.height() != lh * (sc as u32)
        });
        if need_new {
            d.cached_canvas = Canvas::new(lw, lh, sc);
        }
        let Some(ref mut canvas) = d.cached_canvas else {
            return;
        };
        d.state
            .render_into(canvas, &self.theme, &mut self.text, &mut self.menu.icon_resolver);
        let pw = canvas.pixmap.width() as i32;
        let ph = canvas.pixmap.height() as i32;
        let Ok((buf, data)) = d.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        canvas.write_wl_argb8888(data);
        let surf = d.layer.wl_surface();
        surf.set_buffer_scale(sc);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.frame(&self.qh, surf.clone());
        d.frame_pending = true;
        d.frame_sent_at = Some(Instant::now());
        surf.commit();
    }

    fn close_drag_ghost(&mut self) {
        self.drag_ghost = None;
    }

    fn draw_drag_ghost(&mut self) {
        let Some(ref mut g) = self.drag_ghost else {
            return;
        };
        if !g.configured || g.drawn {
            return;
        }
        let Some(ref d) = self.desktop else {
            return;
        };
        let Some(canvas) = d.state.render_drag_ghost(
            g.entry_idx,
            g.scale,
            &self.theme,
            &mut self.text,
            &mut self.menu.icon_resolver,
        ) else {
            return;
        };
        let pw = canvas.pixmap.width() as i32;
        let ph = canvas.pixmap.height() as i32;
        let Ok((buf, data)) = g.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        canvas.write_wl_argb8888(data);
        let surf = g.layer.wl_surface();
        surf.set_buffer_scale(g.scale);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.commit();
        g.drawn = true;
    }

    fn sync_drag_ghost(&mut self) {
        let Some((idx, mx, my)) = self
            .desktop
            .as_ref()
            .and_then(|d| d.state.active_drag_info())
        else {
            self.close_drag_ghost();
            return;
        };
        let (cw, ch) = self
            .desktop
            .as_ref()
            .map(|d| d.state.cell_size())
            .unwrap_or((94.0, 102.0));
        let gx = (mx - cw * 0.5).round().max(0.0) as i32;
        let gy = (my - ch * 0.35).round().max(0.0) as i32;
        if let Some(ref mut g) = self.drag_ghost {
            if g.entry_idx == idx {
                if g.x != gx || g.y != gy {
                    g.x = gx;
                    g.y = gy;
                    g.layer.set_margin(gy, 0, 0, gx);
                    g.layer.commit();
                }
                return;
            }
        }
        self.drag_ghost = None;
        let Some(ref d) = self.desktop else {
            return;
        };
        let Ok(gpool) = SlotPool::new(256 * 256 * 4, &self.shm_state) else {
            return;
        };
        let gsurf = self.compositor_state.create_surface(&self.qh);
        if let Ok(empty_region) = Region::new(&self.compositor_state) {
            gsurf.set_input_region(Some(empty_region.wl_region()));
        }
        let glayer = self.layer_shell.create_layer_surface(
            &self.qh,
            gsurf,
            Layer::Overlay,
            Some("mango-drag-ghost"),
            Some(&d.output),
        );
        glayer.set_anchor(Anchor::TOP | Anchor::LEFT);
        glayer.set_margin(gy, 0, 0, gx);
        glayer.set_size(cw.ceil() as u32, ch.ceil() as u32);
        glayer.set_exclusive_zone(-1);
        glayer.set_keyboard_interactivity(KeyboardInteractivity::None);
        glayer.commit();
        self.drag_ghost = Some(DesktopDragGhost {
            entry_idx: idx,
            layer: glayer,
            pool: gpool,
            scale: d.scale.max(1),
            configured: false,
            drawn: false,
            x: gx,
            y: gy,
        });
    }

    fn redraw_menu(&mut self) {
        let Some(kind) = self.menu.kind else {
            return;
        };
        let Some(ref mut mo) = self.menu_overlay else {
            return;
        };
        if !mo.configured {
            mo.dirty = true;
            return;
        }
        if mo.frame_pending
            && mo
                .frame_sent_at
                .map_or(false, |t| t.elapsed() < Duration::from_millis(80))
        {
            mo.dirty = true;
            return;
        }
        mo.dirty = false;
        let Some(canvas) = self.menu.render(mo.scale, &self.theme, &mut self.text) else {
            return;
        };
        let w = kind.width();
        let h = self.menu.card_height.max(1);
        if w != mo.width || h != mo.height {
            mo.width = w;
            mo.height = h;
            mo.layer.set_size(w, h);
        }
        let pw = canvas.pixmap.width() as i32;
        let ph = canvas.pixmap.height() as i32;
        let Ok((buf, data)) = mo.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        canvas.write_wl_argb8888(data);
        let surf = mo.layer.wl_surface();
        surf.set_buffer_scale(mo.scale);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.frame(&self.qh, surf.clone());
        surf.commit();
        mo.frame_pending = true;
        mo.frame_sent_at = Some(Instant::now());
    }

    fn redraw_backdrop(bo: &mut BackdropOverlay) {
        if !bo.configured || bo.width == 0 || bo.height == 0 {
            return;
        }
        let pw = bo.width as i32;
        let ph = bo.height as i32;
        let Ok((buf, data)) = bo.pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else {
            return;
        };
        // Argb8888 transparent 1/255 alpha so Wayland input region stays mapped
        for px in data.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 2;
        }
        let surf = bo.layer.wl_surface();
        surf.set_buffer_scale(1);
        let _ = buf.attach_to(surf);
        surf.damage_buffer(0, 0, pw, ph);
        surf.commit();
    }

    fn handle_menu_result(&mut self, res: MenuEventResult) {
        match res {
            MenuEventResult::None => {}
            MenuEventResult::Redraw => {
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::RedrawBarsAndMenu => {
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::OpenMenu(next_kind) => {
                let conn = self.menu.target_connector.clone();
                self.open_menu(next_kind, (!conn.is_empty()).then_some(conn.as_str()));
            }
            MenuEventResult::PreviewBrightness(pct) => {
                self.status.brightness = format!("☀ {pct}%");
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::ApplyBrightness(pct) => {
                self.status.brightness = format!("☀ {pct}%");
                crate::system::spawn_detached(&script_path("brightness.sh"), &["set", &pct.to_string()]);
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::Close => {
                self.close_menu();
            }
            MenuEventResult::RefreshBar(target) => {
                self.request_status_refresh(target);
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::RefreshDock => {
                self.rebuild_all_docks();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::RefreshDockAndClose => {
                self.rebuild_all_docks();
                self.redraw_dirty_bars();
                self.close_menu();
            }
            MenuEventResult::ApplyNightLight => {
                let en = self.menu.shell_config.night_light_enabled;
                let tk = self.menu.shell_config.night_light_temp;
                self.gamma.set_state(en, tk);
                self.status.night_light_enabled = en;
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::ApplyTheme => {
                self.text.set_font_scale_pct(self.menu.shell_config.font_scale);
                self.text.set_font_weight(self.menu.shell_config.font_weight);
                crate::icons::set_icon_scale_pct(self.menu.shell_config.icon_scale);
                crate::icons::set_app_icon_scale_pct(self.menu.shell_config.app_icon_scale);
                let dragging = self.menu.is_dragging_slider();
                self.theme = load_effective_theme_with_sync(&self.menu.shell_config, !dragging);
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if !dragging {
                    self.request_desktop_redraw();
                }
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
                if !dragging && self.menu.shell_config.window_sync_bar {
                    self.sync_mango_window_style();
                }
                if !dragging && self.menu.shell_config.folder_accent_from_wallpaper {
                    self.sync_folder_accent();
                }
            }
            MenuEventResult::ApplyBarLayout => {
                self.reconfigure_all_bars();
                self.request_desktop_redraw();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::ApplyBlur => {
                let dragging = self.menu.is_dragging_slider();
                self.theme = load_effective_theme_with_sync(&self.menu.shell_config, !dragging);
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if !dragging {
                    self.request_desktop_redraw();
                }
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
                if !dragging {
                    self.sync_mango_window_style();
                }
            }
            MenuEventResult::ApplyWallpaperDim => {
                self.update_wallpaper_dims();
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::PickWallpaperDir => {
                let target_conn = (!self.menu.target_connector.is_empty())
                    .then(|| self.menu.target_connector.clone());
                self.close_menu();
                let tx = self.bg_tx.clone();
                let initial_dir = crate::system::active_wallpaper_dir_path();
                let script = script_path("pick-folder.py");
                thread::spawn(move || {
                    let picked = Command::new(&script)
                        .arg(initial_dir)
                        .output()
                        .ok()
                        .filter(|out| out.status.success())
                        .and_then(|out| String::from_utf8(out.stdout).ok())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty() && std::path::Path::new(s).is_dir());
                    let _ = tx.send(BgMessage::WallpaperDirPicked(picked, target_conn));
                });
            }
            MenuEventResult::ApplyWallpaperAnim => {
                self.sync_wallpaper_anim();
                self.tick_wallpaper_anim();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::ApplyFolderAccent => {
                self.sync_folder_accent();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
            }
            MenuEventResult::ApplyAllDesign => {
                self.text.set_font_scale_pct(self.menu.shell_config.font_scale);
                self.text.set_font_weight(self.menu.shell_config.font_weight);
                crate::icons::set_icon_scale_pct(self.menu.shell_config.icon_scale);
                crate::icons::set_app_icon_scale_pct(self.menu.shell_config.app_icon_scale);
                self.theme = load_effective_theme(&self.menu.shell_config);
                self.sync_wallpaper_anim();
                self.update_wallpaper_dims();
                self.reconfigure_all_bars();
                self.request_desktop_redraw();
                if let Some(ref mut mo) = self.menu_overlay {
                    mo.dirty = true;
                }
                self.redraw_menu();
                self.sync_mango_window_style();
                self.sync_folder_accent();
                let gi = self.menu.shell_config.window_gap_inner;
                let go = self.menu.shell_config.window_gap_outer;
                let br = self.menu.shell_config.border_radius;
                thread::spawn(move || apply_mango_geometry_config(gi, go, br));
            }
            MenuEventResult::RestoreMinimizedClients(ids) => {
                self.close_menu();
                self.restore_minimized_ids(ids);
            }
            MenuEventResult::MediaAction(act) => {
                let conn = self.menu.target_connector.clone();
                self.trigger_media_action(act, (!conn.is_empty()).then_some(conn.as_str()));
            }
            MenuEventResult::ActivateNotif(desktop_entry, app_name, summary) => {
                self.activate_notification(&desktop_entry, &app_name, &summary);
            }
            MenuEventResult::DesktopOpen(p) => {
                self.close_menu();
                self.prepare_desktop_launch();
                if let Some(ref d) = self.desktop {
                    d.state.open_selected_or_path(p.as_deref());
                }
            }
            MenuEventResult::DesktopCopy(p) => {
                self.close_menu();
                let changed = self
                    .desktop
                    .as_mut()
                    .map_or(false, |d| d.state.copy_selected(p.as_deref(), false));
                if changed {
                    self.request_desktop_redraw();
                }
            }
            MenuEventResult::DesktopCut(p) => {
                self.close_menu();
                let changed = self
                    .desktop
                    .as_mut()
                    .map_or(false, |d| d.state.copy_selected(p.as_deref(), true));
                if changed {
                    self.request_desktop_redraw();
                }
            }
            MenuEventResult::DesktopPaste(p) => {
                self.close_menu();
                let changed = self
                    .desktop
                    .as_mut()
                    .map_or(false, |d| d.state.paste_into(p.as_deref()));
                if changed {
                    self.request_desktop_redraw();
                }
            }
            MenuEventResult::DesktopOpenTerminal => {
                self.close_menu();
                self.prepare_desktop_launch();
                let dir = crate::desktop::desktop_dir();
                crate::system::spawn_detached(
                    "ghostty",
                    &[&format!("--working-directory={}", dir.to_string_lossy())],
                );
            }
            MenuEventResult::DesktopTrash(p) => {
                self.close_menu();
                if let Some(ref mut d) = self.desktop {
                    d.state.trash_selected(p.as_deref());
                }
            }
            MenuEventResult::DesktopEmptyTrash => {
                self.close_menu();
                crate::desktop::empty_trash();
            }
            MenuEventResult::DesktopNewFolder => {
                self.close_menu();
                if let Some(ref mut d) = self.desktop {
                    d.state.create_new_folder();
                    d.state.reload_entries();
                }
                self.request_desktop_redraw();
            }
            MenuEventResult::DesktopSortName => {
                self.close_menu();
                if let Some(ref mut d) = self.desktop {
                    d.state.sort_by_name();
                }
                self.request_desktop_redraw();
            }
            MenuEventResult::DesktopRefresh => {
                self.close_menu();
                if let Some(ref mut d) = self.desktop {
                    d.state.reload_entries();
                }
                self.request_desktop_redraw();
            }
        }
    }

    fn handle_socket_command(&mut self, raw: &str) {
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.is_empty() {
            return;
        }
        match parts[0] {
            "close" => {
                self.close_menu();
                self.close_capture();
            }
            "capture" => {
                self.open_capture(None);
            }
            "minimize" => {
                let cid = parts.get(1).and_then(|s| s.parse::<i64>().ok());
                self.minimize_keep_cursor(cid);
            }
            "restore-minimized" => {
                let cid = parts.get(1).and_then(|s| s.parse::<i64>().ok());
                self.restore_minimized_keep_cursor(cid);
            }
            "show-desktop" => {
                let conn = parts
                    .get(1)
                    .map(|s| (*s).to_string())
                    .or_else(|| {
                        self.monitors_data
                            .values()
                            .find(|m| m.active)
                            .map(|m| m.name.clone())
                    })
                    .or_else(|| self.bars.first().map(|b| b.connector.clone()));
                if let Some(c) = conn {
                    self.toggle_show_desktop(&c);
                }
            }
            "quit" => {
                self.stop_recording();
                self.close_capture();
                self.close_menu();
                self.stop.store(true, Ordering::Relaxed);
                self.loop_signal.stop();
            }
            "reload-theme" => {
                self.menu.current_wp = crate::system::get_current_wallpaper();
                self.theme = load_effective_theme(&self.menu.shell_config);
                self.recreate_wallpaper_dims();
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                self.request_desktop_redraw();
                if self.menu.shell_config.window_sync_bar {
                    self.sync_mango_window_style();
                }
                if self.menu.shell_config.folder_accent_from_wallpaper {
                    self.sync_folder_accent();
                }
                if self.menu_overlay.is_some() {
                    if let Some(ref mut mo) = self.menu_overlay {
                        mo.dirty = true;
                    }
                    self.redraw_menu();
                }
            }
            "refresh" => {
                let target = parts.get(1).copied().unwrap_or("all");
                self.request_status_refresh(target);
            }
            "media" if parts.len() >= 2 => {
                self.trigger_media_action(parts[1], None);
            }
            "session" if parts.len() >= 2 => match parts[1] {
                "save" => {
                    if let Ok(sess) = crate::session::save_current_session() {
                        self.menu.saved_session_summary =
                            Some(crate::session::session_summary(&sess));
                        self.menu.session_feedback = Some("Setup saved!".into());
                        if self.menu_overlay.is_some() {
                            self.redraw_menu();
                        }
                    }
                }
                "restore" => {
                    crate::session::restore_saved_session_async();
                }
                _ => {}
            },
            "ws-name" if parts.len() >= 3 => {
                let conn = parts[1];
                if let Ok(tag) = parts[2].parse::<i32>() {
                    let name = if parts.len() >= 4 {
                        parts[3..].join(" ")
                    } else {
                        String::new()
                    };
                    self.menu.shell_config.set_workspace_name(conn, tag, &name);
                    crate::system::save_shell_config(&self.menu.shell_config);
                    self.mark_all_bars_dirty();
                    self.redraw_dirty_bars();
                    if self.menu.kind == Some(MenuKind::Layout) {
                        self.menu.ws_name_input = self
                            .menu
                            .shell_config
                            .workspace_name(conn, self.menu.ws_edit_tag)
                            .unwrap_or("")
                            .to_string();
                        self.redraw_menu();
                    }
                }
            }
            "toggle" | "open" if parts.len() >= 2 => {
                let Some(kind) = MenuKind::from_str(parts[1]) else {
                    return;
                };
                if parts[0] == "toggle" && self.menu.kind == Some(kind) {
                    self.close_menu();
                } else {
                    self.open_menu(kind, parts.get(2).copied());
                }
            }
            _ => {}
        }
    }
}

impl CompositorHandler for AppState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let sid = surface.id().protocol_id();
        for bar in &mut self.bars {
            if bar.layer.wl_surface().id().protocol_id() == sid {
                bar.scale = new_factor.max(1);
                bar.dirty = true;
            }
        }
        self.redraw_dirty_bars();
        if let Some(ref mut co) = self.capture_overlay {
            if co.layer.wl_surface().id().protocol_id() == sid {
                co.state.scale = new_factor.max(1);
                co.dirty = true;
                self.redraw_capture();
            }
        }
        if let Some(ref mut d) = self.desktop {
            if d.layer.wl_surface().id().protocol_id() == sid {
                d.scale = new_factor.max(1);
                d.dirty = true;
                self.request_desktop_redraw();
            }
        }
        if let Some(ref mut mo) = self.menu_overlay {
            if mo.layer.wl_surface().id().protocol_id() == sid {
                mo.scale = new_factor.max(1);
                mo.dirty = true;
                self.redraw_menu();
            }
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        let sid = surface.id().protocol_id();
        if let Some(ref mut d) = self.desktop {
            if d.layer.wl_surface().id().protocol_id() == sid {
                d.frame_pending = false;
                d.frame_sent_at = None;
                if d.dirty {
                    self.redraw_desktop();
                }
                return;
            }
        }
        if let Some(ref mut co) = self.capture_overlay {
            if co.layer.wl_surface().id().protocol_id() == sid {
                co.frame_pending = false;
                co.frame_sent_at = None;
                if co.dirty {
                    self.redraw_capture();
                }
                return;
            }
        }
        let mut redraw_menu = false;
        let mut matched_menu = false;
        if let Some(ref mut mo) = self.menu_overlay {
            if mo.layer.wl_surface().id().protocol_id() == sid {
                matched_menu = true;
                mo.frame_pending = false;
                mo.frame_sent_at = None;
                redraw_menu = mo.dirty;
            }
        }
        if matched_menu {
            if redraw_menu {
                self.redraw_menu();
            }
            return;
        }
        let mut redraw_bars = false;
        let mut matched_bar = false;
        for bar in &mut self.bars {
            if bar.layer.wl_surface().id().protocol_id() == sid {
                matched_bar = true;
                bar.frame_pending = false;
                bar.frame_sent_at = None;
                redraw_bars = bar.dirty;
                break;
            }
        }
        if matched_bar {
            if redraw_bars {
                self.redraw_dirty_bars();
            }
            return;
        }
        for wa in &mut self.wallpaper_anims {
            if wa.layer.wl_surface().id().protocol_id() == sid {
                wa.frame_pending = false;
                wa.frame_sent_at = None;
                break;
            }
        }
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for AppState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let info = self.output_state.info(&output);
        let connector = info
            .as_ref()
            .and_then(|i| i.name.clone())
            .unwrap_or_else(|| format!("OUT-{}", output.id().protocol_id()));
        let scale = info.as_ref().map(|i| i.scale_factor.max(1)).unwrap_or(2);

        let Ok(pool) = SlotPool::new(3840 * 76 * 4 * 2, &self.shm_state) else {
            return;
        };
        let surf = self.compositor_state.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surf,
            Layer::Top,
            Some("mango-bar"),
            Some(&output),
        );
        let edge = self.menu.shell_config.bar_edge;
        let style = self.menu.shell_config.bar_style;
        let gap_outer = self.menu.shell_config.window_gap_outer;
        let goth_corners = self.menu.shell_config.goth_corners;
        let border_radius = self.menu.shell_config.border_radius;
        let auto_hide = self.menu.shell_config.bar_auto_hide;
        let thick = bar_thickness(
            edge,
            self.menu.shell_config.dock_size,
            self.menu.shell_config.widget_padding_v,
        );
        Self::apply_bar_surface_config(
            &layer,
            edge,
            thick,
            style,
            gap_outer,
            goth_corners,
            border_radius,
            auto_hide,
        );

        self.gamma.add_output(&output, qh);

        if self.menu.shell_config.wallpaper_anim_enabled {
            if let Some(scene) = self.active_anim_scene() {
                for &spec in scene.regions() {
                    self.create_wallpaper_anim_for_output(&output, &connector, spec);
                }
            }
        }
        self.create_wallpaper_dim_for_output(&output);

        let preferred_mon = crate::system::preferred_primary_monitor_from_config();
        let cur_desktop_conn = self.desktop.as_ref().map(|d| d.connector.clone());
        let want_desktop = match preferred_mon.as_deref() {
            Some(pref) => {
                connector == pref
                    || (!self.monitors_data.contains_key(pref) && self.desktop.is_none())
            }
            None => self.desktop.is_none(),
        };
        if want_desktop && cur_desktop_conn.as_deref() != Some(connector.as_str()) {
            if let Ok(dpool) = SlotPool::new(1024 * 1024, &self.shm_state) {
                let dsurf = self.compositor_state.create_surface(qh);
                let dlayer = self.layer_shell.create_layer_surface(
                    qh,
                    dsurf,
                    Layer::Bottom,
                    Some("mango-desktop"),
                    Some(&output),
                );
                dlayer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                dlayer.set_margin(0, 0, 0, 0);
                dlayer.set_exclusive_zone(-1);
                dlayer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                dlayer.set_size(0, 0);
                dlayer.commit();
                let mut dstate = DesktopState::new();
                dstate.set_bar_layout(edge, thick + (bar_float_margin(style, gap_outer) as u32));
                self.desktop = Some(DesktopOverlay {
                    output: output.clone(),
                    connector: connector.clone(),
                    layer: dlayer,
                    pool: dpool,
                    scale,
                    configured: false,
                    dirty: true,
                    state: dstate,
                    cached_canvas: None,
                    frame_pending: false,
                    frame_sent_at: None,
                });
            }
        }

        self.bars.push(BarSurface {
            output,
            connector,
            layer,
            pool,
            width: 0,
            height: thick,
            scale,
            configured: false,
            hits: Vec::new(),
            dock_items: Vec::new(),
            workspace_icons: std::collections::BTreeMap::new(),
            hover_idx: None,
            dirty: true,
            fullscreen_active: false,
            fullscreen_revealed: false,
            auto_hide_revealed: false,
            reveal_hide_at: None,
            trigger: None,
            frame_pending: false,
            frame_sent_at: None,
        });
        self.rebuild_all_docks();
        self.sync_fullscreen_triggers();
        self.sync_hot_corners();
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let oid = output.id().protocol_id();
        if let Some(info) = self.output_state.info(&output) {
            for bar in &mut self.bars {
                if bar.output.id().protocol_id() == oid {
                    if let Some(ref name) = info.name {
                        bar.connector = name.clone();
                    }
                    bar.scale = info.scale_factor.max(1);
                    bar.dirty = true;
                }
            }
            self.redraw_dirty_bars();
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let oid = output.id().protocol_id();
        self.gamma.remove_output(oid);
        self.bars.retain(|b| b.output.id().protocol_id() != oid);
        let mut i = 0;
        while i < self.wallpaper_anims.len() {
            if self.wallpaper_anims[i].output.id().protocol_id() == oid {
                let mut wa = self.wallpaper_anims.remove(i);
                if let Some(vp) = wa.viewport.take() {
                    vp.destroy();
                }
            } else {
                i += 1;
            }
        }
        let mut i = 0;
        while i < self.wallpaper_dims.len() {
            if self.wallpaper_dims[i].output.id().protocol_id() == oid {
                let mut wd = self.wallpaper_dims.remove(i);
                if let Some(b) = wd.buf.take() {
                    b.destroy();
                }
                wd.viewport.destroy();
            } else {
                i += 1;
            }
        }
        self.sync_hot_corners();
    }
}

impl LayerShellHandler for AppState {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let sid = layer.wl_surface().id().protocol_id();
        if let Some(ref mo) = self.menu_overlay {
            if mo.layer.wl_surface().id().protocol_id() == sid {
                self.close_menu();
                return;
            }
        }
        if self
            .backdrop_overlays
            .iter()
            .any(|bo| bo.layer.wl_surface().id().protocol_id() == sid)
        {
            self.close_menu();
            self.close_capture();
            return;
        }
        if let Some(ref co) = self.capture_overlay {
            if co.layer.wl_surface().id().protocol_id() == sid {
                self.close_capture();
                return;
            }
        }
        if let Some(ref d) = self.desktop {
            if d.layer.wl_surface().id().protocol_id() == sid {
                self.desktop = None;
                self.close_drag_ghost();
                return;
            }
        }
        if let Some(ref g) = self.drag_ghost {
            if g.layer.wl_surface().id().protocol_id() == sid {
                self.drag_ghost = None;
                return;
            }
        }
        for b in &mut self.bars {
            if b.trigger.as_ref().map(|t| t.layer.wl_surface().id().protocol_id()) == Some(sid) {
                b.trigger = None;
                return;
            }
        }
        if let Some(pos) = self
            .wallpaper_anims
            .iter()
            .position(|wa| wa.layer.wl_surface().id().protocol_id() == sid)
        {
            let mut wa = self.wallpaper_anims.remove(pos);
            if let Some(vp) = wa.viewport.take() {
                vp.destroy();
            }
            return;
        }
        if let Some(pos) = self
            .wallpaper_dims
            .iter()
            .position(|wd| wd.layer.wl_surface().id().protocol_id() == sid)
        {
            let mut wd = self.wallpaper_dims.remove(pos);
            if let Some(b) = wd.buf.take() {
                b.destroy();
            }
            wd.viewport.destroy();
            return;
        }
        self.hot_corners.retain(|hc| hc.layer.wl_surface().id().protocol_id() != sid);
        self.bars.retain(|b| b.layer.wl_surface().id().protocol_id() != sid);
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let sid = layer.wl_surface().id().protocol_id();
        let edge = self.menu.shell_config.bar_edge;
        let thick = bar_thickness(
            edge,
            self.menu.shell_config.dock_size,
            self.menu.shell_config.widget_padding_v,
        );
        for bar in &mut self.bars {
            if bar.layer.wl_surface().id().protocol_id() == sid {
                bar.width = if configure.new_size.0 > 0 {
                    configure.new_size.0
                } else if edge.is_vertical() {
                    thick
                } else {
                    bar.width
                };
                bar.height = if configure.new_size.1 > 0 {
                    configure.new_size.1
                } else if !edge.is_vertical() {
                    thick
                } else {
                    bar.height
                };
                bar.configured = true;
                bar.dirty = true;
                self.redraw_dirty_bars();
                return;
            }
            if let Some(ref mut tr) = bar.trigger {
                if tr.layer.wl_surface().id().protocol_id() == sid {
                    tr.width = configure.new_size.0.max(1);
                    tr.height = configure.new_size.1.max(2);
                    tr.configured = true;
                    Self::redraw_trigger(tr);
                    return;
                }
            }
        }
        for i in 0..self.wallpaper_anims.len() {
            if self.wallpaper_anims[i].layer.wl_surface().id().protocol_id() == sid {
                if configure.new_size.0 > 0 && configure.new_size.1 > 0 {
                    let wa = &mut self.wallpaper_anims[i];
                    if wa.log_w != configure.new_size.0 || wa.log_h != configure.new_size.1 {
                        wa.log_w = configure.new_size.0;
                        wa.log_h = configure.new_size.1;
                        if wa.buf_w != wa.log_w * wa.buf_scale
                            || wa.buf_h != wa.log_h * wa.buf_scale
                        {
                            wa.buf_scale = 1;
                            if wa.viewport.is_none() {
                                let qh = self.qh.clone();
                                wa.viewport = self
                                    .viewporter
                                    .as_ref()
                                    .map(|vp| vp.get_viewport(wa.layer.wl_surface(), &qh, ()));
                            }
                        }
                    }
                }
                self.wallpaper_anims[i].configured = true;
                self.tick_wallpaper_anim();
                return;
            }
        }
        for i in 0..self.wallpaper_dims.len() {
            if self.wallpaper_dims[i].layer.wl_surface().id().protocol_id() == sid {
                if configure.new_size.0 > 0 && configure.new_size.1 > 0 {
                    self.wallpaper_dims[i].width = configure.new_size.0;
                    self.wallpaper_dims[i].height = configure.new_size.1;
                }
                self.wallpaper_dims[i].configured = true;
                self.apply_wallpaper_dim_to_index(i, true);
                return;
            }
        }
        for hc in &mut self.hot_corners {
            if hc.layer.wl_surface().id().protocol_id() == sid {
                hc.width = configure.new_size.0.max(4);
                hc.height = configure.new_size.1.max(4);
                hc.configured = true;
                Self::redraw_hot_corner(hc);
                return;
            }
        }
        if let Some(ref mut co) = self.capture_overlay {
            if co.layer.wl_surface().id().protocol_id() == sid {
                if configure.new_size.0 > 0 && configure.new_size.1 > 0 {
                    co.state.width = configure.new_size.0;
                    co.state.height = configure.new_size.1;
                }
                co.configured = true;
                co.dirty = true;
                self.redraw_capture();
                return;
            }
        }
        if let Some(ref mut d) = self.desktop {
            if d.layer.wl_surface().id().protocol_id() == sid {
                if configure.new_size.0 > 0 && configure.new_size.1 > 0 {
                    d.state.width = configure.new_size.0;
                    d.state.height = configure.new_size.1;
                }
                d.configured = true;
                d.state.reload_entries();
                d.dirty = true;
                self.request_desktop_redraw();
                return;
            }
        }
        if let Some(ref mut g) = self.drag_ghost {
            if g.layer.wl_surface().id().protocol_id() == sid {
                g.configured = true;
                self.draw_drag_ghost();
                return;
            }
        }
        if let Some(ref mut mo) = self.menu_overlay {
            if mo.layer.wl_surface().id().protocol_id() == sid {
                mo.configured = true;
                mo.dirty = true;
                self.redraw_menu();
                return;
            }
        }
        for bo in &mut self.backdrop_overlays {
            if bo.layer.wl_surface().id().protocol_id() == sid {
                bo.width = configure.new_size.0.max(1);
                bo.height = configure.new_size.1.max(1);
                bo.configured = true;
                Self::redraw_backdrop(bo);
                return;
            }
        }
    }
}

impl ShmHandler for AppState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm_state
    }
}

impl SeatHandler for AppState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            if let Ok(kb) = self.seat_state.get_keyboard(qh, &seat, None) {
                self.keyboard = Some(kb);
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            let csurf = self.compositor_state.create_surface(qh);
            if let Ok(ptr) = self.seat_state.get_pointer_with_theme(
                qh,
                &seat,
                self.shm_state.wl_shm(),
                csurf,
                ThemeSpec::default(),
            ) {
                self.pointer = Some(ptr);
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(kb) = self.keyboard.take() {
                kb.release();
            }
        }
        if capability == Capability::Pointer {
            if let Some(ptr) = self.pointer.take() {
                ptr.pointer().release();
            }
        }
    }

    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}
}

impl KeyboardHandler for AppState {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _surface: &wl_surface::WlSurface,
        _serial: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        let name = keysym_to_name(event.keysym);
        if self.capture_overlay.is_some() {
            if name == "Escape" {
                self.close_capture();
            } else if name == "Return" || name == "KP_Enter" {
                if let Some(ref co) = self.capture_overlay {
                    let ev = co.state.build_execute_event();
                    self.handle_capture_event(ev);
                }
            }
            return;
        }
        if self.menu.kind.is_some() {
            let res = self
                .menu
                .handle_key(&name, event.utf8.as_deref(), &self.bg_tx);
            self.handle_menu_result(res);
            return;
        }
        if self.desktop.is_some() {
            let ctrl = self.desktop.as_ref().map_or(false, |d| d.state.ctrl_held);
            if ctrl {
                match event.keysym {
                    Keysym::c | Keysym::C => {
                        if let Some(ref mut d) = self.desktop {
                            if d.state.copy_selected(None, false) {
                                self.request_desktop_redraw();
                            }
                        }
                        return;
                    }
                    Keysym::x | Keysym::X => {
                        if let Some(ref mut d) = self.desktop {
                            if d.state.copy_selected(None, true) {
                                self.request_desktop_redraw();
                            }
                        }
                        return;
                    }
                    Keysym::v | Keysym::V => {
                        if let Some(ref mut d) = self.desktop {
                            if d.state.paste_into(None) {
                                self.request_desktop_redraw();
                            }
                        }
                        return;
                    }
                    Keysym::a | Keysym::A => {
                        if let Some(ref mut d) = self.desktop {
                            if d.state.select_all() {
                                self.request_desktop_redraw();
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            if name == "Escape" {
                if let Some(ref mut d) = self.desktop {
                    d.state.selected.clear();
                    let _ = d.state.cancel_drag();
                }
                self.close_drag_ghost();
                self.request_desktop_redraw();
            } else if name == "Return" || name == "KP_Enter" {
                self.prepare_desktop_launch();
                if let Some(ref d) = self.desktop {
                    d.state.open_selected_or_path(None);
                }
            } else if name == "Delete" {
                if let Some(ref mut d) = self.desktop {
                    d.state.trash_selected(None);
                }
            }
        }
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _layout: u32,
    ) {
        if let Some(ref mut d) = self.desktop {
            d.state.ctrl_held = modifiers.ctrl;
        }
    }
}

fn keysym_to_name(ks: Keysym) -> String {
    if ks == Keysym::Escape {
        "Escape".into()
    } else if ks == Keysym::Return {
        "Return".into()
    } else if ks == Keysym::KP_Enter {
        "KP_Enter".into()
    } else if ks == Keysym::Delete || ks == Keysym::KP_Delete {
        "Delete".into()
    } else if ks == Keysym::BackSpace {
        "BackSpace".into()
    } else if ks == Keysym::Down {
        "Down".into()
    } else if ks == Keysym::KP_Down {
        "KP_Down".into()
    } else if ks == Keysym::Up {
        "Up".into()
    } else if ks == Keysym::KP_Up {
        "KP_Up".into()
    } else if ks == Keysym::Left {
        "Left".into()
    } else if ks == Keysym::KP_Left {
        "KP_Left".into()
    } else if ks == Keysym::Right {
        "Right".into()
    } else if ks == Keysym::KP_Right {
        "KP_Right".into()
    } else if ks == Keysym::Page_Down {
        "Page_Down".into()
    } else if ks == Keysym::KP_Page_Down {
        "KP_Page_Down".into()
    } else if ks == Keysym::Page_Up {
        "Page_Up".into()
    } else if ks == Keysym::KP_Page_Up {
        "KP_Page_Up".into()
    } else {
        String::new()
    }
}

impl AppState {
    fn desired_cursor(&self) -> CursorIcon {
        match self.pointer_target {
            Some(PointerTarget::Bar(sid)) => {
                if self
                    .dock_drag
                    .as_ref()
                    .map_or(false, |d| d.dragging && d.bar_sid == sid)
                    || self
                        .ws_drag
                        .as_ref()
                        .map_or(false, |d| d.dragging && d.bar_sid == sid)
                {
                    CursorIcon::Grabbing
                } else if self
                    .bars
                    .iter()
                    .find(|b| b.layer.wl_surface().id().protocol_id() == sid)
                    .map_or(false, |b| b.hover_idx.is_some())
                {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
            Some(PointerTarget::Menu) => {
                if self.menu.hover_hit.is_some() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
            Some(PointerTarget::Desktop) => {
                if self.drag_ghost.is_some() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Default
                }
            }
            Some(PointerTarget::Capture) => CursorIcon::Crosshair,
            _ => CursorIcon::Default,
        }
    }

    fn activate_notification(&mut self, desktop_entry: &str, app_name: &str, summary: &str) {
        self.close_menu();
        if let Some(url) = crate::system::extract_first_url(summary) {
            let ulow = url.to_lowercase();
            if !ulow.contains("mail.google.com")
                && !ulow.contains("web.whatsapp.com")
                && !ulow.contains("calendar.google.com")
            {
                crate::system::spawn_detached("xdg-open", &[&url]);
                return;
            }
        }
        let combined_low = format!("{desktop_entry} {app_name} {summary}").to_lowercase();
        let pref = if combined_low.contains("mail.google") || combined_low.contains("gmail") {
            Some(("brave-mail.google.com__-default", "gmail-webapp"))
        } else if combined_low.contains("calendar.google")
            || combined_low.contains("google calendar")
            || combined_low.contains("google kalender")
        {
            Some(("brave-calendar.google.com__-default", "google-calendar-webapp"))
        } else if combined_low.contains("whatsapp") {
            Some(("brave-web.whatsapp.com__-default", "whatsapp-webapp"))
        } else if combined_low.contains("docs.google.com/spreadsheets")
            || combined_low.contains("google sheets")
        {
            Some(("brave-docs.google.com__spreadsheets-default", "google-sheets-webapp"))
        } else if combined_low.contains("docs.google.com/presentation")
            || combined_low.contains("google slides")
        {
            Some(("brave-docs.google.com__presentation-default", "google-slides-webapp"))
        } else if combined_low.contains("docs.google.com") || combined_low.contains("google docs") {
            Some(("brave-docs.google.com__document-default", "google-docs-webapp"))
        } else {
            None
        };
        let de_low = desktop_entry.trim().to_lowercase();
        let app_low = app_name.trim().to_lowercase();

        let matched_client = self
            .clients
            .iter()
            .find(|c| {
                let ca = c.appid.to_lowercase();
                if let Some((pref_aid, _)) = pref {
                    if ca == pref_aid {
                        return true;
                    }
                }
                if !de_low.is_empty() && (ca == de_low || ca.contains(&de_low)) {
                    return true;
                }
                false
            })
            .or_else(|| {
                if app_low.is_empty() {
                    return None;
                }
                self.clients.iter().find(|c| {
                    let ca = c.appid.to_lowercase();
                    let ct = c.title.to_lowercase();
                    ca == app_low || ca.contains(&app_low) || ct.contains(&app_low)
                })
            })
            .cloned();

        if let Some(c) = matched_client {
            if c.is_minimized {
                self.restore_minimized_keep_cursor(Some(c.id));
            } else {
                let cid = c.id;
                let mon = c.monitor.clone();
                let tag_opt = c.tags.first().copied();
                thread::spawn(move || {
                    if !mon.is_empty() {
                        mmsg_dispatch_sync(&[&format!("focusmon,{mon}")]);
                    }
                    if let Some(t) = tag_opt {
                        mmsg_dispatch_sync(&[&format!("view,{t}")]);
                    }
                    mmsg_dispatch_sync(&[&format!("focusid,{cid}")]);
                });
            }
            return;
        }

        let matched_app = self
            .menu
            .apps_cache
            .iter()
            .find(|a| {
                let did = a.desktop_id.to_lowercase();
                let an = a.name.to_lowercase();
                if let Some((_, pref_did)) = pref {
                    if did == pref_did {
                        return true;
                    }
                }
                (!de_low.is_empty() && did == de_low)
                    || (!app_low.is_empty() && (an == app_low || did == app_low))
            })
            .cloned();
        if let Some(app) = matched_app {
            launch_app(&app);
        }
    }

    fn activate_dock_item(&mut self, conn: &str, item: DockItem) {
        if self.menu.kind.is_some() {
            self.close_menu();
        }
        match item.state {
            DockState::Minimized => {
                if let Some(cid) = item.client_id {
                    self.restore_minimized_keep_cursor(Some(cid));
                }
            }
            DockState::Focused => {
                if let Some(cid) = item.client_id {
                    self.minimize_keep_cursor(Some(cid));
                }
            }
            DockState::Running => {
                if let Some(cid) = item.client_id {
                    let saved_pos = crate::system::get_cursor_pos();
                    let tx = self.bg_tx.clone();
                    let prev_active_mon = self
                        .monitors_data
                        .values()
                        .find(|m| m.active)
                        .map(|m| m.name.clone());
                    let tag_opt = item.tag;
                    let c_name = conn.to_string();
                    thread::spawn(move || {
                        if prev_active_mon.as_deref() != Some(c_name.as_str()) {
                            mmsg_dispatch_sync(&[&format!("focusmon,{c_name}")]);
                        }
                        if let Some(t) = tag_opt {
                            mmsg_dispatch_sync(&[&format!("view,{t}")]);
                        }
                        mmsg_dispatch_sync(&[&format!("focusid,{cid}")]);
                        Self::send_restore_cursor(&tx, saved_pos);
                    });
                }
            }
            DockState::Pinned => {
                if let Some(did) = item.desktop_id {
                    if let Some(app) = self
                        .menu
                        .apps_cache
                        .iter()
                        .find(|a| a.desktop_id.eq_ignore_ascii_case(&did))
                        .cloned()
                    {
                        let c_name = conn.to_string();
                        thread::spawn(move || {
                            mmsg_dispatch_sync(&[&format!("focusmon,{c_name}")]);
                            launch_app(&app);
                        });
                    }
                }
            }
        }
    }

    fn handle_dock_drag_motion(&mut self, bsid: u32, px: f32, py: f32) {
        let Some(ref mut drag) = self.dock_drag else {
            return;
        };
        if drag.bar_sid != bsid {
            return;
        }
        if !drag.dragging {
            let dist = ((px - drag.start_pos.0).powi(2) + (py - drag.start_pos.1).powi(2)).sqrt();
            if dist < 6.0 {
                return;
            }
            drag.dragging = true;
            self.mark_all_bars_dirty();
            self.redraw_dirty_bars();
        }
        let drag_conn = self
            .dock_drag
            .as_ref()
            .map(|d| d.connector.clone())
            .unwrap_or_default();
        let drag_is_pinned = self.dock_drag.as_ref().map_or(false, |d| d.item.is_pinned);
        let drag_cid = self.dock_drag.as_ref().and_then(|d| d.item.client_id);
        let drag_did = self.dock_drag.as_ref().and_then(|d| d.item.desktop_id.clone());
        let vertical = self.menu.shell_config.bar_edge.is_vertical();
        let coord = if vertical { py } else { px };

        let Some(bar) = self
            .bars
            .iter()
            .find(|b| b.layer.wl_surface().id().protocol_id() == bsid)
        else {
            return;
        };

        let mut group: Vec<(usize, f32, f32)> = Vec::new();
        for h in &bar.hits {
            if let PillAction::Dock(tdi) = h.action {
                if let Some(t) = bar.dock_items.get(tdi) {
                    let same_group = if drag_is_pinned {
                        t.is_pinned
                    } else {
                        !t.is_pinned && t.client_id.is_some()
                    };
                    if same_group {
                        let (s, e) = if vertical { (h.y, h.y + h.h) } else { (h.x, h.x + h.w) };
                        group.push((tdi, s, e));
                    }
                }
            }
        }
        if group.is_empty() {
            return;
        }
        let target_di = if coord < group[0].1 {
            group[0].0
        } else if coord > group[group.len() - 1].2 {
            group[group.len() - 1].0
        } else if let Some(&(tdi, _, _)) = group.iter().find(|&&(_, s, e)| coord >= s && coord <= e) {
            tdi
        } else {
            group
                .iter()
                .min_by(|a, b| {
                    let ma = (coord - 0.5 * (a.1 + a.2)).abs();
                    let mb = (coord - 0.5 * (b.1 + b.2)).abs();
                    ma.partial_cmp(&mb).unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|g| g.0)
                .unwrap_or(group[0].0)
        };

        let mut reordered_now = false;
        if drag_is_pinned {
            let Some(ref d_did) = drag_did else {
                return;
            };
            let Some(target_did) = bar.dock_items.get(target_di).and_then(|t| t.desktop_id.clone()) else {
                return;
            };
            if !target_did.eq_ignore_ascii_case(d_did) {
                let list = self.menu.shell_config.pinned_for_monitor_mut(&drag_conn);
                let from_p = list.iter().position(|p| p.eq_ignore_ascii_case(d_did));
                let to_p = list.iter().position(|p| p.eq_ignore_ascii_case(&target_did));
                if let (Some(fp), Some(tp)) = (from_p, to_p) {
                    if fp != tp {
                        let moved = list.remove(fp);
                        list.insert(tp, moved);
                        reordered_now = true;
                    }
                }
            }
        } else {
            let Some(d_cid) = drag_cid else {
                return;
            };
            let Some(target_cid) = bar.dock_items.get(target_di).and_then(|t| t.client_id) else {
                return;
            };
            if target_cid != d_cid {
                for item in &bar.dock_items {
                    if !item.is_pinned {
                        if let Some(cid) = item.client_id {
                            if !self.dock_unpinned_order.contains(&cid) {
                                self.dock_unpinned_order.push(cid);
                            }
                        }
                    }
                }
                let from_u = self.dock_unpinned_order.iter().position(|&id| id == d_cid);
                let to_u = self.dock_unpinned_order.iter().position(|&id| id == target_cid);
                if let (Some(fu), Some(tu)) = (from_u, to_u) {
                    if fu != tu {
                        let moved = self.dock_unpinned_order.remove(fu);
                        self.dock_unpinned_order.insert(tu, moved);
                        reordered_now = true;
                    }
                }
            }
        }

        if reordered_now {
            self.rebuild_all_docks();
            let new_idx = self
                .bars
                .iter()
                .find(|b| b.layer.wl_surface().id().protocol_id() == bsid)
                .and_then(|b| {
                    b.dock_items.iter().position(|t| {
                        if drag_is_pinned {
                            t.is_pinned
                                && if let Some(cid) = drag_cid {
                                    t.client_id == Some(cid)
                                } else {
                                    drag_did.as_deref().map_or(false, |dd| {
                                        t.desktop_id.as_deref().map_or(false, |td| td.eq_ignore_ascii_case(dd))
                                    })
                                }
                        } else {
                            !t.is_pinned && t.client_id == drag_cid
                        }
                    })
                });
            if let Some(ref mut drag) = self.dock_drag {
                drag.reordered = true;
                if let Some(ni) = new_idx {
                    drag.cur_idx = ni;
                }
            }
            self.redraw_dirty_bars();
        }
    }

    fn handle_ws_drag_motion(&mut self, bsid: u32, px: f32, py: f32) {
        let Some(ref mut drag) = self.ws_drag else {
            return;
        };
        if drag.bar_sid != bsid {
            return;
        }
        if !drag.dragging {
            let dist = ((px - drag.start_pos.0).powi(2) + (py - drag.start_pos.1).powi(2)).sqrt();
            if dist < 6.0 {
                return;
            }
            drag.dragging = true;
            self.mark_all_bars_dirty();
            self.redraw_dirty_bars();
        }
        let Some(drag_tag) = self.ws_drag.as_ref().map(|d| d.tag) else {
            return;
        };
        let vertical = self.menu.shell_config.bar_edge.is_vertical();
        let coord = if vertical { py } else { px };

        let Some(bar) = self
            .bars
            .iter()
            .find(|b| b.layer.wl_surface().id().protocol_id() == bsid)
        else {
            return;
        };

        let group: Vec<(i32, f32, f32)> = bar
            .hits
            .iter()
            .filter_map(|h| match h.action {
                PillAction::Workspace(tag) => {
                    let (s, e) = if vertical { (h.y, h.y + h.h) } else { (h.x, h.x + h.w) };
                    Some((tag, s, e))
                }
                _ => None,
            })
            .collect();
        if group.len() < 2 {
            return;
        }
        let Some(drag_idx) = group.iter().position(|&(tag, _, _)| tag == drag_tag) else {
            return;
        };
        let drag_w = (group[drag_idx].2 - group[drag_idx].1).max(1.0);

        // Require crossing half of min(drag_w, target_w) from the outer edge to prevent oscillation between variable-width pills
        let mut target_tag: Option<i32> = None;
        for &(t_tag, t_s, t_e) in group[drag_idx + 1..].iter().rev() {
            let threshold = t_e - drag_w.min((t_e - t_s).max(1.0)) * 0.5;
            if coord >= threshold {
                target_tag = Some(t_tag);
                break;
            }
        }
        if target_tag.is_none() {
            for &(t_tag, t_s, t_e) in &group[..drag_idx] {
                let threshold = t_s + drag_w.min((t_e - t_s).max(1.0)) * 0.5;
                if coord <= threshold {
                    target_tag = Some(t_tag);
                    break;
                }
            }
        }

        if let Some(t_tag) = target_tag {
            let reordered_now = if let Some(ref mut drag) = self.ws_drag {
                if let (Some(fp), Some(tp)) = (
                    drag.preview_order.iter().position(|&t| t == drag_tag),
                    drag.preview_order.iter().position(|&t| t == t_tag),
                ) {
                    if fp != tp {
                        let moved = drag.preview_order.remove(fp);
                        drag.preview_order.insert(tp, moved);
                        drag.reordered = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if reordered_now {
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
            }
        }
    }

    fn commit_workspace_reorder(&mut self, connector: &str, preview_order: &[i32]) {
        let Some(mon_snap) = self.monitors_data.get(connector).cloned() else {
            return;
        };
        let default_order = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        let orig_visible: Vec<i32> = collect_visible_tags(&mon_snap, &default_order)
            .into_iter()
            .map(|t| t.index)
            .collect();
        let target_visible: Vec<i32> = collect_visible_tags(&mon_snap, preview_order)
            .into_iter()
            .map(|t| t.index)
            .collect();
        let remap = crate::system::compute_workspace_remap(&orig_visible, &target_visible);
        if remap.is_empty() {
            return;
        }

        self.menu.shell_config.remap_workspace_names(connector, &remap);
        save_shell_config(&self.menu.shell_config);

        let prev_focused_mon = self
            .monitors_data
            .values()
            .find(|m| m.active)
            .map(|m| m.name.clone());

        let active_tags: Vec<i32> = mon_snap
            .tags
            .iter()
            .filter(|t| t.is_active)
            .map(|t| t.index)
            .collect();
        let mut new_active: Vec<i32> = Vec::with_capacity(active_tags.len());
        for &t in &active_tags {
            let mapped = remap.get(&t).copied().unwrap_or(t);
            if !new_active.contains(&mapped) {
                new_active.push(mapped);
            }
        }

        let mut client_moves: Vec<(i64, Vec<i32>)> = Vec::new();
        for c in &mut self.clients {
            if c.monitor != connector || c.is_global || c.tags.is_empty() {
                continue;
            }
            let mut new_tags = Vec::with_capacity(c.tags.len());
            for &t in &c.tags {
                let mapped = remap.get(&t).copied().unwrap_or(t);
                if !new_tags.contains(&mapped) {
                    new_tags.push(mapped);
                }
            }
            if new_tags != c.tags {
                c.tags = new_tags.clone();
                client_moves.push((c.id, new_tags));
            }
        }

        // Optimistically update local monitor tag state & show_desktop tracking to avoid UI flicker
        if let Some(mon_mut) = self.monitors_data.get_mut(connector) {
            let snap_tags = mon_mut.tags.clone();
            for (&old_t, &new_t) in &remap {
                if let (Some(src), Some(dst)) = (
                    snap_tags.iter().find(|t| t.index == old_t),
                    mon_mut.tags.iter_mut().find(|t| t.index == new_t),
                ) {
                    dst.is_active = src.is_active;
                    dst.is_urgent = src.is_urgent;
                    dst.client_count = src.client_count;
                    dst.layout = src.layout.clone();
                }
            }
        }
        if let Some((saved_tags, dt, was_floating, _)) = self.show_desktop_tags.get_mut(connector) {
            let _ = was_floating;
            for t in saved_tags.iter_mut() {
                *t = remap.get(t).copied().unwrap_or(*t);
            }
            *dt = remap.get(dt).copied().unwrap_or(*dt);
        }

        let conn = connector.to_string();
        thread::spawn(move || {
            mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
            for (cid, new_tags) in client_moves {
                if let Some(&first) = new_tags.first() {
                    mmsg_dispatch_sync(&[
                        &format!("tagsilent,{first}"),
                        &format!("client,{cid}"),
                    ]);
                    for &extra in &new_tags[1..] {
                        mmsg_dispatch_sync(&[
                            &format!("toggletag,{extra}"),
                            &format!("client,{cid}"),
                        ]);
                    }
                }
            }
            if !new_active.is_empty() && new_active != active_tags {
                mmsg_dispatch_sync(&[&format!("view,{},0", new_active[0])]);
                for &extra in &new_active[1..] {
                    mmsg_dispatch_sync(&[&format!("toggleview,{extra}")]);
                }
            }
            if let Some(pm) = prev_focused_mon {
                if pm != conn {
                    mmsg_dispatch_sync(&[&format!("focusmon,{pm}")]);
                }
            }
        });
    }

    fn sync_cursor(&mut self, conn: &Connection, force: bool) {
        let want = self.desired_cursor();
        if force || want != self.current_cursor {
            if let Some(ref ptr) = self.pointer {
                let _ = ptr.set_cursor(conn, want);
            }
            self.current_cursor = want;
        }
    }
}

impl PointerHandler for AppState {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for ev in events {
            let sid = ev.surface.id().protocol_id();
            match ev.kind {
                PointerEventKind::Enter { .. } => {
                    self.pointer_pos = (ev.position.0 as f32, ev.position.1 as f32);
                    if self.capture_overlay.as_ref().map(|c| c.layer.wl_surface().id().protocol_id()) == Some(sid) {
                        self.pointer_target = Some(PointerTarget::Capture);
                    } else if self.menu_overlay.as_ref().map(|m| m.layer.wl_surface().id().protocol_id()) == Some(sid) {
                        self.pointer_target = Some(PointerTarget::Menu);
                    } else if self.backdrop_overlays.iter().any(|b| b.layer.wl_surface().id().protocol_id() == sid) {
                        self.pointer_target = Some(PointerTarget::Backdrop);
                    } else if self.desktop.as_ref().map(|d| d.layer.wl_surface().id().protocol_id()) == Some(sid) {
                        self.pointer_target = Some(PointerTarget::Desktop);
                    } else if let Some(b) = self.bars.iter_mut().find(|b| b.layer.wl_surface().id().protocol_id() == sid) {
                        b.reveal_hide_at = None;
                        self.pointer_target = Some(PointerTarget::Bar(sid));
                    } else if let Some(b) = self.bars.iter_mut().find(|b| {
                        b.trigger
                            .as_ref()
                            .map(|t| t.layer.wl_surface().id().protocol_id())
                            == Some(sid)
                    }) {
                        b.reveal_hide_at = None;
                        let mut need_redraw_bars = false;
                        if b.fullscreen_active && !b.fullscreen_revealed {
                            b.fullscreen_revealed = true;
                            b.layer.set_layer(Layer::Overlay);
                            b.layer.commit();
                        }
                        if self.menu.shell_config.bar_auto_hide && !b.auto_hide_revealed {
                            b.auto_hide_revealed = true;
                            b.layer.set_layer(Layer::Overlay);
                            b.layer.commit();
                            b.dirty = true;
                            need_redraw_bars = true;
                        }
                        self.pointer_target = Some(PointerTarget::BarTrigger(b.connector.clone()));
                        if need_redraw_bars {
                            self.redraw_dirty_bars();
                        }
                    } else if let Some((connector, action)) = self
                        .hot_corners
                        .iter()
                        .find(|hc| hc.layer.wl_surface().id().protocol_id() == sid)
                        .map(|hc| (hc.connector.clone(), hc.action))
                    {
                        self.pointer_target = Some(PointerTarget::HotCorner);
                        if self.capture_overlay.is_none()
                            && self.last_hot_corner.elapsed() >= Duration::from_millis(550)
                        {
                            self.last_hot_corner = Instant::now();
                            self.trigger_hot_corner(&connector, action);
                        }
                    } else {
                        self.pointer_target = None;
                    }
                    self.update_hover();
                    self.sync_cursor(conn, true);
                }
                PointerEventKind::Leave { .. } => {
                    for b in &mut self.bars {
                        let is_bar = b.layer.wl_surface().id().protocol_id() == sid;
                        let is_trig = b
                            .trigger
                            .as_ref()
                            .map(|t| t.layer.wl_surface().id().protocol_id())
                            == Some(sid);
                        if is_bar {
                            if b.hover_idx.is_some() {
                                b.hover_idx = None;
                                b.dirty = true;
                            }
                            if (b.fullscreen_revealed
                                || (self.menu.shell_config.bar_auto_hide && b.auto_hide_revealed))
                                && self.menu.kind.is_none()
                                && self.dock_drag.is_none()
                                && self.ws_drag.is_none()
                            {
                                b.reveal_hide_at = Some(Instant::now() + Duration::from_millis(380));
                            }
                        } else if is_trig
                            && self.menu.shell_config.bar_auto_hide
                            && b.auto_hide_revealed
                            && self.menu.kind.is_none()
                        {
                            b.reveal_hide_at = Some(Instant::now() + Duration::from_millis(380));
                        }
                    }
                    self.redraw_dirty_bars();
                    if self.desktop.as_ref().map(|d| d.layer.wl_surface().id().protocol_id()) == Some(sid) {
                        if let Some(ref mut d) = self.desktop {
                            if d.state.hover_idx.is_some() {
                                d.state.hover_idx = None;
                                self.request_desktop_redraw();
                            }
                        }
                    }
                    if self.menu_overlay.as_ref().map(|m| m.layer.wl_surface().id().protocol_id()) == Some(sid) {
                        if self.menu.hover_hit.is_some() {
                            self.menu.hover_hit = None;
                            self.redraw_menu();
                        }
                        self.menu.stop_slider_drag();
                    }
                    self.pointer_target = None;
                }
                PointerEventKind::Motion { .. } => {
                    self.pointer_pos = (ev.position.0 as f32, ev.position.1 as f32);
                    match self.pointer_target {
                        Some(PointerTarget::Menu) if self.menu.is_dragging_slider() => {
                            let res = self.menu.apply_slider_pos(self.pointer_pos.0);
                            self.handle_menu_result(res);
                        }
                        Some(PointerTarget::Bar(bsid)) if self.dock_drag.is_some() => {
                            self.handle_dock_drag_motion(bsid, self.pointer_pos.0, self.pointer_pos.1);
                        }
                        Some(PointerTarget::Bar(bsid)) if self.ws_drag.is_some() => {
                            self.handle_ws_drag_motion(bsid, self.pointer_pos.0, self.pointer_pos.1);
                        }
                        Some(PointerTarget::Capture) => {
                            let need_redraw = self
                                .capture_overlay
                                .as_mut()
                                .map(|co| co.state.handle_motion(self.pointer_pos.0, self.pointer_pos.1))
                                .unwrap_or(false);
                            if need_redraw {
                                self.request_capture_redraw();
                            }
                        }
                        Some(PointerTarget::Desktop) => {
                            let need_redraw = self
                                .desktop
                                .as_mut()
                                .map(|d| d.state.handle_motion(self.pointer_pos.0, self.pointer_pos.1))
                                .unwrap_or(false);
                            self.sync_drag_ghost();
                            if need_redraw {
                                self.request_desktop_redraw();
                            }
                        }
                        _ => self.update_hover(),
                    }
                    self.sync_cursor(conn, false);
                }
                PointerEventKind::Press { button, .. } => {
                    let (px, py) = (ev.position.0 as f32, ev.position.1 as f32);
                    if let Some(target) = self.pointer_target.take() {
                        let restore_target = match target {
                            PointerTarget::Backdrop => {
                                self.close_menu();
                                self.close_capture();
                                None
                            }
                            PointerTarget::Capture => {
                                if let Some(ev_out) = self
                                    .capture_overlay
                                    .as_mut()
                                    .map(|co| co.state.handle_press(px, py, button == BTN_RIGHT))
                                {
                                    self.handle_capture_event(ev_out);
                                }
                                if self.capture_overlay.is_some() {
                                    Some(PointerTarget::Capture)
                                } else {
                                    None
                                }
                            }
                            PointerTarget::Desktop => {
                                if self.menu.kind.is_some() {
                                    self.close_menu();
                                }
                                let outcome = self
                                    .desktop
                                    .as_mut()
                                    .map(|d| d.state.handle_press(px, py, button == BTN_RIGHT))
                                    .unwrap_or(DesktopClickOutcome::None);
                                match outcome {
                                    DesktopClickOutcome::None => {}
                                    DesktopClickOutcome::Redraw => self.request_desktop_redraw(),
                                    DesktopClickOutcome::OpenContext(path_opt) => {
                                        self.request_desktop_redraw();
                                        self.menu.desktop_target_path = path_opt;
                                        self.desktop_menu_pos = Some((px.round() as i32, py.round() as i32));
                                        self.open_menu(MenuKind::DesktopContext, None);
                                    }
                                    DesktopClickOutcome::OpenEntry(path) => {
                                        self.prepare_desktop_launch();
                                        if let Some(ref d) = self.desktop {
                                            d.state.open_selected_or_path(Some(&path));
                                        }
                                        self.request_desktop_redraw();
                                    }
                                }
                                Some(PointerTarget::Desktop)
                            }
                            PointerTarget::Menu => {
                                let res = self.menu.handle_click(px, py, button == BTN_RIGHT, &self.bg_tx);
                                self.handle_menu_result(res);
                                if self.menu_overlay.is_some() {
                                    Some(PointerTarget::Menu)
                                } else {
                                    None
                                }
                            }
                            PointerTarget::BarTrigger(conn) => Some(PointerTarget::BarTrigger(conn)),
                            PointerTarget::HotCorner => Some(PointerTarget::HotCorner),
                            PointerTarget::Bar(bsid) => {
                                if self.capture_overlay.is_some() {
                                    self.close_capture();
                                }
                                if let Some(bar) = self.bars.iter().find(|b| b.layer.wl_surface().id().protocol_id() == bsid) {
                                    if let Some(hit) = bar.hits.iter().find(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h) {
                                        let act = hit.action.clone();
                                        let conn = bar.connector.clone();
                                        let left = button == BTN_LEFT;
                                        let right = button == BTN_RIGHT;
                                        let middle = button == BTN_MIDDLE;
                                        match act {
                                            PillAction::Capture if left => {
                                                self.open_capture(Some(&conn));
                                            }
                                            PillAction::StopRecording if left => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.stop_recording();
                                            }
                                            PillAction::MediaPrev if left => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.trigger_media_action("prev", Some(&conn));
                                            }
                                            PillAction::MediaPlayPause if left => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.trigger_media_action("play-pause", Some(&conn));
                                            }
                                            PillAction::MediaPlayPause if right => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.trigger_media_action("next", Some(&conn));
                                            }
                                            PillAction::MediaNext if left => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.trigger_media_action("next", Some(&conn));
                                            }
                                            PillAction::Workspace(tag) if left => {
                                                self.ws_drag = Some(WorkspaceDragState {
                                                    bar_sid: bsid,
                                                    connector: conn.clone(),
                                                    tag,
                                                    start_pos: (px, py),
                                                    preview_order: (1..=9).collect(),
                                                    dragging: false,
                                                    reordered: false,
                                                });
                                            }
                                            PillAction::Dock(di) => {
                                                if let Some(item) = bar.dock_items.get(di).cloned() {
                                                    if middle {
                                                        if self.menu.kind.is_some() {
                                                            self.close_menu();
                                                        }
                                                        if let Some(did) = item.desktop_id {
                                                            if let Some(app) = self
                                                                .menu
                                                                .apps_cache
                                                                .iter()
                                                                .find(|a| {
                                                                    a.desktop_id
                                                                        .eq_ignore_ascii_case(&did)
                                                                })
                                                                .cloned()
                                                            {
                                                                let c_name = conn.clone();
                                                                thread::spawn(move || {
                                                                    mmsg_dispatch_sync(&[&format!(
                                                                        "focusmon,{c_name}"
                                                                    )]);
                                                                    launch_app(&app);
                                                                });
                                                            }
                                                        }
                                                    } else if right {
                                                        self.menu.dock_target = Some(item);
                                                        self.open_menu(MenuKind::DockContext, Some(conn.as_str()));
                                                    } else if left {
                                                        self.dock_drag = Some(DockDragState {
                                                            bar_sid: bsid,
                                                            connector: conn.clone(),
                                                            item,
                                                            start_pos: (px, py),
                                                            cur_idx: di,
                                                            dragging: false,
                                                            reordered: false,
                                                        });
                                                    }
                                                }
                                            }
                                            other if left || right => {
                                                if let Some(kind_str) = handle_bar_click(&conn, &other, right) {
                                                    if let Some(tag_str) = kind_str.strip_prefix("workspace:") {
                                                        let tag = tag_str.parse::<i32>().unwrap_or(1).clamp(1, 9);
                                                        if self.menu.kind == Some(MenuKind::Layout)
                                                            && self.menu.layout_tab == crate::menu::LayoutTab::Workspaces
                                                            && self.menu.ws_edit_tag == tag
                                                            && self.menu.target_connector == conn
                                                        {
                                                            self.close_menu();
                                                        } else {
                                                            self.menu.layout_tab = crate::menu::LayoutTab::Workspaces;
                                                            self.menu.ws_edit_tag = tag;
                                                            self.menu.target_connector = conn.clone();
                                                            self.open_menu(MenuKind::Layout, Some(conn.as_str()));
                                                        }
                                                    } else if let Some(k) = MenuKind::from_str(&kind_str) {
                                                        if self.menu.kind == Some(k) {
                                                            self.close_menu();
                                                        } else {
                                                            if k == MenuKind::Layout {
                                                                self.menu.layout_tab = crate::menu::LayoutTab::Layouts;
                                                                if let Some(at) = self.monitors_data.get(&conn).and_then(|m| m.tags.iter().find(|t| t.is_active).map(|t| t.index)) {
                                                                    self.menu.ws_edit_tag = at;
                                                                }
                                                            }
                                                            self.menu.target_connector = conn.clone();
                                                            self.open_menu(k, Some(conn.as_str()));
                                                        }
                                                    }
                                                } else {
                                                    if self.menu.kind.is_some() {
                                                        self.close_menu();
                                                    }
                                                    match other {
                                                        PillAction::Audio if left => {
                                                            self.schedule_delayed_refresh("audio");
                                                        }
                                                        PillAction::PowerProfile if left => {
                                                            self.schedule_delayed_refresh("powerprofile");
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                    } else if self.menu.kind.is_some() {
                                        self.close_menu();
                                    }
                                }
                                Some(PointerTarget::Bar(bsid))
                            }
                        };
                        self.pointer_target = restore_target;
                    }
                    self.sync_cursor(conn, false);
                }
                PointerEventKind::Release { button, .. } => {
                    if button == BTN_LEFT {
                        if let Some(drag) = self.dock_drag.take() {
                            if !drag.dragging {
                                self.activate_dock_item(&drag.connector, drag.item);
                            } else {
                                if drag.reordered && drag.item.is_pinned {
                                    save_shell_config(&self.menu.shell_config);
                                }
                                self.mark_all_bars_dirty();
                                self.redraw_dirty_bars();
                            }
                        }
                        if let Some(drag) = self.ws_drag.take() {
                            if !drag.dragging {
                                if self.menu.kind.is_some() {
                                    self.close_menu();
                                }
                                focus_monitor_tag(&drag.connector, drag.tag);
                            } else {
                                if drag.reordered {
                                    self.commit_workspace_reorder(&drag.connector, &drag.preview_order);
                                    self.rebuild_all_docks();
                                }
                                self.mark_all_bars_dirty();
                                self.redraw_dirty_bars();
                            }
                        }
                        let was_slider_drag = self.menu.is_dragging_slider();
                        let was_blur_drag = self.menu.blur_dragging;
                        let was_border_drag = self.menu.border_hue_dragging;
                        let was_folder_hue_drag = self.menu.folder_accent_hue_dragging;
                        let was_geom_drag = self.menu.gap_inner_dragging
                            || self.menu.gap_outer_dragging
                            || self.menu.border_radius_dragging;
                        let was_outer_gap_drag = self.menu.gap_outer_dragging;
                        let was_radius_drag = self.menu.border_radius_dragging;
                        let was_svg_hue_drag = self.menu.svg_hue_dragging;
                        let was_bri_dirty = self.menu.brightness_dirty_apply;
                        let bri_pct = self.menu.brightness_pct;
                        self.menu.brightness_dirty_apply = false;
                        self.menu.stop_slider_drag();
                        if was_bri_dirty {
                            self.handle_menu_result(MenuEventResult::ApplyBrightness(bri_pct));
                        }
                        if was_svg_hue_drag {
                            let h = self.menu.svg_tint.hue;
                            let s = if self.menu.svg_tint.sat == 0 {
                                74
                            } else {
                                self.menu.svg_tint.sat
                            };
                            if self.menu.apply_svg_tint(h, s) {
                                self.handle_menu_result(MenuEventResult::ApplyTheme);
                            }
                        }
                        if was_slider_drag {
                            self.theme = load_effective_theme(&self.menu.shell_config);
                            self.request_desktop_redraw();
                        }
                        if was_blur_drag || (was_border_drag && self.menu.shell_config.window_sync_bar) {
                            self.sync_mango_window_style();
                        }
                        if was_folder_hue_drag {
                            self.sync_folder_accent();
                        }
                        if (was_outer_gap_drag && self.menu.shell_config.bar_style != BarStyle::Full)
                            || (was_radius_drag
                                && self.menu.shell_config.goth_corners
                                && self.menu.shell_config.bar_style == BarStyle::Full)
                        {
                            self.reconfigure_all_bars();
                        }
                        if was_geom_drag {
                            let gi = self.menu.shell_config.window_gap_inner;
                            let go = self.menu.shell_config.window_gap_outer;
                            let br = self.menu.shell_config.border_radius;
                            thread::spawn(move || apply_mango_geometry_config(gi, go, br));
                        }
                        let (px, py) = (ev.position.0 as f32, ev.position.1 as f32);
                        if matches!(self.pointer_target, Some(PointerTarget::Capture)) {
                            if let Some(ev_out) = self
                                .capture_overlay
                                .as_mut()
                                .map(|co| co.state.handle_release(px, py))
                            {
                                self.handle_capture_event(ev_out);
                            }
                        } else if matches!(self.pointer_target, Some(PointerTarget::Desktop)) {
                            self.close_drag_ghost();
                            let need_redraw = self
                                .desktop
                                .as_mut()
                                .map(|d| d.state.handle_release(px, py))
                                .unwrap_or(false);
                            if need_redraw {
                                self.request_desktop_redraw();
                            }
                        } else if self.drag_ghost.is_some() {
                            self.close_drag_ghost();
                            if let Some(ref mut d) = self.desktop {
                                if d.state.cancel_drag() {
                                    self.request_desktop_redraw();
                                }
                            }
                        }
                    }
                    self.sync_cursor(conn, false);
                }
                PointerEventKind::Axis { vertical, horizontal, .. } => {
                    let dy = if vertical.discrete != 0 {
                        vertical.discrete as f64 * 15.0
                    } else {
                        vertical.absolute
                    };
                    let dx = if horizontal.discrete != 0 {
                        horizontal.discrete as f64 * 15.0
                    } else {
                        horizontal.absolute
                    };
                    if dy.abs() > 0.001 || dx.abs() > 0.001 {
                        match self.pointer_target {
                            Some(PointerTarget::Menu) => {
                                if dy.abs() > 0.001 && self.menu.max_scroll > 0.0 {
                                    let step = (dy as f32 / 15.0) * 38.0;
                                    self.menu.scroll_y = (self.menu.scroll_y + step).clamp(0.0, self.menu.max_scroll);
                                    self.redraw_menu();
                                }
                            }
                            Some(PointerTarget::Bar(bsid)) => {
                                let (px, py) = self.pointer_pos;
                                let bar_info = self
                                    .bars
                                    .iter()
                                    .find(|b| b.layer.wl_surface().id().protocol_id() == bsid)
                                    .map(|bar| {
                                        let hit_act = bar
                                            .hits
                                            .iter()
                                            .find(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h)
                                            .map(|h| h.action.clone());
                                        (bar.connector.clone(), hit_act)
                                    });
                                if let Some((conn, hit_act)) = bar_info {
                                    let mut handled_pill = false;
                                    if dy.abs() > 0.001 {
                                        if let Some(ref act) = hit_act {
                                            if let Some(refresh_key) = handle_bar_scroll(act, dy) {
                                                self.schedule_delayed_refresh(refresh_key);
                                                handled_pill = true;
                                            }
                                        }
                                    }
                                    if !handled_pill {
                                        let delta = if dy.abs() > 0.001 { dy } else { dx };
                                        if self.last_ws_scroll.elapsed() > Duration::from_millis(250)
                                            || (self.ws_scroll_accum != 0.0
                                                && self.ws_scroll_accum.signum() != delta.signum())
                                        {
                                            self.ws_scroll_accum = 0.0;
                                        }
                                        self.ws_scroll_accum += delta;
                                        if self.ws_scroll_accum.abs() >= 12.0
                                            && self.last_ws_scroll.elapsed() >= Duration::from_millis(130)
                                        {
                                            let prev = self.ws_scroll_accum < 0.0;
                                            self.ws_scroll_accum = 0.0;
                                            self.last_ws_scroll = Instant::now();
                                            handle_bar_workspace_scroll(&conn, prev);
                                        }
                                    }
                                }
                            }
                            Some(PointerTarget::Backdrop)
                            | Some(PointerTarget::BarTrigger(_))
                            | Some(PointerTarget::HotCorner)
                            | Some(PointerTarget::Desktop)
                            | Some(PointerTarget::Capture)
                            | None => {}
                        }
                    }
                }
            }
        }
    }
}

impl AppState {
    fn update_hover(&mut self) {
        let (px, py) = self.pointer_pos;
        match self.pointer_target {
            Some(PointerTarget::Bar(bsid)) => {
                let mut changed = false;
                for b in &mut self.bars {
                    if b.layer.wl_surface().id().protocol_id() == bsid {
                        let nh = b.hits.iter().position(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h);
                        if b.hover_idx != nh {
                            b.hover_idx = nh;
                            b.dirty = true;
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.redraw_dirty_bars();
                }
            }
            Some(PointerTarget::Menu) => {
                let nh = self.menu.hits.iter().position(|h| px >= h.x && px <= h.x + h.w && py >= h.y && py <= h.y + h.h);
                if self.menu.hover_hit != nh {
                    self.menu.hover_hit = nh;
                    if let Some(idx) = nh.and_then(|i| self.menu.hits[i].list_idx) {
                        self.menu.selected_idx = idx;
                    }
                    self.redraw_menu();
                }
            }
            _ => {}
        }
    }

    fn schedule_delayed_refresh(&self, target: &'static str) {
        let tx = self.bg_tx.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            let val = match target {
                "audio" => Some(read_audio_label()),
                "powerprofile" => run_capture(&script_path("power-profile.sh"), &["status"]),
                "brightness" => run_capture(&script_path("brightness.sh"), &["get"]),
                "fan" => run_capture(&script_path("fan-status.sh"), &[]),
                _ => None,
            };
            if let Some(v) = val {
                if !v.is_empty() {
                    let _ = tx.send(BgMessage::BarStatus(target.to_string(), v));
                }
            }
        });
    }
}

impl ProvidesRegistryState for AppState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(AppState);
delegate_output!(AppState);
delegate_shm!(AppState);
delegate_seat!(AppState);
delegate_keyboard!(AppState);
delegate_pointer!(AppState);
delegate_layer!(AppState);
delegate_registry!(AppState);

impl wayland_client::Dispatch<ZwlrGammaControlManagerV1, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrGammaControlManagerV1,
        _event: zwlr_gamma_control_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwlrVirtualPointerManagerV1, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrVirtualPointerManagerV1,
        _event: zwlr_virtual_pointer_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwlrVirtualPointerV1, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrVirtualPointerV1,
        _event: zwlr_virtual_pointer_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<ZwlrGammaControlV1, u32> for AppState {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        oid: &u32,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => {
                state.gamma.on_gamma_size(*oid, size);
            }
            zwlr_gamma_control_v1::Event::Failed => {
                state.gamma.on_failed(*oid);
            }
            _ => {}
        }
    }
}

impl wayland_client::Dispatch<ZwlrScreencopyManagerV1, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &ZwlrScreencopyManagerV1,
        _event: zwlr_screencopy_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<wl_buffer::WlBuffer, ScreencopyBufData> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_buffer::WlBuffer,
        _event: wl_buffer::Event,
        _data: &ScreencopyBufData,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<wl_buffer::WlBuffer, SinglePixelBufData> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &wl_buffer::WlBuffer,
        _event: wl_buffer::Event,
        _data: &SinglePixelBufData,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewporter, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewporter,
        _event: wp_viewporter::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpViewport, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &WpViewport,
        _event: wp_viewport::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl wayland_client::Dispatch<WpSinglePixelBufferManagerV1, ()> for AppState {
    fn event(
        _state: &mut Self,
        _proxy: &WpSinglePixelBufferManagerV1,
        _event: wp_single_pixel_buffer_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl AppState {
    fn abort_menu_capture_and_open(&mut self, cap: PendingMenuCapture) {
        cap.frame.destroy();
        self.menu.blur_backdrop = None;
        self.finish_open_menu(
            cap.kind,
            cap.saved_desktop_pos,
            Some(cap.target_output),
            cap.w,
            cap.h,
            cap.scale,
        );
    }

    fn submit_screencopy_copy(&mut self, gen_id: u64) {
        let qh = self.qh.clone();
        let Some(ref mut cap) = self.pending_menu_capture else {
            return;
        };
        if cap.gen_id != gen_id || cap.copied {
            return;
        }
        let Some(fmt) = cap.buf_format else {
            if let Some(cap) = self.pending_menu_capture.take() {
                self.abort_menu_capture_and_open(cap);
            }
            return;
        };
        let size = (cap.buf_stride as usize).saturating_mul(cap.buf_h as usize);
        if size == 0 {
            return;
        }
        if let Ok(mut pool) = RawPool::new(size, &self.shm_state) {
            let wb = pool.create_buffer(
                0,
                cap.buf_w as i32,
                cap.buf_h as i32,
                cap.buf_stride as i32,
                fmt,
                ScreencopyBufData,
                &qh,
            );
            cap.frame.copy(&wb);
            cap.raw_pool = Some(pool);
            cap.wl_buf = Some(wb);
            cap.copied = true;
        } else if let Some(cap) = self.pending_menu_capture.take() {
            self.abort_menu_capture_and_open(cap);
        }
    }
}

impl wayland_client::Dispatch<ZwlrScreencopyFrameV1, u64> for AppState {
    fn event(
        state: &mut Self,
        proxy: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        gen_id: &u64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if state.pending_menu_capture.as_ref().map(|p| p.gen_id) != Some(*gen_id) {
            if matches!(
                event,
                zwlr_screencopy_frame_v1::Event::Ready { .. }
                    | zwlr_screencopy_frame_v1::Event::Failed
            ) {
                proxy.destroy();
            }
            return;
        }
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format,
                width,
                height,
                stride,
            } => {
                if let WEnum::Value(fmt) = format {
                    if matches!(
                        fmt,
                        wl_shm::Format::Argb8888
                            | wl_shm::Format::Xrgb8888
                            | wl_shm::Format::Abgr8888
                            | wl_shm::Format::Xbgr8888
                    ) {
                        if let Some(ref mut cap) = state.pending_menu_capture {
                            if cap.buf_format.is_none() {
                                cap.buf_format = Some(fmt);
                                cap.buf_w = width;
                                cap.buf_h = height;
                                cap.buf_stride = stride;
                            }
                        }
                    }
                }
                if proxy.version() < 3 {
                    let has_fmt = state
                        .pending_menu_capture
                        .as_ref()
                        .and_then(|c| c.buf_format)
                        .is_some();
                    if has_fmt {
                        state.submit_screencopy_copy(*gen_id);
                    }
                }
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => {
                state.submit_screencopy_copy(*gen_id);
            }
            zwlr_screencopy_frame_v1::Event::Flags { flags } => {
                if let WEnum::Value(fl) = flags {
                    if fl.contains(zwlr_screencopy_frame_v1::Flags::YInvert) {
                        if let Some(ref mut cap) = state.pending_menu_capture {
                            cap.y_invert = true;
                        }
                    }
                }
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => {
                let Some(mut cap) = state.pending_menu_capture.take() else {
                    proxy.destroy();
                    return;
                };
                let backdrop = if let (Some(fmt), Some(pool)) = (cap.buf_format, cap.raw_pool.as_mut()) {
                    MenuBlurBackdrop::from_shm_capture(
                        pool.mmap(),
                        cap.buf_w,
                        cap.buf_h,
                        cap.buf_stride,
                        fmt,
                        cap.y_invert,
                        cap.cap_w,
                        cap.cap_h,
                        state.menu.shell_config.blur_strength,
                    )
                } else {
                    None
                };
                if let Some(wb) = cap.wl_buf.take() {
                    wb.destroy();
                }
                cap.frame.destroy();
                drop(cap.raw_pool.take());
                state.menu.blur_backdrop = backdrop;
                state.finish_open_menu(
                    cap.kind,
                    cap.saved_desktop_pos,
                    Some(cap.target_output),
                    cap.w,
                    cap.h,
                    cap.scale,
                );
            }
            zwlr_screencopy_frame_v1::Event::Failed => {
                let Some(mut cap) = state.pending_menu_capture.take() else {
                    proxy.destroy();
                    return;
                };
                if let Some(wb) = cap.wl_buf.take() {
                    wb.destroy();
                }
                cap.frame.destroy();
                drop(cap.raw_pool.take());
                state.menu.blur_backdrop = None;
                state.finish_open_menu(
                    cap.kind,
                    cap.saved_desktop_pos,
                    Some(cap.target_output),
                    cap.w,
                    cap.h,
                    cap.scale,
                );
            }
            _ => {}
        }
    }
}

fn bind_socket_listener() -> (PathBuf, UnixListener) {
    let sock_path = AppState::sock_path();
    let _ = std::fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).expect("UnixListener bind mango-shell.sock");
    let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);
    (sock_path, listener)
}

fn start_monitor_watcher(bg_tx: CalloopSender<BgMessage>, stop: Arc<AtomicBool>, watch_child: Arc<Mutex<Option<Child>>>) {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let mut child = match Command::new("mmsg")
                .args(["watch", "all-monitors"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => c,
                Err(_) => {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            };
            let stdout = child.stdout.take();
            if let Ok(mut g) = watch_child.lock() {
                *g = Some(child);
            }
            if let Some(out) = stdout {
                for line_res in BufReader::new(out).lines() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(line) = line_res else { break };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(resp) = serde_json::from_str::<AllMonitorsStream>(trimmed) {
                        let _ = bg_tx.send(BgMessage::MonitorUpdate(resp.monitors));
                    }
                }
            }
            if let Ok(mut g) = watch_child.lock() {
                if let Some(mut ch) = g.take() {
                    let _ = ch.kill();
                    let _ = ch.wait();
                }
            }
            if !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(500));
            }
        }
    });
}

fn handle_bg_message(msg: BgMessage, state: &mut AppState) {
    match msg {
        BgMessage::MonitorUpdate(mons) => {
            let prev_sd_len = state.show_desktop_tags.len();
            let mut any_changed = false;
            for m in mons {
                state.show_desktop_tags.retain(|conn, (_, dt, _, created_at)| {
                    if conn != &m.name || created_at.elapsed() < Duration::from_millis(450) {
                        return true;
                    }
                    let on_dt = m.tags.iter().filter(|t| t.is_active).collect::<Vec<_>>();
                    on_dt.len() == 1 && on_dt[0].index == *dt && on_dt[0].client_count == 0
                });
                let changed = state.monitors_data.get(&m.name) != Some(&m);
                if changed {
                    any_changed = true;
                    for b in &mut state.bars {
                        if b.connector == m.name {
                            b.dirty = true;
                        }
                    }
                    state.monitors_data.insert(m.name.clone(), m);
                }
            }
            if any_changed || state.show_desktop_tags.len() != prev_sd_len {
                if any_changed && state.menu.kind == Some(MenuKind::Display) {
                    let mut mons_vec: Vec<_> = state.monitors_data.values().cloned().collect();
                    mons_vec.sort_by(|a, b| a.x.cmp(&b.x).then_with(|| a.name.cmp(&b.name)));
                    state.menu.monitors_list = mons_vec;
                    state.redraw_menu();
                }
                state.rebuild_all_docks();
                state.sync_fullscreen_triggers();
                state.sync_hot_corners();
                state.redraw_dirty_bars();
            }
        }
        BgMessage::ClientsUpdate(clients) => {
            let geom_changed = clients.iter().any(|nc| {
                state.clients.iter().any(|oc| {
                    oc.id == nc.id
                        && (oc.x != nc.x
                            || oc.y != nc.y
                            || oc.width != nc.width
                            || oc.height != nc.height)
                })
            });
            if geom_changed {
                state.anim_pause_until = Instant::now() + Duration::from_millis(180);
            }
            if !crate::system::has_local_mail_config() {
                if let Some(gm) = clients
                    .iter()
                    .find(|c| c.appid.eq_ignore_ascii_case("brave-mail.google.com__-default"))
                {
                    if let Some(cur) = crate::system::parse_gmail_unread_from_title(&gm.title) {
                        if let Some(prev) = state.last_gmail_title_unread {
                            if cur > prev {
                                let diff = cur - prev;
                                let body = if diff == 1 {
                                    "1 new unread email in inbox".to_string()
                                } else {
                                    format!("{diff} new unread emails in inbox")
                                };
                                crate::system::send_desktop_notification(
                                    "Gmail",
                                    "gmail-webapp",
                                    "New Email",
                                    &body,
                                );
                                let tx = state.bg_tx.clone();
                                thread::spawn(move || {
                                    thread::sleep(Duration::from_millis(250));
                                    let _ = tx.send(BgMessage::NotifSummary(
                                        is_dnd_enabled(),
                                        crate::system::list_mako_history().len(),
                                    ));
                                });
                            }
                        }
                        state.last_gmail_title_unread = Some(cur);
                    }
                }
            }
            let prev_bar_media: Vec<(String, Option<(String, bool)>)> =
                if state.media_players.is_empty() {
                    Vec::new()
                } else {
                    state
                        .bars
                        .iter()
                        .map(|b| {
                            let m = select_media_for_monitor(
                                &state.media_players,
                                &state.clients,
                                &b.connector,
                                state
                                    .last_media_per_monitor
                                    .get(&b.connector)
                                    .map(|s| s.as_str()),
                            )
                            .map(|m| (m.bus_name.clone(), m.playing));
                            (b.connector.clone(), m)
                        })
                        .collect()
                };
            state.seen_brave_ids.retain(|id| clients.iter().any(|c| c.id == *id));
            for c in &clients {
                if matches!(c.appid.as_str(), "brave-origin" | "brave-browser")
                    && !state.seen_brave_ids.contains(&c.id)
                {
                    state.seen_brave_ids.insert(c.id);
                    if !c.is_maximized
                        && !c.is_fullscreen
                        && !c.is_minimized
                        && !c.is_floating
                        && !c.title.contains("Picture-in-Picture")
                        && !c.title.contains("Bild-im-Bild")
                    {
                        mmsg_dispatch(&[&format!("togglemaximizescreen,client,{}", c.id)]);
                    }
                }
            }
            state.clients = clients;
            if !prev_bar_media.is_empty() {
                let mut media_changed_any = false;
                for (idx, (conn, prev_m)) in prev_bar_media.iter().enumerate() {
                    let new_m = select_media_for_monitor(
                        &state.media_players,
                        &state.clients,
                        conn,
                        state
                            .last_media_per_monitor
                            .get(conn)
                            .map(|s| s.as_str()),
                    )
                    .map(|m| (m.bus_name.clone(), m.playing));
                    if &new_m != prev_m {
                        if let Some(b) = state.bars.get_mut(idx) {
                            b.dirty = true;
                        }
                        media_changed_any = true;
                    }
                }
                if media_changed_any && state.menu.kind == Some(MenuKind::Calendar) {
                    state.menu.media = state.media_for_monitor(&state.menu.target_connector);
                    state.redraw_menu();
                }
            }
            state.rebuild_all_docks();
            state.sync_fullscreen_triggers();
            state.redraw_dirty_bars();
        }
        BgMessage::NotifSummary(dnd, count) => {
            let mut changed = false;
            if state.status.dnd_enabled != dnd {
                state.status.dnd_enabled = dnd;
                changed = true;
            }
            if state.status.notif_count != count {
                state.status.notif_count = count;
                changed = true;
                if state.menu.kind == Some(MenuKind::Calendar) {
                    state.menu.dnd_enabled = dnd;
                    state.menu.notifs = crate::system::list_mako_history();
                    state.redraw_menu();
                }
            }
            if changed {
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
        }
        BgMessage::MailChecked(res) => {
            if !res.new_items.is_empty() {
                for item in &res.new_items {
                    crate::system::send_desktop_notification(
                        "Gmail",
                        "gmail-webapp",
                        &item.from,
                        &item.subject,
                    );
                }
                let tx = state.bg_tx.clone();
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(250));
                    let _ = tx.send(BgMessage::NotifSummary(
                        is_dnd_enabled(),
                        crate::system::list_mako_history().len(),
                    ));
                });
            }
        }
        BgMessage::DesktopChanged => {
            if let Some(ref mut d) = state.desktop {
                d.state.reload_entries();
            }
            state.request_desktop_redraw();
        }
        BgMessage::BarStatus(key, val) => {
            let mut changed = false;
            let mut caps_changed = false;
            match key.as_str() {
                "fan" => {
                    let k12 = std::path::Path::new(crate::system::K12_DEV).is_dir();
                    let avail = k12 || (!val.contains('—') && !val.trim().is_empty());
                    if state.status.has_fan != avail {
                        state.status.has_fan = avail;
                        if !k12 {
                            state.menu.hw_caps.has_hwmon_fan = avail;
                        }
                        changed = true;
                        caps_changed = true;
                    }
                    if state.status.fan != val {
                        state.status.fan = val;
                        changed = true;
                    }
                }
                "powerprofile" => {
                    let norm = val.replace('⚡', "◆");
                    let avail = !norm.contains('—') && !norm.contains('?');
                    if state.status.has_power_profiles != avail {
                        state.status.has_power_profiles = avail;
                        state.menu.hw_caps.has_power_profiles = avail;
                        changed = true;
                        caps_changed = true;
                    }
                    if state.status.powerprofile != norm {
                        state.status.powerprofile = norm;
                        changed = true;
                    }
                }
                "brightness" => {
                    let avail = val.contains('%') || crate::system::has_internal_backlight();
                    if state.status.has_brightness != avail {
                        state.status.has_brightness = avail;
                        state.menu.hw_caps.has_brightness = avail;
                        changed = true;
                        caps_changed = true;
                    }
                    if let Some(pct) = val
                        .split_whitespace()
                        .find_map(|tok| tok.strip_suffix('%').and_then(|s| s.parse::<u8>().ok()))
                    {
                        state.menu.brightness_pct = pct.clamp(10, 100);
                    }
                    if state.status.brightness != val {
                        state.status.brightness = val;
                        changed = true;
                    }
                }
                "audio" => {
                    if state.status.audio != val {
                        state.status.audio = val;
                        changed = true;
                    }
                }
                _ => {}
            }
            if changed {
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
                if caps_changed && state.menu.kind.is_some() {
                    state.redraw_menu();
                }
            }
        }
        BgMessage::NetworkBarStatus(net) => {
            if state.status.network != net {
                state.status.network = net;
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
        }
        BgMessage::NetworkStateLoaded(st) => {
            state.menu.network_busy = false;
            state.status.network = crate::system::BarNetworkStatus {
                kind: st.kind,
                wifi_enabled: st.wifi_enabled,
                signal: st.signal,
                label: st.active_name.clone(),
                vpn_active: st.vpn_name.is_some(),
            };
            state.menu.network_state = st;
            state.mark_all_bars_dirty();
            state.redraw_dirty_bars();
            if state.menu.kind == Some(MenuKind::Network) {
                state.redraw_menu();
            }
        }
        BgMessage::NetworkActionDone(res, st) => {
            state.menu.network_busy = false;
            match res {
                Ok(()) => {
                    state.menu.net_pw_ssid = None;
                    state.menu.net_pw_input.clear();
                    state.menu.network_status_msg = None;
                }
                Err(err) => {
                    state.menu.network_status_msg = Some(err);
                }
            }
            state.status.network = crate::system::BarNetworkStatus {
                kind: st.kind,
                wifi_enabled: st.wifi_enabled,
                signal: st.signal,
                label: st.active_name.clone(),
                vpn_active: st.vpn_name.is_some(),
            };
            state.menu.network_state = st;
            state.mark_all_bars_dirty();
            state.redraw_dirty_bars();
            if state.menu.kind == Some(MenuKind::Network) {
                state.redraw_menu();
            }
        }
        BgMessage::MediaPlayers(players) => {
            for p in &players {
                if p.playing {
                    if let Some(c) = match_media_player_client(p, &state.clients) {
                        if !c.monitor.is_empty() {
                            state
                                .last_media_per_monitor
                                .insert(c.monitor.clone(), p.bus_name.clone());
                        }
                    }
                }
            }
            if state.media_players != players {
                state.media_players = players;
                if state.menu.kind == Some(MenuKind::Calendar) {
                    state.menu.media = state.media_for_monitor(&state.menu.target_connector);
                    state.redraw_menu();
                }
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
        }
        BgMessage::CalendarEvents(evs) => {
            state.menu.cal_events = evs;
            state.menu.cal_loading = false;
            state.evaluate_calendar_alerts();
            if state.menu.kind == Some(MenuKind::Calendar) {
                state.redraw_menu();
            }
        }
        BgMessage::ThumbLoaded(gen_id, path, thumb) => {
            if state.menu.kind != Some(MenuKind::Wallpaper) || gen_id != state.menu.thumb_gen {
                return;
            }
            state.menu.thumbs_pending.remove(&path);
            state.menu.thumbs.insert(path, thumb);
            if state.menu.thumbs.len() <= 8
                || state.menu.thumbs.len() % 4 == 0
                || state.menu.thumbs_pending.is_empty()
            {
                state.redraw_menu();
            }
        }
        BgMessage::WallpaperDirPicked(picked, target_conn) => {
            if let Some(dir) = picked {
                crate::system::set_custom_wallpaper_dir(Some(&dir));
                state.menu.thumbs.clear();
                state.menu.thumbs_pending.clear();
                state.open_menu(MenuKind::Wallpaper, target_conn.as_deref());
            }
        }
        BgMessage::FolderIconsUpdated => {
            state.menu.icon_resolver.clear_cache();
            state.mark_all_bars_dirty();
            state.redraw_dirty_bars();
            state.request_desktop_redraw();
            if let Some(ref mut mo) = state.menu_overlay {
                mo.dirty = true;
            }
            state.redraw_menu();
        }
        BgMessage::FanChanged => {
            state.menu.fan_busy = false;
            state.menu.fan_state = read_fan_state();
            state.request_status_refresh("fan");
            if state.menu.kind == Some(MenuKind::Fan) {
                state.redraw_menu();
            }
        }
        BgMessage::RedrawMenu => {
            state.redraw_menu();
        }
        BgMessage::RestoreCursorPos(cx, cy) => {
            state.warp_cursor_to(cx, cy);
        }
    }
}

fn main() {
    unsafe {
        mallopt(M_ARENA_MAX, 2);
    }
    let conn = Connection::connect_to_env().expect("Wayland connection failed");
    let (globals, event_queue) = registry_queue_init(&conn).expect("registry_queue_init failed");
    let qh = event_queue.handle();

    let mut event_loop: EventLoop<AppState> = EventLoop::try_new().expect("EventLoop failed");
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    let (ev_tx, ev_rx) = channel::channel::<AppEvent>();
    let (bg_tx, bg_rx) = channel::channel::<BgMessage>();
    let stop = Arc::new(AtomicBool::new(false));
    let watch_mon_child = Arc::new(Mutex::new(None));

    let (sock_path, sock_listener) = bind_socket_listener();
    start_monitor_watcher(bg_tx.clone(), Arc::clone(&stop), Arc::clone(&watch_mon_child));
    start_desktop_watcher(bg_tx.clone(), Arc::clone(&stop));

    let min_tracker = MinimizePositionTracker::new();
    min_tracker.start(bg_tx.clone());

    let mut initial_monitors = HashMap::new();
    for m in get_all_monitors() {
        initial_monitors.insert(m.name.clone(), m);
    }
    let initial_clients = get_all_clients();

    let hw_caps = crate::system::detect_hardware_capabilities();
    let mut menu_state = MenuState::new();
    menu_state.hw_caps = hw_caps;
    menu_state.current_wp = crate::system::get_current_wallpaper();
    menu_state.apps_cache = load_desktop_apps();
    let night_en = menu_state.shell_config.night_light_enabled;
    let night_tk = menu_state.shell_config.night_light_temp;
    let gamma = GammaManager::bind(&globals, &qh, night_en, night_tk);
    let vpointer_mgr = globals
        .bind::<ZwlrVirtualPointerManagerV1, _, _>(&qh, 1..=2, ())
        .ok();
    let vpointer = vpointer_mgr
        .as_ref()
        .map(|mgr| mgr.create_virtual_pointer(None, &qh, ()));
    let screencopy_mgr = globals
        .bind::<ZwlrScreencopyManagerV1, _, _>(&qh, 1..=3, ())
        .ok();
    let viewporter = globals
        .bind::<WpViewporter, _, _>(&qh, 1..=1, ())
        .ok();
    let single_pixel_mgr = globals
        .bind::<WpSinglePixelBufferManagerV1, _, _>(&qh, 1..=1, ())
        .ok();

    let mut init_status = BarSharedStatus::default();
    init_status.dnd_enabled = is_dnd_enabled();
    init_status.notif_count = crate::system::list_mako_history().len();
    init_status.night_light_enabled = night_en;
    init_status.has_brightness = hw_caps.has_brightness;
    init_status.has_power_profiles = hw_caps.has_power_profiles;
    init_status.has_fan = hw_caps.has_fan();

    let init_today = chrono::Local::now().date_naive();
    let init_cal_keys = crate::system::load_cal_notified_keys(init_today);
    let init_gmail_unread = initial_clients
        .iter()
        .find(|c| c.appid.eq_ignore_ascii_case("brave-mail.google.com__-default"))
        .and_then(|c| crate::system::parse_gmail_unread_from_title(&c.title));
    let init_brave_ids: HashSet<i64> = initial_clients
        .iter()
        .filter(|c| matches!(c.appid.as_str(), "brave-origin" | "brave-browser"))
        .map(|c| c.id)
        .collect();

    let mut text_engine = TextEngine::new();
    text_engine.set_font_scale_pct(menu_state.shell_config.font_scale);
    text_engine.set_font_weight(menu_state.shell_config.font_weight);
    crate::icons::set_icon_scale_pct(menu_state.shell_config.icon_scale);
    crate::icons::set_app_icon_scale_pct(menu_state.shell_config.app_icon_scale);

    let mut state = AppState {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor_state: CompositorState::bind(&globals, &qh).expect("wl_compositor unavailable"),
        shm_state: Shm::bind(&globals, &qh).expect("wl_shm unavailable"),
        layer_shell: LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1 unavailable"),
        qh,
        loop_signal: loop_signal.clone(),
        stop: Arc::clone(&stop),
        theme: load_effective_theme(&menu_state.shell_config),
        text: text_engine,
        status: init_status,
        monitors_data: initial_monitors,
        clients: initial_clients,
        bars: Vec::new(),
        dock_drag: None,
        ws_drag: None,
        dock_unpinned_order: Vec::new(),
        wallpaper_anims: Vec::new(),
        anim_bgra_cache: Vec::new(),
        anim_tick_counter: 0,
        anim_start: Instant::now(),
        anim_pause_until: Instant::now() - Duration::from_secs(1),
        wallpaper_dims: Vec::new(),
        hot_corners: Vec::new(),
        last_hot_corner: Instant::now() - Duration::from_secs(10),
        show_desktop_tags: HashMap::new(),
        show_desktop_minimized: HashMap::new(),
        seen_brave_ids: init_brave_ids,
        gamma,
        desktop: None,
        drag_ghost: None,
        desktop_menu_pos: None,
        capture_overlay: None,
        recording: None,
        menu: menu_state,
        menu_overlay: None,
        backdrop_overlays: Vec::new(),
        keyboard: None,
        pointer: None,
        current_cursor: CursorIcon::Default,
        pointer_target: None,
        pointer_pos: (0.0, 0.0),
        ws_scroll_accum: 0.0,
        last_ws_scroll: Instant::now() - Duration::from_secs(1),
        bg_tx: bg_tx.clone(),
        inflight_status: Arc::new(Mutex::new(HashSet::new())),
        pending_trim: false,
        vpointer_mgr,
        vpointer,
        screencopy_mgr,
        viewporter,
        single_pixel_mgr,
        pending_menu_capture: None,
        capture_gen: 0,
        media_players: Vec::new(),
        last_media_per_monitor: HashMap::new(),
        cal_notified_date: init_today,
        cal_notified_keys: init_cal_keys,
        last_gmail_title_unread: init_gmail_unread,
    };

    let init_edge = state.menu.shell_config.bar_edge;
    thread::spawn(move || sync_mango_minimize_direction(init_edge));

    state.request_status_refresh("all");

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && (args[1] == "toggle" || args[1] == "open") {
        let _ = ev_tx.send(AppEvent::SocketCmd(format!("{} {}", args[1], args[2])));
    }

    let wayland_src = WaylandSource::new(conn, event_queue);
    let _ = loop_handle.insert_source(wayland_src, |_, queue, state| {
        let res = queue.dispatch_pending(state);
        if res.is_err() {
            state.loop_signal.stop();
        }
        res
    });

    let _ = loop_handle.insert_source(ev_rx, |event, _, state| {
        if let channel::Event::Msg(AppEvent::SocketCmd(cmd)) = event {
            state.handle_socket_command(&cmd);
        }
    });

    if state.menu.shell_config.folder_accent_from_wallpaper {
        state.sync_folder_accent();
    } else if state.menu.shell_config.folder_accent_custom {
        let theme_name = crate::icons::detect_icon_theme();
        let fm_bak = crate::system::home_dir()
            .join(".local/share/icons")
            .join(format!(".{theme_name}-places-orig/apps/scalable/file-manager.svg"));
        if !fm_bak.is_file() {
            state.sync_folder_accent();
        }
    }

    if state.menu.shell_config.auto_restore_session
        && !std::env::args().any(|a| a == "--no-restore")
        && crate::session::load_saved_session().is_some()
    {
        thread::spawn(|| {
            thread::sleep(Duration::from_millis(2500));
            crate::session::restore_saved_session_async();
        });
    }

    let _ = loop_handle.insert_source(
        Generic::new(sock_listener, Interest::READ, Mode::Level),
        |_, listener, state| -> std::io::Result<PostAction> {
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
                        let mut buf = [0u8; 512];
                        if let Ok(n) = stream.read(&mut buf) {
                            let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                            if !cmd.is_empty() {
                                state.handle_socket_command(&cmd);
                            }
                        }
                        let _ = stream.write_all(b"OK\n");
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }
            Ok(PostAction::Continue)
        },
    );

    let _ = loop_handle.insert_source(bg_rx, |event, _, state| {
        if let channel::Event::Msg(msg) = event {
            handle_bg_message(msg, state);
        }
    });

    // Adaptive ~12.5fps animation tick when live wallpaper overlays are active, else 1s idle check
    let _ = loop_handle.insert_source(Timer::from_duration(Duration::from_millis(80)), move |_, _, state| {
        if state.menu.shell_config.wallpaper_anim_enabled {
            if !state.wallpaper_anims.is_empty() {
                state.tick_wallpaper_anim();
                return TimeoutAction::ToDuration(Duration::from_millis(80));
            }
            if state.active_anim_scene().is_some() {
                return TimeoutAction::ToDuration(Duration::from_millis(250));
            }
        }
        TimeoutAction::ToDuration(Duration::from_millis(1000))
    });

    // Adaptive periodic tick: 1s idle cadence (200ms only while a fullscreen bar auto-hide timer is pending)
    let mut sec_ticks: u64 = 0;
    let mut last_sec_tick = Instant::now();
    let _ = loop_handle.insert_source(Timer::from_duration(Duration::from_millis(1000)), move |_, _, state| {
        let now = Instant::now();
        if state.menu.tick_caret_blink(now) {
            if let Some(ref mut mo) = state.menu_overlay {
                mo.dirty = true;
            }
            state.redraw_menu();
        }
        if state.menu.kind.is_none() && state.dock_drag.is_none() && state.ws_drag.is_none() {
            let mut hide_dirty = false;
            for bar in &mut state.bars {
                if let Some(deadline) = bar.reveal_hide_at {
                    if now >= deadline {
                        bar.reveal_hide_at = None;
                        if bar.fullscreen_revealed && bar.fullscreen_active {
                            bar.fullscreen_revealed = false;
                            if !bar.auto_hide_revealed {
                                bar.layer.set_layer(Layer::Top);
                                bar.layer.commit();
                            }
                        }
                        if bar.auto_hide_revealed && state.menu.shell_config.bar_auto_hide {
                            bar.auto_hide_revealed = false;
                            if !bar.fullscreen_revealed {
                                bar.layer.set_layer(Layer::Top);
                                bar.layer.commit();
                            }
                            bar.dirty = true;
                            hide_dirty = true;
                        }
                    }
                }
            }
            if hide_dirty {
                state.redraw_dirty_bars();
            }
        }

        if now.duration_since(last_sec_tick) >= Duration::from_secs(1) {
            last_sec_tick = now;
            sec_ticks += 1;

            if state.pending_trim {
                state.pending_trim = false;
                unsafe {
                    malloc_trim(0);
                }
            }

            let clk = format_clock();
            if state.status.clock != clk {
                state.status.clock = clk;
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
            if let Some(ref mut rec) = state.recording {
                if let Ok(Some(_)) = rec.child.try_wait() {
                    state.recording = None;
                    state.status.recording_secs = None;
                } else {
                    state.status.recording_secs = Some(rec.started.elapsed().as_secs());
                }
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
            if sec_ticks % 5 == 0 {
                state.request_status_refresh("audio");
                state.request_status_refresh("media");
                let notif_tx = state.bg_tx.clone();
                thread::spawn(move || {
                    let dnd = is_dnd_enabled();
                    let cnt = crate::system::list_mako_history().len();
                    let _ = notif_tx.send(BgMessage::NotifSummary(dnd, cnt));
                });
            }
            if sec_ticks == 3 || sec_ticks % 60 == 0 {
                state.evaluate_calendar_alerts();
                let urls = state.menu.shell_config.calendar_ics_urls.clone();
                if !urls.is_empty() {
                    let cal_tx = state.bg_tx.clone();
                    thread::spawn(move || {
                        let evs = crate::system::fetch_and_parse_calendars(&urls, false);
                        let _ = cal_tx.send(BgMessage::CalendarEvents(evs));
                    });
                }
                if crate::system::has_local_mail_config() {
                    let mail_tx = state.bg_tx.clone();
                    thread::spawn(move || {
                        if let Some(res) = crate::system::check_local_imap_mail() {
                            let _ = mail_tx.send(BgMessage::MailChecked(res));
                        }
                    });
                }
            }
            if sec_ticks % 2 == 0 && state.menu.kind == Some(MenuKind::Fan) && !state.menu.fan_busy {
                state.menu.fan_state = read_fan_state();
                state.redraw_menu();
            }
            if sec_ticks % 4 == 0 {
                state.request_status_refresh("fan");
            }
            if sec_ticks % 8 == 0 {
                state.request_status_refresh("network");
            }
            if sec_ticks % 15 == 0 {
                state.request_status_refresh("powerprofile");
            }
            if sec_ticks % 30 == 0 {
                state.request_status_refresh("brightness");
            }
        }

        let need_fast_tick = state.bars.iter().any(|b| b.reveal_hide_at.is_some())
            || state.menu.has_text_input();
        TimeoutAction::ToDuration(Duration::from_millis(if need_fast_tick { 180 } else { 1000 }))
    });

    let _ = event_loop.run(None, &mut state, |_| {});

    stop.store(true, Ordering::Relaxed);
    min_tracker.stop();
    if let Ok(mut g) = watch_mon_child.lock() {
        if let Some(mut ch) = g.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }
    let _ = std::fs::remove_file(sock_path);
}

#[cfg(test)]
mod tests {
    use super::AppState;

    #[test]
    fn test_rgba_pm_to_bgra_tiles_swizzle_and_dirty_mask() {
        let w = 260u32; // 3 horizontal 128px tiles: [0..128), [128..256), [256..260)
        let h = 4u32;
        let mut src = vec![0u8; (w * h * 4) as usize];
        // Pixel (10, 1) -> tile 0, RGBA=(0x11, 0x22, 0x33, 0xFF)
        let p0 = ((1 * w + 10) * 4) as usize;
        src[p0..p0 + 4].copy_from_slice(&[0x11, 0x22, 0x33, 0xFF]);
        // Pixel (258, 2) -> tile 2, RGBA=(0xAA, 0xBB, 0xCC, 0x80)
        let p2 = ((2 * w + 258) * 4) as usize;
        src[p2..p2 + 4].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0x80]);

        let mut dst = vec![0u8; src.len()];
        let mut tiles = Vec::new();
        AppState::rgba_pm_to_bgra_tiles(&src, &mut dst, w, h, &mut tiles);

        assert_eq!(tiles, vec![true, false, true]);
        assert_eq!(&dst[p0..p0 + 4], &[0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(&dst[p2..p2 + 4], &[0xCC, 0xBB, 0xAA, 0x80]);
    }
}
