mod bar;
mod capture;
mod desktop;
mod gamma;
mod icons;
mod menu;
mod render;
mod system;
mod theme;
mod tracker;

use crate::bar::{
    handle_bar_click, handle_bar_scroll, handle_bar_workspace_scroll, render_bar,
    BarSharedStatus, DockItem, DockState, HitRect, PillAction, BAR_HEIGHT,
};
use crate::capture::{
    run_photo_capture, start_video_recording, stop_video_recording, CaptureEvent, CaptureKind,
    CaptureState,
};
use crate::desktop::{start_desktop_watcher, DesktopClickOutcome, DesktopState};
use crate::gamma::GammaManager;
use crate::menu::{
    BgMessage, MenuAnchor, MenuEventResult, MenuKind, MenuState, BAR_CLICK_CLEARANCE_BOTTOM,
    MENU_MARGIN_BOTTOM, MENU_MARGIN_SIDE,
};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    format_de_clock, get_all_clients, get_all_monitors, is_dnd_enabled, launch_app,
    load_desktop_apps, match_app_for_client, mmsg_dispatch, mmsg_dispatch_sync, read_audio_label,
    read_fan_state, run_capture, ClientInfo, MonitorState, BRIGHTNESS_SCRIPT, FAN_SCRIPT,
    POWER_PROFILE_SCRIPT,
};
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};
use crate::theme::{load_theme, Theme};
use crate::tracker::MinimizePositionTracker;

use calloop::channel::{self, Sender as CalloopSender};
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopSignal};
use calloop_wayland_source::WaylandSource;
use serde::Deserialize;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, Proxy, QueueHandle};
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

#[derive(Clone, Debug)]
struct SavedDesktopWindow {
    id: i64,
    is_floating: bool,
    is_fullscreen: bool,
    is_maximized: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Clone, Debug)]
struct SavedMonitorDesktop {
    active_tags: Vec<i32>,
    tiled_order: Vec<i64>,
    windows: Vec<SavedDesktopWindow>,
    focused_id: Option<i64>,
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
    hover_idx: Option<usize>,
    dirty: bool,
    fullscreen_active: bool,
    fullscreen_revealed: bool,
    reveal_hide_at: Option<Instant>,
    trigger: Option<BarTriggerSurface>,
}

struct MenuOverlay {
    layer: LayerSurface,
    pool: SlotPool,
    width: u32,
    height: u32,
    scale: i32,
    configured: bool,
    dirty: bool,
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
    monitors_data: HashMap<String, MonitorState>,
    clients: Vec<ClientInfo>,
    bars: Vec<BarSurface>,
    hot_corners: Vec<HotCornerSurface>,
    last_hot_corner: Instant,
    show_desktop_saved: HashMap<String, SavedMonitorDesktop>,
    show_desktop_busy: Arc<AtomicBool>,
    min_tracker: Arc<MinimizePositionTracker>,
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

