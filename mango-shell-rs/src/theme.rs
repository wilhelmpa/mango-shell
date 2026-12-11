use crate::system::{get_current_wallpaper, BarEdge, ShellConfig};
use image::imageops::FilterType;
use serde::Deserialize;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use wayland_client::protocol::wl_shm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    let path = crate::system::home_dir().join(".config/mango/theme.json");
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

pub fn rgb_to_hls(c: Rgba) -> (f32, f32, f32) {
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
        let nl = (l * (1.0 + t)).clamp(0.0, 1.0);
        let ns = if s > 0.015 {
            (s * (1.0 - t * 0.30)).min(0.85)
        } else {
            s
        };
        (nl, ns)
    } else {
        let k = t.powf(1.35);
        let nl = (l + (1.0 - l) * k).clamp(0.0, 1.0);
        let ns = if s > 0.015 {
            let boosted = (s * (1.0 + t * 1.10)).min(0.82);
            if t > 0.5 {
                let fade = ((1.0 - t) / 0.5).clamp(0.0, 1.0);
                boosted * fade
            } else {
                boosted
            }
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
        let (_, bg_l, _) = rgb_to_hls(self.bg);
        if bg_l > 0.65 {
            self.border = Rgba::new(0, 0, 0, 42);
            self.border_strong = Rgba::new(0, 0, 0, 68);
            self.sep = Rgba::new(0, 0, 0, 34);
        } else if bar_opacity < 98 || widget_tone > 40 {
            let (bh, _, bs) = rgb_to_hls(self.border);
            if bs <= 0.02 {
                self.border = Rgba::new(255, 255, 255, 48);
                self.border_strong = Rgba::new(255, 255, 255, 76);
                self.sep = Rgba::new(255, 255, 255, 36);
            } else {
                self.border = hls_to_rgba(bh, 0.80, (bs * 0.65).min(0.55), 58);
                self.border_strong = hls_to_rgba(bh, 0.84, (bs * 0.70).min(0.60), 86);
                self.sep = hls_to_rgba(bh, 0.78, (bs * 0.55).min(0.45), 42);
            }
        } else {
            self.sep = Rgba::new(255, 255, 255, 24);
        }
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
        self.sep = Rgba::new(self.border.r, self.border.g, self.border.b, 48);
    }

    pub fn apply_text_colors(&mut self, cfg: &ShellConfig) {
        if cfg.fg_main_custom {
            let h = cfg.fg_main_hue as f32;
            let s = (cfg.fg_main_sat.min(100) as f32) / 100.0;
            let l = (cfg.fg_main_light.clamp(5, 100) as f32) / 100.0;
            let s_sub = (s * 0.85).min(0.90);
            self.fg_main = hls_to_rgba(h, l, s, 255);
            let (l_soft, l_list) = if l < 0.35 {
                ((l + 0.14).clamp(0.12, 0.48), (l + 0.20).clamp(0.16, 0.54))
            } else {
                ((l * 0.86).clamp(0.32, 0.96), (l * 0.82).clamp(0.30, 0.92))
            };
            self.fg_soft = hls_to_rgba(h, l_soft, s_sub, 255);
            self.fg_list = hls_to_rgba(h, l_list, s_sub, 255);
        }
        if cfg.fg_muted_custom {
            let mh = cfg.fg_muted_hue as f32;
            let ms = (cfg.fg_muted_sat.min(100) as f32) / 100.0;
            let ml = (cfg.fg_muted_light.clamp(15, 90) as f32) / 100.0;
            self.fg_muted = hls_to_rgba(mh, ml, ms, 255);
            self.fg_dim = hls_to_rgba(mh, (ml * 0.84).clamp(0.14, 0.85), ms, 255);
            self.fg_icon = hls_to_rgba(mh, (ml * 1.08).clamp(0.20, 0.92), ms, 255);
            self.wp_frame_hover = self.fg_dim;
        }
    }
}

