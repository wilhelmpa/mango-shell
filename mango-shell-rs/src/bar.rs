use crate::icons::{draw_icon, IconResolver, UiIcon};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    format_de_clock, mmsg_dispatch, spawn_detached, MonitorState, BRIGHTNESS_SCRIPT,
    POWER_PROFILE_SCRIPT, WALLPAPER_SCRIPT,
};
use crate::theme::{Rgba, Theme};

pub const BAR_HEIGHT: u32 = 38;
const PILL_H: f32 = 26.0;
const PILL_Y: f32 = 6.0;
const PILL_RADIUS: f32 = 8.0;
const FONT_SIZE: f32 = 12.5;
const BAR_ICON_SIZE: f32 = 15.0;
const SQUARE_PILL_W: f32 = 26.0;
const DOCK_PILL_W: f32 = SQUARE_PILL_W;
const DOCK_ICON_SIZE: f32 = 25.0;
const ICON_TEXT_GAP: f32 = 5.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockState {
    Pinned,
    Running,
    Focused,
    Minimized,
}

#[derive(Clone, Debug)]
pub struct DockItem {
    pub client_id: Option<i64>,
    pub desktop_id: Option<String>,
    pub icon_name: String,
    pub state: DockState,
    pub is_pinned: bool,
    pub tag: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PillAction {
    Menu(String),
    Dock(usize),
    Workspace(i32),
    Layout,
    Calendar,
    Capture,
    StopRecording,
    PowerProfile,
    Brightness,
    Wallpaper,
    Audio,
}

#[derive(Clone, Debug)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: PillAction,
}

#[derive(Clone, Debug)]
pub struct BarSharedStatus {
    pub fan: String,
    pub powerprofile: String,
    pub brightness: String,
    pub audio: String,
    pub clock: String,
    pub dnd_enabled: bool,
    pub night_light_enabled: bool,
    pub recording_secs: Option<u64>,
}

impl Default for BarSharedStatus {
    fn default() -> Self {
        Self {
            fan: "❂ —".to_string(),
            powerprofile: "◆ —".to_string(),
            brightness: "☀ —".to_string(),
            audio: "♪ —".to_string(),
            clock: format_de_clock(),
            dnd_enabled: false,
            night_light_enabled: false,
            recording_secs: None,
        }
    }
}

pub struct RenderedBar {
    pub canvas: Canvas,
    pub hits: Vec<HitRect>,
}

fn same_rgb(a: Rgba, b: Rgba) -> bool {
    a.r == b.r && a.g == b.g && a.b == b.b
}

fn strip_leading_symbol(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((first, rest)) = trimmed.split_once(' ') {
        if let Some(ch) = first.chars().next() {
            if !ch.is_alphanumeric() && ch != '-' {
                return rest.trim();
            }
        }
    }
    trimmed
}

fn parse_powerprofile_pill(raw: &str) -> (UiIcon, &str) {
    let clean = strip_leading_symbol(raw);
    let low = clean.to_lowercase();
    let icon = if low.contains("perf") || low.contains("leist") {
        UiIcon::Perf
    } else if low.contains("spar") || low.contains("eco") || low.contains("save") {
        UiIcon::Eco
    } else {
        UiIcon::Balanced
    };
    (icon, if clean.is_empty() { "—" } else { clean })
}

fn parse_audio_pill(raw: &str) -> (UiIcon, &str) {
    let clean = strip_leading_symbol(raw);
    let low = clean.to_lowercase();
    let icon = if low.contains("mute") || raw.contains('🔇') {
        UiIcon::VolumeMute
    } else if raw.contains('ᛒ') || low.contains("bt") {
        UiIcon::Bluetooth
    } else {
        UiIcon::Volume
    };
    (icon, if clean.is_empty() { "—" } else { clean })
}

