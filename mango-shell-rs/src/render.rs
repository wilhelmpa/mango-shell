use crate::theme::Rgba;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use tiny_skia::{
    FillRule, LineCap, Mask, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

const UI_FONT_WEIGHT: Weight = Weight::MEDIUM;

pub struct TextEngine {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
    pub ui_family: &'static str,
    pub font_scale: f32,
}

impl TextEngine {
    pub fn new() -> Self {
        let font_system = FontSystem::new();
        let has_inter = font_system
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n == "Inter"));
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            ui_family: if has_inter { "Inter" } else { "Adwaita Sans" },
            font_scale: 1.0,
        }
    }

    pub fn set_font_scale_pct(&mut self, pct: u8) {
        self.font_scale = (pct.clamp(85, 130) as f32) / 100.0;
    }

    pub fn measure_width(&mut self, text: &str, font_px: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let eff_px = (font_px * self.font_scale).max(6.0);
        let metrics = Metrics::new(eff_px, eff_px * 1.35);
        let mut buf = Buffer::new(&mut self.font_system, metrics);
        let attrs = Attrs::new()
            .family(Family::Name(self.ui_family))
            .weight(UI_FONT_WEIGHT);
        buf.set_size(&mut self.font_system, Some(10_000.0), Some(eff_px * 2.0));
        buf.set_text(&mut self.font_system, text, attrs, Shaping::Advanced);
        buf.shape_until_scroll(&mut self.font_system, false);
        buf.layout_runs()
            .next()
            .map(|r| r.line_w)
            .unwrap_or(0.0)
    }

    pub fn ellipsize(&mut self, text: &str, font_px: f32, max_w: f32) -> String {
        if self.measure_width(text, font_px) <= max_w {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let cand: String = chars.iter().collect::<String>() + "…";
            if self.measure_width(&cand, font_px) <= max_w {
                return cand;
            }
        }
        "…".to_string()
    }
}

pub struct Canvas {
    pub pixmap: Pixmap,
    pub scale: i32,
}