static LAST_GTK_CSS: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static LAST_GHOSTTY_BG: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static GHOSTTY_PENDING: OnceLock<Mutex<Option<(String, String, String, String)>>> = OnceLock::new();
static GHOSTTY_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn effective_window_opacity(cfg: &ShellConfig) -> u8 {
    if !cfg.window_blur_enabled {
        100
    } else if cfg.window_sync_bar {
        cfg.bar_opacity.min(100)
    } else {
        cfg.window_opacity.min(100)
    }
}

fn sync_gtk_wallpaper_colors(t: &Theme, win_opacity_pct: u8) {
    let gtk_dir = crate::system::home_dir().join(".config/gtk-4.0");
    if !gtk_dir.is_dir() {
        return;
    }
    let bg_hex = format!("#{:02x}{:02x}{:02x}", t.bg.r, t.bg.g, t.bg.b);
    let win_bg = if win_opacity_pct >= 100 {
        bg_hex.clone()
    } else {
        let alpha = (win_opacity_pct as f32) / 100.0;
        format!("rgba({}, {}, {}, {:.2})", t.bg.r, t.bg.g, t.bg.b, alpha)
    };
    let blend_over = |fg: Rgba, bg: Rgba, min_alpha: f32, max_alpha: f32| -> (u8, u8, u8) {
        let a = ((fg.a as f32) / 255.0).clamp(min_alpha, max_alpha);
        let ch = |f: u8, b: u8| -> u8 {
            ((f as f32) * a + (b as f32) * (1.0 - a)).round().clamp(0.0, 255.0) as u8
        };
        (ch(fg.r, bg.r), ch(fg.g, bg.g), ch(fg.b, bg.b))
    };
    let (dr, dg, db) = blend_over(t.dialog, t.bg, 0.08, 1.0);
    let (pr, pg, pb) = blend_over(t.popover, t.bg, 0.10, 1.0);
    let (tr, tg, tb) = blend_over(t.thumb, t.bg, 0.08, 1.0);
    let (er, eg, eb) = blend_over(t.elevated, t.bg, 0.10, 0.16);
    let card_alpha = ((t.dialog.a as f32 / 255.0) * 0.45).clamp(0.05, 0.35);
    let css = format!(
        "/* Auto-generated by mango-shell-rs — do not edit manually */\n\
         @define-color wp_bg {bg_hex};\n\
         @define-color wp_win_bg {win_bg};\n\
         @define-color wp_fg_main #{:02x}{:02x}{:02x};\n\
         @define-color wp_fg_muted #{:02x}{:02x}{:02x};\n\
         @define-color wp_dialog #{:02x}{:02x}{:02x};\n\
         @define-color wp_popover #{:02x}{:02x}{:02x};\n\
         @define-color wp_thumb #{:02x}{:02x}{:02x};\n\
         @define-color wp_elevated #{:02x}{:02x}{:02x};\n\
         @define-color wp_card_bg rgba({}, {}, {}, {:.2});\n",
        t.fg_main.r, t.fg_main.g, t.fg_main.b,
        t.fg_muted.r, t.fg_muted.g, t.fg_muted.b,
        dr, dg, db,
        pr, pg, pb,
        tr, tg, tb,
        er, eg, eb,
        t.dialog.r, t.dialog.g, t.dialog.b, card_alpha,
    );
    let cache = LAST_GTK_CSS.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = cache.lock() {
        if guard.as_deref() == Some(css.as_str()) {
            return;
        }
        let target = gtk_dir.join("mango-wallpaper-colors.css");
        let tmp = gtk_dir.join("mango-wallpaper-colors.css.tmp");
        if fs::write(&tmp, &css).is_ok() && fs::rename(&tmp, &target).is_ok() {
            *guard = Some(css);
        }
    }
}

