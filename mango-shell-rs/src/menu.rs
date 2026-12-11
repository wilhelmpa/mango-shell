use crate::bar::DockItem;
use crate::icons::{draw_icon, IconResolver, UiIcon};
use crate::render::{Canvas, TextEngine};
use crate::system::{
    active_wallpaper_dir_display, apply_fan_mode, apply_mango_monitor_rule, build_tinted_svg,
    connect_network_device, connect_wifi, copy_to_clipboard, detect_hardware_capabilities,
    disconnect_network_device, dismiss_all_mako, eval_math_expr, fetch_and_parse_calendars,
    find_svg_source_for_wallpaper, fuzzy_subsequence, get_all_monitors, get_current_wallpaper,
    get_default_sink_info, get_power_profile, is_dnd_enabled, launch_app, list_audio_sinks,
    list_audio_streams, list_drm_modes, list_mako_history, list_mango_layouts,
    list_minimized_clients, list_wallpapers, load_desktop_apps, load_shell_config,
    load_svg_tint_state, mmsg_dispatch, preferred_primary_monitor_from_config,
    read_clipboard_text, read_fan_state, read_monitor_rule_from_conf, read_network_state,
    save_calendar_urls, save_shell_config, save_svg_tint_state, script_path, search_user_files,
    set_custom_wallpaper_dir, set_power_profile, set_stream_volume, set_wallpaper_theme_enabled,
    set_wifi_enabled, spawn_detached, toggle_dnd, toggle_stream_mute, AppEntry, AudioSink,
    AudioStream, BarEdge, BarNetworkStatus, BarStyle, CalendarEvent, ClientInfo, DockIconStyle,
    FileHit, HardwareCapabilities, K12FanState, LayoutOption, MediaStatus, MonitorState,
    NetworkKind, NetworkState, NotifItem, ShellConfig, SvgTintState, ThumbRgba, WallpaperItem,
};
use crate::theme::{hls_to_rgba, MenuBlurBackdrop, Rgba, Theme};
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
pub enum LayoutTab {
    Layouts,
    Workspaces,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperTab {
    Wallpapers,
    Colors,
    Layout,
    Widgets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Apps,
    Layout,
    Wallpaper,
    Minimized,
    Fan,
    Audio,
    Network,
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
            "network" => Some(Self::Network),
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
            | Self::Network
            | Self::PowerProfile
            | Self::Power
            | Self::Display => MenuAnchor::Right,
        }
    }

    pub fn width(self) -> u32 {
        match self {
            Self::Apps => 368,
            Self::Layout => 300,
            Self::Fan => 296,
            Self::Audio => 364,
            Self::Network => 348,
            Self::PowerProfile => 300,
            Self::Wallpaper => 560,
            Self::Minimized => 360,
            Self::Power => 248,
            Self::Calendar => 364,
            Self::DockContext => 256,
            Self::Display => 348,
            Self::DesktopContext => 236,
        }
    }
}

