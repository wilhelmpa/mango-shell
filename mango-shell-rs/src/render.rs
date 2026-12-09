use crate::theme::Rgba;
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use tiny_skia::{
    FillRule, LineCap, Mask, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

pub struct TextEngine {
    pub font_system: FontSystem,
    pub swash_cache: SwashCache,
    pub ui_family: &'static str,
    pub font_scale: f32,
    pub font_weight: Weight,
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
            font_weight: Weight::MEDIUM,
        }
    }

    pub fn set_font_scale_pct(&mut self, pct: u8) {
        self.font_scale = (pct.clamp(85, 130) as f32) / 100.0;
    }

    pub fn set_font_weight(&mut self, weight: u16) {
        let w = match weight {
            0..=349 => 300,
            350..=449 => 400,
            450..=549 => 500,
            550..=649 => 600,
            _ => 700,
        };
        self.font_weight = Weight(w);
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
            .weight(self.font_weight);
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

    /// Exact symmetric rounded-rect fill with hard 1-bit outer alpha edge (no partial-alpha
    /// fringe pixels). Used for surfaces behind scenefx `transparency_mask_source` blur, where
    /// any pixel with `alpha > 0` triggers full-strength 100% blur in the stencil buffer.
    #[allow(dead_code)]
    pub fn fill_rounded_rect_hard(&mut self, r: f32, color: Rgba) {
        if color.a == 0 {
            return;
        }
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        let sc = self.scale.max(1) as f32;
        let r_px = (r * sc).max(0.0).min(pw as f32 * 0.5).min(ph as f32 * 0.5);
        let r2 = r_px * r_px;
        let pw_f = pw as f32;
        let ph_f = ph as f32;
        let a = color.a as u32;
        let pr = ((color.r as u32 * a + 127) / 255) as u8;
        let pg = ((color.g as u32 * a + 127) / 255) as u8;
        let pb = ((color.b as u32 * a + 127) / 255) as u8;
        let pa = color.a;
        let data = self.pixmap.data_mut();
        for py in 0..ph {
            let fy = py as f32 + 0.5;
            let in_top = fy < r_px;
            let in_bot = fy > ph_f - r_px;
            let dy = if in_top {
                r_px - fy
            } else if in_bot {
                fy - (ph_f - r_px)
            } else {
                0.0
            };
            let dy2 = dy * dy;
            let row_off = py * pw * 4;
            for px in 0..pw {
                if in_top || in_bot {
                    let fx = px as f32 + 0.5;
                    let dx = if fx < r_px {
                        r_px - fx
                    } else if fx > pw_f - r_px {
                        fx - (pw_f - r_px)
                    } else {
                        0.0
                    };
                    if dx > 0.0 && dx * dx + dy2 > r2 {
                        continue;
                    }
                }
                let idx = row_off + px * 4;
                data[idx] = pr;
                data[idx + 1] = pg;
                data[idx + 2] = pb;
                data[idx + 3] = pa;
            }
        }
    }

    /// Zero out any stray outer-corner pixels outside the exact symmetric rounded-rect SDF
    /// (e.g. anti-aliased stroke spillover when `overlay_border` is enabled alongside blur).
    #[allow(dead_code)]
    pub fn clip_rounded_rect_hard(&mut self, r: f32) {
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        let sc = self.scale.max(1) as f32;
        let r_px = (r * sc).max(0.0).min(pw as f32 * 0.5).min(ph as f32 * 0.5);
        if r_px <= 0.0 {
            return;
        }
        let r2 = r_px * r_px;
        let pw_f = pw as f32;
        let ph_f = ph as f32;
        let band = (r_px.ceil() as usize).min(pw).min(ph);
        let data = self.pixmap.data_mut();
        let clear_corner = |data: &mut [u8],
                            y_range: std::ops::Range<usize>,
                            x_range: std::ops::Range<usize>,
                            cx: f32,
                            cy: f32| {
            for py in y_range {
                let dy = (py as f32 + 0.5) - cy;
                let dy2 = dy * dy;
                let row_off = py * pw * 4;
                for px in x_range.clone() {
                    let dx = (px as f32 + 0.5) - cx;
                    if dx * dx + dy2 > r2 {
                        let idx = row_off + px * 4;
                        data[idx] = 0;
                        data[idx + 1] = 0;
                        data[idx + 2] = 0;
                        data[idx + 3] = 0;
                    }
                }
            }
        };
        clear_corner(data, 0..band, 0..band, r_px, r_px);
        clear_corner(data, 0..band, (pw - band)..pw, pw_f - r_px, r_px);
        clear_corner(data, (ph - band)..ph, 0..band, r_px, ph_f - r_px);
        clear_corner(data, (ph - band)..ph, (pw - band)..pw, pw_f - r_px, ph_f - r_px);
    }

    /// Anti-aliased SDF rounded-rect corner clip for natively blurred overlay surfaces.
    pub fn clip_rounded_rect_aa(&mut self, r: f32) {
        let pw = self.pixmap.width() as usize;
        let ph = self.pixmap.height() as usize;
        let sc = self.scale.max(1) as f32;
        let r_px = (r * sc).max(0.0).min(pw as f32 * 0.5).min(ph as f32 * 0.5);
        if r_px <= 0.0 {
            return;
        }
        let pw_f = pw as f32;
        let ph_f = ph as f32;
        let band = ((r_px + 1.0).ceil() as usize).min(pw).min(ph);
        let data = self.pixmap.data_mut();
        let clip_corner = |data: &mut [u8],
                           y_range: std::ops::Range<usize>,
                           x_range: std::ops::Range<usize>,
                           cx: f32,
                           cy: f32| {
            for py in y_range {
                let dy = (py as f32 + 0.5) - cy;
                let dy2 = dy * dy;
                let row_off = py * pw * 4;
                for px in x_range.clone() {
                    let dx = (px as f32 + 0.5) - cx;
                    let dist = (dx * dx + dy2).sqrt() - r_px;
                    if dist >= 0.5 {
                        let idx = row_off + px * 4;
                        data[idx] = 0;
                        data[idx + 1] = 0;
                        data[idx + 2] = 0;
                        data[idx + 3] = 0;
                    } else if dist > -0.5 {
                        let cov = (0.5 - dist).clamp(0.0, 1.0);
                        let idx = row_off + px * 4;
                        data[idx] = ((data[idx] as f32) * cov).round() as u8;
                        data[idx + 1] = ((data[idx + 1] as f32) * cov).round() as u8;
                        data[idx + 2] = ((data[idx + 2] as f32) * cov).round() as u8;
                        data[idx + 3] = ((data[idx + 3] as f32) * cov).round() as u8;
                    }
                }
            }
        };
        clip_corner(data, 0..band, 0..band, r_px, r_px);
        clip_corner(data, 0..band, (pw - band)..pw, pw_f - r_px, r_px);
        clip_corner(data, (ph - band)..ph, 0..band, r_px, ph_f - r_px);
        clip_corner(data, (ph - band)..ph, (pw - band)..pw, pw_f - r_px, ph_f - r_px);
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
        let need = (src_w * src_h * 4) as usize;
        if src_w == 0 || src_h == 0 || src_rgba.len() < need {
            return;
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
        if already_premultiplied {
            if let Some(src_ref) = tiny_skia::PixmapRef::from_bytes(&src_rgba[..need], src_w, src_h) {
                self.pixmap
                    .draw_pixmap(0, 0, src_ref, &paint, transform, None);
            }
            return;
        }
        let Some(mut src_pm) = Pixmap::new(src_w, src_h) else {
            return;
        };
        let dst = src_pm.data_mut();
        for (i, ch) in src_rgba[..need].chunks_exact(4).enumerate() {
            let a = ch[3] as u32;
            dst[i * 4] = ((ch[0] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 1] = ((ch[1] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 2] = ((ch[2] as u32 * a + 127) / 255) as u8;
            dst[i * 4 + 3] = ch[3];
        }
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
            .weight(engine.font_weight);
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
