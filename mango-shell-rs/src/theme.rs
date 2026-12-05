use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_hex(s: &str, fallback: Self) -> Self {
        let s = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if s.len() == 6 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&s[0..2], 16),
                u8::from_str_radix(&s[2..4], 16),
                u8::from_str_radix(&s[4..6], 16),
            ) {
                return Self::new(r, g, b, 255);
            }
        }
        fallback
    }

    pub fn to_skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }

    pub fn to_cosmic(self) -> cosmic_text::Color {
        cosmic_text::Color::rgba(self.r, self.g, self.b, self.a)
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub bg: Rgba,
    pub dialog: Rgba,
    pub popover: Rgba,
    pub thumb: Rgba,
    pub elevated: Rgba,
    pub hover_btn: Rgba,
    pub border: Rgba,
    pub border_strong: Rgba,
    pub border_focus: Rgba,
    pub sep: Rgba,
    pub trough: Rgba,
    pub scrollbar: Rgba,
    pub scrollbar_hover: Rgba,
    pub active_bg: Rgba,
    pub fg_main: Rgba,
    pub fg_soft: Rgba,
    pub fg_list: Rgba,
    pub fg_muted: Rgba,
    pub fg_dim: Rgba,
    pub fg_icon: Rgba,
    pub fg_dark: Rgba,
    pub alert_bg: Rgba,
    pub alert_fg: Rgba,
    pub wp_frame_hover: Rgba,
    pub scale_highlight: Rgba,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg: Rgba::new(0x14, 0x14, 0x14, 255),
            dialog: Rgba::new(0x1c, 0x1c, 0x1c, 255),
            popover: Rgba::new(0x1e, 0x1e, 0x1e, 255),
            thumb: Rgba::new(0x20, 0x20, 0x20, 255),
            elevated: Rgba::new(0x24, 0x24, 0x24, 255),
            hover_btn: Rgba::new(0x28, 0x28, 0x28, 255),
            border: Rgba::new(0x2a, 0x2a, 0x2a, 255),
            border_strong: Rgba::new(0x2e, 0x2e, 0x2e, 255),
            border_focus: Rgba::new(0x52, 0x52, 0x52, 255),
            sep: Rgba::new(0x26, 0x26, 0x26, 255),
            trough: Rgba::new(0x2c, 0x2c, 0x2c, 255),
            scrollbar: Rgba::new(0x3a, 0x3a, 0x3a, 255),
            scrollbar_hover: Rgba::new(0x55, 0x55, 0x55, 255),
            active_bg: Rgba::new(0xf2, 0xf2, 0xf2, 255),
            fg_main: Rgba::new(0xff, 0xff, 0xff, 255),
            fg_soft: Rgba::new(0xd4, 0xd4, 0xd4, 255),
            fg_list: Rgba::new(0xc8, 0xc8, 0xc8, 255),
            fg_muted: Rgba::new(0x8c, 0x8c, 0x8c, 255),
            fg_dim: Rgba::new(0x78, 0x78, 0x78, 255),
            fg_icon: Rgba::new(0x9a, 0x9a, 0x9a, 255),
            fg_dark: Rgba::new(0x14, 0x14, 0x14, 255),
            alert_bg: Rgba::new(0x4a, 0x26, 0x2a, 255),
            alert_fg: Rgba::new(0xf2, 0xc4, 0xc9, 255),
            wp_frame_hover: Rgba::new(0x7a, 0x7a, 0x7a, 255),
            scale_highlight: Rgba::new(0xe0, 0xe0, 0xe0, 255),
        }
    }
}

#[derive(Deserialize, Default)]
struct ThemeJson {
    bg: Option<String>,
    dialog: Option<String>,
    popover: Option<String>,
    thumb: Option<String>,
    elevated: Option<String>,
    hover_btn: Option<String>,
    border: Option<String>,
    border_strong: Option<String>,
    border_focus: Option<String>,
    sep: Option<String>,
    trough: Option<String>,
    scrollbar: Option<String>,
    scrollbar_hover: Option<String>,
    active_bg: Option<String>,
    fg_main: Option<String>,
    fg_soft: Option<String>,
    fg_list: Option<String>,
    fg_muted: Option<String>,
    fg_dim: Option<String>,
    fg_icon: Option<String>,
    fg_dark: Option<String>,
    alert_bg: Option<String>,
    alert_fg: Option<String>,
    wp_frame_hover: Option<String>,
    scale_highlight: Option<String>,
}

pub fn load_theme() -> Theme {
    let mut t = Theme::default();
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/wilhelmpa".to_string());
    let path = PathBuf::from(home).join(".config/mango/theme.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return t;
    };
    let Ok(j) = serde_json::from_str::<ThemeJson>(&raw) else {
        return t;
    };

    let apply = |opt: Option<String>, dst: &mut Rgba| {
        if let Some(hex) = opt {
            *dst = Rgba::from_hex(&hex, *dst);
        }
    };
    apply(j.bg, &mut t.bg);
    apply(j.dialog, &mut t.dialog);
    apply(j.popover, &mut t.popover);
    apply(j.thumb, &mut t.thumb);
    apply(j.elevated, &mut t.elevated);
    apply(j.hover_btn, &mut t.hover_btn);
    apply(j.border, &mut t.border);
    apply(j.border_strong, &mut t.border_strong);
    apply(j.border_focus, &mut t.border_focus);
    apply(j.sep, &mut t.sep);
    apply(j.trough, &mut t.trough);
    apply(j.scrollbar, &mut t.scrollbar);
    apply(j.scrollbar_hover, &mut t.scrollbar_hover);
    apply(j.active_bg, &mut t.active_bg);
    apply(j.fg_main, &mut t.fg_main);
    apply(j.fg_soft, &mut t.fg_soft);
    apply(j.fg_list, &mut t.fg_list);
    apply(j.fg_muted, &mut t.fg_muted);
    apply(j.fg_dim, &mut t.fg_dim);
    apply(j.fg_icon, &mut t.fg_icon);
    apply(j.fg_dark, &mut t.fg_dark);
    apply(j.alert_bg, &mut t.alert_bg);
    apply(j.alert_fg, &mut t.alert_fg);
    apply(j.wp_frame_hover, &mut t.wp_frame_hover);
    apply(j.scale_highlight, &mut t.scale_highlight);
    t
}