fn sync_ghostty_wallpaper_colors(t: &Theme, win_opacity_pct: u8, fg_main_custom: bool) {
    let bg_hex = format!("#{:02x}{:02x}{:02x}", t.bg.r, t.bg.g, t.bg.b);
    let fg_hex = if fg_main_custom {
        format!("#{:02x}{:02x}{:02x}", t.fg_main.r, t.fg_main.g, t.fg_main.b)
    } else {
        "#eceff4".to_string()
    };
    let sel_hex = format!(
        "#{:02x}{:02x}{:02x}",
        t.scrollbar.r, t.scrollbar.g, t.scrollbar.b
    );
    let op_str = if win_opacity_pct >= 100 {
        "1.0".to_string()
    } else {
        format!("{:.2}", (win_opacity_pct as f32) / 100.0)
    };
    let key = format!("{bg_hex}:{fg_hex}:{sel_hex}:{op_str}");
    let cache = LAST_GHOSTTY_BG.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = cache.lock() else {
        return;
    };
    if guard.as_deref() == Some(key.as_str()) {
        return;
    }
    *guard = Some(key);
    drop(guard);

    let pending = GHOSTTY_PENDING.get_or_init(|| Mutex::new(None));
    if let Ok(mut pguard) = pending.lock() {
        *pguard = Some((bg_hex, fg_hex, sel_hex, op_str));
    }

    if GHOSTTY_WORKER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(180));
        let item = GHOSTTY_PENDING
            .get_or_init(|| Mutex::new(None))
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        let Some((bg_hex, fg_hex, sel_hex, op_str)) = item else {
            GHOSTTY_WORKER_ACTIVE.store(false, Ordering::Release);
            let has_more = GHOSTTY_PENDING
                .get_or_init(|| Mutex::new(None))
                .lock()
                .map(|g| g.is_some())
                .unwrap_or(false);
            if has_more
                && GHOSTTY_WORKER_ACTIVE
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                continue;
            }
            break;
        };

        let home = crate::system::home_dir();
        let mut changed = false;

        let theme_path = home.join(".config/ghostty/themes/Neutral Dark");
        if let Ok(raw) = fs::read_to_string(&theme_path) {
            let mut out = String::with_capacity(raw.len() + 16);
            for line in raw.lines() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("background = #") || trimmed.starts_with("background=#") {
                    out.push_str(&format!("background = {bg_hex}\n"));
                } else if trimmed.starts_with("foreground = #") || trimmed.starts_with("foreground=#") {
                    out.push_str(&format!("foreground = {fg_hex}\n"));
                } else if trimmed.starts_with("cursor-text = #") || trimmed.starts_with("cursor-text=#") {
                    out.push_str(&format!("cursor-text = {bg_hex}\n"));
                } else if trimmed.starts_with("selection-background = #")
                    || trimmed.starts_with("selection-background=#")
                {
                    out.push_str(&format!("selection-background = {sel_hex}\n"));
                } else {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            let norm_raw = if raw.ends_with('\n') {
                raw
            } else {
                format!("{raw}\n")
            };
            if out != norm_raw {
                let tmp = theme_path.with_extension("tmp");
                if fs::write(&tmp, out).is_ok() && fs::rename(&tmp, &theme_path).is_ok() {
                    changed = true;
                }
            }
        }

        let cfg_path = home.join(".config/ghostty/config.ghostty");
        if let Ok(graw) = fs::read_to_string(&cfg_path) {
            let mut gout = String::with_capacity(graw.len() + 32);
            let mut found = false;
            for line in graw.lines() {
                let t = line.trim_start();
                if t.starts_with("background-opacity") {
                    gout.push_str(&format!("background-opacity = {op_str}\n"));
                    found = true;
                } else {
                    gout.push_str(line);
                    gout.push('\n');
                }
            }
            if !found {
                gout.push_str(&format!("background-opacity = {op_str}\n"));
            }
            let norm_graw = if graw.ends_with('\n') {
                graw
            } else {
                format!("{graw}\n")
            };
            if gout != norm_graw {
                let gtmp = cfg_path.with_extension("ghostty.tmp");
                if fs::write(&gtmp, gout).is_ok() && fs::rename(&gtmp, &cfg_path).is_ok() {
                    changed = true;
                }
            }
        }

        if changed {
            let _ = std::process::Command::new("pkill")
                .args(["-USR2", "-x", "ghostty"])
                .status();
        }
    });
}

pub fn load_effective_theme(cfg: &ShellConfig) -> Theme {
    load_effective_theme_with_sync(cfg, true)
}

