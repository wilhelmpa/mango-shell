use crate::system::ShellConfig;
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

pub fn hls_to_rgba(h_deg: f32, l: f32, s: f32, a: u8) -> Rgba {
    let h = ((h_deg % 360.0) + 360.0) % 360.0 / 360.0;
    let l = l.clamp(0.0, 1.0);
    let s = s.clamp(0.0, 1.0);
    if s <= 0.0001 {
        let v = (l * 255.0).round() as u8;
        return Rgba::new(v, v, v, a);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    Rgba::new(
        (hue2rgb(h + 1.0 / 3.0) * 255.0).round() as u8,
        (hue2rgb(h) * 255.0).round() as u8,
        (hue2rgb(h - 1.0 / 3.0) * 255.0).round() as u8,
        a,
    )
}

pub fn build_tonal_theme(hue_deg: f32, sat_pct: u8) -> Theme {
    if sat_pct <= 2 {
        return Theme::default();
    }
    let scale = (sat_pct as f32 / 100.0).clamp(0.0, 1.0);
    let s_bg = 0.42 * scale;
    let s_hi = 0.38 * scale;
    let s_fg = 0.14 * scale;
    let s_act = 0.55 * scale;
    let bg = hls_to_rgba(hue_deg, 0.085, s_bg, 255);
    let mut t = Theme::default();
    t.bg = bg;
    t.dialog = hls_to_rgba(hue_deg, 0.115, s_bg, 255);
    t.popover = hls_to_rgba(hue_deg, 0.125, s_bg, 255);
    t.thumb = hls_to_rgba(hue_deg, 0.132, s_bg, 255);
    t.elevated = hls_to_rgba(hue_deg, 0.152, s_hi, 255);
    t.hover_btn = hls_to_rgba(hue_deg, 0.170, s_hi, 255);
    t.border = hls_to_rgba(hue_deg, 0.195, s_hi, 255);
    t.border_strong = hls_to_rgba(hue_deg, 0.225, s_hi, 255);
    t.border_focus = hls_to_rgba(hue_deg, 0.360, s_hi, 255);
    t.sep = hls_to_rgba(hue_deg, 0.165, s_hi, 255);
    t.trough = hls_to_rgba(hue_deg, 0.185, s_hi, 255);
    t.scrollbar = hls_to_rgba(hue_deg, 0.245, s_hi, 255);
    t.scrollbar_hover = hls_to_rgba(hue_deg, 0.350, s_hi, 255);
    t.active_bg = hls_to_rgba(hue_deg, 0.900, s_act, 255);
    t.fg_soft = hls_to_rgba(hue_deg, 0.850, s_fg, 255);
    t.fg_list = hls_to_rgba(hue_deg, 0.810, s_fg, 255);
    t.fg_muted = hls_to_rgba(hue_deg, 0.570, s_fg, 255);
    t.fg_dim = hls_to_rgba(hue_deg, 0.490, s_fg, 255);
    t.fg_icon = hls_to_rgba(hue_deg, 0.630, s_fg, 255);
    t.fg_dark = bg;
    t.wp_frame_hover = hls_to_rgba(hue_deg, 0.500, s_fg, 255);
    t.scale_highlight = hls_to_rgba(hue_deg, 0.720, (0.75 * scale).min(0.85), 255);
    t
}

fn rgb_to_hls(c: Rgba) -> (f32, f32, f32) {
    let r = c.r as f32 / 255.0;
    let g = c.g as f32 / 255.0;
    let b = c.b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = 0.5 * (max + min);
    let d = max - min;
    if d <= 0.0001 {
        return (0.0, l, 0.0);
    }
    let s = if l < 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let mut h = if (max - r).abs() < 0.0001 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 0.0001 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, l, s.clamp(0.0, 1.0))
}

fn adjust_surface_rgb(c: &mut Rgba, tone: i8) {
    if tone == 0 {
        return;
    }
    let t = (tone.clamp(-100, 100) as f32) / 100.0;
    let (h, l, s) = rgb_to_hls(*c);
    let (new_l, new_s) = if t < 0.0 {
        let nl = (l * (1.0 + t * 0.92)).clamp(0.008, 1.0);
        let ns = if s > 0.015 {
            (s * (1.0 - t * 0.30)).min(0.85)
        } else {
            s
        };
        (nl, ns)
    } else {
        let nl = (l + t * 0.30).clamp(0.0, 0.52);
        let ns = if s > 0.015 {
            (s * (1.0 + t * 1.10)).min(0.82)
        } else {
            s
        };
        (nl, ns)
    };
    *c = hls_to_rgba(h, new_l, new_s, c.a);
}

impl Theme {
    pub fn apply_surface_style(&mut self, bar_opacity: u8, widget_opacity: u8, widget_tone: i8) {
        adjust_surface_rgb(&mut self.dialog, widget_tone);
        adjust_surface_rgb(&mut self.popover, widget_tone);
        adjust_surface_rgb(&mut self.thumb, widget_tone);
        adjust_surface_rgb(&mut self.elevated, widget_tone);
        adjust_surface_rgb(&mut self.hover_btn, widget_tone);

        let bfrac = (bar_opacity.min(100) as f32) / 100.0;
        self.bg.a = (bfrac * 255.0).round() as u8;

        let wfrac = (widget_opacity.min(100) as f32) / 100.0;
        self.dialog.a = (wfrac * 255.0).round() as u8;
        self.popover.a = (wfrac * 255.0).round() as u8;
        self.thumb.a = (wfrac * 255.0).round() as u8;
        // Keep subtle hover/active feedback visible even when idle widget backgrounds are 0%
        self.elevated.a = (wfrac.max(0.24) * 255.0).round() as u8;
        self.hover_btn.a = (wfrac.max(0.30) * 255.0).round() as u8;
    }

    pub fn apply_border_color(&mut self, custom: bool, hue: u16, sat: u8) {
        if !custom {
            return;
        }
        if sat <= 2 {
            if hue >= 180 {
                // Crisp translucent white / glass rim
                self.border = Rgba::new(0xe6, 0xe6, 0xe6, 170);
                self.border_strong = Rgba::new(0xee, 0xee, 0xee, 195);
                self.border_focus = Rgba::new(0xff, 0xff, 0xff, 235);
            } else {
                // Neutral matte gray
                self.border = Rgba::new(0x6e, 0x6e, 0x6e, 220);
                self.border_strong = Rgba::new(0x84, 0x84, 0x84, 235);
                self.border_focus = Rgba::new(0xaa, 0xaa, 0xaa, 255);
            }
        } else {
            let s = (sat.min(100) as f32 / 100.0).clamp(0.15, 1.0);
            let h = hue as f32;
            self.border = hls_to_rgba(h, 0.52, s, 225);
            self.border_strong = hls_to_rgba(h, 0.60, s, 240);
            self.border_focus = hls_to_rgba(h, 0.70, (s * 1.1).min(1.0), 255);
        }
    }
}

pub fn load_effective_theme(cfg: &ShellConfig) -> Theme {
    let mut t = if cfg.tonal_from_wallpaper {
        load_theme()
    } else {
        build_tonal_theme(cfg.custom_hue as f32, cfg.custom_sat)
    };
    t.apply_surface_style(cfg.bar_opacity, cfg.widget_opacity, cfg.widget_tone);
    t.apply_border_color(cfg.border_custom_color, cfg.border_hue, cfg.border_sat);
    t
}
