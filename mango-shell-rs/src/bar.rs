use crate::icons::{draw_icon, IconResolver, UiIcon};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    format_clock, mmsg_dispatch, script_path, spawn_detached, BarEdge, BarNetworkStatus, BarStyle,
    BarWidgetsConfig, DockIconStyle, MediaStatus, MonitorState, NetworkKind, TagState,
};
use crate::theme::{Rgba, Theme};
use chrono::Local;
use std::borrow::Cow;

pub const BAR_HEIGHT: u32 = 38;
const FONT_SIZE: f32 = 12.5;
const BAR_ICON_SIZE: f32 = 15.0;
const ICON_TEXT_GAP: f32 = 5.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockState {
    Pinned,
    Running,
    Focused,
    Minimized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
    Network,
    Wallpaper,
    Audio,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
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
    pub network: BarNetworkStatus,
    pub clock: String,
    pub dnd_enabled: bool,
    pub notif_count: usize,
    pub has_calendar_soon: bool,
    pub night_light_enabled: bool,
    pub has_brightness: bool,
    pub has_power_profiles: bool,
    pub has_fan: bool,
    pub recording_secs: Option<u64>,
}

impl Default for BarSharedStatus {
    fn default() -> Self {
        Self {
            fan: "❂ —".to_string(),
            powerprofile: "◆ —".to_string(),
            brightness: "☀ —".to_string(),
            audio: "♪ —".to_string(),
            network: BarNetworkStatus::default(),
            clock: format_clock(),
            dnd_enabled: false,
            notif_count: 0,
            has_calendar_soon: false,
            night_light_enabled: false,
            has_brightness: true,
            has_power_profiles: true,
            has_fan: true,
            recording_secs: None,
        }
    }
}

pub struct RenderedBar {
    pub canvas: Canvas,
    pub hits: Vec<HitRect>,
    pub capsule_rect: Option<(i32, i32, i32, i32)>,
}

struct StatusPillSpec<'a> {
    icon: Option<UiIcon>,
    label: Cow<'a, str>,
    size_hint: f32,
    bg: Rgba,
    fg: Rgba,
    action: PillAction,
}

fn lookup_workspace_name<'a>(
    names: &'a std::collections::BTreeMap<String, String>,
    connector: &str,
    tag: i32,
) -> Option<&'a str> {
    if !connector.is_empty() {
        let k = format!("{connector}:{tag}");
        if let Some(v) = names.get(&k) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    let fb = tag.to_string();
    names.get(&fb).map(|v| v.trim()).filter(|s| !s.is_empty())
}

pub(crate) fn format_workspace_entry(
    tag: i32,
    custom_name: Option<&str>,
    show_names: bool,
    show_numbers: bool,
    show_icons: bool,
    has_icons: bool,
) -> String {
    if let Some(name) = show_names.then_some(custom_name).flatten() {
        if show_numbers {
            format!("{tag} {name}")
        } else {
            name.to_string()
        }
    } else if show_icons && has_icons {
        if show_numbers {
            tag.to_string()
        } else {
            String::new()
        }
    } else {
        tag.to_string()
    }
}

pub fn collect_visible_tags(mon: &MonitorState, workspace_order: &[i32]) -> Vec<TagState> {
    let mut visible: Vec<_> = mon
        .tags
        .iter()
        .filter(|t| t.is_active || t.is_urgent || t.client_count > 0)
        .cloned()
        .collect();
    if visible.is_empty() {
        visible.push(TagState {
            index: 1,
            is_active: true,
            is_urgent: false,
            layout: String::new(),
            client_count: 0,
        });
    }
    visible.sort_by_key(|t| {
        workspace_order
            .iter()
            .position(|&id| id == t.index)
            .unwrap_or(100 + t.index.max(0) as usize)
    });
    visible
}

fn dock_item_bg(
    item: &DockItem,
    hovered: bool,
    is_dragged: bool,
    style: DockIconStyle,
    theme: &Theme,
) -> Option<Rgba> {
    if style == DockIconStyle::Icon {
        return None;
    }
    if is_dragged {
        Some(theme.hover_btn)
    } else {
        match (item.state, hovered) {
            (DockState::Focused, true) => Some(theme.hover_btn),
            (DockState::Focused, false) => Some(theme.elevated),
            (_, true) => Some(theme.elevated),
            (_, false) => (style == DockIconStyle::Pill).then_some(theme.dialog),
        }
    }
}

fn dock_slot_metrics(
    dock_size: u8,
    pill_cross: f32,
    bar_cross: f32,
    min_pill_along: f32,
    app_icon_scale: f32,
    style: DockIconStyle,
) -> (f32, f32) {
    let base_icon = (dock_size.clamp(20, 36) as f32).min((pill_cross - 4.0).max(14.0));
    let max_fit = if style == DockIconStyle::Pill {
        (pill_cross - 4.0).max(14.0)
    } else {
        (pill_cross * 1.14).round().min((bar_cross - 4.0).max(14.0))
    };
    let icon_sz = (base_icon * app_icon_scale).round().clamp(12.0, max_fit);
    let pill_along = (icon_sz + 4.0).min(pill_cross).max(min_pill_along);
    (icon_sz, pill_along)
}

#[allow(clippy::too_many_arguments)]
fn build_status_pills<'a>(
    status: &'a BarSharedStatus,
    widgets: &BarWidgetsConfig,
    theme: &Theme,
    text: &mut TextEngine,
    square_w: f32,
    pad_x: f32,
    icon_pill_w: f32,
    vertical_tall_h: Option<f32>,
) -> Vec<StatusPillSpec<'a>> {
    let mut specs = Vec::with_capacity(8);
    let icon_sz = vertical_tall_h.map(|_| square_w).unwrap_or(icon_pill_w);
    let make_spec = |text: &mut TextEngine,
                     ico: UiIcon,
                     raw_lbl: Cow<'a, str>,
                     show_lbl: bool,
                     bg: Rgba,
                     fg: Rgba,
                     action: PillAction|
     -> StatusPillSpec<'a> {
        let lbl = if show_lbl { raw_lbl } else { Cow::Borrowed("") };
        let sz = if lbl.is_empty() {
            icon_sz
        } else {
            vertical_tall_h.unwrap_or_else(|| pill_width(text, Some(ico), &lbl, square_w, pad_x))
        };
        StatusPillSpec {
            icon: Some(ico),
            label: lbl,
            size_hint: sz,
            bg,
            fg,
            action,
        }
    };

    if widgets.show_power {
        specs.push(StatusPillSpec {
            icon: Some(UiIcon::Power),
            label: Cow::Borrowed(""),
            size_hint: icon_sz,
            bg: theme.popover,
            fg: theme.fg_main,
            action: PillAction::Menu("power".into()),
        });
    }
    if widgets.show_audio {
        let (aud_ico, aud_lbl) = parse_audio_pill(&status.audio);
        specs.push(make_spec(
            text,
            aud_ico,
            Cow::Borrowed(aud_lbl),
            widgets.label_audio,
            theme.dialog,
            theme.fg_main,
            PillAction::Audio,
        ));
    }
    if widgets.show_network {
        let (net_ico, net_lbl) = parse_network_pill(&status.network, vertical_tall_h.is_some());
        specs.push(make_spec(
            text,
            net_ico,
            Cow::Owned(net_lbl),
            widgets.label_network,
            theme.dialog,
            theme.fg_main,
            PillAction::Network,
        ));
    }
    if widgets.show_brightness && (status.has_brightness || status.night_light_enabled) {
        let (bri_ico, bri_lbl) = parse_brightness_pill(&status.brightness);
        let bri_bg = if status.night_light_enabled {
            theme.popover
        } else {
            theme.dialog
        };
        specs.push(make_spec(
            text,
            bri_ico,
            Cow::Borrowed(bri_lbl),
            widgets.label_brightness,
            bri_bg,
            theme.fg_main,
            PillAction::Brightness,
        ));
    }
    if widgets.show_powerprofile && status.has_power_profiles {
        let (pp_ico, pp_lbl) = parse_powerprofile_pill(&status.powerprofile);
        let pp_show = widgets.label_powerprofile && vertical_tall_h.is_none();
        specs.push(make_spec(
            text,
            pp_ico,
            Cow::Borrowed(pp_lbl),
            pp_show,
            theme.dialog,
            theme.fg_main,
            PillAction::PowerProfile,
        ));
    }
    if widgets.show_fan && status.has_fan {
        let (fan_ico, fan_lbl) = parse_fan_pill(&status.fan, vertical_tall_h.is_some());
        specs.push(make_spec(
            text,
            fan_ico,
            Cow::Borrowed(fan_lbl),
            widgets.label_fan,
            theme.dialog,
            theme.fg_main,
            PillAction::Menu("fan".into()),
        ));
    }
    if let Some(secs) = status.recording_secs {
        let rec_lbl = format!("{:02}:{:02}", secs / 60, secs % 60);
        let sz = vertical_tall_h.unwrap_or_else(|| pill_width(text, Some(UiIcon::Stop), &rec_lbl, square_w, pad_x));
        specs.push(StatusPillSpec {
            icon: Some(UiIcon::Stop),
            label: Cow::Owned(rec_lbl),
            size_hint: sz,
            bg: theme.alert_bg,
            fg: theme.alert_fg,
            action: PillAction::StopRecording,
        });
    } else if widgets.show_capture {
        specs.push(StatusPillSpec {
            icon: Some(UiIcon::Camera),
            label: Cow::Borrowed(""),
            size_hint: icon_sz,
            bg: theme.dialog,
            fg: theme.fg_main,
            action: PillAction::Capture,
        });
    }
    if widgets.show_wallpaper {
        specs.push(StatusPillSpec {
            icon: Some(UiIcon::Wallpaper),
            label: Cow::Borrowed(""),
            size_hint: icon_sz,
            bg: theme.dialog,
            fg: theme.fg_main,
            action: PillAction::Wallpaper,
        });
    }
    specs
}