    fn request_status_refresh(&self, target: &str) {
        let list: &[&str] = if target == "all" {
            &["fan", "powerprofile", "brightness", "audio"]
        } else {
            &[target]
        };
        for &t in list {
            if !matches!(t, "fan" | "powerprofile" | "brightness" | "audio") {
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
                let val = match key.as_str() {
                    "fan" => run_capture(FAN_SCRIPT, &[]),
                    "powerprofile" => run_capture(POWER_PROFILE_SCRIPT, &["status"]),
                    "brightness" => run_capture(BRIGHTNESS_SCRIPT, &["get"]),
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

        for pinned_id in &self.menu.shell_config.pinned_apps {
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

        for c in filtered_clients {
            if used_cids.contains(&c.id) {
                continue;
            }
            let app_opt = match_app_for_client(&self.menu.apps_cache, &c.appid);
            let did = app_opt.map(|a| a.desktop_id.clone());
            let is_pinned = did
                .as_deref()
                .map(|d| {
                    self.menu
                        .shell_config
                        .pinned_apps
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(d))
                })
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

    fn rebuild_all_docks(&mut self) {
        let items_per_bar: Vec<Vec<DockItem>> = self
            .bars
            .iter()
            .map(|b| self.build_dock_items(&b.connector))
            .collect();
        for (bar, items) in self.bars.iter_mut().zip(items_per_bar) {
            bar.dock_items = items;
            bar.dirty = true;
        }
    }

    fn sync_fullscreen_triggers(&mut self) {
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
            if has_fs && !self.bars[i].fullscreen_active {
                self.bars[i].fullscreen_active = true;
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
                        tlayer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
                        tlayer.set_margin(0, 6, 0, 6);
                        tlayer.set_size(0, 2);
                        tlayer.set_exclusive_zone(-1);
                        tlayer.set_keyboard_interactivity(KeyboardInteractivity::None);
                        tlayer.commit();
                        self.bars[i].trigger = Some(BarTriggerSurface {
                            layer: tlayer,
                            pool: tpool,
                            width: 0,
                            height: 2,
                            configured: false,
                        });
                    }
                }
            } else if !has_fs && self.bars[i].fullscreen_active {
                self.bars[i].fullscreen_active = false;
                self.bars[i].trigger = None;
                self.bars[i].reveal_hide_at = None;
                if self.bars[i].fullscreen_revealed {
                    self.bars[i].fullscreen_revealed = false;
                    self.bars[i].layer.set_layer(Layer::Top);
                    self.bars[i].layer.commit();
                }
            }
        }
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

    fn toggle_show_desktop(&mut self, connector: &str) {
        if self
            .show_desktop_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let all_monitors = get_all_monitors();
        let all_clients = get_all_clients();
        let mut active_tags: Vec<i32> = all_monitors
            .iter()
            .find(|m| m.name == connector)
            .map(|m| {
                m.tags
                    .iter()
                    .filter(|t| t.is_active)
                    .map(|t| t.index)
                    .collect()
            })
            .unwrap_or_default();
        let matches_active_tags = |c: &ClientInfo, tags: &[i32]| -> bool {
            if tags.is_empty() {
                c.is_visible
            } else {
                c.tags.is_empty() || c.tags.iter().any(|t| tags.contains(t))
            }
        };
        let visible: Vec<ClientInfo> = all_clients
            .iter()
            .filter(|c| c.monitor == connector && !c.is_minimized && matches_active_tags(c, &active_tags))
            .cloned()
            .collect();

        if !visible.is_empty() {
            if active_tags.is_empty() {
                if let Some(first) = visible.first() {
                    active_tags = first.tags.clone();
                }
            }
            let tiled_order: Vec<i64> = visible
                .iter()
                .filter(|c| !c.is_floating)
                .map(|c| c.id)
                .collect();
            let focused_id = visible.iter().find(|c| c.is_focused).map(|c| c.id);
            let windows: Vec<SavedDesktopWindow> = visible
                .iter()
                .map(|c| SavedDesktopWindow {
                    id: c.id,
                    is_floating: c.is_floating,
                    is_fullscreen: c.is_fullscreen,
                    is_maximized: c.is_maximized,
                    x: c.x,
                    y: c.y,
                    width: c.width,
                    height: c.height,
                })
                .collect();
            let mut hide_ids: Vec<i64> = visible
                .iter()
                .filter(|c| c.is_floating)
                .map(|c| c.id)
                .collect();
            hide_ids.extend(tiled_order.iter().rev().copied());
            self.show_desktop_saved.insert(
                connector.to_string(),
                SavedMonitorDesktop {
                    active_tags,
                    tiled_order,
                    windows,
                    focused_id,
                },
            );
            self.min_tracker.record_batch_snapshot(&all_clients, &hide_ids);
            let busy = Arc::clone(&self.show_desktop_busy);
            thread::spawn(move || {
                for cid in hide_ids {
                    mmsg_dispatch_sync(&["minimized", &format!("client,{cid}")]);
                }
                thread::sleep(Duration::from_millis(30));
                busy.store(false, Ordering::SeqCst);
            });
        } else if let Some(saved) = self.show_desktop_saved.remove(connector) {
            let mut to_restore: Vec<SavedDesktopWindow> = Vec::new();
            // With new_is_master=1, restore tiled stack bottom-up so every window lands in its exact original slot cleanly without post-restore shuffling
            for &cid in saved.tiled_order.iter().rev() {
                if let Some(w) = saved.windows.iter().find(|w| w.id == cid) {
                    if all_clients.iter().any(|c| c.id == w.id && c.is_minimized) {
                        to_restore.push(w.clone());
                    }
                }
            }
            for w in &saved.windows {
                if !to_restore.iter().any(|x| x.id == w.id)
                    && all_clients.iter().any(|c| c.id == w.id && c.is_minimized)
                {
                    to_restore.push(w.clone());
                }
            }
            if to_restore.is_empty() {
                self.show_desktop_busy.store(false, Ordering::SeqCst);
                return;
            }
            let restore_ids: Vec<i64> = to_restore.iter().map(|w| w.id).collect();
            self.min_tracker.suppress_ids(&restore_ids);
            let conn = connector.to_string();
            let tracker = Arc::clone(&self.min_tracker);
            let busy = Arc::clone(&self.show_desktop_busy);

            thread::spawn(move || {
                // 1. Focus target monitor & tag(s) first so MangoWM restores onto this monitor
                mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                if let Some(&tag) = saved.active_tags.first() {
                    mmsg_dispatch_sync(&[&format!("view,{tag},{conn}")]);
                    for &extra in saved.active_tags.iter().skip(1) {
                        mmsg_dispatch_sync(&[&format!("toggleview,{extra}")]);
                    }
                }

                // 2. Restore each saved minimized client
                for w in &to_restore {
                    mmsg_dispatch_sync(&["restore_minimized", &format!("client,{}", w.id)]);
                }
                thread::sleep(Duration::from_millis(45));

                // 3. Ensure every restored window actually sits on `conn`
                let after = get_all_clients();
                let mut moved = false;
                for w in &to_restore {
                    if after
                        .iter()
                        .find(|c| c.id == w.id)
                        .map_or(false, |c| c.monitor != conn)
                    {
                        mmsg_dispatch_sync(&[&format!("tagmon,{conn}"), &format!("client,{}", w.id)]);
                        moved = true;
                    }
                }
                if moved {
                    mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                    thread::sleep(Duration::from_millis(30));
                }

                // 4. Restore exact tiling slot order on `conn`
                let on_saved_tags = |c: &ClientInfo| -> bool {
                    saved.active_tags.is_empty()
                        || c.tags.is_empty()
                        || c.tags.iter().any(|t| saved.active_tags.contains(t))
                };
                let cur_after = get_all_clients();
                let desired_tiled: Vec<i64> = saved
                    .tiled_order
                    .iter()
                    .copied()
                    .filter(|&cid| {
                        cur_after.iter().any(|c| {
                            c.id == cid
                                && c.monitor == conn
                                && !c.is_minimized
                                && !c.is_floating
                                && on_saved_tags(c)
                        })
                    })
                    .collect();
                for (target_idx, &cid) in desired_tiled.iter().enumerate() {
                    let max_steps = desired_tiled.len().saturating_mul(2).max(2);
                    for _ in 0..max_steps {
                        let snap = get_all_clients();
                        let peers: Vec<i64> = snap
                            .iter()
                            .filter(|c| {
                                c.monitor == conn
                                    && !c.is_minimized
                                    && !c.is_floating
                                    && on_saved_tags(c)
                            })
                            .map(|c| c.id)
                            .collect();
                        let Some(cur_idx) = peers.iter().position(|&id| id == cid) else {
                            break;
                        };
                        if cur_idx == target_idx {
                            break;
                        }
                        let dir = if cur_idx > target_idx {
                            "exchange_stack_client,prev"
                        } else {
                            "exchange_stack_client,next"
                        };
                        mmsg_dispatch_sync(&[dir, &format!("client,{cid}")]);

                        let snap2 = get_all_clients();
                        let peers2: Vec<i64> = snap2
                            .iter()
                            .filter(|c| {
                                c.monitor == conn
                                    && !c.is_minimized
                                    && !c.is_floating
                                    && on_saved_tags(c)
                            })
                            .map(|c| c.id)
                            .collect();
                        if peers2.iter().position(|&id| id == cid) == Some(cur_idx) {
                            mmsg_dispatch_sync(&[&format!("focusid,{cid}")]);
                            mmsg_dispatch_sync(&[dir]);
                            let snap3 = get_all_clients();
                            let peers3: Vec<i64> = snap3
                                .iter()
                                .filter(|c| {
                                    c.monitor == conn
                                        && !c.is_minimized
                                        && !c.is_floating
                                        && on_saved_tags(c)
                                })
                                .map(|c| c.id)
                                .collect();
                            if peers3.iter().position(|&id| id == cid) == Some(cur_idx) {
                                break;
                            }
                        }
                    }
                }

                // 5. Restore floating geometry + maximized / fullscreen states
                let cur_all = get_all_clients();
                for w in &to_restore {
                    if let Some(mut cur) = cur_all.iter().find(|c| c.id == w.id).cloned() {
                        if w.is_floating {
                            if !cur.is_floating {
                                mmsg_dispatch_sync(&["togglefloating", &format!("client,{}", w.id)]);
                                thread::sleep(Duration::from_millis(15));
                                if let Some(updated) =
                                    get_all_clients().into_iter().find(|c| c.id == w.id)
                                {
                                    cur = updated;
                                }
                            }
                            let dx = w.x - cur.x;
                            let dy = w.y - cur.y;
                            if dx != 0 || dy != 0 {
                                mmsg_dispatch_sync(&[
                                    &format!("movewin,{dx:+},{dy:+}"),
                                    &format!("client,{}", w.id),
                                ]);
                            }
                            let dw = w.width - cur.width;
                            let dh = w.height - cur.height;
                            if dw != 0 || dh != 0 {
                                mmsg_dispatch_sync(&[
                                    &format!("resizewin,{dw:+},{dh:+}"),
                                    &format!("client,{}", w.id),
                                ]);
                            }
                        } else if cur.is_floating {
                            mmsg_dispatch_sync(&["togglefloating", &format!("client,{}", w.id)]);
                        }
                        if w.is_maximized && !cur.is_maximized {
                            mmsg_dispatch_sync(&[
                                "togglemaximizescreen",
                                &format!("client,{}", w.id),
                            ]);
                        }
                        if w.is_fullscreen && !cur.is_fullscreen {
                            mmsg_dispatch_sync(&[
                                "togglefullscreen",
                                &format!("client,{}", w.id),
                            ]);
                        }
                    }
                }

                // 6. Restore original focus
                if let Some(fid) = saved.focused_id {
                    mmsg_dispatch_sync(&[&format!("focusid,{fid}")]);
                }

                // Wait for mmsg watch all-clients stream to drain before unsuppressing
                thread::sleep(Duration::from_millis(45));
                tracker.unsuppress_ids(&restore_ids);
                busy.store(false, Ordering::SeqCst);
            });
        } else {
            self.show_desktop_busy.store(false, Ordering::SeqCst);
        }
    }

    fn mark_all_bars_dirty(&mut self) {
        for b in &mut self.bars {
            b.dirty = true;
        }
    }

    fn redraw_dirty_bars(&mut self) {
        for bar in &mut self.bars {
            if !bar.configured || !bar.dirty || bar.width == 0 {
                continue;
            }
            bar.dirty = false;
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
                    layout_symbol: "T".to_string(),
                    hide_clients: 0,
                    tags: Vec::new(),
                });
            let Some(rendered) = render_bar(
                bar.width,
                bar.scale,
                &self.theme,
                &mut self.text,
                &mut self.menu.icon_resolver,
                &mon_data,
                &bar.dock_items,
                &self.status,
                bar.hover_idx,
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
            surf.set_buffer_scale(bar.scale);
            let _ = buf.attach_to(surf);
            surf.damage_buffer(0, 0, pw, ph);
            surf.commit();
        }
    }

    fn open_menu(&mut self, kind: MenuKind) {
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
        self.menu.open(kind, &self.bg_tx);
        let target_output = if kind == MenuKind::DesktopContext {
            self.desktop
                .as_ref()
                .and_then(|d| self.bars.iter().find(|b| b.connector == d.connector))
                .map(|b| b.output.clone())
        } else {
            None
        };

        // Backdrop windows across ALL monitors (38px above bottom to keep taskbar clickable)
        self.spawn_backdrops(None);

        // Render menu initially to know exact logical dimensions
        let scale = self.focused_scale();
        let w = kind.width();
        let h = if let Some(c) = self.menu.render(scale, &self.theme, &mut self.text) {
            c.pixmap.height() / (scale as u32)
        } else {
            240
        };

        if let Ok(mpool) = SlotPool::new((w * scale as u32 * h * scale as u32 * 4).max(16_384) as usize, &self.shm_state) {
            let msurf = self.compositor_state.create_surface(&self.qh);
            let mlayer = self.layer_shell.create_layer_surface(
                &self.qh,
                msurf,
                Layer::Overlay,
                Some("mango-menu"),
                target_output.as_ref(),
            );
            if kind == MenuKind::DesktopContext {
                if let Some((dx, dy)) = saved_desktop_pos {
                    let (dw, dh) = self
                        .desktop
                        .as_ref()
                        .map(|d| (d.state.width as i32, d.state.height as i32))
                        .unwrap_or((1920, 1242));
                    let left = dx.clamp(8, (dw - w as i32 - 8).max(8));
                    let top = dy.clamp(8, (dh - h as i32 - 8).max(8));
                    mlayer.set_anchor(Anchor::TOP | Anchor::LEFT);
                    mlayer.set_margin(top, 0, 0, left);
                } else {
                    mlayer.set_anchor(Anchor::BOTTOM | Anchor::LEFT);
                    mlayer.set_margin(0, 0, MENU_MARGIN_BOTTOM, MENU_MARGIN_SIDE);
                }
            } else {
                let (anchor, right_m, left_m) = match kind.anchor() {
                    MenuAnchor::Left => (Anchor::BOTTOM | Anchor::LEFT, 0, MENU_MARGIN_SIDE),
                    MenuAnchor::Center => (Anchor::BOTTOM, 0, 0),
                    MenuAnchor::Right => (Anchor::BOTTOM | Anchor::RIGHT, MENU_MARGIN_SIDE, 0),
                };
                mlayer.set_anchor(anchor);
                mlayer.set_margin(0, right_m, MENU_MARGIN_BOTTOM, left_m);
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
            });
        }
    }

    fn spawn_backdrops(&mut self, exclude_connector: Option<&str>) {
        self.backdrop_overlays.clear();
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
            blayer.set_margin(0, 0, BAR_CLICK_CLEARANCE_BOTTOM, 0);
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
            if bar.fullscreen_revealed && !matches!(self.pointer_target, Some(PointerTarget::Bar(id)) if id == bar.layer.wl_surface().id().protocol_id()) {
                bar.reveal_hide_at = Some(Instant::now() + Duration::from_millis(350));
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
        let gx = (mx - 47.0).round().max(0.0) as i32;
        let gy = (my - 36.0).round().max(0.0) as i32;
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
        glayer.set_size(94, 104);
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
        surf.commit();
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
            MenuEventResult::DesktopOpen(p) => {
                self.close_menu();
                if let Some(ref d) = self.desktop {
                    d.state.open_selected_or_path(p.as_deref());
                }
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
                self.theme = load_theme();
                self.mark_all_bars_dirty();
                self.redraw_dirty_bars();
                self.request_desktop_redraw();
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
            "toggle" | "open" if parts.len() >= 2 => {
                let Some(kind) = MenuKind::from_str(parts[1]) else {
                    return;
                };
                if parts[0] == "toggle" && self.menu.kind == Some(kind) {
                    self.close_menu();
                } else {
                    self.open_menu(kind);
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
        layer.set_anchor(Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_margin(0, 0, 0, 0);
        layer.set_size(0, BAR_HEIGHT);
        layer.set_exclusive_zone(BAR_HEIGHT as i32);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.gamma.add_output(&output, qh);

        let want_desktop = connector == "DP-3"
            || (!self.monitors_data.contains_key("DP-3") && self.desktop.is_none());
        if want_desktop && self.desktop.as_ref().map(|d| d.connector.as_str()) != Some("DP-3") {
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
                dlayer.set_margin(0, 0, BAR_HEIGHT as i32, 0);
                dlayer.set_exclusive_zone(-1);
                dlayer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
                dlayer.set_size(0, 0);
                dlayer.commit();
                self.desktop = Some(DesktopOverlay {
                    output: output.clone(),
                    connector: connector.clone(),
                    layer: dlayer,
                    pool: dpool,
                    scale,
                    configured: false,
                    dirty: true,
                    state: DesktopState::new(),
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
            height: BAR_HEIGHT,
            scale,
            configured: false,
            hits: Vec::new(),
            dock_items: Vec::new(),
            hover_idx: None,
            dirty: true,
            fullscreen_active: false,
            fullscreen_revealed: false,
            reveal_hide_at: None,
            trigger: None,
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
        for bar in &mut self.bars {
            if bar.layer.wl_surface().id().protocol_id() == sid {
                bar.width = configure.new_size.0;
                bar.height = if configure.new_size.1 > 0 {
                    configure.new_size.1
                } else {
                    BAR_HEIGHT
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
        if let Some(ref mut d) = self.desktop {
            if name == "Escape" {
                d.state.selected.clear();
                let _ = d.state.cancel_drag();
                self.close_drag_ghost();
                self.request_desktop_redraw();
            } else if name == "Return" || name == "KP_Enter" {
                d.state.open_selected_or_path(None);
            } else if name == "Delete" {
                d.state.trash_selected(None);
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
                        if b.fullscreen_active && !b.fullscreen_revealed {
                            b.fullscreen_revealed = true;
                            b.layer.set_layer(Layer::Overlay);
                            b.layer.commit();
                        }
                        self.pointer_target = Some(PointerTarget::BarTrigger(b.connector.clone()));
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
                        if b.layer.wl_surface().id().protocol_id() == sid {
                            if b.hover_idx.is_some() {
                                b.hover_idx = None;
                                b.dirty = true;
                            }
                            if b.fullscreen_revealed && self.menu.kind.is_none() {
                                b.reveal_hide_at = Some(Instant::now() + Duration::from_millis(350));
                            }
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
                        self.menu.slider_dragging = false;
                        self.menu.dragging_stream = None;
                        self.menu.night_dragging = false;
                    }
                    self.pointer_target = None;
                }
                PointerEventKind::Motion { .. } => {
                    self.pointer_pos = (ev.position.0 as f32, ev.position.1 as f32);
                    match self.pointer_target {
                        Some(PointerTarget::Menu)
                            if self.menu.slider_dragging
                                || self.menu.dragging_stream.is_some()
                                || self.menu.night_dragging =>
                        {
                            let res = self.menu.apply_slider_pos(self.pointer_pos.0);
                            self.handle_menu_result(res);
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
                                        self.open_menu(MenuKind::DesktopContext);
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
                                        let right = button == BTN_RIGHT;
                                        match act {
                                            PillAction::Capture if !right => {
                                                self.open_capture(Some(&conn));
                                            }
                                            PillAction::StopRecording if !right => {
                                                if self.menu.kind.is_some() {
                                                    self.close_menu();
                                                }
                                                self.stop_recording();
                                            }
                                            PillAction::Dock(di) => {
                                                if let Some(item) = bar.dock_items.get(di).cloned() {
                                                    if right {
                                                        self.menu.dock_target = Some(item);
                                                        self.open_menu(MenuKind::DockContext);
                                                    } else {
                                                        if self.menu.kind.is_some() {
                                                            self.close_menu();
                                                        }
                                                        match item.state {
                                                            DockState::Minimized => {
                                                                if let Some(cid) = item.client_id {
                                                                    mmsg_dispatch(&["restore_minimized", &format!("client,{cid}")]);
                                                                }
                                                            }
                                                            DockState::Focused => {
                                                                if let Some(cid) = item.client_id {
                                                                    mmsg_dispatch(&["minimized", &format!("client,{cid}")]);
                                                                }
                                                            }
                                                            DockState::Running => {
                                                                if let Some(cid) = item.client_id {
                                                                    let tag_opt = item.tag;
                                                                    let c_name = conn.clone();
                                                                    thread::spawn(move || {
                                                                        if let Some(t) = tag_opt {
                                                                            mmsg_dispatch_sync(&[&format!("view,{t},{c_name}")]);
                                                                        }
                                                                        mmsg_dispatch_sync(&[&format!("focusid,{cid}")]);
                                                                    });
                                                                }
                                                            }
                                                            DockState::Pinned => {
                                                                if let Some(did) = item.desktop_id {
                                                                    if let Some(app) = self.menu.apps_cache.iter().find(|a| a.desktop_id.eq_ignore_ascii_case(&did)) {
                                                                        launch_app(app);
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            other => {
                                                if let Some(kind_str) = handle_bar_click(&conn, &other, right) {
                                                    if let Some(k) = MenuKind::from_str(&kind_str) {
                                                        if self.menu.kind == Some(k) {
                                                            self.close_menu();
                                                        } else {
                                                            self.open_menu(k);
                                                        }
                                                    }
                                                } else {
                                                    if self.menu.kind.is_some() {
                                                        self.close_menu();
                                                    }
                                                    match other {
                                                        PillAction::Audio if !right => {
                                                            self.schedule_delayed_refresh("audio");
                                                        }
                                                        PillAction::PowerProfile if !right => {
                                                            self.schedule_delayed_refresh("powerprofile");
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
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
                        self.menu.slider_dragging = false;
                        self.menu.dragging_stream = None;
                        self.menu.night_dragging = false;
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
                "powerprofile" => run_capture(POWER_PROFILE_SCRIPT, &["status"]),
                "brightness" => run_capture(BRIGHTNESS_SCRIPT, &["get"]),
                "fan" => run_capture(FAN_SCRIPT, &[]),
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

fn start_socket_server(
    ev_tx: CalloopSender<AppEvent>,
    stop: Arc<AtomicBool>,
) -> PathBuf {
    let sock_path = AppState::sock_path();
    let _ = std::fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).expect("UnixListener bind mango-shell.sock");
    let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
    let _ = listener.set_nonblocking(true);

    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut buf = [0u8; 512];
                    if let Ok(n) = stream.read(&mut buf) {
                        let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                        if !cmd.is_empty() {
                            let _ = ev_tx.send(AppEvent::SocketCmd(cmd));
                        }
                    }
                    let _ = stream.write_all(b"OK\n");
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });
    sock_path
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
            for m in mons {
                state.monitors_data.insert(m.name.clone(), m);
            }
            state.rebuild_all_docks();
            state.sync_fullscreen_triggers();
            state.sync_hot_corners();
            state.redraw_dirty_bars();
        }
        BgMessage::ClientsUpdate(clients) => {
            state.clients = clients;
            state.rebuild_all_docks();
            state.sync_fullscreen_triggers();
            state.redraw_dirty_bars();
        }
        BgMessage::DndStatus(dnd) => {
            if state.status.dnd_enabled != dnd {
                state.status.dnd_enabled = dnd;
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
            }
        }
        BgMessage::DesktopChanged => {
            if let Some(ref mut d) = state.desktop {
                d.state.reload_entries();
            }
            state.request_desktop_redraw();
        }
        BgMessage::BarStatus(key, val) => {
            let changed = match key.as_str() {
                "fan" if state.status.fan != val => {
                    state.status.fan = val;
                    true
                }
                "powerprofile" => {
                    let norm = val.replace('⚡', "◆");
                    if state.status.powerprofile != norm {
                        state.status.powerprofile = norm;
                        true
                    } else {
                        false
                    }
                }
                "brightness" if state.status.brightness != val => {
                    state.status.brightness = val;
                    true
                }
                "audio" if state.status.audio != val => {
                    state.status.audio = val;
                    true
                }
                _ => false,
            };
            if changed {
                state.mark_all_bars_dirty();
                state.redraw_dirty_bars();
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

    let sock_path = start_socket_server(ev_tx.clone(), Arc::clone(&stop));
    start_monitor_watcher(bg_tx.clone(), Arc::clone(&stop), Arc::clone(&watch_mon_child));
    start_desktop_watcher(bg_tx.clone(), Arc::clone(&stop));

    let min_tracker = Arc::new(MinimizePositionTracker::new());
    min_tracker.start(bg_tx.clone());

    let mut initial_monitors = HashMap::new();
    for m in get_all_monitors() {
        initial_monitors.insert(m.name.clone(), m);
    }
    let initial_clients = get_all_clients();

    let mut menu_state = MenuState::new();
    menu_state.apps_cache = load_desktop_apps();
    let night_en = menu_state.shell_config.night_light_enabled;
    let night_tk = menu_state.shell_config.night_light_temp;
    let gamma = GammaManager::bind(&globals, &qh, night_en, night_tk);

    let mut init_status = BarSharedStatus::default();
    init_status.dnd_enabled = is_dnd_enabled();
    init_status.night_light_enabled = night_en;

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
        theme: load_theme(),
        text: TextEngine::new(),
        status: init_status,
        monitors_data: initial_monitors,
        clients: initial_clients,
        bars: Vec::new(),
        hot_corners: Vec::new(),
        last_hot_corner: Instant::now() - Duration::from_secs(10),
        show_desktop_saved: HashMap::new(),
        show_desktop_busy: Arc::new(AtomicBool::new(false)),
        min_tracker: Arc::clone(&min_tracker),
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
    };

    state.request_status_refresh("all");

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && (args[1] == "toggle" || args[1] == "open") {
        let _ = ev_tx.send(AppEvent::SocketCmd(format!("{} {}", args[1], args[2])));
    }

    let wayland_src = WaylandSource::new(conn, event_queue);
    let _ = loop_handle.insert_source(wayland_src, |_, queue, state| {
        queue.dispatch_pending(state)
    });

    let _ = loop_handle.insert_source(ev_rx, |event, _, state| {
        if let channel::Event::Msg(AppEvent::SocketCmd(cmd)) = event {
            state.handle_socket_command(&cmd);
        }
    });

    let _ = loop_handle.insert_source(bg_rx, |event, _, state| {
        if let channel::Event::Msg(msg) = event {
            handle_bg_message(msg, state);
        }
    });

    // Periodic 200ms loop tick: fullscreen auto-reveal timeout, clock & scheduled status refreshes
    let mut tick_count: u64 = 0;
    let _ = loop_handle.insert_source(Timer::from_duration(Duration::from_millis(200)), move |_, _, state| {
        tick_count += 1;

        if state.menu.kind.is_none() {
            let now = Instant::now();
            for bar in &mut state.bars {
                if let Some(deadline) = bar.reveal_hide_at {
                    if now >= deadline {
                        bar.reveal_hide_at = None;
                        if bar.fullscreen_revealed {
                            bar.fullscreen_revealed = false;
                            bar.layer.set_layer(Layer::Top);
                            bar.layer.commit();
                        }
                    }
                }
            }
        }

        if tick_count % 5 == 0 {
            if state.pending_trim {
                state.pending_trim = false;
                unsafe {
                    malloc_trim(0);
                }
            }

            let clk = format_de_clock();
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
        }
        if tick_count % 10 == 0 {
            state.request_status_refresh("audio");
            let dnd_tx = state.bg_tx.clone();
            thread::spawn(move || {
                let _ = dnd_tx.send(BgMessage::DndStatus(is_dnd_enabled()));
            });
            if state.menu.kind == Some(MenuKind::Fan) && !state.menu.fan_busy {
                state.menu.fan_state = read_fan_state();
                state.redraw_menu();
            }
        }
        if tick_count % 20 == 0 {
            state.request_status_refresh("fan");
        }
        if tick_count % 75 == 0 {
            state.request_status_refresh("powerprofile");
        }
        if tick_count % 150 == 0 {
            state.request_status_refresh("brightness");
        }

        TimeoutAction::ToDuration(Duration::from_millis(200))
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