pub fn load_effective_theme_with_sync(cfg: &ShellConfig, sync_apps: bool) -> Theme {
    let mut t = if cfg.tonal_from_wallpaper {
        let wp = get_current_wallpaper();
        if let Some(cw) = load_cached_wallpaper(&wp) {
            if cw.tonal_sat > 0 {
                build_tonal_theme(cw.tonal_hue, cw.tonal_sat)
            } else {
                Theme::default()
            }
        } else {
            load_theme()
        }
    } else {
        build_tonal_theme(cfg.custom_hue as f32, cfg.custom_sat)
    };
    t.apply_text_colors(cfg);
    adjust_surface_rgb(&mut t.bg, cfg.bar_tone);
    t.apply_surface_style(cfg.bar_opacity, cfg.widget_opacity, cfg.widget_tone);
    t.apply_border_color(cfg.border_custom_color, cfg.border_hue, cfg.border_sat);
    if sync_apps {
        let win_op = effective_window_opacity(cfg);
        sync_gtk_wallpaper_colors(&t, win_op);
        sync_ghostty_wallpaper_colors(&t, win_op, cfg.fg_main_custom);
    }
    t
}

struct CachedWallpaper {
    path: String,
    iw: u32,
    ih: u32,
    rgb: Vec<u8>,
    tonal_hue: f32,
    tonal_sat: u8,
}

pub struct BarBlurStrip {
    pub width: u32,
    pub height: u32,
    pub premul_rgba: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq)]
struct BarBlurKey {
    path: String,
    mon_w: u32,
    mon_h: u32,
    bar_w: u32,
    bar_h: u32,
    edge: BarEdge,
    edge_margin: u32,
    side_margin: u32,
    strength: u8,
    dim_pct: u8,
}

static WALLPAPER_CACHE: OnceLock<Mutex<Option<Arc<CachedWallpaper>>>> = OnceLock::new();
static BAR_BLUR_CACHE: OnceLock<Mutex<Vec<(BarBlurKey, Arc<BarBlurStrip>)>>> = OnceLock::new();

fn load_cached_wallpaper(path: &str) -> Option<Arc<CachedWallpaper>> {
    if path.is_empty() {
        return None;
    }
    let cache = WALLPAPER_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some(ref cw) = *guard {
            if cw.path == path {
                return Some(Arc::clone(cw));
            }
        }
    }
    let img = crate::system::load_wallpaper_dynamic_image(path, 1024, 1024)?;
    let w = img.width().max(1);
    let h = img.height().max(1);
    let max_dim = w.max(h);
    let resized = if max_dim > 1024 {
        let sc = 1024.0 / (max_dim as f32);
        let nw = ((w as f32) * sc).round().max(1.0) as u32;
        let nh = ((h as f32) * sc).round().max(1.0) as u32;
        img.resize_exact(nw, nh, FilterType::Triangle)
    } else {
        img
    };
    let rgb_img = resized.to_rgb8();
    let iw = rgb_img.width();
    let ih = rgb_img.height();
    let rgb = rgb_img.into_raw();

    // Extract dominant wallpaper hue + saturation natively in Rust
    let mut cos_sum = 0.0f64;
    let mut sin_sum = 0.0f64;
    let mut sat_sum = 0.0f64;
    let mut weight_sum = 0.0f64;
    let mut colorful_cnt = 0usize;
    let mut total_cnt = 0usize;
    for chunk in rgb.chunks_exact(3).step_by(4) {
        total_cnt += 1;
        let (hue, l, s) = rgb_to_hls(Rgba::new(chunk[0], chunk[1], chunk[2], 255));
        if !(0.08..=0.92).contains(&l) || s < 0.14 {
            continue;
        }
        colorful_cnt += 1;
        let mid_w = (1.0 - (2.0 * l - 1.0).abs()).max(0.15) as f64;
        let wt = (s as f64) * mid_w;
        let rad = (hue as f64).to_radians();
        cos_sum += rad.cos() * wt;
        sin_sum += rad.sin() * wt;
        sat_sum += (s as f64) * wt;
        weight_sum += wt;
    }
    let (tonal_hue, tonal_sat) =
        if total_cnt > 0 && colorful_cnt * 33 >= total_cnt && weight_sum > 0.001 {
            let h_deg = sin_sum.atan2(cos_sum).to_degrees().rem_euclid(360.0) as f32;
            let avg_s = (sat_sum / weight_sum) as f32;
            (h_deg, (avg_s * 100.0).clamp(38.0, 92.0).round() as u8)
        } else {
            (0.0, 0)
        };

    let arc = Arc::new(CachedWallpaper {
        path: path.to_string(),
        iw,
        ih,
        rgb,
        tonal_hue,
        tonal_sat,
    });
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(Arc::clone(&arc));
    }
    Some(arc)
}