#[allow(clippy::too_many_arguments)]
fn finalize_bar_capsule(
    mut canvas: Canvas,
    hits: &mut [HitRect],
    cap_x: f32,
    cap_y: f32,
    cap_w: f32,
    cap_h: f32,
    full_w: u32,
    full_h: u32,
    bar_style: BarStyle,
    bar_r: f32,
    overlay_border: bool,
    border_col: Rgba,
    scale: i32,
) -> Option<RenderedBar> {
    if bar_style != BarStyle::Full {
        canvas.clip_rounded_rect_aa(bar_r);
        if overlay_border {
            canvas.stroke_rounded_rect(
                0.5,
                0.5,
                cap_w - 1.0,
                cap_h - 1.0,
                (bar_r - 0.5).max(0.0),
                1.0,
                border_col,
            );
        }
    }
    if bar_style == BarStyle::Dock {
        let mut full = Canvas::new(full_w, full_h, scale)?;
        full.blit_canvas(cap_x, cap_y, &canvas);
        for hit in hits.iter_mut() {
            hit.x += cap_x;
            hit.y += cap_y;
        }
        let cw_i = (canvas.pixmap.width() as i32 / scale.max(1)).max(1);
        let ch_i = (canvas.pixmap.height() as i32 / scale.max(1)).max(1);
        return Some(RenderedBar {
            canvas: full,
            hits: hits.to_vec(),
            capsule_rect: Some((cap_x.round() as i32, cap_y.round() as i32, cw_i, ch_i)),
        });
    }
    Some(RenderedBar {
        canvas,
        hits: hits.to_vec(),
        capsule_rect: None,
    })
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

fn parse_percent_u16(raw: &str) -> Option<u16> {
    for tok in raw.split_whitespace() {
        let digits: String = tok.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && tok.contains('%') {
            if let Ok(v) = digits.parse::<u16>() {
                return Some(v);
            }
        }
    }
    None
}

fn truncate_pill_label(s: &str, max_chars: usize) -> String {
    let cnt = s.chars().count();
    if cnt <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub(crate) fn wifi_icon_for_signal(signal: u8) -> UiIcon {
    if signal >= 67 {
        UiIcon::WifiHigh
    } else if signal >= 34 {
        UiIcon::WifiMid
    } else {
        UiIcon::WifiLow
    }
}

/// Format fan status text cleanly for horizontal (`"48°C · Auto"`) vs vertical (`"48°C"`) bars.
pub(crate) fn format_fan_bar_label(raw: &str, vertical: bool) -> &str {
    let clean = strip_leading_symbol(raw);
    if vertical {
        clean.split('·').next().unwrap_or(clean).trim()
    } else {
        clean
    }
}

pub(crate) fn parse_fan_pill(raw: &str, vertical: bool) -> (UiIcon, &str) {
    let full = strip_leading_symbol(raw);
    let shown = format_fan_bar_label(raw, vertical);
    let icon = if full.split_whitespace().any(|t| t == "S0") {
        UiIcon::FanOff
    } else if full.split_whitespace().any(|t| matches!(t, "S3" | "S4")) {
        UiIcon::FanMid
    } else if full.split_whitespace().any(|t| t == "S5") {
        UiIcon::FanHigh
    } else {
        UiIcon::Fan
    };
    (icon, if shown.is_empty() { "—" } else { shown })
}

pub(crate) fn parse_brightness_pill(raw: &str) -> (UiIcon, &str) {
    let clean = strip_leading_symbol(raw);
    let icon = match parse_percent_u16(clean) {
        Some(0..=35) => UiIcon::BrightnessLow,
        Some(36..=70) => UiIcon::BrightnessMid,
        _ => UiIcon::Brightness,
    };
    (icon, if clean.is_empty() { "—" } else { clean })
}

pub(crate) fn parse_network_pill(net: &BarNetworkStatus, vertical: bool) -> (UiIcon, String) {
    match net.kind {
        NetworkKind::Ethernet => {
            let lbl = if vertical {
                "LAN".to_string()
            } else if net.label.is_empty() {
                "Wired".to_string()
            } else {
                truncate_pill_label(&net.label, 14)
            };
            (UiIcon::Ethernet, lbl)
        }
        NetworkKind::Wifi => {
            let lbl = if vertical {
                format!("{}%", net.signal)
            } else if net.label.is_empty() {
                "Wi-Fi".to_string()
            } else {
                truncate_pill_label(&net.label, 14)
            };
            (wifi_icon_for_signal(net.signal), lbl)
        }
        NetworkKind::Offline => {
            let lbl = if net.wifi_enabled && !vertical {
                "Offline".to_string()
            } else {
                "Off".to_string()
            };
            (UiIcon::WifiOff, lbl)
        }
    }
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

pub(crate) fn parse_audio_pill(raw: &str) -> (UiIcon, &str) {
    let clean = strip_leading_symbol(raw);
    let low = clean.to_lowercase();
    let icon = if low.contains("mute") || raw.contains('🔇') {
        UiIcon::VolumeMute
    } else {
        match parse_percent_u16(clean) {
            Some(0) => UiIcon::VolumeMute,
            Some(1..=33) => UiIcon::VolumeLow,
            Some(34..=66) => UiIcon::VolumeMid,
            _ => UiIcon::Volume,
        }
    };
    (icon, if clean.is_empty() { "—" } else { clean })
}

fn pill_width(text: &mut TextEngine, icon: Option<UiIcon>, label: &str, min_w: f32, pad_x: f32) -> f32 {
    let ico_sz = BAR_ICON_SIZE * crate::icons::icon_scale_factor();
    if icon.is_some() && label.is_empty() {
        return (ico_sz + 2.0 * pad_x).ceil().max(min_w);
    }
    let tw = text.measure_width(label, FONT_SIZE);
    let w = if icon.is_some() {
        ico_sz + ICON_TEXT_GAP + tw + 2.0 * pad_x
    } else {
        tw + 2.0 * pad_x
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
    y: f32,
    pw: f32,
    ph: f32,
    pill_r: f32,
    icon: Option<UiIcon>,
    label: &str,
    bg: Rgba,
    fg: Rgba,
    inner_border: bool,
    action: PillAction,
) {
    let idx = hits.len();
    let hovered = hover_idx == Some(idx);
    let cy = y + ph * 0.5;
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
    canvas.fill_rounded_rect(x, y, pw, ph, pill_r, fill);
    if inner_border {
        canvas.stroke_rounded_rect(x, y, pw, ph, pill_r, 1.0, theme.border);
    }
    match (icon, label.is_empty()) {
        (Some(ic), true) => {
            draw_icon(canvas, ic, x + pw * 0.5, cy, BAR_ICON_SIZE, tcol);
        }
        (Some(ic), false) => {
            let ico_sz = BAR_ICON_SIZE * crate::icons::icon_scale_factor();
            let tw = text.measure_width(label, FONT_SIZE);
            let content_w = ico_sz + ICON_TEXT_GAP + tw;
            let start_x = x + (pw - content_w) * 0.5;
            draw_icon(canvas, ic, start_x + ico_sz * 0.5, cy, BAR_ICON_SIZE, tcol);
            canvas.draw_text_left(
                text,
                label,
                start_x + ico_sz + ICON_TEXT_GAP,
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
        y,
        w: pw,
        h: ph,
        action,
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_vertical_pill(
    canvas: &mut Canvas,
    text: &mut TextEngine,
    hits: &mut Vec<HitRect>,
    theme: &Theme,
    hover_idx: Option<usize>,
    x: f32,
    y: f32,
    pw: f32,
    ph: f32,
    pill_r: f32,
    icon: Option<UiIcon>,
    short_lbl: &str,
    bg: Rgba,
    fg: Rgba,
    inner_border: bool,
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
    canvas.fill_rounded_rect(x, y, pw, ph, pill_r, fill);
    if inner_border {
        canvas.stroke_rounded_rect(x, y, pw, ph, pill_r, 1.0, theme.border);
    }
    let cx = x + pw * 0.5;
    match (icon, short_lbl.is_empty()) {
        (Some(ic), true) => {
            draw_icon(canvas, ic, cx, y + ph * 0.5, BAR_ICON_SIZE, tcol);
        }
        (Some(ic), false) => {
            draw_icon(canvas, ic, cx, y + ph * 0.35, 13.5, tcol);
            canvas.draw_text_center(text, short_lbl, cx, y + ph * 0.76, 9.5, tcol, Some(pw - 4.0));
        }
        (None, _) => {
            canvas.draw_text_center(text, short_lbl, cx, y + ph * 0.5, 11.0, tcol, Some(pw - 4.0));
        }
    }
    hits.push(HitRect {
        x,
        y,
        w: pw,
        h: ph,
        action,
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_bar(
    width_logical: u32,
    height_logical: u32,
    edge: BarEdge,
    bar_style: BarStyle,
    border_radius: u8,
    window_gap_outer: u8,
    goth_corners: bool,
    dock_size: u8,
    dock_icon_style: DockIconStyle,
    dock_icon_radius: u8,
    widget_padding: u8,
    widget_padding_v: u8,
    inner_border: bool,
    overlay_border: bool,
    blur_backdrop: Option<(u32, u32, &[u8])>,
    scale: i32,
    theme: &Theme,
    text: &mut TextEngine,
    icon_resolver: &mut IconResolver,
    mon: &MonitorState,
    workspace_names: &std::collections::BTreeMap<String, String>,
    workspace_order: &[i32],
    workspace_show_names: bool,
    workspace_show_numbers: bool,
    workspace_show_icons: bool,
    workspace_show_layout: bool,
    workspace_show_dividers: bool,
    dock_items: &[DockItem],
    workspace_icons: &std::collections::BTreeMap<i32, Vec<String>>,
    status: &BarSharedStatus,
    bar_widgets: &BarWidgetsConfig,
    media: Option<&MediaStatus>,
    hover_idx: Option<usize>,
    show_desktop_tag: Option<i32>,
    dragging_dock: Option<usize>,
    dragging_ws: Option<i32>,
) -> Option<RenderedBar> {
    if edge.is_vertical() {
        return render_bar_vertical(
            width_logical,
            height_logical,
            edge,
            bar_style,
            border_radius,
            window_gap_outer,
            goth_corners,
            dock_size,
            dock_icon_style,
            dock_icon_radius,
            widget_padding,
            widget_padding_v,
            inner_border,
            overlay_border,
            blur_backdrop,
            scale,
            theme,
            text,
            icon_resolver,
            mon,
            workspace_names,
            workspace_order,
            workspace_show_names,
            workspace_show_numbers,
            workspace_show_icons,
            workspace_show_layout,
            workspace_show_dividers,
            dock_items,
            workspace_icons,
            status,
            bar_widgets,
            media,
            hover_idx,
            show_desktop_tag,
            dragging_dock,
            dragging_ws,
        );
    }
    render_bar_horizontal(
        width_logical,
        height_logical,
        edge,
        bar_style,
        border_radius,
        window_gap_outer,
        goth_corners,
        dock_size,
        dock_icon_style,
        dock_icon_radius,
        widget_padding,
        widget_padding_v,
        inner_border,
        overlay_border,
        blur_backdrop,
        scale,
        theme,
        text,
        icon_resolver,
        mon,
        workspace_names,
        workspace_order,
        workspace_show_names,
        workspace_show_numbers,
        workspace_show_icons,
        workspace_show_layout,
        workspace_show_dividers,
        dock_items,
        workspace_icons,
        status,
        bar_widgets,
        media,
        hover_idx,
        show_desktop_tag,
        dragging_dock,
        dragging_ws,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_bar_horizontal(
    width_logical: u32,
    height_logical: u32,
    edge: BarEdge,
    bar_style: BarStyle,
    border_radius: u8,
    window_gap_outer: u8,
    goth_corners: bool,
    dock_size: u8,
    dock_icon_style: DockIconStyle,
    dock_icon_radius: u8,
    widget_padding: u8,
    widget_padding_v: u8,
    inner_border: bool,
    overlay_border: bool,
    blur_backdrop: Option<(u32, u32, &[u8])>,
    scale: i32,
    theme: &Theme,
    text: &mut TextEngine,
    icon_resolver: &mut IconResolver,
    mon: &MonitorState,
    workspace_names: &std::collections::BTreeMap<String, String>,
    workspace_order: &[i32],
    workspace_show_names: bool,
    workspace_show_numbers: bool,
    workspace_show_icons: bool,
    workspace_show_layout: bool,
    workspace_show_dividers: bool,
    dock_items: &[DockItem],
    workspace_icons: &std::collections::BTreeMap<i32, Vec<String>>,
    status: &BarSharedStatus,
    bar_widgets: &BarWidgetsConfig,
    media: Option<&MediaStatus>,
    hover_idx: Option<usize>,
    show_desktop_tag: Option<i32>,
    dragging_dock: Option<usize>,
    dragging_ws: Option<i32>,
) -> Option<RenderedBar> {
    let ear_r = if goth_corners && bar_style == BarStyle::Full && border_radius > 0 {
        (border_radius.min(24) as u32).min(height_logical.saturating_sub(24))
    } else {
        0
    };
    let bar_h_log = height_logical - ear_r;
    let bar_y_off = if ear_r > 0 && edge == BarEdge::Bottom {
        ear_r as f32
    } else {
        0.0
    };
    let w = width_logical as f32;
    let h = bar_h_log as f32;
    let vp = widget_padding_v.clamp(0, 10) as f32;
    let edge_pad = if bar_style == BarStyle::Full {
        window_gap_outer.min(24) as f32
    } else {
        vp.max(4.0)
    };
    let pill_h = (h - 2.0 * vp).max(18.0).min(h);
    let pill_y = (h - pill_h) * 0.5;
    let square_w = pill_h.min((h - 10.0).max(22.0));
    let pad_x = widget_padding.clamp(4, 16) as f32;
    let gap = (pad_x * 0.55).round().clamp(3.0, 9.0);
    let ico_sz = BAR_ICON_SIZE * crate::icons::icon_scale_factor();
    let icon_pill_w = (ico_sz + 2.0 * pad_x).ceil().max(square_w);
    let (dock_icon_sz, dock_pill_w) = dock_slot_metrics(
        dock_size,
        pill_h,
        h,
        square_w,
        crate::icons::app_icon_scale_factor(),
        dock_icon_style,
    );
    let rad_px = border_radius.min(24) as f32;
    let pill_r = (rad_px * 0.72).min(pill_h * 0.5);
    let dock_pill_r = if dock_icon_radius == 0 {
        pill_r
    } else {
        (dock_icon_radius.min(16) as f32).min(pill_h * 0.5)
    };
    let slot_r = (pill_r - 2.0).max(0.0);

    // --- Center geometry ---
    let ws_slot = (pill_h - 4.0).max(14.0);
    let media_ctrl_w = 4.0 + 3.0 * ws_slot + 4.0;
    let badge_lbl = if status.notif_count > 9 {
        "9+".to_string()
    } else if status.notif_count > 0 {
        status.notif_count.to_string()
    } else {
        String::new()
    };
    let badge_w = if !status.dnd_enabled && !badge_lbl.is_empty() {
        (text.measure_width(&badge_lbl, 9.5) + 8.0).ceil().max(15.0)
    } else {
        0.0
    };
    let clk_right_extra = if status.dnd_enabled {
        12.0
    } else if badge_w > 0.0 {
        badge_w + 5.0
    } else if status.has_calendar_soon {
        12.0
    } else {
        0.0
    };
    let clk_w = (text.measure_width(&status.clock, FONT_SIZE) + 2.0 * pad_x + clk_right_extra)
        .ceil()
        .max(square_w);
    let center_total_w = if media.is_some() {
        clk_w + gap + media_ctrl_w
    } else {
        clk_w
    };

    let visible_tags = collect_visible_tags(mon, workspace_order);
    let ws_icon_sz = ((ws_slot - 4.0) * crate::icons::app_icon_scale_factor())
        .round()
        .clamp(12.0, (ws_slot - 1.0).max(12.0));
    let ws_icon_px = (ws_icon_sz as u32 * scale.max(1) as u32).max(18);
    let ws_icon_gap = 3.0f32;
    let ws_entries: Vec<(String, &[String], f32, f32, f32, f32)> = visible_tags
        .iter()
        .map(|t| {
            if show_desktop_tag == Some(t.index) && t.client_count == 0 {
                return (String::new(), &[][..], 0.0, 0.0, 0.0, ws_slot);
            }
            let icons: &[String] = if workspace_show_icons {
                workspace_icons.get(&t.index).map(|v| v.as_slice()).unwrap_or(&[])
            } else {
                &[]
            };
            let custom = lookup_workspace_name(workspace_names, &mon.name, t.index);
            let lbl = format_workspace_entry(
                t.index,
                custom,
                workspace_show_names,
                workspace_show_numbers,
                workspace_show_icons,
                !icons.is_empty(),
            );
            let tw = if lbl.is_empty() {
                0.0
            } else {
                text.measure_width(&lbl, FONT_SIZE)
            };
            let iw = if icons.is_empty() {
                0.0
            } else {
                (icons.len() as f32) * ws_icon_sz
                    + ((icons.len().saturating_sub(1)) as f32) * ws_icon_gap
            };
            let tg = if tw > 0.0 && iw > 0.0 { 5.0 } else { 0.0 };
            let ew = if tw == 0.0 && iw > 0.0 && icons.len() == 1 {
                ws_slot.max((iw + 6.0).ceil())
            } else if tw == 0.0 && iw > 0.0 {
                (iw + 10.0).ceil().max(ws_slot)
            } else if lbl.chars().count() <= 1 && iw == 0.0 {
                ws_slot
            } else {
                (tw + tg + iw + 12.0).ceil().max(ws_slot)
            };
            (lbl, icons, tw, tg, iw, ew)
        })
        .collect();
    let ws_slots_sum: f32 = ws_entries.iter().map(|(_, _, _, _, _, ew)| *ew).sum();
    let lay_lbl = if mon.layout_symbol.is_empty() {
        "T"
    } else {
        mon.layout_symbol.as_str()
    };

    let ws_pad = 2.0f32;
    let ws_gap = if workspace_show_dividers { 7.0f32 } else { 2.0f32 };
    let ws_y = pill_y + 2.0;
    let n_tags = visible_tags.len();
    let div_w = 7.0f32;
    let lay_slot_w = (text.measure_width(lay_lbl, FONT_SIZE) + 10.0)
        .ceil()
        .max(ws_slot);
    let ws_group_w = 2.0 * ws_pad
        + ws_slots_sum
        + (n_tags.saturating_sub(1) as f32) * ws_gap
        + if workspace_show_layout {
            div_w + lay_slot_w
        } else {
            0.0
        };

    let right_specs = build_status_pills(status, bar_widgets, theme, text, square_w, pad_x, icon_pill_w, None);
    let right_total_w = right_specs.iter().map(|s| s.size_hint).sum::<f32>()
        + (right_specs.len().saturating_sub(1) as f32) * gap;
    let dock_gap = (gap - 1.0).max(3.0);
    let dock_step = dock_pill_w + dock_gap;
    let sec_sep_w = gap + 7.0;

    let (cap_w, cap_x, clk_x, max_dock_fit) = if bar_style == BarStyle::Dock {
        let left_base_w = icon_pill_w + gap + ws_group_w;
        let fixed_w = (2.0 * edge_pad) + left_base_w + sec_sep_w + center_total_w + sec_sep_w + right_total_w;
        let avail_dock = (w - fixed_w - (gap + 3.0)).max(0.0);
        let fit = if dock_items.is_empty() || avail_dock < dock_pill_w {
            0
        } else {
            (((avail_dock - dock_pill_w) / dock_step).floor() as usize + 1).min(dock_items.len())
        };
        let dock_area_w = if fit == 0 {
            0.0
        } else {
            (gap + 3.0) + (fit as f32) * dock_pill_w + (fit.saturating_sub(1) as f32) * dock_gap
        };
        let total_dock_w = (fixed_w + dock_area_w).ceil().min(w).max(64.0);
        let dx = ((w - total_dock_w) * 0.5).floor().max(0.0);
        let cx_rel = edge_pad + left_base_w + dock_area_w + sec_sep_w;
        (total_dock_w, dx, cx_rel, fit)
    } else {
        (w, 0.0, (w - center_total_w) * 0.5, dock_items.len())
    };

    let mut canvas = Canvas::new(cap_w.round().max(1.0) as u32, bar_h_log, scale)?;
    if let Some((bw, bh, rgba)) = blur_backdrop {
        canvas.blit_rgba(-cap_x, -bar_y_off, w, height_logical as f32, bw, bh, rgba, true);
    }
    canvas.fill_rect(0.0, 0.0, cap_w, h, theme.bg);

    let mut hits: Vec<HitRect> = Vec::with_capacity(32);
    let cy = h * 0.5;
    let mut lx = edge_pad;

    // --- Left: Apps (icon-only, symmetric with Power & other icon pills) ---
    draw_pill(
        &mut canvas,
        text,
        &mut hits,
        theme,
        hover_idx,
        lx,
        pill_y,
        icon_pill_w,
        pill_h,
        pill_r,
        Some(UiIcon::Apps),
        "",
        theme.popover,
        theme.fg_main,
        inner_border,
        PillAction::Menu("apps".into()),
    );
    lx += icon_pill_w + gap;

    // --- Left: Workspaces & Layout (seamless segmented pill, layout right next to active workspace) ---
    canvas.fill_rounded_rect(lx, pill_y, ws_group_w, pill_h, pill_r, theme.dialog);
    if inner_border {
        canvas.stroke_rounded_rect(lx, pill_y, ws_group_w, pill_h, pill_r, 1.0, theme.border);
    }

    let mut cur_x = lx + ws_pad;
    for (i, t) in visible_tags.iter().enumerate() {
        let wx = cur_x;
        let (ref lbl, icons, tw, tg, iw, entry_w) = ws_entries[i];
        let hit_idx = hits.len();
        let hovered = hover_idx == Some(hit_idx);
        let is_dragged = dragging_ws == Some(t.index);
        if t.is_urgent {
            canvas.fill_rounded_rect(wx, ws_y, entry_w, ws_slot, slot_r, theme.alert_bg);
        } else if t.is_active {
            canvas.fill_rounded_rect(wx, ws_y, entry_w, ws_slot, slot_r, theme.active_bg);
        } else if is_dragged {
            canvas.fill_rounded_rect(wx, ws_y, entry_w, ws_slot, slot_r, theme.hover_btn);
        } else if hovered {
            canvas.fill_rounded_rect(wx, ws_y, entry_w, ws_slot, slot_r, theme.elevated);
        }
        if is_dragged {
            canvas.stroke_rounded_rect(
                wx + 0.5,
                ws_y + 0.5,
                entry_w - 1.0,
                ws_slot - 1.0,
                (slot_r - 0.5).max(0.0),
                1.25,
                theme.border_focus,
            );
        }
        let fg = if t.is_urgent {
            theme.alert_fg
        } else if t.is_active {
            theme.fg_dark
        } else {
            theme.fg_main
        };
        if show_desktop_tag == Some(t.index) && t.client_count == 0 {
            draw_icon(&mut canvas, UiIcon::Desktop, wx + entry_w * 0.5, cy, 14.0, fg);
        } else if !icons.is_empty() {
            let content_w = tw + tg + iw;
            let mut cx_cur = wx + (entry_w - content_w) * 0.5;
            if !lbl.is_empty() {
                canvas.draw_text_left(text, lbl, cx_cur, cy, FONT_SIZE, fg, None);
                cx_cur += tw + tg;
            }
            let iy = cy - ws_icon_sz * 0.5;
            for icon_name in icons {
                if let Some(cached) = icon_resolver.get_icon(icon_name, ws_icon_px) {
                    canvas.blit_rgba(
                        cx_cur,
                        iy,
                        ws_icon_sz,
                        ws_icon_sz,
                        cached.width,
                        cached.height,
                        &cached.premul_rgba,
                        true,
                    );
                } else {
                    draw_icon(
                        &mut canvas,
                        UiIcon::AppFallback,
                        cx_cur + ws_icon_sz * 0.5,
                        cy,
                        (ws_icon_sz * 0.72).max(11.0),
                        fg,
                    );
                }
                cx_cur += ws_icon_sz + ws_icon_gap;
            }
        } else {
            canvas.draw_text_center(text, lbl, wx + entry_w * 0.5, cy, FONT_SIZE, fg, None);
        }
        hits.push(HitRect {
            x: wx,
            y: pill_y,
            w: entry_w,
            h: pill_h,
            action: PillAction::Workspace(t.index),
        });
        cur_x += entry_w;

        if i + 1 < n_tags {
            if workspace_show_dividers {
                canvas.fill_rounded_rect(cur_x + 3.0, cy - 6.0, 1.0, 12.0, 0.5, theme.border);
            }
            cur_x += ws_gap;
        }
    }
    if workspace_show_layout {
        canvas.fill_rounded_rect(cur_x + 3.0, cy - 6.0, 1.0, 12.0, 0.5, theme.border);
        cur_x += div_w;
        let lay_x = cur_x;
        let lay_hit_idx = hits.len();
        let lay_hovered = hover_idx == Some(lay_hit_idx);
        if lay_hovered {
            canvas.fill_rounded_rect(lay_x, ws_y, lay_slot_w, ws_slot, slot_r, theme.elevated);
        }
        let lay_fg = if lay_hovered {
            theme.fg_main
        } else {
            theme.fg_muted
        };
        canvas.draw_text_center(
            text,
            lay_lbl,
            lay_x + lay_slot_w * 0.5,
            cy,
            FONT_SIZE,
            lay_fg,
            None,
        );
        hits.push(HitRect {
            x: lay_x,
            y: pill_y,
            w: lay_slot_w,
            h: pill_h,
            action: PillAction::Layout,
        });
    }
    lx += ws_group_w + gap;

    // --- Left: Dock (pinned + running + minimized app icons) ---
    let icon_target_px = (dock_icon_sz as u32 * scale.max(1) as u32).max(24);
    let ind_y = if edge == BarEdge::Top {
        if vp <= 2.0 { 0.5 } else { (pill_y - 3.5).max(0.5) }
    } else if vp <= 2.0 {
        h - 2.5
    } else {
        (pill_y + pill_h + 1.5).min(h - 2.5)
    };
    let dock_limit = if bar_style == BarStyle::Dock {
        lx + (gap + 3.0) + (max_dock_fit as f32) * dock_pill_w + (max_dock_fit as f32) * dock_gap
    } else {
        clk_x - 12.0
    };
    if max_dock_fit > 0 && !dock_items.is_empty() && lx + dock_pill_w + gap + 3.0 <= dock_limit {
        canvas.fill_rounded_rect(lx + 1.0, cy - 7.0, 1.0, 14.0, 0.5, theme.border);
        lx += gap + 3.0;
        for (di, item) in dock_items.iter().take(max_dock_fit).enumerate() {
            if bar_style != BarStyle::Dock && lx + dock_pill_w > clk_x - 12.0 {
                break;
            }
            let hit_idx = hits.len();
            let hovered = hover_idx == Some(hit_idx);
            let is_dragged = dragging_dock == Some(di);
            let bg_opt = dock_item_bg(item, hovered, is_dragged, dock_icon_style, theme);
            if let Some(bg) = bg_opt {
                canvas.fill_rounded_rect(lx, pill_y, dock_pill_w, pill_h, dock_pill_r, bg);
            }
            if is_dragged {
                canvas.stroke_rounded_rect(lx, pill_y, dock_pill_w, pill_h, dock_pill_r, 1.5, theme.active_bg);
            } else if item.state == DockState::Minimized && dock_icon_style != DockIconStyle::Icon {
                canvas.stroke_rounded_rect(lx, pill_y, dock_pill_w, pill_h, dock_pill_r, 1.0, theme.border);
            } else if inner_border && bg_opt.is_some() {
                canvas.stroke_rounded_rect(lx, pill_y, dock_pill_w, pill_h, dock_pill_r, 1.0, theme.border);
            }

            let alpha = if item.state == DockState::Minimized {
                0.45
            } else {
                1.0
            };
            let ix = lx + (dock_pill_w - dock_icon_sz) * 0.5;
            let iy = cy - dock_icon_sz * 0.5;
            if let Some(cached) = icon_resolver.get_icon(&item.icon_name, icon_target_px) {
                canvas.blit_rgba_alpha(
                    ix,
                    iy,
                    dock_icon_sz,
                    dock_icon_sz,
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
                draw_icon(&mut canvas, UiIcon::AppFallback, lx + dock_pill_w * 0.5, cy, BAR_ICON_SIZE, ico_col);
            }

            match item.state {
                DockState::Focused => {
                    let bw = 12.0;
                    canvas.fill_rounded_rect(
                        lx + (dock_pill_w - bw) * 0.5,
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
                        lx + (dock_pill_w - bw) * 0.5,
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
                        lx + (dock_pill_w - bw) * 0.5,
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
                y: pill_y,
                w: dock_pill_w,
                h: pill_h,
                action: PillAction::Dock(di),
            });
            lx += dock_pill_w + dock_gap;
        }
    }

    if bar_style == BarStyle::Dock {
        canvas.fill_rounded_rect(clk_x - (sec_sep_w * 0.5).round(), cy - 7.0, 1.0, 14.0, 0.5, theme.border);
        canvas.fill_rounded_rect(
            clk_x + center_total_w + (sec_sep_w * 0.5).round(),
            cy - 7.0,
            1.0,
            14.0,
            0.5,
            theme.border,
        );
    }

    // --- Center: Clickable Clock (Calendar + Notifications) ---
    let clk_hit_idx = hits.len();
    let clk_hov = hover_idx == Some(clk_hit_idx);
    let clk_bg = if clk_hov { theme.elevated } else { theme.dialog };
    canvas.fill_rounded_rect(clk_x, pill_y, clk_w, pill_h, pill_r, clk_bg);
    if inner_border {
        canvas.stroke_rounded_rect(clk_x, pill_y, clk_w, pill_h, pill_r, 1.0, theme.border);
    }
    let text_cx = if clk_right_extra > 0.0 {
        clk_x + (clk_w - clk_right_extra) * 0.5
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
    } else if badge_w > 0.0 {
        let bx = clk_x + clk_w - badge_w - 6.0;
        let bh = 15.0f32;
        canvas.fill_rounded_rect(bx, cy - bh * 0.5, badge_w, bh, bh * 0.5, theme.active_bg);
        canvas.draw_text_center(text, &badge_lbl, bx + badge_w * 0.5, cy, 9.5, theme.fg_dark, None);
    } else if status.has_calendar_soon {
        canvas.fill_circle(clk_x + clk_w - 11.0, cy, 2.8, theme.active_bg);
    }
    hits.push(HitRect {
        x: clk_x,
        y: pill_y,
        w: clk_w,
        h: pill_h,
        action: PillAction::Calendar,
    });

    // --- Right-to-left: Power, Audio, Brightness, PowerProfile, Fan, Capture, Wallpaper ---
    let mut rx = cap_w - edge_pad;
    for sp in right_specs {
        rx -= sp.size_hint;
        draw_pill(
            &mut canvas,
            text,
            &mut hits,
            theme,
            hover_idx,
            rx,
            pill_y,
            sp.size_hint,
            pill_h,
            pill_r,
            sp.icon,
            &sp.label,
            sp.bg,
            sp.fg,
            inner_border,
            sp.action,
        );
        rx -= gap;
    }

    // --- Center-right: Centered compact MPRIS2 Media Controls next to Clock (no track text) ---
    if let Some(media) = media {
        let mx = clk_x + clk_w + gap;
        if mx + media_ctrl_w <= rx - 2.0 {
            let m_pad = 2.0f32;
            let btn_gap = 2.0f32;
            canvas.fill_rounded_rect(mx, pill_y, media_ctrl_w, pill_h, pill_r, theme.dialog);
            if inner_border {
                canvas.stroke_rounded_rect(mx, pill_y, media_ctrl_w, pill_h, pill_r, 1.0, theme.border);
            }

            let btn_specs = [
                (UiIcon::MediaPrev, PillAction::MediaPrev, false),
                (
                    if media.playing {
                        UiIcon::MediaPause
                    } else {
                        UiIcon::MediaPlay
                    },
                    PillAction::MediaPlayPause,
                    media.playing,
                ),
                (UiIcon::MediaNext, PillAction::MediaNext, false),
            ];
            let mut bx = mx + m_pad;
            for (ico, act, _active) in btn_specs {
                let hidx = hits.len();
                let hovered = hover_idx == Some(hidx);
                if hovered {
                    canvas.fill_rounded_rect(bx, ws_y, ws_slot, ws_slot, slot_r, theme.elevated);
                }
                let ifg = theme.fg_main;
                draw_icon(&mut canvas, ico, bx + ws_slot * 0.5, cy, 13.5, ifg);
                hits.push(HitRect {
                    x: bx,
                    y: pill_y,
                    w: ws_slot,
                    h: pill_h,
                    action: act,
                });
                bx += ws_slot + btn_gap;
            }
        }
    }

    let bar_r = rad_px.min(cap_w * 0.5).min(h * 0.5);
    if ear_r > 0 {
        let mut full = Canvas::new(width_logical, height_logical, scale)?;
        if let Some((bw, bh, rgba)) = blur_backdrop {
            full.blit_rgba(0.0, 0.0, width_logical as f32, height_logical as f32, bw, bh, rgba, true);
        }
        full.fill_rect(0.0, 0.0, width_logical as f32, height_logical as f32, theme.bg);
        full.apply_goth_corners_mask(edge, ear_r as f32);
        full.clear_logical_rect(0.0, bar_y_off, width_logical as f32, h);
        full.blit_canvas(0.0, bar_y_off, &canvas);
        for hit in hits.iter_mut() {
            hit.y += bar_y_off;
        }
        return Some(RenderedBar {
            canvas: full,
            hits,
            capsule_rect: Some((0, bar_y_off.round() as i32, width_logical as i32, bar_h_log as i32)),
        });
    }
    finalize_bar_capsule(
        canvas,
        &mut hits,
        cap_x,
        0.0,
        cap_w,
        h,
        width_logical,
        bar_h_log,
        bar_style,
        bar_r,
        overlay_border,
        theme.border,
        scale,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_bar_vertical(
    width_logical: u32,
    height_logical: u32,
    edge: BarEdge,
    bar_style: BarStyle,
    border_radius: u8,
    window_gap_outer: u8,
    goth_corners: bool,
    dock_size: u8,
    dock_icon_style: DockIconStyle,
    dock_icon_radius: u8,
    widget_padding: u8,
    widget_padding_v: u8,
    inner_border: bool,
    overlay_border: bool,
    blur_backdrop: Option<(u32, u32, &[u8])>,
    scale: i32,
    theme: &Theme,
    text: &mut TextEngine,
    icon_resolver: &mut IconResolver,
    mon: &MonitorState,
    _workspace_names: &std::collections::BTreeMap<String, String>,
    workspace_order: &[i32],
    _workspace_show_names: bool,
    _workspace_show_numbers: bool,
    workspace_show_icons: bool,
    workspace_show_layout: bool,
    workspace_show_dividers: bool,
    dock_items: &[DockItem],
    workspace_icons: &std::collections::BTreeMap<i32, Vec<String>>,
    status: &BarSharedStatus,
    bar_widgets: &BarWidgetsConfig,
    media: Option<&MediaStatus>,
    hover_idx: Option<usize>,
    show_desktop_tag: Option<i32>,
    dragging_dock: Option<usize>,
    dragging_ws: Option<i32>,
) -> Option<RenderedBar> {
    let ear_r = if goth_corners && bar_style == BarStyle::Full && border_radius > 0 {
        (border_radius.min(24) as u32).min(width_logical.saturating_sub(24))
    } else {
        0
    };
    let bar_w_log = width_logical - ear_r;
    let bar_x_off = if ear_r > 0 && edge == BarEdge::Right {
        ear_r as f32
    } else {
        0.0
    };
    let w = bar_w_log as f32;
    let h = height_logical as f32;
    let vp = widget_padding_v.clamp(0, 10) as f32;
    let edge_pad = if bar_style == BarStyle::Full {
        window_gap_outer.min(24) as f32
    } else {
        vp.max(4.0)
    };
    let pill_w = (w - 2.0 * vp).max(20.0).min(w);
    let pill_x = (w - pill_w) * 0.5;
    let cx = w * 0.5;
    let pad = widget_padding.clamp(4, 16) as f32;
    let gap = (pad * 0.55).round().clamp(3.0, 9.0);
    let (dock_icon_sz, dock_pill_h) = dock_slot_metrics(
        dock_size,
        pill_w,
        w,
        pill_w.min((w - 10.0).max(24.0)),
        crate::icons::app_icon_scale_factor(),
        dock_icon_style,
    );
    let rad_px = border_radius.min(24) as f32;
    let pill_r = (rad_px * 0.72).min(pill_w * 0.5);
    let dock_pill_r = if dock_icon_radius == 0 {
        pill_r
    } else {
        (dock_icon_radius.min(16) as f32).min(pill_w * 0.5)
    };
    let slot_r = (pill_r - 2.0).max(0.0);

    // Center Clock + optional Media controls height
    let ws_slot = (pill_w - 4.0).max(16.0);
    let clk_h = (32.0 + pad * 0.7).round();
    let media_ctrl_h = 4.0 + 3.0 * ws_slot + 4.0;
    let center_total_h = if media.is_some() {
        clk_h + gap + media_ctrl_h
    } else {
        clk_h
    };

    let visible_tags = collect_visible_tags(mon, workspace_order);
    let lay_lbl = if mon.layout_symbol.is_empty() {
        "T"
    } else {
        mon.layout_symbol.as_str()
    };

    let ws_pad = 2.0f32;
    let ws_gap = if workspace_show_dividers { 7.0f32 } else { 2.0f32 };
    let ws_x = pill_x + 2.0;
    let n_tags = visible_tags.len();
    let div_h = 7.0f32;
    let lay_slot_h = ws_slot;
    let ws_group_h = 2.0 * ws_pad
        + (n_tags as f32) * ws_slot
        + (n_tags.saturating_sub(1) as f32) * ws_gap
        + if workspace_show_layout {
            div_h + lay_slot_h
        } else {
            0.0
        };

    let tall_h = (pill_w + 10.0).max(36.0);
    let bot_specs = build_status_pills(status, bar_widgets, theme, text, pill_w, pad, pill_w, Some(tall_h));
    let bot_total_h = bot_specs.iter().map(|s| s.size_hint).sum::<f32>()
        + (bot_specs.len().saturating_sub(1) as f32) * gap;
    let dock_gap_v = 4.0f32;
    let dock_step_v = dock_pill_h + dock_gap_v;
    let sec_sep_h = gap + 7.0;

    let (cap_h, cap_y, clk_y, max_dock_fit) = if bar_style == BarStyle::Dock {
        let top_base_h = pill_w + gap + ws_group_h;
        let fixed_h = (2.0 * edge_pad) + top_base_h + sec_sep_h + center_total_h + sec_sep_h + bot_total_h;
        let avail_dock = (h - fixed_h - (gap + 3.0)).max(0.0);
        let fit = if dock_items.is_empty() || avail_dock < dock_pill_h {
            0
        } else {
            (((avail_dock - dock_pill_h) / dock_step_v).floor() as usize + 1).min(dock_items.len())
        };
        let dock_area_h = if fit == 0 {
            0.0
        } else {
            (gap + 3.0) + (fit as f32) * dock_pill_h + (fit.saturating_sub(1) as f32) * dock_gap_v
        };
        let total_dock_h = (fixed_h + dock_area_h).ceil().min(h).max(64.0);
        let dy = ((h - total_dock_h) * 0.5).floor().max(0.0);
        let cy_rel = edge_pad + top_base_h + dock_area_h + sec_sep_h;
        (total_dock_h, dy, cy_rel, fit)
    } else {
        (h, 0.0, (h - center_total_h) * 0.5, dock_items.len())
    };

    let mut canvas = Canvas::new(bar_w_log, cap_h.round().max(1.0) as u32, scale)?;
    if let Some((bw, bh, rgba)) = blur_backdrop {
        canvas.blit_rgba(-bar_x_off, -cap_y, width_logical as f32, h, bw, bh, rgba, true);
    }
    canvas.fill_rect(0.0, 0.0, w, cap_h, theme.bg);
    let mut hits: Vec<HitRect> = Vec::with_capacity(32);

    // --- Top: Apps ---
    let mut ly = edge_pad;
    draw_vertical_pill(
        &mut canvas,
        text,
        &mut hits,
        theme,
        hover_idx,
        pill_x,
        ly,
        pill_w,
        pill_w,
        pill_r,
        Some(UiIcon::Apps),
        "",
        theme.popover,
        theme.fg_main,
        inner_border,
        PillAction::Menu("apps".into()),
    );
    ly += pill_w + gap;

    // --- Top: Vertical Workspaces & Layout segmented pill ---
    canvas.fill_rounded_rect(pill_x, ly, pill_w, ws_group_h, pill_r, theme.dialog);
    if inner_border {
        canvas.stroke_rounded_rect(pill_x, ly, pill_w, ws_group_h, pill_r, 1.0, theme.border);
    }

    let ws_icon_sz_v = ((ws_slot - 4.0) * crate::icons::app_icon_scale_factor())
        .round()
        .clamp(12.0, (ws_slot - 1.0).max(12.0));
    let ws_icon_px_v = (ws_icon_sz_v as u32 * scale.max(1) as u32).max(18);
    let mut cur_y = ly + ws_pad;
    for (i, t) in visible_tags.iter().enumerate() {
        let wy = cur_y;
        let hit_idx = hits.len();
        let hovered = hover_idx == Some(hit_idx);
        let is_dragged = dragging_ws == Some(t.index);
        if t.is_urgent {
            canvas.fill_rounded_rect(ws_x, wy, ws_slot, ws_slot, slot_r, theme.alert_bg);
        } else if t.is_active {
            canvas.fill_rounded_rect(ws_x, wy, ws_slot, ws_slot, slot_r, theme.active_bg);
        } else if is_dragged {
            canvas.fill_rounded_rect(ws_x, wy, ws_slot, ws_slot, slot_r, theme.hover_btn);
        } else if hovered {
            canvas.fill_rounded_rect(ws_x, wy, ws_slot, ws_slot, slot_r, theme.elevated);
        }
        if is_dragged {
            canvas.stroke_rounded_rect(
                ws_x + 0.5,
                wy + 0.5,
                ws_slot - 1.0,
                ws_slot - 1.0,
                (slot_r - 0.5).max(0.0),
                1.25,
                theme.border_focus,
            );
        }
        let fg = if t.is_urgent {
            theme.alert_fg
        } else if t.is_active {
            theme.fg_dark
        } else {
            theme.fg_main
        };
        if show_desktop_tag == Some(t.index) && t.client_count == 0 {
            draw_icon(&mut canvas, UiIcon::Desktop, cx, wy + ws_slot * 0.5, 13.0, fg);
        } else if let Some(first_ico) = workspace_show_icons
            .then(|| workspace_icons.get(&t.index).and_then(|v| v.first()))
            .flatten()
        {
            let ix = cx - ws_icon_sz_v * 0.5;
            let iy = wy + (ws_slot - ws_icon_sz_v) * 0.5;
            if let Some(cached) = icon_resolver.get_icon(first_ico, ws_icon_px_v) {
                canvas.blit_rgba(
                    ix,
                    iy,
                    ws_icon_sz_v,
                    ws_icon_sz_v,
                    cached.width,
                    cached.height,
                    &cached.premul_rgba,
                    true,
                );
            } else {
                draw_icon(
                    &mut canvas,
                    UiIcon::AppFallback,
                    cx,
                    wy + ws_slot * 0.5,
                    (ws_icon_sz_v * 0.72).max(11.0),
                    fg,
                );
            }
        } else {
            canvas.draw_text_center(text, &t.index.to_string(), cx, wy + ws_slot * 0.5, FONT_SIZE, fg, None);
        }
        hits.push(HitRect {
            x: pill_x,
            y: wy,
            w: pill_w,
            h: ws_slot,
            action: PillAction::Workspace(t.index),
        });
        cur_y += ws_slot;

        if i + 1 < n_tags {
            if workspace_show_dividers {
                canvas.fill_rounded_rect(cx - 6.0, cur_y + 3.0, 12.0, 1.0, 0.5, theme.border);
            }
            cur_y += ws_gap;
        }
    }
    if workspace_show_layout {
        canvas.fill_rounded_rect(cx - 6.0, cur_y + 3.0, 12.0, 1.0, 0.5, theme.border);
        cur_y += div_h;
        let lay_y = cur_y;
        let lay_hit_idx = hits.len();
        let lay_hovered = hover_idx == Some(lay_hit_idx);
        if lay_hovered {
            canvas.fill_rounded_rect(ws_x, lay_y, ws_slot, lay_slot_h, slot_r, theme.elevated);
        }
        let lay_fg = if lay_hovered {
            theme.fg_main
        } else {
            theme.fg_muted
        };
        canvas.draw_text_center(text, lay_lbl, cx, lay_y + lay_slot_h * 0.5, FONT_SIZE, lay_fg, None);
        hits.push(HitRect {
            x: pill_x,
            y: lay_y,
            w: pill_w,
            h: lay_slot_h,
            action: PillAction::Layout,
        });
    }
    ly += ws_group_h + gap;

    // --- Top: Vertical Dock ---
    let icon_target_px = (dock_icon_sz as u32 * scale.max(1) as u32).max(24);
    let ind_x = if edge == BarEdge::Left {
        2.5
    } else {
        w - 4.5
    };
    let dock_limit = if bar_style == BarStyle::Dock {
        ly + (gap + 3.0) + (max_dock_fit as f32) * dock_pill_h + (max_dock_fit as f32) * dock_gap_v
    } else {
        clk_y - 10.0
    };
    if max_dock_fit > 0 && !dock_items.is_empty() && ly + dock_pill_h + gap + 3.0 <= dock_limit {
        canvas.fill_rounded_rect(cx - 7.0, ly + 1.0, 14.0, 1.0, 0.5, theme.border);
        ly += gap + 3.0;
        for (di, item) in dock_items.iter().take(max_dock_fit).enumerate() {
            if bar_style != BarStyle::Dock && ly + dock_pill_h > clk_y - 10.0 {
                break;
            }
            let hit_idx = hits.len();
            let hovered = hover_idx == Some(hit_idx);
            let is_dragged = dragging_dock == Some(di);
            let bg_opt = dock_item_bg(item, hovered, is_dragged, dock_icon_style, theme);
            if let Some(bg) = bg_opt {
                canvas.fill_rounded_rect(pill_x, ly, pill_w, dock_pill_h, dock_pill_r, bg);
            }
            if is_dragged {
                canvas.stroke_rounded_rect(pill_x, ly, pill_w, dock_pill_h, dock_pill_r, 1.5, theme.active_bg);
            } else if item.state == DockState::Minimized && dock_icon_style != DockIconStyle::Icon {
                canvas.stroke_rounded_rect(pill_x, ly, pill_w, dock_pill_h, dock_pill_r, 1.0, theme.border);
            } else if inner_border && bg_opt.is_some() {
                canvas.stroke_rounded_rect(pill_x, ly, pill_w, dock_pill_h, dock_pill_r, 1.0, theme.border);
            }
            let alpha = if item.state == DockState::Minimized { 0.45 } else { 1.0 };
            let ix = cx - dock_icon_sz * 0.5;
            let iy = ly + (dock_pill_h - dock_icon_sz) * 0.5;
            if let Some(cached) = icon_resolver.get_icon(&item.icon_name, icon_target_px) {
                canvas.blit_rgba_alpha(
                    ix,
                    iy,
                    dock_icon_sz,
                    dock_icon_sz,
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
                draw_icon(&mut canvas, UiIcon::AppFallback, cx, ly + dock_pill_h * 0.5, BAR_ICON_SIZE, ico_col);
            }
            match item.state {
                DockState::Focused => {
                    let bh = 12.0;
                    canvas.fill_rounded_rect(ind_x, ly + (dock_pill_h - bh) * 0.5, 2.0, bh, 1.0, theme.active_bg);
                }
                DockState::Running => {
                    let bh = 6.0;
                    canvas.fill_rounded_rect(ind_x, ly + (dock_pill_h - bh) * 0.5, 2.0, bh, 1.0, theme.fg_soft);
                }
                DockState::Minimized => {
                    let bh = 4.0;
                    canvas.fill_rounded_rect(ind_x, ly + (dock_pill_h - bh) * 0.5, 2.0, bh, 1.0, theme.fg_muted);
                }
                DockState::Pinned => {}
            }
            hits.push(HitRect {
                x: pill_x,
                y: ly,
                w: pill_w,
                h: dock_pill_h,
                action: PillAction::Dock(di),
            });
            ly += dock_pill_h + dock_gap_v;
        }
    }

    if bar_style == BarStyle::Dock {
        canvas.fill_rounded_rect(cx - 7.0, clk_y - (sec_sep_h * 0.5).round(), 14.0, 1.0, 0.5, theme.border);
        canvas.fill_rounded_rect(
            cx - 7.0,
            clk_y + center_total_h + (sec_sep_h * 0.5).round(),
            14.0,
            1.0,
            0.5,
            theme.border,
        );
    }

    // --- Center: 2-line Clock + vertical Media Controls ---
    let now = Local::now();
    let clk_hit_idx = hits.len();
    let clk_hov = hover_idx == Some(clk_hit_idx);
    canvas.fill_rounded_rect(
        pill_x,
        clk_y,
        pill_w,
        clk_h,
        pill_r,
        if clk_hov { theme.elevated } else { theme.dialog },
    );
    if inner_border {
        canvas.stroke_rounded_rect(pill_x, clk_y, pill_w, clk_h, pill_r, 1.0, theme.border);
    }
    canvas.draw_text_center(text, &now.format("%H").to_string(), cx, clk_y + 12.0, 12.0, theme.fg_main, None);
    canvas.draw_text_center(text, &now.format("%M").to_string(), cx, clk_y + 26.0, 12.0, theme.fg_main, None);
    if status.dnd_enabled {
        canvas.fill_circle(pill_x + pill_w - 5.0, clk_y + 5.0, 2.3, theme.alert_fg);
    } else if status.notif_count > 0 || status.has_calendar_soon {
        canvas.fill_circle(pill_x + pill_w - 5.0, clk_y + 5.0, 2.4, theme.active_bg);
    }
    hits.push(HitRect {
        x: pill_x,
        y: clk_y,
        w: pill_w,
        h: clk_h,
        action: PillAction::Calendar,
    });

    // --- Bottom-to-top: System Pills ---
    let mut by = cap_h - edge_pad;
    for sp in bot_specs {
        by -= sp.size_hint;
        draw_vertical_pill(
            &mut canvas,
            text,
            &mut hits,
            theme,
            hover_idx,
            pill_x,
            by,
            pill_w,
            sp.size_hint,
            pill_r,
            sp.icon,
            &sp.label,
            sp.bg,
            sp.fg,
            inner_border,
            sp.action,
        );
        by -= gap;
    }

    if let Some(media) = media {
        let my = clk_y + clk_h + gap;
        if my + media_ctrl_h <= by - 2.0 {
            let m_pad = 2.0f32;
            let btn_gap = 2.0f32;
            canvas.fill_rounded_rect(pill_x, my, pill_w, media_ctrl_h, pill_r, theme.dialog);
            if inner_border {
                canvas.stroke_rounded_rect(pill_x, my, pill_w, media_ctrl_h, pill_r, 1.0, theme.border);
            }
            let btn_specs = [
                (UiIcon::MediaPrev, PillAction::MediaPrev, false),
                (
                    if media.playing { UiIcon::MediaPause } else { UiIcon::MediaPlay },
                    PillAction::MediaPlayPause,
                    media.playing,
                ),
                (UiIcon::MediaNext, PillAction::MediaNext, false),
            ];
            let mut mby = my + m_pad;
            for (ico, act, _active) in btn_specs {
                let hidx = hits.len();
                let hovered = hover_idx == Some(hidx);
                if hovered {
                    canvas.fill_rounded_rect(ws_x, mby, ws_slot, ws_slot, slot_r, theme.elevated);
                }
                let ifg = theme.fg_main;
                draw_icon(&mut canvas, ico, cx, mby + ws_slot * 0.5, 12.5, ifg);
                hits.push(HitRect {
                    x: pill_x,
                    y: mby,
                    w: pill_w,
                    h: ws_slot,
                    action: act,
                });
                mby += ws_slot + btn_gap;
            }
        }
    }

    let bar_r = rad_px.min(w * 0.5).min(cap_h * 0.5);
    if ear_r > 0 {
        let mut full = Canvas::new(width_logical, height_logical, scale)?;
        if let Some((bw, bh, rgba)) = blur_backdrop {
            full.blit_rgba(0.0, 0.0, width_logical as f32, height_logical as f32, bw, bh, rgba, true);
        }
        full.fill_rect(0.0, 0.0, width_logical as f32, height_logical as f32, theme.bg);
        full.apply_goth_corners_mask(edge, ear_r as f32);
        full.clear_logical_rect(bar_x_off, 0.0, w, height_logical as f32);
        full.blit_canvas(bar_x_off, 0.0, &canvas);
        for hit in hits.iter_mut() {
            hit.x += bar_x_off;
        }
        return Some(RenderedBar {
            canvas: full,
            hits,
            capsule_rect: Some((bar_x_off.round() as i32, 0, bar_w_log as i32, height_logical as i32)),
        });
    }
    finalize_bar_capsule(
        canvas,
        &mut hits,
        0.0,
        cap_y,
        w,
        cap_h,
        bar_w_log,
        height_logical,
        bar_style,
        bar_r,
        overlay_border,
        theme.border,
        scale,
    )
}

pub fn handle_bar_click(connector: &str, action: &PillAction, right_click: bool) -> Option<String> {
    match action {
        PillAction::Menu(kind) => {
            if !right_click {
                return Some(kind.clone());
            }
        }
        PillAction::Dock(_)
        | PillAction::Capture
        | PillAction::StopRecording
        | PillAction::MediaPrev
        | PillAction::MediaPlayPause
        | PillAction::MediaNext => {}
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
        PillAction::Network => {
            if right_click {
                spawn_detached("nm-connection-editor", &[]);
            } else {
                return Some("network".into());
            }
        }
        PillAction::Workspace(idx) => {
            if right_click {
                return Some(format!("workspace:{idx}"));
            }
            focus_monitor_tag(connector, *idx);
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
                spawn_detached(&script_path("power-profile.sh"), &["cycle"]);
            }
        }
        PillAction::Wallpaper => {
            if right_click {
                spawn_detached(&script_path("wallpaper.sh"), &["random"]);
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
            spawn_detached(&script_path("brightness.sh"), &[if up { "up" } else { "down" }, "5"]);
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

pub fn focus_monitor_tag(connector: &str, tag: i32) {
    let conn = connector.to_string();
    std::thread::spawn(move || {
        crate::system::mmsg_dispatch_sync(&[&format!("focusmon,{conn}")]);
        crate::system::mmsg_dispatch_sync(&[&format!("view,{tag}")]);
    });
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

#[cfg(test)]
mod tests {
    use super::{
        build_status_pills, dock_slot_metrics, format_fan_bar_label, format_workspace_entry,
        parse_audio_pill, parse_brightness_pill, parse_fan_pill, parse_network_pill,
        BarSharedStatus, PillAction,
    };
    use crate::icons::UiIcon;
    use crate::render::TextEngine;
    use crate::system::{BarNetworkStatus, BarWidgetsConfig, DockIconStyle, NetworkKind};
    use crate::theme::Theme;

    #[test]
    fn fan_label_drops_mode_only_in_vertical_bar() {
        assert_eq!(format_fan_bar_label("❂ 48°C · Auto", true), "48°C");
        assert_eq!(format_fan_bar_label("❂ 48°C · Auto", false), "48°C · Auto");
        assert_eq!(format_fan_bar_label("❂ —", true), "—");
    }

    #[test]
    fn dynamic_symbolic_pill_parsers_map_levels() {
        assert_eq!(parse_audio_pill("♪ Mute").0, UiIcon::VolumeMute);
        assert_eq!(parse_audio_pill("♪ 0%").0, UiIcon::VolumeMute);
        assert_eq!(parse_audio_pill("♪ 20% BT").0, UiIcon::VolumeLow);
        assert_eq!(parse_audio_pill("♪ 55%").0, UiIcon::VolumeMid);
        assert_eq!(parse_audio_pill("♪ 85%").0, UiIcon::Volume);

        assert_eq!(parse_brightness_pill("☀ 25%").0, UiIcon::BrightnessLow);
        assert_eq!(parse_brightness_pill("☀ 55%").0, UiIcon::BrightnessMid);
        assert_eq!(parse_brightness_pill("☀ 90%").0, UiIcon::Brightness);

        assert_eq!(parse_fan_pill("❂ 50°C · S0", false).0, UiIcon::FanOff);
        assert_eq!(parse_fan_pill("❂ 50°C · S1", false).0, UiIcon::Fan);
        assert_eq!(parse_fan_pill("❂ 50°C · S3", false).0, UiIcon::FanMid);
        assert_eq!(parse_fan_pill("❂ 50°C · S5", false).0, UiIcon::FanHigh);

        let eth = BarNetworkStatus {
            kind: NetworkKind::Ethernet,
            wifi_enabled: false,
            signal: 0,
            label: "eno1".into(),
            vpn_active: false,
        };
        assert_eq!(parse_network_pill(&eth, false), (UiIcon::Ethernet, "eno1".into()));

        let wifi = BarNetworkStatus {
            kind: NetworkKind::Wifi,
            wifi_enabled: true,
            signal: 45,
            label: "HomeNet".into(),
            vpn_active: true,
        };
        assert_eq!(parse_network_pill(&wifi, false), (UiIcon::WifiMid, "HomeNet".into()));
    }

    #[test]
    fn build_status_pills_respects_visibility_and_label_flags() {
        let mut status = BarSharedStatus::default();
        status.audio = "♪ 60%".into();
        status.brightness = "☀ 50%".into();
        status.powerprofile = "◆ Bal".into();
        status.fan = "❂ 52°C · S1".into();
        status.network = BarNetworkStatus {
            kind: NetworkKind::Wifi,
            wifi_enabled: true,
            signal: 80,
            label: "MyWifi".into(),
            vpn_active: false,
        };
        let theme = Theme::default();
        let mut text = TextEngine::new();

        // Default: all shown, all labels hidden
        let specs = build_status_pills(&status, &BarWidgetsConfig::default(), &theme, &mut text, 28.0, 7.0, 29.0, None);
        assert_eq!(specs.len(), 8);
        assert!(specs.iter().all(|s| s.label.is_empty()));

        // Enable label on audio + hide fan & wallpaper
        let mut custom = BarWidgetsConfig::default();
        custom.label_audio = true;
        custom.show_fan = false;
        custom.show_wallpaper = false;
        let specs2 = build_status_pills(&status, &custom, &theme, &mut text, 28.0, 7.0, 29.0, None);
        assert_eq!(specs2.len(), 6);
        let aud = specs2.iter().find(|s| s.action == PillAction::Audio).unwrap();
        assert_eq!(aud.label, "60%");
    }

    #[test]
    fn build_status_pills_auto_hides_unavailable_hardware() {
        let mut status = BarSharedStatus::default();
        status.has_brightness = false;
        status.has_power_profiles = false;
        status.has_fan = false;
        status.night_light_enabled = false;
        let theme = Theme::default();
        let mut text = TextEngine::new();

        let specs = build_status_pills(&status, &BarWidgetsConfig::default(), &theme, &mut text, 28.0, 7.0, 29.0, None);
        assert!(!specs.iter().any(|s| s.action == PillAction::Brightness));
        assert!(!specs.iter().any(|s| s.action == PillAction::PowerProfile));
        assert!(!specs.iter().any(|s| s.action == PillAction::Menu("fan".into())));

        // Even without hardware brightness control, enabling Night Light keeps Display accessible.
        status.night_light_enabled = true;
        let specs_nl = build_status_pills(&status, &BarWidgetsConfig::default(), &theme, &mut text, 28.0, 7.0, 29.0, None);
        assert!(specs_nl.iter().any(|s| s.action == PillAction::Brightness));
    }

    #[test]
    fn dock_slot_metrics_fits_icons_inside_pill() {
        assert_eq!(dock_slot_metrics(36, 29.0, 49.0, 29.0, 1.0, DockIconStyle::Active), (25.0, 29.0));
        assert_eq!(dock_slot_metrics(36, 29.0, 49.0, 29.0, 0.8, DockIconStyle::Active), (20.0, 29.0));
        assert_eq!(dock_slot_metrics(36, 29.0, 49.0, 29.0, 1.35, DockIconStyle::Active), (33.0, 29.0));
        assert_eq!(dock_slot_metrics(36, 29.0, 49.0, 29.0, 1.35, DockIconStyle::Pill), (25.0, 29.0));
        assert_eq!(dock_slot_metrics(36, 41.0, 49.0, 39.0, 1.0, DockIconStyle::Active), (36.0, 40.0));
    }

    #[test]
    fn workspace_entry_formatting_combos() {
        // Default: no name, no icons -> always show number
        assert_eq!(format_workspace_entry(3, Some("Mail"), false, false, false, true), "3");
        // Icons only: empty text when icons exist, falls back to tag number when workspace has no apps
        assert_eq!(format_workspace_entry(3, Some("Mail"), false, false, true, true), "");
        assert_eq!(format_workspace_entry(3, Some("Mail"), false, false, true, false), "3");
        // Number + icons
        assert_eq!(format_workspace_entry(3, Some("Mail"), false, true, true, true), "3");
        // Name (+ optional number) + icons
        assert_eq!(format_workspace_entry(3, Some("Mail"), true, false, true, true), "Mail");
        assert_eq!(format_workspace_entry(3, Some("Mail"), true, true, true, true), "3 Mail");
    }
}