#[derive(Clone, Debug)]
pub enum MenuHitAction {
    LaunchApp(usize),
    ToggleAppsGridView,
    ToggleAppsGridLabels,
    CopyText(String),
    OpenPath(String),
    OpenUrl(String),
    ActivateNotif(String, String, String),
    TogglePinApp(String),
    LaunchDesktopId(String),
    FocusClient(i64, Option<i32>),
    MinimizeClient(i64),
    CloseClient(i64),
    ToggleDockWorkspaceIsolation,
    SelectLayout(String),
    SwitchLayoutTab(LayoutTab),
    SelectWsEditTag(i32),
    SaveWsName,
    ClearWsName,
    SaveSession,
    RestoreSession,
    ToggleAutoRestoreSession,
    ToggleWorkspaceShowNames,
    ToggleWorkspaceShowNumbers,
    ToggleWorkspaceShowIcons,
    ToggleWorkspaceShowLayout,
    ToggleWorkspaceShowDividers,
    PowerAction(PowerOp),
    SetPowerProfile(String),
    ToggleMute,
    SelectSink(i64),
    ToggleStreamMute(i64),
    ToggleWifi,
    RefreshNetwork,
    ConnectWifi {
        ssid: String,
        secured: bool,
        saved: bool,
    },
    SubmitWifiPassword,
    CancelWifiPassword,
    DisconnectNetwork(String),
    ConnectEthernet(String),
    OpenNetworkSettings,
    SetFanMode(String),
    ToggleWidgetVisible(&'static str),
    ToggleWidgetLabel(&'static str),
    SetAllWidgetsVisible,
    SetAllWidgetLabels(bool),
    ApplyWallpaper(String),
    RandomWallpaper,
    PickWallpaperDir,
    ResetWallpaperDir,
    ResetSvgTint,
    SetSvgTint(u16, u8),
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
    SelectDisplayMonitor(String),
    ApplyDisplayScale(String, u16),
    ApplyDisplayResolution(String, i32, i32),
    SetDisplayPrimary(String),
    OpenDisplayMenu,
    ToggleTonalWallpaper,
    ResetDesignDefaults,
    ToggleBlur,
    ToggleWindowBlur,
    ToggleWindowSyncBar,
    ToggleWidgetBlack,
    ToggleWidgetWhite,
    ToggleOverlayBorder,
    ToggleInnerBorder,
    SetBorderColorAuto,
    SelectBorderColorPreset(u16, u8),
    SetFolderAccentOrig,
    SetFolderAccentWallpaper,
    SelectFolderAccentPreset(u16, u8),
    SetFgMainAuto,
    SelectFgMainPreset(u16, u8, u8),
    SetFgMutedAuto,
    SelectFgMutedPreset(u16, u8, u8),
    SelectColorPreset(u16, u8, i8),
    SetFontWeight(u16),
    SetBarEdge(BarEdge),
    SetBarStyle(BarStyle),
    SetDockIconStyle(DockIconStyle),
    ToggleGothCorners,
    ToggleBarAutoHide,
    ToggleWallpaperAnim,
    SetWallpaperTab(WallpaperTab),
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
    RedrawBarsAndMenu,
    Close,
    RefreshBar(&'static str),
    OpenMenu(MenuKind),
    RefreshDock,
    RefreshDockAndClose,
    PreviewBrightness(u8),
    ApplyBrightness(u8),
    ApplyNightLight,
    ApplyTheme,
    ApplyBlur,
    ApplyWallpaperDim,
    PickWallpaperDir,
    ApplyBarLayout,
    ApplyWallpaperAnim,
    ApplyFolderAccent,
    ApplyAllDesign,
    RestoreMinimizedClients(Vec<i64>),
    MediaAction(&'static str),
    ActivateNotif(String, String, String),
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
    NetworkBarStatus(BarNetworkStatus),
    NetworkStateLoaded(NetworkState),
    NetworkActionDone(Result<(), String>, NetworkState),
    MediaPlayers(Vec<MediaStatus>),
    CalendarEvents(Vec<CalendarEvent>),
    NotifSummary(bool, usize),
    MailChecked(crate::system::MailCheckResult),
    DesktopChanged,
    ThumbLoaded(u64, String, ThumbRgba),
    WallpaperDirPicked(Option<String>, Option<String>),
    FolderIconsUpdated,
    FanChanged,
    RedrawMenu,
    RestoreCursorPos(f64, f64),
}

enum ContextRow {
    Item {
        icon: UiIcon,
        label: String,
        active: bool,
        danger: bool,
        action: MenuHitAction,
    },
    Separator,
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
    pub target_connector: String,

    pub apps_cache: Vec<AppEntry>,
    pub file_hits: Vec<FileHit>,
    pub icon_resolver: IconResolver,
    pub layouts: Vec<LayoutOption>,
    pub layout_tab: LayoutTab,
    pub ws_edit_tag: i32,
    pub ws_name_input: String,
    pub saved_session_summary: Option<String>,
    pub session_feedback: Option<String>,
    pub wallpapers: Vec<WallpaperItem>,
    pub current_wp: String,
    pub wp_dir_label: String,
    pub wp_dir_custom: bool,
    pub caret_visible: bool,
    pub caret_blink_at: std::time::Instant,
    pub wp_tab: WallpaperTab,
    pub svg_tint: SvgTintState,
    pub svg_hue_slider: Option<SliderRect>,
    pub svg_hue_dragging: bool,
    pub thumbs: HashMap<String, ThumbRgba>,
    pub thumbs_pending: std::collections::HashSet<String>,
    pub thumb_gen: u64,
    pub thumb_cancel: Option<Arc<AtomicBool>>,

    pub minimized: Vec<ClientInfo>,
    pub fan_state: K12FanState,
    pub fan_busy: bool,

    pub network_state: NetworkState,
    pub network_busy: bool,
    pub network_status_msg: Option<String>,
    pub net_pw_ssid: Option<String>,
    pub net_pw_input: String,

    pub brightness_pct: u8,
    pub brightness_slider: Option<SliderRect>,
    pub brightness_dragging: bool,
    pub brightness_dirty_apply: bool,
    pub last_brightness_apply: std::time::Instant,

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
    pub bar_tone_slider: Option<SliderRect>,
    pub bar_tone_dragging: bool,
    pub border_hue_slider: Option<SliderRect>,
    pub border_hue_dragging: bool,
    pub folder_accent_hue_slider: Option<SliderRect>,
    pub folder_accent_hue_dragging: bool,
    pub opacity_slider: Option<SliderRect>,
    pub opacity_dragging: bool,
    pub blur_slider: Option<SliderRect>,
    pub blur_dragging: bool,
    pub wallpaper_dim_slider: Option<SliderRect>,
    pub wallpaper_dim_dragging: bool,
    pub font_scale_slider: Option<SliderRect>,
    pub font_scale_dragging: bool,
    pub dock_size_slider: Option<SliderRect>,
    pub dock_size_dragging: bool,
    pub widget_padding_slider: Option<SliderRect>,
    pub widget_padding_dragging: bool,
    pub widget_padding_v_slider: Option<SliderRect>,
    pub widget_padding_v_dragging: bool,
    pub gap_inner_slider: Option<SliderRect>,
    pub gap_inner_dragging: bool,
    pub gap_outer_slider: Option<SliderRect>,
    pub gap_outer_dragging: bool,
    pub border_radius_slider: Option<SliderRect>,
    pub border_radius_dragging: bool,
    pub dock_icon_radius_slider: Option<SliderRect>,
    pub dock_icon_radius_dragging: bool,
    pub widget_opacity_slider: Option<SliderRect>,
    pub widget_opacity_dragging: bool,
    pub window_opacity_slider: Option<SliderRect>,
    pub window_opacity_dragging: bool,
    pub widget_tone_slider: Option<SliderRect>,
    pub widget_tone_dragging: bool,
    pub icon_scale_slider: Option<SliderRect>,
    pub icon_scale_dragging: bool,
    pub app_icon_scale_slider: Option<SliderRect>,
    pub app_icon_scale_dragging: bool,
    pub fg_main_hue_slider: Option<SliderRect>,
    pub fg_main_hue_dragging: bool,
    pub fg_muted_hue_slider: Option<SliderRect>,
    pub fg_muted_hue_dragging: bool,
    pub desktop_target_path: Option<PathBuf>,
    pub blur_backdrop: Option<MenuBlurBackdrop>,

    pub hw_caps: HardwareCapabilities,
    pub monitors_list: Vec<MonitorState>,
    pub selected_display_mon: String,
    pub display_modes: Vec<(i32, i32)>,

    pub power_profile: String,

    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected_date: NaiveDate,
    pub cal_events: Vec<CalendarEvent>,
    pub cal_loading: bool,
    pub cal_status_msg: Option<String>,
    pub cal_clear_confirm: bool,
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
        let (wp_dir_label, wp_dir_custom) = active_wallpaper_dir_display();
        let svg_tint = load_svg_tint_state();
        Self {
            kind: None,
            query: String::new(),
            scroll_y: 0.0,
            max_scroll: 0.0,
            selected_idx: 0,
            hover_hit: None,
            shell_config: load_shell_config(),
            dock_target: None,
            target_connector: String::new(),
            apps_cache: load_desktop_apps(),
            file_hits: Vec::new(),
            icon_resolver: IconResolver::new(),
            layouts: Vec::new(),
            layout_tab: LayoutTab::Layouts,
            ws_edit_tag: 1,
            ws_name_input: String::new(),
            saved_session_summary: crate::session::load_saved_session()
                .map(|s| crate::session::session_summary(&s)),
            session_feedback: None,
            wallpapers: list_wallpapers(),
            current_wp: get_current_wallpaper(),
            wp_dir_label,
            wp_dir_custom,
            caret_visible: true,
            caret_blink_at: std::time::Instant::now(),
            wp_tab: WallpaperTab::Wallpapers,
            svg_tint,
            svg_hue_slider: None,
            svg_hue_dragging: false,
            thumbs: HashMap::new(),
            thumbs_pending: std::collections::HashSet::new(),
            thumb_gen: 0,
            thumb_cancel: None,
            minimized: Vec::new(),
            fan_state: K12FanState::default(),
            fan_busy: false,
            network_state: NetworkState::default(),
            network_busy: false,
            network_status_msg: None,
            net_pw_ssid: None,
            net_pw_input: String::new(),
            brightness_pct: 80,
            brightness_slider: None,
            brightness_dragging: false,
            brightness_dirty_apply: false,
            last_brightness_apply: std::time::Instant::now(),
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
            bar_tone_slider: None,
            bar_tone_dragging: false,
            border_hue_slider: None,
            border_hue_dragging: false,
            folder_accent_hue_slider: None,
            folder_accent_hue_dragging: false,
            opacity_slider: None,
            opacity_dragging: false,
            blur_slider: None,
            blur_dragging: false,
            wallpaper_dim_slider: None,
            wallpaper_dim_dragging: false,
            font_scale_slider: None,
            font_scale_dragging: false,
            dock_size_slider: None,
            dock_size_dragging: false,
            widget_padding_slider: None,
            widget_padding_dragging: false,
            widget_padding_v_slider: None,
            widget_padding_v_dragging: false,
            gap_inner_slider: None,
            gap_inner_dragging: false,
            gap_outer_slider: None,
            gap_outer_dragging: false,
            border_radius_slider: None,
            border_radius_dragging: false,
            dock_icon_radius_slider: None,
            dock_icon_radius_dragging: false,
            widget_opacity_slider: None,
            widget_opacity_dragging: false,
            window_opacity_slider: None,
            window_opacity_dragging: false,
            widget_tone_slider: None,
            widget_tone_dragging: false,
            icon_scale_slider: None,
            icon_scale_dragging: false,
            app_icon_scale_slider: None,
            app_icon_scale_dragging: false,
            fg_main_hue_slider: None,
            fg_main_hue_dragging: false,
            fg_muted_hue_slider: None,
            fg_muted_hue_dragging: false,
            desktop_target_path: None,
            blur_backdrop: None,
            hw_caps: detect_hardware_capabilities(),
            monitors_list: Vec::new(),
            selected_display_mon: String::new(),
            display_modes: Vec::new(),
            power_profile: "balanced".to_string(),
            cal_year: now.year(),
            cal_month: now.month(),
            cal_selected_date: now.date_naive(),
            cal_events: Vec::new(),
            cal_loading: false,
            cal_status_msg: None,
            cal_clear_confirm: false,
            media: None,
            notifs: Vec::new(),
            dnd_enabled: false,
            hits: Vec::new(),
            card_height: 200,
            scroll_view_top: 0.0,
            scroll_view_h: 400.0,
        }
    }

    pub fn reset_caret_blink(&mut self) {
        self.caret_visible = true;
        self.caret_blink_at = std::time::Instant::now();
    }

    pub fn has_text_input(&self) -> bool {
        match self.kind {
            Some(MenuKind::Apps) => true,
            Some(MenuKind::Wallpaper) => self.wp_tab == WallpaperTab::Wallpapers,
            Some(MenuKind::Layout) => self.layout_tab == LayoutTab::Workspaces,
            Some(MenuKind::Network) => self.net_pw_ssid.is_some(),
            _ => false,
        }
    }

    pub fn tick_caret_blink(&mut self, now: std::time::Instant) -> bool {
        if !self.has_text_input() {
            return false;
        }
        if now.duration_since(self.caret_blink_at) >= std::time::Duration::from_millis(530) {
            self.caret_visible = !self.caret_visible;
            self.caret_blink_at = now;
            return true;
        }
        false
    }

    pub fn open(&mut self, kind: MenuKind, bg_tx: &Sender<BgMessage>) {
        self.kind = Some(kind);
        self.query.clear();
        self.reset_caret_blink();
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
        self.brightness_slider = None;
        self.stop_slider_drag();

        match kind {
            MenuKind::Apps => {
                self.apps_cache = load_desktop_apps();
            }
            MenuKind::Layout => {
                self.layouts = list_mango_layouts();
                self.selected_idx = self.layouts.iter().position(|l| l.active).unwrap_or(0);
                self.session_feedback = None;
                self.saved_session_summary = crate::session::load_saved_session()
                    .map(|s| crate::session::session_summary(&s));
                if self.ws_edit_tag < 1 || self.ws_edit_tag > 9 {
                    self.ws_edit_tag = 1;
                }
                let mon = self.active_layout_connector();
                self.ws_name_input = self
                    .shell_config
                    .workspace_name(&mon, self.ws_edit_tag)
                    .unwrap_or("")
                    .to_string();
            }
            MenuKind::Power | MenuKind::DockContext | MenuKind::DesktopContext => {}
            MenuKind::Display => {
                self.hw_caps = detect_hardware_capabilities();
                self.monitors_list = get_all_monitors();
                let picked = if !self.target_connector.is_empty()
                    && self.monitors_list.iter().any(|m| m.name == self.target_connector)
                {
                    self.target_connector.clone()
                } else {
                    self.monitors_list
                        .iter()
                        .find(|m| m.active)
                        .or_else(|| self.monitors_list.first())
                        .map(|m| m.name.clone())
                        .unwrap_or_default()
                };
                self.display_modes = if picked.is_empty() {
                    Vec::new()
                } else {
                    list_drm_modes(&picked)
                };
                self.selected_display_mon = picked;
            }
            MenuKind::Calendar => {
                let now = Local::now();
                self.cal_year = now.year();
                self.cal_month = now.month();
                self.cal_selected_date = now.date_naive();
                self.cal_status_msg = None;
                self.cal_clear_confirm = false;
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
                self.hw_caps.has_power_profiles =
                    crate::system::get_power_profile_opt().is_some();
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
            MenuKind::Network => {
                self.net_pw_ssid = None;
                self.net_pw_input.clear();
                self.network_status_msg = None;
                self.network_busy = true;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkStateLoaded(st));
                });
            }
            MenuKind::Fan => {
                self.fan_state = read_fan_state();
                self.hw_caps.has_fan_control =
                    self.fan_state.present && self.fan_state.writable;
                self.hw_caps.has_hwmon_fan =
                    self.fan_state.present && !self.fan_state.writable;
                self.fan_busy = false;
                self.selected_idx = match self.fan_state.mode.as_str() {
                    "curve" => 1,
                    _ => 0,
                };
            }
            MenuKind::Minimized => {
                self.minimized = list_minimized_clients();
            }
            MenuKind::Wallpaper => {
                self.hw_caps = detect_hardware_capabilities();
                let (lbl, cust) = active_wallpaper_dir_display();
                self.wp_dir_label = lbl;
                self.wp_dir_custom = cust;
                self.wallpapers = list_wallpapers();
                self.current_wp = get_current_wallpaper();
                self.svg_tint = load_svg_tint_state();
                if self.svg_tint.active && self.current_wp != self.svg_tint.tinted_path {
                    self.svg_tint.active = false;
                    save_svg_tint_state(&self.svg_tint);
                }
                if let Some(pos) = self.wallpapers.iter().position(|w| {
                    w.path == self.current_wp
                        || (self.svg_tint.active && w.path == self.svg_tint.source_path)
                }) {
                    self.selected_idx = pos;
                }
                self.request_missing_thumbs(bg_tx);
            }
        }
    }

    pub fn is_dragging_slider(&self) -> bool {
        self.slider_dragging
            || self.dragging_stream.is_some()
            || self.brightness_dragging
            || self.night_dragging
            || self.hue_dragging
            || self.sat_dragging
            || self.bar_tone_dragging
            || self.border_hue_dragging
            || self.folder_accent_hue_dragging
            || self.opacity_dragging
            || self.blur_dragging
            || self.wallpaper_dim_dragging
            || self.font_scale_dragging
            || self.dock_size_dragging
            || self.widget_padding_dragging
            || self.widget_padding_v_dragging
            || self.gap_inner_dragging
            || self.gap_outer_dragging
            || self.border_radius_dragging
            || self.dock_icon_radius_dragging
            || self.widget_opacity_dragging
            || self.window_opacity_dragging
            || self.widget_tone_dragging
            || self.icon_scale_dragging
            || self.app_icon_scale_dragging
            || self.fg_main_hue_dragging
            || self.fg_muted_hue_dragging
            || self.svg_hue_dragging
    }

    pub fn active_svg_source(&self) -> Option<String> {
        find_svg_source_for_wallpaper(&self.current_wp, &self.svg_tint)
    }

    pub fn apply_svg_tint(&mut self, hue: u16, sat: u8) -> bool {
        let Some(source) = self.active_svg_source() else {
            return false;
        };
        let Some(tinted) = build_tinted_svg(&source, hue, sat) else {
            return false;
        };
        self.svg_tint = SvgTintState {
            source_path: source,
            tinted_path: tinted.clone(),
            active: true,
            hue,
            sat,
        };
        save_svg_tint_state(&self.svg_tint);
        self.current_wp = tinted.clone();
        let _ = std::fs::write(
            crate::system::home_dir().join(".config/mango/current-wallpaper"),
            format!("{tinted}\n"),
        );
        spawn_detached(&script_path("wallpaper.sh"), &["set", &tinted]);
        true
    }

    pub fn reset_svg_tint(&mut self) -> bool {
        if !self.svg_tint.active {
            return false;
        }
        let source = self.svg_tint.source_path.clone();
        self.svg_tint.active = false;
        save_svg_tint_state(&self.svg_tint);
        if !source.is_empty() && Path::new(&source).is_file() {
            self.current_wp = source.clone();
            let _ = std::fs::write(
                crate::system::home_dir().join(".config/mango/current-wallpaper"),
                format!("{source}\n"),
            );
            spawn_detached(&script_path("wallpaper.sh"), &["set", &source]);
            return true;
        }
        false
    }

    pub fn stop_slider_drag(&mut self) {
        self.slider_dragging = false;
        self.dragging_stream = None;
        self.brightness_dragging = false;
        self.night_dragging = false;
        self.hue_dragging = false;
        self.sat_dragging = false;
        self.bar_tone_dragging = false;
        self.border_hue_dragging = false;
        self.folder_accent_hue_dragging = false;
        self.opacity_dragging = false;
        self.blur_dragging = false;
        self.wallpaper_dim_dragging = false;
        self.font_scale_dragging = false;
        self.dock_size_dragging = false;
        self.widget_padding_dragging = false;
        self.widget_padding_v_dragging = false;
        self.gap_inner_dragging = false;
        self.gap_outer_dragging = false;
        self.border_radius_dragging = false;
        self.dock_icon_radius_dragging = false;
        self.widget_opacity_dragging = false;
        self.window_opacity_dragging = false;
        self.widget_tone_dragging = false;
        self.icon_scale_dragging = false;
        self.app_icon_scale_dragging = false;
        self.fg_main_hue_dragging = false;
        self.fg_muted_hue_dragging = false;
        self.svg_hue_dragging = false;
    }

    pub fn close(&mut self) {
        self.kind = None;
        self.hover_hit = None;
        self.stop_slider_drag();
        self.dock_target = None;
        self.target_connector.clear();
        self.desktop_target_path = None;
        self.cal_clear_confirm = false;
        self.blur_backdrop = None;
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
            Some(MenuKind::Layout) => {
                if self.layout_tab == LayoutTab::Layouts {
                    self.layouts.len()
                } else {
                    0
                }
            }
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
            Some(MenuKind::Network) => self.network_state.networks.len(),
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
        self.brightness_slider = None;
        self.night_slider = None;
        self.hue_slider = None;
        self.svg_hue_slider = None;
        self.sat_slider = None;
        self.bar_tone_slider = None;
        self.border_hue_slider = None;
        self.folder_accent_hue_slider = None;
        self.opacity_slider = None;
        self.blur_slider = None;
        self.wallpaper_dim_slider = None;
        self.font_scale_slider = None;
        self.dock_size_slider = None;
        self.widget_padding_slider = None;
        self.widget_padding_v_slider = None;
        self.gap_inner_slider = None;
        self.gap_outer_slider = None;
        self.border_radius_slider = None;
        self.dock_icon_radius_slider = None;
        self.widget_opacity_slider = None;
        self.window_opacity_slider = None;
        self.widget_tone_slider = None;
        self.icon_scale_slider = None;
        self.app_icon_scale_slider = None;
        self.fg_main_hue_slider = None;
        self.fg_muted_hue_slider = None;
        if self.shell_config.blur_enabled {
            if let Some(ref mut bd) = self.blur_backdrop {
                bd.ensure_blurred(self.shell_config.blur_strength);
            }
        }

        // First compute exact height + layout before creating the canvas
        let mut canvas = match kind {
            MenuKind::Apps => self.render_apps(w, scale, theme, text),
            MenuKind::Layout => self.render_layout(w, scale, theme, text),
            MenuKind::Wallpaper => self.render_wallpaper(w, scale, theme, text),
            MenuKind::Minimized => self.render_minimized(w, scale, theme, text),
            MenuKind::Fan => self.render_fan(w, scale, theme, text),
            MenuKind::Audio => self.render_audio(w, scale, theme, text),
            MenuKind::Network => self.render_network(w, scale, theme, text),
            MenuKind::PowerProfile => self.render_powerprofile(w, scale, theme, text),
            MenuKind::Power => self.render_power(w, scale, theme, text),
            MenuKind::Calendar => self.render_calendar(w, scale, theme, text),
            MenuKind::DockContext => self.render_dock_context(w, scale, theme, text),
            MenuKind::Display => self.render_display(w, scale, theme, text),
            MenuKind::DesktopContext => self.render_desktop_context(w, scale, theme, text),
        }?;
        let card_r = self.shell_config.border_radius.min(24) as f32;
        if self.shell_config.blur_enabled && self.blur_backdrop.is_some() {
            canvas.clip_rounded_rect_aa(card_r);
        }
        Some(canvas)
    }

    fn draw_card_frame(&self, canvas: &mut Canvas, w: f32, h: f32, theme: &Theme) {
        let card_r = self.shell_config.border_radius.min(24) as f32;
        let stroke_r = (card_r - 0.5).max(0.0);
        if self.shell_config.blur_enabled {
            if let Some(ref bd) = self.blur_backdrop {
                let bottom_aligned = self.shell_config.bar_edge == BarEdge::Bottom
                    && self.kind != Some(MenuKind::DesktopContext);
                let (bw, bh, rgba) = bd.slice_for_height(h.round().max(1.0) as u32, bottom_aligned);
                canvas.blit_rgba(0.0, 0.0, w, h, bw, bh, rgba, true);
                canvas.fill_rect(0.0, 0.0, w, h, theme.bg);
                if self.shell_config.overlay_border {
                    canvas.stroke_rounded_rect(0.5, 0.5, w - 1.0, h - 1.0, stroke_r, 1.0, theme.border);
                }
                return;
            }
        }
        canvas.fill_rounded_rect(0.0, 0.0, w, h, card_r, theme.bg);
        if self.shell_config.overlay_border {
            canvas.stroke_rounded_rect(0.5, 0.5, w - 1.0, h - 1.0, stroke_r, 1.0, theme.border);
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
        if self.shell_config.inner_border {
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
        }
        draw_icon(canvas, UiIcon::Search, x + 17.0, y + h * 0.5, 13.5, theme.fg_muted);
        let text_x = x + 31.0;
        let caret_y = y + (h - 15.0) * 0.5;
        if self.query.is_empty() {
            if self.caret_visible {
                canvas.fill_rounded_rect(text_x, caret_y, 1.5, 15.0, 0.75, theme.fg_main);
            }
            canvas.draw_text_left(
                text,
                placeholder,
                text_x + 5.0,
                y + h * 0.5,
                13.0,
                theme.fg_muted,
                Some(w - 47.0),
            );
        } else {
            canvas.draw_text_left(
                text,
                &self.query,
                text_x,
                y + h * 0.5,
                13.0,
                theme.fg_main,
                Some(w - 46.0),
            );
            let qw = text.measure_width(&self.query, 13.0);
            let caret_x = (text_x + qw + 1.0).min(x + w - 12.0);
            if self.caret_visible {
                canvas.fill_rounded_rect(caret_x, caret_y, 1.5, 15.0, 0.75, theme.fg_main);
            }
        }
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
        let grid_mode = self.shell_config.apps_grid_view;
        let grid_labels = self.shell_config.apps_grid_labels;
        let matched = self.filtered_apps();
        let calc_res = eval_math_expr(&self.query);
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let search_h = 36.0f32;
        let search_gap = 10.0f32;
        let btn_w = 36.0f32;
        let btn_gap = 6.0f32;
        let extra_btns = if grid_mode { 2.0 } else { 1.0 };
        let search_w = w - 2.0 * pad_x - extra_btns * btn_w - extra_btns * btn_gap;
        let lbl_btn_x = pad_x + search_w + btn_gap;
        let btn_x = if grid_mode {
            lbl_btn_x + btn_w + btn_gap
        } else {
            pad_x + search_w + btn_gap
        };
        let row_h = 34.0f32;
        let row_gap = 2.0f32;
        let step = row_h + row_gap;
        let cols = 4usize;
        let col_gap = 6.0f32;
        let cell_h = if grid_labels { 78.0f32 } else { 62.0f32 };
        let grid_row_gap = 6.0f32;
        let grid_step = cell_h + grid_row_gap;
        let calc_h = if calc_res.is_some() { 40.0 + 8.0 } else { 0.0 };
        let files_hdr_h = if !self.file_hits.is_empty() { 26.0 } else { 0.0 };
        let total_rows = matched.len() + self.file_hits.len();

        let (content_h, view_h, apps_h, apps_files_gap) = if grid_mode {
            let app_rows = (matched.len() + cols - 1) / cols;
            let ah = if app_rows > 0 {
                (app_rows as f32) * grid_step - grid_row_gap
            } else {
                0.0
            };
            let fh = if !self.file_hits.is_empty() {
                files_hdr_h + (self.file_hits.len() as f32) * step - row_gap
            } else {
                0.0
            };
            let af_gap = if app_rows > 0 && !self.file_hits.is_empty() { 8.0 } else { 0.0 };
            let ch = if total_rows == 0 && calc_res.is_none() {
                40.0
            } else {
                (calc_h + ah + af_gap + fh).max(40.0)
            };
            let max_vis_rows = if grid_labels { 5.0 } else { 6.0 };
            let vh = ch.min(max_vis_rows * grid_step - grid_row_gap).max(40.0);
            (ch, vh, ah, af_gap)
        } else {
            let ch = if total_rows == 0 && calc_res.is_none() {
                40.0
            } else {
                let rows_h = if total_rows > 0 {
                    (total_rows as f32) * step - row_gap
                } else {
                    0.0
                };
                (calc_h + rows_h + files_hdr_h).max(40.0)
            };
            let vh = ch.min(12.0 * step - row_gap).max(40.0);
            (ch, vh, 0.0, 0.0)
        };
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

        let search_placeholder = if grid_mode && !grid_labels && self.query.is_empty() {
            let calc_off = usize::from(calc_res.is_some());
            if self.selected_idx >= calc_off {
                matched
                    .get(self.selected_idx - calc_off)
                    .map(|&ai| self.apps_cache[ai].name.clone())
                    .unwrap_or_else(|| "Apps, Calculate (=), Files…".to_string())
            } else {
                "Apps, Calculate (=), Files…".to_string()
            }
        } else {
            "Apps, Calculate (=), Files…".to_string()
        };

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);
        self.draw_search_box(&mut canvas, text, pad_x, pad_y, search_w, &search_placeholder, theme);

        if grid_mode {
            let lbl_hit_idx = self.hits.len();
            let lbl_hov = self.hover_hit == Some(lbl_hit_idx);
            canvas.fill_rounded_rect(
                lbl_btn_x,
                pad_y,
                btn_w,
                search_h,
                9.0,
                if grid_labels {
                    theme.active_bg
                } else if lbl_hov {
                    theme.hover_btn
                } else {
                    theme.popover
                },
            );
            if self.shell_config.inner_border {
                canvas.stroke_rounded_rect(lbl_btn_x, pad_y, btn_w, search_h, 9.0, 1.0, theme.border_strong);
            }
            canvas.draw_text_center(
                text,
                "Aa",
                lbl_btn_x + btn_w * 0.5,
                pad_y + search_h * 0.5,
                12.0,
                if grid_labels {
                    theme.fg_dark
                } else if lbl_hov {
                    theme.fg_main
                } else {
                    theme.fg_soft
                },
                None,
            );
            self.hits.push(MenuHit {
                x: lbl_btn_x,
                y: pad_y,
                w: btn_w,
                h: search_h,
                list_idx: None,
                action: MenuHitAction::ToggleAppsGridLabels,
            });
        }

        let toggle_hit_idx = self.hits.len();
        let toggle_hov = self.hover_hit == Some(toggle_hit_idx);
        canvas.fill_rounded_rect(
            btn_x,
            pad_y,
            btn_w,
            search_h,
            9.0,
            if toggle_hov { theme.hover_btn } else { theme.popover },
        );
        if self.shell_config.inner_border {
            canvas.stroke_rounded_rect(btn_x, pad_y, btn_w, search_h, 9.0, 1.0, theme.border_strong);
        }
        draw_icon(
            &mut canvas,
            if grid_mode { UiIcon::List } else { UiIcon::Apps },
            btn_x + btn_w * 0.5,
            pad_y + search_h * 0.5,
            14.5,
            if toggle_hov { theme.fg_main } else { theme.fg_soft },
        );
        self.hits.push(MenuHit {
            x: btn_x,
            y: pad_y,
            w: btn_w,
            h: search_h,
            list_idx: None,
            action: MenuHitAction::ToggleAppsGridView,
        });

        let app_ico_sz = (20.0 * crate::icons::app_icon_scale_factor()).round().clamp(14.0, 28.0);
        let icon_target_px = (app_ico_sz as u32 * scale.max(1) as u32).max(20);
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
                if self.shell_config.inner_border {
                    view.stroke_rounded_rect(pad_x, cur_y, item_w, ch, 8.0, 1.0, theme.border_focus);
                }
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
                view.draw_text_right(text, "Copy", pad_x + item_w - 10.0, cur_y + ch * 0.5, 11.0, theme.fg_muted);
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

        if grid_mode {
            let grid_start_y = cur_y;
            let cell_w = ((item_w - ((cols - 1) as f32) * col_gap) / (cols as f32)).floor();
            let grid_ico_sz = (36.0 * crate::icons::app_icon_scale_factor()).round().clamp(26.0, 44.0);
            let grid_icon_target_px = (grid_ico_sz as u32 * scale.max(1) as u32).max(36);

            for (mi, &app_idx) in matched.iter().enumerate() {
                let row = mi / cols;
                let col = mi % cols;
                let tx = pad_x + (col as f32) * (cell_w + col_gap);
                let ry = grid_start_y + (row as f32) * grid_step;
                let li = list_i;
                list_i += 1;
                if ry + cell_h <= 0.0 || ry >= view_h {
                    continue;
                }
                let vy0 = (view_top + ry).max(view_top);
                let vy1 = (view_top + ry + cell_h).min(view_top + view_h);
                let hit_idx = self.hits.len();
                let highlighted = self.selected_idx == li || self.hover_hit == Some(hit_idx);
                let txt_col = if highlighted { theme.fg_main } else { theme.fg_soft };

                if highlighted {
                    view.fill_rounded_rect(tx, ry, cell_w, cell_h, 10.0, theme.elevated);
                    if self.shell_config.inner_border {
                        view.stroke_rounded_rect(tx, ry, cell_w, cell_h, 10.0, 1.0, theme.border);
                    }
                }

                let name = self.apps_cache[app_idx].name.clone();
                let icon_name = self.apps_cache[app_idx].icon_name.clone();
                let desktop_id = self.apps_cache[app_idx].desktop_id.clone();
                let is_pinned = self
                    .shell_config
                    .is_pinned_on_monitor(&self.target_connector, &desktop_id);

                let ico_y = if grid_labels {
                    ry + 8.0 + (44.0 - grid_ico_sz) * 0.5
                } else {
                    ry + (cell_h - grid_ico_sz) * 0.5
                };
                let fallback_y = if grid_labels { ry + 30.0 } else { ry + cell_h * 0.5 };
                if let Some(cached) = self.icon_resolver.get_icon(&icon_name, grid_icon_target_px) {
                    view.blit_rgba(
                        tx + (cell_w - grid_ico_sz) * 0.5,
                        ico_y,
                        grid_ico_sz,
                        grid_ico_sz,
                        cached.width,
                        cached.height,
                        &cached.premul_rgba,
                        true,
                    );
                } else {
                    draw_icon(
                        &mut view,
                        UiIcon::AppFallback,
                        tx + cell_w * 0.5,
                        fallback_y,
                        24.0,
                        if highlighted { theme.fg_main } else { theme.fg_icon },
                    );
                }

                if grid_labels {
                    view.draw_text_center(
                        text,
                        &name,
                        tx + cell_w * 0.5,
                        ry + 63.0,
                        11.0,
                        txt_col,
                        Some(cell_w - 8.0),
                    );
                }
                if is_pinned {
                    draw_icon(
                        &mut view,
                        UiIcon::Pin,
                        tx + cell_w - 11.0,
                        ry + 11.0,
                        10.5,
                        theme.fg_muted,
                    );
                }
                self.hits.push(MenuHit {
                    x: tx,
                    y: vy0,
                    w: cell_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(li),
                    action: MenuHitAction::LaunchApp(app_idx),
                });
            }
            cur_y = grid_start_y + apps_h + apps_files_gap;
        } else {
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
                    .is_pinned_on_monitor(&self.target_connector, &desktop_id);

                if let Some(cached) = self.icon_resolver.get_icon(&icon_name, icon_target_px) {
                    view.blit_rgba(
                        pad_x + 18.0 - app_ico_sz * 0.5,
                        ry + (row_h - app_ico_sz) * 0.5,
                        app_ico_sz,
                        app_ico_sz,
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
                let right_resv = if is_pinned { 28.0 } else { 8.0 };
                view.draw_text_left(text, &name, pad_x + 36.0, ry + row_h * 0.5, 13.0, col, Some(item_w - 36.0 - right_resv));
                if is_pinned {
                    draw_icon(&mut view, UiIcon::Pin, pad_x + item_w - 14.0, ry + row_h * 0.5, 14.0, theme.fg_muted);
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
        }

        if !self.file_hits.is_empty() {
            if cur_y + 26.0 > 0.0 && cur_y < view_h {
                view.fill_rect(pad_x + 4.0, cur_y + 4.0, item_w - 8.0, 1.0, theme.sep);
                view.draw_text_left(text, "Files", pad_x + 8.0, cur_y + 16.0, 11.0, theme.fg_muted, None);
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
            view.draw_text_left(text, "No results", pad_x + 10.0, 18.0, 12.0, theme.fg_muted, None);
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, content_h, theme);
        Some(canvas)
    }

    fn active_layout_connector(&self) -> String {
        if !self.target_connector.is_empty() {
            return self.target_connector.clone();
        }
        let mons = get_all_monitors();
        mons.iter()
            .find(|m| m.active)
            .or_else(|| mons.first())
            .map(|m| m.name.clone())
            .unwrap_or_default()
    }

    fn render_layout(
        &mut self,
        w: f32,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
    ) -> Option<Canvas> {
        let pad_x = 12.0f32;
        let pad_y = 10.0f32;
        let inner_w = w - 2.0 * pad_x;
        let tab_h = 30.0f32;
        let tab_y = pad_y;
        let body_y = tab_y + tab_h + 10.0;

        let total_h = match self.layout_tab {
            LayoutTab::Layouts => {
                let row_h = 31.0f32;
                let row_gap = 2.0f32;
                let step = row_h + row_gap;
                let content_h = if self.layouts.is_empty() {
                    32.0
                } else {
                    (self.layouts.len() as f32) * step - row_gap
                };
                let view_h = content_h.min(11.0 * step - row_gap).max(32.0);
                self.scroll_view_top = body_y;
                self.scroll_view_h = view_h;
                self.max_scroll = (content_h - view_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
                (body_y + view_h + pad_y).ceil() as u32
            }
            LayoutTab::Workspaces => {
                self.scroll_view_top = 0.0;
                self.scroll_view_h = 0.0;
                self.max_scroll = 0.0;
                self.scroll_y = 0.0;
                let extra = if self.session_feedback.is_some() { 18.0 } else { 0.0 };
                (body_y + 454.0 + extra + pad_y).ceil() as u32
            }
        };
        self.card_height = total_h;

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        // Top tabs: Layout | Workspaces
        canvas.fill_rounded_rect(pad_x, tab_y, inner_w, tab_h, 9.0, theme.dialog);
        if self.shell_config.inner_border {
            canvas.stroke_rounded_rect(pad_x, tab_y, inner_w, tab_h, 9.0, 1.0, theme.border);
        }
        let seg_pad = 3.0f32;
        let seg_gap = 4.0f32;
        let seg_w = ((inner_w - 2.0 * seg_pad - seg_gap) * 0.5).floor();
        let seg_h = tab_h - 2.0 * seg_pad;
        for (ti, (tab_val, lbl)) in [
            (LayoutTab::Layouts, "Layout"),
            (LayoutTab::Workspaces, "Workspaces"),
        ]
        .iter()
        .enumerate()
        {
            let bx = pad_x + seg_pad + (ti as f32) * (seg_w + seg_gap);
            let by = tab_y + seg_pad;
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let act = self.layout_tab == *tab_val;
            if act {
                canvas.fill_rounded_rect(bx, by, seg_w, seg_h, 7.0, theme.active_bg);
            } else if hov {
                canvas.fill_rounded_rect(bx, by, seg_w, seg_h, 7.0, theme.hover_btn);
            }
            let fg = if act {
                theme.fg_dark
            } else if hov {
                theme.fg_main
            } else {
                theme.fg_soft
            };
            canvas.draw_text_center(text, lbl, bx + seg_w * 0.5, by + seg_h * 0.5, 11.5, fg, None);
            self.hits.push(MenuHit {
                x: bx,
                y: by,
                w: seg_w,
                h: seg_h,
                list_idx: None,
                action: MenuHitAction::SwitchLayoutTab(*tab_val),
            });
        }

        match self.layout_tab {
            LayoutTab::Layouts => {
                let row_h = 31.0f32;
                let row_gap = 2.0f32;
                let step = row_h + row_gap;
                let content_h = if self.layouts.is_empty() {
                    32.0
                } else {
                    (self.layouts.len() as f32) * step - row_gap
                };
                let view_h = self.scroll_view_h;
                let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };
                let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
                for (i, lay) in self.layouts.iter().enumerate() {
                    let ry = (i as f32) * step - self.scroll_y;
                    if ry + row_h <= 0.0 || ry >= view_h {
                        continue;
                    }
                    let hit_idx = self.hits.len();
                    let highlighted =
                        lay.active || self.selected_idx == i || self.hover_hit == Some(hit_idx);
                    if highlighted && self.hover_hit == Some(hit_idx) {
                        view.fill_rounded_rect(pad_x, ry, item_w, row_h, 7.0, theme.hover_btn);
                    }
                    let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
                    let sym_col = if highlighted { theme.fg_main } else { theme.fg_muted };
                    view.draw_text_center(
                        text,
                        &lay.symbol,
                        pad_x + 20.0,
                        ry + row_h * 0.5,
                        11.5,
                        sym_col,
                        None,
                    );
                    view.draw_text_left(
                        text,
                        &lay.label,
                        pad_x + 38.0,
                        ry + row_h * 0.5,
                        13.0,
                        fg,
                        Some(item_w - 60.0),
                    );
                    if lay.active {
                        view.draw_text_right(
                            text,
                            "●",
                            pad_x + item_w - 8.0,
                            ry + row_h * 0.5,
                            9.0,
                            theme.fg_main,
                        );
                    }
                    let vy0 = (body_y + ry).max(body_y);
                    let vy1 = (body_y + ry + row_h).min(body_y + view_h);
                    self.hits.push(MenuHit {
                        x: pad_x,
                        y: vy0,
                        w: item_w,
                        h: (vy1 - vy0).max(0.0),
                        list_idx: Some(i),
                        action: MenuHitAction::SelectLayout(lay.name.clone()),
                    });
                }
                canvas.blit_canvas(0.0, body_y, &view);
                self.draw_scrollbar(&mut canvas, w, body_y, view_h, content_h, theme);
            }
            LayoutTab::Workspaces => {
                let mon = self.active_layout_connector();
                let mut y = body_y;
                canvas.draw_text_left(
                    text,
                    &format!("Rename Workspace ({mon})"),
                    pad_x + 2.0,
                    y + 9.0,
                    12.0,
                    theme.fg_muted,
                    Some(inner_w - 4.0),
                );
                y += 24.0;

                // Tag selector 1..=9
                let tgap = 4.0f32;
                let tw = ((inner_w - 8.0 * tgap) / 9.0).floor();
                let th = 26.0f32;
                for tag in 1..=9 {
                    let tx = pad_x + ((tag - 1) as f32) * (tw + tgap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let sel = self.ws_edit_tag == tag;
                    let has_name = self.shell_config.workspace_name(&mon, tag).is_some();
                    if sel {
                        canvas.fill_rounded_rect(tx, y, tw, th, 7.0, theme.active_bg);
                    } else if hov {
                        canvas.fill_rounded_rect(tx, y, tw, th, 7.0, theme.hover_btn);
                    } else {
                        canvas.fill_rounded_rect(tx, y, tw, th, 7.0, theme.dialog);
                    }
                    let fg = if sel {
                        theme.fg_dark
                    } else if hov {
                        theme.fg_main
                    } else {
                        theme.fg_soft
                    };
                    canvas.draw_text_center(
                        text,
                        &tag.to_string(),
                        tx + tw * 0.5,
                        y + th * 0.5 - if has_name { 1.5 } else { 0.0 },
                        11.5,
                        fg,
                        None,
                    );
                    if has_name {
                        let dot_col = if sel { theme.fg_dark } else { theme.active_bg };
                        canvas.fill_rounded_rect(tx + tw * 0.5 - 2.0, y + th - 4.5, 4.0, 2.0, 1.0, dot_col);
                    }
                    self.hits.push(MenuHit {
                        x: tx,
                        y,
                        w: tw,
                        h: th,
                        list_idx: None,
                        action: MenuHitAction::SelectWsEditTag(tag),
                    });
                }
                y += th + 8.0;

                // Input box with crisp visible caret
                let inp_h = 30.0f32;
                canvas.fill_rounded_rect(pad_x, y, inner_w, inp_h, 8.0, theme.dialog);
                canvas.stroke_rounded_rect(pad_x, y, inner_w, inp_h, 8.0, 1.0, theme.border);
                let inp_tx = pad_x + 10.0;
                let caret_y = y + (inp_h - 15.0) * 0.5;
                if self.ws_name_input.is_empty() {
                    if self.caret_visible {
                        canvas.fill_rounded_rect(inp_tx, caret_y, 1.5, 15.0, 0.75, theme.fg_main);
                    }
                    canvas.draw_text_left(
                        text,
                        "Type name + Enter...",
                        inp_tx + 5.0,
                        y + inp_h * 0.5,
                        12.0,
                        theme.fg_muted,
                        Some(inner_w - 25.0),
                    );
                } else {
                    canvas.draw_text_left(
                        text,
                        &self.ws_name_input,
                        inp_tx,
                        y + inp_h * 0.5,
                        12.5,
                        theme.fg_main,
                        Some(inner_w - 24.0),
                    );
                    let nw = text.measure_width(&self.ws_name_input, 12.5);
                    let caret_x = (inp_tx + nw + 1.0).min(pad_x + inner_w - 10.0);
                    if self.caret_visible {
                        canvas.fill_rounded_rect(caret_x, caret_y, 1.5, 15.0, 0.75, theme.fg_main);
                    }
                }
                y += inp_h + 6.0;

                // Save / Clear buttons
                let bgap = 6.0f32;
                let bw = ((inner_w - bgap) * 0.5).floor();
                let bh = 28.0f32;
                for (bi, (lbl, act)) in [
                    ("Save", MenuHitAction::SaveWsName),
                    ("Clear", MenuHitAction::ClearWsName),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = pad_x + (bi as f32) * (bw + bgap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    canvas.fill_rounded_rect(
                        bx,
                        y,
                        bw,
                        bh,
                        7.0,
                        if hov { theme.hover_btn } else { theme.dialog },
                    );
                    canvas.draw_text_center(
                        text,
                        lbl,
                        bx + bw * 0.5,
                        y + bh * 0.5,
                        12.0,
                        if hov { theme.fg_main } else { theme.fg_soft },
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: bx,
                        y,
                        w: bw,
                        h: bh,
                        list_idx: None,
                        action: act,
                    });
                }
                y += bh + 6.0;

                // Show workspace names toggle (Yes / No)
                let row_h = 30.0f32;
                let pill_w = 42.0f32;
                let pill_h = 18.0f32;
                let nam_hidx = self.hits.len();
                let nam_hov = self.hover_hit == Some(nam_hidx);
                let show_names = self.shell_config.workspace_show_names;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if nam_hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Show names",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if nam_hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let mapx = pad_x + inner_w - pill_w - 8.0;
                let mapy = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    mapx,
                    mapy,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if show_names { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if show_names { "Yes" } else { "No" },
                    mapx + pill_w * 0.5,
                    mapy + pill_h * 0.5,
                    10.5,
                    if show_names { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWorkspaceShowNames,
                });
                y += row_h + 4.0;

                // Show workspace numbers toggle (Yes / No)
                let num_hidx = self.hits.len();
                let num_hov = self.hover_hit == Some(num_hidx);
                let show_nums = self.shell_config.workspace_show_numbers;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if num_hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Show numbers",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if num_hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let npx = pad_x + inner_w - pill_w - 8.0;
                let npy = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    npx,
                    npy,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if show_nums { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if show_nums { "Yes" } else { "No" },
                    npx + pill_w * 0.5,
                    npy + pill_h * 0.5,
                    10.5,
                    if show_nums { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWorkspaceShowNumbers,
                });
                y += row_h + 4.0;

                // Show workspace app icons toggle (Yes / No)
                let ico_hidx = self.hits.len();
                let ico_hov = self.hover_hit == Some(ico_hidx);
                let show_icons = self.shell_config.workspace_show_icons;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if ico_hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Show app icons",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if ico_hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let ipx = pad_x + inner_w - pill_w - 8.0;
                let ipy = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    ipx,
                    ipy,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if show_icons { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if show_icons { "Yes" } else { "No" },
                    ipx + pill_w * 0.5,
                    ipy + pill_h * 0.5,
                    10.5,
                    if show_icons { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWorkspaceShowIcons,
                });
                y += row_h + 4.0;

                // Show layout switcher toggle (Yes / No)
                let lay_hidx = self.hits.len();
                let lay_hov = self.hover_hit == Some(lay_hidx);
                let show_lay = self.shell_config.workspace_show_layout;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if lay_hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Show layout icon",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if lay_hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let lpx = pad_x + inner_w - pill_w - 8.0;
                let lpy = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    lpx,
                    lpy,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if show_lay { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if show_lay { "Yes" } else { "No" },
                    lpx + pill_w * 0.5,
                    lpy + pill_h * 0.5,
                    10.5,
                    if show_lay { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWorkspaceShowLayout,
                });
                y += row_h + 4.0;

                // Show workspace dividers toggle (Yes / No)
                let div_hidx = self.hits.len();
                let div_hov = self.hover_hit == Some(div_hidx);
                let show_divs = self.shell_config.workspace_show_dividers;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if div_hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Show dividers",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if div_hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let dpx = pad_x + inner_w - pill_w - 8.0;
                let dpy = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    dpx,
                    dpy,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if show_divs { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if show_divs { "Yes" } else { "No" },
                    dpx + pill_w * 0.5,
                    dpy + pill_h * 0.5,
                    10.5,
                    if show_divs { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWorkspaceShowDividers,
                });
                y += row_h + 10.0;

                // Divider + Session section
                canvas.fill_rect(pad_x + 2.0, y, inner_w - 4.0, 1.0, theme.sep);
                y += 8.0;
                canvas.draw_text_left(
                    text,
                    "Session & Layout (Reboot-persistent)",
                    pad_x + 2.0,
                    y + 9.0,
                    12.0,
                    theme.fg_muted,
                    Some(inner_w - 4.0),
                );
                y += 22.0;

                let summary = self
                    .saved_session_summary
                    .as_deref()
                    .unwrap_or("No saved setup yet");
                canvas.draw_text_left(
                    text,
                    summary,
                    pad_x + 2.0,
                    y + 8.0,
                    11.5,
                    theme.fg_soft,
                    Some(inner_w - 4.0),
                );
                y += 18.0;
                if let Some(ref fb) = self.session_feedback {
                    canvas.draw_text_left(
                        text,
                        fb,
                        pad_x + 2.0,
                        y + 8.0,
                        11.5,
                        theme.active_bg,
                        Some(inner_w - 4.0),
                    );
                    y += 18.0;
                }

                // Action rows
                for (ico, lbl, act) in [
                    (UiIcon::Refresh, "Save current setup", MenuHitAction::SaveSession),
                    (UiIcon::Desktop, "Restore setup", MenuHitAction::RestoreSession),
                ] {
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    canvas.fill_rounded_rect(
                        pad_x,
                        y,
                        inner_w,
                        row_h,
                        8.0,
                        if hov { theme.hover_btn } else { theme.dialog },
                    );
                    let fg = if hov { theme.fg_main } else { theme.fg_soft };
                    draw_icon(&mut canvas, ico, pad_x + 16.0, y + row_h * 0.5, 13.0, fg);
                    canvas.draw_text_left(
                        text,
                        lbl,
                        pad_x + 32.0,
                        y + row_h * 0.5,
                        12.5,
                        fg,
                        Some(inner_w - 40.0),
                    );
                    self.hits.push(MenuHit {
                        x: pad_x,
                        y,
                        w: inner_w,
                        h: row_h,
                        list_idx: None,
                        action: act,
                    });
                    y += row_h + 4.0;
                }

                // Auto-restore on boot toggle
                let hidx = self.hits.len();
                let hov = self.hover_hit == Some(hidx);
                let on = self.shell_config.auto_restore_session;
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    inner_w,
                    row_h,
                    8.0,
                    if hov { theme.hover_btn } else { theme.dialog },
                );
                canvas.draw_text_left(
                    text,
                    "Restore on boot",
                    pad_x + 10.0,
                    y + row_h * 0.5,
                    12.0,
                    if hov { theme.fg_main } else { theme.fg_soft },
                    Some(inner_w - 64.0),
                );
                let pill_w = 38.0f32;
                let pill_h = 18.0f32;
                let px = pad_x + inner_w - pill_w - 8.0;
                let py = y + (row_h - pill_h) * 0.5;
                canvas.fill_rounded_rect(
                    px,
                    py,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if on { theme.active_bg } else { theme.elevated },
                );
                canvas.draw_text_center(
                    text,
                    if on { "On" } else { "Off" },
                    px + pill_w * 0.5,
                    py + pill_h * 0.5,
                    10.5,
                    if on { theme.fg_dark } else { theme.fg_muted },
                    None,
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y,
                    w: inner_w,
                    h: row_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleAutoRestoreSession,
                });
            }
        }
        Some(canvas)
    }

    fn render_simple_rows(
        &mut self,
        w: f32,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
        header: &str,
        hint: Option<&str>,
        rows: Vec<ContextRow>,
    ) -> Option<Canvas> {
        let pad_x = 10.0f32;
        let pad_y = 12.0f32;
        let hdr_h = if header.is_empty() { 0.0f32 } else { 24.0f32 };
        let row_h = 32.0f32;
        let row_gap = 2.0f32;
        let sep_h = 9.0f32;
        let mut body_h = 0.0f32;
        let mut item_count = 0usize;
        for (idx, r) in rows.iter().enumerate() {
            match r {
                ContextRow::Separator => body_h += sep_h,
                ContextRow::Item { .. } => {
                    item_count += 1;
                    body_h += row_h;
                    if idx + 1 < rows.len() && !matches!(rows[idx + 1], ContextRow::Separator) {
                        body_h += row_gap;
                    }
                }
            }
        }
        let hint_h = if hint.is_some() { 24.0f32 } else { 0.0f32 };
        let total_h = (pad_y + hdr_h + body_h + hint_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.max_scroll = 0.0;
        if item_count > 0 {
            self.selected_idx = self.selected_idx.min(item_count - 1);
        } else {
            self.selected_idx = 0;
        }

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);
        if !header.is_empty() {
            canvas.draw_text_left(text, header, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);
        }

        let item_w = w - 2.0 * pad_x;
        let mut y = pad_y + hdr_h;
        let mut list_i = 0usize;
        let mut iter = rows.into_iter().peekable();
        while let Some(r) = iter.next() {
            match r {
                ContextRow::Separator => {
                    let sy = y + (sep_h - 1.0) * 0.5;
                    canvas.fill_rect(pad_x + 6.0, sy, item_w - 12.0, 1.0, theme.sep);
                    y += sep_h;
                }
                ContextRow::Item { icon, label, active, danger, action } => {
                    let hit_idx = self.hits.len();
                    let hovered = self.hover_hit == Some(hit_idx);
                    let highlighted = active || self.selected_idx == list_i || hovered;
                    if highlighted {
                        let bg = if danger && hovered {
                            theme.alert_bg
                        } else if hovered || self.selected_idx == list_i {
                            theme.elevated
                        } else {
                            theme.popover
                        };
                        canvas.fill_rounded_rect(pad_x, y, item_w, row_h, 8.0, bg);
                        if self.shell_config.inner_border {
                            canvas.stroke_rounded_rect(
                                pad_x,
                                y,
                                item_w,
                                row_h,
                                8.0,
                                1.0,
                                if active { theme.border_focus } else { theme.border },
                            );
                        }
                    }
                    let col = if danger && hovered {
                        theme.alert_fg
                    } else if highlighted {
                        theme.fg_main
                    } else {
                        theme.fg_soft
                    };
                    let ico_col = if danger && hovered {
                        theme.alert_fg
                    } else if active {
                        theme.active_bg
                    } else if highlighted {
                        theme.fg_main
                    } else {
                        theme.fg_icon
                    };
                    draw_icon(&mut canvas, icon, pad_x + 17.0, y + row_h * 0.5, 14.0, ico_col);
                    canvas.draw_text_left(
                        text,
                        &label,
                        pad_x + 36.0,
                        y + row_h * 0.5,
                        13.0,
                        col,
                        Some(item_w - 56.0),
                    );
                    if active {
                        canvas.draw_text_right(text, "●", pad_x + item_w - 10.0, y + row_h * 0.5, 9.0, theme.active_bg);
                    }
                    self.hits.push(MenuHit {
                        x: pad_x,
                        y,
                        w: item_w,
                        h: row_h,
                        list_idx: Some(list_i),
                        action,
                    });
                    list_i += 1;
                    y += row_h;
                    if matches!(iter.peek(), Some(ContextRow::Item { .. })) {
                        y += row_gap;
                    }
                }
            }
        }
        if let Some(msg) = hint {
            canvas.draw_text_left(
                text,
                msg,
                pad_x + 8.0,
                (total_h as f32) - pad_y - 10.0,
                11.0,
                theme.fg_muted,
                Some(item_w - 16.0),
            );
        }
        Some(canvas)
    }

    fn render_power(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        use ContextRow::{Item, Separator};
        let rows = vec![
            Item { icon: UiIcon::Moon, label: "Suspend".into(), active: false, danger: false, action: MenuHitAction::PowerAction(PowerOp::Suspend) },
            Item { icon: UiIcon::LogOut, label: "Log Out (Mango)".into(), active: false, danger: false, action: MenuHitAction::PowerAction(PowerOp::QuitMango) },
            Separator,
            Item { icon: UiIcon::Refresh, label: "Restart".into(), active: false, danger: false, action: MenuHitAction::PowerAction(PowerOp::Reboot) },
            Item { icon: UiIcon::Power, label: "Shut Down".into(), active: false, danger: true, action: MenuHitAction::PowerAction(PowerOp::Poweroff) },
        ];
        self.render_simple_rows(w, scale, theme, text, "Session & Power", None, rows)
    }

    fn render_dock_context(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        use ContextRow::{Item, Separator};
        let mut rows: Vec<ContextRow> = Vec::new();
        if let Some(ref item) = self.dock_target {
            if let Some(ref did) = item.desktop_id {
                let pin_lbl = if self.target_connector.is_empty() {
                    if item.is_pinned {
                        "Unpin from bar".to_string()
                    } else {
                        "Pin to bar".to_string()
                    }
                } else if item.is_pinned {
                    format!("Unpin from {}", self.target_connector)
                } else {
                    format!("Pin to {}", self.target_connector)
                };
                rows.push(Item { icon: UiIcon::Pin, label: pin_lbl, active: item.is_pinned, danger: false, action: MenuHitAction::TogglePinApp(did.clone()) });
                rows.push(Item { icon: UiIcon::Apps, label: "New Window".into(), active: false, danger: false, action: MenuHitAction::LaunchDesktopId(did.clone()) });
            }
            if let Some(cid) = item.client_id {
                if !rows.is_empty() {
                    rows.push(Separator);
                }
                match item.state {
                    crate::bar::DockState::Minimized => {
                        rows.push(Item { icon: UiIcon::Refresh, label: "Restore".into(), active: false, danger: false, action: MenuHitAction::RestoreMinimized(cid) });
                    }
                    crate::bar::DockState::Running => {
                        rows.push(Item { icon: UiIcon::Minimized, label: "Focus Window".into(), active: false, danger: false, action: MenuHitAction::FocusClient(cid, item.tag) });
                        rows.push(Item { icon: UiIcon::Minimized, label: "Minimize".into(), active: false, danger: false, action: MenuHitAction::MinimizeClient(cid) });
                    }
                    crate::bar::DockState::Focused => {
                        rows.push(Item { icon: UiIcon::Minimized, label: "Minimize".into(), active: false, danger: false, action: MenuHitAction::MinimizeClient(cid) });
                    }
                    crate::bar::DockState::Pinned => {}
                }
                rows.push(Item { icon: UiIcon::Close, label: "Close".into(), active: false, danger: true, action: MenuHitAction::CloseClient(cid) });
            }
        }
        if !rows.is_empty() {
            rows.push(Separator);
        }
        let iso = self.shell_config.dock_workspace_isolated;
        let iso_lbl = if iso {
            "Filter: Current Workspace".into()
        } else {
            "Filter: All Monitors".into()
        };
        rows.push(Item { icon: UiIcon::Filter, label: iso_lbl, active: iso, danger: false, action: MenuHitAction::ToggleDockWorkspaceIsolation });
        self.render_simple_rows(w, scale, theme, text, "", None, rows)
    }

    fn render_desktop_context(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        use ContextRow::{Item, Separator};
        let mut rows: Vec<ContextRow> = Vec::new();
        let can_paste = crate::desktop::has_clipboard_files();
        if let Some(ref p) = self.desktop_target_path {
            if p == Path::new("trash:///") {
                rows.push(Item { icon: UiIcon::File, label: "Open Trash".into(), active: false, danger: false, action: MenuHitAction::DesktopOpen });
                rows.push(Item { icon: UiIcon::Trash, label: "Empty Trash".into(), active: false, danger: true, action: MenuHitAction::DesktopEmptyTrash });
            } else if p == &crate::system::home_dir() {
                rows.push(Item { icon: UiIcon::Folder, label: "Open".into(), active: false, danger: false, action: MenuHitAction::DesktopOpen });
                if can_paste {
                    rows.push(Item { icon: UiIcon::File, label: "Paste".into(), active: false, danger: false, action: MenuHitAction::DesktopPaste });
                }
            } else {
                rows.push(Item { icon: UiIcon::File, label: "Open".into(), active: false, danger: false, action: MenuHitAction::DesktopOpen });
                rows.push(Item { icon: UiIcon::File, label: "Copy".into(), active: false, danger: false, action: MenuHitAction::DesktopCopy });
                rows.push(Item { icon: UiIcon::Filter, label: "Cut".into(), active: false, danger: false, action: MenuHitAction::DesktopCut });
                if p.is_dir() && can_paste {
                    rows.push(Item { icon: UiIcon::Folder, label: "Paste".into(), active: false, danger: false, action: MenuHitAction::DesktopPaste });
                }
                rows.push(Item { icon: UiIcon::Trash, label: "Move to Trash".into(), active: false, danger: true, action: MenuHitAction::DesktopTrash });
            }
        } else if can_paste {
            rows.push(Item { icon: UiIcon::File, label: "Paste".into(), active: false, danger: false, action: MenuHitAction::DesktopPaste });
        }
        if !rows.is_empty() {
            rows.push(Separator);
        }
        rows.push(Item { icon: UiIcon::Folder, label: "New Folder".into(), active: false, danger: false, action: MenuHitAction::DesktopNewFolder });
        rows.push(Item { icon: UiIcon::Terminal, label: "Open Terminal".into(), active: false, danger: false, action: MenuHitAction::DesktopOpenTerminal });
        rows.push(Separator);
        rows.push(Item { icon: UiIcon::Filter, label: "Sort by Name".into(), active: false, danger: false, action: MenuHitAction::DesktopSortName });
        rows.push(Item { icon: UiIcon::Refresh, label: "Refresh".into(), active: false, danger: false, action: MenuHitAction::DesktopRefresh });
        self.render_simple_rows(w, scale, theme, text, "", None, rows)
    }

    fn render_display(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 12.0f32;
        let pad_y = 12.0f32;
        let item_w = w - 2.0 * pad_x;
        let sl_x = pad_x + 6.0;
        let sl_w = item_w - 12.0;
        let sl_h = 22.0f32;

        if self.monitors_list.is_empty() {
            self.monitors_list = get_all_monitors();
        }
        if self.selected_display_mon.is_empty()
            || !self.monitors_list.iter().any(|m| m.name == self.selected_display_mon)
        {
            self.selected_display_mon = self
                .monitors_list
                .iter()
                .find(|m| m.active)
                .or_else(|| self.monitors_list.first())
                .map(|m| m.name.clone())
                .unwrap_or_default();
            self.display_modes = if self.selected_display_mon.is_empty() {
                Vec::new()
            } else {
                list_drm_modes(&self.selected_display_mon)
            };
        }
        let multi = self.monitors_list.len() > 1;
        let modes_count = self.display_modes.len().min(4);
        let bri_h = if self.hw_caps.has_brightness { 44.0 } else { 28.0 };
        let mon_sel_h = if multi { 34.0 } else { 0.0 };
        let mon_info_h = if !self.selected_display_mon.is_empty() { 26.0 } else { 0.0 };
        let mon_scale_h = if !self.selected_display_mon.is_empty() { 34.0 } else { 0.0 };
        let mon_res_h = if modes_count > 0 { 46.0 } else { 0.0 };
        let disp_block_h = if self.selected_display_mon.is_empty() {
            0.0
        } else {
            19.0 + 20.0 + mon_sel_h + mon_info_h + mon_scale_h + mon_res_h
        };
        let total_h = (pad_y + bri_h + 7.0 + 9.0 + 144.0 + disp_block_h + pad_y).ceil() as u32;
        self.card_height = total_h;
        self.max_scroll = 0.0;

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        if self.hw_caps.has_brightness {
            let bri_pct = self.brightness_pct.clamp(10, 100);
            let bri_ico = if bri_pct <= 35 {
                UiIcon::BrightnessLow
            } else if bri_pct <= 70 {
                UiIcon::BrightnessMid
            } else {
                UiIcon::Brightness
            };
            draw_icon(&mut canvas, bri_ico, pad_x + 12.0, pad_y + 10.0, 13.5, theme.fg_main);
            canvas.draw_text_left(text, "Brightness", pad_x + 26.0, pad_y + 10.0, 11.5, theme.fg_soft, None);
            canvas.draw_text_right(text, &format!("{bri_pct}%"), w - pad_x - 4.0, pad_y + 10.0, 11.5, theme.fg_main);

            let bsl_y = pad_y + 22.0;
            let bsl_cy = bsl_y + sl_h * 0.5;
            canvas.fill_rounded_rect(sl_x, bsl_cy - 2.5, sl_w, 5.0, 2.5, theme.trough);
            let b_frac = ((bri_pct - 10) as f32 / 90.0).clamp(0.0, 1.0);
            let b_fill = (sl_w * b_frac).max(5.0);
            canvas.fill_rounded_rect(sl_x, bsl_cy - 2.5, b_fill, 5.0, 2.5, theme.scale_highlight);
            canvas.fill_circle(sl_x + sl_w * b_frac, bsl_cy, 6.5, theme.fg_main);
            self.brightness_slider = Some(SliderRect {
                x: sl_x - 6.0,
                y: bsl_y,
                w: sl_w + 12.0,
                h: sl_h,
            });
        } else {
            self.brightness_slider = None;
            canvas.fill_rounded_rect(pad_x, pad_y, item_w, 28.0, 7.0, theme.popover);
            draw_icon(&mut canvas, UiIcon::BrightnessMid, pad_x + 14.0, pad_y + 14.0, 13.0, theme.fg_muted);
            canvas.draw_text_left(
                text,
                "Brightness unavailable (ddcutil / backlight)",
                pad_x + 28.0,
                pad_y + 14.0,
                11.0,
                theme.fg_muted,
                Some(item_w - 36.0),
            );
        }

        let sep_y = pad_y + bri_h + 7.0;
        canvas.fill_rect(pad_x + 4.0, sep_y, item_w - 8.0, 1.0, theme.sep);

        let nl_hdr_y = sep_y + 9.0;
        canvas.draw_text_left(text, "Night Light", pad_x + 4.0, nl_hdr_y + 8.0, 11.0, theme.fg_muted, None);

        let enabled = self.shell_config.night_light_enabled;
        let tog_y = nl_hdr_y + 22.0;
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
        if enabled && self.shell_config.inner_border {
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
        canvas.draw_text_left(text, "Night Light", pad_x + 36.0, tog_y + tog_h * 0.5, 13.0, theme.fg_main, None);
        canvas.draw_text_right(
            text,
            if enabled { "On" } else { "Off" },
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

        let temp_y = tog_y + tog_h + 10.0;
        let temp_k = self.shell_config.night_light_temp.clamp(3000, 6500);
        canvas.draw_text_left(text, "Color Temperature", pad_x + 4.0, temp_y + 8.0, 11.5, theme.fg_soft, None);
        canvas.draw_text_right(text, &format!("{temp_k} K"), w - pad_x - 4.0, temp_y + 8.0, 11.5, theme.fg_main);

        let sl_y = temp_y + 20.0;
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

        let chip_y = sl_y + sl_h + 8.0;
        let chip_gap = 6.0f32;
        let chip_w = ((item_w - 2.0 * chip_gap) / 3.0).floor();
        let chip_h = 28.0f32;
        for (i, (k_val, lbl)) in [(3500u32, "3500K Warm"), (4500, "4500K Dusk"), (5500, "5500K Mild")]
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

        if let Some(mon) = self
            .monitors_list
            .iter()
            .find(|m| m.name == self.selected_display_mon)
            .cloned()
        {
            let sep2_y = chip_y + chip_h + 10.0;
            canvas.fill_rect(pad_x + 4.0, sep2_y, item_w - 8.0, 1.0, theme.sep);
            let mut my = sep2_y + 9.0;
            canvas.draw_text_left(text, "Displays", pad_x + 4.0, my + 8.0, 11.0, theme.fg_muted, None);
            my += 20.0;

            let primary_cfg = preferred_primary_monitor_from_config();
            if multi {
                let m_cnt = self.monitors_list.len().min(4);
                let m_gap = 6.0f32;
                let m_w = ((item_w - ((m_cnt - 1) as f32) * m_gap) / (m_cnt as f32)).floor();
                for (mi, m_item) in self.monitors_list.iter().take(4).enumerate() {
                    let bx = pad_x + (mi as f32) * (m_w + m_gap);
                    let hidx = self.hits.len();
                    let mhov = self.hover_hit == Some(hidx);
                    let mact = m_item.name == mon.name;
                    let is_p = primary_cfg.as_deref() == Some(m_item.name.as_str());
                    let lbl = if is_p {
                        format!("{} ★", m_item.name)
                    } else {
                        m_item.name.clone()
                    };
                    canvas.fill_rounded_rect(
                        bx,
                        my,
                        m_w,
                        26.0,
                        7.0,
                        if mact { theme.active_bg } else if mhov { theme.hover_btn } else { theme.popover },
                    );
                    canvas.draw_text_center(
                        text,
                        &lbl,
                        bx + m_w * 0.5,
                        my + 13.0,
                        11.0,
                        if mact { theme.fg_dark } else { theme.fg_soft },
                        Some(m_w - 8.0),
                    );
                    self.hits.push(MenuHit {
                        x: bx,
                        y: my,
                        w: m_w,
                        h: 26.0,
                        list_idx: None,
                        action: MenuHitAction::SelectDisplayMonitor(m_item.name.clone()),
                    });
                }
                my += 34.0;
            }

            let rule_info = read_monitor_rule_from_conf(&mon.name);
            let cur_scale = rule_info.map(|r| r.2).unwrap_or_else(|| mon.scale.max(1.0));
            let (cur_w, cur_h) = match rule_info {
                Some((rw, rh, _, _)) if rw > 0 && rh > 0 => (rw, rh),
                _ => self
                    .display_modes
                    .first()
                    .copied()
                    .unwrap_or_else(|| {
                        (
                            ((mon.width as f32) * cur_scale).round() as i32,
                            ((mon.height as f32) * cur_scale).round() as i32,
                        )
                    }),
            };
            let cur_is_primary = rule_info.map(|r| r.3).unwrap_or(false)
                || primary_cfg.as_deref() == Some(mon.name.as_str());
            let scale_lbl = if ((cur_scale * 100.0).round() as i32) % 100 == 0 {
                format!("{}x", (cur_scale.round() as i32))
            } else {
                format!("{cur_scale:.2}x").trim_end_matches('0').to_string()
            };
            let info_txt = format!("{} · {cur_w}×{cur_h} · {scale_lbl}", mon.name);
            canvas.draw_text_left(text, &info_txt, pad_x + 4.0, my + 10.0, 11.5, theme.fg_soft, Some(item_w - 86.0));
            if multi && !cur_is_primary {
                let pw = 76.0f32;
                let px = pad_x + item_w - pw;
                let ph_idx = self.hits.len();
                let phov = self.hover_hit == Some(ph_idx);
                canvas.fill_rounded_rect(
                    px,
                    my,
                    pw,
                    22.0,
                    6.0,
                    if phov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_center(
                    text,
                    "Set Primary",
                    px + pw * 0.5,
                    my + 11.0,
                    10.5,
                    if phov { theme.fg_main } else { theme.fg_soft },
                    None,
                );
                self.hits.push(MenuHit {
                    x: px,
                    y: my,
                    w: pw,
                    h: 22.0,
                    list_idx: None,
                    action: MenuHitAction::SetDisplayPrimary(mon.name.clone()),
                });
            } else if cur_is_primary {
                canvas.draw_text_right(text, "Primary", pad_x + item_w - 4.0, my + 10.0, 10.5, theme.fg_muted);
            }
            my += 26.0;

            canvas.draw_text_left(text, "Scale", pad_x + 4.0, my + 13.0, 11.5, theme.fg_soft, None);
            let sx_start = pad_x + 48.0;
            let s_gap = 6.0f32;
            let s_w = ((pad_x + item_w - sx_start - 3.0 * s_gap) / 4.0).floor();
            let cur_pct = (cur_scale * 100.0).round() as i32;
            for (si, (pct, slbl)) in [(100u16, "1x"), (125, "1.25x"), (150, "1.5x"), (200, "2x")]
                .into_iter()
                .enumerate()
            {
                let bx = sx_start + (si as f32) * (s_w + s_gap);
                let hidx = self.hits.len();
                let shov = self.hover_hit == Some(hidx);
                let sact = (cur_pct - (pct as i32)).abs() <= 3;
                canvas.fill_rounded_rect(
                    bx,
                    my,
                    s_w,
                    26.0,
                    7.0,
                    if sact { theme.active_bg } else if shov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_center(
                    text,
                    slbl,
                    bx + s_w * 0.5,
                    my + 13.0,
                    11.0,
                    if sact { theme.fg_dark } else { theme.fg_soft },
                    None,
                );
                self.hits.push(MenuHit {
                    x: bx,
                    y: my,
                    w: s_w,
                    h: 26.0,
                    list_idx: None,
                    action: MenuHitAction::ApplyDisplayScale(mon.name.clone(), pct),
                });
            }
            my += 34.0;

            if modes_count > 0 {
                canvas.draw_text_left(text, "Resolution", pad_x + 4.0, my + 8.0, 11.5, theme.fg_soft, None);
                my += 18.0;
                let r_gap = 5.0f32;
                let r_w = ((item_w - ((modes_count - 1) as f32) * r_gap) / (modes_count as f32)).floor();
                for (ri, &(mw, mh)) in self.display_modes.iter().take(4).enumerate() {
                    let bx = pad_x + (ri as f32) * (r_w + r_gap);
                    let hidx = self.hits.len();
                    let rhov = self.hover_hit == Some(hidx);
                    let ract = mw == cur_w && mh == cur_h;
                    let rlbl = format!("{mw}×{mh}");
                    canvas.fill_rounded_rect(
                        bx,
                        my,
                        r_w,
                        26.0,
                        7.0,
                        if ract { theme.active_bg } else if rhov { theme.hover_btn } else { theme.popover },
                    );
                    canvas.draw_text_center(
                        text,
                        &rlbl,
                        bx + r_w * 0.5,
                        my + 13.0,
                        10.5,
                        if ract { theme.fg_dark } else { theme.fg_soft },
                        Some(r_w - 6.0),
                    );
                    self.hits.push(MenuHit {
                        x: bx,
                        y: my,
                        w: r_w,
                        h: 26.0,
                        list_idx: None,
                        action: MenuHitAction::ApplyDisplayResolution(mon.name.clone(), mw, mh),
                    });
                }
            }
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
        let ev_block_h = 11.0 + ev_hdr_h + ev_body_h + 6.0;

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
        let view_top = pad_y + nav_h + 6.0 + wd_h + grid_h + ev_block_h + media_block_h + 6.0 + notif_hdr_h;
        let total_h = (view_top + notif_view_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = notif_view_h;
        self.max_scroll = (notif_content_h - notif_view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        let month_name = match self.cal_month {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            _ => "December",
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
        for (i, wd) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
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
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(cx - 13.0, cy - 10.0, 26.0, 20.0, 7.0, 1.0, theme.border_focus);
                }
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
            format!("Events · Today ({:02}/{:02})", today.month(), today.day())
        } else {
            format!(
                "Events · {:02}/{:02}/{}",
                self.cal_selected_date.month(),
                self.cal_selected_date.day(),
                self.cal_selected_date.year()
            )
        };
        canvas.draw_text_left(text, &date_hdr, pad_x + 2.0, cur_y + 12.0, 12.0, theme.fg_muted, None);
        if has_ics {
            let mut bx = w - pad_x;
            for (lbl, act, ic_opt, is_clr) in [
                ("", MenuHitAction::CalClearUrls, Some(UiIcon::Close), true),
                ("", MenuHitAction::CalRefresh, Some(UiIcon::Refresh), false),
                ("+", MenuHitAction::CalPasteUrl, None, false),
            ] {
                let is_confirm = is_clr && self.cal_clear_confirm;
                let bw = if is_confirm { 68.0f32 } else { 22.0f32 };
                bx -= bw;
                let hidx = self.hits.len();
                let hov = self.hover_hit == Some(hidx);
                let bg = if is_confirm {
                    theme.alert_bg
                } else if hov {
                    theme.elevated
                } else {
                    theme.popover
                };
                canvas.fill_rounded_rect(bx, cur_y + 1.0, bw, 22.0, 6.0, bg);
                if is_confirm {
                    canvas.draw_text_center(text, "Remove?", bx + bw * 0.5, cur_y + 12.0, 11.0, theme.alert_fg, None);
                } else if let Some(ico) = ic_opt {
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
                "Google Calendar (.ics)",
                pad_x + 10.0,
                cur_y + 17.0,
                12.0,
                theme.fg_soft,
                Some(grid_w - 145.0),
            );
            canvas.draw_text_right(
                text,
                "From clipboard",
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
                "Loading Google Calendar…"
            } else {
                "No events on this day"
            };
            canvas.draw_text_center(text, empty_txt, w * 0.5, cur_y + 14.0, 12.0, theme.fg_muted, None);
            cur_y += 28.0;
        } else {
            for (ei, ev) in day_events.iter().take(shown_events).enumerate() {
                let ry = cur_y + (ei as f32) * (ev_row_h + ev_gap);
                let hit_idx = self.hits.len();
                let hov = self.hover_hit == Some(hit_idx);
                canvas.fill_rounded_rect(
                    pad_x,
                    ry,
                    grid_w,
                    ev_row_h,
                    8.0,
                    if hov { theme.hover_btn } else { theme.popover },
                );
                let time_lbl = if ev.all_day {
                    "All Day".to_string()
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
                    if hov { theme.fg_main } else { theme.fg_soft },
                    Some(w - pad_x - title_x - 24.0),
                );
                if hov || ev.url.is_some() {
                    canvas.draw_text_right(
                        text,
                        "↗",
                        w - pad_x - 9.0,
                        ry + ev_row_h * 0.5,
                        11.5,
                        if hov { theme.active_bg } else { theme.fg_muted },
                    );
                }
                let target_url = ev.url.clone().unwrap_or_else(|| {
                    format!(
                        "https://calendar.google.com/calendar/u/0/r/day/{}/{}/{}",
                        ev.date.year(),
                        ev.date.month(),
                        ev.date.day()
                    )
                });
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: ry,
                    w: grid_w,
                    h: ev_row_h,
                    list_idx: None,
                    action: MenuHitAction::OpenUrl(target_url),
                });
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
        canvas.draw_text_left(text, "Notifications", pad_x + 2.0, nh_y + 12.0, 12.0, theme.fg_muted, None);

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
        canvas.draw_text_center(text, "Clear", clr_x + clr_w * 0.5, nh_y + 12.0, 11.5, theme.fg_soft, None);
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
        canvas.draw_text_left(text, "DND", dnd_x + 23.0, nh_y + 12.0, 11.5, dnd_fg, None);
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
                    "Do Not Disturb active"
                } else {
                    "No notifications"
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
                let hit_idx = self.hits.len();
                let hov = self.hover_hit == Some(hit_idx);
                view.fill_rounded_rect(
                    pad_x,
                    ry,
                    item_w,
                    row_h,
                    8.0,
                    if hov { theme.hover_btn } else { theme.popover },
                );
                let app_lbl = if n.app_name.is_empty() { "System" } else { &n.app_name };
                view.draw_text_left(text, app_lbl, pad_x + 10.0, ry + 11.5, 11.5, theme.fg_muted, Some(item_w - 28.0));
                view.draw_text_left(
                    text,
                    &n.summary,
                    pad_x + 10.0,
                    ry + 26.5,
                    12.5,
                    if hov { theme.fg_main } else { theme.fg_soft },
                    Some(item_w - 28.0),
                );
                if hov {
                    view.draw_text_right(text, "↗", pad_x + item_w - 9.0, ry + 19.0, 11.5, theme.active_bg);
                }
                let vy0 = (view_top + ry).max(view_top);
                let vy1 = (view_top + ry + row_h).min(view_top + notif_view_h);
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: vy0,
                    w: item_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(i),
                    action: MenuHitAction::ActivateNotif(
                        n.desktop_entry.clone(),
                        n.app_name.clone(),
                        n.summary.clone(),
                    ),
                });
            }
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, notif_view_h, notif_content_h, theme);
        Some(canvas)
    }

    fn render_powerprofile(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        use ContextRow::Item;
        let cur = self.power_profile.as_str();
        let avail = self.hw_caps.has_power_profiles;
        let rows = vec![
            Item { icon: UiIcon::Perf, label: "Performance".into(), active: avail && cur == "performance", danger: false, action: MenuHitAction::SetPowerProfile("performance".into()) },
            Item { icon: UiIcon::Balanced, label: "Balanced".into(), active: avail && cur == "balanced", danger: false, action: MenuHitAction::SetPowerProfile("balanced".into()) },
            Item { icon: UiIcon::Eco, label: "Power Saver (Eco)".into(), active: avail && cur == "power-saver", danger: false, action: MenuHitAction::SetPowerProfile("power-saver".into()) },
        ];
        let hint = (!avail).then_some("Service unavailable (install power-profiles-daemon)");
        self.render_simple_rows(w, scale, theme, text, "Power Profile", hint, rows)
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
        let hdr = format!("Minimized Windows  ·  {}", self.minimized.len());

        if self.minimized.is_empty() {
            let total_h = (pad_y + hdr_h + 24.0 + row_h + pad_y).ceil() as u32;
            self.card_height = total_h;
            self.max_scroll = 0.0;
            let mut canvas = Canvas::new(w as u32, total_h, scale)?;
            self.draw_card_frame(&mut canvas, w, total_h as f32, theme);
            canvas.draw_text_left(text, &hdr, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);
            canvas.draw_text_left(text, "No minimized windows", pad_x + 8.0, pad_y + hdr_h + 8.0, 11.0, theme.fg_dim, None);

            let y = pad_y + hdr_h + 22.0;
            let item_w = w - 2.0 * pad_x;
            let highlighted = self.hover_hit == Some(0) || self.selected_idx == 0;
            let col = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(&mut canvas, UiIcon::Minimized, pad_x + 17.0, y + row_h * 0.5, 14.0, if highlighted { theme.fg_main } else { theme.fg_icon });
            canvas.draw_text_left(text, "Minimize active window  (Super + H)", pad_x + 36.0, y + row_h * 0.5, 13.0, col, Some(item_w - 42.0));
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
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);
        canvas.draw_text_left(text, &hdr, pad_x + 8.0, pad_y + 10.0, 11.0, theme.fg_muted, None);

        let app_ico_sz = (18.0 * crate::icons::app_icon_scale_factor()).round().clamp(14.0, 25.0);
        let icon_target_px = (app_ico_sz as u32 * scale.max(1) as u32).max(18);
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
            if highlighted {
                view.fill_rounded_rect(pad_x, ry, item_w, row_h, 8.0, theme.elevated);
                if self.shell_config.inner_border {
                    view.stroke_rounded_rect(pad_x, ry, item_w, row_h, 8.0, 1.0, theme.border);
                }
            }
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            let tag = c.tags.first().copied().unwrap_or(1);
            let badge = format!("{} · {}", c.monitor, tag);
            let bw = text.measure_width(&badge, 11.0) + 12.0;
            let title = if c.title.is_empty() {
                if c.appid.is_empty() { format!("Window {}", c.id) } else { c.appid.clone() }
            } else {
                c.title.clone()
            };
            let icon_name = self.find_icon_name_for_appid(&c.appid);
            if let Some(cached) = self.icon_resolver.get_icon(&icon_name, icon_target_px) {
                view.blit_rgba(
                    pad_x + 16.0 - app_ico_sz * 0.5,
                    ry + (row_h - app_ico_sz) * 0.5,
                    app_ico_sz,
                    app_ico_sz,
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
            if highlighted {
                canvas.fill_rounded_rect(pad_x, all_y, item_w, row_h, 8.0, theme.elevated);
            }
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(&mut canvas, UiIcon::Refresh, pad_x + 16.0, all_y + row_h * 0.5, 13.5, if highlighted { theme.fg_main } else { theme.fg_icon });
            canvas.draw_text_left(text, "Restore all", pad_x + 34.0, all_y + row_h * 0.5, 13.0, fg, None);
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
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        // Top volume row
        let mute_x = pad_x + 4.0;
        let mute_y = pad_y + 2.0;
        let mute_w = 34.0f32;
        let mute_h = 30.0f32;
        let m_bg = if self.audio_muted { theme.alert_bg } else { theme.popover };
        let m_bd = if self.audio_muted { Rgba::new(0x5c, 0x32, 0x38, 255) } else { theme.border_strong };
        let m_fg = if self.audio_muted { theme.alert_fg } else { theme.fg_main };
        canvas.fill_rounded_rect(mute_x, mute_y, mute_w, mute_h, 8.0, m_bg);
        if self.shell_config.inner_border {
            canvas.stroke_rounded_rect(mute_x, mute_y, mute_w, mute_h, 8.0, 1.0, m_bd);
        }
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
        canvas.draw_text_left(text, "Output Devices", pad_x + 8.0, hdr_y + 10.0, 11.0, theme.fg_muted, None);

        let view_top = hdr_y + hdr_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        let item_w = w - 2.0 * pad_x - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };

        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        if self.audio_sinks.is_empty() {
            view.draw_text_left(text, "No output devices found", pad_x + 8.0, 16.0, 12.0, theme.fg_muted, None);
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
            canvas.draw_text_left(text, "Applications", pad_x + 8.0, sy + 10.0, 11.0, theme.fg_muted, None);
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
        let total_h: u32 = if !self.fan_state.present {
            98
        } else if !self.fan_state.writable {
            if self.fan_state.rpm2 != "—" { 142 } else { 120 }
        } else {
            256
        };
        self.card_height = total_h;
        self.max_scroll = 0.0;

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        // Header
        draw_icon(&mut canvas, UiIcon::Fan, pad_x + 14.0, pad_y + 12.0, 14.0, theme.fg_main);
        canvas.draw_text_left(text, "Fan", pad_x + 28.0, pad_y + 12.0, 12.5, theme.fg_main, None);
        let tw = text.measure_width(&self.fan_state.temp, 12.0) + 18.0;
        let tx = w - pad_x - 6.0 - tw;
        canvas.fill_rounded_rect(tx, pad_y + 1.0, tw, 22.0, 7.0, theme.popover);
        canvas.draw_text_center(text, &self.fan_state.temp, tx + tw * 0.5, pad_y + 12.0, 12.0, theme.fg_main, None);

        if !self.fan_state.present {
            canvas.draw_text_left(
                text,
                "No fan control or hwmon sensors detected",
                pad_x + 8.0,
                pad_y + 48.0,
                11.5,
                theme.fg_muted,
                Some(w - 2.0 * pad_x - 16.0),
            );
            return Some(canvas);
        }

        // Stats
        let mut y = pad_y + 34.0;
        let stat1 = match self.fan_state.duty1 {
            Some(d) => format!("{} · {d}%", self.fan_state.rpm1),
            None => self.fan_state.rpm1.clone(),
        };
        let stat2 = match self.fan_state.duty2 {
            Some(d) => format!("{} · {d}%", self.fan_state.rpm2),
            None => self.fan_state.rpm2.clone(),
        };
        canvas.draw_text_left(text, "CPU Fan", pad_x + 8.0, y + 10.0, 12.0, theme.fg_muted, None);
        canvas.draw_text_right(text, &stat1, w - pad_x - 8.0, y + 10.0, 12.0, theme.fg_soft);
        y += 22.0;
        if self.fan_state.writable || self.fan_state.rpm2 != "—" {
            canvas.draw_text_left(text, "System Fan", pad_x + 8.0, y + 10.0, 12.0, theme.fg_muted, None);
            canvas.draw_text_right(text, &stat2, w - pad_x - 8.0, y + 10.0, 12.0, theme.fg_soft);
            y += 22.0;
        }

        if !self.fan_state.writable {
            y += 6.0;
            canvas.fill_rect(pad_x + 4.0, y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
            y += 12.0;
            canvas.draw_text_left(
                text,
                "Read-only Linux hwmon sensors",
                pad_x + 8.0,
                y + 6.0,
                11.0,
                theme.fg_muted,
                None,
            );
            return Some(canvas);
        }

        y += 6.0;
        canvas.fill_rect(pad_x + 4.0, y, w - 2.0 * pad_x - 8.0, 1.0, theme.sep);
        y += 8.0;

        let item_w = w - 2.0 * pad_x;
        let row_h = 31.0f32;
        for (i, (ico, label, mode_key)) in [
            (UiIcon::Balanced, "Auto (BIOS)", "auto"),
            (UiIcon::FanMid, "Custom Curve", "curve"),
        ]
        .iter()
        .enumerate()
        {
            let is_act = self.fan_state.mode == *mode_key;
            let hit_idx = self.hits.len();
            let hov = self.hover_hit == Some(hit_idx);
            let highlighted = is_act || self.selected_idx == i || hov;
            if highlighted {
                canvas.fill_rounded_rect(
                    pad_x,
                    y,
                    item_w,
                    row_h,
                    8.0,
                    if hov || self.selected_idx == i { theme.elevated } else { theme.popover },
                );
            }
            let fg = if highlighted { theme.fg_main } else { theme.fg_soft };
            draw_icon(
                &mut canvas,
                *ico,
                pad_x + 17.0,
                y + row_h * 0.5,
                14.0,
                if is_act { theme.active_bg } else if highlighted { theme.fg_main } else { theme.fg_icon },
            );
            canvas.draw_text_left(text, label, pad_x + 36.0, y + row_h * 0.5, 13.0, fg, None);
            if is_act {
                canvas.draw_text_right(text, "●", pad_x + item_w - 10.0, y + row_h * 0.5, 9.0, theme.active_bg);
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
        canvas.draw_text_left(text, "Fixed Level", pad_x + 8.0, y + 8.0, 11.0, theme.fg_muted, None);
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
            if !active && self.shell_config.inner_border {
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

    fn render_network(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let pad_x = 12.0f32;
        let pad_y = 12.0f32;
        let inner_w = w - 2.0 * pad_x;
        let hdr_h = 28.0f32;
        let active_h = if self.network_state.kind != NetworkKind::Offline { 56.0 } else { 26.0 };
        let eth_h = if self.network_state.ethernet_plugged
            && !self.network_state.ethernet_connected
            && !self.network_state.ethernet_device.is_empty()
        {
            40.0
        } else {
            0.0
        };
        let pw_h = if self.net_pw_ssid.is_some() { 92.0 } else { 0.0 };
        let banner_h = if self.network_busy || self.network_status_msg.is_some() { 22.0 } else { 0.0 };

        let row_h = 32.0f32;
        let row_gap = 2.0f32;
        let step = row_h + row_gap;
        let nets_hdr_h = 24.0f32;
        let nets_h = if !self.network_state.wifi_enabled || self.network_state.networks.is_empty() {
            32.0
        } else {
            (self.network_state.networks.len() as f32) * step - row_gap
        };
        let view_h = nets_h.min(6.0 * step - row_gap);
        let footer_h = 40.0f32;
        let total_h = (pad_y + hdr_h + 10.0 + active_h + eth_h + pw_h + banner_h + 10.0 + nets_hdr_h + view_h + footer_h + pad_y).ceil() as u32;

        self.card_height = total_h;
        self.max_scroll = (nets_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        // Header
        let hdr_ico = match self.network_state.kind {
            NetworkKind::Ethernet => UiIcon::Ethernet,
            NetworkKind::Wifi => crate::bar::wifi_icon_for_signal(self.network_state.signal),
            NetworkKind::Offline => UiIcon::WifiOff,
        };
        draw_icon(&mut canvas, hdr_ico, pad_x + 12.0, pad_y + hdr_h * 0.5, 14.5, theme.fg_main);
        canvas.draw_text_left(text, "Network", pad_x + 28.0, pad_y + hdr_h * 0.5, 13.0, theme.fg_main, None);

        let wifi_btn_w = 78.0f32;
        let ref_w = 26.0f32;
        let btn_h = 26.0f32;
        let wifi_x = w - pad_x - wifi_btn_w;
        let ref_x = wifi_x - 6.0 - ref_w;

        let r_idx = self.hits.len();
        let r_hov = self.hover_hit == Some(r_idx);
        canvas.fill_rounded_rect(ref_x, pad_y + 1.0, ref_w, btn_h, 7.0, if r_hov { theme.hover_btn } else { theme.popover });
        draw_icon(&mut canvas, UiIcon::Refresh, ref_x + ref_w * 0.5, pad_y + 1.0 + btn_h * 0.5, 12.5, theme.fg_soft);
        self.hits.push(MenuHit {
            x: ref_x,
            y: pad_y + 1.0,
            w: ref_w,
            h: btn_h,
            list_idx: None,
            action: MenuHitAction::RefreshNetwork,
        });

        let w_on = self.network_state.wifi_enabled;
        let w_idx = self.hits.len();
        let w_hov = self.hover_hit == Some(w_idx);
        let w_bg = if w_on {
            theme.active_bg
        } else if w_hov {
            theme.hover_btn
        } else {
            theme.popover
        };
        let w_fg = if w_on { theme.fg_dark } else { theme.fg_soft };
        canvas.fill_rounded_rect(wifi_x, pad_y + 1.0, wifi_btn_w, btn_h, 7.0, w_bg);
        canvas.draw_text_center(
            text,
            if w_on { "Wi-Fi On" } else { "Wi-Fi Off" },
            wifi_x + wifi_btn_w * 0.5,
            pad_y + 1.0 + btn_h * 0.5,
            11.0,
            w_fg,
            None,
        );
        self.hits.push(MenuHit {
            x: wifi_x,
            y: pad_y + 1.0,
            w: wifi_btn_w,
            h: btn_h,
            list_idx: None,
            action: MenuHitAction::ToggleWifi,
        });

        let mut y = pad_y + hdr_h + 10.0;

        // Active Connection Summary
        if self.network_state.kind != NetworkKind::Offline {
            canvas.fill_rounded_rect(pad_x, y, inner_w, active_h, 10.0, theme.dialog);
            if self.shell_config.inner_border {
                canvas.stroke_rounded_rect(pad_x, y, inner_w, active_h, 10.0, 1.0, theme.border);
            }
            let disc_w = 78.0f32;
            let disc_h = 24.0f32;
            let disc_x = pad_x + inner_w - 8.0 - disc_w;
            let disc_y = y + 8.0;
            let d_idx = self.hits.len();
            let d_hov = self.hover_hit == Some(d_idx);
            canvas.fill_rounded_rect(
                disc_x,
                disc_y,
                disc_w,
                disc_h,
                6.0,
                if d_hov { theme.hover_btn } else { theme.popover },
            );
            canvas.draw_text_center(text, "Disconnect", disc_x + disc_w * 0.5, disc_y + disc_h * 0.5, 10.5, theme.fg_soft, None);
            self.hits.push(MenuHit {
                x: disc_x,
                y: disc_y,
                w: disc_w,
                h: disc_h,
                list_idx: None,
                action: MenuHitAction::DisconnectNetwork(self.network_state.active_device.clone()),
            });

            draw_icon(&mut canvas, hdr_ico, pad_x + 16.0, y + 19.0, 14.0, theme.active_bg);
            let title = if self.network_state.active_name.is_empty() {
                "Connected".to_string()
            } else {
                self.network_state.active_name.clone()
            };
            canvas.draw_text_left(text, &title, pad_x + 32.0, y + 19.0, 12.5, theme.fg_main, Some(inner_w - disc_w - 46.0));
            let mut sub_parts = Vec::new();
            if !self.network_state.active_device.is_empty() {
                sub_parts.push(self.network_state.active_device.clone());
            }
            if !self.network_state.ip_addr.is_empty() {
                sub_parts.push(self.network_state.ip_addr.clone());
            }
            let sub = if sub_parts.is_empty() {
                "Connected".to_string()
            } else {
                sub_parts.join(" · ")
            };
            let vpn_reserve = if let Some(ref vpn) = self.network_state.vpn_name {
                let vpn_lbl = vpn.as_str();
                let vw = (text.measure_width(vpn_lbl, 10.0) + 22.0).min(115.0);
                let vx = pad_x + inner_w - 8.0 - vw;
                canvas.fill_rounded_rect(vx, y + 31.0, vw, 18.0, 5.0, theme.popover);
                draw_icon(&mut canvas, UiIcon::Shield, vx + 9.0, y + 40.0, 10.5, theme.active_bg);
                canvas.draw_text_left(text, vpn_lbl, vx + 17.0, y + 40.0, 10.0, theme.fg_soft, Some(vw - 21.0));
                vw + 8.0
            } else {
                0.0
            };
            canvas.draw_text_left(text, &sub, pad_x + 32.0, y + 39.0, 10.5, theme.fg_muted, Some((inner_w - 42.0 - vpn_reserve).max(40.0)));
            y += active_h;
        } else {
            let off_txt = if self.network_state.wifi_enabled {
                "Not connected"
            } else {
                "Not connected · Wi-Fi disabled"
            };
            canvas.draw_text_left(text, off_txt, pad_x + 6.0, y + 12.0, 11.5, theme.fg_muted, None);
            y += active_h;
        }

        // Ethernet Connect row if cable plugged in and not active
        if eth_h > 0.0 {
            y += 6.0;
            let row_w = inner_w;
            canvas.fill_rounded_rect(pad_x, y, row_w, 32.0, 8.0, theme.dialog);
            draw_icon(&mut canvas, UiIcon::Ethernet, pad_x + 16.0, y + 16.0, 13.5, theme.fg_icon);
            canvas.draw_text_left(
                text,
                &format!("Ethernet ({})", self.network_state.ethernet_device),
                pad_x + 32.0,
                y + 16.0,
                12.0,
                theme.fg_main,
                Some(row_w - 110.0),
            );
            let cb_w = 66.0f32;
            let cb_x = pad_x + row_w - cb_w - 6.0;
            let c_idx = self.hits.len();
            let c_hov = self.hover_hit == Some(c_idx);
            canvas.fill_rounded_rect(cb_x, y + 4.0, cb_w, 24.0, 6.0, if c_hov { theme.hover_btn } else { theme.popover });
            canvas.draw_text_center(text, "Connect", cb_x + cb_w * 0.5, y + 16.0, 10.5, theme.fg_main, None);
            self.hits.push(MenuHit {
                x: cb_x,
                y: y + 4.0,
                w: cb_w,
                h: 24.0,
                list_idx: None,
                action: MenuHitAction::ConnectEthernet(self.network_state.ethernet_device.clone()),
            });
            y += 34.0;
        }

        // Inline Wi-Fi Password prompt
        if let Some(ref target_ssid) = self.net_pw_ssid {
            y += 6.0;
            let box_h = 84.0f32;
            canvas.fill_rounded_rect(pad_x, y, inner_w, box_h, 10.0, theme.dialog);
            if self.shell_config.inner_border {
                canvas.stroke_rounded_rect(pad_x, y, inner_w, box_h, 10.0, 1.0, theme.border_focus);
            }
            canvas.draw_text_left(
                text,
                &format!("Password for {target_ssid}"),
                pad_x + 10.0,
                y + 14.0,
                11.0,
                theme.fg_muted,
                Some(inner_w - 20.0),
            );
            let inp_x = pad_x + 10.0;
            let inp_y = y + 26.0;
            let inp_w = inner_w - 20.0;
            let inp_h = 26.0f32;
            canvas.fill_rounded_rect(inp_x, inp_y, inp_w, inp_h, 6.0, theme.popover);
            let masked: String = "•".repeat(self.net_pw_input.chars().count());
            let show_pw = if self.net_pw_input.is_empty() {
                "Enter password...".to_string()
            } else {
                masked.clone()
            };
            let pw_col = if self.net_pw_input.is_empty() { theme.fg_dim } else { theme.fg_main };
            canvas.draw_text_left(text, &show_pw, inp_x + 8.0, inp_y + inp_h * 0.5, 12.0, pw_col, Some(inp_w - 16.0));
            if self.caret_visible {
                let prefix_w = if self.net_pw_input.is_empty() {
                    0.0
                } else {
                    text.measure_width(&masked, 12.0).min(inp_w - 18.0)
                };
                canvas.fill_rect(inp_x + 8.0 + prefix_w + 1.0, inp_y + 5.0, 1.5, inp_h - 10.0, theme.fg_main);
            }
            let act_y = y + 56.0;
            let btn_w = ((inp_w - 6.0) / 2.0).floor();
            let c_idx = self.hits.len();
            let c_hov = self.hover_hit == Some(c_idx);
            canvas.fill_rounded_rect(inp_x, act_y, btn_w, 22.0, 6.0, if c_hov { theme.hover_btn } else { theme.active_bg });
            canvas.draw_text_center(text, "Connect", inp_x + btn_w * 0.5, act_y + 11.0, 11.0, if c_hov { theme.fg_main } else { theme.fg_dark }, None);
            self.hits.push(MenuHit {
                x: inp_x,
                y: act_y,
                w: btn_w,
                h: 22.0,
                list_idx: None,
                action: MenuHitAction::SubmitWifiPassword,
            });
            let can_x = inp_x + btn_w + 6.0;
            let x_idx = self.hits.len();
            let x_hov = self.hover_hit == Some(x_idx);
            canvas.fill_rounded_rect(can_x, act_y, btn_w, 22.0, 6.0, if x_hov { theme.hover_btn } else { theme.popover });
            canvas.draw_text_center(text, "Cancel", can_x + btn_w * 0.5, act_y + 11.0, 11.0, theme.fg_soft, None);
            self.hits.push(MenuHit {
                x: can_x,
                y: act_y,
                w: btn_w,
                h: 22.0,
                list_idx: None,
                action: MenuHitAction::CancelWifiPassword,
            });
            y += box_h + 2.0;
        }

        // Busy / error banner
        if banner_h > 0.0 {
            let msg = if self.network_busy {
                "Updating network..."
            } else {
                self.network_status_msg.as_deref().unwrap_or("")
            };
            let col = if !self.network_busy && self.network_status_msg.is_some() {
                theme.alert_fg
            } else {
                theme.fg_muted
            };
            canvas.draw_text_left(text, msg, pad_x + 6.0, y + 12.0, 11.0, col, Some(inner_w - 12.0));
            y += banner_h;
        }

        y += 6.0;
        canvas.fill_rect(pad_x + 4.0, y, inner_w - 8.0, 1.0, theme.sep);
        y += 6.0;
        canvas.draw_text_left(text, "Wi-Fi Networks", pad_x + 6.0, y + 10.0, 11.0, theme.fg_muted, None);

        let view_top = y + nets_hdr_h;
        self.scroll_view_top = view_top;
        self.scroll_view_h = view_h;
        let item_w = inner_w - if self.max_scroll > 0.0 { 8.0 } else { 0.0 };

        let mut view = Canvas::new(w as u32, view_h.ceil() as u32, scale)?;
        if !self.network_state.wifi_enabled {
            view.draw_text_left(text, "Wi-Fi is turned off", pad_x + 8.0, 16.0, 12.0, theme.fg_muted, None);
        } else if self.network_state.networks.is_empty() {
            let empty_lbl = if self.network_busy { "Scanning..." } else { "No networks found" };
            view.draw_text_left(text, empty_lbl, pad_x + 8.0, 16.0, 12.0, theme.fg_muted, None);
        } else {
            for (i, net) in self.network_state.networks.iter().enumerate() {
                let ry = (i as f32) * step - self.scroll_y;
                if ry + row_h <= 0.0 || ry >= view_h {
                    continue;
                }
                let hit_idx = self.hits.len();
                let highlighted = net.active || self.selected_idx == i || self.hover_hit == Some(hit_idx);
                if highlighted {
                    view.fill_rounded_rect(pad_x, ry, item_w, row_h, 7.0, theme.dialog);
                }
                let wico = crate::bar::wifi_icon_for_signal(net.signal);
                let ico_col = if net.active {
                    theme.active_bg
                } else if highlighted {
                    theme.fg_main
                } else {
                    theme.fg_icon
                };
                draw_icon(&mut view, wico, pad_x + 16.0, ry + row_h * 0.5, 13.5, ico_col);
                let right_tag_w = if net.active { 24.0 } else if net.saved { 56.0 } else { 18.0 }
                    + if !net.security.is_empty() && net.security != "--" { 18.0 } else { 0.0 };
                let t_col = if highlighted { theme.fg_main } else { theme.fg_soft };
                view.draw_text_left(
                    text,
                    &net.ssid,
                    pad_x + 34.0,
                    ry + row_h * 0.5,
                    12.5,
                    t_col,
                    Some((item_w - 42.0 - right_tag_w).max(40.0)),
                );
                let mut rx = pad_x + item_w - 8.0;
                if net.active {
                    view.draw_text_right(text, "●", rx, ry + row_h * 0.5, 9.0, theme.active_bg);
                    rx -= 16.0;
                } else if net.saved {
                    view.draw_text_right(text, "Saved", rx, ry + row_h * 0.5, 10.0, theme.fg_muted);
                    rx -= 40.0;
                }
                if !net.security.is_empty() && net.security != "--" {
                    draw_icon(&mut view, UiIcon::Lock, rx - 6.0, ry + row_h * 0.5, 11.0, theme.fg_muted);
                }
                let vy0 = (view_top + ry).max(view_top);
                let vy1 = (view_top + ry + row_h).min(view_top + view_h);
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: vy0,
                    w: item_w,
                    h: (vy1 - vy0).max(0.0),
                    list_idx: Some(i),
                    action: MenuHitAction::ConnectWifi {
                        ssid: net.ssid.clone(),
                        secured: !net.security.is_empty() && net.security != "--",
                        saved: net.saved,
                    },
                });
            }
        }
        canvas.blit_canvas(0.0, view_top, &view);
        self.draw_scrollbar(&mut canvas, w, view_top, view_h, nets_h, theme);

        // Footer: Open nm-connection-editor
        let foot_y = view_top + view_h + 6.0;
        canvas.fill_rect(pad_x + 4.0, foot_y, inner_w - 8.0, 1.0, theme.sep);
        let btn_y = foot_y + 7.0;
        let btn_h = 28.0f32;
        let f_idx = self.hits.len();
        let f_hov = self.hover_hit == Some(f_idx);
        canvas.fill_rounded_rect(pad_x, btn_y, inner_w, btn_h, 7.0, if f_hov { theme.hover_btn } else { theme.dialog });
        canvas.draw_text_center(text, "Network Settings", pad_x + inner_w * 0.5, btn_y + btn_h * 0.5, 11.5, theme.fg_soft, None);
        self.hits.push(MenuHit {
            x: pad_x,
            y: btn_y,
            w: inner_w,
            h: btn_h,
            list_idx: None,
            action: MenuHitAction::OpenNetworkSettings,
        });
        Some(canvas)
    }

    fn draw_section_card(
        canvas: &mut Canvas,
        text: &mut TextEngine,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        title: &str,
        theme: &Theme,
        draw_border: bool,
    ) {
        canvas.fill_rounded_rect(x, y, w, h, 10.0, theme.dialog);
        if draw_border {
            canvas.stroke_rounded_rect(x, y, w, h, 10.0, 1.0, theme.border);
        }
        canvas.draw_text_left(text, title, x + 12.0, y + 14.0, 10.5, theme.fg_muted, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_design_slider(
        canvas: &mut Canvas,
        text: &mut TextEngine,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        value_lbl: &str,
        frac: f32,
        active: bool,
        theme: &Theme,
    ) -> SliderRect {
        canvas.draw_text_left(
            text,
            label,
            x + 2.0,
            y + 8.0,
            12.0,
            if active { theme.fg_soft } else { theme.fg_muted },
            None,
        );
        canvas.draw_text_right(
            text,
            value_lbl,
            x + w - 2.0,
            y + 8.0,
            12.0,
            if active { theme.fg_main } else { theme.fg_muted },
        );
        let tr_x = x + 4.0;
        let tr_w = (w - 8.0).max(16.0);
        let tr_cy = y + 25.0;
        canvas.fill_rounded_rect(tr_x, tr_cy - 2.2, tr_w, 4.4, 2.2, theme.trough);
        let fill_w = (tr_w * frac.clamp(0.0, 1.0)).max(4.4);
        canvas.fill_rounded_rect(
            tr_x,
            tr_cy - 2.2,
            fill_w,
            4.4,
            2.2,
            if active { theme.scale_highlight } else { theme.scrollbar_hover },
        );
        canvas.fill_circle(tr_x + tr_w * frac.clamp(0.0, 1.0), tr_cy, 6.0, theme.fg_main);
        SliderRect {
            x: tr_x - 6.0,
            y: y + 13.0,
            w: tr_w + 12.0,
            h: 24.0,
        }
    }

    fn render_wallpaper(&mut self, w: f32, scale: i32, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let matched = self.filtered_wallpapers();
        let has_svg_tint = self.wp_tab == WallpaperTab::Wallpapers && self.active_svg_source().is_some();
        let pad_x = 14.0f32;
        let pad_y = 12.0f32;
        let inner_w = w - 2.0 * pad_x;
        let total_h: u32 = if self.wp_tab == WallpaperTab::Colors {
            636
        } else if self.wp_tab == WallpaperTab::Layout {
            682
        } else if self.wp_tab == WallpaperTab::Widgets {
            590
        } else if has_svg_tint {
            596
        } else {
            562
        };

        let tab_y = pad_y + 34.0;
        let tab_h = 30.0f32;
        let body_y = tab_y + tab_h + 10.0; // 86.0

        self.card_height = total_h;

        // Grid metrics (used only when WallpaperTab::Wallpapers is active)
        let folder_h = 28.0f32;
        let folder_gap = if has_svg_tint { 6.0f32 } else { 8.0f32 };
        let tint_y = body_y + folder_h + folder_gap; // 120.0
        let tint_h = 30.0f32;
        let search_y = if has_svg_tint {
            tint_y + tint_h + 6.0 // 156.0
        } else {
            body_y + folder_h + folder_gap // 122.0
        };
        let search_h = 34.0f32;
        let search_gap = 8.0f32;
        let cols = 2usize;
        let col_gap = 12.0f32;
        let row_gap = 10.0f32;
        let cell_w = ((inner_w - 10.0 - col_gap) / 2.0).floor();
        let thumb_h = 152.0f32;
        let label_h = 22.0f32;
        let cell_h = thumb_h + label_h;
        let step = cell_h + row_gap;
        let rows_cnt = (matched.len() + 1) / cols;
        let content_h = if rows_cnt == 0 {
            80.0
        } else {
            (rows_cnt as f32) * step - row_gap
        };
        let view_top = search_y + search_h + search_gap;
        let view_h = (total_h as f32 - pad_y - view_top).max(80.0); // 386.0

        if self.wp_tab == WallpaperTab::Wallpapers {
            self.scroll_view_top = view_top;
            self.scroll_view_h = view_h;
            self.max_scroll = (content_h - view_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
            if !matched.is_empty() {
                self.selected_idx = self.selected_idx.min(matched.len() - 1);
            } else {
                self.selected_idx = 0;
            }
        } else {
            self.scroll_view_top = body_y;
            self.scroll_view_h = (total_h as f32) - body_y - pad_y;
            self.max_scroll = 0.0;
            self.scroll_y = 0.0;
        }

        let mut canvas = Canvas::new(w as u32, total_h, scale)?;
        self.draw_card_frame(&mut canvas, w, total_h as f32, theme);

        // --- Header ---
        canvas.draw_text_left(text, "Design & Wallpaper", pad_x + 2.0, pad_y + 13.0, 13.0, theme.fg_main, None);
        let sbtn_w = 96.0f32;
        let sbtn_h = 26.0f32;
        let sbtn_y = pad_y;
        let sbtn_x = if self.wp_tab == WallpaperTab::Wallpapers {
            let rbtn_w = 96.0f32;
            let rbtn_h = 26.0f32;
            let rbtn_x = w - pad_x - rbtn_w;
            let rbtn_y = pad_y;
            let r_hit_idx = self.hits.len();
            let r_hov = self.hover_hit == Some(r_hit_idx);
            let r_col = if r_hov { theme.fg_main } else { theme.fg_soft };
            canvas.fill_rounded_rect(
                rbtn_x,
                rbtn_y,
                rbtn_w,
                rbtn_h,
                8.0,
                if r_hov { theme.hover_btn } else { theme.popover },
            );
            if self.shell_config.inner_border {
                canvas.stroke_rounded_rect(
                    rbtn_x,
                    rbtn_y,
                    rbtn_w,
                    rbtn_h,
                    8.0,
                    1.0,
                    if r_hov { theme.scrollbar_hover } else { theme.border_strong },
                );
            }
            draw_icon(&mut canvas, UiIcon::Refresh, rbtn_x + 15.0, rbtn_y + rbtn_h * 0.5, 12.0, r_col);
            canvas.draw_text_left(text, "Random", rbtn_x + 27.0, rbtn_y + rbtn_h * 0.5, 11.5, r_col, None);
            self.hits.push(MenuHit {
                x: rbtn_x,
                y: rbtn_y,
                w: rbtn_w,
                h: rbtn_h,
                list_idx: None,
                action: MenuHitAction::RandomWallpaper,
            });
            rbtn_x - 6.0 - sbtn_w
        } else {
            let sx = w - pad_x - sbtn_w;
            let status_txt = match self.wp_tab {
                WallpaperTab::Colors => {
                    if self.shell_config.blur_enabled || self.shell_config.window_blur_enabled {
                        format!(
                            "{}% · Blur {} px",
                            self.shell_config.bar_opacity,
                            self.shell_config.blur_strength.clamp(1, 15)
                        )
                    } else {
                        format!("{}% · 0% GPU-Blur", self.shell_config.bar_opacity)
                    }
                }
                WallpaperTab::Layout => {
                    let edge_lbl = match self.shell_config.bar_edge {
                        BarEdge::Bottom => "Bottom",
                        BarEdge::Top => "Top",
                        BarEdge::Left => "Left",
                        BarEdge::Right => "Right",
                    };
                    let style_lbl = match self.shell_config.bar_style {
                        BarStyle::Full => "Full",
                        BarStyle::Floating => "Floating",
                        BarStyle::Dock => "Dock",
                    };
                    format!("{style_lbl} · {edge_lbl} · R{} px", self.shell_config.border_radius.min(24))
                }
                WallpaperTab::Widgets => {
                    let bw = &self.shell_config.bar_widgets;
                    let shown = [
                        bw.show_power,
                        bw.show_audio,
                        bw.show_network,
                        bw.show_brightness,
                        bw.show_powerprofile,
                        bw.show_fan,
                        bw.show_capture,
                        bw.show_wallpaper,
                    ]
                    .into_iter()
                    .filter(|&v| v)
                    .count();
                    let labels = [
                        bw.label_audio,
                        bw.label_network,
                        bw.label_brightness,
                        bw.label_powerprofile,
                        bw.label_fan,
                    ]
                    .into_iter()
                    .filter(|&v| v)
                    .count();
                    format!("{shown}/8 visible · {labels}/5 labels")
                }
                WallpaperTab::Wallpapers => String::new(),
            };
            canvas.draw_text_right(text, &status_txt, sx - 10.0, pad_y + 13.0, 11.0, theme.fg_muted);
            sx
        };

        let s_is_def = self.shell_config.is_default_design();
        let s_hit_idx = self.hits.len();
        let s_hov = self.hover_hit == Some(s_hit_idx);
        let s_col = if s_hov {
            theme.fg_main
        } else if s_is_def {
            theme.fg_muted
        } else {
            theme.fg_soft
        };
        canvas.fill_rounded_rect(
            sbtn_x,
            sbtn_y,
            sbtn_w,
            sbtn_h,
            8.0,
            if s_hov { theme.hover_btn } else { theme.popover },
        );
        if self.shell_config.inner_border {
            canvas.stroke_rounded_rect(
                sbtn_x,
                sbtn_y,
                sbtn_w,
                sbtn_h,
                8.0,
                1.0,
                if s_hov { theme.scrollbar_hover } else { theme.border_strong },
            );
        }
        draw_icon(&mut canvas, UiIcon::Refresh, sbtn_x + 15.0, sbtn_y + sbtn_h * 0.5, 12.0, s_col);
        canvas.draw_text_left(text, "Default", sbtn_x + 27.0, sbtn_y + sbtn_h * 0.5, 11.5, s_col, None);
        self.hits.push(MenuHit {
            x: sbtn_x,
            y: sbtn_y,
            w: sbtn_w,
            h: sbtn_h,
            list_idx: None,
            action: MenuHitAction::ResetDesignDefaults,
        });

        // --- Segmented 4-Tab Switcher ---
        canvas.fill_rounded_rect(pad_x, tab_y, inner_w, tab_h, 9.0, theme.dialog);
        let card_bd = self.shell_config.inner_border;
        if card_bd {
            canvas.stroke_rounded_rect(pad_x, tab_y, inner_w, tab_h, 9.0, 1.0, theme.border);
        }
        let seg_pad = 3.0f32;
        let seg_gap = 4.0f32;
        let seg_w = ((inner_w - 2.0 * seg_pad - 3.0 * seg_gap) / 4.0).floor();
        let seg_h = tab_h - 2.0 * seg_pad;
        let tabs = [
            (WallpaperTab::Wallpapers, format!("Wallpapers ({})", self.wallpapers.len())),
            (WallpaperTab::Colors, "Colors & Glass".to_string()),
            (WallpaperTab::Layout, "Layout & Font".to_string()),
            (WallpaperTab::Widgets, "Widgets".to_string()),
        ];
        for (ti, (tab_val, lbl)) in tabs.iter().enumerate() {
            let bx = pad_x + seg_pad + (ti as f32) * (seg_w + seg_gap);
            let by = tab_y + seg_pad;
            let hidx = self.hits.len();
            let hov = self.hover_hit == Some(hidx);
            let act = self.wp_tab == *tab_val;
            if act {
                canvas.fill_rounded_rect(bx, by, seg_w, seg_h, 7.0, theme.active_bg);
            } else if hov {
                canvas.fill_rounded_rect(bx, by, seg_w, seg_h, 7.0, theme.hover_btn);
            }
            let fg = if act {
                theme.fg_dark
            } else if hov {
                theme.fg_main
            } else {
                theme.fg_soft
            };
            canvas.draw_text_center(text, lbl, bx + seg_w * 0.5, by + seg_h * 0.5, 11.5, fg, None);
            self.hits.push(MenuHit {
                x: bx,
                y: by,
                w: seg_w,
                h: seg_h,
                list_idx: None,
                action: MenuHitAction::SetWallpaperTab(*tab_val),
            });
        }

        match self.wp_tab {
            WallpaperTab::Wallpapers => {
                let folder_y = body_y;
                let reset_w = 26.0f32;
                let reset_gap = 6.0f32;
                let btn_w = if self.wp_dir_custom {
                    inner_w - reset_w - reset_gap
                } else {
                    inner_w
                };
                let f_hit_idx = self.hits.len();
                let f_hov = self.hover_hit == Some(f_hit_idx);
                canvas.fill_rounded_rect(
                    pad_x,
                    folder_y,
                    btn_w,
                    folder_h,
                    8.0,
                    if f_hov { theme.hover_btn } else { theme.popover },
                );
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(
                        pad_x,
                        folder_y,
                        btn_w,
                        folder_h,
                        8.0,
                        1.0,
                        if f_hov { theme.scrollbar_hover } else { theme.border },
                    );
                }
                draw_icon(
                    &mut canvas,
                    UiIcon::Folder,
                    pad_x + 15.0,
                    folder_y + folder_h * 0.5,
                    12.5,
                    if f_hov { theme.fg_main } else { theme.fg_icon },
                );
                let action_lbl = "Choose Folder";
                let action_w = text.measure_width(action_lbl, 11.5);
                let max_dir_w = (btn_w - 30.0 - action_w - 18.0).max(60.0);
                canvas.draw_text_left(
                    text,
                    &self.wp_dir_label,
                    pad_x + 28.0,
                    folder_y + folder_h * 0.5,
                    11.5,
                    if f_hov { theme.fg_main } else { theme.fg_soft },
                    Some(max_dir_w),
                );
                canvas.draw_text_right(
                    text,
                    action_lbl,
                    pad_x + btn_w - 10.0,
                    folder_y + folder_h * 0.5,
                    11.5,
                    if f_hov { theme.fg_main } else { theme.active_bg },
                );
                self.hits.push(MenuHit {
                    x: pad_x,
                    y: folder_y,
                    w: btn_w,
                    h: folder_h,
                    list_idx: None,
                    action: MenuHitAction::PickWallpaperDir,
                });

                if self.wp_dir_custom {
                    let rx = pad_x + btn_w + reset_gap;
                    let r_idx = self.hits.len();
                    let r_hov = self.hover_hit == Some(r_idx);
                    canvas.fill_rounded_rect(
                        rx,
                        folder_y,
                        reset_w,
                        folder_h,
                        8.0,
                        if r_hov { theme.hover_btn } else { theme.popover },
                    );
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(
                            rx,
                            folder_y,
                            reset_w,
                            folder_h,
                            8.0,
                            1.0,
                            if r_hov { theme.scrollbar_hover } else { theme.border },
                        );
                    }
                    canvas.draw_text_center(
                        text,
                        "×",
                        rx + reset_w * 0.5,
                        folder_y + folder_h * 0.5,
                        13.5,
                        if r_hov { theme.fg_main } else { theme.fg_soft },
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: rx,
                        y: folder_y,
                        w: reset_w,
                        h: folder_h,
                        list_idx: None,
                        action: MenuHitAction::ResetWallpaperDir,
                    });
                }

                if has_svg_tint {
                    canvas.fill_rounded_rect(pad_x, tint_y, inner_w, tint_h, 8.0, theme.dialog);
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(pad_x, tint_y, inner_w, tint_h, 8.0, 1.0, theme.border);
                    }
                    canvas.draw_text_left(
                        text,
                        "SVG Tint",
                        pad_x + 10.0,
                        tint_y + tint_h * 0.5,
                        11.5,
                        theme.fg_soft,
                        None,
                    );

                    let orig_x = pad_x + 80.0;
                    let orig_y = tint_y + 5.0;
                    let orig_w = 38.0f32;
                    let orig_h = 20.0f32;
                    let o_hit = self.hits.len();
                    let o_hov = self.hover_hit == Some(o_hit);
                    let o_act = !self.svg_tint.active;
                    canvas.fill_rounded_rect(
                        orig_x,
                        orig_y,
                        orig_w,
                        orig_h,
                        6.0,
                        if o_act {
                            theme.active_bg
                        } else if o_hov {
                            theme.hover_btn
                        } else {
                            theme.popover
                        },
                    );
                    canvas.draw_text_center(
                        text,
                        "Orig",
                        orig_x + orig_w * 0.5,
                        orig_y + orig_h * 0.5,
                        11.0,
                        if o_act {
                            theme.fg_dark
                        } else if o_hov {
                            theme.fg_main
                        } else {
                            theme.fg_soft
                        },
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: orig_x,
                        y: orig_y,
                        w: orig_w,
                        h: orig_h,
                        list_idx: None,
                        action: MenuHitAction::ResetSvgTint,
                    });

                    let svg_presets: [(u16, u8, Rgba); 7] = [
                        (0, 0, Rgba::new(0x78, 0x7d, 0x86, 255)),
                        (212, 72, hls_to_rgba(212.0, 0.56, 0.72, 255)),
                        (192, 76, hls_to_rgba(192.0, 0.54, 0.76, 255)),
                        (156, 72, hls_to_rgba(156.0, 0.50, 0.66, 255)),
                        (30, 78, hls_to_rgba(30.0, 0.56, 0.78, 255)),
                        (344, 76, hls_to_rgba(344.0, 0.58, 0.72, 255)),
                        (272, 72, hls_to_rgba(272.0, 0.58, 0.70, 255)),
                    ];
                    let dots_x0 = orig_x + orig_w + 15.0;
                    let tint_cy = tint_y + tint_h * 0.5;
                    for (si, (ph, ps, col)) in svg_presets.iter().enumerate() {
                        let sx = dots_x0 + (si as f32) * 19.0;
                        let hidx = self.hits.len();
                        let hov = self.hover_hit == Some(hidx);
                        let sel = self.svg_tint.active
                            && self.svg_tint.sat == *ps
                            && (*ps == 0 || self.svg_tint.hue == *ph);
                        if sel || hov {
                            let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                            canvas.fill_circle(sx, tint_cy, 8.4, rcol);
                            canvas.fill_circle(sx, tint_cy, 6.8, theme.dialog);
                        }
                        canvas.fill_circle(sx, tint_cy, 5.4, *col);
                        self.hits.push(MenuHit {
                            x: sx - 9.5,
                            y: tint_y + 3.0,
                            w: 19.0,
                            h: 24.0,
                            list_idx: None,
                            action: MenuHitAction::SetSvgTint(*ph, *ps),
                        });
                    }

                    let sh_x = dots_x0 + 7.0 * 19.0 + 4.0;
                    let sh_w = (pad_x + inner_w) - sh_x - 10.0;
                    let segs = 48usize;
                    let seg_w = sh_w / (segs as f32);
                    for si in 0..segs {
                        let deg = (si as f32 / segs as f32) * 360.0;
                        let col = hls_to_rgba(deg, 0.55, 0.78, 255);
                        canvas.fill_rect(sh_x + (si as f32) * seg_w, tint_cy - 3.5, seg_w + 0.6, 7.0, col);
                    }
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(sh_x, tint_cy - 3.5, sh_w, 7.0, 3.5, 1.0, theme.border_strong);
                    }
                    let sh_frac = (self.svg_tint.hue.min(360) as f32) / 360.0;
                    let sh_kx = sh_x + sh_frac * sh_w;
                    let sh_kcol = if self.svg_tint.active && self.svg_tint.sat == 0 {
                        Rgba::new(0x78, 0x7d, 0x86, 255)
                    } else {
                        hls_to_rgba(self.svg_tint.hue as f32, 0.58, 0.74, 255)
                    };
                    canvas.fill_circle(sh_kx, tint_cy, 7.0, theme.fg_main);
                    canvas.fill_circle(sh_kx, tint_cy, 5.0, sh_kcol);
                    self.svg_hue_slider = Some(SliderRect {
                        x: sh_x - 6.0,
                        y: tint_y + 3.0,
                        w: sh_w + 12.0,
                        h: 24.0,
                    });
                }

                self.draw_search_box(&mut canvas, text, pad_x, search_y, inner_w, "Wallpaper suchen…", theme);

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
                    let is_act = !self.current_wp.is_empty()
                        && (item.path == self.current_wp
                            || (self.svg_tint.active
                                && (item.path == self.svg_tint.source_path
                                    || find_svg_source_for_wallpaper(&item.path, &self.svg_tint)
                                        .as_deref()
                                        == Some(self.svg_tint.source_path.as_str()))));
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
                    if is_act || highlighted || self.shell_config.inner_border {
                        view.stroke_rounded_rect(x, ry, cell_w, thumb_h, 9.0, bd_w, bd_col);
                    }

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
                    view.draw_text_center(text, "No wallpapers found", w * 0.5, 40.0, 12.0, theme.fg_muted, None);
                }

                canvas.blit_canvas(0.0, view_top, &view);
                self.draw_scrollbar(&mut canvas, w, view_top, view_h, content_h, theme);
            }
            WallpaperTab::Colors => {
                let in_x = pad_x + 12.0;
                let in_w = inner_w - 24.0;
                let half_w = ((in_w - 16.0) * 0.5).floor();
                let col2_x = in_x + half_w + 16.0;

                // Card 1: COLOR (y = 86, h = 126)
                let c1_y = body_y;
                let c1_h = 126.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c1_y, inner_w, c1_h, "COLOR", theme, card_bd);

                let tonal_on = self.shell_config.tonal_from_wallpaper;
                let tw = 178.0f32;
                let tx = pad_x + inner_w - 12.0 - tw;
                let ty = c1_y + 6.0;
                let thidx = self.hits.len();
                let thov = self.hover_hit == Some(thidx);
                canvas.fill_rounded_rect(
                    tx,
                    ty,
                    tw,
                    22.0,
                    6.0,
                    if tonal_on { theme.elevated } else if thov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_left(text, "Source:", tx + 8.0, ty + 11.0, 11.0, theme.fg_soft, None);
                canvas.draw_text_right(
                    text,
                    if tonal_on { "Wallpaper" } else { "Custom Color" },
                    tx + tw - 8.0,
                    ty + 11.0,
                    11.0,
                    if tonal_on { theme.active_bg } else { theme.fg_main },
                );
                self.hits.push(MenuHit {
                    x: tx,
                    y: ty,
                    w: tw,
                    h: 22.0,
                    list_idx: None,
                    action: MenuHitAction::ToggleTonalWallpaper,
                });

                // Presets (Black, Gray, White + 6 hues) + Hue Rainbow
                let row_hue_y = c1_y + 38.0;
                let row_hue_cy = row_hue_y + 12.0;
                let presets: [(u16, u8, i8, Rgba); 9] = [
                    (0, 0, -100, Rgba::new(0x0a, 0x0a, 0x0a, 255)),
                    (0, 0, 0, Rgba::new(0x70, 0x70, 0x70, 255)),
                    (0, 0, 100, Rgba::new(0xf2, 0xf2, 0xf2, 255)),
                    (212, 70, 0, hls_to_rgba(212.0, 0.56, 0.72, 255)),
                    (275, 65, 0, hls_to_rgba(275.0, 0.58, 0.68, 255)),
                    (338, 65, 0, hls_to_rgba(338.0, 0.58, 0.70, 255)),
                    (32, 75, 0, hls_to_rgba(32.0, 0.56, 0.76, 255)),
                    (152, 62, 0, hls_to_rgba(152.0, 0.50, 0.64, 255)),
                    (184, 68, 0, hls_to_rgba(184.0, 0.50, 0.68, 255)),
                ];
                for (si, (ph, ps, pbt, col)) in presets.iter().enumerate() {
                    let sx = in_x + 9.0 + (si as f32) * 19.0;
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let sel = !tonal_on
                        && self.shell_config.custom_sat == *ps
                        && self.shell_config.bar_tone == *pbt
                        && (*ps == 0 || self.shell_config.custom_hue == *ph);
                    if sel || hov {
                        let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                        canvas.fill_circle(sx, row_hue_cy, 8.6, rcol);
                        canvas.fill_circle(sx, row_hue_cy, 7.0, theme.dialog);
                    }
                    canvas.fill_circle(sx, row_hue_cy, 5.6, *col);
                    self.hits.push(MenuHit {
                        x: sx - 9.5,
                        y: row_hue_y,
                        w: 19.0,
                        h: 24.0,
                        list_idx: None,
                        action: MenuHitAction::SelectColorPreset(*ph, *ps, *pbt),
                    });
                }

                let hue_x = in_x + 9.0 * 19.0 + 10.0;
                let hue_w = (in_x + in_w) - hue_x - 4.0;
                let segs = 48usize;
                let seg_w = hue_w / (segs as f32);
                for si in 0..segs {
                    let deg = (si as f32 / segs as f32) * 360.0;
                    let col = hls_to_rgba(deg, 0.55, 0.78, 255);
                    canvas.fill_rect(hue_x + (si as f32) * seg_w, row_hue_cy - 3.5, seg_w + 0.6, 7.0, col);
                }
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(hue_x, row_hue_cy - 3.5, hue_w, 7.0, 3.5, 1.0, theme.border_strong);
                }
                let h_frac = (self.shell_config.custom_hue.min(360) as f32) / 360.0;
                let h_kx = hue_x + h_frac * hue_w;
                let h_kcol = hls_to_rgba(
                    self.shell_config.custom_hue as f32,
                    0.58,
                    (self.shell_config.custom_sat as f32 / 100.0).clamp(0.15, 0.90),
                    255,
                );
                canvas.fill_circle(h_kx, row_hue_cy, 7.0, theme.fg_main);
                canvas.fill_circle(h_kx, row_hue_cy, 5.0, h_kcol);
                self.hue_slider = Some(SliderRect {
                    x: hue_x - 6.0,
                    y: row_hue_y,
                    w: hue_w + 12.0,
                    h: 24.0,
                });

                let sat_pct = self.shell_config.custom_sat.min(100);
                let sat_lbl = if tonal_on {
                    format!("{sat_pct}% (Auto)")
                } else {
                    format!("{sat_pct}%")
                };
                self.sat_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c1_y + 74.0,
                    half_w,
                    "Color Intensity",
                    &sat_lbl,
                    (sat_pct as f32) / 100.0,
                    !tonal_on,
                    theme,
                ));

                let bt = self.shell_config.bar_tone.clamp(-100, 100);
                let bt_lbl = if bt <= -100 {
                    "Black".to_string()
                } else if bt >= 100 {
                    "White".to_string()
                } else if bt > 0 {
                    format!("+{bt}%")
                } else {
                    format!("{bt}%")
                };
                let bt_frac = ((bt as f32) + 100.0) / 200.0;
                let bt_mid_x = col2_x + 4.0 + (half_w - 8.0) * 0.5;
                canvas.fill_rect(bt_mid_x - 0.5, c1_y + 74.0 + 21.0, 1.0, 8.0, theme.fg_muted);
                self.bar_tone_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    col2_x,
                    c1_y + 74.0,
                    half_w,
                    "Bar Tone",
                    &bt_lbl,
                    bt_frac,
                    true,
                    theme,
                ));

                // Card 2: SURFACES & TRANSPARENCY (y = 222, h = 196)
                let c2_y = c1_y + c1_h + 10.0;
                let c2_h = 196.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c2_y, inner_w, c2_h, "SURFACES & TRANSPARENCY", theme, card_bd);

                let op_pct = self.shell_config.bar_opacity.min(100);
                self.opacity_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c2_y + 26.0,
                    half_w,
                    "Background",
                    &format!("{op_pct}%"),
                    (op_pct as f32) / 100.0,
                    true,
                    theme,
                ));

                let wop_pct = self.shell_config.widget_opacity.min(100);
                self.widget_opacity_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    col2_x,
                    c2_y + 26.0,
                    half_w,
                    "Widget Opacity",
                    &format!("{wop_pct}%"),
                    (wop_pct as f32) / 100.0,
                    true,
                    theme,
                ));

                let wt_row_y = c2_y + 68.0;
                let wt = self.shell_config.widget_tone.clamp(-100, 100);
                let black_on = wt <= -100;
                let white_on = wt >= 100;
                let wt_lbl = if black_on {
                    "Black".to_string()
                } else if white_on {
                    "White".to_string()
                } else if wt > 0 {
                    format!("+{wt}%")
                } else {
                    format!("{wt}%")
                };
                let wt_frac = ((wt as f32) + 100.0) / 200.0;
                let side_btn_w = 88.0f32;
                let side_btn_h = 26.0f32;
                let side_slider_w = in_w - side_btn_w - 10.0;
                // Subtle center 0% tick behind the slider
                let mid_x = in_x + 4.0 + (side_slider_w - 8.0) * 0.5;
                canvas.fill_rect(mid_x - 0.5, wt_row_y + 21.0, 1.0, 8.0, theme.fg_muted);
                self.widget_tone_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    wt_row_y,
                    side_slider_w,
                    "Widget Tone",
                    &wt_lbl,
                    wt_frac,
                    true,
                    theme,
                ));

