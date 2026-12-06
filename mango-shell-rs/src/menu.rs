use crate::bar::DockItem;
use crate::icons::{draw_icon, IconResolver, UiIcon};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    apply_fan_mode, copy_to_clipboard, dismiss_all_mako, eval_math_expr,
    fetch_and_parse_calendars, fuzzy_subsequence, get_current_wallpaper, get_default_sink_info,
    get_power_profile, is_dnd_enabled, launch_app, list_audio_sinks, list_audio_streams,
    list_mako_history, list_mango_layouts, list_minimized_clients, list_wallpapers,
    load_desktop_apps, load_shell_config, mmsg_dispatch, read_clipboard_text, read_fan_state,
    save_shell_config, search_user_files, set_power_profile, set_stream_volume,
    set_wallpaper_theme_enabled, spawn_detached, toggle_dnd, toggle_stream_mute, AppEntry,
    AudioSink, AudioStream, BarEdge, CalendarEvent, ClientInfo, FileHit, K12FanState,
    LayoutOption, MediaStatus, NotifItem, ShellConfig, ThumbRgba, WallpaperItem, WidgetBgMode,
    WALLPAPER_SCRIPT,
};
use crate::theme::{hls_to_rgba, Rgba, Theme};
use calloop::channel::Sender;
use chrono::{Datelike, Local, NaiveDate};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

pub const MENU_MARGIN_SIDE: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAnchor {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Apps,
    Layout,
    Wallpaper,
    Minimized,
    Fan,
    Audio,
    PowerProfile,
    Power,
    Calendar,
    DockContext,
    Display,
    DesktopContext,
}

impl MenuKind {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "apps" => Some(Self::Apps),
            "layout" => Some(Self::Layout),
            "wallpaper" => Some(Self::Wallpaper),
            "minimized" => Some(Self::Minimized),
            "fan" => Some(Self::Fan),
            "audio" => Some(Self::Audio),
            "powerprofile" => Some(Self::PowerProfile),
            "power" => Some(Self::Power),
            "calendar" => Some(Self::Calendar),
            "dock-context" => Some(Self::DockContext),
            "display" => Some(Self::Display),
            "desktop-context" => Some(Self::DesktopContext),
            _ => None,
        }
    }

    pub fn anchor(self) -> MenuAnchor {
        match self {
            Self::Apps | Self::Layout | Self::DockContext | Self::DesktopContext => MenuAnchor::Left,
            Self::Calendar => MenuAnchor::Center,
            Self::Wallpaper
            | Self::Minimized
            | Self::Fan
            | Self::Audio
            | Self::PowerProfile
            | Self::Power
            | Self::Display => MenuAnchor::Right,
        }
    }

    pub fn width(self) -> u32 {
        match self {
            Self::Apps => 368,
            Self::Layout => 284,
            Self::Fan => 296,
            Self::Audio => 364,
            Self::PowerProfile => 272,
            Self::Wallpaper => 560,
            Self::Minimized => 360,
            Self::Power => 248,
            Self::Calendar => 364,
            Self::DockContext => 256,
            Self::Display => 304,
            Self::DesktopContext => 236,
        }
    }

    pub fn has_search(self) -> bool {
        matches!(self, Self::Apps | Self::Wallpaper)
    }
}

#[derive(Clone, Debug)]
pub enum MenuHitAction {
    LaunchApp(usize),
    CopyText(String),
    OpenPath(String),
    TogglePinApp(String),
    LaunchDesktopId(String),
    FocusClient(i64, Option<i32>),
    MinimizeClient(i64),
    CloseClient(i64),
    ToggleDockWorkspaceIsolation,
    SelectLayout(String),
    PowerAction(PowerOp),
    SetPowerProfile(String),
    ToggleMute,
    SelectSink(i64),
    ToggleStreamMute(i64),
    SetFanMode(String),
    ApplyWallpaper(String),
    RandomWallpaper,
    RestoreMinimized(i64),
    RestoreAllMinimized(Vec<i64>),
    MinimizeFocused,
    CalPrevMonth,
    CalNextMonth,
    CalSelectDay(i32, u32, u32),
    CalRefresh,
    CalPasteUrl,
    CalClearUrls,
    MediaControl(&'static str),
    ToggleDnd,
    DismissAllNotifs,
    ToggleNightLight,
    SetNightTempPreset(u32),
    ToggleTonalWallpaper,
    ToggleBlur,
    ToggleOverlayBorder,
    SelectColorPreset(u16, u8),
    SetWidgetBgMode(WidgetBgMode),
    SetBarEdge(BarEdge),
    DesktopOpen,
    DesktopCopy,
    DesktopCut,
    DesktopPaste,
    DesktopTrash,
    DesktopEmptyTrash,
    DesktopNewFolder,
    DesktopOpenTerminal,
    DesktopSortName,
    DesktopRefresh,
}

#[derive(Clone, Copy, Debug)]
pub enum PowerOp {
    Poweroff,
    Reboot,
    Suspend,
    QuitMango,
}

#[derive(Clone, Debug)]
pub struct MenuHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub list_idx: Option<usize>,
    pub action: MenuHitAction,
}