impl Canvas {
    pub fn new(logical_w: u32, logical_h: u32, scale: i32) -> Option<Self> {
        let s = scale.max(1) as u32;
        let pw = (logical_w * s).max(1);
        let ph = (logical_h * s).max(1);
        let pixmap = Pixmap::new(pw, ph)?;
        Some(Self {
            pixmap,
            scale: scale.max(1),
        })
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let sc = self.scale as f32;
        let Some(rect) = Rect::from_xywh(x * sc, y * sc, w * sc, h * sc) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
        let sc = self.scale as f32;
        let Some(path) = rounded_rect_path(x * sc, y * sc, w * sc, h * sc, r * sc) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke_w: f32,
        color: Rgba,
    ) {
        let sc = self.scale as f32;
        let half = (stroke_w * sc) * 0.5;
        let Some(path) = rounded_rect_path(
            x * sc + half,
            y * sc + half,
            (w * sc - stroke_w * sc).max(1.0),
            (h * sc - stroke_w * sc).max(1.0),
            (r * sc - half).max(0.0),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        let mut stroke = Stroke::default();
        stroke.width = stroke_w * sc;
        stroke.line_cap = LineCap::Round;
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let sc = self.scale as f32;
        let Some(path) = PathBuilder::from_circle(cx * sc, cy * sc, r * sc) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(color.to_skia());
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn blit_rgba_rounded(
        &mut self,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        r: f32,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
    ) {
        if src_w == 0 || src_h == 0 || src_rgba.len() < (src_w * src_h * 4) as usize {
            return;
        }
        let Some(mut src_pm) = Pixmap::new(src_w, src_h) else {
            return;
        };
        let dst = src_pm.data_mut();
        for (i, ch) in src_rgba.chunks_exact(4).enumerate() {
            let a = ch[3] as u32;
            dst[i * 4] = ((ch[0] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 1] = ((ch[1] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 2] = ((ch[2] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 3] = ch[3];
        }

        let sc = self.scale as f32;
        let px = dx * sc;
        let py = dy * sc;
        let pw = dw * sc;
        let ph = dh * sc;
        let Some(path) = rounded_rect_path(px, py, pw, ph, r * sc) else {
            return;
        };
        let Some(mut mask) = Mask::new(self.pixmap.width(), self.pixmap.height()) else {
            return;
        };
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());

        let sx = pw / (src_w as f32);
        let sy = ph / (src_h as f32);
        let transform = Transform::from_scale(sx, sy).post_translate(px, py);
        let mut paint = tiny_skia::PixmapPaint::default();
        paint.quality = tiny_skia::FilterQuality::Bilinear;
        self.pixmap
            .draw_pixmap(0, 0, src_pm.as_ref(), &paint, transform, Some(&mask));
    }

    pub fn blit_rgba(
        &mut self,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
        already_premultiplied: bool,
    ) {
        self.blit_rgba_alpha(
            dx,
            dy,
            dw,
            dh,
            src_w,
            src_h,
            src_rgba,
            already_premultiplied,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_rgba_alpha(
        &mut self,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        src_w: u32,
        src_h: u32,
        src_rgba: &[u8],
        already_premultiplied: bool,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 || src_rgba.len() < (src_w * src_h * 4) as usize {
            return;
        }
        let Some(mut src_pm) = Pixmap::new(src_w, src_h) else {
            return;
        };
        let dst = src_pm.data_mut();
        if already_premultiplied {
            dst.copy_from_slice(&src_rgba[..(src_w * src_h * 4) as usize]);
        } else {
            for (i, ch) in src_rgba[..(src_w * src_h * 4) as usize]
                .chunks_exact(4)
                .enumerate()
            {
                let a = ch[3] as u32;
                dst[i * 4] = ((ch[0] as u32 * a + 127) / 255) as u8;
                dst[i * 4 + 1] = ((ch[1] as u32 * a + 127) / 255) as u8;
                dst[i * 4 + 2] = ((ch[2] as u32 * a + 127) / 255) as u8;
                dst[i * 4 + 3] = ch[3];
            }
        }
        let sc = self.scale as f32;
        let px = dx * sc;
        let py = dy * sc;
        let sx = (dw * sc) / (src_w as f32);
        let sy = (dh * sc) / (src_h as f32);
        let transform = Transform::from_scale(sx, sy).post_translate(px, py);
        let mut paint = tiny_skia::PixmapPaint::default();
        paint.quality = tiny_skia::FilterQuality::Bilinear;
        paint.opacity = opacity.clamp(0.0, 1.0);
        self.pixmap
            .draw_pixmap(0, 0, src_pm.as_ref(), &paint, transform, None);
    }

    pub fn blit_canvas(&mut self, dx: f32, dy: f32, src: &Canvas) {
        let sc = self.scale as f32;
        let paint = tiny_skia::PixmapPaint::default();
        self.pixmap.draw_pixmap(
            (dx * sc).round() as i32,
            (dy * sc).round() as i32,
            src.pixmap.as_ref(),
            &paint,
            Transform::identity(),
            None,
        );
    }

    pub fn draw_text_left(
        &mut self,
        engine: &mut TextEngine,
        text: &str,
        x: f32,
        center_y: f32,
        font_px: f32,
        color: Rgba,
        max_w: Option<f32>,
    ) -> f32 {
        let disp = if let Some(mw) = max_w {
            engine.ellipsize(text, font_px, mw)
        } else {
            text.to_string()
        };
        self.draw_text_inner(engine, &disp, x, center_y, font_px, color)
    }

    pub fn draw_text_center(
        &mut self,
        engine: &mut TextEngine,
        text: &str,
        cx: f32,
        center_y: f32,
        font_px: f32,
        color: Rgba,
        max_w: Option<f32>,
    ) {
        let disp = if let Some(mw) = max_w {
            engine.ellipsize(text, font_px, mw)
        } else {
            text.to_string()
        };
        let w = engine.measure_width(&disp, font_px);
        self.draw_text_inner(engine, &disp, cx - w * 0.5, center_y, font_px, color);
    }

    pub fn draw_text_right(
        &mut self,
        engine: &mut TextEngine,
        text: &str,
        right_x: f32,
        center_y: f32,
        font_px: f32,
        color: Rgba,
    ) {
        let w = engine.measure_width(text, font_px);
        self.draw_text_inner(engine, text, right_x - w, center_y, font_px, color);
    }

    fn draw_text_inner(
        &mut self,
        engine: &mut TextEngine,
        text: &str,
        logical_x: f32,
        logical_center_y: f32,
        font_px: f32,
        color: Rgba,
    ) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let sc = self.scale as f32;
        let scaled_px = (font_px * engine.font_scale).max(6.0) * sc;
        let line_h = scaled_px * 1.3;
        let metrics = Metrics::new(scaled_px, line_h);
        let mut buf = Buffer::new(&mut engine.font_system, metrics);
        let attrs = Attrs::new()
            .family(Family::Name(engine.ui_family))
            .weight(UI_FONT_WEIGHT);
        buf.set_size(&mut engine.font_system, Some(10_000.0), Some(line_h * 1.5));
        buf.set_text(&mut engine.font_system, text, attrs, Shaping::Advanced);
        buf.shape_until_scroll(&mut engine.font_system, false);

        let line_w = buf
            .layout_runs()
            .next()
            .map(|r| r.line_w / sc)
            .unwrap_or(0.0);

        let ox = (logical_x * sc).round() as i32;
        let oy = (logical_center_y * sc - line_h * 0.5).round() as i32;
        let pw = self.pixmap.width() as i32;
        let ph = self.pixmap.height() as i32;
        let data = self.pixmap.data_mut();

        buf.draw(
            &mut engine.font_system,
            &mut engine.swash_cache,
            color.to_cosmic(),
            |gx, gy, _gw, _gh, gcol| {
                let px = ox + gx;
                let py = oy + gy;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let a = gcol.a() as u32;
                if a == 0 {
                    return;
                }
                let idx = ((py * pw + px) * 4) as usize;
                let sr = (gcol.r() as u32 * a + 127) / 255;
                let sg = (gcol.g() as u32 * a + 127) / 255;
                let sb = (gcol.b() as u32 * a + 127) / 255;
                let inv = 255 - a;
                data[idx] = (sr + (data[idx] as u32 * inv + 127) / 255).min(255) as u8;
                data[idx + 1] = (sg + (data[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
                data[idx + 2] = (sb + (data[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
                data[idx + 3] = (a + (data[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
            },
        );
        line_w
    }

    pub fn write_wl_argb8888(&self, dst: &mut [u8]) {
        let src = self.pixmap.data();
        let n = src.len().min(dst.len()) & !3;
        for (s, d) in src[..n].chunks_exact(4).zip(dst[..n].chunks_exact_mut(4)) {
            if s[3] == 0 {
                if d[3] != 0 || d[0] != 0 || d[1] != 0 || d[2] != 0 {
                    d[0] = 0;
                    d[1] = 0;
                    d[2] = 0;
                    d[3] = 0;
                }
            } else {
                d[0] = s[2]; // B
                d[1] = s[1]; // G
                d[2] = s[0]; // R
                d[3] = s[3]; // A
            }
        }
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
    if r <= 0.01 {
        let rect = Rect::from_xywh(x, y, w, h)?;
        return Some(PathBuilder::from_rect(rect));
    }
    let k = 0.5522848 * r;
    let x2 = x + w;
    let y2 = y + h;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x2 - r, y);
    pb.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    pb.line_to(x2, y2 - r);
    pb.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    pb.line_to(x + r, y2);
    pb.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