                let win_row_y = c2_y + 110.0;
                let win_blur_on_c2 = self.shell_config.window_blur_enabled;
                let sync_on = self.shell_config.window_sync_bar;
                let win_op_val = if !win_blur_on_c2 {
                    100
                } else if sync_on {
                    op_pct
                } else {
                    self.shell_config.window_opacity.min(100)
                };
                let win_op_lbl = if !win_blur_on_c2 {
                    "Off (100%)".to_string()
                } else if sync_on {
                    format!("{win_op_val}% (Sync)")
                } else {
                    format!("{win_op_val}%")
                };
                self.window_opacity_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    win_row_y,
                    side_slider_w,
                    "Window Opacity",
                    &win_op_lbl,
                    (win_op_val as f32) / 100.0,
                    win_blur_on_c2,
                    theme,
                ));

                let side_btn_x = in_x + in_w - side_btn_w;
                for (bx, by, bw, blabel, bfont, bactive, bact) in [
                    (side_btn_x, wt_row_y + 10.0, 48.0f32, "Black", 10.5f32, black_on, MenuHitAction::ToggleWidgetBlack),
                    (side_btn_x + 52.0, wt_row_y + 10.0, 36.0, "White", 10.5, white_on, MenuHitAction::ToggleWidgetWhite),
                    (side_btn_x, win_row_y + 10.0, side_btn_w, "Sync Bar", 11.5, sync_on, MenuHitAction::ToggleWindowSyncBar),
                ] {
                    let bidx = self.hits.len();
                    let bhov = self.hover_hit == Some(bidx);
                    let bbg = if bactive {
                        theme.active_bg
                    } else if bhov {
                        theme.hover_btn
                    } else {
                        theme.popover
                    };
                    let bfg = if bactive { theme.fg_dark } else { theme.fg_soft };
                    canvas.fill_rounded_rect(bx, by, bw, side_btn_h, 7.0, bbg);
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(bx, by, bw, side_btn_h, 7.0, 1.0, theme.border);
                    }
                    canvas.draw_text_center(
                        text,
                        blabel,
                        bx + bw * 0.5,
                        by + side_btn_h * 0.5,
                        bfont,
                        bfg,
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: bx,
                        y: by,
                        w: bw,
                        h: side_btn_h,
                        list_idx: None,
                        action: bact,
                    });
                }

                let wd_row_y = c2_y + 152.0;
                let wd_pct = self.shell_config.wallpaper_dim.min(85);
                let wd_lbl = if wd_pct == 0 {
                    "Off".to_string()
                } else {
                    format!("{wd_pct}%")
                };
                self.wallpaper_dim_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    wd_row_y,
                    in_w,
                    "Dim Wallpaper",
                    &wd_lbl,
                    (wd_pct as f32) / 85.0,
                    true,
                    theme,
                ));

                // Card 3: EFFECTS & BORDERS (y = 428, h = 146)
                let c3_y = c2_y + c2_h + 10.0;
                let c3_h = (total_h as f32) - pad_y - c3_y; // 146.0
                Self::draw_section_card(&mut canvas, text, pad_x, c3_y, inner_w, c3_h, "EFFECTS & BORDERS", theme, card_bd);

                let blur_on = self.shell_config.blur_enabled;
                let win_blur_on = self.shell_config.window_blur_enabled;
                let border_on = self.shell_config.overlay_border;
                let inner_on = self.shell_config.inner_border;
                let tog_y = c3_y + 28.0;
                let tog_h = 28.0f32;
                let tog_gap = 6.0f32;
                let tog_w = ((in_w - 3.0 * tog_gap) / 4.0).floor();
                for (ti, (label, badge, active, act)) in [
                    (
                        "Bar Blur",
                        if blur_on { "On" } else { "Off" },
                        blur_on,
                        MenuHitAction::ToggleBlur,
                    ),
                    (
                        "Window",
                        if win_blur_on { "On" } else { "Off" },
                        win_blur_on,
                        MenuHitAction::ToggleWindowBlur,
                    ),
                    (
                        "Outer",
                        if border_on { "On" } else { "Off" },
                        border_on,
                        MenuHitAction::ToggleOverlayBorder,
                    ),
                    (
                        "Inner",
                        if inner_on { "On" } else { "Off" },
                        inner_on,
                        MenuHitAction::ToggleInnerBorder,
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
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(
                            bx,
                            tog_y,
                            tog_w,
                            tog_h,
                            7.0,
                            1.0,
                            if active { theme.border_focus } else { theme.border_strong },
                        );
                    }
                    canvas.draw_text_left(text, label, bx + 8.0, tog_y + tog_h * 0.5, 11.5, theme.fg_main, None);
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

                let any_blur = blur_on || win_blur_on;
                let bl_str = self.shell_config.blur_strength.clamp(1, 15);
                let bl_lbl = if any_blur { format!("{bl_str} px") } else { "Off".to_string() };
                self.blur_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c3_y + 64.0,
                    in_w,
                    "Blur Strength",
                    &bl_lbl,
                    ((bl_str - 1) as f32) / 14.0,
                    any_blur,
                    theme,
                ));

                // Border Color row
                let bc_y = c3_y + 108.0;
                let bc_cy = bc_y + 12.0;
                canvas.draw_text_left(
                    text,
                    "Border Color",
                    in_x + 2.0,
                    bc_cy,
                    12.0,
                    if border_on || inner_on { theme.fg_soft } else { theme.fg_muted },
                    None,
                );
                let auto_x = in_x + 92.0;
                let auto_w = 46.0f32;
                let auto_on = !self.shell_config.border_custom_color;
                let aidx = self.hits.len();
                let ahov = self.hover_hit == Some(aidx);
                canvas.fill_rounded_rect(
                    auto_x,
                    bc_y + 1.0,
                    auto_w,
                    22.0,
                    6.0,
                    if auto_on { theme.active_bg } else if ahov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_center(
                    text,
                    "Auto",
                    auto_x + auto_w * 0.5,
                    bc_cy,
                    11.0,
                    if auto_on { theme.fg_dark } else { theme.fg_soft },
                    None,
                );
                self.hits.push(MenuHit {
                    x: auto_x,
                    y: bc_y + 1.0,
                    w: auto_w,
                    h: 22.0,
                    list_idx: None,
                    action: MenuHitAction::SetBorderColorAuto,
                });

                let bpresets: [(u16, u8, Rgba); 7] = [
                    (360, 0, Rgba::new(0xec, 0xec, 0xec, 255)),
                    (0, 0, Rgba::new(0x76, 0x76, 0x76, 255)),
                    (212, 75, hls_to_rgba(212.0, 0.58, 0.78, 255)),
                    (275, 70, hls_to_rgba(275.0, 0.60, 0.72, 255)),
                    (338, 72, hls_to_rgba(338.0, 0.60, 0.74, 255)),
                    (34, 78, hls_to_rgba(34.0, 0.58, 0.80, 255)),
                    (152, 68, hls_to_rgba(152.0, 0.54, 0.70, 255)),
                ];
                let mut bp_x = auto_x + auto_w + 14.0;
                for (bh, bs, col) in bpresets {
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let sel = self.shell_config.border_custom_color
                        && self.shell_config.border_sat == bs
                        && self.shell_config.border_hue == bh;
                    if sel || hov {
                        let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                        canvas.fill_circle(bp_x, bc_cy, 8.6, rcol);
                        canvas.fill_circle(bp_x, bc_cy, 7.0, theme.dialog);
                    }
                    canvas.fill_circle(bp_x, bc_cy, 5.6, col);
                    self.hits.push(MenuHit {
                        x: bp_x - 10.0,
                        y: bc_y,
                        w: 20.0,
                        h: 24.0,
                        list_idx: None,
                        action: MenuHitAction::SelectBorderColorPreset(bh, bs),
                    });
                    bp_x += 20.0;
                }

                let bhue_x = bp_x + 4.0;
                let bhue_w = ((in_x + in_w) - bhue_x - 4.0).max(60.0);
                let b_seg_w = bhue_w / 40.0;
                for si in 0..40usize {
                    let deg = (si as f32 / 40.0) * 360.0;
                    let col = hls_to_rgba(deg, 0.56, 0.80, 255);
                    canvas.fill_rect(bhue_x + (si as f32) * b_seg_w, bc_cy - 3.5, b_seg_w + 0.6, 7.0, col);
                }
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(bhue_x, bc_cy - 3.5, bhue_w, 7.0, 3.5, 1.0, theme.border_strong);
                }
                let bh_frac = (self.shell_config.border_hue.min(360) as f32) / 360.0;
                let bh_kx = bhue_x + bh_frac * bhue_w;
                let bh_kcol = if !self.shell_config.border_custom_color || self.shell_config.border_sat <= 2 {
                    theme.border
                } else {
                    hls_to_rgba(self.shell_config.border_hue as f32, 0.58, 0.80, 255)
                };
                canvas.fill_circle(bh_kx, bc_cy, 6.8, theme.fg_main);
                canvas.fill_circle(bh_kx, bc_cy, 4.8, bh_kcol);
                self.border_hue_slider = Some(SliderRect {
                    x: bhue_x - 6.0,
                    y: bc_y,
                    w: bhue_w + 12.0,
                    h: 24.0,
                });

                // Folder Color (Places & Desktop accent) row
                let fc_y = c3_y + 140.0;
                let fc_cy = fc_y + 12.0;
                canvas.draw_text_left(text, "Folder Color", in_x + 2.0, fc_cy, 12.0, theme.fg_soft, None);
                let orig_on = !self.shell_config.folder_accent_custom && !self.shell_config.folder_accent_from_wallpaper;
                let wall_on = self.shell_config.folder_accent_from_wallpaper;
                let f_btn_w = 40.0f32;
                let f_oidx = self.hits.len();
                let f_ohov = self.hover_hit == Some(f_oidx);
                canvas.fill_rounded_rect(
                    auto_x,
                    fc_y + 1.0,
                    f_btn_w,
                    22.0,
                    6.0,
                    if orig_on { theme.active_bg } else if f_ohov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_center(
                    text,
                    "Orig",
                    auto_x + f_btn_w * 0.5,
                    fc_cy,
                    11.0,
                    if orig_on { theme.fg_dark } else { theme.fg_soft },
                    None,
                );
                self.hits.push(MenuHit {
                    x: auto_x,
                    y: fc_y + 1.0,
                    w: f_btn_w,
                    h: 22.0,
                    list_idx: None,
                    action: MenuHitAction::SetFolderAccentOrig,
                });

                let wall_x = auto_x + f_btn_w + 4.0;
                let f_widx = self.hits.len();
                let f_whov = self.hover_hit == Some(f_widx);
                canvas.fill_rounded_rect(
                    wall_x,
                    fc_y + 1.0,
                    f_btn_w,
                    22.0,
                    6.0,
                    if wall_on { theme.active_bg } else if f_whov { theme.hover_btn } else { theme.popover },
                );
                canvas.draw_text_center(
                    text,
                    "Wall",
                    wall_x + f_btn_w * 0.5,
                    fc_cy,
                    11.0,
                    if wall_on { theme.fg_dark } else { theme.fg_soft },
                    None,
                );
                self.hits.push(MenuHit {
                    x: wall_x,
                    y: fc_y + 1.0,
                    w: f_btn_w,
                    h: 22.0,
                    list_idx: None,
                    action: MenuHitAction::SetFolderAccentWallpaper,
                });

                let mut fp_x = wall_x + f_btn_w + 14.0;
                for (fh, fs, col) in bpresets {
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let sel = self.shell_config.folder_accent_custom
                        && !self.shell_config.folder_accent_from_wallpaper
                        && self.shell_config.folder_accent_sat == fs
                        && self.shell_config.folder_accent_hue == fh;
                    if sel || hov {
                        let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                        canvas.fill_circle(fp_x, fc_cy, 8.6, rcol);
                        canvas.fill_circle(fp_x, fc_cy, 7.0, theme.dialog);
                    }
                    canvas.fill_circle(fp_x, fc_cy, 5.6, col);
                    self.hits.push(MenuHit {
                        x: fp_x - 10.0,
                        y: fc_y,
                        w: 20.0,
                        h: 24.0,
                        list_idx: None,
                        action: MenuHitAction::SelectFolderAccentPreset(fh, fs),
                    });
                    fp_x += 20.0;
                }

                let fhue_x = fp_x + 4.0;
                let fhue_w = ((in_x + in_w) - fhue_x - 4.0).max(60.0);
                let f_seg_w = fhue_w / 40.0;
                for si in 0..40usize {
                    let deg = (si as f32 / 40.0) * 360.0;
                    let col = hls_to_rgba(deg, 0.56, 0.80, 255);
                    canvas.fill_rect(fhue_x + (si as f32) * f_seg_w, fc_cy - 3.5, f_seg_w + 0.6, 7.0, col);
                }
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(fhue_x, fc_cy - 3.5, fhue_w, 7.0, 3.5, 1.0, theme.border_strong);
                }
                let wp_hs = if wall_on {
                    crate::theme::cached_wallpaper_tonal_hs(&self.current_wp)
                } else {
                    None
                };
                let (fh_val, fh_kcol) = if let Some((wh, ws)) = wp_hs {
                    let kc = if ws <= 2 {
                        Rgba::new(0x76, 0x76, 0x76, 255)
                    } else {
                        hls_to_rgba(wh as f32, 0.56, 0.80, 255)
                    };
                    (wh, kc)
                } else if wall_on {
                    (
                        self.shell_config.folder_accent_hue,
                        hls_to_rgba(self.shell_config.folder_accent_hue as f32, 0.56, 0.80, 255),
                    )
                } else if !self.shell_config.folder_accent_custom {
                    (
                        self.shell_config.folder_accent_hue,
                        hls_to_rgba(212.0, 0.54, 0.85, 255),
                    )
                } else if self.shell_config.folder_accent_sat <= 2 {
                    let kc = if self.shell_config.folder_accent_hue >= 180 {
                        Rgba::new(0xec, 0xec, 0xec, 255)
                    } else {
                        Rgba::new(0x76, 0x76, 0x76, 255)
                    };
                    (self.shell_config.folder_accent_hue, kc)
                } else {
                    (
                        self.shell_config.folder_accent_hue,
                        hls_to_rgba(self.shell_config.folder_accent_hue as f32, 0.56, 0.80, 255),
                    )
                };
                let fh_frac = (fh_val.min(360) as f32) / 360.0;
                let fh_kx = fhue_x + fh_frac * fhue_w;
                canvas.fill_circle(fh_kx, fc_cy, 6.8, theme.fg_main);
                canvas.fill_circle(fh_kx, fc_cy, 4.8, fh_kcol);
                self.folder_accent_hue_slider = Some(SliderRect {
                    x: fhue_x - 6.0,
                    y: fc_y,
                    w: fhue_w + 12.0,
                    h: 24.0,
                });
            }
            WallpaperTab::Layout => {
                let in_x = pad_x + 12.0;
                let in_w = inner_w - 24.0;
                let tri_gap = 10.0f32;
                let tri_w = ((in_w - 2.0 * tri_gap) / 3.0).floor();

                // Card 1: FONT & ICONS (y = 86, h = 192)
                let c1_y = body_y;
                let c1_h = 192.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c1_y, inner_w, c1_h, "FONT & ICONS", theme, card_bd);

                let fs_pct = self.shell_config.font_scale.clamp(85, 130);
                self.font_scale_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c1_y + 24.0,
                    tri_w,
                    "Font Size",
                    &format!("{fs_pct}%"),
                    ((fs_pct - 85) as f32) / 45.0,
                    true,
                    theme,
                ));

                let is_pct = self.shell_config.icon_scale.clamp(75, 135);
                self.icon_scale_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + tri_w + tri_gap,
                    c1_y + 24.0,
                    tri_w,
                    "UI Icons",
                    &format!("{is_pct}%"),
                    ((is_pct - 75) as f32) / 60.0,
                    true,
                    theme,
                ));

                let ais_pct = self.shell_config.app_icon_scale.clamp(60, 140);
                self.app_icon_scale_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + 2.0 * (tri_w + tri_gap),
                    c1_y + 24.0,
                    tri_w,
                    "App Icons",
                    &format!("{ais_pct}%"),
                    ((ais_pct - 60) as f32) / 80.0,
                    true,
                    theme,
                ));

                let fw_cur = match self.shell_config.font_weight {
                    0..=349 => 300u16,
                    350..=449 => 400,
                    450..=549 => 500,
                    550..=649 => 600,
                    _ => 700,
                };
                let fw_name = match fw_cur {
                    300 => "Light · 300",
                    400 => "Regular · 400",
                    500 => "Medium · 500",
                    600 => "SemiBold · 600",
                    _ => "Bold · 700",
                };
                canvas.draw_text_left(text, "Font Weight", in_x + 2.0, c1_y + 72.0, 12.0, theme.fg_soft, None);
                canvas.draw_text_right(text, fw_name, in_x + in_w - 2.0, c1_y + 72.0, 11.5, theme.fg_muted);

                let fw_y = c1_y + 88.0;
                let fw_h = 26.0f32;
                let fw_gap = 6.0f32;
                let fw_w = ((in_w - 4.0 * fw_gap) / 5.0).floor();
                for (fi, (lbl, wval)) in [
                    ("Light", 300u16),
                    ("Regular", 400),
                    ("Medium", 500),
                    ("SemiBold", 600),
                    ("Bold", 700),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = in_x + (fi as f32) * (fw_w + fw_gap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let act = fw_cur == wval;
                    let cbg = if act {
                        theme.active_bg
                    } else if hov {
                        theme.hover_btn
                    } else {
                        theme.popover
                    };
                    let cfg = if act { theme.fg_dark } else { theme.fg_soft };
                    canvas.fill_rounded_rect(bx, fw_y, fw_w, fw_h, 7.0, cbg);
                    canvas.draw_text_center(text, lbl, bx + fw_w * 0.5, fw_y + fw_h * 0.5, 11.5, cfg, None);
                    self.hits.push(MenuHit {
                        x: bx,
                        y: fw_y,
                        w: fw_w,
                        h: fw_h,
                        list_idx: None,
                        action: MenuHitAction::SetFontWeight(wval),
                    });
                }

                // Text Primary & Text Muted color rows (rendered via shared loop)
                let main_presets: [(u16, u8, u8); 7] = [
                    (0, 0, 100),
                    (0, 0, 8),
                    (0, 0, 84),
                    (38, 45, 92),
                    (210, 75, 88),
                    (272, 70, 88),
                    (154, 62, 86),
                ];
                let muted_presets: [(u16, u8, u8); 7] = [
                    (0, 0, 74),
                    (0, 0, 58),
                    (0, 0, 32),
                    (212, 34, 66),
                    (272, 30, 66),
                    (156, 30, 64),
                    (36, 34, 66),
                ];
                let mut main_slider_out = None;
                let mut muted_slider_out = None;
                let color_rows = [
                    (
                        c1_y + 124.0,
                        "Text Primary",
                        self.shell_config.fg_main_custom,
                        self.shell_config.fg_main_hue,
                        self.shell_config.fg_main_sat,
                        self.shell_config.fg_main_light,
                        0.86f32,
                        0.72f32,
                        theme.fg_main,
                        MenuHitAction::SetFgMainAuto,
                        main_presets,
                        false,
                    ),
                    (
                        c1_y + 156.0,
                        "Text Muted",
                        self.shell_config.fg_muted_custom,
                        self.shell_config.fg_muted_hue,
                        self.shell_config.fg_muted_sat,
                        self.shell_config.fg_muted_light,
                        0.64f32,
                        0.42f32,
                        theme.fg_muted,
                        MenuHitAction::SetFgMutedAuto,
                        muted_presets,
                        true,
                    ),
                ];
                for (ry, rlabel, rcustom, rhue, rsat, rlight, s_l, s_s, fallback_k, auto_act, rpresets, is_muted) in color_rows {
                    let rcy = ry + 12.0;
                    canvas.draw_text_left(text, rlabel, in_x + 2.0, rcy, 11.5, theme.fg_soft, None);
                    let ax = in_x + 92.0;
                    let aw = 46.0f32;
                    let aon = !rcustom;
                    let aidx = self.hits.len();
                    let ahov = self.hover_hit == Some(aidx);
                    canvas.fill_rounded_rect(
                        ax,
                        ry + 1.0,
                        aw,
                        22.0,
                        6.0,
                        if aon { theme.active_bg } else if ahov { theme.hover_btn } else { theme.popover },
                    );
                    canvas.draw_text_center(
                        text,
                        "Auto",
                        ax + aw * 0.5,
                        rcy,
                        11.0,
                        if aon { theme.fg_dark } else { theme.fg_soft },
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: ax,
                        y: ry + 1.0,
                        w: aw,
                        h: 22.0,
                        list_idx: None,
                        action: auto_act,
                    });

                    let mut px = ax + aw + 14.0;
                    for (ph, ps, pl) in rpresets {
                        let hidx = self.hits.len();
                        let hov = self.hover_hit == Some(hidx);
                        let sel = rcustom && rsat == ps && rlight == pl && (ps == 0 || rhue == ph);
                        if sel || hov {
                            let rcol = if sel { theme.active_bg } else { theme.fg_muted };
                            canvas.fill_circle(px, rcy, 8.6, rcol);
                            canvas.fill_circle(px, rcy, 7.0, theme.dialog);
                        }
                        let dot = hls_to_rgba(ph as f32, (pl as f32) / 100.0, (ps as f32) / 100.0, 255);
                        canvas.fill_circle(px, rcy, 5.6, dot);
                        self.hits.push(MenuHit {
                            x: px - 10.0,
                            y: ry,
                            w: 20.0,
                            h: 24.0,
                            list_idx: None,
                            action: if is_muted {
                                MenuHitAction::SelectFgMutedPreset(ph, ps, pl)
                            } else {
                                MenuHitAction::SelectFgMainPreset(ph, ps, pl)
                            },
                        });
                        px += 20.0;
                    }

                    let hx = px + 4.0;
                    let hw = ((in_x + in_w) - hx - 4.0).max(60.0);
                    let seg_w = hw / 40.0;
                    for si in 0..40usize {
                        let deg = (si as f32 / 40.0) * 360.0;
                        let col = hls_to_rgba(deg, s_l, s_s, 255);
                        canvas.fill_rect(hx + (si as f32) * seg_w, rcy - 3.5, seg_w + 0.6, 7.0, col);
                    }
                    if self.shell_config.inner_border {
                        canvas.stroke_rounded_rect(hx, rcy - 3.5, hw, 7.0, 3.5, 1.0, theme.border_strong);
                    }
                    let kx = hx + ((rhue.min(360) as f32) / 360.0) * hw;
                    let kcol = if !rcustom || rsat <= 2 {
                        fallback_k
                    } else {
                        hls_to_rgba(rhue as f32, s_l, s_s, 255)
                    };
                    canvas.fill_circle(kx, rcy, 6.8, theme.fg_main);
                    canvas.fill_circle(kx, rcy, 4.8, kcol);
                    let srect = Some(SliderRect {
                        x: hx - 6.0,
                        y: ry,
                        w: hw + 12.0,
                        h: 24.0,
                    });
                    if is_muted {
                        muted_slider_out = srect;
                    } else {
                        main_slider_out = srect;
                    }
                }
                self.fg_main_hue_slider = main_slider_out;
                self.fg_muted_hue_slider = muted_slider_out;

                // Card 2: BAR & DOCK (y = 286, h = 220)
                let c2_y = c1_y + c1_h + 8.0;
                let c2_h = 220.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c2_y, inner_w, c2_h, "BAR & DOCK", theme, card_bd);

                let tri_gap = 10.0f32;
                let tri_w = ((in_w - 2.0 * tri_gap) / 3.0).floor();
                let dk_sz = self.shell_config.dock_size.clamp(20, 36);
                self.dock_size_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c2_y + 24.0,
                    tri_w,
                    "Dock Size",
                    &format!("{dk_sz} px"),
                    ((dk_sz - 20) as f32) / 16.0,
                    true,
                    theme,
                ));

                let wp_px = self.shell_config.widget_padding.clamp(4, 16);
                self.widget_padding_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + tri_w + tri_gap,
                    c2_y + 24.0,
                    tri_w,
                    "Padding H",
                    &format!("{wp_px} px"),
                    ((wp_px - 4) as f32) / 12.0,
                    true,
                    theme,
                ));

                let wpv_px = self.shell_config.widget_padding_v.clamp(0, 10);
                self.widget_padding_v_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + 2.0 * (tri_w + tri_gap),
                    c2_y + 24.0,
                    tri_w,
                    "Padding V",
                    &format!("{wpv_px} px"),
                    (wpv_px as f32) / 10.0,
                    true,
                    theme,
                ));

                let pos_y = c2_y + 72.0;
                canvas.draw_text_left(text, "Position", in_x + 2.0, pos_y + 14.0, 12.0, theme.fg_soft, None);
                let chips_x = in_x + 92.0;
                let chip_gap = 6.0f32;
                let chip_w = (((in_x + in_w) - chips_x - 3.0 * chip_gap) / 4.0).floor();
                for (ei, (lbl, edge_val)) in [
                    ("Bottom", BarEdge::Bottom),
                    ("Top", BarEdge::Top),
                    ("Left", BarEdge::Left),
                    ("Right", BarEdge::Right),
                ]
                .iter()
                .enumerate()
                {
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
                    canvas.fill_rounded_rect(bx, pos_y, chip_w, 28.0, 7.0, cbg);
                    canvas.draw_text_center(text, lbl, bx + chip_w * 0.5, pos_y + 14.0, 11.5, cfg, None);
                    self.hits.push(MenuHit {
                        x: bx,
                        y: pos_y,
                        w: chip_w,
                        h: 28.0,
                        list_idx: None,
                        action: MenuHitAction::SetBarEdge(*edge_val),
                    });
                }

                let style_y = c2_y + 108.0;
                canvas.draw_text_left(text, "Style", in_x + 2.0, style_y + 14.0, 12.0, theme.fg_soft, None);
                let st_w = (((in_x + in_w) - chips_x - 2.0 * chip_gap) / 3.0).floor();
                for (si, (lbl, st_val)) in [
                    ("Full", BarStyle::Full),
                    ("Floating", BarStyle::Floating),
                    ("Dock", BarStyle::Dock),
                ]
                .iter()
                .enumerate()
                {
                    let bx = chips_x + (si as f32) * (st_w + chip_gap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let act = self.shell_config.bar_style == *st_val;
                    let cbg = if act {
                        theme.active_bg
                    } else if hov {
                        theme.hover_btn
                    } else {
                        theme.popover
                    };
                    let cfg = if act { theme.fg_dark } else { theme.fg_soft };
                    canvas.fill_rounded_rect(bx, style_y, st_w, 28.0, 7.0, cbg);
                    canvas.draw_text_center(text, lbl, bx + st_w * 0.5, style_y + 14.0, 11.5, cfg, None);
                    self.hits.push(MenuHit {
                        x: bx,
                        y: style_y,
                        w: st_w,
                        h: 28.0,
                        list_idx: None,
                        action: MenuHitAction::SetBarStyle(*st_val),
                    });
                }

                let opt_y = c2_y + 144.0;
                canvas.draw_text_left(text, "Options", in_x + 2.0, opt_y + 14.0, 12.0, theme.fg_soft, None);
                let opt_w = (((in_x + in_w) - chips_x - 2.0 * chip_gap) / 3.0).floor();
                for (oi, (lbl, act_on, opt_act)) in [
                    ("Goth Corners", self.shell_config.goth_corners, MenuHitAction::ToggleGothCorners),
                    ("Auto-Hide", self.shell_config.bar_auto_hide, MenuHitAction::ToggleBarAutoHide),
                    ("WS Dividers", self.shell_config.workspace_show_dividers, MenuHitAction::ToggleWorkspaceShowDividers),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = chips_x + (oi as f32) * (opt_w + chip_gap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let cbg = if act_on {
                        theme.active_bg
                    } else if hov {
                        theme.hover_btn
                    } else {
                        theme.popover
                    };
                    let cfg = if act_on { theme.fg_dark } else { theme.fg_soft };
                    canvas.fill_rounded_rect(bx, opt_y, opt_w, 28.0, 7.0, cbg);
                    canvas.draw_text_center(text, lbl, bx + opt_w * 0.5, opt_y + 14.0, 11.5, cfg, None);
                    self.hits.push(MenuHit {
                        x: bx,
                        y: opt_y,
                        w: opt_w,
                        h: 28.0,
                        list_idx: None,
                        action: opt_act,
                    });
                }

                let dock_st_y = c2_y + 180.0;
                canvas.draw_text_left(text, "Dock Icons", in_x + 2.0, dock_st_y + 14.0, 12.0, theme.fg_soft, None);
                for (di, (lbl, d_val)) in [
                    ("Pill", DockIconStyle::Pill),
                    ("Active", DockIconStyle::Active),
                    ("Icon", DockIconStyle::Icon),
                ]
                .iter()
                .enumerate()
                {
                    let bx = chips_x + (di as f32) * (st_w + chip_gap);
                    let hidx = self.hits.len();
                    let hov = self.hover_hit == Some(hidx);
                    let act = self.shell_config.dock_icon_style == *d_val;
                    let cbg = if act {
                        theme.active_bg
                    } else if hov {
                        theme.hover_btn
                    } else {
                        theme.popover
                    };
                    let cfg = if act { theme.fg_dark } else { theme.fg_soft };
                    canvas.fill_rounded_rect(bx, dock_st_y, st_w, 28.0, 7.0, cbg);
                    canvas.draw_text_center(text, lbl, bx + st_w * 0.5, dock_st_y + 14.0, 11.5, cfg, None);
                    self.hits.push(MenuHit {
                        x: bx,
                        y: dock_st_y,
                        w: st_w,
                        h: 28.0,
                        list_idx: None,
                        action: MenuHitAction::SetDockIconStyle(*d_val),
                    });
                }

                // Card 3: WINDOWS & CORNERS (h = 74)
                let c3_y = c2_y + c2_h + 8.0;
                let c3_h = 74.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c3_y, inner_w, c3_h, "WINDOWS & CORNERS", theme, card_bd);

                let quad_gap = 8.0f32;
                let quad_w = ((in_w - 3.0 * quad_gap) / 4.0).floor();
                let gi_px = self.shell_config.window_gap_inner.min(24);
                self.gap_inner_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x,
                    c3_y + 24.0,
                    quad_w,
                    "Inner Gap",
                    &format!("{gi_px} px"),
                    (gi_px as f32) / 24.0,
                    true,
                    theme,
                ));

                let go_px = self.shell_config.window_gap_outer.min(24);
                self.gap_outer_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + quad_w + quad_gap,
                    c3_y + 24.0,
                    quad_w,
                    "Outer Gap",
                    &format!("{go_px} px"),
                    (go_px as f32) / 24.0,
                    true,
                    theme,
                ));

                let br_px = self.shell_config.border_radius.min(24);
                self.border_radius_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + 2.0 * (quad_w + quad_gap),
                    c3_y + 24.0,
                    quad_w,
                    "Corner R",
                    &format!("{br_px} px"),
                    (br_px as f32) / 24.0,
                    true,
                    theme,
                ));

                let dr_px = self.shell_config.dock_icon_radius.min(16);
                let dr_lbl = if dr_px == 0 {
                    "Auto".to_string()
                } else {
                    format!("{dr_px} px")
                };
                self.dock_icon_radius_slider = Some(Self::draw_design_slider(
                    &mut canvas,
                    text,
                    in_x + 3.0 * (quad_w + quad_gap),
                    c3_y + 24.0,
                    quad_w,
                    "Dock R",
                    &dr_lbl,
                    (dr_px as f32) / 16.0,
                    true,
                    theme,
                ));

                // Card 4: PREVIEW
                let c4_y = c3_y + c3_h + 8.0;
                let c4_h = (total_h as f32) - pad_y - c4_y;
                Self::draw_section_card(&mut canvas, text, pad_x, c4_y, inner_w, c4_h, "PREVIEW", theme, card_bd);

                let pv_y = c4_y + 23.0;
                let pv_h = (c4_h - 29.0).max(24.0);
                let anim_w = 88.0f32;
                let pv_w = in_w - anim_w - 6.0;
                let pv_r = ((br_px as f32) * 0.72).min(pv_h * 0.5);
                canvas.fill_rounded_rect(in_x, pv_y, pv_w, pv_h, pv_r, theme.popover);
                if self.shell_config.inner_border {
                    canvas.stroke_rounded_rect(in_x, pv_y, pv_w, pv_h, pv_r, 1.0, theme.border);
                }
                draw_icon(&mut canvas, UiIcon::Wallpaper, in_x + 18.0, pv_y + pv_h * 0.5, 13.5, theme.active_bg);
                let pv_txt = format!("Aa Bb · {} {}", text.ui_family, fw_cur);
                canvas.draw_text_left(
                    text,
                    &pv_txt,
                    in_x + 34.0,
                    pv_y + pv_h * 0.5,
                    12.0,
                    theme.fg_main,
                    Some(pv_w - 170.0),
                );
                let cap = format!("R{br_px} · Gaps {gi_px}×{go_px} px");
                canvas.draw_text_right(
                    text,
                    &cap,
                    in_x + pv_w - 10.0,
                    pv_y + pv_h * 0.5,
                    11.0,
                    theme.fg_muted,
                );

                let anim_x = in_x + pv_w + 6.0;
                let anim_hidx = self.hits.len();
                let anim_hov = self.hover_hit == Some(anim_hidx);
                let anim_on = self.shell_config.wallpaper_anim_enabled;
                let anim_bg = if anim_on {
                    theme.active_bg
                } else if anim_hov {
                    theme.hover_btn
                } else {
                    theme.popover
                };
                let anim_fg = if anim_on { theme.fg_dark } else { theme.fg_soft };
                canvas.fill_rounded_rect(anim_x, pv_y, anim_w, pv_h, pv_r.max(4.0).min(pv_h * 0.5), anim_bg);
                canvas.draw_text_center(text, "Live Anim", anim_x + anim_w * 0.5, pv_y + pv_h * 0.5, 11.0, anim_fg, None);
                self.hits.push(MenuHit {
                    x: anim_x,
                    y: pv_y,
                    w: anim_w,
                    h: pv_h,
                    list_idx: None,
                    action: MenuHitAction::ToggleWallpaperAnim,
                });
            }
            WallpaperTab::Widgets => {
                let in_x = pad_x + 12.0;
                let in_w = inner_w - 24.0;
                let row_h = 32.0f32;
                let row_gap = 6.0f32;
                let show_w = 70.0f32;
                let lbl_w = 84.0f32;
                let chip_h = 24.0f32;

                let bw = &self.shell_config.bar_widgets;
                let fan_badge = if !self.hw_caps.has_fan() {
                    Some("Unavailable")
                } else if !self.hw_caps.has_fan_control {
                    Some("Read-only")
                } else {
                    None
                };
                let sys_rows: [(UiIcon, &str, bool, Option<bool>, &'static str, Option<&str>); 5] = [
                    (UiIcon::Volume, "Audio", bw.show_audio, Some(bw.label_audio), "audio", None),
                    (UiIcon::WifiHigh, "Network", bw.show_network, Some(bw.label_network), "network", None),
                    (
                        UiIcon::BrightnessMid,
                        "Brightness",
                        bw.show_brightness,
                        Some(bw.label_brightness),
                        "brightness",
                        (!self.hw_caps.has_brightness).then_some("Unavailable"),
                    ),
                    (
                        UiIcon::Balanced,
                        "Power Mode",
                        bw.show_powerprofile,
                        Some(bw.label_powerprofile),
                        "powerprofile",
                        (!self.hw_caps.has_power_profiles).then_some("Unavailable"),
                    ),
                    (UiIcon::Fan, "Fan Control", bw.show_fan, Some(bw.label_fan), "fan", fan_badge),
                ];

                let util_rows: [(UiIcon, &str, bool, Option<bool>, &'static str, Option<&str>); 3] = [
                    (UiIcon::Power, "Power Menu", bw.show_power, None, "power", None),
                    (UiIcon::Camera, "Screen Capture", bw.show_capture, None, "capture", None),
                    (UiIcon::Wallpaper, "Design & Wallpaper", bw.show_wallpaper, None, "wallpaper", None),
                ];

                let c1_y = body_y;
                let c1_h = 222.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c1_y, inner_w, c1_h, "SYSTEM & HARDWARE", theme, card_bd);

                let c2_y = c1_y + c1_h + 8.0;
                let c2_h = 146.0f32;
                Self::draw_section_card(&mut canvas, text, pad_x, c2_y, inner_w, c2_h, "SHELL & UTILITIES", theme, card_bd);

                let draw_widget_row = |canvas: &mut Canvas,
                                       text: &mut TextEngine,
                                       hits: &mut Vec<MenuHit>,
                                       hover_hit: Option<usize>,
                                       ry: f32,
                                       ico: UiIcon,
                                       title: &str,
                                       shown: bool,
                                       lbl_opt: Option<bool>,
                                       key: &'static str,
                                       badge: Option<&str>| {
                    canvas.fill_rounded_rect(in_x, ry, in_w, row_h, 8.0, theme.popover);
                    let muted_hw = badge == Some("Unavailable");
                    draw_icon(
                        canvas,
                        ico,
                        in_x + 16.0,
                        ry + row_h * 0.5,
                        13.5,
                        if shown && !muted_hw { theme.fg_main } else { theme.fg_muted },
                    );
                    canvas.draw_text_left(
                        text,
                        title,
                        in_x + 34.0,
                        ry + row_h * 0.5,
                        12.5,
                        if shown && !muted_hw { theme.fg_main } else { theme.fg_muted },
                        Some(in_w - show_w - lbl_w - 130.0),
                    );
                    if let Some(b_txt) = badge {
                        let tw = text.measure_width(title, 12.5);
                        let bx = in_x + 34.0 + tw + 10.0;
                        let bw_tag = text.measure_width(b_txt, 9.5) + 12.0;
                        let by = ry + (row_h - 18.0) * 0.5;
                        canvas.fill_rounded_rect(bx, by, bw_tag, 18.0, 5.0, theme.dialog);
                        canvas.draw_text_center(text, b_txt, bx + bw_tag * 0.5, ry + row_h * 0.5, 9.5, theme.fg_dim, None);
                    }

                    let sx = in_x + in_w - 6.0 - show_w;
                    let sy = ry + (row_h - chip_h) * 0.5;
                    let s_idx = hits.len();
                    let s_hov = hover_hit == Some(s_idx);
                    canvas.fill_rounded_rect(
                        sx,
                        sy,
                        show_w,
                        chip_h,
                        6.0,
                        if shown { theme.active_bg } else if s_hov { theme.hover_btn } else { theme.dialog },
                    );
                    canvas.draw_text_center(
                        text,
                        if shown { "Shown" } else { "Hidden" },
                        sx + show_w * 0.5,
                        sy + chip_h * 0.5,
                        11.0,
                        if shown { theme.fg_dark } else { theme.fg_soft },
                        None,
                    );
                    hits.push(MenuHit {
                        x: sx,
                        y: sy,
                        w: show_w,
                        h: chip_h,
                        list_idx: None,
                        action: MenuHitAction::ToggleWidgetVisible(key),
                    });

                    if let Some(lbl_on) = lbl_opt {
                        let lx = sx - 6.0 - lbl_w;
                        let l_idx = hits.len();
                        let l_hov = hover_hit == Some(l_idx);
                        canvas.fill_rounded_rect(
                            lx,
                            sy,
                            lbl_w,
                            chip_h,
                            6.0,
                            if lbl_on { theme.active_bg } else if l_hov { theme.hover_btn } else { theme.dialog },
                        );
                        canvas.draw_text_center(
                            text,
                            if lbl_on { "Label On" } else { "Icon Only" },
                            lx + lbl_w * 0.5,
                            sy + chip_h * 0.5,
                            11.0,
                            if lbl_on { theme.fg_dark } else { theme.fg_soft },
                            None,
                        );
                        hits.push(MenuHit {
                            x: lx,
                            y: sy,
                            w: lbl_w,
                            h: chip_h,
                            list_idx: None,
                            action: MenuHitAction::ToggleWidgetLabel(key),
                        });
                    }
                };

                let mut ry = c1_y + 28.0;
                for (ico, title, shown, lbl_opt, key, badge) in sys_rows {
                    draw_widget_row(
                        &mut canvas,
                        text,
                        &mut self.hits,
                        self.hover_hit,
                        ry,
                        ico,
                        title,
                        shown,
                        lbl_opt,
                        key,
                        badge,
                    );
                    ry += row_h + row_gap;
                }

                let mut ry2 = c2_y + 28.0;
                for (ico, title, shown, lbl_opt, key, badge) in util_rows {
                    draw_widget_row(
                        &mut canvas,
                        text,
                        &mut self.hits,
                        self.hover_hit,
                        ry2,
                        ico,
                        title,
                        shown,
                        lbl_opt,
                        key,
                        badge,
                    );
                    ry2 += row_h + row_gap;
                }

                let c3_y = c2_y + c2_h + 8.0;
                let c3_h = (total_h as f32) - pad_y - c3_y;
                Self::draw_section_card(&mut canvas, text, pad_x, c3_y, inner_w, c3_h, "QUICK ACTIONS", theme, card_bd);
                let qa_y = c3_y + 28.0;
                let qa_h = 32.0f32;
                let qa_gap = 8.0f32;
                let qa_w = ((in_w - 3.0 * qa_gap) / 4.0).floor();
                for (qi, (q_lbl, q_act)) in [
                    ("Show All", MenuHitAction::SetAllWidgetsVisible),
                    ("Icons Only", MenuHitAction::SetAllWidgetLabels(false)),
                    ("All Labels", MenuHitAction::SetAllWidgetLabels(true)),
                    ("Displays", MenuHitAction::OpenDisplayMenu),
                ]
                .into_iter()
                .enumerate()
                {
                    let bx = in_x + (qi as f32) * (qa_w + qa_gap);
                    let q_idx = self.hits.len();
                    let q_hov = self.hover_hit == Some(q_idx);
                    canvas.fill_rounded_rect(
                        bx,
                        qa_y,
                        qa_w,
                        qa_h,
                        7.0,
                        if q_hov { theme.hover_btn } else { theme.popover },
                    );
                    canvas.draw_text_center(
                        text,
                        q_lbl,
                        bx + qa_w * 0.5,
                        qa_y + qa_h * 0.5,
                        11.5,
                        if q_hov { theme.fg_main } else { theme.fg_soft },
                        None,
                    );
                    self.hits.push(MenuHit {
                        x: bx,
                        y: qa_y,
                        w: qa_w,
                        h: qa_h,
                        list_idx: None,
                        action: q_act,
                    });
                }
                canvas.draw_text_left(
                    text,
                    "Unavailable hardware widgets hide automatically from the bar.",
                    in_x + 2.0,
                    qa_y + qa_h + 18.0,
                    11.0,
                    theme.fg_muted,
                    Some(in_w - 4.0),
                );
            }
        }
        Some(canvas)
    }

    pub fn ensure_selected_visible(&mut self) {
        let Some(kind) = self.kind else { return };
        if self.max_scroll <= 0.0 {
            return;
        }
        let (top, bottom) = match kind {
            MenuKind::Apps => {
                if self.shell_config.apps_grid_view {
                    let cell_h = if self.shell_config.apps_grid_labels { 78.0f32 } else { 62.0f32 };
                    let grid_step = cell_h + 6.0;
                    let calc_off = usize::from(eval_math_expr(&self.query).is_some());
                    let calc_h = if calc_off > 0 { 48.0f32 } else { 0.0 };
                    let app_cnt = self.filtered_apps().len();
                    let app_rows = (app_cnt + 3) / 4;
                    let apps_h = if app_rows > 0 {
                        (app_rows as f32) * grid_step - 6.0
                    } else {
                        0.0
                    };
                    if self.selected_idx < calc_off {
                        (0.0, 40.0)
                    } else if self.selected_idx < calc_off + app_cnt {
                        let row = (self.selected_idx - calc_off) / 4;
                        let t = calc_h + (row as f32) * grid_step;
                        (t, t + cell_h)
                    } else {
                        let fi = self.selected_idx - calc_off - app_cnt;
                        let gap = if app_rows > 0 { 8.0 } else { 0.0 };
                        let files_hdr_h = 26.0f32;
                        let t = calc_h + apps_h + gap + files_hdr_h + (fi as f32) * 36.0;
                        (t, t + 34.0)
                    }
                } else {
                    let step = 36.0f32;
                    let t = (self.selected_idx as f32) * step;
                    (t, t + 34.0)
                }
            }
            MenuKind::Minimized | MenuKind::Audio | MenuKind::Network => {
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
                let step = 184.0f32;
                let t = (row as f32) * step;
                (t, t + 174.0)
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
            if kind == MenuKind::Network && self.net_pw_ssid.is_some() {
                self.net_pw_ssid = None;
                self.net_pw_input.clear();
                return MenuEventResult::Redraw;
            }
            return MenuEventResult::Close;
        }
        self.reset_caret_blink();

        if kind == MenuKind::Network && self.net_pw_ssid.is_some() {
            match keysym_name {
                "Return" | "KP_Enter" => {
                    return self.execute_action(MenuHitAction::SubmitWifiPassword, bg_tx);
                }
                "BackSpace" => {
                    if self.net_pw_input.pop().is_some() {
                        return MenuEventResult::Redraw;
                    }
                    return MenuEventResult::None;
                }
                _ => {
                    if let Some(txt) = utf8 {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            for ch in clean.chars() {
                                if self.net_pw_input.chars().count() < 128 {
                                    self.net_pw_input.push(ch);
                                }
                            }
                            return MenuEventResult::Redraw;
                        }
                    }
                    return MenuEventResult::None;
                }
            }
        }

        let wp_grid_active = kind == MenuKind::Wallpaper && self.wp_tab == WallpaperTab::Wallpapers;
        let apps_grid_active = kind == MenuKind::Apps && self.shell_config.apps_grid_view;
        let (calc_off, app_cnt) = if apps_grid_active {
            (usize::from(eval_math_expr(&self.query).is_some()), self.filtered_apps().len())
        } else {
            (0, 0)
        };
        let ws_name_active = kind == MenuKind::Layout && self.layout_tab == LayoutTab::Workspaces;
        let can_type_search = kind == MenuKind::Apps || wp_grid_active;
        if ws_name_active {
            match keysym_name {
                "Return" | "KP_Enter" => {
                    return self.execute_action(MenuHitAction::SaveWsName, bg_tx);
                }
                "BackSpace" => {
                    if self.ws_name_input.pop().is_some() {
                        return MenuEventResult::Redraw;
                    }
                    return MenuEventResult::None;
                }
                _ => {
                    if let Some(txt) = utf8 {
                        let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            for ch in clean.chars() {
                                if self.ws_name_input.chars().count() < 16 {
                                    self.ws_name_input.push(ch);
                                }
                            }
                            return MenuEventResult::Redraw;
                        }
                    }
                    return MenuEventResult::None;
                }
            }
        }
        let cnt = self.selectable_count();
        match keysym_name {
            "Down" | "KP_Down" => {
                if kind == MenuKind::Wallpaper && !wp_grid_active {
                    return MenuEventResult::None;
                }
                if cnt > 0 {
                    let step = if wp_grid_active {
                        2
                    } else if apps_grid_active
                        && self.selected_idx >= calc_off
                        && self.selected_idx < calc_off + app_cnt
                    {
                        4
                    } else {
                        1
                    };
                    self.selected_idx = (self.selected_idx + step).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Up" | "KP_Up" => {
                if kind == MenuKind::Wallpaper && !wp_grid_active {
                    return MenuEventResult::None;
                }
                if cnt > 0 {
                    let step = if wp_grid_active {
                        2
                    } else if apps_grid_active
                        && self.selected_idx >= calc_off
                        && self.selected_idx < calc_off + app_cnt
                    {
                        4
                    } else {
                        1
                    };
                    self.selected_idx = self.selected_idx.saturating_sub(step);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Right" | "KP_Right" if wp_grid_active || apps_grid_active => {
                if cnt > 0 {
                    self.selected_idx = (self.selected_idx + 1).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Left" | "KP_Left" if wp_grid_active || apps_grid_active => {
                if cnt > 0 {
                    self.selected_idx = self.selected_idx.saturating_sub(1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Page_Down" | "KP_Page_Down" => {
                if kind == MenuKind::Wallpaper && !wp_grid_active {
                    return MenuEventResult::None;
                }
                if cnt > 0 {
                    self.selected_idx = (self.selected_idx + 6).min(cnt - 1);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Page_Up" | "KP_Page_Up" => {
                if kind == MenuKind::Wallpaper && !wp_grid_active {
                    return MenuEventResult::None;
                }
                if cnt > 0 {
                    self.selected_idx = self.selected_idx.saturating_sub(6);
                    self.ensure_selected_visible();
                    return MenuEventResult::Redraw;
                }
            }
            "Return" | "KP_Enter" => {
                if kind == MenuKind::Wallpaper && !wp_grid_active {
                    return MenuEventResult::None;
                }
                return self.activate_selected(bg_tx);
            }
            "BackSpace" if can_type_search => {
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
                if can_type_search {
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
            if let Some(bsl) = self.brightness_slider {
                if x >= bsl.x && x <= bsl.x + bsl.w && y >= bsl.y && y <= bsl.y + bsl.h {
                    self.brightness_dragging = true;
                    return self.apply_slider_pos(x);
                }
            }
            let mut slider_hit = false;
            for (rect_opt, flag) in [
                (self.hue_slider, &mut self.hue_dragging),
                (self.svg_hue_slider, &mut self.svg_hue_dragging),
                (self.sat_slider, &mut self.sat_dragging),
                (self.bar_tone_slider, &mut self.bar_tone_dragging),
                (self.border_hue_slider, &mut self.border_hue_dragging),
                (self.folder_accent_hue_slider, &mut self.folder_accent_hue_dragging),
                (self.opacity_slider, &mut self.opacity_dragging),
                (self.widget_opacity_slider, &mut self.widget_opacity_dragging),
                (self.window_opacity_slider, &mut self.window_opacity_dragging),
                (self.widget_tone_slider, &mut self.widget_tone_dragging),
                (self.blur_slider, &mut self.blur_dragging),
                (self.wallpaper_dim_slider, &mut self.wallpaper_dim_dragging),
                (self.font_scale_slider, &mut self.font_scale_dragging),
                (self.icon_scale_slider, &mut self.icon_scale_dragging),
                (self.app_icon_scale_slider, &mut self.app_icon_scale_dragging),
                (self.fg_main_hue_slider, &mut self.fg_main_hue_dragging),
                (self.fg_muted_hue_slider, &mut self.fg_muted_hue_dragging),
                (self.dock_size_slider, &mut self.dock_size_dragging),
                (self.widget_padding_slider, &mut self.widget_padding_dragging),
                (self.widget_padding_v_slider, &mut self.widget_padding_v_dragging),
                (self.gap_inner_slider, &mut self.gap_inner_dragging),
                (self.gap_outer_slider, &mut self.gap_outer_dragging),
                (self.border_radius_slider, &mut self.border_radius_dragging),
                (self.dock_icon_radius_slider, &mut self.dock_icon_radius_dragging),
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
                if was_tonal || self.shell_config.custom_hue != h || self.shell_config.bar_tone.abs() >= 95 {
                    self.shell_config.custom_hue = h;
                    if self.shell_config.custom_sat < 10 {
                        self.shell_config.custom_sat = 65;
                    }
                    if self.shell_config.bar_tone.abs() >= 95 {
                        self.shell_config.bar_tone = 0;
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
        if self.svg_hue_dragging {
            if let Some(shsl) = self.svg_hue_slider {
                let real_x = shsl.x + 6.0;
                let real_w = (shsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let h = (frac * 360.0).round() as u16;
                self.svg_tint.hue = h;
                self.svg_tint.active = true;
                if self.svg_tint.sat == 0 {
                    self.svg_tint.sat = 74;
                }
                return MenuEventResult::Redraw;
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
                    if self.shell_config.bar_tone.abs() >= 95 && s > 0 {
                        self.shell_config.bar_tone = 0;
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
        if self.bar_tone_dragging {
            if let Some(btsl) = self.bar_tone_slider {
                let real_x = btsl.x + 6.0;
                let real_w = (btsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let raw = (-100.0 + frac * 200.0).round() as i8;
                let bt = if (-2..=2).contains(&raw) {
                    0
                } else {
                    raw.clamp(-100, 100)
                };
                if self.shell_config.bar_tone != bt {
                    self.shell_config.bar_tone = bt;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.border_hue_dragging {
            if let Some(bhsl) = self.border_hue_slider {
                let real_x = bhsl.x + 6.0;
                let real_w = (bhsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let h = (frac * 360.0).round() as u16;
                let was_auto = !self.shell_config.border_custom_color;
                let both_off = !self.shell_config.overlay_border && !self.shell_config.inner_border;
                if was_auto || both_off || self.shell_config.border_hue != h {
                    self.shell_config.border_custom_color = true;
                    if both_off {
                        self.shell_config.inner_border = true;
                    }
                    self.shell_config.border_hue = h;
                    if self.shell_config.border_sat < 20 {
                        self.shell_config.border_sat = 75;
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.folder_accent_hue_dragging {
            if let Some(fsl) = self.folder_accent_hue_slider {
                let real_x = fsl.x + 6.0;
                let real_w = (fsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let h = (frac * 360.0).round() as u16;
                if !self.shell_config.folder_accent_custom
                    || self.shell_config.folder_accent_from_wallpaper
                    || self.shell_config.folder_accent_hue != h
                {
                    self.shell_config.folder_accent_from_wallpaper = false;
                    self.shell_config.folder_accent_custom = true;
                    self.shell_config.folder_accent_hue = h;
                    if self.shell_config.folder_accent_sat < 20 {
                        self.shell_config.folder_accent_sat = 75;
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::Redraw;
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
        if self.window_opacity_dragging {
            if let Some(win_sl) = self.window_opacity_slider {
                let real_x = win_sl.x + 6.0;
                let real_w = (win_sl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let op = (frac * 100.0).round() as u8;
                let need_blur_enable = !self.shell_config.window_blur_enabled && op < 100;
                if self.shell_config.window_sync_bar
                    || self.shell_config.window_opacity != op
                    || need_blur_enable
                {
                    self.shell_config.window_opacity = op;
                    self.shell_config.window_sync_bar = false;
                    if need_blur_enable {
                        self.shell_config.window_blur_enabled = true;
                        save_shell_config(&self.shell_config);
                        return MenuEventResult::ApplyBlur;
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.widget_tone_dragging {
            if let Some(wtsl) = self.widget_tone_slider {
                let real_x = wtsl.x + 6.0;
                let real_w = (wtsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let raw = (-100.0 + frac * 200.0).round() as i8;
                let wt = if (-2..=2).contains(&raw) { 0 } else { raw.clamp(-100, 100) };
                if self.shell_config.widget_tone != wt {
                    self.shell_config.widget_tone = wt;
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
        if self.app_icon_scale_dragging {
            if let Some(aisl) = self.app_icon_scale_slider {
                let real_x = aisl.x + 6.0;
                let real_w = (aisl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let ais = (60.0 + frac * 80.0).round() as u8;
                let stepped = ((ais + 2) / 5) * 5;
                let ais_clamped = stepped.clamp(60, 140);
                if self.shell_config.app_icon_scale != ais_clamped {
                    self.shell_config.app_icon_scale = ais_clamped;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.fg_main_hue_dragging || self.fg_muted_hue_dragging {
            let is_muted = self.fg_muted_hue_dragging;
            let slider_opt = if is_muted {
                self.fg_muted_hue_slider
            } else {
                self.fg_main_hue_slider
            };
            if let Some(sl) = slider_opt {
                let real_x = sl.x + 6.0;
                let real_w = (sl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let h = (frac * 360.0).round() as u16;
                let (custom, hue, sat, light, min_sat, def_sat, def_light) = if is_muted {
                    (
                        &mut self.shell_config.fg_muted_custom,
                        &mut self.shell_config.fg_muted_hue,
                        &mut self.shell_config.fg_muted_sat,
                        &mut self.shell_config.fg_muted_light,
                        15u8,
                        42u8,
                        64u8,
                    )
                } else {
                    (
                        &mut self.shell_config.fg_main_custom,
                        &mut self.shell_config.fg_main_hue,
                        &mut self.shell_config.fg_main_sat,
                        &mut self.shell_config.fg_main_light,
                        20u8,
                        72u8,
                        88u8,
                    )
                };
                if !*custom || *hue != h || *sat < min_sat {
                    *custom = true;
                    *hue = h;
                    *sat = def_sat;
                    *light = def_light;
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
        if self.widget_padding_dragging {
            if let Some(wpsl) = self.widget_padding_slider {
                let real_x = wpsl.x + 6.0;
                let real_w = (wpsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let wp = (4.0 + frac * 12.0).round() as u8;
                if self.shell_config.widget_padding != wp {
                    self.shell_config.widget_padding = wp;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.widget_padding_v_dragging {
            if let Some(wpvsl) = self.widget_padding_v_slider {
                let real_x = wpvsl.x + 6.0;
                let real_w = (wpvsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let wpv = (frac * 10.0).round() as u8;
                if self.shell_config.widget_padding_v != wpv {
                    self.shell_config.widget_padding_v = wpv;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.gap_inner_dragging {
            if let Some(gisl) = self.gap_inner_slider {
                let real_x = gisl.x + 6.0;
                let real_w = (gisl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let gi = (frac * 24.0).round() as u8;
                if self.shell_config.window_gap_inner != gi {
                    self.shell_config.window_gap_inner = gi;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::Redraw;
                }
            }
            return MenuEventResult::None;
        }
        if self.gap_outer_dragging {
            if let Some(gosl) = self.gap_outer_slider {
                let real_x = gosl.x + 6.0;
                let real_w = (gosl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let go = (frac * 24.0).round() as u8;
                if self.shell_config.window_gap_outer != go {
                    self.shell_config.window_gap_outer = go;
                    save_shell_config(&self.shell_config);
                    if self.shell_config.bar_style != BarStyle::Full {
                        return MenuEventResult::ApplyBarLayout;
                    }
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.border_radius_dragging {
            if let Some(brsl) = self.border_radius_slider {
                let real_x = brsl.x + 6.0;
                let real_w = (brsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let br = (frac * 24.0).round() as u8;
                if self.shell_config.border_radius != br {
                    self.shell_config.border_radius = br;
                    save_shell_config(&self.shell_config);
                    if self.shell_config.goth_corners && self.shell_config.bar_style == BarStyle::Full {
                        return MenuEventResult::ApplyBarLayout;
                    }
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.dock_icon_radius_dragging {
            if let Some(drsl) = self.dock_icon_radius_slider {
                let real_x = drsl.x + 6.0;
                let real_w = (drsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let dr = (frac * 16.0).round() as u8;
                if self.shell_config.dock_icon_radius != dr {
                    self.shell_config.dock_icon_radius = dr;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.wallpaper_dim_dragging {
            if let Some(wdsl) = self.wallpaper_dim_slider {
                let real_x = wdsl.x + 6.0;
                let real_w = (wdsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let v = (frac * 85.0).round() as u8;
                if self.shell_config.wallpaper_dim != v {
                    self.shell_config.wallpaper_dim = v;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyWallpaperDim;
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
                let both_off = !self.shell_config.blur_enabled && !self.shell_config.window_blur_enabled;
                if both_off || self.shell_config.blur_strength != str_px {
                    self.shell_config.blur_strength = str_px;
                    if both_off {
                        self.shell_config.blur_enabled = true;
                        if self.shell_config.bar_opacity >= 96 {
                            self.shell_config.bar_opacity = 82;
                        }
                    }
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
            }
            return MenuEventResult::None;
        }
        if self.brightness_dragging {
            if let Some(bsl) = self.brightness_slider {
                let real_x = bsl.x + 6.0;
                let real_w = (bsl.w - 12.0).max(1.0);
                let frac = ((x - real_x) / real_w).clamp(0.0, 1.0);
                let pct = (10.0 + frac * 90.0).round().clamp(10.0, 100.0) as u8;
                if self.brightness_pct != pct {
                    self.brightness_pct = pct;
                    if self.last_brightness_apply.elapsed() >= std::time::Duration::from_millis(140) {
                        self.last_brightness_apply = std::time::Instant::now();
                        self.brightness_dirty_apply = false;
                        return MenuEventResult::ApplyBrightness(pct);
                    } else {
                        self.brightness_dirty_apply = true;
                        return MenuEventResult::PreviewBrightness(pct);
                    }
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

    fn spawn_monitor_rule_update(
        &self,
        conn: String,
        res_opt: Option<(i32, i32)>,
        scale_opt: Option<f32>,
        force_primary: bool,
        bg_tx: &Sender<BgMessage>,
    ) {
        let rule_info = read_monitor_rule_from_conf(&conn);
        let mon_opt = self.monitors_list.iter().find(|m| m.name == conn);
        let scale = scale_opt.unwrap_or_else(|| {
            rule_info
                .map(|r| r.2)
                .unwrap_or_else(|| mon_opt.map_or(1.0, |m| m.scale.max(1.0)))
        });
        let (w, h) = match res_opt {
            Some((rw, rh)) => (rw, rh),
            None => match rule_info {
                Some((rw, rh, _, _)) if rw > 0 && rh > 0 => (rw, rh),
                _ => list_drm_modes(&conn).first().copied().unwrap_or_else(|| {
                    mon_opt.map_or((1920, 1080), |m| {
                        let s = m.scale.max(1.0);
                        (((m.width as f32) * s).round() as i32, ((m.height as f32) * s).round() as i32)
                    })
                }),
            },
        };
        let is_p = force_primary
            || rule_info.map(|r| r.3).unwrap_or(false)
            || preferred_primary_monitor_from_config().as_deref() == Some(conn.as_str());
        let tx = bg_tx.clone();
        thread::spawn(move || {
            apply_mango_monitor_rule(&conn, w, h, scale, is_p);
            let _ = tx.send(BgMessage::MonitorUpdate(get_all_monitors()));
            let _ = tx.send(BgMessage::RedrawMenu);
        });
    }

    pub fn execute_action(&mut self, action: MenuHitAction, bg_tx: &Sender<BgMessage>) -> MenuEventResult {
        match action {
            MenuHitAction::LaunchApp(idx) => {
                if let Some(app) = self.apps_cache.get(idx) {
                    launch_app(app);
                }
                MenuEventResult::Close
            }
            MenuHitAction::ToggleAppsGridView => {
                self.shell_config.apps_grid_view = !self.shell_config.apps_grid_view;
                save_shell_config(&self.shell_config);
                self.scroll_y = 0.0;
                self.hover_hit = None;
                self.ensure_selected_visible();
                MenuEventResult::Redraw
            }
            MenuHitAction::ToggleAppsGridLabels => {
                self.shell_config.apps_grid_labels = !self.shell_config.apps_grid_labels;
                save_shell_config(&self.shell_config);
                self.hover_hit = None;
                self.ensure_selected_visible();
                MenuEventResult::Redraw
            }
            MenuHitAction::CopyText(txt) => {
                copy_to_clipboard(&txt);
                MenuEventResult::Close
            }
            MenuHitAction::OpenPath(p) => {
                spawn_detached("xdg-open", &[&p]);
                MenuEventResult::Close
            }
            MenuHitAction::OpenUrl(url) => {
                if url.to_ascii_lowercase().contains("calendar.google.com") {
                    let cal_bin = crate::system::home_dir().join(".local/bin/google-calendar-webapp");
                    if cal_bin.is_file() {
                        spawn_detached(&cal_bin.to_string_lossy(), &[&url]);
                        return MenuEventResult::Close;
                    }
                }
                spawn_detached("xdg-open", &[&url]);
                MenuEventResult::Close
            }
            MenuHitAction::ActivateNotif(de, app, sum) => MenuEventResult::ActivateNotif(de, app, sum),
            MenuHitAction::TogglePinApp(did) => {
                let conn = self.target_connector.clone();
                let list = self.shell_config.pinned_for_monitor_mut(&conn);
                if let Some(pos) = list.iter().position(|p| p.eq_ignore_ascii_case(&did)) {
                    list.remove(pos);
                } else {
                    list.push(did);
                }
                save_shell_config(&self.shell_config);
                if self.kind == Some(MenuKind::DockContext) {
                    return MenuEventResult::RefreshDockAndClose;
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
            MenuHitAction::SwitchLayoutTab(tab) => {
                if self.layout_tab != tab {
                    self.layout_tab = tab;
                    self.scroll_y = 0.0;
                    self.hover_hit = None;
                    self.reset_caret_blink();
                    if tab == LayoutTab::Workspaces {
                        let mon = self.active_layout_connector();
                        self.ws_name_input = self
                            .shell_config
                            .workspace_name(&mon, self.ws_edit_tag)
                            .unwrap_or("")
                            .to_string();
                        self.saved_session_summary = crate::session::load_saved_session()
                            .map(|s| crate::session::session_summary(&s));
                    }
                    return MenuEventResult::Redraw;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectWsEditTag(tag) => {
                self.ws_edit_tag = tag.clamp(1, 9);
                let mon = self.active_layout_connector();
                self.ws_name_input = self
                    .shell_config
                    .workspace_name(&mon, self.ws_edit_tag)
                    .unwrap_or("")
                    .to_string();
                self.session_feedback = None;
                MenuEventResult::Redraw
            }
            MenuHitAction::SaveWsName => {
                let mon = self.active_layout_connector();
                let name = self.ws_name_input.clone();
                self.shell_config.set_workspace_name(&mon, self.ws_edit_tag, &name);
                self.ws_name_input = self
                    .shell_config
                    .workspace_name(&mon, self.ws_edit_tag)
                    .unwrap_or("")
                    .to_string();
                save_shell_config(&self.shell_config);
                self.session_feedback = Some(format!("Workspace {} saved", self.ws_edit_tag));
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ClearWsName => {
                let mon = self.active_layout_connector();
                self.ws_name_input.clear();
                self.shell_config.set_workspace_name(&mon, self.ws_edit_tag, "");
                save_shell_config(&self.shell_config);
                self.session_feedback = Some(format!("Workspace {} cleared", self.ws_edit_tag));
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::SaveSession => {
                match crate::session::save_current_session() {
                    Ok(sess) => {
                        self.saved_session_summary = Some(crate::session::session_summary(&sess));
                        self.session_feedback = Some("Setup saved!".into());
                    }
                    Err(e) => {
                        self.session_feedback = Some(e);
                    }
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::RestoreSession => {
                if crate::session::load_saved_session().is_some() {
                    crate::session::restore_saved_session_async();
                    self.session_feedback = Some("Restore started...".into());
                } else {
                    self.session_feedback = Some("No saved setup found".into());
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::ToggleAutoRestoreSession => {
                self.shell_config.auto_restore_session = !self.shell_config.auto_restore_session;
                save_shell_config(&self.shell_config);
                MenuEventResult::Redraw
            }
            MenuHitAction::ToggleWorkspaceShowNames => {
                self.shell_config.workspace_show_names = !self.shell_config.workspace_show_names;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleWorkspaceShowNumbers => {
                self.shell_config.workspace_show_numbers = !self.shell_config.workspace_show_numbers;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleWorkspaceShowIcons => {
                self.shell_config.workspace_show_icons = !self.shell_config.workspace_show_icons;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleWorkspaceShowLayout => {
                self.shell_config.workspace_show_layout = !self.shell_config.workspace_show_layout;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleWorkspaceShowDividers => {
                self.shell_config.workspace_show_dividers = !self.shell_config.workspace_show_dividers;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::PickWallpaperDir => MenuEventResult::PickWallpaperDir,
            MenuHitAction::ResetWallpaperDir => {
                set_custom_wallpaper_dir(None);
                let (lbl, cust) = active_wallpaper_dir_display();
                self.wp_dir_label = lbl;
                self.wp_dir_custom = cust;
                self.wallpapers = list_wallpapers();
                self.thumbs.clear();
                self.thumbs_pending.clear();
                self.scroll_y = 0.0;
                self.selected_idx = 0;
                self.request_missing_thumbs(bg_tx);
                MenuEventResult::Redraw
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
            MenuHitAction::ToggleWifi => {
                if self.network_busy {
                    return MenuEventResult::None;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                self.net_pw_ssid = None;
                self.net_pw_input.clear();
                let next = !self.network_state.wifi_enabled;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = set_wifi_enabled(next);
                    if next && res.is_ok() {
                        thread::sleep(std::time::Duration::from_millis(700));
                    }
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkActionDone(res, st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::RefreshNetwork => {
                if self.network_busy {
                    return MenuEventResult::None;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let st = read_network_state(true);
                    let _ = tx.send(BgMessage::NetworkStateLoaded(st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::ConnectWifi { ssid, secured, saved } => {
                if self.network_busy {
                    return MenuEventResult::None;
                }
                let is_active = self.network_state.networks.iter().any(|n| n.ssid == ssid && n.active);
                if is_active {
                    let dev = self.network_state.active_device.clone();
                    return self.execute_action(MenuHitAction::DisconnectNetwork(dev), bg_tx);
                }
                if secured && !saved {
                    self.net_pw_ssid = Some(ssid);
                    self.net_pw_input.clear();
                    self.network_status_msg = None;
                    self.reset_caret_blink();
                    return MenuEventResult::Redraw;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                self.net_pw_ssid = None;
                self.net_pw_input.clear();
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = connect_wifi(&ssid, None, saved);
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkActionDone(res, st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::SubmitWifiPassword => {
                let Some(ssid) = self.net_pw_ssid.clone() else {
                    return MenuEventResult::None;
                };
                if self.network_busy {
                    return MenuEventResult::None;
                }
                let pw = self.net_pw_input.clone();
                if pw.is_empty() {
                    self.network_status_msg = Some("Please enter a password".into());
                    return MenuEventResult::Redraw;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = connect_wifi(&ssid, Some(&pw), false);
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkActionDone(res, st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::CancelWifiPassword => {
                self.net_pw_ssid = None;
                self.net_pw_input.clear();
                self.network_status_msg = None;
                MenuEventResult::Redraw
            }
            MenuHitAction::DisconnectNetwork(dev) => {
                if self.network_busy || dev.is_empty() {
                    return MenuEventResult::None;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = disconnect_network_device(&dev);
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkActionDone(res, st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::ConnectEthernet(dev) => {
                if self.network_busy || dev.is_empty() {
                    return MenuEventResult::None;
                }
                self.network_busy = true;
                self.network_status_msg = None;
                let tx = bg_tx.clone();
                thread::spawn(move || {
                    let res = connect_network_device(&dev);
                    let st = read_network_state(false);
                    let _ = tx.send(BgMessage::NetworkActionDone(res, st));
                });
                MenuEventResult::Redraw
            }
            MenuHitAction::OpenNetworkSettings => {
                spawn_detached("nm-connection-editor", &[]);
                MenuEventResult::Close
            }
            MenuHitAction::ToggleWidgetVisible(key) => {
                let bw = &mut self.shell_config.bar_widgets;
                match key {
                    "power" => bw.show_power = !bw.show_power,
                    "audio" => bw.show_audio = !bw.show_audio,
                    "network" => bw.show_network = !bw.show_network,
                    "brightness" => bw.show_brightness = !bw.show_brightness,
                    "powerprofile" => bw.show_powerprofile = !bw.show_powerprofile,
                    "fan" => bw.show_fan = !bw.show_fan,
                    "capture" => bw.show_capture = !bw.show_capture,
                    "wallpaper" => bw.show_wallpaper = !bw.show_wallpaper,
                    _ => {}
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::RedrawBarsAndMenu
            }
            MenuHitAction::ToggleWidgetLabel(key) => {
                let bw = &mut self.shell_config.bar_widgets;
                match key {
                    "audio" => {
                        bw.label_audio = !bw.label_audio;
                        if bw.label_audio {
                            bw.show_audio = true;
                        }
                    }
                    "network" => {
                        bw.label_network = !bw.label_network;
                        if bw.label_network {
                            bw.show_network = true;
                        }
                    }
                    "brightness" => {
                        bw.label_brightness = !bw.label_brightness;
                        if bw.label_brightness {
                            bw.show_brightness = true;
                        }
                    }
                    "powerprofile" => {
                        bw.label_powerprofile = !bw.label_powerprofile;
                        if bw.label_powerprofile {
                            bw.show_powerprofile = true;
                        }
                    }
                    "fan" => {
                        bw.label_fan = !bw.label_fan;
                        if bw.label_fan {
                            bw.show_fan = true;
                        }
                    }
                    _ => {}
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::RedrawBarsAndMenu
            }
            MenuHitAction::SetAllWidgetsVisible => {
                let bw = &mut self.shell_config.bar_widgets;
                bw.show_power = true;
                bw.show_audio = true;
                bw.show_network = true;
                bw.show_brightness = true;
                bw.show_powerprofile = true;
                bw.show_fan = true;
                bw.show_capture = true;
                bw.show_wallpaper = true;
                save_shell_config(&self.shell_config);
                MenuEventResult::RedrawBarsAndMenu
            }
            MenuHitAction::SetAllWidgetLabels(on) => {
                let bw = &mut self.shell_config.bar_widgets;
                bw.label_audio = on;
                bw.label_network = on;
                bw.label_brightness = on;
                bw.label_powerprofile = on;
                bw.label_fan = on;
                save_shell_config(&self.shell_config);
                MenuEventResult::RedrawBarsAndMenu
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
                        spawn_detached("notify-send", &["-a", "K12 Fan", "Fan Control", &err]);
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
            MenuHitAction::ResetDesignDefaults => {
                self.shell_config.reset_design_to_default();
                save_shell_config(&self.shell_config);
                set_wallpaper_theme_enabled(self.shell_config.tonal_from_wallpaper, &self.current_wp);
                MenuEventResult::ApplyAllDesign
            }
            MenuHitAction::ToggleBlur => {
                let next = !self.shell_config.blur_enabled;
                self.shell_config.blur_enabled = next;
                if self.shell_config.window_sync_bar {
                    self.shell_config.window_blur_enabled = next;
                }
                if next && self.shell_config.bar_opacity >= 96 {
                    self.shell_config.bar_opacity = 82;
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBlur
            }
            MenuHitAction::ToggleWindowBlur => {
                self.shell_config.window_blur_enabled = !self.shell_config.window_blur_enabled;
                self.shell_config.window_sync_bar = false;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBlur
            }
            MenuHitAction::ToggleWindowSyncBar => {
                let next = !self.shell_config.window_sync_bar;
                self.shell_config.window_sync_bar = next;
                if next {
                    self.shell_config.window_opacity = self.shell_config.bar_opacity;
                    self.shell_config.window_blur_enabled = self.shell_config.blur_enabled;
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBlur
            }
            MenuHitAction::ToggleWidgetBlack => {
                self.shell_config.widget_tone = if self.shell_config.widget_tone <= -100 {
                    0
                } else {
                    -100
                };
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::ToggleWidgetWhite => {
                self.shell_config.widget_tone = if self.shell_config.widget_tone >= 100 { 0 } else { 100 };
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::ToggleOverlayBorder => {
                self.shell_config.overlay_border = !self.shell_config.overlay_border;
                save_shell_config(&self.shell_config);
                if self.shell_config.window_sync_bar {
                    MenuEventResult::ApplyBlur
                } else {
                    MenuEventResult::ApplyTheme
                }
            }
            MenuHitAction::ToggleInnerBorder => {
                self.shell_config.inner_border = !self.shell_config.inner_border;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::SetBorderColorAuto => {
                if self.shell_config.border_custom_color {
                    self.shell_config.border_custom_color = false;
                    save_shell_config(&self.shell_config);
                    return if self.shell_config.window_sync_bar {
                        MenuEventResult::ApplyBlur
                    } else {
                        MenuEventResult::ApplyTheme
                    };
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectBorderColorPreset(hue, sat) => {
                self.shell_config.border_custom_color = true;
                if !self.shell_config.overlay_border && !self.shell_config.inner_border {
                    self.shell_config.inner_border = true;
                }
                self.shell_config.border_hue = hue;
                self.shell_config.border_sat = sat;
                save_shell_config(&self.shell_config);
                if self.shell_config.window_sync_bar {
                    MenuEventResult::ApplyBlur
                } else {
                    MenuEventResult::ApplyTheme
                }
            }
            MenuHitAction::SetFolderAccentOrig => {
                if self.shell_config.folder_accent_custom || self.shell_config.folder_accent_from_wallpaper {
                    self.shell_config.folder_accent_from_wallpaper = false;
                    self.shell_config.folder_accent_custom = false;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyFolderAccent;
                }
                MenuEventResult::None
            }
            MenuHitAction::SetFolderAccentWallpaper => {
                if !self.shell_config.folder_accent_from_wallpaper {
                    self.shell_config.folder_accent_from_wallpaper = true;
                    self.shell_config.folder_accent_custom = false;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyFolderAccent;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectFolderAccentPreset(hue, sat) => {
                self.shell_config.folder_accent_from_wallpaper = false;
                self.shell_config.folder_accent_custom = true;
                self.shell_config.folder_accent_hue = hue;
                self.shell_config.folder_accent_sat = sat;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyFolderAccent
            }
            MenuHitAction::SetFgMainAuto => {
                if self.shell_config.fg_main_custom {
                    self.shell_config.fg_main_custom = false;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectFgMainPreset(hue, sat, light) => {
                self.shell_config.fg_main_custom = true;
                self.shell_config.fg_main_hue = hue;
                self.shell_config.fg_main_sat = sat;
                self.shell_config.fg_main_light = light;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::SetFgMutedAuto => {
                if self.shell_config.fg_muted_custom {
                    self.shell_config.fg_muted_custom = false;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectFgMutedPreset(hue, sat, light) => {
                self.shell_config.fg_muted_custom = true;
                self.shell_config.fg_muted_hue = hue;
                self.shell_config.fg_muted_sat = sat;
                self.shell_config.fg_muted_light = light;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyTheme
            }
            MenuHitAction::SetFontWeight(w) => {
                if self.shell_config.font_weight != w {
                    self.shell_config.font_weight = w;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyTheme;
                }
                MenuEventResult::None
            }
            MenuHitAction::SetWallpaperTab(tab) => {
                if self.wp_tab != tab {
                    self.wp_tab = tab;
                    self.scroll_y = 0.0;
                    self.hover_hit = None;
                    self.reset_caret_blink();
                    self.stop_slider_drag();
                    return MenuEventResult::Redraw;
                }
                MenuEventResult::None
            }
            MenuHitAction::SelectColorPreset(hue, sat, bar_tone) => {
                self.shell_config.tonal_from_wallpaper = false;
                self.shell_config.custom_hue = hue;
                self.shell_config.custom_sat = sat;
                self.shell_config.bar_tone = bar_tone;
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
            MenuHitAction::SetBarStyle(style) => {
                if self.shell_config.bar_style != style {
                    self.shell_config.bar_style = style;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyBarLayout;
                }
                MenuEventResult::None
            }
            MenuHitAction::SetDockIconStyle(style) => {
                if self.shell_config.dock_icon_style != style {
                    self.shell_config.dock_icon_style = style;
                    save_shell_config(&self.shell_config);
                    return MenuEventResult::ApplyBarLayout;
                }
                MenuEventResult::None
            }
            MenuHitAction::ToggleGothCorners => {
                self.shell_config.goth_corners = !self.shell_config.goth_corners;
                if self.shell_config.goth_corners && self.shell_config.bar_style != BarStyle::Full {
                    self.shell_config.bar_style = BarStyle::Full;
                }
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleBarAutoHide => {
                self.shell_config.bar_auto_hide = !self.shell_config.bar_auto_hide;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyBarLayout
            }
            MenuHitAction::ToggleWallpaperAnim => {
                self.shell_config.wallpaper_anim_enabled = !self.shell_config.wallpaper_anim_enabled;
                save_shell_config(&self.shell_config);
                MenuEventResult::ApplyWallpaperAnim
            }
            MenuHitAction::ApplyWallpaper(path) => {
                self.svg_tint.active = false;
                self.svg_tint.tinted_path.clear();
                self.svg_tint.source_path =
                    find_svg_source_for_wallpaper(&path, &self.svg_tint).unwrap_or_default();
                save_svg_tint_state(&self.svg_tint);
                self.current_wp = path.clone();
                let _ = std::fs::write(
                    crate::system::home_dir().join(".config/mango/current-wallpaper"),
                    format!("{path}\n"),
                );
                spawn_detached(&script_path("wallpaper.sh"), &["set", &path]);
                MenuEventResult::ApplyTheme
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
                    self.svg_tint.active = false;
                    self.svg_tint.tinted_path.clear();
                    self.svg_tint.source_path =
                        find_svg_source_for_wallpaper(&path, &self.svg_tint).unwrap_or_default();
                    save_svg_tint_state(&self.svg_tint);
                    self.current_wp = path.clone();
                    self.selected_idx = gi;
                    self.ensure_selected_visible();
                    let _ = std::fs::write(
                        crate::system::home_dir().join(".config/mango/current-wallpaper"),
                        format!("{path}\n"),
                    );
                    spawn_detached(&script_path("wallpaper.sh"), &["set", &path]);
                    return MenuEventResult::ApplyTheme;
                }
                MenuEventResult::None
            }
            MenuHitAction::ResetSvgTint => {
                if self.reset_svg_tint() {
                    MenuEventResult::ApplyTheme
                } else {
                    MenuEventResult::Redraw
                }
            }
            MenuHitAction::SetSvgTint(h, s) => {
                if self.apply_svg_tint(h, s) {
                    MenuEventResult::ApplyTheme
                } else {
                    MenuEventResult::Redraw
                }
            }
            MenuHitAction::MinimizeFocused => {
                mmsg_dispatch(&["minimized"]);
                MenuEventResult::Close
            }
            MenuHitAction::RestoreMinimized(cid) => MenuEventResult::RestoreMinimizedClients(vec![cid]),
            MenuHitAction::RestoreAllMinimized(ids) => MenuEventResult::RestoreMinimizedClients(ids),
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
                self.cal_clear_confirm = false;
                if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                    self.cal_selected_date = nd;
                    self.cal_year = y;
                    self.cal_month = m;
                }
                MenuEventResult::Redraw
            }
            MenuHitAction::CalRefresh => {
                self.cal_clear_confirm = false;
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
                self.cal_clear_confirm = false;
                let Some(clip) = read_clipboard_text() else {
                    self.cal_status_msg = Some("Clipboard is empty — copy an .ics link first".into());
                    return MenuEventResult::Redraw;
                };
                let valid = clip.starts_with("https://")
                    || clip.starts_with("http://")
                    || clip.ends_with(".ics");
                if !valid {
                    self.cal_status_msg = Some("Not a valid http(s):// or .ics link".into());
                    return MenuEventResult::Redraw;
                }
                if !self.shell_config.calendar_ics_urls.iter().any(|u| u == &clip) {
                    self.shell_config.calendar_ics_urls.push(clip);
                    save_calendar_urls(&self.shell_config.calendar_ics_urls);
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
                if !self.cal_clear_confirm {
                    self.cal_clear_confirm = true;
                    return MenuEventResult::Redraw;
                }
                self.cal_clear_confirm = false;
                self.shell_config.calendar_ics_urls.clear();
                self.cal_events.clear();
                self.cal_status_msg = None;
                self.cal_loading = false;
                save_calendar_urls(&self.shell_config.calendar_ics_urls);
                MenuEventResult::Redraw
            }
            MenuHitAction::MediaControl(act) => MenuEventResult::MediaAction(act),
            MenuHitAction::ToggleDnd => {
                toggle_dnd();
                self.dnd_enabled = is_dnd_enabled();
                let _ = bg_tx.send(BgMessage::NotifSummary(self.dnd_enabled, self.notifs.len()));
                MenuEventResult::Redraw
            }
            MenuHitAction::DismissAllNotifs => {
                dismiss_all_mako();
                self.notifs = list_mako_history();
                self.scroll_y = 0.0;
                let _ = bg_tx.send(BgMessage::NotifSummary(self.dnd_enabled, self.notifs.len()));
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
            MenuHitAction::SelectDisplayMonitor(conn) => {
                self.display_modes = list_drm_modes(&conn);
                self.selected_display_mon = conn;
                MenuEventResult::Redraw
            }
            MenuHitAction::ApplyDisplayScale(conn, pct) => {
                self.spawn_monitor_rule_update(conn, None, Some((pct as f32) / 100.0), false, bg_tx);
                MenuEventResult::Redraw
            }
            MenuHitAction::ApplyDisplayResolution(conn, w, h) => {
                self.spawn_monitor_rule_update(conn, Some((w, h)), None, false, bg_tx);
                MenuEventResult::Redraw
            }
            MenuHitAction::SetDisplayPrimary(conn) => {
                self.spawn_monitor_rule_update(conn, None, None, true, bg_tx);
                MenuEventResult::Redraw
            }
            MenuHitAction::OpenDisplayMenu => MenuEventResult::OpenMenu(MenuKind::Display),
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