fn tonal_hs_from_cached(cw: &CachedWallpaper) -> (u16, u8) {
    if cw.tonal_sat > 0 {
        let hue = (cw.tonal_hue.round().rem_euclid(360.0) as u16) % 360;
        (hue, cw.tonal_sat)
    } else {
        (0, 0)
    }
}

pub fn current_wallpaper_tonal_hs(path: &str) -> Option<(u16, u8)> {
    let cw = load_cached_wallpaper(path)?;
    Some(tonal_hs_from_cached(&cw))
}

pub fn cached_wallpaper_tonal_hs(path: &str) -> Option<(u16, u8)> {
    if path.is_empty() {
        return None;
    }
    let cache = WALLPAPER_CACHE.get_or_init(|| Mutex::new(None));
    let guard = cache.lock().ok()?;
    let cw = guard.as_ref()?;
    if cw.path == path {
        Some(tonal_hs_from_cached(cw))
    } else {
        None
    }
}

fn sample_rgb_bilinear(rgb: &[u8], iw: u32, ih: u32, fx: f32, fy: f32) -> [f32; 3] {
    let x = fx.clamp(0.0, (iw - 1) as f32);
    let y = fy.clamp(0.0, (ih - 1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(iw - 1);
    let y1 = (y0 + 1).min(ih - 1);
    let tx = x - (x0 as f32);
    let ty = y - (y0 as f32);

    let px = |px_x: u32, px_y: u32| -> [f32; 3] {
        let idx = ((px_y * iw + px_x) * 3) as usize;
        [rgb[idx] as f32, rgb[idx + 1] as f32, rgb[idx + 2] as f32]
    };
    let c00 = px(x0, y0);
    let c10 = px(x1, y0);
    let c01 = px(x0, y1);
    let c11 = px(x1, y1);
    let mut out = [0.0f32; 3];
    for ch in 0..3 {
        let top = c00[ch] + (c10[ch] - c00[ch]) * tx;
        let bot = c01[ch] + (c11[ch] - c01[ch]) * tx;
        out[ch] = top + (bot - top) * ty;
    }
    out
}

fn box_blur_clamp(src: &[f32], tmp: &mut [f32], dst: &mut [f32], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as f32;
    // Horizontal pass (with exact edge clamping, no dark edge fade)
    for y in 0..h {
        let row = y * w * 3;
        let mut s0 = src[row] * (r as f32);
        let mut s1 = src[row + 1] * (r as f32);
        let mut s2 = src[row + 2] * (r as f32);
        for k in 0..=r {
            let idx = row + k.min(w - 1) * 3;
            s0 += src[idx];
            s1 += src[idx + 1];
            s2 += src[idx + 2];
        }
        for x in 0..w {
            let o = row + x * 3;
            tmp[o] = s0 / win;
            tmp[o + 1] = s1 / win;
            tmp[o + 2] = s2 / win;
            let add_x = (x + r + 1).min(w - 1);
            let rem_x = x.saturating_sub(r);
            let ia = row + add_x * 3;
            let ir = row + rem_x * 3;
            s0 += src[ia] - src[ir];
            s1 += src[ia + 1] - src[ir + 1];
            s2 += src[ia + 2] - src[ir + 2];
        }
    }
    // Vertical pass (with exact edge clamping, no dark edge fade)
    for x in 0..w {
        let top_idx = x * 3;
        let mut s0 = tmp[top_idx] * (r as f32);
        let mut s1 = tmp[top_idx + 1] * (r as f32);
        let mut s2 = tmp[top_idx + 2] * (r as f32);
        for k in 0..=r {
            let idx = (k.min(h - 1) * w + x) * 3;
            s0 += tmp[idx];
            s1 += tmp[idx + 1];
            s2 += tmp[idx + 2];
        }
        for y in 0..h {
            let o = (y * w + x) * 3;
            dst[o] = s0 / win;
            dst[o + 1] = s1 / win;
            dst[o + 2] = s2 / win;
            let add_y = (y + r + 1).min(h - 1);
            let rem_y = y.saturating_sub(r);
            let ia = (add_y * w + x) * 3;
            let ir = (rem_y * w + x) * 3;
            s0 += tmp[ia] - tmp[ir];
            s1 += tmp[ia + 1] - tmp[ir + 1];
            s2 += tmp[ia + 2] - tmp[ir + 2];
        }
    }
}

pub fn get_bar_blur_strip(
    wp_path: &str,
    mon_w: u32,
    mon_h: u32,
    bar_w: u32,
    bar_h: u32,
    edge: BarEdge,
    edge_margin: u32,
    side_margin: u32,
    strength: u8,
    dim_pct: u8,
) -> Option<Arc<BarBlurStrip>> {
    if wp_path.is_empty() || mon_w == 0 || mon_h == 0 || bar_w == 0 || bar_h == 0 {
        return None;
    }
    let s_clamped = strength.clamp(1, 15);
    let dim_clamped = dim_pct.min(85);
    let key = BarBlurKey {
        path: wp_path.to_string(),
        mon_w,
        mon_h,
        bar_w,
        bar_h,
        edge,
        edge_margin,
        side_margin,
        strength: s_clamped,
        dim_pct: dim_clamped,
    };
    let cache = BAR_BLUR_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(guard) = cache.lock() {
        if let Some((_, strip)) = guard.iter().find(|(k, _)| *k == key) {
            return Some(Arc::clone(strip));
        }
    }

    let cw = load_cached_wallpaper(wp_path)?;
    let mw = mon_w as f32;
    let mh = mon_h as f32;
    let iw = cw.iw as f32;
    let ih = cw.ih as f32;
    let cov = (mw / iw).max(mh / ih);
    let vis_w = mw / cov;
    let vis_h = mh / cov;
    let vis_x0 = (iw - vis_w) * 0.5;
    let vis_y0 = (ih - vis_h) * 0.5;

    // Half-res strip with inward context padding so Gaussian blur blends seamlessly with the wallpaper
    let sw = (bar_w / 2).max(16) as usize;
    let sh = (bar_h / 2).max(12) as usize;
    let pad = ((s_clamped as f32) * 1.4).ceil() as usize;
    let em = edge_margin as f32;
    let sm = side_margin as f32;
    let (lw, lh, lx0, ly0, buf_w, buf_h, crop_x, crop_y) = match edge {
        BarEdge::Bottom => {
            let max_extra = ((mh as usize) / 2).saturating_sub(sh);
            let ep = pad.min(max_extra);
            let bh = sh + ep;
            let logical_h = (bar_h as f32) + (ep as f32) * 2.0;
            (bar_w as f32, logical_h, sm, (mh - em - logical_h).max(0.0), sw, bh, 0usize, ep)
        }
        BarEdge::Top => {
            let max_extra = ((mh as usize) / 2).saturating_sub(sh);
            let ep = pad.min(max_extra);
            let bh = sh + ep;
            let logical_h = (bar_h as f32) + (ep as f32) * 2.0;
            (bar_w as f32, logical_h, sm, em.max(0.0), sw, bh, 0usize, 0usize)
        }
        BarEdge::Left => {
            let max_extra = ((mw as usize) / 2).saturating_sub(sw);
            let ep = pad.min(max_extra);
            let bw = sw + ep;
            let logical_w = (bar_w as f32) + (ep as f32) * 2.0;
            (logical_w, bar_h as f32, em.max(0.0), sm, bw, sh, 0usize, 0usize)
        }
        BarEdge::Right => {
            let max_extra = ((mw as usize) / 2).saturating_sub(sw);
            let ep = pad.min(max_extra);
            let bw = sw + ep;
            let logical_w = (bar_w as f32) + (ep as f32) * 2.0;
            (logical_w, bar_h as f32, (mw - em - logical_w).max(0.0), sm, bw, sh, ep, 0usize)
        }
    };

    let len = buf_w * buf_h * 3;
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    let mut tmp = vec![0.0f32; len];
    let dim_mul = 1.0 - (dim_clamped as f32) / 100.0;
    for py in 0..buf_h {
        let mon_y = ly0 + ((py as f32 + 0.5) / (buf_h as f32)) * lh;
        let fy = vis_y0 + (mon_y / mh) * vis_h;
        for px in 0..buf_w {
            let mon_x = lx0 + ((px as f32 + 0.5) / (buf_w as f32)) * lw;
            let fx = vis_x0 + (mon_x / mw) * vis_w;
            let c = sample_rgb_bilinear(&cw.rgb, cw.iw, cw.ih, fx, fy);
            let idx = (py * buf_w + px) * 3;
            a[idx] = c[0] * dim_mul;
            a[idx + 1] = c[1] * dim_mul;
            a[idx + 2] = c[2] * dim_mul;
        }
    }

    let r = ((s_clamped as f32) * 0.85).round().max(1.0) as usize;
    box_blur_clamp(&a, &mut tmp, &mut b, buf_w, buf_h, r);
    box_blur_clamp(&b, &mut tmp, &mut a, buf_w, buf_h, r);
    box_blur_clamp(&a, &mut tmp, &mut b, buf_w, buf_h, r);

    let premul_rgba = apply_glass_blur_postprocess(&b, buf_w, crop_x, crop_y, sw, sh);

    let strip = Arc::new(BarBlurStrip {
        width: sw as u32,
        height: sh as u32,
        premul_rgba,
    });
    if let Ok(mut guard) = cache.lock() {
        guard.retain(|(k, _)| *k != key);
        if guard.len() >= 8 {
            guard.remove(0);
        }
        guard.push((key, Arc::clone(&strip)));
    }
    Some(strip)
}

fn apply_glass_blur_postprocess(
    rgb: &[f32],
    buf_w: usize,
    crop_x: usize,
    crop_y: usize,
    out_w: usize,
    out_h: usize,
) -> Vec<u8> {
    let mut premul_rgba = vec![255u8; out_w * out_h * 4];
    for y in 0..out_h {
        let sy = crop_y + y;
        for x in 0..out_w {
            let sx = crop_x + x;
            let si = (sy * buf_w + sx) * 3;
            let di = (y * out_w + x) * 4;
            let avg = (rgb[si] + rgb[si + 1] + rgb[si + 2]) / 3.0;
            // Subtle glass brightness/saturation matching compositor frosted glass, zero dark edge fade
            for c_off in 0..3 {
                let v = (avg + (rgb[si + c_off] - avg) * 1.08) * 0.96;
                premul_rgba[di + c_off] = v.round().clamp(0.0, 255.0) as u8;
            }
            premul_rgba[di + 3] = 255;
        }
    }
    premul_rgba
}

#[derive(Clone)]
pub struct MenuBlurBackdrop {
    pub raw_w: u32,
    pub raw_h: u32,
    raw_rgb: Vec<u8>,
    pub cap_h: u32,
    blurred_strength: u8,
    pub blurred_rgba: Vec<u8>,
}

impl MenuBlurBackdrop {
    #[allow(clippy::too_many_arguments)]
    pub fn from_shm_capture(
        data: &[u8],
        buf_w: u32,
        buf_h: u32,
        stride: u32,
        format: wl_shm::Format,
        y_invert: bool,
        cap_w: u32,
        cap_h: u32,
        strength: u8,
    ) -> Option<Self> {
        if buf_w == 0 || buf_h == 0 || stride < buf_w * 4 || cap_w == 0 || cap_h == 0 {
            return None;
        }
        let needed = (stride as usize).checked_mul(buf_h as usize)?;
        if data.len() < needed {
            return None;
        }
        let raw_w = (cap_w / 2).max(16);
        let raw_h = (cap_h / 2).max(16);
        let is_abgr = matches!(format, wl_shm::Format::Abgr8888 | wl_shm::Format::Xbgr8888);
        let mut raw_rgb = vec![0u8; (raw_w as usize) * (raw_h as usize) * 3];
        for py in 0..raw_h {
            let mut sy = (((py as f32 + 0.5) / raw_h as f32) * buf_h as f32) as u32;
            sy = sy.min(buf_h - 1);
            if y_invert {
                sy = buf_h - 1 - sy;
            }
            let row_off = (sy as usize) * (stride as usize);
            for px in 0..raw_w {
                let sx = ((((px as f32 + 0.5) / raw_w as f32) * buf_w as f32) as u32).min(buf_w - 1);
                let so = row_off + (sx as usize) * 4;
                let di = ((py * raw_w + px) as usize) * 3;
                if is_abgr {
                    raw_rgb[di] = data[so];
                    raw_rgb[di + 1] = data[so + 1];
                    raw_rgb[di + 2] = data[so + 2];
                } else {
                    raw_rgb[di] = data[so + 2];
                    raw_rgb[di + 1] = data[so + 1];
                    raw_rgb[di + 2] = data[so];
                }
            }
        }
        let mut bd = Self {
            raw_w,
            raw_h,
            raw_rgb,
            cap_h,
            blurred_strength: 0,
            blurred_rgba: Vec::new(),
        };
        bd.ensure_blurred(strength);
        Some(bd)
    }

    pub fn ensure_blurred(&mut self, strength: u8) {
        let s_clamped = strength.clamp(1, 15);
        if self.blurred_strength == s_clamped && !self.blurred_rgba.is_empty() {
            return;
        }
        let w = self.raw_w as usize;
        let h = self.raw_h as usize;
        let len = w * h * 3;
        let mut a: Vec<f32> = self.raw_rgb.iter().map(|&v| v as f32).collect();
        let mut b = vec![0.0f32; len];
        let mut tmp = vec![0.0f32; len];
        let r = ((s_clamped as f32) * 0.60).round().max(1.0) as usize;
        box_blur_clamp(&a, &mut tmp, &mut b, w, h, r);
        box_blur_clamp(&b, &mut tmp, &mut a, w, h, r);
        box_blur_clamp(&a, &mut tmp, &mut b, w, h, r);
        self.blurred_rgba = apply_glass_blur_postprocess(&b, w, 0, 0, w, h);
        self.blurred_strength = s_clamped;
    }

    pub fn slice_for_height(&self, cur_h: u32, bottom_aligned: bool) -> (u32, u32, &[u8]) {
        if cur_h >= self.cap_h || self.cap_h == 0 || self.raw_h == 0 {
            return (self.raw_w, self.raw_h, &self.blurred_rgba);
        }
        let sub_h = (((cur_h as f32 / self.cap_h as f32) * self.raw_h as f32).round() as u32)
            .clamp(1, self.raw_h);
        let row_bytes = (self.raw_w as usize) * 4;
        let start_row = if bottom_aligned {
            (self.raw_h - sub_h) as usize
        } else {
            0
        };
        let start = start_row * row_bytes;
        let end = (start_row + sub_h as usize) * row_bytes;
        (self.raw_w, sub_h, &self.blurred_rgba[start..end])
    }
}

#[cfg(test)]
mod tests {
    use super::{adjust_surface_rgb, build_tonal_theme, Rgba};

    #[test]
    fn auto_border_harmonizes_with_dark_light_glass_and_custom_override() {
        let mut dark = build_tonal_theme(0.0, 0);
        adjust_surface_rgb(&mut dark.bg, -100);
        dark.apply_surface_style(50, 10, 100);
        dark.apply_border_color(false, 200, 0);
        assert_eq!(dark.border, Rgba::new(255, 255, 255, 48));

        let mut light = build_tonal_theme(0.0, 0);
        adjust_surface_rgb(&mut light.bg, 100);
        light.apply_surface_style(60, 10, 0);
        light.apply_border_color(false, 200, 0);
        assert_eq!(light.border, Rgba::new(0, 0, 0, 42));

        let mut custom = build_tonal_theme(0.0, 0);
        adjust_surface_rgb(&mut custom.bg, -100);
        custom.apply_surface_style(50, 10, 100);
        custom.apply_border_color(true, 200, 0);
        assert_eq!(custom.border.a, 170);
    }
}