fn pill_width(text: &mut TextEngine, icon: Option<UiIcon>, label: &str, min_w: f32) -> f32 {
    if icon.is_some() && label.is_empty() {
        return SQUARE_PILL_W.max(min_w);
    }
    let tw = text.measure_width(label, FONT_SIZE);
    let w = if icon.is_some() {
        BAR_ICON_SIZE + ICON_TEXT_GAP + tw + 18.0
    } else {
        tw + 18.0
    };
    w.ceil().max(min_w)
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    canvas: &mut Canvas,
    text: &mut TextEngine,
    hits: &mut Vec<HitRect>,
    theme: &Theme,
    hover_idx: Option<usize>,
    x: f32,
    pw: f32,
    cy: f32,
    icon: Option<UiIcon>,
    label: &str,
    bg: Rgba,
    fg: Rgba,
    action: PillAction,
) {
    let idx = hits.len();
    let hovered = hover_idx == Some(idx);
    let fill = if hovered && (same_rgb(bg, theme.bg) || same_rgb(bg, theme.dialog)) {
        theme.elevated
    } else if hovered && same_rgb(bg, theme.popover) {
        theme.hover_btn
    } else {
        bg
    };
    let tcol = if hovered && same_rgb(fg, theme.fg_soft) {
        theme.fg_main
    } else {
        fg
    };
    canvas.fill_rounded_rect(x, PILL_Y, pw, PILL_H, PILL_RADIUS, fill);
    match (icon, label.is_empty()) {
        (Some(ic), true) => {
            draw_icon(canvas, ic, x + pw * 0.5, cy, BAR_ICON_SIZE, tcol);
        }
        (Some(ic), false) => {
            let tw = text.measure_width(label, FONT_SIZE);
            let content_w = BAR_ICON_SIZE + ICON_TEXT_GAP + tw;
            let start_x = x + (pw - content_w) * 0.5;
            draw_icon(canvas, ic, start_x + BAR_ICON_SIZE * 0.5, cy, BAR_ICON_SIZE, tcol);
            canvas.draw_text_left(
                text,
                label,
                start_x + BAR_ICON_SIZE + ICON_TEXT_GAP,
                cy,
                FONT_SIZE,
                tcol,
                None,
            );
        }
        (None, _) => {
            canvas.draw_text_center(text, label, x + pw * 0.5, cy, FONT_SIZE, tcol, None);
        }
    }
    hits.push(HitRect {
        x,
        y: PILL_Y,
        w: pw,
        h: PILL_H,
        action,
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_bar(
    width_logical: u32,
    scale: i32,
    theme: &Theme,
    text: &mut TextEngine,
    icon_resolver: &mut IconResolver,
    mon: &MonitorState,
    dock_items: &[DockItem],
    status: &BarSharedStatus,
    hover_idx: Option<usize>,
    show_desktop_tag: Option<i32>,
) -> Option<RenderedBar> {
    let mut canvas = Canvas::new(width_logical, BAR_HEIGHT, scale)?;
    let w = width_logical as f32;
    let h = BAR_HEIGHT as f32;

    canvas.fill_rect(0.0, 0.0, w, h, theme.bg);

    let mut hits: Vec<HitRect> = Vec::with_capacity(32);
    let cy = h * 0.5;
    let gap = 5.0f32;
    let mut lx = 8.0f32;

    // --- Center geometry pre-calculated for left dock overflow guard ---
    let dnd_extra = if status.dnd_enabled { 12.0 } else { 0.0 };
    let clk_w = (text.measure_width(&status.clock, FONT_SIZE) + 28.0 + dnd_extra).ceil();
    let clk_x = (w - clk_w) * 0.5;

    // Visible workspace tags + layout geometry
    let mut visible_tags: Vec<_> = mon
        .tags
        .iter()
        .filter(|t| t.is_active || t.is_urgent || t.client_count > 0)
        .cloned()
        .collect();
    if visible_tags.is_empty() {
        visible_tags.push(crate::system::TagState {
            index: 1,
            is_active: true,
            is_urgent: false,
            client_count: 0,
        });
    }
    let lay_lbl = if mon.layout_symbol.is_empty() {
        "T"
    } else {
        mon.layout_symbol.as_str()
    };
    let lay_w = pill_width(text, None, lay_lbl, SQUARE_PILL_W);

    // --- Left: Apps (icon-only, symmetric with Power) ---
    draw_pill(
        &mut canvas,
        text,
        &mut hits,
        theme,
        hover_idx,
        lx,
        SQUARE_PILL_W,
        cy,
        Some(UiIcon::Apps),
        "",
        theme.popover,
        theme.fg_main,
        PillAction::Menu("apps".into()),
    );
    lx += SQUARE_PILL_W + gap;

    // --- Left: Workspaces (seamless segmented pill, 22x22 active tile inside 26px bar pill) ---
    let ws_pad = 2.0f32;
    let ws_slot = 22.0f32;
    let ws_gap = 2.0f32;
    let ws_y = PILL_Y + 2.0;
    let ws_group_w = 2.0 * ws_pad
        + (visible_tags.len() as f32) * ws_slot
        + (visible_tags.len().saturating_sub(1) as f32) * ws_gap;
    canvas.fill_rounded_rect(lx, PILL_Y, ws_group_w, PILL_H, PILL_RADIUS, theme.dialog);

    for (i, t) in visible_tags.iter().enumerate() {
        let wx = lx + ws_pad + (i as f32) * (ws_slot + ws_gap);
        let hit_idx = hits.len();
        let hovered = hover_idx == Some(hit_idx);
        if t.is_urgent {
            canvas.fill_rounded_rect(wx, ws_y, ws_slot, ws_slot, 6.0, theme.alert_bg);
        } else if t.is_active {
            canvas.fill_rounded_rect(wx, ws_y, ws_slot, ws_slot, 6.0, theme.active_bg);
        } else if hovered {
            canvas.fill_rounded_rect(wx, ws_y, ws_slot, ws_slot, 6.0, theme.elevated);
        }
        let fg = if t.is_urgent {
            theme.alert_fg
        } else if t.is_active {
            theme.fg_dark
        } else if hovered || t.client_count > 0 {
            theme.fg_main
        } else {
            theme.fg_soft
        };
        if show_desktop_tag == Some(t.index) && t.client_count == 0 {
            draw_icon(&mut canvas, UiIcon::Desktop, wx + ws_slot * 0.5, cy, 13.0, fg);
        } else {
            let lbl = t.index.to_string();
            canvas.draw_text_center(text, &lbl, wx + ws_slot * 0.5, cy, FONT_SIZE, fg, None);
        }
        hits.push(HitRect {
            x: wx,
            y: PILL_Y,
            w: ws_slot,
            h: PILL_H,
            action: PillAction::Workspace(t.index),
        });
    }
    lx += ws_group_w + gap;

    // --- Left: Layout ---
    draw_pill(
        &mut canvas,
        text,
        &mut hits,
        theme,
        hover_idx,
        lx,
        lay_w,
        cy,
        None,
        lay_lbl,
        theme.dialog,
        theme.fg_soft,
        PillAction::Layout,
    );
    lx += lay_w + gap;

    // --- Left: Dock (pinned + running + minimized app icons, homogeneous 22x22 visual Colloid icons) ---
    let icon_target_px = (DOCK_ICON_SIZE as u32 * scale.max(1) as u32).max(24);
    if !dock_items.is_empty() && lx + DOCK_PILL_W + gap + 3.0 <= clk_x - 12.0 {
        canvas.fill_rounded_rect(lx + 1.0, cy - 7.0, 1.0, 14.0, 0.5, theme.border);
        lx += gap + 3.0;
        for (di, item) in dock_items.iter().enumerate() {
            if lx + DOCK_PILL_W > clk_x - 12.0 {
                break;
            }
            let hit_idx = hits.len();
            let hovered = hover_idx == Some(hit_idx);
            let bg_opt = match (item.state, hovered) {
                (DockState::Focused, true) => Some(theme.hover_btn),
                (DockState::Focused, false) => Some(theme.elevated),
                (_, true) => Some(theme.elevated),
                (_, false) => None,
            };
            if let Some(bg) = bg_opt {
                canvas.fill_rounded_rect(lx, PILL_Y, DOCK_PILL_W, PILL_H, PILL_RADIUS, bg);
            }
            if item.state == DockState::Minimized {
                canvas.stroke_rounded_rect(lx, PILL_Y, DOCK_PILL_W, PILL_H, PILL_RADIUS, 1.0, theme.border);
            }

            let alpha = if item.state == DockState::Minimized {
                0.45
            } else {
                1.0
            };
            let ix = lx + (DOCK_PILL_W - DOCK_ICON_SIZE) * 0.5;
            let iy = cy - DOCK_ICON_SIZE * 0.5;
            if let Some(cached) = icon_resolver.get_icon(&item.icon_name, icon_target_px) {
                canvas.blit_rgba_alpha(
                    ix,
                    iy,
                    DOCK_ICON_SIZE,
                    DOCK_ICON_SIZE,
                    cached.width,
                    cached.height,
                    &cached.premul_rgba,
                    true,
                    alpha,
                );
            } else {
                let ico_col = match item.state {
                    DockState::Focused => theme.fg_main,
                    DockState::Minimized => theme.fg_muted,
                    _ => theme.fg_soft,
                };
                draw_icon(&mut canvas, UiIcon::AppFallback, lx + DOCK_PILL_W * 0.5, cy, BAR_ICON_SIZE, ico_col);
            }

            // Bottom state indicator bar cleanly in the lower margin below the 26px pill
            let ind_y = PILL_Y + PILL_H + 1.5;
            match item.state {
                DockState::Focused => {
                    let bw = 12.0;
                    canvas.fill_rounded_rect(
                        lx + (DOCK_PILL_W - bw) * 0.5,
                        ind_y,
                        bw,
                        2.0,
                        1.0,
                        theme.active_bg,
                    );
                }
                DockState::Running => {
                    let bw = 6.0;
                    canvas.fill_rounded_rect(
                        lx + (DOCK_PILL_W - bw) * 0.5,
                        ind_y,
                        bw,
                        2.0,
                        1.0,
                        theme.fg_soft,
                    );
                }
                DockState::Minimized => {
                    let bw = 4.0;
                    canvas.fill_rounded_rect(
                        lx + (DOCK_PILL_W - bw) * 0.5,
                        ind_y,
                        bw,
                        2.0,
                        1.0,
                        theme.fg_muted,
                    );
                }
                DockState::Pinned => {}
            }

            hits.push(HitRect {
                x: lx,
                y: PILL_Y,
                w: DOCK_PILL_W,
                h: PILL_H,
                action: PillAction::Dock(di),
            });
            lx += DOCK_PILL_W + 4.0;
        }
    }

    // --- Center: Clickable Clock (Calendar + Notifications) ---
    let clk_hit_idx = hits.len();
    let clk_hov = hover_idx == Some(clk_hit_idx);
    let clk_bg = if clk_hov { theme.elevated } else { theme.dialog };
    canvas.fill_rounded_rect(clk_x, PILL_Y, clk_w, PILL_H, PILL_RADIUS, clk_bg);
    let text_cx = if status.dnd_enabled {
        clk_x + (clk_w - 10.0) * 0.5
    } else {
        clk_x + clk_w * 0.5
    };
    canvas.draw_text_center(
        text,
        &status.clock,
        text_cx,
        cy,
        FONT_SIZE,
        theme.fg_main,
        None,
    );
    if status.dnd_enabled {
        canvas.fill_circle(clk_x + clk_w - 11.0, cy, 2.8, theme.alert_fg);
    }
    hits.push(HitRect {
        x: clk_x,
        y: PILL_Y,
        w: clk_w,
        h: PILL_H,
        action: PillAction::Calendar,
    });

    // --- Right-to-left: Power, Audio, Brightness, PowerProfile, Fan, Capture, Wallpaper ---
    let mut rx = w - 8.0;
    let mut right_specs: Vec<(Option<UiIcon>, String, f32, Rgba, Rgba, PillAction)> = Vec::new();

    right_specs.push((
        Some(UiIcon::Power),
        String::new(),
        SQUARE_PILL_W,
        theme.popover,
        theme.fg_main,
        PillAction::Menu("power".into()),
    ));
    let (aud_ico, aud_lbl) = parse_audio_pill(&status.audio);
    right_specs.push((
        Some(aud_ico),
        aud_lbl.to_string(),
        pill_width(text, Some(aud_ico), aud_lbl, 0.0),
        theme.dialog,
        theme.fg_soft,
        PillAction::Audio,
    ));
    let bri_lbl = strip_leading_symbol(&status.brightness);
    let (bri_bg, bri_fg) = if status.night_light_enabled {
        (theme.popover, theme.fg_main)
    } else {
        (theme.dialog, theme.fg_soft)
    };
    right_specs.push((
        Some(UiIcon::Brightness),
        bri_lbl.to_string(),
        pill_width(text, Some(UiIcon::Brightness), bri_lbl, 0.0),
        bri_bg,
        bri_fg,
        PillAction::Brightness,
    ));
    let (pp_ico, pp_lbl) = parse_powerprofile_pill(&status.powerprofile);
    right_specs.push((
        Some(pp_ico),
        pp_lbl.to_string(),
        pill_width(text, Some(pp_ico), pp_lbl, 0.0),
        theme.dialog,
        theme.fg_soft,
        PillAction::PowerProfile,
    ));
    let fan_lbl = strip_leading_symbol(&status.fan);
    right_specs.push((
        Some(UiIcon::Fan),
        fan_lbl.to_string(),
        pill_width(text, Some(UiIcon::Fan), fan_lbl, 0.0),
        theme.dialog,
        theme.fg_soft,
        PillAction::Menu("fan".into()),
    ));
    if let Some(secs) = status.recording_secs {
        let rec_lbl = format!("{:02}:{:02}", secs / 60, secs % 60);
        right_specs.push((
            Some(UiIcon::Stop),
            rec_lbl.clone(),
            pill_width(text, Some(UiIcon::Stop), &rec_lbl, 0.0),
            theme.alert_bg,
            theme.alert_fg,
            PillAction::StopRecording,
        ));
    } else {
        right_specs.push((
            Some(UiIcon::Camera),
            String::new(),
            SQUARE_PILL_W,
            theme.dialog,
            theme.fg_soft,
            PillAction::Capture,
        ));
    }
    right_specs.push((
        Some(UiIcon::Wallpaper),
        String::new(),
        SQUARE_PILL_W,
        theme.dialog,
        theme.fg_soft,
        PillAction::Wallpaper,
    ));

    for (ico, lbl, pw, bg, fg, act) in right_specs {
        rx -= pw;
        draw_pill(
            &mut canvas,
            text,
            &mut hits,
            theme,
            hover_idx,
            rx,
            pw,
            cy,
            ico,
            &lbl,
            bg,
            fg,
            act,
        );
        rx -= gap;
    }

    Some(RenderedBar { canvas, hits })
}

pub fn handle_bar_click(connector: &str, action: &PillAction, right_click: bool) -> Option<String> {
    match action {
        PillAction::Menu(kind) => {
            if !right_click {
                return Some(kind.clone());
            }
        }
        PillAction::Dock(_) | PillAction::Capture | PillAction::StopRecording => {}
        PillAction::Calendar => {
            if !right_click {
                return Some("calendar".into());
            }
        }
        PillAction::Brightness => {
            if !right_click {
                return Some("display".into());
            }
        }
        PillAction::Workspace(idx) => {
            let conn = connector.to_string();
            let i = *idx;
            std::thread::spawn(move || {
                crate::system::mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
                if right_click {
                    crate::system::mmsg_dispatch_sync(&[&format!("toggleview,{i}")]);
                } else {
                    crate::system::mmsg_dispatch_sync(&[&format!("view,{i}")]);
                }
            });
        }
        PillAction::Layout => {
            if right_click {
                mmsg_dispatch(&["switch_layout"]);
            } else {
                return Some("layout".into());
            }
        }
        PillAction::PowerProfile => {
            if right_click {
                return Some("powerprofile".into());
            } else {
                spawn_detached(POWER_PROFILE_SCRIPT, &["cycle"]);
            }
        }
        PillAction::Wallpaper => {
            if right_click {
                spawn_detached(WALLPAPER_SCRIPT, &["random"]);
            } else {
                return Some("wallpaper".into());
            }
        }
        PillAction::Audio => {
            if right_click {
                return Some("audio".into());
            } else {
                spawn_detached("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]);
            }
        }
    }
    None
}

pub fn handle_bar_scroll(action: &PillAction, delta_y: f64) -> Option<&'static str> {
    let up = delta_y < 0.0;
    match action {
        PillAction::Brightness => {
            spawn_detached(BRIGHTNESS_SCRIPT, &[if up { "up" } else { "down" }, "5"]);
            Some("brightness")
        }
        PillAction::Audio => {
            std::thread::spawn(move || {
                crate::system::run_capture("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
                if up {
                    crate::system::run_capture(
                        "wpctl",
                        &["set-volume", "-l", "1.5", "@DEFAULT_AUDIO_SINK@", "5%+"],
                    );
                } else {
                    crate::system::run_capture(
                        "wpctl",
                        &["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"],
                    );
                }
            });
            Some("audio")
        }
        _ => None,
    }
}

pub fn handle_bar_workspace_scroll(connector: &str, prev: bool) {
    let conn = connector.to_string();
    std::thread::spawn(move || {
        crate::system::mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
        crate::system::mmsg_dispatch_sync(&[if prev {
            "viewtoleft,0"
        } else {
            "viewtoright,0"
        }]);
    });
}