#[derive(Clone, Copy, Debug)]
pub struct SliderRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEventResult {
    None,
    Redraw,
    Close,
    RefreshBar(&'static str),
    RefreshDock,
    ApplyNightLight,
    ApplyTheme,
    ApplyBlur,
    ApplyBarLayout,
    MediaAction(&'static str),
    DesktopOpen(Option<PathBuf>),
    DesktopCopy(Option<PathBuf>),
    DesktopCut(Option<PathBuf>),
    DesktopPaste(Option<PathBuf>),
    DesktopTrash(Option<PathBuf>),
    DesktopEmptyTrash,
    DesktopNewFolder,
    DesktopOpenTerminal,
    DesktopSortName,
    DesktopRefresh,
}

pub enum BgMessage {
    MonitorUpdate(Vec<crate::system::MonitorState>),
    ClientsUpdate(Vec<ClientInfo>),
    BarStatus(String, String),
    MediaStatus(Option<MediaStatus>),
    CalendarEvents(Vec<CalendarEvent>),
    DndStatus(bool),
    DesktopChanged,
    ThumbLoaded(u64, String, ThumbRgba),
    FanChanged,
    RedrawMenu,
    RestoreCursorPos(f64, f64),
}

pub struct MenuState {
    pub kind: Option<MenuKind>,
    pub query: String,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub selected_idx: usize,
    pub hover_hit: Option<usize>,

    pub shell_config: ShellConfig,
    pub dock_target: Option<DockItem>,

    pub apps_cache: Vec<AppEntry>,
    pub file_hits: Vec<FileHit>,
    pub icon_resolver: IconResolver,
    pub layouts: Vec<LayoutOption>,
    pub wallpapers: Vec<WallpaperItem>,
    pub current_wp: String,
    pub thumbs: HashMap<String, ThumbRgba>,
    pub thumbs_pending: std::collections::HashSet<String>,
    pub thumb_gen: u64,
    pub thumb_cancel: Option<Arc<AtomicBool>>,

    pub minimized: Vec<ClientInfo>,
    pub fan_state: K12FanState,
    pub fan_busy: bool,

    pub audio_pct: i32,
    pub audio_muted: bool,
    pub audio_sinks: Vec<AudioSink>,
    pub audio_streams: Vec<AudioStream>,
    pub slider_rect: Option<SliderRect>,
    pub slider_dragging: bool,
    pub stream_sliders: Vec<(i64, SliderRect)>,
    pub dragging_stream: Option<i64>,
    pub night_slider: Option<SliderRect>,
    pub night_dragging: bool,
    pub hue_slider: Option<SliderRect>,
    pub hue_dragging: bool,
    pub sat_slider: Option<SliderRect>,
    pub sat_dragging: bool,
    pub opacity_slider: Option<SliderRect>,
    pub opacity_dragging: bool,
    pub blur_slider: Option<SliderRect>,
    pub blur_dragging: bool,
    pub font_scale_slider: Option<SliderRect>,
    pub font_scale_dragging: bool,
    pub dock_size_slider: Option<SliderRect>,
    pub dock_size_dragging: bool,
    pub widget_opacity_slider: Option<SliderRect>,
    pub widget_opacity_dragging: bool,
    pub icon_scale_slider: Option<SliderRect>,
    pub icon_scale_dragging: bool,
    pub desktop_target_path: Option<PathBuf>,

    pub power_profile: String,

    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected_date: NaiveDate,
    pub cal_events: Vec<CalendarEvent>,
    pub cal_loading: bool,
    pub cal_status_msg: Option<String>,
    pub media: Option<MediaStatus>,
    pub notifs: Vec<NotifItem>,
    pub dnd_enabled: bool,

    pub hits: Vec<MenuHit>,
    pub card_height: u32,
    pub scroll_view_top: f32,
    pub scroll_view_h: f32,
}

impl MenuState {
    pub fn new() -> Self {
        let now = Local::now();
        Self {
            kind: None,
            query: String::new(),
            scroll_y: 0.0,
            max_scroll: 0.0,
            selected_idx: 0,
            hover_hit: None,
            shell_config: load_shell_config(),
            dock_target: None,
            apps_cache: load_desktop_apps(),
            file_hits: Vec::new(),
            icon_resolver: IconResolver::new(),
            layouts: Vec::new(),
            wallpapers: list_wallpapers(),
            current_wp: get_current_wallpaper(),
            thumbs: HashMap::new(),
            thumbs_pending: std::collections::HashSet::new(),
            thumb_gen: 0,
            thumb_cancel: None,
            minimized: Vec::new(),
            fan_state: K12FanState::default(),
            fan_busy: false,
            audio_pct: 0,
            audio_muted: false,
            audio_sinks: Vec::new(),
            audio_streams: Vec::new(),
            slider_rect: None,
            slider_dragging: false,
            stream_sliders: Vec::new(),
            dragging_stream: None,
            night_slider: None,
            night_dragging: false,
            hue_slider: None,
            hue_dragging: false,
            sat_slider: None,
            sat_dragging: false,
            opacity_slider: None,
            opacity_dragging: false,
            blur_slider: None,
            blur_dragging: false,
            font_scale_slider: None,
            font_scale_dragging: false,
            dock_size_slider: None,
            dock_size_dragging: false,
            widget_opacity_slider: None,
            widget_opacity_dragging: false,
            icon_scale_slider: None,
            icon_scale_dragging: false,
            desktop_target_path: None,
            power_profile: "balanced".to_string(),
            cal_year: now.year(),
            cal_month: now.month(),
            cal_selected_date: now.date_naive(),
            cal_events: Vec::new(),
            cal_loading: false,
            cal_status_msg: None,
            media: None,
            notifs: Vec::new(),
            dnd_enabled: false,
            hits: Vec::new(),
            card_height: 200,
            scroll_view_top: 0.0,
            scroll_view_h: 400.0,
        }
    }

    pub fn open(&mut self, kind: MenuKind, bg_tx: &Sender<BgMessage>) {
        self.kind = Some(kind);
        self.query.clear();
        self.file_hits.clear();
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        self.selected_idx = 0;
        self.hover_hit = None;
        self.slider_rect = None;
        self.slider_dragging = false;
        self.stream_sliders.clear();
        self.dragging_stream = None;
        self.night_slider = None;
        self.stop_slider_drag();

        match kind {
            MenuKind::Apps => {
                self.apps_cache = load_desktop_apps();
            }
            MenuKind::Layout => {
                self.layouts = list_mango_layouts();
                self.selected_idx = self.layouts.iter().position(|l| l.active).unwrap_or(0);
            }
            MenuKind::Power | MenuKind::DockContext | MenuKind::Display | MenuKind::DesktopContext => {}
            MenuKind::Calendar => {
                let now = Local::now();
                self.cal_year = now.year();
                self.cal_month = now.month();
                self.cal_selected_date = now.date_naive();
                self.cal_status_msg = None;
                self.shell_config = load_shell_config();
                self.dnd_enabled = is_dnd_enabled();
                self.notifs = list_mako_history();
                let urls = self.shell_config.calendar_ics_urls.clone();
                if !urls.is_empty() {
                    self.cal_loading = self.cal_events.is_empty();
                    let tx = bg_tx.clone();
                    thread::spawn(move || {
                        let evs = fetch_and_parse_calendars(&urls, false);
                        let _ = tx.send(BgMessage::CalendarEvents(evs));
                    });
                } else {
                    self.cal_events.clear();
                    self.cal_loading = false;
                }
            }
            MenuKind::PowerProfile => {
                self.power_profile = get_power_profile();
                self.selected_idx = match self.power_profile.as_str() {
                    "performance" => 0,
                    "balanced" => 1,
                    "power-saver" => 2,
                    _ => 0,
                };
            }
            MenuKind::Audio => {
                let (_sid, pct, muted, _bt) = get_default_sink_info();
                self.audio_pct = pct;
                self.audio_muted = muted;
                self.audio_sinks = list_audio_sinks();
                self.audio_streams = list_audio_streams();
                self.selected_idx = self.audio_sinks.iter().position(|s| s.active).unwrap_or(0);
            }
            MenuKind::Fan => {
                self.fan_state = read_fan_state();
                self.fan_busy = false;
                self.selected_idx = match self.fan_state.mode.as_str() {
                    "full" => 1,
                    _ => 0,
                };
            }
            MenuKind::Minimized => {
                self.minimized = list_minimized_clients();
            }
            MenuKind::Wallpaper => {
                self.wallpapers = list_wallpapers();
                self.current_wp = get_current_wallpaper();
                if let Some(pos) = self.wallpapers.iter().position(|w| w.path == self.current_wp) {
                    self.selected_idx = pos;
                }
                self.request_missing_thumbs(bg_tx);
            }
        }
    }

    pub fn is_dragging_slider(&self) -> bool {
        self.slider_dragging
            || self.dragging_stream.is_some()
            || self.night_dragging
            || self.hue_dragging
            || self.sat_dragging
            || self.opacity_dragging
            || self.blur_dragging
            || self.font_scale_dragging
            || self.dock_size_dragging
            || self.widget_opacity_dragging
            || self.icon_scale_dragging
    }

    pub fn stop_slider_drag(&mut self) {
        self.slider_dragging = false;
        self.dragging_stream = None;
        self.night_dragging = false;
        self.hue_dragging = false;
        self.sat_dragging = false;
        self.opacity_dragging = false;
        self.blur_dragging = false;
        self.font_scale_dragging = false;
        self.dock_size_dragging = false;
        self.widget_opacity_dragging = false;
        self.icon_scale_dragging = false;
    }

    pub fn close(&mut self) {
        self.kind = None;
        self.hover_hit = None;
        self.stop_slider_drag();
        self.dock_target = None;
        self.desktop_target_path = None;
        if let Some(cancel) = self.thumb_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.thumb_gen = self.thumb_gen.wrapping_add(1);
        self.thumbs = HashMap::new();
        self.thumbs_pending.clear();
    }

    pub fn request_missing_thumbs(&mut self, bg_tx: &Sender<BgMessage>) {
        let missing: Vec<String> = self
            .wallpapers
            .iter()
            .filter(|w| !self.thumbs.contains_key(&w.path) && !self.thumbs_pending.contains(&w.path))
            .map(|w| w.path.clone())
            .collect();
        if missing.is_empty() {
            return;
        }
        if let Some(prev_cancel) = self.thumb_cancel.take() {
            prev_cancel.store(true, Ordering::Relaxed);
        }
        self.thumb_gen = self.thumb_gen.wrapping_add(1);
        let gen_id = self.thumb_gen;
        let cancel = Arc::new(AtomicBool::new(false));
        self.thumb_cancel = Some(Arc::clone(&cancel));

        for p in &missing {
            self.thumbs_pending.insert(p.clone());
        }
        let worker_count = missing.len().min(2);
        let queue = Arc::new(Mutex::new(VecDeque::from(missing)));
        for _ in 0..worker_count {
            let tx = bg_tx.clone();
            let q = Arc::clone(&queue);
            let c = Arc::clone(&cancel);
            thread::spawn(move || loop {
                if c.load(Ordering::Relaxed) {
                    break;
                }
                let next_path = {
                    let Ok(mut guard) = q.lock() else { break };
                    guard.pop_front()
                };
                let Some(p) = next_path else {
                    break;
                };
                if let Some(thumb) = crate::system::load_or_build_thumb_rgba(&p, 492, 288) {
                    if c.load(Ordering::Relaxed) {
                        break;
                    }
                    if tx.send(BgMessage::ThumbLoaded(gen_id, p, thumb)).is_err() {
                        break;
                    }
                }
            });
        }
    }

    pub fn filtered_apps(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return (0..self.apps_cache.len()).collect();
        }
        let mut ranked: Vec<((i32, i32, &str), usize)> = Vec::new();
        for (i, e) in self.apps_cache.iter().enumerate() {
            if e.name_low.starts_with(&q) {
                ranked.push(((0, 0, &e.name_low), i));
            } else if let Some(pos) = e.name_low.find(&q) {
                ranked.push(((1, pos as i32, &e.name_low), i));
            } else if let Some(pos) = e.search_blob.find(&q) {
                ranked.push(((2, pos as i32, &e.name_low), i));
            } else if let Some(fz) = fuzzy_subsequence(&q, &e.name_low) {
                ranked.push(((3, fz, &e.name_low), i));
            }
        }
        ranked.sort_by(|a, b| a.0.cmp(&b.0));
        ranked.into_iter().map(|x| x.1).collect()
    }

    pub fn filtered_wallpapers(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return (0..self.wallpapers.len()).collect();
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        self.wallpapers
            .iter()
            .enumerate()
            .filter(|(_, w)| tokens.iter().all(|tok| w.search_blob.contains(tok)))
            .map(|(i, _)| i)
            .collect()
    }

    fn selectable_count(&self) -> usize {
        match self.kind {
            Some(MenuKind::Apps) => {
                let calc = usize::from(eval_math_expr(&self.query).is_some());
                calc + self.filtered_apps().len() + self.file_hits.len()
            }
            Some(MenuKind::Layout) => self.layouts.len(),
            Some(MenuKind::Wallpaper) => self.filtered_wallpapers().len(),
            Some(MenuKind::Minimized) => {
                if self.minimized.is_empty() {
                    1
                } else if self.minimized.len() > 1 {
                    self.minimized.len() + 1
                } else {
                    1
                }
            }
            Some(MenuKind::Fan) => 2,
            Some(MenuKind::Audio) => self.audio_sinks.len(),
            Some(MenuKind::PowerProfile) => 3,
            Some(MenuKind::Power) => 4,
            Some(MenuKind::Calendar) => self.notifs.len(),
            Some(MenuKind::DockContext) => 5,
            Some(MenuKind::Display) => 4,
            Some(MenuKind::DesktopContext) => 6,
            None => 0,
        }
    }

    pub fn render(
        &mut self,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
    ) -> Option<Canvas> {
        let kind = self.kind?;
        let w = kind.width() as f32;
        self.hits.clear();
        self.slider_rect = None;
        self.stream_sliders.clear();
        self.night_slider = None;
        self.hue_slider = None;
        self.sat_slider = None;
        self.opacity_slider = None;
        self.blur_slider = None;
        self.font_scale_slider = None;
        self.dock_size_slider = None;
        self.widget_opacity_slider = None;
        self.icon_scale_slider = None;

        // First compute exact height + layout before creating the canvas
        let mut canvas = match kind {
            MenuKind::Apps => self.render_apps(w, scale, theme, text),
            MenuKind::Layout => self.render_layout(w, scale, theme, text),
            MenuKind::Wallpaper => self.render_wallpaper(w, scale, theme, text),
            MenuKind::Minimized => self.render_minimized(w, scale, theme, text),
            MenuKind::Fan => self.render_fan(w, scale, theme, text),
            MenuKind::Audio => self.render_audio(w, scale, theme, text),
            MenuKind::PowerProfile => self.render_powerprofile(w, scale, theme, text),
            MenuKind::Power => self.render_power(w, scale, theme, text),
            MenuKind::Calendar => self.render_calendar(w, scale, theme, text),
            MenuKind::DockContext => self.render_dock_context(w, scale, theme, text),
            MenuKind::Display => self.render_display(w, scale, theme, text),
            MenuKind::DesktopContext => self.render_desktop_context(w, scale, theme, text),
        }?;
        if self.shell_config.blur_enabled && self.shell_config.bar_opacity > 0 {
            canvas.clip_rounded_rect_hard(12.0);
        }
        Some(canvas)
    }

    fn draw_card_frame(
        canvas: &mut Canvas,
        w: f32,
        h: f32,
        theme: &Theme,
        show_border: bool,
        hard_blur_mask: bool,
    ) {
        if hard_blur_mask {
            canvas.fill_rounded_rect_hard(12.0, theme.bg);
        } else {
            canvas.fill_rounded_rect(0.0, 0.0, w, h, 12.0, theme.bg);
        }
        if show_border {
            canvas.stroke_rounded_rect(0.5, 0.5, w - 1.0, h - 1.0, 11.5, 1.0, theme.border);
        }
    }

    fn draw_search_box(
        &self,
        canvas: &mut Canvas,
        text: &mut TextEngine,
        x: f32,
        y: f32,
        w: f32,
        placeholder: &str,
        theme: &Theme,
    ) {
        let h = 36.0f32;
        canvas.fill_rounded_rect(x, y, w, h, 9.0, theme.popover);
        canvas.stroke_rounded_rect(
            x,
            y,
            w,
            h,
            9.0,
            1.0,
            if self.query.is_empty() {
                theme.border_strong
            } else {
                theme.border_focus
            },
        );
        let (disp, col) = if self.query.is_empty() {
            (placeholder.to_string(), theme.fg_muted)
        } else {
            (format!("{}|", self.query), theme.fg_main)
        };
        draw_icon(canvas, UiIcon::Search, x + 17.0, y + h * 0.5, 13.5, theme.fg_muted);
        canvas.draw_text_left(text, &disp, x + 31.0, y + h * 0.5, 13.0, col, Some(w - 42.0));
    }

    fn draw_scrollbar(
        &self,
        canvas: &mut Canvas,
        card_w: f32,
        view_top: f32,
        view_h: f32,
        content_h: f32,
        theme: &Theme,
    ) {
        if content_h <= view_h || content_h <= 0.0 {
            return;
        }
        let track_x = card_w - 8.0;
        let thumb_h = (view_h * (view_h / content_h)).max(28.0).min(view_h);
        let frac = if self.max_scroll > 0.0 {
            (self.scroll_y / self.max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_y = view_top + frac * (view_h - thumb_h);
        canvas.fill_rounded_rect(track_x, thumb_y, 4.0, thumb_h, 2.0, theme.scrollbar);
    }

    fn render_apps(
        &mut self,
        w: f32,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
    ) -> Option<Canvas> {
        let matched = self.filtered_apps();
        let calc_res = eval_math_expr(&self.query);
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let search_h = 36.0f32;
        let search_gap = 10.0f32;
        let row_h = 34.0f32;
        let row_gap = 2.0f32;
        let step = row_h + row_gap;
        let calc_h = if calc_res.is_some() { 40.0 + 8.0 } else { 0.0 };
        let files_hdr_h = if !self.file_hits.is_empty() { 26.0 } else { 0.0 };
        let total_rows = matched.len() + self.file_hits.len();

        let content_h = if total_rows == 0 && calc_res.is_none() {
            40.0
        } else {
            let rows_h = if total_rows > 0 {
                (total_rows as f32) * step - row_gap
            } else {
                0.0
            };
            (calc_h + rows_h + files_hdr_h).max(40.0)
        };
        let view_h = content_h.min(12.0 * step - row_gap).max(40.0);
        let view_top = pad_y + search_h + search_gap;
        let total_h = (view_top + view_h + pad_y).ceil() as u32;

        let total_selectable = usize::from(calc_res.is_some()) + total_rows;
        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        self.max_scroll = (content_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        if total_selectable > 0 {
            self.selected_idx = self.selected_idx.min(total_selectable - 1);
        } else {
            self.selected_idx = 0;
        }

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);
        self.draw_search_box(&mut canvas, text, pad_x, pad_y, w - 2.0 * pad_x, "Apps, Rechnen (=), Dateien…", theme);

        let icon_target_px = (20 * scale.max(1)) as u32;
        let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };
        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;

        let mut list_i = 0usize;
        let mut cur_y = -self.scroll_y;

        if let Some(ref res) = calc_res {
            let ch = 40.0f32;
            if cur_y + ch > 0.0 && cur_y < view_h {
                let vy0 = (view_top + cur_y).max(view_top);
                let vy1 = (view_top + cur_y + ch).min(view_top + view_h);
                let hit_idx = self.hits.len();
                let highlighted = self.selected_idx == list_i || self.hover_hit == Some(hit_idx);
                view.fill_rounded_rect(
                    pad_x,
                    cur_y,
                    item_w,
                    ch,
                    8.0,
                    if highlighted { theme.elevated } else { theme.popover },
                );
                view.stroke_rounded_rect(pad_x, cur_y, item_w, ch, 8.0, 1.0, theme.border_focus);
                draw_icon(&mut view, UiIcon::Calculator, pad_x + 18.0, cur_y + ch * 0.5, 15.0, theme.active_bg);
                view.draw_text_left(
                    text,
                    &format!("= {res}"),
                    pad_x + 36.0,
                    cur_y + ch * 0.5,
                    14.0,
                    theme.fg_main,
                    Some(item_w - 118.0),
                );
                view.draw_text_right(text, "Kopieren", pad_x + item_w - 10.0, cur_y + ch * 0.5, 11.0, theme.fg_muted);
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: vy0,
                    w: item_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(list_i),
                    action: MenuHitAction::CopyText(res.clone()),
                });
            }
            list_i += 1;
            cur_y += ch + 8.0;
        }

        for &app_idx in &matched {
            let ry = cur_y;
            cur_y += step;
            let li = list_i;
            list_i += 1;
            if ry + row_h <= 0.0 || ry >= view_h {
                continue;
            }
            let vy0 = (view_top + ry).max(view_top);
            let vy1 = (view_top + ry + row_h).min(view_top + view_h);
            let hit_idx = self.hits.len();
            let highlighted = self.selected_idx == li || self.hover_hit == Some(hit_idx);
            let col = if highlighted { theme.fg_main } else { theme.fg_soft };

            let name = self.apps_cache[app_idx].name.clone();
            let icon_name = self.apps_cache[app_idx].icon_name.clone();
            let desktop_id = self.apps_cache[app_idx].desktop_id.clone();
            let is_pinned = self
                .shell_config
                .pinned_apps
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&desktop_id));

            if let Some(cached) = self.icon_resolver.get_icon(&icon_name, icon_target_px) {
                view.blit_rgba(
                    pad_x + 8.0,
                    ry + (row_h - 20.0) * 0.5,
                    20.0,
                    20.0,
                    cached.width,
                    cached.height,
                    &cached.premul_rgba,
                    true,
                );
            } else {
                draw_icon(
                    &mut view,
                    UiIcon::AppFallback,
                    pad_x + 18.0,
                    ry + row_h * 0.5,
                    15.0,
                    if highlighted { theme.fg_main } else { theme.fg_icon },
                );
            }
            let right_resv = if is_pinned { 24.0 } else { 8.0 };
            view.draw_text_left(text, &name, pad_x + 36.0, ry + row_h * 0.5, 13.0, col, Some(item_w - 36.0 - right_resv));
            if is_pinned {
                draw_icon(&mut view, UiIcon::Pin, pad_x + item_w - 12.0, ry + row_h * 0.5, 11.0, theme.fg_muted);
            }
            self.hits.push(MenuHit {
                x: pad_x,
                y: vy0,
                w: item_w,
                h: (vy1 - vy0).max(0.0),
                list_idx: Some(li),
                action: MenuHitAction::LaunchApp(app_idx),
            });
        }

        if !self.file_hits.is_empty() {
            if cur_y + 26.0 > 0.0 && cur_y < view_h {
                view.fill_rect(pad_x + 4.0, cur_y + 4.0, item_w - 8.0, 1.0, theme.sep);
                view.draw_text_left(text, "Dateien", pad_x + 8.0, cur_y + 16.0, 11.0, theme.fg_muted, None);
            }
            cur_y += 26.0;
            for fh in &self.file_hits {
                let ry = cur_y;
                cur_y += step;
                let li = list_i;
                list_i += 1;
                if ry + row_h <= 0.0 || ry >= view_h {
                    continue;
                }
                let vy0 = (view_top + ry).max(view_top);
                let vy1 = (view_top + ry + row_h).min(view_top + view_h);
                let hit_idx = self.hits.len();
                let highlighted = self.selected_idx == li || self.hover_hit == Some(hit_idx);
                let col = if highlighted { theme.fg_main } else { theme.fg_soft };
                draw_icon(
                    &mut view,
                    UiIcon::File,
                    pad_x + 18.0,
                    ry + row_h * 0.5,
                    14.0,
                    if highlighted { theme.fg_main } else { theme.fg_icon },
                );
                let parent_w = text.measure_width(&fh.parent_label, 11.0).min(110.0);
                view.draw_text_left(
                    text,
                    &fh.name,
                    pad_x + 36.0,
                    ry + row_h * 0.5,
                    12.5,
                    col,
                    Some((item_w - 46.0 - parent_w).max(80.0)),
                );
                view.draw_text_right(text, &fh.parent_label, pad_x + item_w - 8.0, ry + row_h * 0.5, 11.0, theme.fg_muted);
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: vy0,
                    w: item_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(li),
                    action: MenuHitAction::OpenPath(fh.path.clone()),
                });
            }
        }

        if total_rows == 0 && calc_res.is_none() {
            view.draw_text_left(text, "Keine Treffer", pad_x + 10.0, 18.0, 12.0, theme.fg_muted, None);
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, content_h, theme);
        Some(canvas)
    }

    fn render_layout(
        &mut self,
        w: f32,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
    ) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 10.0f32;
        let row_h = 31.0f32;
        let row_gap = 2.0f32;
        let step = row_h + row_gap;
        let content_h = if self.layouts.is_empty() {
            32.0
        } else {
            (self.layouts.len() as f32) * step - row_gap
        };
        let view_top = pad_y;
        let view_h = content_h.min(12.0 * step - row_gap).max(32.0);
        let total_h = (view_top + view_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        self.max_scroll = (content_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };
        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        for (i, lay) in self.layouts.iter().enumerate() {
            let ry = (i as f32) * step - self.scroll_y;
            if ry + row_h <= 0.0 || ry >= view_h {
                continue;
            }
            let hit_idx = self.hits.len();
            let highlighted = lay.active || self.selected_idx == i || self.hover_hit == Some(hit_idx);
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            let sym_col = if highlighted { theme.fg_main } else { theme.fg_muted };
            view.draw_text_center(text, &lay.symbol, pad_x + 20.0, ry + row_h * 0.5, 11.5, sym_col, None);
            view.draw_text_left(text, &lay.label, pad_x + 38.0, ry + row_h * 0.5, 13.0, fg, Some(item_w - 60.0));
            if lay.active {
                view.draw_text_right(text, "●", pad_x + item_w - 8.0, ry + row_h * 0.5, 9.0, theme.fg_main);
            }
            let vy0 = (view_top + ry).max(view_top);
            let vy1 = (view_top + ry + row_h).min(view_top + view_h);
            self.hits.push(MenuHit {
                x: pad_x,
                y: vy0,
                w: item_w,
                h: (vy1 - vy0).max(0.0),
                list_idx: Some(i),
                action: MenuHitAction::SelectLayout(lay.name.clone()),
            });
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, content_h, theme);
        Some(canvas)
    }

    fn render_simple_rows(
        &mut self,
        w: f32,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
        header: &str,
        rows: Vec<(UiIcon, String, bool, MenuHitAction)>,
    ) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let hdr_h = if header.is_empty() { 0.0f32 } else { 24.0f32 };
        let row_h = 32.0f32;
        let row_gap = 2.0f32;
        let total_h = (pad_y + hdr_h + (rows.len() as f32) * (row_h + row_gap) - row_gap + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.max_scroll = 0.0;
        if !rows.is_empty() {
            self.selected_idx = self.selected_idx.min(rows.len() - 1);
        }

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);
        if !header.is_empty() {
            canvas.draw_text_left(text, header, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);
        }

        let item_w = w - 2.0 * pad_x;
        let mut y = pad_y + hdr_h;
        for (i, (ico, title, active, act)) in rows.into_iter().enumerate() {
            let hit_idx = self.hits.len();
            let highlighted = active || self.selected_idx == i || self.hover_hit == Some(hit_idx);
            let col = if highlighted { theme.fg_main } else { theme.fg_soft };
            let ico_col = if highlighted { theme.fg_main } else { theme.fg_icon };
            draw_icon(&mut canvas, ico, pad_x + 17.0, y + row_h * 0.5, 14.0, ico_col);
            canvas.draw_text_left(text, &title, pad_x + 36.0, y + row_h * 0.5, 13.0, col, Some(item_w - 56.0));
            if active {
                canvas.draw_text_right(text, "●", pad_x + item_w - 8.0, y + row_h * 0.5, 9.0, theme.fg_main);
            }
            self.hits.push(MenuHit {
                x: pad_x,
                y,
                w: item_w,
                h: row_h,
                list_idx: Some(i),
                action: act,
            });
            y += row_h + row_gap;
        }
        Some(canvas)
    }

    fn render_power(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let rows = vec![
            (UiIcon::Power, "Herunterfahren".into(), false, MenuHitAction::PowerAction(PowerOp::Poweroff)),
            (UiIcon::Refresh, "Neustarten".into(), false, MenuHitAction::PowerAction(PowerOp::Reboot)),
            (UiIcon::Moon, "Standby".into(), false, MenuHitAction::PowerAction(PowerOp::Suspend)),
            (UiIcon::LogOut, "Abmelden (Mango)".into(), false, MenuHitAction::PowerAction(PowerOp::QuitMango)),
        ];
        self.render_simple_rows(w, scale, theme, text, "", rows)
    }

    fn render_dock_context(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let mut rows: Vec<(UiIcon, String, bool, MenuHitAction)> = Vec::new();
        if let Some(ref item) = self.dock_target {
            if let Some(ref did) = item.desktop_id {
                let pin_lbl = if item.is_pinned {
                    "Von Leiste lösen".to_string()
                } else {
                    "An Leiste anpinnen".to_string()
                };
                rows.push((UiIcon::Pin, pin_lbl, item.is_pinned, MenuHitAction::TogglePinApp(did.clone())));
                rows.push((UiIcon::Apps, "Neues Fenster".into(), false, MenuHitAction::LaunchDesktopId(did.clone())));
            }
            if let Some(cid) = item.client_id {
                match item.state {
                    crate::bar::DockState::Minimized => {
                        rows.push((UiIcon::Refresh, "Wiederherstellen".into(), false, MenuHitAction::RestoreMinimized(cid)));
                    }
                    crate::bar::DockState::Running => {
                        rows.push((UiIcon::Minimized, "In den Vordergrund".into(), false, MenuHitAction::FocusClient(cid, item.tag)));
                        rows.push((UiIcon::Minimized, "Minimieren".into(), false, MenuHitAction::MinimizeClient(cid)));
                    }
                    crate::bar::DockState::Focused => {
                        rows.push((UiIcon::Minimized, "Minimieren".into(), false, MenuHitAction::MinimizeClient(cid)));
                    }
                    crate::bar::DockState::Pinned => {}
                }
                rows.push((UiIcon::Close, "Schließen".into(), false, MenuHitAction::CloseClient(cid)));
            }
        }
        let iso = self.shell_config.dock_workspace_isolated;
        let iso_lbl = if iso {
            "Filter: Aktueller Workspace".into()
        } else {
            "Filter: Gesamter Monitor".into()
        };
        rows.push((UiIcon::Filter, iso_lbl, iso, MenuHitAction::ToggleDockWorkspaceIsolation));
        self.render_simple_rows(w, scale, theme, text, "", rows)
    }

    fn render_desktop_context(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let mut rows: Vec<(UiIcon, String, bool, MenuHitAction)> = Vec::new();
        let can_paste = crate::desktop::has_clipboard_files();
        if let Some(ref p) = self.desktop_target_path {
            if p == Path::new("trash:///") {
                rows.push((UiIcon::File, "Papierkorb öffnen".into(), false, MenuHitAction::DesktopOpen));
                rows.push((UiIcon::Trash, "Papierkorb leeren".into(), false, MenuHitAction::DesktopEmptyTrash));
            } else if p == &crate::system::home_dir() {
                rows.push((UiIcon::Folder, "Öffnen".into(), false, MenuHitAction::DesktopOpen));
                if can_paste {
                    rows.push((UiIcon::File, "Einfügen".into(), false, MenuHitAction::DesktopPaste));
                }
            } else {
                rows.push((UiIcon::File, "Öffnen".into(), false, MenuHitAction::DesktopOpen));
                rows.push((UiIcon::File, "Kopieren".into(), false, MenuHitAction::DesktopCopy));
                rows.push((UiIcon::Filter, "Ausschneiden".into(), false, MenuHitAction::DesktopCut));
                if p.is_dir() && can_paste {
                    rows.push((UiIcon::Folder, "Einfügen".into(), false, MenuHitAction::DesktopPaste));
                }
                rows.push((UiIcon::Trash, "In Papierkorb".into(), false, MenuHitAction::DesktopTrash));
            }
        } else if can_paste {
            rows.push((UiIcon::File, "Einfügen".into(), false, MenuHitAction::DesktopPaste));
        }
        rows.push((UiIcon::Folder, "Neuer Ordner".into(), false, MenuHitAction::DesktopNewFolder));
        rows.push((UiIcon::Terminal, "Terminal öffnen".into(), false, MenuHitAction::DesktopOpenTerminal));
        rows.push((UiIcon::Filter, "Nach Name sortieren".into(), false, MenuHitAction::DesktopSortName));
        rows.push((UiIcon::Refresh, "Aktualisieren".into(), false, MenuHitAction::DesktopRefresh));
        self.render_simple_rows(w, scale, theme, text, "", rows)
    }

    fn render_display(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 12.0f32;
        let pad_y = 12.0f32;
        let total_h: u32 = 166;
        self.card_height = total_h;
        self.max_scroll = 0.0;

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        canvas.draw_text_left(text, "Anzeige & Nachtlicht", pad_x + 4.0, pad_y + 10.0, 11.0, theme.fg_muted, None);

        // Toggle row
        let enabled = self.shell_config.night_light_enabled;
        let item_w = w - 2.0 * pad_x;
        let tog_y = pad_y + 26.0;
        let tog_h = 34.0f32;
        let th_idx = self.hits.len();
        let hov = self.hover_hit == Some(th_idx);
        let bg = if enabled {
            theme.elevated
        } else if hov {
            theme.popover
        } else {
            theme.dialog
        };
        canvas.fill_rounded_rect(pad_x, tog_y, item_w, tog_h, 8.0, bg);
        if enabled {
            canvas.stroke_rounded_rect(pad_x, tog_y, item_w, tog_h, 8.0, 1.0, theme.border_focus);
        }
        draw_icon(
            &mut canvas,
            UiIcon::Moon,
            pad_x + 17.0,
            tog_y + tog_h * 0.5,
            14.0,
            if enabled { theme.active_bg } else { theme.fg_icon },
        );
        canvas.draw_text_left(text, "Nachtlicht", pad_x + 36.0, tog_y + tog_h * 0.5, 13.0, theme.fg_main, None);
        canvas.draw_text_right(
            text,
            if enabled { "Ein" } else { "Aus" },
            pad_x + item_w - 10.0,
            tog_y + tog_h * 0.5,
            12.0,
            if enabled { theme.active_bg } else { theme.fg_muted },
        );
        self.hits.push(MenuHit {
            x: pad_x,
            y: tog_y,
            w: item_w,
            h: tog_h,
            list_idx: Some(0),
            action: MenuHitAction::ToggleNightLight,
        });

        // Color temperature label + slider
        let temp_y = tog_y + tog_h + 12.0;
        let temp_k = self.shell_config.night_light_temp.clamp(3000, 6500);
        canvas.draw_text_left(text, "Farbtemperatur", pad_x + 4.0, temp_y + 8.0, 11.5, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{temp_k} K"), w - pad_x - 4.0, temp_y + 8.0, 11.5, theme.fg_main);

        let sl_x = pad_x + 6.0;
        let sl_w = item_w - 12.0;
        let sl_y = temp_y + 20.0;
        let sl_h = 22.0;
        let sl_cy = sl_y + sl_h * 0.5;
        canvas.fill_rounded_rect(sl_x, sl_cy - 2.5, sl_w, 5.0, 2.5, theme.trough);
        let frac = ((temp_k - 3000) as f32 / 3500.0).clamp(0.0, 1.0);
        let fill_w = (sl_w * frac).max(5.0);
        canvas.fill_rounded_rect(sl_x, sl_cy - 2.5, fill_w, 5.0, 2.5, theme.scale_highlight);
        canvas.fill_circle(sl_x + sl_w * frac, sl_cy, 6.5, theme.fg_main);
        self.night_slider = Some(SliderRect {
            x: sl_x - 6.0,
            y: sl_y,
            w: sl_w + 12.0,
            h: sl_h,
        });

        // Preset chips
        let chip_y = sl_y + sl_h + 8.0;
        let chip_gap = 6.0f32;
        let chip_w = ((item_w - 2.0 * chip_gap) / 3.0).floor();
        let chip_h = 28.0f32;
        for (i, (k_val, lbl)) in [(3500u32, "3500K Warm"), (4500, "4500K Abend"), (5500, "5500K Mild")]
            .iter()
            .enumerate()
        {
            let bx = pad_x + (i as f32) * (chip_w + chip_gap);
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let act = enabled && temp_k == *k_val;
            let cbg = if act {
                theme.active_bg
            } else if hov {
                theme.hover_btn
            } else {
                theme.popover
            };
            let cfg = if act { theme.fg_dark } else { theme.fg_soft };
            canvas.fill_rounded_rect(bx, chip_y, chip_w, chip_h, 7.0, cbg);
            canvas.draw_text_center(text, lbl, bx + chip_w * 0.5, chip_y + chip_h * 0.5, 11.0, cfg, None);
            self.hits.push(MenuHit {
                x: bx,
                y: chip_y,
                w: chip_w,
                h: chip_h,
                list_idx: Some(i + 1),
                action: MenuHitAction::SetNightTempPreset(*k_val),
            });
        }

        Some(canvas)
    }

    fn render_calendar(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 12.0f32;
        let pad_y = 12.0f32;
        let nav_h = 28.0f32;
        let wd_h = 22.0f32;
        let cell_h = 28.0f32;
        let grid_h = 6.0 * cell_h;

        let today = Local::now().date_naive();
        let day_events: Vec<CalendarEvent> = self
            .cal_events
            .iter()
            .filter(|ev| ev.date == self.cal_selected_date)
            .cloned()
            .collect();
        let has_ics = !self.shell_config.calendar_ics_urls.is_empty();
        let shown_events = day_events.len().min(5);
        let ev_hdr_h = 28.0f32;
        let ev_row_h = 28.0f32;
        let ev_gap = 4.0f32;
        let ev_body_h = if !has_ics {
            if self.cal_status_msg.is_some() { 52.0 } else { 34.0 }
        } else if shown_events == 0 {
            28.0
        } else {
            (shown_events as f32) * (ev_row_h + ev_gap) - ev_gap
        };
        let ev_block_h = 8.0 + ev_hdr_h + ev_body_h + 6.0;

        let media_block_h = if self.media.is_some() { 46.0 } else { 0.0 };

        let notif_hdr_h = 28.0f32;
        let row_h = 38.0f32;
        let row_gap = 4.0f32;
        let step = row_h + row_gap;
        let notif_content_h = if self.notifs.is_empty() {
            32.0
        } else {
            (self.notifs.len() as f32) * step - row_gap
        };
        let notif_view_h = notif_content_h.min(3.0 * step - row_gap).max(32.0);
        let view_top = pad_y + nav_h + 6.0 + wd_h + grid_h + ev_block_h + media_block_h + 8.0 + notif_hdr_h;
        let total_h = (view_top + notif_view_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = notif_view_h;
        self.max_scroll = (notif_content_h - notif_view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        let month_name = match self.cal_month {
            1 => "Januar",
            2 => "Februar",
            3 => "März",
            4 => "April",
            5 => "Mai",
            6 => "Juni",
            7 => "Juli",
            8 => "August",
            9 => "September",
            10 => "Oktober",
            11 => "November",
            _ => "Dezember",
        };
        let hdr_lbl = format!("{month_name} {}", self.cal_year);

        let prev_idx = self.hits.len();
        canvas.fill_rounded_rect(
            pad_x,
            pad_y,
            26.0,
            nav_h,
            7.0,
            if self.hover_hit == Some(prev_idx) { theme.elevated } else { theme.popover },
        );
        draw_icon(&mut canvas, UiIcon::ChevronLeft, pad_x + 13.0, pad_y + nav_h * 0.5, 13.0, theme.fg_main);
        self.hits.push(MenuHit {
            x: pad_x,
            y: pad_y,
            w: 26.0,
            h: nav_h,
            list_idx: None,
            action: MenuHitAction::CalPrevMonth,
        });

        canvas.draw_text_center(text, &hdr_lbl, w * 0.5, pad_y + nav_h * 0.5, 13.0, theme.fg_main, None);

        let next_x = w - pad_x - 26.0;
        let next_idx = self.hits.len();
        canvas.fill_rounded_rect(
            next_x,
            pad_y,
            26.0,
            nav_h,
            7.0,
            if self.hover_hit == Some(next_idx) { theme.elevated } else { theme.popover },
        );
        draw_icon(&mut canvas, UiIcon::ChevronRight, next_x + 13.0, pad_y + nav_h * 0.5, 13.0, theme.fg_main);
        self.hits.push(MenuHit {
            x: next_x,
            y: pad_y,
            w: 26.0,
            h: nav_h,
            list_idx: None,
            action: MenuHitAction::CalNextMonth,
        });

        let grid_w = w - 2.0 * pad_x;
        let col_w = grid_w / 7.0;
        let wy = pad_y + nav_h + 6.0;
        for (i, wd) in ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].iter().enumerate() {
            canvas.draw_text_center(
                text,
                wd,
                pad_x + (i as f32 + 0.5) * col_w,
                wy + wd_h * 0.5,
                11.5,
                theme.fg_muted,
                None,
            );
        }

        let first_day = NaiveDate::from_ymd_opt(self.cal_year, self.cal_month, 1).unwrap_or(today);
        let offset = first_day.weekday().num_days_from_monday() as i64;
        let start_date = first_day - chrono::Duration::days(offset);
        let gy = wy + wd_h;
        for idx in 0..42 {
            let d = start_date + chrono::Duration::days(idx);
            let row = (idx / 7) as f32;
            let col = (idx % 7) as f32;
            let cell_x = pad_x + col * col_w;
            let cell_y = gy + row * cell_h;
            let cx = cell_x + col_w * 0.5;
            let cy = cell_y + cell_h * 0.5 - 1.5;
            let is_today = d == today;
            let is_sel = d == self.cal_selected_date;
            let in_month = d.month() == self.cal_month && d.year() == self.cal_year;
            let has_ev = self.cal_events.iter().any(|ev| ev.date == d);
            let hidx = self.hits.len();
            let hovered = self.hover_hit == Some(hidx);

            if is_today {
                canvas.fill_rounded_rect(cx - 13.0, cy - 10.0, 26.0, 20.0, 7.0, theme.active_bg);
            } else if is_sel {
                canvas.fill_rounded_rect(cx - 13.0, cy - 10.0, 26.0, 20.0, 7.0, theme.elevated);
                canvas.stroke_rounded_rect(cx - 13.0, cy - 10.0, 26.0, 20.0, 7.0, 1.0, theme.border_focus);
            } else if hovered {
                canvas.fill_rounded_rect(cx - 13.0, cy - 10.0, 26.0, 20.0, 7.0, theme.hover_btn);
            }

            let tcol = if is_today {
                theme.fg_dark
            } else if in_month || is_sel {
                theme.fg_main
            } else {
                theme.fg_muted
            };
            canvas.draw_text_center(text, &d.day().to_string(), cx, cy, 12.0, tcol, None);
            if has_ev {
                let dcol = if is_today {
                    theme.fg_dark
                } else {
                    theme.active_bg
                };
                canvas.fill_circle(cx, cell_y + cell_h - 3.5, 1.7, dcol);
            }
            self.hits.push(MenuHit {
                x: cell_x,
                y: cell_y,
                w: col_w,
                h: cell_h,
                list_idx: None,
                action: MenuHitAction::CalSelectDay(d.year(), d.month(), d.day()),
            });
        }

        // --- Events section for selected day (Google Calendar .ics) ---
        let mut cur_y = gy + grid_h + 4.0;
        canvas.fill_rect(pad_x, cur_y, grid_w, 1.0, theme.sep);
        cur_y += 7.0;
        let date_hdr = if self.cal_selected_date == today {
            format!("Termine · Heute ({:02}.{:02}.)", today.day(), today.month())
        } else {
            format!(
                "Termine · {:02}.{:02}.{}",
                self.cal_selected_date.day(),
                self.cal_selected_date.month(),
                self.cal_selected_date.year()
            )
        };
        canvas.draw_text_left(text, &date_hdr, pad_x + 2.0, cur_y + 12.0, 12.0, theme.fg_muted, None);
        if has_ics {
            let mut bx = w - pad_x;
            for (lbl, act, ic_opt) in [
                ("", MenuHitAction::CalClearUrls, Some(UiIcon::Close)),
                ("", MenuHitAction::CalRefresh, Some(UiIcon::Refresh)),
                ("+", MenuHitAction::CalPasteUrl, None),
            ] {
                let bw = 22.0f32;
                bx -= bw;
                let hidx = self.hits.len();
                let hov = self.hover_hit == Some(hidx);
                canvas.fill_rounded_rect(
                    bx,
                    cur_y + 1.0,
                    bw,
                    22.0,
                    6.0,
                    if hov { theme.elevated } else { theme.popover },
                );
                if let Some(ico) = ic_opt {
                    draw_icon(&mut canvas, ico, bx + bw * 0.5, cur_y + 12.0, 11.5, theme.fg_soft);
                } else {
                    canvas.draw_text_center(text, lbl, bx + bw * 0.5, cur_y + 12.0, 13.0, theme.fg_soft, None);
                }
                self.hits.push(MenuHit {
                    x: bx,
                    y: cur_y + 1.0,
                    w: bw,
                    h: 22.0,
                    list_idx: None,
                    action: act,
                });
                bx -= 4.0;
            }
        }
        cur_y += ev_hdr_h;

        if !has_ics {
            let cfg_idx = self.hits.len();
            let hov = self.hover_hit == Some(cfg_idx);
            canvas.fill_rounded_rect(
                pad_x,
                cur_y,
                grid_w,
                34.0,
                8.0,
                if hov { theme.hover_btn } else { theme.popover },
            );
            canvas.draw_text_left(
                text,
                "Google Kalender (.ics)",
                pad_x + 10.0,
                cur_y + 17.0,
                12.0,
                theme.fg_soft,
                Some(grid_w - 145.0),
            );
            canvas.draw_text_right(
                text,
                "Aus Zwischenablage",
                w - pad_x - 10.0,
                cur_y + 17.0,
                11.5,
                theme.active_bg,
            );
            self.hits.push(MenuHit {
                x: pad_x,
                y: cur_y,
                w: grid_w,
                h: 34.0,
                list_idx: None,
                action: MenuHitAction::CalPasteUrl,
            });
            cur_y += 34.0;
            if let Some(ref msg) = self.cal_status_msg {
                canvas.draw_text_center(
                    text,
                    msg,
                    w * 0.5,
                    cur_y + 10.0,
                    11.5,
                    theme.alert_fg,
                    Some(grid_w - 8.0),
                );
                cur_y += 18.0;
            }
        } else if shown_events == 0 {
            let empty_txt = if self.cal_loading {
                "Lade Google Kalender…"
            } else {
                "Keine Termine an diesem Tag"
            };
            canvas.draw_text_center(text, empty_txt, w * 0.5, cur_y + 14.0, 12.0, theme.fg_muted, None);
            cur_y += 28.0;
        } else {
            for (ei, ev) in day_events.iter().take(shown_events).enumerate() {
                let ry = cur_y + (ei as f32) * (ev_row_h + ev_gap);
                canvas.fill_rounded_rect(pad_x, ry, grid_w, ev_row_h, 8.0, theme.popover);
                let time_lbl = if ev.all_day {
                    "Ganztägig".to_string()
                } else {
                    match (&ev.start_hhmm, &ev.end_hhmm) {
                        (Some(s), Some(e)) if e != s => format!("{s}–{e}"),
                        (Some(s), _) => s.clone(),
                        _ => "—".to_string(),
                    }
                };
                canvas.draw_text_left(
                    text,
                    &time_lbl,
                    pad_x + 10.0,
                    ry + ev_row_h * 0.5,
                    11.5,
                    if ev.all_day { theme.active_bg } else { theme.fg_muted },
                    None,
                );
                let title_x = pad_x + 92.0;
                canvas.draw_text_left(
                    text,
                    &ev.title,
                    title_x,
                    ry + ev_row_h * 0.5,
                    12.5,
                    theme.fg_main,
                    Some(w - pad_x - title_x - 10.0),
                );
            }
            cur_y += ev_body_h;
        }
        cur_y += 6.0;

        // --- Compact Now-Playing Media Card when active ---
        if let Some(ref media) = self.media {
            canvas.fill_rect(pad_x, cur_y, grid_w, 1.0, theme.sep);
            let my = cur_y + 6.0;
            let mh = 34.0f32;
            canvas.fill_rounded_rect(pad_x, my, grid_w, mh, 8.0, theme.dialog);
            let track_lbl = if !media.artist.is_empty() && !media.title.is_empty() {
                format!("{} — {}", media.artist, media.title)
            } else if !media.title.is_empty() {
                media.title.clone()
            } else {
                media.artist.clone()
            };
            let btns_w = 3.0 * 24.0 + 4.0;
            canvas.draw_text_left(
                text,
                &track_lbl,
                pad_x + 10.0,
                my + mh * 0.5,
                12.5,
                if media.playing { theme.fg_main } else { theme.fg_soft },
                Some(grid_w - btns_w - 22.0),
            );
            let mut bx = w - pad_x - 6.0 - btns_w;
            for (ico, act) in [
                (UiIcon::MediaPrev, "prev"),
                (if media.playing { UiIcon::MediaPause } else { UiIcon::MediaPlay }, "play-pause"),
                (UiIcon::MediaNext, "next"),
            ] {
                let hidx = self.hits.len();
                let hov = self.hover_hit == Some(hidx);
                if hov {
                    canvas.fill_rounded_rect(bx, my + 5.0, 24.0, 24.0, 6.0, theme.elevated);
                }
                draw_icon(
                    &mut canvas,
                    ico,
                    bx + 12.0,
                    my + mh * 0.5,
                    13.0,
                    if hov || (act == "play-pause" && media.playing) {
                        theme.fg_main
                    } else {
                        theme.fg_soft
                    },
                );
                self.hits.push(MenuHit {
                    x: bx,
                    y: my + 5.0,
                    w: 24.0,
                    h: 24.0,
                    list_idx: None,
                    action: MenuHitAction::MediaControl(act),
                });
                bx += 26.0;
            }
            cur_y += media_block_h;
        }

        // --- Notifications header + DND toggle + Clear ---
        canvas.fill_rect(pad_x, cur_y, grid_w, 1.0, theme.sep);
        let nh_y = cur_y + 6.0;
        canvas.draw_text_left(text, "Benachrichtigungen", pad_x + 2.0, nh_y + 12.0, 12.0, theme.fg_muted, None);

        let clr_w = 56.0f32;
        let clr_x = w - pad_x - clr_w;
        let clr_idx = self.hits.len();
        canvas.fill_rounded_rect(
            clr_x,
            nh_y + 1.0,
            clr_w,
            22.0,
            6.0,
            if self.hover_hit == Some(clr_idx) { theme.elevated } else { theme.popover },
        );
        canvas.draw_text_center(text, "Leeren", clr_x + clr_w * 0.5, nh_y + 12.0, 11.5, theme.fg_soft, None);
        self.hits.push(MenuHit {
            x: clr_x,
            y: nh_y + 1.0,
            w: clr_w,
            h: 22.0,
            list_idx: None,
            action: MenuHitAction::DismissAllNotifs,
        });

        let dnd_w = 68.0f32;
        let dnd_x = clr_x - 6.0 - dnd_w;
        let dnd_idx = self.hits.len();
        let dnd_bg = if self.dnd_enabled {
            theme.alert_bg
        } else if self.hover_hit == Some(dnd_idx) {
            theme.elevated
        } else {
            theme.popover
        };
        let dnd_fg = if self.dnd_enabled { theme.alert_fg } else { theme.fg_soft };
        canvas.fill_rounded_rect(dnd_x, nh_y + 1.0, dnd_w, 22.0, 6.0, dnd_bg);
        draw_icon(
            &mut canvas,
            if self.dnd_enabled { UiIcon::BellOff } else { UiIcon::Bell },
            dnd_x + 12.0,
            nh_y + 12.0,
            11.5,
            dnd_fg,
        );
        canvas.draw_text_left(text, "Ruhe", dnd_x + 23.0, nh_y + 12.0, 11.5, dnd_fg, None);
        self.hits.push(MenuHit {
            x: dnd_x,
            y: nh_y + 1.0,
            w: dnd_w,
            h: 22.0,
            list_idx: None,
            action: MenuHitAction::ToggleDnd,
        });

        // Scrollable notifications list
        let item_w = grid_w - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };
        let mut view = Canvas::new(w as u32, notif_view_h.ceil() as u32, scale)?;
        if self.notifs.is_empty() {
            view.draw_text_center(
                text,
                if self.dnd_enabled {
                    "Bitte nicht stören aktiv"
                } else {
                    "Keine Benachrichtigungen"
                },
                w * 0.5,
                notif_view_h * 0.5,
                12.0,
                theme.fg_muted,
                None,
            );
        } else {
            for (i, n) in self.notifs.iter().enumerate() {
                let ry = (i as f32) * step - self.scroll_y;
                if ry + row_h <= 0.0 || ry >= notif_view_h {
                    continue;
                }
                view.fill_rounded_rect(pad_x, ry, item_w, row_h, 8.0, theme.popover);
                let app_lbl = if n.app_name.is_empty() { "System" } else { &n.app_name };
                view.draw_text_left(text, app_lbl, pad_x + 10.0, ry + 11.5, 11.5, theme.fg_muted, Some(item_w - 20.0));
                view.draw_text_left(text, &n.summary, pad_x + 10.0, ry + 26.5, 12.5, theme.fg_soft, Some(item_w - 20.0));
            }
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, notif_view_h, notif_content_h, theme);
        Some(canvas)
    }

    fn render_powerprofile(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let cur = self.power_profile.as_str();
        let rows = vec![
            (UiIcon::Perf, "Leistung (Performance)".into(), cur == "performance", MenuHitAction::SetPowerProfile("performance".into())),
            (UiIcon::Balanced, "Ausgeglichen (Balanced)".into(), cur == "balanced", MenuHitAction::SetPowerProfile("balanced".into())),
            (UiIcon::Eco, "Energiesparen (Eco)".into(), cur == "power-saver", MenuHitAction::SetPowerProfile("power-saver".into())),
        ];
        self.render_simple_rows(w, scale, theme, text, "Energieprofil", rows)
    }

    fn find_icon_name_for_appid(&self, appid: &str) -> String {
        let low = appid.trim().to_lowercase();
        if low.is_empty() {
            return String::new();
        }
        for app in &self.apps_cache {
            let stem = std::path::Path::new(&app.desktop_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if stem == low || app.name_low == low {
                if !app.icon_name.is_empty() {
                    return app.icon_name.clone();
                }
            }
        }
        appid.to_string()
    }

    fn render_minimized(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let hdr_h = 24.0f32;
        let row_h = 32.0f32;
        let row_gap = 2.0f32;
        let hdr = format!("Minimierte Fenster  ·  {}", self.minimized.len());

        if self.minimized.is_empty() {
            let total_h = (pad_y + hdr_h + 24.0 + row_h + pad_y).ceil() as u32;
            self.card_height = total_h;
            self.max_scroll = 0.0;
            let mut canvas = Canvas::new(w as u32, total_h, scale)?;
            Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);
            canvas.draw_text_left(text, &hdr, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);
            canvas.draw_text_left(text, "Keine minimierten Fenster", pad_x + 8.0, pad_y + hdr_h + 8.0, 11.0, theme.fg_dim, None);

            let y = pad_y + hdr_h + 22.0;
            let item_w = w - 2.0 * pad_x;
            let highlighted = self.hover_hit == Some(0) || self.selected_idx == 0;
            let col = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(&mut canvas, UiIcon::Minimized, pad_x + 17.0, y + row_h * 0.5, 14.0, if highlighted { theme.fg_main } else { theme.fg_icon });
            canvas.draw_text_left(text, "Aktives Fenster minimieren  (Super + H)", pad_x + 36.0, y + row_h * 0.5, 13.0, col, Some(item_w - 42.0));
            self.hits.push(MenuHit {
                x: pad_x,
                y,
                w: item_w,
                h: row_h,
                list_idx: Some(0),
                action: MenuHitAction::MinimizeFocused,
            });
            return Some(canvas);
        }

        let extra_all = if self.minimized.len() > 1 { 13.0 + row_h } else { 0.0 };
        let step = row_h + row_gap;
        let list_h = (self.minimized.len() as f32) * step - row_gap;
        let view_h = list_h.min(10.0 * step - row_gap);
        let view_top = pad_y + hdr_h;
        let total_h = (view_top + view_h + extra_all + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        self.max_scroll = (list_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);
        canvas.draw_text_left(text, &hdr, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);

        let icon_target_px = (18 * scale.max(1)) as u32;
        let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };
        let all_ids: Vec<i64> = self.minimized.iter().map(|c| c.id).collect();
        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        for (i, c) in self.minimized.iter().enumerate() {
            let ry = (i as f32) * step - self.scroll_y;
            if ry + row_h <= 0.0 || ry >= view_h {
                continue;
            }
            let hit_idx = self.hits.len();
            let highlighted = self.selected_idx == i || self.hover_hit == Some(hit_idx);
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            let tag = c.tags.first().copied().unwrap_or(1);
            let badge = format!("{} · {}", c.monitor, tag);
            let bw = text.measure_width(&badge, 11.0) + 12.0;
            let title = if c.title.is_empty() {
                if c.appid.is_empty() { format!("Fenster {}", c.id) } else { c.appid.clone() }
            } else {
                c.title.clone()
            };
            let icon_name = self.find_icon_name_for_appid(&c.appid);
            if let Some(cached) = self.icon_resolver.get_icon(&icon_name, icon_target_px) {
                view.blit_rgba(
                    pad_x + 7.0,
                    ry + (row_h - 18.0) * 0.5,
                    18.0,
                    18.0,
                    cached.width,
                    cached.height,
                    &cached.premul_rgba,
                    true,
                );
            } else {
                draw_icon(
                    &mut view,
                    UiIcon::Minimized,
                    pad_x + 16.0,
                    ry + row_h * 0.5,
                    14.0,
                    if highlighted { theme.fg_main } else { theme.fg_icon },
                );
            }
            view.draw_text_left(text, &title, pad_x + 32.0, ry + row_h * 0.5, 13.0, fg, Some(item_w - 38.0 - bw));
            view.draw_text_right(text, &badge, pad_x + item_w - 8.0, ry + row_h * 0.5, 11.0, if highlighted { theme.fg_main } else { theme.fg_muted });
            let vy0 = (view_top + ry).max(view_top);
            let vy1 = (view_top + ry + row_h).min(view_top + view_h);
            self.hits.push(MenuHit {
                x: pad_x,
                y: vy0,
                w: item_w,
                h: (vy1 - vy0).max(0.0),
                list_idx: Some(i),
                action: MenuHitAction::RestoreMinimized(c.id),
            });
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, list_h, theme);

        if self.minimized.len() > 1 {
            let sep_y = view_top + view_h + 6.0;
            canvas.fill_rect(pad_x + 4.0, sep_y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
            let all_y = sep_y + 7.0;
            let all_i = self.minimized.len();
            let hit_idx = self.hits.len();
            let highlighted = self.selected_idx == all_i || self.hover_hit == Some(hit_idx);
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(&mut canvas, UiIcon::Refresh, pad_x + 16.0, all_y + row_h * 0.5, 13.5, if highlighted { theme.fg_main } else { theme.fg_icon });
            canvas.draw_text_left(text, "Alle wiederherstellen", pad_x + 34.0, all_y + row_h * 0.5, 13.0, fg, None);
            self.hits.push(MenuHit {
                x: pad_x,
                y: all_y,
                w: item_w,
                h: row_h,
                list_idx: Some(all_i),
                action: MenuHitAction::RestoreAllMinimized(all_ids),
            });
        }
        Some(canvas)
    }

    fn render_audio(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let vol_h = 34.0f32;
        let hdr_h = 24.0f32;
        let row_h = 32.0f32;
        let row_gap = 2.0f32;
        let step = row_h + row_gap;
        let sinks_h = if self.audio_sinks.is_empty() {
            32.0
        } else {
            (self.audio_sinks.len() as f32) * step - row_gap
        };
        let view_h = sinks_h.min(5.0 * step - row_gap);
        let stream_row_h = 44.0f32;
        let streams_extra = if self.audio_streams.is_empty() {
            0.0
        } else {
            let shown = self.audio_streams.len().min(5);
            15.0 + hdr_h + (shown as f32) * stream_row_h
        };
        let total_h = (pad_y + vol_h + 15.0 + hdr_h + view_h + streams_extra + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.max_scroll = (sinks_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        // Top volume row
        let mute_x = pad_x + 4.0;
        let mute_y = pad_y + 2.0;
        let mute_w = 34.0f32;
        let mute_h = 30.0f32;
        let m_bg = if self.audio_muted { theme.alert_bg } else { theme.popover };
        let m_bd = if self.audio_muted { Rgba::new(0x5c, 0x32, 0x38, 255) } else { theme.border_strong };
        let m_fg = if self.audio_muted { theme.alert_fg } else { theme.fg_main };
        canvas.fill_rounded_rect(mute_x, mute_y, mute_w, mute_h, 8.0, m_bg);
        canvas.stroke_rounded_rect(mute_x, mute_y, mute_w, mute_h, 8.0, 1.0, m_bd);
        draw_icon(
            &mut canvas,
            if self.audio_muted { UiIcon::VolumeMute } else { UiIcon::Volume },
            mute_x + mute_w * 0.5,
            mute_y + mute_h * 0.5,
            14.0,
            m_fg,
        );
        self.hits.push(MenuHit {
            x: mute_x,
            y: mute_y,
            w: mute_w,
            h: mute_h,
            list_idx: None,
            action: MenuHitAction::ToggleMute,
        });

        let pct_lbl = if self.audio_muted { "Mute".into() } else { format!("{}%", self.audio_pct) };
        let pct_right = w - pad_x - 6.0;
        canvas.draw_text_right(text, &pct_lbl, pct_right, mute_y + mute_h * 0.5, 12.0, theme.fg_soft);

        // Slider
        let sl_x = mute_x + mute_w + 12.0;
        let sl_w = (pct_right - 46.0 - sl_x).max(60.0);
        let sl_cy = mute_y + mute_h * 0.5;
        canvas.fill_rounded_rect(sl_x, sl_cy - 2.5, sl_w, 5.0, 2.5, theme.trough);
        let frac = (self.audio_pct as f32 / 150.0).clamp(0.0, 1.0);
        let fill_w = (sl_w * frac).max(5.0);
        canvas.fill_rounded_rect(sl_x, sl_cy - 2.5, fill_w, 5.0, 2.5, theme.scale_highlight);
        let knob_x = sl_x + sl_w * frac;
        canvas.fill_circle(knob_x, sl_cy, 7.0, theme.fg_main);
        self.slider_rect = Some(SliderRect {
            x: sl_x - 6.0,
            y: mute_y,
            w: sl_w + 12.0,
            h: mute_h,
        });

        let sep_y = pad_y + vol_h + 7.0;
        canvas.fill_rect(pad_x + 4.0, sep_y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);

        let hdr_y = sep_y + 8.0;
        canvas.draw_text_left(text, "Ausgabegeräte", pad_x + 8.0, hdr_y + 10.0, 11.0, theme.fg_muted, None);

        let view_top = hdr_y + hdr_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };

        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        if self.audio_sinks.is_empty() {
            view.draw_text_left(text, "Keine Ausgabegeräte gefunden", pad_x + 8.0, 16.0, 12.0, theme.fg_muted, None);
        } else {
            for (i, sink) in self.audio_sinks.iter().enumerate() {
                let ry = (i as f32) * step - self.scroll_y;
                if ry + row_h <= 0.0 || ry >= view_h {
                    continue;
                }
                let hit_idx = self.hits.len();
                let highlighted = sink.active || self.selected_idx == i || self.hover_hit == Some(hit_idx);
                let col = if highlighted { theme.fg_main } else { theme.fg_soft };
                view.draw_text_left(text, &sink.desc, pad_x + 10.0, ry + row_h * 0.5, 13.0, col, Some(item_w - 34.0));
                if sink.active {
                    view.draw_text_right(text, "●", pad_x + item_w - 8.0, ry + row_h * 0.5, 9.0, theme.fg_main);
                }
                let vy0 = (view_top + ry).max(view_top);
                let vy1 = (view_top + ry + row_h).min(view_top + view_h);
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: vy0,
                    w: item_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(i),
                    action: MenuHitAction::SelectSink(sink.id),
                });
            }
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, sinks_h, theme);

        // Per-app audio streams mixer
        if !self.audio_streams.is_empty() {
            let mut sy = view_top + view_h + 7.0;
            canvas.fill_rect(pad_x + 4.0, sy, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
            sy += 8.0;
            canvas.draw_text_left(text, "Anwendungen", pad_x + 8.0, sy + 10.0, 11.0, theme.fg_muted, None);
            sy += hdr_h;

            for st in self.audio_streams.iter().take(5) {
                let mb_x = pad_x + 4.0;
                let mb_y = sy + 16.0;
                let mb_sz = 22.0f32;
                let st_bg = if st.muted { theme.alert_bg } else { theme.popover };
                let st_fg = if st.muted { theme.alert_fg } else { theme.fg_soft };
                canvas.fill_rounded_rect(mb_x, mb_y, mb_sz, mb_sz, 6.0, st_bg);
                draw_icon(
                    &mut canvas,
                    if st.muted { UiIcon::VolumeMute } else { UiIcon::Volume },
                    mb_x + mb_sz * 0.5,
                    mb_y + mb_sz * 0.5,
                    11.5,
                    st_fg,
                );
                self.hits.push(MenuHit {
                    x: mb_x,
                    y: mb_y,
                    w: mb_sz,
                    h: mb_sz,
                    list_idx: None,
                    action: MenuHitAction::ToggleStreamMute(st.id),
                });

                canvas.draw_text_left(text, &st.name, mb_x + 2.0, sy + 8.0, 12.0, theme.fg_main, Some(w - 2.0 * pad_x - 62.0));
                let spct = if st.muted { "Mute".into() } else { format!("{}%", st.pct) };
                canvas.draw_text_right(text, &spct, pct_right, sy + 8.0, 11.5, theme.fg_soft);

                let st_sl_x = mb_x + mb_sz + 10.0;
                let st_sl_w = (pct_right - st_sl_x).max(60.0);
                let st_cy = mb_y + mb_sz * 0.5;
                canvas.fill_rounded_rect(st_sl_x, st_cy - 2.0, st_sl_w, 4.0, 2.0, theme.trough);
                let sfr = (st.pct as f32 / 150.0).clamp(0.0, 1.0);
                let sfw = (st_sl_w * sfr).max(4.0);
                canvas.fill_rounded_rect(st_sl_x, st_cy - 2.0, sfw, 4.0, 2.0, theme.scale_highlight);
                canvas.fill_circle(st_sl_x + st_sl_w * sfr, st_cy, 5.5, theme.fg_main);
                self.stream_sliders.push((
                    st.id,
                    SliderRect {
                        x: st_sl_x - 6.0,
                        y: mb_y - 2.0,
                        w: st_sl_w + 12.0,
                        h: mb_sz + 4.0,
                    },
                ));

                sy += stream_row_h;
            }
        }

        Some(canvas)
    }

    fn render_fan(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let total_h: u32 = if !self.fan_state.present { 96 } else { 256 };
        self.card_height = total_h;
        self.max_scroll = 0.0;

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        // Header
        draw_icon(&mut canvas, UiIcon::Fan, pad_x + 14.0, pad_y + 12.0, 14.0, theme.fg_main);
        canvas.draw_text_left(text, "Lüfter", pad_x + 28.0, pad_y + 12.0, 12.5, theme.fg_main, None);
        let tw = text.measure_width(&self.fan_state.temp, 12.0) + 18.0;
        let tx = w - pad_x - 6.0 - tw;
        canvas.fill_rounded_rect(tx, pad_y + 1.0, tw, 22.0, 7.0, theme.popover);
        canvas.draw_text_center(text, &self.fan_state.temp, tx + tw * 0.5, pad_y + 12.0, 12.0, theme.fg_main, None);

        if !self.fan_state.present {
            canvas.draw_text_left(text, "K12 EC-Sysfs nicht verfügbar", pad_x + 8.0, pad_y + 46.0, 12.0, theme.fg_muted, None);
            return Some(canvas);
        }

        // Stats
        let mut y = pad_y + 34.0;
        canvas.draw_text_left(text, "CPU-Lüfter", pad_x + 8.0, y + 10.0, 12.0, theme.fg_muted, None);
        canvas.draw_text_right(text, &self.fan_state.rpm1, w - pad_x - 8.0, y + 10.0, 12.0, theme.fg_soft);
        y += 22.0;
        canvas.draw_text_left(text, "Systemlüfter", pad_x + 8.0, y + 10.0, 12.0, theme.fg_muted, None);
        canvas.draw_text_right(text, &self.fan_state.rpm2, w - pad_x - 8.0, y + 10.0, 12.0, theme.fg_soft);

        y += 28.0;
        canvas.fill_rect(pad_x + 4.0, y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
        y += 8.0;

        let item_w = w - 2.0 * pad_x;
        let row_h = 31.0f32;
        for (i, (ico, label, mode_key)) in [
            (UiIcon::Balanced, "Auto (EC)", "auto"),
            (UiIcon::FanFull, "Vollgas", "full"),
        ]
        .iter()
        .enumerate()
        {
            let is_act = self.fan_state.mode == *mode_key;
            let hit_idx = self.hits.len();
            let highlighted = is_act || self.selected_idx == i || self.hover_hit == Some(hit_idx);
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(&mut canvas, *ico, pad_x + 17.0, y + row_h * 0.5, 14.0, if highlighted { theme.fg_main } else { theme.fg_icon });
            canvas.draw_text_left(text, label, pad_x + 36.0, y + row_h * 0.5, 13.0, fg, None);
            if is_act {
                canvas.draw_text_right(text, "●", pad_x + item_w - 8.0, y + row_h * 0.5, 9.0, theme.fg_main);
            }
            self.hits.push(MenuHit {
                x: pad_x,
                y,
                w: item_w,
                h: row_h,
                list_idx: Some(i),
                action: MenuHitAction::SetFanMode((*mode_key).into()),
            });
            y += row_h + 2.0;
        }

        y += 5.0;
        canvas.fill_rect(pad_x + 4.0, y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
        y += 8.0;
        canvas.draw_text_left(text, "Feststufe", pad_x + 8.0, y + 8.0, 11.0, theme.fg_muted, None);
        y += 22.0;

        let btn_gap = 6.0f32;
        let btn_w = ((item_w - 8.0 - 5.0 * btn_gap) / 6.0).floor();
        let btn_h = 32.0f32;
        let mut bx = pad_x + 4.0;
        for lvl in 0..=5 {
            let lstr = lvl.to_string();
            let active = self.fan_state.mode == "fixed" && self.fan_state.level == lstr;
            let hit_idx = self.hits.len();
            let hovered = self.hover_hit == Some(hit_idx);
            let bg = if active {
                theme.active_bg
            } else if hovered {
                theme.hover_btn
            } else {
                theme.popover
            };
            let fg = if active {
                theme.fg_dark
            } else if hovered {
                theme.fg_main
            } else {
                theme.fg_soft
            };
            canvas.fill_rounded_rect(bx, y, btn_w, btn_h, 8.0, bg);
            if !active {
                canvas.stroke_rounded_rect(bx, y, btn_w, btn_h, 8.0, 1.0, theme.border_strong);
            }
            canvas.draw_text_center(text, &lstr, bx + btn_w * 0.5, y + btn_h * 0.5, 12.5, fg, None);
            self.hits.push(MenuHit {
                x: bx,
                y,
                w: btn_w,
                h: btn_h,
                list_idx: None,
                action: MenuHitAction::SetFanMode(format!("fixed-{lvl}")),
            });
            bx += btn_w + btn_gap;
        }
        Some(canvas)
    }

    fn render_wallpaper(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let matched = self.filtered_wallpapers();
        let pad_x = 12.0f32;
        let pad_y = 12.0f32;
        let hdr_h = 32.0f32;
        let panel_h = 270.0f32;
        let panel_gap = 8.0f32;
        let search_h = 36.0f32;
        let search_gap = 10.0f32;

        let cols = 2usize;
        let col_gap = 12.0f32;
        let row_gap = 10.0f32;
        let cell_w = ((w - 2.0 * pad_x - 10.0 - col_gap) / 2.0).floor();
        let thumb_h = 144.0f32;
        let label_h = 22.0f32;
        let cell_h = thumb_h + label_h;
        let rows_cnt = (matched.len() + 1) / cols;
        let step = cell_h + row_gap;
        let content_h = if rows_cnt == 0 {
            80.0
        } else {
            (rows_cnt as f32) * step - row_gap
        };
        let view_top = pad_y + hdr_h + panel_h + panel_gap + search_h + search_gap;
        let view_h = content_h.min(2.0 * cell_h + row_gap).max(80.0);
        let total_h = (view_top + view_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        self.max_scroll = (content_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        if !matched.is_empty() {
            self.selected_idx = self.selected_idx.min(matched.len() - 1);
        } else {
            self.selected_idx = 0;
        }

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        Self::draw_card_frame(&mut canvas, w, total_h as f32, theme, self.shell_config.overlay_border, self.shell_config.blur_enabled);

        let hdr_txt = format!("Wallpaper & Design  ·  {}", self.wallpapers.len());
        canvas.draw_text_left(text, &hdr_txt, pad_x + 4.0, pad_y + 13.0, 12.0, theme.fg_muted, None);

        // Random button
        let rbtn_w = 96.0f32;
        let rbtn_h = 26.0f32;
        let rbtn_x = w - pad_x - rbtn_w;
        let rbtn_y = pad_y;
        let r_hit_idx = self.hits.len();
        let r_hov = self.hover_hit == Some(r_hit_idx);
        let r_col = if r_hov { theme.fg_main } else { theme.fg_soft };
        canvas.stroke_rounded_rect(
            rbtn_x,
            rbtn_y,
            rbtn_w,
            rbtn_h,
            8.0,
            1.0,
            if r_hov { theme.scrollbar_hover } else { theme.border_strong },
        );
        draw_icon(&mut canvas, UiIcon::Refresh, rbtn_x + 16.0, rbtn_y + rbtn_h * 0.5, 12.5, r_col);
        canvas.draw_text_left(
            text,
            "Zufällig",
            rbtn_x + 28.0,
            rbtn_y + rbtn_h * 0.5,
            12.0,
            r_col,
            None,
        );
        self.hits.push(MenuHit {
            x: rbtn_x,
            y: rbtn_y,
            w: rbtn_w,
            h: rbtn_h,
            list_idx: None,
            action: MenuHitAction::RandomWallpaper,
        });

        // --- Design Controls Panel (consistent typography across all controls) ---
        let panel_y = pad_y + hdr_h;
        let panel_w = w - 2.0 * pad_x;
        canvas.fill_rounded_rect(pad_x, panel_y, panel_w, panel_h, 10.0, theme.dialog);
        if self.shell_config.overlay_border || self.shell_config.widget_opacity >= 10 {
            canvas.stroke_rounded_rect(pad_x, panel_y, panel_w, panel_h, 10.0, 1.0, theme.border);
        }

        let in_x = pad_x + 10.0;
        let in_w = panel_w - 20.0;

        // Row 1: Three toggles (Tonal from Wallpaper + Blur + Overlay Border)
        let tog_y = panel_y + 8.0;
        let tog_h = 28.0f32;
        let tog_gap = 6.0f32;
        let tog_w = ((in_w - 2.0 * tog_gap) / 3.0).floor();
        let tonal_on = self.shell_config.tonal_from_wallpaper;
        let blur_on = self.shell_config.blur_enabled;
        let border_on = self.shell_config.overlay_border;
        for (ti, (label, badge, active, act)) in [
            (
                "Tonal",
                if tonal_on { "Wallp." } else { "Eigene" },
                tonal_on,
                MenuHitAction::ToggleTonalWallpaper,
            ),
            (
                "Blur",
                if blur_on { "Ein" } else { "Aus" },
                blur_on,
                MenuHitAction::ToggleBlur,
            ),
            (
                "Rahmen",
                if border_on { "Ein" } else { "Aus" },
                border_on,
                MenuHitAction::ToggleOverlayBorder,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let bx = in_x + (ti as f32) * (tog_w + tog_gap);
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let bg = if active {
                theme.elevated
            } else if hov {
                theme.hover_btn
            } else {
                theme.popover
            };
            canvas.fill_rounded_rect(bx, tog_y, tog_w, tog_h, 7.0, bg);
            canvas.stroke_rounded_rect(
                bx,
                tog_y,
                tog_w,
                tog_h,
                7.0,
                1.0,
                if active { theme.border_focus } else { theme.border_strong },
            );
            canvas.draw_text_left(
                text,
                label,
                bx + 8.0,
                tog_y + tog_h * 0.5,
                12.0,
                theme.fg_main,
                None,
            );
            canvas.draw_text_right(
                text,
                badge,
                bx + tog_w - 8.0,
                tog_y + tog_h * 0.5,
                11.0,
                if active { theme.active_bg } else { theme.fg_muted },
            );
            self.hits.push(MenuHit {
                x: bx,
                y: tog_y,
                w: tog_w,
                h: tog_h,
                list_idx: None,
                action: act,
            });
        }

        // Row 2: 8 Color Swatches + Rainbow Hue Picker
        let row2_y = panel_y + 44.0;
        let row2_cy = row2_y + 12.0;
        let presets: [(u16, u8, Rgba); 8] = [
            (0, 0, Rgba::new(0x70, 0x70, 0x70, 255)),
            (212, 70, hls_to_rgba(212.0, 0.56, 0.72, 255)),
            (238, 68, hls_to_rgba(238.0, 0.58, 0.70, 255)),
            (275, 65, hls_to_rgba(275.0, 0.58, 0.68, 255)),
            (338, 65, hls_to_rgba(338.0, 0.58, 0.70, 255)),
            (32, 75, hls_to_rgba(32.0, 0.56, 0.76, 255)),
            (152, 62, hls_to_rgba(152.0, 0.50, 0.64, 255)),
            (184, 68, hls_to_rgba(184.0, 0.50, 0.68, 255)),
        ];
        for (si, (ph, ps, col)) in presets.iter().enumerate() {
            let sx = in_x + 9.0 + (si as f32) * 21.0;
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let sel = !tonal_on
                && self.shell_config.custom_sat == *ps
                && (*ps == 0 || self.shell_config.custom_hue == *ph);
            if sel || hov {
                let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                canvas.fill_circle(sx, row2_cy, 8.8, rcol);
                canvas.fill_circle(sx, row2_cy, 7.2, theme.dialog);
            }
            canvas.fill_circle(sx, row2_cy, 5.8, *col);
            self.hits.push(MenuHit {
                x: sx - 10.0,
                y: row2_y,
                w: 20.0,
                h: 24.0,
                list_idx: None,
                action: MenuHitAction::SelectColorPreset(*ph, *ps),
            });
        }

        let hue_x = in_x + 8.0 * 21.0 + 10.0;
        let hue_w = (in_x + in_w) - hue_x - 4.0;
        let segs = 48usize;
        let seg_w = hue_w / (segs as f32);
        for si in 0..segs {
            let deg = (si as f32 / segs as f32) * 360.0;
            let col = hls_to_rgba(deg, 0.55, 0.78, 255);
            canvas.fill_rect(hue_x + (si as f32) * seg_w, row2_cy - 3.5, seg_w + 0.6, 7.0, col);
        }
        canvas.stroke_rounded_rect(hue_x, row2_cy - 3.5, hue_w, 7.0, 3.5, 1.0, theme.border_strong);
        let h_frac = (self.shell_config.custom_hue.min(360) as f32) / 360.0;
        let h_kx = hue_x + h_frac * hue_w;
        let h_kcol = hls_to_rgba(
            self.shell_config.custom_hue as f32,
            0.58,
            (self.shell_config.custom_sat as f32 / 100.0).clamp(0.15, 0.90),
            255,
        );
        canvas.fill_circle(h_kx, row2_cy, 7.0, theme.fg_main);
        canvas.fill_circle(h_kx, row2_cy, 5.0, h_kcol);
        self.hue_slider = Some(SliderRect {
            x: hue_x - 6.0,
            y: row2_y,
            w: hue_w + 12.0,
            h: 24.0,
        });

        let half_w = ((in_w - 14.0) * 0.5).floor();
        let col2_x = in_x + half_w + 14.0;

        // Row 3: Two side-by-side sliders: Farbintensität (left) + Blur-Stärke (right)
        let row3_y = panel_y + 74.0;
        let sat_pct = self.shell_config.custom_sat.min(100);
        canvas.draw_text_left(
            text,
            "Farbintensität",
            in_x + 2.0,
            row3_y + 8.0,
            12.0,
            if tonal_on { theme.fg_muted } else { theme.fg_soft },
            None,
        );
        canvas.draw_text_right(
            text,
            &format!("{sat_pct}%"),
            in_x + half_w - 2.0,
            row3_y + 8.0,
            12.0,
            theme.fg_soft,
        );
        let sat_x = in_x + 4.0;
        let sat_w = half_w - 8.0;
        let sat_cy = row3_y + 25.0;
        canvas.fill_rounded_rect(sat_x, sat_cy - 2.2, sat_w, 4.4, 2.2, theme.trough);
        let sat_frac = (sat_pct as f32) / 100.0;
        canvas.fill_rounded_rect(
            sat_x,
            sat_cy - 2.2,
            (sat_w * sat_frac).max(4.4),
            4.4,
            2.2,
            if tonal_on { theme.scrollbar_hover } else { theme.scale_highlight },
        );
        canvas.fill_circle(sat_x + sat_w * sat_frac, sat_cy, 6.0, theme.fg_main);
        self.sat_slider = Some(SliderRect {
            x: sat_x - 6.0,
            y: row3_y + 14.0,
            w: sat_w + 12.0,
            h: 22.0,
        });

        let bl_str = self.shell_config.blur_strength.clamp(1, 15);
        canvas.draw_text_left(
            text,
            "Blur-Stärke",
            col2_x + 2.0,
            row3_y + 8.0,
            12.0,
            if blur_on { theme.fg_soft } else { theme.fg_muted },
            None,
        );
        canvas.draw_text_right(
            text,
            &if blur_on { format!("{bl_str} px") } else { "Aus".to_string() },
            col2_x + half_w - 2.0,
            row3_y + 8.0,
            12.0,
            if blur_on { theme.fg_main } else { theme.fg_muted },
        );
        let bl_x = col2_x + 4.0;
        let bl_w = half_w - 8.0;
        let bl_cy = row3_y + 25.0;
        canvas.fill_rounded_rect(bl_x, bl_cy - 2.2, bl_w, 4.4, 2.2, theme.trough);
        let bl_frac = ((bl_str - 1) as f32 / 14.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(
            bl_x,
            bl_cy - 2.2,
            (bl_w * bl_frac).max(4.4),
            4.4,
            2.2,
            if blur_on { theme.scale_highlight } else { theme.scrollbar_hover },
        );
        canvas.fill_circle(bl_x + bl_w * bl_frac, bl_cy, 6.0, theme.fg_main);
        self.blur_slider = Some(SliderRect {
            x: bl_x - 6.0,
            y: row3_y + 14.0,
            w: bl_w + 12.0,
            h: 22.0,
        });

        // Row 4: Two side-by-side sliders: Hintergrund-Deckkraft (left) + Widget-Deckkraft (right)
        let row4_y = panel_y + 114.0;
        let op_pct = self.shell_config.bar_opacity.min(100);
        canvas.draw_text_left(text, "Hintergrund", in_x + 2.0, row4_y + 8.0, 12.0, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{op_pct}%"), in_x + half_w - 2.0, row4_y + 8.0, 12.0, theme.fg_main);
        let op_x = in_x + 4.0;
        let op_w = half_w - 8.0;
        let op_cy = row4_y + 25.0;
        canvas.fill_rounded_rect(op_x, op_cy - 2.2, op_w, 4.4, 2.2, theme.trough);
        let op_frac = (op_pct as f32 / 100.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(op_x, op_cy - 2.2, (op_w * op_frac).max(4.4), 4.4, 2.2, theme.scale_highlight);
        canvas.fill_circle(op_x + op_w * op_frac, op_cy, 6.0, theme.fg_main);
        self.opacity_slider = Some(SliderRect {
            x: op_x - 6.0,
            y: row4_y + 14.0,
            w: op_w + 12.0,
            h: 22.0,
        });

        let wop_pct = self.shell_config.widget_opacity.min(100);
        canvas.draw_text_left(text, "Widget-Deckkraft", col2_x + 2.0, row4_y + 8.0, 12.0, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{wop_pct}%"), col2_x + half_w - 2.0, row4_y + 8.0, 12.0, theme.fg_main);
        let wop_x = col2_x + 4.0;
        let wop_w = half_w - 8.0;
        let wop_cy = row4_y + 25.0;
        canvas.fill_rounded_rect(wop_x, wop_cy - 2.2, wop_w, 4.4, 2.2, theme.trough);
        let wop_frac = (wop_pct as f32 / 100.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(wop_x, wop_cy - 2.2, (wop_w * wop_frac).max(4.4), 4.4, 2.2, theme.scale_highlight);
        canvas.fill_circle(wop_x + wop_w * wop_frac, wop_cy, 6.0, theme.fg_main);
        self.widget_opacity_slider = Some(SliderRect {
            x: wop_x - 6.0,
            y: row4_y + 14.0,
            w: wop_w + 12.0,
            h: 22.0,
        });

        // Row 5: Two side-by-side sliders: Schriftgröße (left) + Symbolgröße (right)
        let row5_y = panel_y + 154.0;
        let fs_pct = self.shell_config.font_scale.clamp(85, 130);
        canvas.draw_text_left(text, "Schriftgröße", in_x + 2.0, row5_y + 8.0, 12.0, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{fs_pct}%"), in_x + half_w - 2.0, row5_y + 8.0, 12.0, theme.fg_main);
        let fs_x = in_x + 4.0;
        let fs_w = half_w - 8.0;
        let fs_cy = row5_y + 25.0;
        canvas.fill_rounded_rect(fs_x, fs_cy - 2.2, fs_w, 4.4, 2.2, theme.trough);
        let fs_frac = ((fs_pct - 85) as f32 / 45.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(fs_x, fs_cy - 2.2, (fs_w * fs_frac).max(4.4), 4.4, 2.2, theme.scale_highlight);
        canvas.fill_circle(fs_x + fs_w * fs_frac, fs_cy, 6.0, theme.fg_main);
        self.font_scale_slider = Some(SliderRect {
            x: fs_x - 6.0,
            y: row5_y + 14.0,
            w: fs_w + 12.0,
            h: 22.0,
        });

        let is_pct = self.shell_config.icon_scale.clamp(75, 135);
        canvas.draw_text_left(text, "Symbolgröße", col2_x + 2.0, row5_y + 8.0, 12.0, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{is_pct}%"), col2_x + half_w - 2.0, row5_y + 8.0, 12.0, theme.fg_main);
        let is_x = col2_x + 4.0;
        let is_w = half_w - 8.0;
        let is_cy = row5_y + 25.0;
        canvas.fill_rounded_rect(is_x, is_cy - 2.2, is_w, 4.4, 2.2, theme.trough);
        let is_frac = ((is_pct - 75) as f32 / 60.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(is_x, is_cy - 2.2, (is_w * is_frac).max(4.4), 4.4, 2.2, theme.scale_highlight);
        canvas.fill_circle(is_x + is_w * is_frac, is_cy, 6.0, theme.fg_main);
        self.icon_scale_slider = Some(SliderRect {
            x: is_x - 6.0,
            y: row5_y + 14.0,
            w: is_w + 12.0,
            h: 22.0,
        });

        // Row 6: Dock-Größe (left) + Widget-Ton (right)
        let row6_y = panel_y + 194.0;
        let dk_sz = self.shell_config.dock_size.clamp(20, 36);
        canvas.draw_text_left(text, "Dock-Größe", in_x + 2.0, row6_y + 8.0, 12.0, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{dk_sz} px"), in_x + half_w - 2.0, row6_y + 8.0, 12.0, theme.fg_main);
        let dk_x = in_x + 4.0;
        let dk_w = half_w - 8.0;
        let dk_cy = row6_y + 25.0;
        canvas.fill_rounded_rect(dk_x, dk_cy - 2.2, dk_w, 4.4, 2.2, theme.trough);
        let dk_frac = ((dk_sz - 20) as f32 / 16.0).clamp(0.0, 1.0);
        canvas.fill_rounded_rect(dk_x, dk_cy - 2.2, (dk_w * dk_frac).max(4.4), 4.4, 2.2, theme.scale_highlight);
        canvas.fill_circle(dk_x + dk_w * dk_frac, dk_cy, 6.0, theme.fg_main);
        self.dock_size_slider = Some(SliderRect {
            x: dk_x - 6.0,
            y: row6_y + 14.0,
            w: dk_w + 12.0,
            h: 22.0,
        });

        canvas.draw_text_left(text, "Widget-Ton", col2_x + 2.0, row6_y + 6.0, 12.0, theme.fg_soft, None);
        let wmodes = [
            ("Tief", WidgetBgMode::Dark),
            ("Std", WidgetBgMode::Default),
            ("Klar", WidgetBgMode::Bright),
        ];
        let wchip_gap = 5.0f32;
        let wchip_w = ((half_w - 2.0 * wchip_gap) / 3.0).floor();
        let wchip_h = 22.0f32;
        let wchip_y = row6_y + 15.0;
        for (wi, (lbl, mode_val)) in wmodes.iter().enumerate() {
            let bx = col2_x + (wi as f32) * (wchip_w + wchip_gap);
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let act = self.shell_config.widget_bg_mode == *mode_val;
            let cbg = if act {
                theme.active_bg
            } else if hov {
                theme.hover_btn
            } else {
                theme.popover
            };
            let cfg = if act { theme.fg_dark } else { theme.fg_soft };
            canvas.fill_rounded_rect(bx, wchip_y, wchip_w, wchip_h, 6.0, cbg);
            canvas.draw_text_center(text, lbl, bx + wchip_w * 0.5, wchip_y + wchip_h * 0.5, 11.0, cfg, None);
            self.hits.push(MenuHit {
                x: bx,
                y: wchip_y,
                w: wchip_w,
                h: wchip_h,
                list_idx: None,
                action: MenuHitAction::SetWidgetBgMode(*mode_val),
            });
        }

        // Row 7: Bar / Dock Position (Unten, Oben, Links, Rechts)
        let row7_y = panel_y + 236.0;
        canvas.draw_text_left(text, "Position", in_x + 2.0, row7_y + 13.0, 12.0, theme.fg_soft, None);
        let edges = [
            ("Unten", BarEdge::Bottom),
            ("Oben", BarEdge::Top),
            ("Links", BarEdge::Left),
            ("Rechts", BarEdge::Right),
        ];
        let chips_x = in_x + 76.0;
        let chip_gap = 6.0f32;
        let chip_w = (((in_x + in_w) - chips_x - 3.0 * chip_gap) / 4.0).floor();
        let chip_h = 26.0f32;
        for (ei, (lbl, edge_val)) in edges.iter().enumerate() {
            let bx = chips_x + (ei as f32) * (chip_w + chip_gap);
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let act = self.shell_config.bar_edge == *edge_val;
            let cbg = if act {
                theme.active_bg
            } else if hov {
                theme.hover_btn
            } else {
                theme.popover
            };
            let cfg = if act { theme.fg_dark } else { theme.fg_soft };
            canvas.fill_rounded_rect(bx, row7_y, chip_w, chip_h, 7.0, cbg);
            canvas.draw_text_center(text, lbl, bx + chip_w * 0.5, row7_y + chip_h * 0.5, 11.5, cfg, None);
            self.hits.push(MenuHit {
                x: bx,
                y: row7_y,
                w: chip_w,
                h: chip_h,
                list_idx: None,
                action: MenuHitAction::SetBarEdge(*edge_val),
            });
        }

        self.draw_search_box(
            &mut canvas,
            text,
            pad_x,
            panel_y + panel_h + panel_gap,
            w - 2.0 * pad_x,
            "Wallpaper suchen…",
            theme,
        );

        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        for (grid_i, &wp_idx) in matched.iter().enumerate() {
            let r = grid_i / cols;
            let c = grid_i % cols;
            let x = pad_x + (c as f32) * (cell_w + col_gap);
            let ry = (r as f32) * step - self.scroll_y;
            if ry + cell_h <= 0.0 || ry >= view_h {
                continue;
            }
            let item = &self.wallpapers[wp_idx];
            let is_act = !self.current_wp.is_empty() && item.path == self.current_wp;
            let hit_idx = self.hits.len();
            let highlighted = is_act || self.selected_idx == grid_i || self.hover_hit == Some(hit_idx);

            view.fill_rounded_rect(x, ry, cell_w, thumb_h, 9.0, theme.thumb);
            if let Some(th) = self.thumbs.get(&item.path) {
                view.blit_rgba_rounded(x, ry, cell_w, thumb_h, 9.0, th.width, th.height, &th.data);
            }
            let (bd_w, bd_col) = if is_act {
                (1.5, theme.fg_main)
            } else if highlighted {
                (1.2, theme.wp_frame_hover)
            } else {
                (1.0, theme.trough)
            };
            view.stroke_rounded_rect(x, ry, cell_w, thumb_h, 9.0, bd_w, bd_col);

            if is_act {
                let px = x + cell_w - 22.0;
                let py = ry + 6.0;
                view.fill_rounded_rect(px, py, 16.0, 16.0, 8.0, theme.bg);
                view.draw_text_center(text, "●", px + 8.0, py + 8.0, 8.5, theme.fg_main, None);
            }

            view.draw_text_left(
                text,
                &item.title,
                x + 2.0,
                ry + thumb_h + 12.0,
                12.0,
                if highlighted { theme.fg_main } else { theme.fg_soft },
                Some(cell_w - 4.0),
            );

            let vy0 = (view_top + ry).max(view_top);
            let vy1 = (view_top + ry + cell_h).min(view_top + view_h);
            self.hits.push(MenuHit {
                x,
                y: vy0,
                w: cell_w,
                h: (vy1 - vy0).max(0.0),
                list_idx: Some(grid_i),
                action: MenuHitAction::ApplyWallpaper(item.path.clone()),
            });
        }

        if matched.is_empty() {
            view.draw_text_center(text, "Keine Wallpaper gefunden", w * 0.5, 40.0, 12.0, theme.fg_muted, None);
        }

        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, content_h, theme);
        Some(canvas)
    }

    pub fn ensure_selected_visible(&mut self) {
        let Some(kind) = self.kind else { return };
        if self.max_scroll <= 0.0 {
            return;
        }
        let (top, bottom) = match kind {
            MenuKind::Apps => {
                let step = 36.0f32;
                let t = (self.selected_idx as f32) * step;
                (t, t + 34.0)
            }
            MenuKind::Minimized | MenuKind::Audio => {
                let step = 34.0f32;
                let t = (self.selected_idx as f32) * step;
                (t, t + 32.0)
            }
            MenuKind::Layout => {
                let step = 33.0f32;
                let t = (self.selected_idx as f32) * step;
                (t, t + 31.0)
            }
            MenuKind::Wallpaper => {
                let row = self.selected_idx / 2;
                let step = 176.0f32;
                let t = (row as f32) * step;
                (t, t + 166.0)
            }
            _ => return,
        };
        if top < self.scroll_y {
            self.scroll_y = top.max(0.0);
        } else if bottom > self.scroll_y + self.scroll_view_h {
            self.scroll_y = (bottom - self.scroll_view_h).min(self.max_scroll);
        }
    }

    pub fn handle_key(&mut self, keysym_name: &str, utf8: Option<&str>, bg_tx: &Sender<BgMessage>) -> MenuEventResult {
        let Some(kind) = self.kind else {
            return MenuEventResult::None;
        };
        if keysym_name == "Escape" {
            return MenuEventResult::Close;
        }

        let cnt = self.selectable_count();
        match keysym_name {
            "Down" | "KP_Down" => {
                if cnt > 0 {
                    let step = if kind == MenuKind::Wallpaper { 2 } else { 1 };
                    self.selected_idx = (self.selected_idx + step).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Up" | "KP_Up" => {
                if cnt > 0 {
                    let step = if kind == MenuKind::Wallpaper { 2 } else { 1 };
                    self.selected_idx = self.selected_idx.saturating_sub(step);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Right" | "KP_Right" if kind == MenuKind::Wallpaper => {
                if cnt > 0 {
                    self.selected_idx = (self.selected_idx + 1).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Left" | "KP_Left" if kind == MenuKind::Wallpaper => {
                if cnt > 0 {
                    self.selected_idx = self.selected_idx.saturating_sub(1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Page_Down" | "KP_Page_Down" => {
                if cnt > 0 {
                    self.selected_idx = (self.selected_idx + 6).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Page_Up" | "KP_Page_Up" => {
                if cnt > 0 {
                    self.selected_idx = self.selected_idx.saturating_sub(6);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Return" | "KP_Enter" => {
                return self.activate_selected(bg_tx);
            }
            "BackSpace" if kind.has_search() => {
                if self.query.pop().is_some() {
                    self.selected_idx = 0;
                    self.scroll_y = 0.0;
                    if kind == MenuKind::Apps {
                        self.file_hits = search_user_files(&self.query, 6);
                    }
                    return MenuEventResult::Redraw;
                }
            }
            _ => {
                if kind == MenuKind::Fan {
                    if let Some(ch) = utf8.and_then(|s| s.chars().next()) {
                        if ('0'..='5').contains(&ch) {
                            return self.execute_action(
                                MenuHitAction::SetFanMode(format!("fixed-{ch}")),
                                bg_tx,
                            );
                        }
                    }
                }
                if kind.has_search() {
                    if let Some(txt) = utf8 {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            self.query.push_str(&clean);
                            self.selected_idx = 0;
                            self.scroll_y = 0.0;
                            if kind == MenuKind::Apps {
                                self.file_hits = search_user_files(&self.query, 6);
                            }
                            return MenuEventResult::Redraw;
                        }
                    }
                }
            }
        }
        MenuEventResult::None
    }

    pub fn activate_selected(&mut self, bg_tx: &Sender<BgMessage>) -> MenuEventResult {
        if let Some(hit) = self
            .hits
            .iter()
            .find(|h| h.list_idx == Some(self.selected_idx))
            .cloned()
        {
            return self.execute_action(hit.action, bg_tx);
        }
        MenuEventResult::None
    }

    pub fn handle_click(&mut self, x: f32, y: f32, right_click: bool, bg_tx: &Sender<BgMessage>) -> MenuEventResult {
        if !right_click {
            if let Some(sl) = self.slider_rect {
                if x >= sl.x && x <= sl.x + sl.w && y >= sl.y && y <= sl.y + sl.h {
                    self.slider_dragging = true;
                    return self.apply_slider_pos(x);
                }
            }
            if let Some(nsl) = self.night_slider {
                if x >= nsl.x && x <= nsl.x + nsl.w && y >= nsl.y && y <= nsl.y + nsl.h {
                    self.night_dragging = true;
                    return self.apply_slider_pos(x);
                }
            }
            let mut slider_hit = false;
            for (rect_opt, flag) in [
                (self.hue_slider, &mut self.hue_dragging),
                (self.sat_slider, &mut self.sat_dragging),
                (self.opacity_slider, &mut self.opacity_dragging),
                (self.widget_opacity_slider, &mut self.widget_opacity_dragging),
                (self.blur_slider, &mut self.blur_dragging),
                (self.font_scale_slider, &mut self.font_scale_dragging),
                (self.icon_scale_slider, &mut self.icon_scale_dragging),
                (self.dock_size_slider, &mut self.dock_size_dragging),
            ] {
                if let Some(sl) = rect_opt {
                    if x >= sl.x && x <= sl.x + sl.w && y >= sl.y && y <= sl.y + sl.h {
                        *flag = true;
                        slider_hit = true;
                        break;
                    }
                }
            }
            if slider_hit {
                return self.apply_slider_pos(x);
            }
            for &(sid, sl) in &self.stream_sliders {
                if x >= sl.x && x <= sl.x + sl.w && y >= sl.y && y <= sl.y + sl.h {
                    self.dragging_stream = Some(sid);
                    return self.apply_slider_pos(x);
                }
            }
        }
        if let Some(hit) = self
            .hits
            .iter()
            .find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h)
            .cloned()
        {
            if right_click {
                if let MenuHitAction::LaunchApp(idx) = hit.action {
                    if let Some(did) = self.apps_cache.get(idx).map(|a| a.desktop_id.clone()) {
                        return self.execute_action(MenuHitAction::TogglePinApp(did), bg_tx);
                    }
                }
                return MenuEventResult::None;
            }
            return self.execute_action(hit.action, bg_tx);
        }
        MenuEventResult::None
    }

    pub fn apply_slider_pos(&mut self, x: f32) -> MenuEventResult {
        if self.hue_dragging {
            if let Some(hsl) = self.hue_slider {
                let real_x = hsl.x + 6.0;
                let real_w = (hsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let h = (frac * 360.0).round() as u16;
                let was_tonal = self.shell_config.tonal_from_wallpaper;
                if was_tonal || self.shell_config.custom_hue != h {
                    self.shell_config.custom_hue = h;
                    if self.shell_config.custom_sat < 10 {
                        self.shell_config.custom_sat = 65;
                    }
                    if was_tonal {
                        self.shell_config.tonal_from_wallpaper = false;
                        set_wallpaper_theme_enabled(false, &self.current_wp);
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.sat_dragging {
            if let Some(ssl) = self.sat_slider {
                let real_x = ssl.x + 6.0;
                let real_w = (ssl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let s = (frac * 100.0).round() as u8;
                let was_tonal = self.shell_config.tonal_from_wallpaper;
                if was_tonal || self.shell_config.custom_sat != s {
                    self.shell_config.custom_sat = s;
                    if was_tonal {
                        self.shell_config.tonal_from_wallpaper = false;
                        set_wallpaper_theme_enabled(false, &self.current_wp);
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.opacity_dragging {
            if let Some(osl) = self.opacity_slider {
                let real_x = osl.x + 6.0;
                let real_w = (osl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let op = (frac * 100.0).round() as u8;
                if self.shell_config.bar_opacity != op {
                    self.shell_config.bar_opacity = op;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.widget_opacity_dragging {
            if let Some(wosl) = self.widget_opacity_slider {
                let real_x = wosl.x + 6.0;
                let real_w = (wosl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let wop = (frac * 100.0).round() as u8;
                if self.shell_config.widget_opacity != wop {
                    self.shell_config.widget_opacity = wop;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.icon_scale_dragging {
            if let Some(isl) = self.icon_scale_slider {
                let real_x = isl.x + 6.0;
                let real_w = (isl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let is = (75.0 + frac * 60.0).round() as u8;
                let stepped = ((is + 2) / 5) * 5;
                let is_clamped = stepped.clamp(75, 135);
                if self.shell_config.icon_scale != is_clamped {
                    self.shell_config.icon_scale = is_clamped;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.font_scale_dragging {
            if let Some(fsl) = self.font_scale_slider {
                let real_x = fsl.x + 6.0;
                let real_w = (fsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let fs = (85.0 + frac * 45.0).round() as u8;
                let stepped = ((fs + 2) / 5) * 5;
                let fs_clamped = stepped.clamp(85, 130);
                if self.shell_config.font_scale != fs_clamped {
                    self.shell_config.font_scale = fs_clamped;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.dock_size_dragging {
            if let Some(dsl) = self.dock_size_slider {
                let real_x = dsl.x + 6.0;
                let real_w = (dsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let dk = (20.0 + frac * 16.0).round() as u8;
                if self.shell_config.dock_size != dk {
                    self.shell_config.dock_size = dk;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyBarLayout;
                }
            }
            return MenuEventResult::None;
        }
        if self.blur_dragging {
            if let Some(bsl) = self.blur_slider {
                let real_x = bsl.x + 6.0;
                let real_w = (bsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let str_px = (1.0 + frac * 14.0).round() as u8;
                let was_off = !self.shell_config.blur_enabled;
                if was_off || self.shell_config.blur_strength != str_px {
                    self.shell_config.blur_strength = str_px;
                    self.shell_config.blur_enabled = true;
                    if was_off && self.shell_config.bar_opacity >= 96 {
                        self.shell_config.bar_opacity = 82;
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.night_dragging {
            if let Some(nsl) = self.night_slider {
                let real_x = nsl.x + 6.0;
                let real_w = (nsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let k = (3000.0 + frac * 3500.0).round() as u32;
                let k_step = ((k + 25) / 50) * 50;
                if self.shell_config.night_light_temp != k_step || !self.shell_config.night_light_enabled {
                    self.shell_config.night_light_temp = k_step.clamp(3000, 6500);
                    self.shell_config.night_light_enabled = true;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyNightLight;
                }
            }
            return MenuEventResult::None;
        }
        if let Some(sid) = self.dragging_stream {
            if let Some((_, sl)) = self.stream_sliders.iter().find(|(id, _)| *id == sid).copied() {
                let real_x = sl.x + 6.0;
                let real_w = (sl.w - 12.0).max(1.0);
                let pct = (((x - real_x) / real_w).clamp(0.0, 1.0) * 150.0).round() as i32;
                if let Some(st) = self.audio_streams.iter_mut().find(|s| s.id == sid) {
                    if st.pct != pct {
                        st.pct = pct;
                        set_stream_volume(sid, pct);
                        return MenuEventResult::Redraw;
                    }
                }
            }
            return MenuEventResult::None;
        }
        let Some(sl) = self.slider_rect else {
            return MenuEventResult::None;
        };
        let real_x = sl.x + 6.0;
        let real_w = (sl.w - 12.0).max(1.0);
        let pct = (((x - real_x) / real_w).clamp(0.0, 1.0) * 150.0).round() as i32;
        if pct != self.audio_pct {
            self.audio_pct = pct;
            spawn_detached("wpctl", &["set-volume", "-l", "1.5", "@DEFAULT_AUDIO_SINK@", &format!("{pct}%")]);
            return MenuEventResult::RefreshBar("audio");
        }
        MenuEventResult::None
    }

    pub fn execute_action(&mut self, action: MenuHitAction, bg_tx: &Sender<BgMessage>) -> MenuEventResult {
        match action {
            MenuHitAction::LaunchApp(idx) => {
                if let Some(app) = self.apps_cache.get(idx) {
                    launch_app(app);
                }
                MenuEventResult::Close
            }
            MenuHitAction::CopyText(txt) => {
                copy_to_clipboard(&txt);
                MenuEventResult::Close
            }
            MenuHitAction::OpenPath(p) => {
                spawn_detached("xdg-open", &[&p]);
                MenuEventResult::Close
            }
            MenuHitAction::TogglePinApp(did) => {
                if let Some(pos) = self
                    .shell_config
                    .pinned_apps
                    .iter()
                    .position(|p| p.eq_ignore_ascii_case(&did))
                {
                    self.shell_config.pinned_apps.remove(pos);
                } else {
                    self.shell_config.pinned_apps.push(did);
                }
                save_shell_config(&self.shell_config);
                if self.kind == Some(MenuKind::DockContext) {
                    return MenuEventResult::Close;
                }
                MenuEventResult::RefreshDock
            }
            MenuHitAction::LaunchDesktopId(did) => {
                if let Some(app) = self
                    .apps_cache
                    .iter()
                    .find(|a| a.desktop_id.eq_ignore_ascii_case(&did))
                {
                    launch_app(app);
                }
                MenuEventResult::Close
            }
            MenuHitAction::FocusClient(cid, tag_opt) => {
                std::thread::spawn(move || {
                    if let Some(t) = tag_opt {
                        crate::system::mmsg_dispatch_sync(&[&format!("view,{t},0")]);
                    }
                    crate::system::mmsg_dispatch_sync(&[&format!("focusid,{cid}")]);
                });
                MenuEventResult::Close
            }
            MenuHitAction::MinimizeClient(cid) => {
                mmsg_dispatch(&["minimized", &format!("client,{cid}")]);
                MenuEventResult::Close
            }
            MenuHitAction::CloseClient(cid) => {
                mmsg_dispatch(&["killclient", &format!("client,{cid}")]);
                MenuEventResult::Close
            }
            MenuHitAction::ToggleDockWorkspaceIsolation => {
                self.shell_config.dock_workspace_isolated = !self.shell_config.dock_workspace_isolated;
                save_shell_config(&self.shell_config);
                MenuEventResult::RefreshDock
            }
            MenuHitAction::SelectLayout(name) => {
                mmsg_dispatch(&[&format!("setlayout,{name}")]);
                MenuEventResult::Close
            }
            MenuHitAction::PowerAction(op) => {
                match op {
                    PowerOp::Poweroff => spawn_detached("systemctl", &["poweroff"]),
                    PowerOp::Reboot => spawn_detached("systemctl", &["reboot"]),
                    PowerOp::Suspend => spawn_detached("systemctl", &["suspend"]),
                    PowerOp::QuitMango => mmsg_dispatch(&["quit"]),
                }
                MenuEventResult::Close
            }
            MenuHitAction::SetPowerProfile(prof) => {
                set_power_profile(&prof);
                self.power_profile = prof;
                let _ = bg_tx.send(BgMessage::RedrawMenu);
                MenuEventResult::RefreshBar("powerprofile")
            }
            MenuHitAction::ToggleMute => {
                let next_muted = !self.audio_muted;
                self.audio_muted = next_muted;
                spawn_detached("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]);
                MenuEventResult::RefreshBar("audio")
            }
            MenuHitAction::ToggleStreamMute(sid) => {
                if let Some(st) = self.audio_streams.iter_mut().find(|s| s.id == sid) {
                    st.muted = !st.muted;
                }
                toggle_stream_mute(sid);
                MenuEventResult::Redraw
            }
            MenuHitAction::SelectSink(sid) => {
                let sid_str = sid.to_string();
                thread::spawn(move || {
                    let _ = crate::system::run_capture("wpctl", &["set-default", &sid_str]);
                });
                MenuEventResult::Close
            }
            MenuHitAction::SetFanMode(spec) => {
                if self.fan_busy {
                    return MenuEventResult::None;
                }
                self.fan_busy = true;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = apply_fan_mode(&spec);
                    if let Err(err) = res {
                        spawn_detached("notify-send", &["-a", "K12-Lüfter", "Lüftersteuerung", &err]);
                    }
                    let _ = tx.send(BgMessage::FanChanged);
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::ToggleTonalWallpaper => {
                let next = !self.shell_config.tonal_from_wallpaper;
                self.shell_config.tonal_from_wallpaper = next;
                save_shell_config(&self.shell_config);
                set_wallpaper_theme_enabled(next, &self.current_wp);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::ToggleBlur => {
                let next = !self.shell_config.blur_enabled;
                self.shell_config.blur_enabled = next;
                if next && self.shell_config.bar_opacity >= 96 {
                    self.shell_config.bar_opacity = 82;
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBlur
            }
            MenuHitAction::ToggleOverlayBorder => {
                self.shell_config.overlay_border = !self.shell_config.overlay_border;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::SetWidgetBgMode(mode) => {
                if self.shell_config.widget_bg_mode != mode {
                    self.shell_config.widget_bg_mode = mode;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectColorPreset(hue, sat) => {
                self.shell_config.tonal_from_wallpaper = false;
                self.shell_config.custom_hue = hue;
                self.shell_config.custom_sat = sat;
                save_shell_config(&self.shell_config);
                set_wallpaper_theme_enabled(false, &self.current_wp);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::SetBarEdge(edge) => {
                if self.shell_config.bar_edge != edge {
                    self.shell_config.bar_edge = edge;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyBarLayout;
                }
                MenuEventResult::None
            }
            MenuHitAction::ApplyWallpaper(path) => {
                self.current_wp = path.clone();
                spawn_detached(WALLPAPER_SCRIPT, &["set", &path]);
                MenuEventResult::Redraw
            }
            MenuHitAction::RandomWallpaper => {
                let matched = self.filtered_wallpapers();
                let pool: Vec<usize> = if matched.is_empty() {
                    (0..self.wallpapers.len()).collect()
                } else {
                    matched
                };
                if !pool.is_empty() {
                    let candidates: Vec<(usize, usize)> = pool
                        .iter()
                        .enumerate()
                        .filter(|(_, &wi)| self.wallpapers[wi].path != self.current_wp)
                        .map(|(gi, &wi)| (gi, wi))
                        .collect();
                    let (gi, wi) = if !candidates.is_empty() {
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.subsec_nanos() as usize)
                            .unwrap_or(0);
                        candidates[ts % candidates.len()]
                    } else {
                        (0, pool[0])
                    };
                    let path = self.wallpapers[wi].path.clone();
                    self.current_wp = path.clone();
                    self.selected_idx = gi;
                    self.ensure_selected_visible();
                    spawn_detached(WALLPAPER_SCRIPT, &["set", &path]);
                    return MenuEventResult::Redraw;
                }
                MenuEventResult::None
            }
            MenuHitAction::MinimizeFocused => {
                mmsg_dispatch(&["minimized"]);
                MenuEventResult::Close
            }
            MenuHitAction::RestoreMinimized(cid) => {
                let saved_pos = crate::system::get_cursor_pos();
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    crate::system::mmsg_dispatch_sync(&[
                        "restore_minimized",
                        &format!("client,{cid}"),
                    ]);
                    if let Some((cx, cy)) = saved_pos {
                        std::thread::sleep(std::time::Duration::from_millis(12));
                        let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
                        std::thread::sleep(std::time::Duration::from_millis(35));
                        let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
                    }
                });
                MenuEventResult::Close
            }
            MenuHitAction::RestoreAllMinimized(ids) => {
                let saved_pos = crate::system::get_cursor_pos();
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    for cid in ids {
                        crate::system::mmsg_dispatch_sync(&[
                            "restore_minimized",
                            &format!("client,{cid}"),
                        ]);
                    }
                    if let Some((cx, cy)) = saved_pos {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
                        std::thread::sleep(std::time::Duration::from_millis(35));
                        let _ = tx.send(BgMessage::RestoreCursorPos(cx, cy));
                    }
                });
                MenuEventResult::Close
            }
            MenuHitAction::CalPrevMonth => {
                if self.cal_month == 1 {
                    self.cal_month = 12;
                    self.cal_year -= 1;
                } else {
                    self.cal_month -= 1;
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::CalNextMonth => {
                if self.cal_month == 12 {
                    self.cal_month = 1;
                    self.cal_year += 1;
                } else {
                    self.cal_month += 1;
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::CalSelectDay(y, m, d) => {
                if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                    self.cal_selected_date = nd;
                    self.cal_year = y;
                    self.cal_month = m;
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::CalRefresh => {
                self.shell_config = load_shell_config();
                let urls = self.shell_config.calendar_ics_urls.clone();
                if !urls.is_empty() {
                    self.cal_loading = true;
                    let tx = bg_tx.clone();
                    thread::spawn(move || {
                        let evs = fetch_and_parse_calendars(&urls, true);
                        let _ = tx.send(BgMessage::CalendarEvents(evs));
                    });
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::CalPasteUrl => {
                let Some(clip) = read_clipboard_text() else {
                    self.cal_status_msg = Some("Zwischenablage ist leer — erst .ics-Link kopieren".into());
                    return MenuEventResult::Redraw;
                };
                let valid = clip.starts_with("https://")
                    || clip.starts_with("http://")
                    || clip.ends_with(".ics");
                if !valid {
                    self.cal_status_msg = Some("Kein gültiger http(s)://- oder .ics-Link".into());
                    return MenuEventResult::Redraw;
                }
                if !self.shell_config.calendar_ics_urls.iter().any(|u| u == &clip) {
                    self.shell_config.calendar_ics_urls.push(clip);
                    save_shell_config(&self.shell_config);
                }
                self.cal_status_msg = None;
                self.cal_loading = true;
                let urls = self.shell_config.calendar_ics_urls.clone();
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let evs = fetch_and_parse_calendars(&urls, true);
                    let _ = tx.send(BgMessage::CalendarEvents(evs));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::CalClearUrls => {
                self.shell_config.calendar_ics_urls.clear();
                self.cal_events.clear();
                self.cal_status_msg = None;
                self.cal_loading = false;
                save_shell_config(&self.shell_config);
                MenuEventResult::Redraw
            }
            MenuHitAction::MediaControl(act) => MenuEventResult::MediaAction(act),
            MenuHitAction::ToggleDnd => {
                toggle_dnd();
                self.dnd_enabled = is_dnd_enabled();
                let _ = bg_tx.send(BgMessage::DndStatus(self.dnd_enabled));
                MenuEventResult::Redraw
            }
            MenuHitAction::DismissAllNotifs => {
                dismiss_all_mako();
                self.notifs.clear();
                MenuEventResult::Redraw
            }
            MenuHitAction::ToggleNightLight => {
                self.shell_config.night_light_enabled = !self.shell_config.night_light_enabled;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyNightLight
            }
            MenuHitAction::SetNightTempPreset(k) => {
                self.shell_config.night_light_enabled = true;
                self.shell_config.night_light_temp = k;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyNightLight
            }
            MenuHitAction::DesktopOpen => {
                MenuEventResult::DesktopOpen(self.desktop_target_path.take())
            }
            MenuHitAction::DesktopCopy => {
                MenuEventResult::DesktopCopy(self.desktop_target_path.take())
            }
            MenuHitAction::DesktopCut => {
                MenuEventResult::DesktopCut(self.desktop_target_path.take())
            }
            MenuHitAction::DesktopPaste => {
                MenuEventResult::DesktopPaste(self.desktop_target_path.take())
            }
            MenuHitAction::DesktopTrash => {
                MenuEventResult::DesktopTrash(self.desktop_target_path.take())
            }
            MenuHitAction::DesktopEmptyTrash => MenuEventResult::DesktopEmptyTrash,
            MenuHitAction::DesktopNewFolder => MenuEventResult::DesktopNewFolder,
            MenuHitAction::DesktopOpenTerminal => MenuEventResult::DesktopOpenTerminal,
            MenuHitAction::DesktopSortName => MenuEventResult::DesktopSortName,
            MenuHitAction::DesktopRefresh => MenuEventResult::DesktopRefresh,
        }
    }
}
