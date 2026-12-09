use image::imageops::FilterType;
use std::f32::consts::TAU;
use std::sync::{Mutex, OnceLock};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, Mask, Paint, Path, PathBuilder, Pixmap, Point,
    RadialGradient, SpreadMode, Stroke, Transform,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimScene {
    FireplaceCabin,
    CozyRain,
    StarryNight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimRegionKind {
    CabinFire,
    CabinMug,
    CabinWindow,
    CabinSideWindow,
    FullCozyRain,
    FullStarryNight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimRegionSpec {
    pub kind: AnimRegionKind,
    pub nx: f32,
    pub ny: f32,
    pub nw: f32,
    pub nh: f32,
}

impl AnimRegionSpec {
    pub fn buffer_dims(
        &self,
        mon_log_w: u32,
        mon_log_h: u32,
        mon_scale: u32,
    ) -> (i32, i32, u32, u32, u32, u32, u32) {
        let s = mon_scale.max(1);
        if matches!(
            self.kind,
            AnimRegionKind::FullCozyRain | AnimRegionKind::FullStarryNight
        ) {
            let lw = mon_log_w.max(1);
            let lh = mon_log_h.max(1);
            return (0, 0, lw, lh, lw * s, lh * s, s);
        }
        let left = (self.nx * mon_log_w as f32).floor() as i32;
        let top = (self.ny * mon_log_h as f32).floor() as i32;
        let log_w = (self.nw * mon_log_w as f32).ceil().max(2.0) as u32;
        let log_h = (self.nh * mon_log_h as f32).ceil().max(2.0) as u32;
        let buf_w = (log_w * s).max(2);
        let buf_h = (log_h * s).max(2);
        (left, top, log_w, log_h, buf_w, buf_h, s)
    }
}

const CABIN_REGIONS: [AnimRegionSpec; 4] = [
    AnimRegionSpec {
        kind: AnimRegionKind::CabinFire,
        nx: 0.080,
        ny: 0.566,
        nw: 0.076,
        nh: 0.192,
    },
    AnimRegionSpec {
        kind: AnimRegionKind::CabinMug,
        nx: 0.402,
        ny: 0.558,
        nw: 0.056,
        nh: 0.179,
    },
    AnimRegionSpec {
        kind: AnimRegionKind::CabinWindow,
        nx: 0.244,
        ny: 0.264,
        nw: 0.512,
        nh: 0.402,
    },
    AnimRegionSpec {
        kind: AnimRegionKind::CabinSideWindow,
        nx: 0.784,
        ny: 0.056,
        nw: 0.216,
        nh: 0.726,
    },
];

const FULL_RAIN_REGIONS: [AnimRegionSpec; 1] = [AnimRegionSpec {
    kind: AnimRegionKind::FullCozyRain,
    nx: 0.0,
    ny: 0.0,
    nw: 1.0,
    nh: 1.0,
}];

const FULL_STAR_REGIONS: [AnimRegionSpec; 1] = [AnimRegionSpec {
    kind: AnimRegionKind::FullStarryNight,
    nx: 0.0,
    ny: 0.0,
    nw: 1.0,
    nh: 1.0,
}];

impl AnimScene {
    pub fn from_wallpaper_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.contains("lofi-fireplace-cabin") {
            Some(Self::FireplaceCabin)
        } else if lower.contains("lofi-rainy-desk")
            || lower.contains("lofi-window")
            || lower.contains("lofi-attic-rain")
            || lower.contains("lofi-bookshop-rain")
            || lower.contains("lofi-rooftop-greenhouse")
            || lower.contains("lofi-tokyo-alley")
            || lower.contains("lofi-tram-stop")
            || lower.contains("lofi-tea-tatami")
            || lower.contains("lofi-night-cafe")
            || lower.contains("lofi-train-dusk")
            || lower.contains("lofi-harbor-lighthouse")
        {
            Some(Self::CozyRain)
        } else if lower.contains("lofi-midnight-balcony")
            || lower.contains("lofi-observatory-loft")
            || lower.contains("lofi-vinyl-study")
            || lower.contains("lofi-synth-studio")
            || lower.contains("lofi-bakery-dawn")
            || lower.contains("lofi-liminal-forest")
            || lower.contains("lofi-bedroom")
        {
            Some(Self::StarryNight)
        } else {
            None
        }
    }

    pub fn regions(self) -> &'static [AnimRegionSpec] {
        match self {
            Self::FireplaceCabin => &CABIN_REGIONS,
            Self::CozyRain => &FULL_RAIN_REGIONS,
            Self::StarryNight => &FULL_STAR_REGIONS,
        }
    }
}

struct FirePatch {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
    flame_w: Vec<f32>,
}

struct MugSofaPatch {
    w: u32,
    h: u32,
    premul: Vec<u8>,
}

struct CabinSourcePatches {
    fire: FirePatch,
    mug: MugSofaPatch,
}

static PATCH_CACHE: OnceLock<Mutex<Option<(String, CabinSourcePatches)>>> = OnceLock::new();
static REGION_MASKS: OnceLock<Mutex<Vec<((AnimRegionKind, u32, u32), Mask)>>> = OnceLock::new();

fn build_region_mask(kind: AnimRegionKind, w_u: u32, h_u: u32) -> Option<Mask> {
    let spec = CABIN_REGIONS.iter().find(|r| r.kind == kind)?;
    let to_local = |pts: &[(f32, f32)]| -> Vec<(f32, f32)> {
        pts.iter()
            .map(|&(nx, ny)| ((nx - spec.nx) / spec.nw, (ny - spec.ny) / spec.nh))
            .collect()
    };
    match kind {
        AnimRegionKind::CabinFire => {
            let p = to_local(&[(0.084, 0.576), (0.151, 0.570), (0.151, 0.715), (0.084, 0.752)]);
            draw_poly_clip(w_u, h_u, &[&p])
        }
        AnimRegionKind::CabinWindow => {
            let top = to_local(&[(0.245, 0.266), (0.755, 0.266), (0.755, 0.358), (0.245, 0.358)]);
            let left = to_local(&[(0.245, 0.368), (0.300, 0.368), (0.300, 0.664), (0.245, 0.664)]);
            let mid = to_local(&[(0.300, 0.368), (0.704, 0.368), (0.704, 0.590), (0.300, 0.590)]);
            let right = to_local(&[(0.704, 0.368), (0.755, 0.368), (0.755, 0.664), (0.704, 0.664)]);
            draw_poly_clip(w_u, h_u, &[&top, &left, &mid, &right])
        }
        AnimRegionKind::CabinSideWindow => {
            let side = to_local(&[(0.785, 0.258), (0.998, 0.058), (0.998, 0.780), (0.785, 0.672)]);
            draw_poly_clip(w_u, h_u, &[&side])
        }
        _ => None,
    }
}

fn with_cached_mask<F>(kind: AnimRegionKind, w_u: u32, h_u: u32, f: F)
where
    F: FnOnce(&Mask),
{
    let lock = REGION_MASKS.get_or_init(|| Mutex::new(Vec::new()));
    let Ok(mut guard) = lock.lock() else {
        return;
    };
    if let Some((_, m)) = guard.iter().find(|(k, _)| *k == (kind, w_u, h_u)) {
        f(m);
        return;
    }
    if let Some(m) = build_region_mask(kind, w_u, h_u) {
        if guard.len() >= 12 {
            guard.remove(0);
        }
        guard.push(((kind, w_u, h_u), m));
        if let Some((_, mref)) = guard.last() {
            f(mref);
        }
    }
}

fn load_cabin_patches(
    wp_path: &str,
    fire_w: u32,
    fire_h: u32,
    mug_w: u32,
    mug_h: u32,
) -> Option<CabinSourcePatches> {
    if wp_path.is_empty() || !std::path::Path::new(wp_path).is_file() {
        return None;
    }
    let img = image::open(wp_path).ok()?;
    let iw = img.width() as f32;
    let ih = img.height() as f32;

    // 1. Fire patch directly from native 4K image -> exact fire_w x fire_h
    let f_spec = CABIN_REGIONS[0];
    let sx0 = (f_spec.nx * iw).floor().max(0.0) as u32;
    let sy0 = (f_spec.ny * ih).floor().max(0.0) as u32;
    let sw = (f_spec.nw * iw).ceil().min(iw - sx0 as f32).max(1.0) as u32;
    let sh = (f_spec.nh * ih).ceil().min(ih - sy0 as f32).max(1.0) as u32;
    let fire_img = img
        .crop_imm(sx0, sy0, sw, sh)
        .resize_exact(fire_w, fire_h, FilterType::Triangle)
        .to_rgb8();

    let mut fire_rgb = Vec::with_capacity((fire_w * fire_h * 3) as usize);
    let mut flame_w = Vec::with_capacity((fire_w * fire_h) as usize);
    for y in 0..fire_h {
        let ny = f_spec.ny + (y as f32 / fire_h as f32) * f_spec.nh;
        for x in 0..fire_w {
            let nx = f_spec.nx + (x as f32 / fire_w as f32) * f_spec.nw;
            let p = fire_img.get_pixel(x, y);
            let (r, g, b) = (p[0], p[1], p[2]);
            fire_rgb.extend_from_slice(&[r, g, b]);

            let rf = r as f32;
            let gf = g as f32;
            let bf = b as f32;
            let lum = (0.299 * rf + 0.587 * gf + 0.114 * bf) / 255.0;
            let warmth = ((rf - bf) / 255.0).clamp(0.0, 1.0);
            let edge_top = ((ny - 0.576) / 0.014).clamp(0.0, 1.0);
            let edge_bot = ((0.742 - ny) / 0.016).clamp(0.0, 1.0);
            let edge_l = ((nx - 0.086) / 0.008).clamp(0.0, 1.0);
            let edge_r = ((0.148 - nx) / 0.008).clamp(0.0, 1.0);
            let inside = edge_top * edge_bot * edge_l * edge_r;

            let bright_score = ((lum - 0.24) / 0.40).clamp(0.0, 1.0);
            let warm_score = ((warmth - 0.12) / 0.35).clamp(0.0, 1.0);
            let is_yellow_core = if lum > 0.72 { 1.0 } else { warm_score };
            let wgt = (bright_score * is_yellow_core * inside).clamp(0.0, 1.0);
            flame_w.push(wgt);
        }
    }

    // 2. Mug sofa patch directly from native 4K image -> exact mug_w x mug_h
    let m_spec = CABIN_REGIONS[1];
    let mx0 = (m_spec.nx * iw).floor().max(0.0) as u32;
    let my0 = (m_spec.ny * ih).floor().max(0.0) as u32;
    let msw = (m_spec.nw * iw).ceil().min(iw - mx0 as f32).max(1.0) as u32;
    let msh = (m_spec.nh * ih).ceil().min(ih - my0 as f32).max(1.0) as u32;
    let mug_img = img
        .crop_imm(mx0, my0, msw, msh)
        .resize_exact(mug_w, mug_h, FilterType::Triangle)
        .to_rgb8();

    let mut mug_premul = vec![0u8; (mug_w * mug_h * 4) as usize];
    let lx_a = ((0.03 * mug_w as f32) as u32).min(mug_w.saturating_sub(1));
    let lx_b = ((0.14 * mug_w as f32) as u32).min(mug_w.saturating_sub(1));
    let rx_a = ((0.82 * mug_w as f32) as u32).min(mug_w.saturating_sub(1));
    let rx_b = ((0.93 * mug_w as f32) as u32).min(mug_w.saturating_sub(1));

    for ly in 0..mug_h {
        let ny = m_spec.ny + (ly as f32 / mug_h as f32) * m_spec.nh;
        let mut l_avg = [0.0f32; 3];
        let mut r_avg = [0.0f32; 3];
        for sx in lx_a..=lx_b {
            let p = mug_img.get_pixel(sx, ly);
            l_avg[0] += p[0] as f32;
            l_avg[1] += p[1] as f32;
            l_avg[2] += p[2] as f32;
        }
        let lc = (lx_b - lx_a + 1) as f32;
        for c in &mut l_avg {
            *c /= lc;
        }
        for sx in rx_a..=rx_b {
            let p = mug_img.get_pixel(sx, ly);
            r_avg[0] += p[0] as f32;
            r_avg[1] += p[1] as f32;
            r_avg[2] += p[2] as f32;
        }
        let rc = (rx_b - rx_a + 1) as f32;
        for c in &mut r_avg {
            *c /= rc;
        }

        for lx in 0..mug_w {
            let nx = m_spec.nx + (lx as f32 / mug_w as f32) * m_spec.nw;
            let t_span = ((nx - 0.410) / (0.448 - 0.410)).clamp(0.0, 1.0);
            let base_r = l_avg[0] * (1.0 - t_span) + r_avg[0] * t_span;
            let base_g = l_avg[1] * (1.0 - t_span) + r_avg[1] * t_span;
            let base_b = l_avg[2] * (1.0 - t_span) + r_avg[2] * t_span;

            let hash = ((lx.wrapping_mul(374761393) ^ ly.wrapping_mul(668265263)) & 255) as f32;
            let grain = (hash / 255.0 - 0.5) * 3.0;
            let cr = (base_r + grain).clamp(0.0, 255.0);
            let cg = (base_g + grain).clamp(0.0, 255.0);
            let cb = (base_b + grain).clamp(0.0, 255.0);

            let dx_n = (nx - 0.429) / 0.017;
            let dy_n = (ny - 0.655) / 0.080;
            let dist = (dx_n * dx_n + dy_n * dy_n).sqrt();
            let rim_fade = ((0.736 - ny) / 0.008).clamp(0.0, 1.0);
            let oval_alpha = (1.0 - ((dist - 0.48) / 0.52).clamp(0.0, 1.0)) * rim_fade;
            let a = (oval_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            let idx = ((ly * mug_w + lx) * 4) as usize;
            let af = a as f32 / 255.0;
            mug_premul[idx] = (cr * af).round() as u8;
            mug_premul[idx + 1] = (cg * af).round() as u8;
            mug_premul[idx + 2] = (cb * af).round() as u8;
            mug_premul[idx + 3] = a;
        }
    }

    Some(CabinSourcePatches {
        fire: FirePatch {
            w: fire_w,
            h: fire_h,
            rgb: fire_rgb,
            flame_w,
        },
        mug: MugSofaPatch {
            w: mug_w,
            h: mug_h,
            premul: mug_premul,
        },
    })
}

fn sample_fire_bilinear(patch: &FirePatch, sx: f32, sy: f32) -> (f32, f32, f32, f32) {
    let sx_c = sx.clamp(0.0, (patch.w.saturating_sub(1)) as f32);
    let sy_c = sy.clamp(0.0, (patch.h.saturating_sub(1)) as f32);
    let x0 = sx_c.floor() as u32;
    let y0 = sy_c.floor() as u32;
    let x1 = (x0 + 1).min(patch.w.saturating_sub(1));
    let y1 = (y0 + 1).min(patch.h.saturating_sub(1));
    let fx = sx_c - (x0 as f32);
    let fy = sy_c - (y0 as f32);

    let sample = |x: u32, y: u32| -> (f32, f32, f32, f32) {
        let p = (y * patch.w + x) as usize;
        (
            patch.rgb[p * 3] as f32,
            patch.rgb[p * 3 + 1] as f32,
            patch.rgb[p * 3 + 2] as f32,
            patch.flame_w[p],
        )
    };
    let a = sample(x0, y0);
    let b = sample(x1, y0);
    let c = sample(x0, y1);
    let d = sample(x1, y1);

    let lerp4 = |t: f32, p0: (f32, f32, f32, f32), p1: (f32, f32, f32, f32)| {
        (
            p0.0 + (p1.0 - p0.0) * t,
            p0.1 + (p1.1 - p0.1) * t,
            p0.2 + (p1.2 - p0.2) * t,
            p0.3 + (p1.3 - p0.3) * t,
        )
    };
    let top = lerp4(fx, a, b);
    let bot = lerp4(fx, c, d);
    lerp4(fy, top, bot)
}

fn fill_radial_glow(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    stops: &[(f32, (u8, u8, u8, u8))],
    clip: Option<&Mask>,
) {
    if r <= 0.5 || stops.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy, r);
    let Some(path) = pb.finish() else {
        return;
    };
    let g_stops: Vec<GradientStop> = stops
        .iter()
        .map(|&(pos, (cr, cg, cb, ca))| GradientStop::new(pos, Color::from_rgba8(cr, cg, cb, ca)))
        .collect();
    let Some(shader) = RadialGradient::new(
        Point::from_xy(cx, cy),
        Point::from_xy(cx, cy),
        r,
        g_stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), clip);
}

fn fill_path_color(pixmap: &mut Pixmap, path: &Path, r: u8, g: u8, b: u8, a: u8, clip: Option<&Mask>) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, a);
    paint.anti_alias = true;
    pixmap.fill_path(path, &paint, FillRule::Winding, Transform::identity(), clip);
}

fn draw_poly_clip(w: u32, h: u32, polys: &[&[(f32, f32)]]) -> Option<Mask> {
    let mut pb = PathBuilder::new();
    let wf = w as f32;
    let hf = h as f32;
    for poly in polys {
        if let Some(&(x0, y0)) = poly.first() {
            pb.move_to(x0 * wf, y0 * hf);
            for &(x, y) in &poly[1..] {
                pb.line_to(x * wf, y * hf);
            }
            pb.close();
        }
    }
    let path = pb.finish()?;
    let mut mask = Mask::new(w, h)?;
    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
    Some(mask)
}

fn draw_flame_tongue(
    pixmap: &mut Pixmap,
    bx: f32,
    by: f32,
    fw: f32,
    fh: f32,
    sway: f32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    clip: &Mask,
) {
    let mut pb = PathBuilder::new();
    pb.move_to(bx - fw * 0.5, by);
    pb.cubic_to(
        bx - fw * 0.62,
        by - fh * 0.35,
        bx - fw * 0.18 + sway * 0.6,
        by - fh * 0.72,
        bx + sway,
        by - fh,
    );
    pb.cubic_to(
        bx + fw * 0.24 + sway * 0.5,
        by - fh * 0.68,
        bx + fw * 0.60,
        by - fh * 0.33,
        bx + fw * 0.5,
        by,
    );
    pb.close();
    if let Some(path) = pb.finish() {
        fill_path_color(pixmap, &path, r, g, b, a, Some(clip));
    }
}

fn draw_rain_streaks(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    t: f32,
    count: usize,
    seed_off: usize,
    speed: f32,
    alpha: u8,
    stroke_px: f32,
    clip: Option<&Mask>,
) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(192, 214, 238, alpha);
    paint.anti_alias = true;
    let mut stroke = Stroke::default();
    stroke.line_cap = LineCap::Round;
    stroke.width = stroke_px;

    let mut pb = PathBuilder::new();
    for i in 0..count {
        let s = (i + seed_off) as f32;
        let rx = ((s * 0.618_034 + (s * 12.9898).sin() * 0.5).fract().abs()) * 1.12 - 0.06;
        let phase =
            ((s * 0.381_966 + (s * 78.233).cos() * 0.5).fract().abs() + t * speed * (0.82 + 0.36 * (i % 3) as f32))
                % 1.0;
        let len = (0.045 + 0.035 * ((i % 4) as f32 / 3.0)) * h;
        let dx = len * 0.14;
        let x = rx * w + phase * 0.05 * w;
        let y = phase * (h + len) - len;
        pb.move_to(x, y);
        pb.line_to(x + dx, y + len);
    }
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), clip);
    }
}

fn draw_twinkling_stars(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    t: f32,
    stars: &[(f32, f32, f32)],
    rad_px: f32,
    clip: Option<&Mask>,
) {
    for (idx, &(nx, ny, phase0)) in stars.iter().enumerate() {
        let tw = (t * (1.2 + (idx % 3) as f32 * 0.55) + phase0).sin() * 0.5 + 0.5;
        let a = (24.0 + tw * 100.0).round() as u8;
        let r = rad_px * (0.75 + tw * 0.55);
        fill_radial_glow(
            pixmap,
            nx * w,
            ny * h,
            r * 2.8,
            &[(0.0, (226, 238, 255, a)), (1.0, (226, 238, 255, 0))],
            clip,
        );
    }
}

fn ensure_cabin_patches(wp_path: &str) -> bool {
    let lock = PATCH_CACHE.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = lock.lock() else {
        return false;
    };
    if let Some((ref p, _)) = *guard {
        if p == wp_path {
            return true;
        }
    }
    let fw = (CABIN_REGIONS[0].nw * 3840.0).round() as u32;
    let fh = (CABIN_REGIONS[0].nh * 2560.0).round() as u32;
    let mw = (CABIN_REGIONS[1].nw * 3840.0).round() as u32;
    let mh = (CABIN_REGIONS[1].nh * 2560.0).round() as u32;
    if let Some(patches) = load_cabin_patches(wp_path, fw, fh, mw, mh) {
        *guard = Some((wp_path.to_string(), patches));
        return true;
    }
    false
}

fn render_cabin_fire(pixmap: &mut Pixmap, wp_path: &str, t: f32) {
    let w_u = pixmap.width();
    let h_u = pixmap.height();
    let w = w_u as f32;
    let h = h_u as f32;
    let spec = CABIN_REGIONS[0];
    let pulse = 0.5 + 0.30 * (t * 5.2).sin() + 0.20 * (t * 8.9 + 1.1).sin();

    let has_patches = ensure_cabin_patches(wp_path);
    if has_patches {
        if let Ok(guard) = PATCH_CACHE.get_or_init(|| Mutex::new(None)).lock() {
            if let Some((_, ref patches)) = *guard {
                let fp = &patches.fire;
                let data = pixmap.data_mut();
                for py in 0..h_u {
                    let ny = spec.ny + (py as f32 / h) * spec.nh;
                    if ny < 0.574 || ny > 0.754 {
                        continue;
                    }
                    let h_fac = ((0.735 - ny) / 0.155).clamp(0.0, 1.0);
                    let f_amp_x = 0.35 + 0.65 * h_fac;
                    let f_amp_y = 0.25 + 0.75 * h_fac;
                    let wy1 = (ny * 46.0 - t * 6.8).sin() * 5.2;
                    let wy2 = (ny * 24.0 - t * 4.5).cos() * 2.5;
                    let ny88 = ny * 88.0 - t * 11.5;
                    let ny52 = ny * 52.0 - t * 8.4;
                    let ny40 = ny * 40.0;
                    let sy_base = (py as f32 / h) * (fp.h as f32);
                    let by = (sy_base as u32).min(fp.h - 1);
                    let row_fp = (by * fp.w) as usize;
                    let row_dst = (py * w_u * 4) as usize;
                    for px in 0..w_u {
                        let sx_base = (px as f32 / w) * (fp.w as f32);
                        let bx = (sx_base as u32).min(fp.w - 1);
                        let base_w = fp.flame_w[row_fp + bx as usize];
                        if base_w < 0.002 {
                            continue;
                        }

                        let nx = spec.nx + (px as f32 / w) * spec.nw;
                        let dx = (wy1 + (ny88 + nx * 120.0).cos() * 2.4) * f_amp_x;
                        let dy = (2.5 * h_fac
                            + wy2
                            + (nx * 140.0 + t * 5.6).sin() * 5.0
                            + ny52.cos() * 2.0)
                            * f_amp_y;

                        let sx = sx_base + dx;
                        let sy = (sy_base + dy.abs() * 0.55 + dy * 0.45).clamp(0.0, (fp.h - 1) as f32);
                        let (sr, sg, sb, sw) = sample_fire_bilinear(fp, sx, sy);

                        let local_w = base_w.max(sw * 0.88);
                        if local_w <= 0.02 {
                            continue;
                        }
                        let shimmer =
                            0.90 + 0.16 * (t * 9.5 + nx * 90.0 - ny40).sin() + 0.08 * (pulse - 0.5);
                        let rr = (sr * shimmer).clamp(0.0, 255.0);
                        let gg = (sg * (shimmer * 0.98)).clamp(0.0, 255.0);
                        let bb = (sb * (shimmer * 0.92)).clamp(0.0, 255.0);
                        let a = (local_w * 245.0).round().clamp(0.0, 255.0) as u8;
                        let af = a as f32 / 255.0;
                        let di = row_dst + (px * 4) as usize;
                        data[di] = (rr * af).round() as u8;
                        data[di + 1] = (gg * af).round() as u8;
                        data[di + 2] = (bb * af).round() as u8;
                        data[di + 3] = a;
                    }
                }
            }
        }
    }

    with_cached_mask(AnimRegionKind::CabinFire, w_u, h_u, |fire_clip| {
        fill_radial_glow(
            pixmap,
            0.44 * w,
            0.66 * h,
            0.78 * w,
            &[
                (
                    0.0,
                    (
                        255,
                        182,
                        72,
                        ((if has_patches { 26.0 } else { 70.0 }) + pulse * 32.0).round() as u8,
                    ),
                ),
                (
                    0.55,
                    (
                        255,
                        110,
                        26,
                        ((if has_patches { 16.0 } else { 44.0 }) + pulse * 20.0).round() as u8,
                    ),
                ),
                (1.0, (200, 60, 10, 0)),
            ],
            Some(fire_clip),
        );

        if !has_patches {
            for &(lx, ly, lw, lh, freq, ph) in &[
                (0.26, 0.81, 0.30, 0.49, 4.1, 0.0),
                (0.42, 0.78, 0.36, 0.61, 5.4, 1.3),
                (0.56, 0.75, 0.28, 0.46, 6.3, 2.4),
            ] {
                let f_h = (0.86 + 0.22 * (t * freq + ph).sin()) * lh * h;
                let sway = (t * (freq * 0.8) + ph).sin() * 0.10 * w;
                draw_flame_tongue(pixmap, lx * w, ly * h, lw * w, f_h, sway, 255, 145, 32, 92, fire_clip);
            }
        }

        for e in 0..16 {
            let ef = e as f32;
            let life = (t * (0.45 + (e % 5) as f32 * 0.10) + ef * 0.17) % 1.0;
            let ex = (0.18 + ((ef * 0.618).fract()) * 0.58 + (life * TAU + ef).sin() * 0.08) * w;
            let ey = (0.79 - life * 0.70) * h;
            let alpha = ((1.0 - life).powf(0.70) * 165.0).round() as u8;
            let r = (w * (0.012 - life * 0.004)).max(1.2);
            fill_radial_glow(
                pixmap,
                ex,
                ey,
                r * 2.4,
                &[(0.0, (255, 224, 128, alpha)), (1.0, (255, 130, 30, 0))],
                Some(fire_clip),
            );
        }
    });
}

fn render_cabin_mug(pixmap: &mut Pixmap, wp_path: &str, t: f32) {
    let w_u = pixmap.width();
    let h_u = pixmap.height();
    let w = w_u as f32;
    let h = h_u as f32;

    if ensure_cabin_patches(wp_path) {
        if let Ok(guard) = PATCH_CACHE.get_or_init(|| Mutex::new(None)).lock() {
            if let Some((_, ref patches)) = *guard {
                let mp = &patches.mug;
                let data = pixmap.data_mut();
                for py in 0..h_u {
                    let sy = (((py as f32 / h) * mp.h as f32) as u32).min(mp.h - 1);
                    let src_row = (sy * mp.w * 4) as usize;
                    let dst_row = (py * w_u * 4) as usize;
                    for px in 0..w_u {
                        let sx = (((px as f32 / w) * mp.w as f32) as u32).min(mp.w - 1);
                        let si = src_row + (sx * 4) as usize;
                        let di = dst_row + (px * 4) as usize;
                        data[di] = mp.premul[si];
                        data[di + 1] = mp.premul[si + 1];
                        data[di + 2] = mp.premul[si + 2];
                        data[di + 3] = mp.premul[si + 3];
                    }
                }
            }
        }
    }

    // Smooth analytical Gaussian vapor ribbons starting cleanly just above mug rim
    let data = pixmap.data_mut();
    for py in 0..h_u {
        let ny_loc = py as f32 / h;
        if ny_loc > 0.99 || ny_loc < 0.04 {
            continue;
        }
        let u = ((0.985 - ny_loc) / 0.92).clamp(0.0, 1.0);
        let mut ribbons = [(0.0f32, 1.0f32, 0.0f32); 3];
        for (ribbon, slot) in ribbons.iter_mut().enumerate() {
            let rf = ribbon as f32;
            let ph = rf * 2.1;
            let wobble = (u * 6.8 - t * (1.9 + rf * 0.32) + ph).sin() * (0.035 + u * 0.16)
                + (u * 11.5 - t * 3.1 + rf).cos() * (0.015 + u * 0.055);
            let cx = (0.48 + (rf - 1.0) * (0.038 + u * 0.085) + wobble) * w;
            let sigma = (0.026 + u * 0.082) * w;
            let env = (u * std::f32::consts::PI).sin().max(0.0).powf(0.95) * (1.0 - 0.35 * u);
            let billow = 0.72 + 0.28 * (u * 13.0 - t * 3.6 + ph * 1.3).sin();
            let peak_a = env * billow * if ribbon == 1 { 0.24 } else { 0.15 };
            *slot = (cx, sigma, peak_a);
        }
        let sigma_h = (0.08 + u * 0.10) * w;
        let cx_h = 0.48 * w;
        let a_h = if u < 0.35 {
            (1.0 - u / 0.35) * (u / 0.12).min(1.0) * 0.11
        } else {
            0.0
        };

        let mut min_x = w;
        let mut max_x = 0.0f32;
        for &(cx, sigma, peak_a) in &ribbons {
            if peak_a > 0.001 {
                let rad = sigma * 3.0;
                min_x = min_x.min(cx - rad);
                max_x = max_x.max(cx + rad);
            }
        }
        if a_h > 0.001 {
            let rad_h = sigma_h * 3.0;
            min_x = min_x.min(cx_h - rad_h);
            max_x = max_x.max(cx_h + rad_h);
        }
        if max_x <= min_x {
            continue;
        }
        let x_min = (min_x.floor().max(0.0) as u32).min(w_u);
        let x_max = (max_x.ceil().max(0.0) as u32).min(w_u);

        let dst_row = (py * w_u * 4) as usize;
        for px in x_min..x_max {
            let pxf = px as f32;
            let mut density = 0.0f32;
            for &(cx, sigma, peak_a) in &ribbons {
                if peak_a <= 0.001 {
                    continue;
                }
                let dx = (pxf - cx).abs();
                if dx < sigma * 3.0 {
                    let d = dx / sigma;
                    let q = 1.0 - (d * d) * (1.0 / 9.0);
                    density += peak_a * q * q * q;
                }
            }
            if a_h > 0.001 {
                let dxh = (pxf - cx_h).abs();
                if dxh < sigma_h * 3.0 {
                    let dh = dxh / sigma_h;
                    let qh = 1.0 - (dh * dh) * (1.0 / 9.0);
                    density += a_h * qh * qh * qh;
                }
            }
            let sa = density.min(0.42);
            if sa > 0.002 {
                let di = dst_row + (px * 4) as usize;
                let inv = 1.0 - sa;
                data[di] = (240.0 * sa + data[di] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                data[di + 1] =
                    (232.0 * sa + data[di + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                data[di + 2] =
                    (222.0 * sa + data[di + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
                data[di + 3] =
                    (255.0 * sa + data[di + 3] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn render_cabin_back_window(pixmap: &mut Pixmap, t: f32) {
    let w_u = pixmap.width();
    let h_u = pixmap.height();
    let w = w_u as f32;
    let h = h_u as f32;
    let spec = CABIN_REGIONS[2];
    let sf = (w / (spec.nw * 1920.0)).clamp(1.0, 3.0);
    let to_loc = |nx: f32, ny: f32| -> (f32, f32) { ((nx - spec.nx) / spec.nw, (ny - spec.ny) / spec.nh) };
    let pulse = 0.5 + 0.30 * (t * 5.2).sin() + 0.20 * (t * 8.9 + 1.1).sin();

    with_cached_mask(AnimRegionKind::CabinWindow, w_u, h_u, |win_clip| {
        // Subtle flickering fireplace reflection in lower-left back pane
        let (rx, ry) = to_loc(0.302, 0.595);
        let refl_a = (14.0 + pulse * 22.0).round() as u8;
        fill_radial_glow(
            pixmap,
            rx * w,
            ry * h,
            (0.07 * w).min(110.0),
            &[(0.0, (255, 154, 52, refl_a)), (1.0, (255, 120, 32, 0))],
            Some(win_clip),
        );

        let mut stars = [(0.0f32, 0.0f32, 0.0f32); 5];
        for (dst, &(nx, ny, p)) in stars.iter_mut().zip([
            (0.285, 0.292, 0.2),
            (0.390, 0.282, 1.4),
            (0.478, 0.310, 2.7),
            (0.562, 0.286, 0.9),
            (0.688, 0.296, 3.8),
        ].iter()) {
            let (lx, ly) = to_loc(nx, ny);
            *dst = (lx, ly, p);
        }
        draw_twinkling_stars(pixmap, w, h, t, &stars, 1.45 * sf, Some(win_clip));

        draw_rain_streaks(pixmap, w, h, t, 28, 11, 0.85, 42, 0.95 * sf, Some(win_clip));
        draw_rain_streaks(pixmap, w, h, t, 20, 73, 1.25, 62, 1.20 * sf, Some(win_clip));
        draw_rain_streaks(pixmap, w, h, t, 14, 151, 1.65, 80, 1.45 * sf, Some(win_clip));
    });
}

fn render_cabin_side_window(pixmap: &mut Pixmap, t: f32) {
    let w_u = pixmap.width();
    let h_u = pixmap.height();
    let w = w_u as f32;
    let h = h_u as f32;
    let spec = CABIN_REGIONS[3];
    let sf = (w / (spec.nw * 1920.0)).clamp(1.0, 3.0);
    let to_loc = |nx: f32, ny: f32| -> (f32, f32) { ((nx - spec.nx) / spec.nw, (ny - spec.ny) / spec.nh) };

    with_cached_mask(AnimRegionKind::CabinSideWindow, w_u, h_u, |win_clip| {
        let mut stars = [(0.0f32, 0.0f32, 0.0f32); 2];
        for (dst, &(nx, ny, p)) in stars
            .iter_mut()
            .zip([(0.840, 0.238, 2.1), (0.955, 0.145, 4.4)].iter())
        {
            let (lx, ly) = to_loc(nx, ny);
            *dst = (lx, ly, p);
        }
        draw_twinkling_stars(pixmap, w, h, t, &stars, 1.45 * sf, Some(win_clip));

        draw_rain_streaks(pixmap, w, h, t, 14, 19, 0.68, 40, 0.95 * sf, Some(win_clip));
        draw_rain_streaks(pixmap, w, h, t, 10, 89, 1.05, 64, 1.30 * sf, Some(win_clip));
    });
}

pub fn render_anim_region(kind: AnimRegionKind, wp_path: &str, pixmap: &mut Pixmap, t: f32) {
    pixmap.fill(Color::TRANSPARENT);
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    match kind {
        AnimRegionKind::CabinFire => render_cabin_fire(pixmap, wp_path, t),
        AnimRegionKind::CabinMug => render_cabin_mug(pixmap, wp_path, t),
        AnimRegionKind::CabinWindow => render_cabin_back_window(pixmap, t),
        AnimRegionKind::CabinSideWindow => render_cabin_side_window(pixmap, t),
        AnimRegionKind::FullCozyRain => {
            let sf = (w / 1920.0).clamp(1.0, 3.0);
            draw_rain_streaks(pixmap, w, h, t, 32, 5, 0.72, 42, 0.95 * sf, None);
            draw_rain_streaks(pixmap, w, h, t, 20, 73, 1.08, 66, 1.30 * sf, None);
            let glints = [
                (0.14, 0.22, 0.4),
                (0.23, 0.38, 1.3),
                (0.32, 0.19, 2.5),
                (0.42, 0.44, 0.8),
                (0.51, 0.27, 3.1),
                (0.60, 0.51, 1.9),
                (0.69, 0.31, 4.0),
                (0.77, 0.21, 2.2),
                (0.85, 0.42, 0.6),
                (0.91, 0.29, 3.6),
            ];
            for (idx, &(nx, ny, ph)) in glints.iter().enumerate() {
                let tw = (t * (1.1 + (idx % 3) as f32 * 0.45) + ph).sin() * 0.5 + 0.5;
                let a = (14.0 + tw * 56.0).round() as u8;
                let r = 2.2 * sf * (0.75 + 0.5 * tw);
                fill_radial_glow(
                    pixmap,
                    nx * w,
                    ny * h,
                    r * 2.8,
                    &[(0.0, (205, 224, 248, a)), (1.0, (205, 224, 248, 0))],
                    None,
                );
            }
        }
        AnimRegionKind::FullStarryNight => {
            let sf = (w / 1920.0).clamp(1.0, 3.0);
            let stars = [
                (0.12, 0.16, 0.3),
                (0.21, 0.11, 1.7),
                (0.29, 0.22, 2.9),
                (0.37, 0.14, 0.8),
                (0.45, 0.20, 3.5),
                (0.54, 0.12, 1.2),
                (0.63, 0.19, 2.6),
                (0.71, 0.14, 4.1),
                (0.79, 0.23, 0.6),
                (0.88, 0.17, 3.2),
                (0.18, 0.31, 2.1),
                (0.35, 0.30, 1.1),
                (0.61, 0.28, 3.0),
                (0.74, 0.33, 0.5),
            ];
            draw_twinkling_stars(pixmap, w, h, t, &stars, 1.65 * sf, None);
            let shoot_cycle = t % 9.0;
            if shoot_cycle < 0.7 {
                let p = shoot_cycle / 0.7;
                let sx = (0.24 + p * 0.22) * w;
                let sy = (0.11 + p * 0.09) * h;
                let tail = 0.065 * w;
                let env = (p * std::f32::consts::PI).sin().max(0.0);
                let a = (env * 165.0).round().clamp(0.0, 255.0) as u8;
                if a > 2 {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(232, 242, 255, a);
                    paint.anti_alias = true;
                    let mut stroke = Stroke::default();
                    stroke.width = 1.15 * sf;
                    stroke.line_cap = LineCap::Round;
                    let mut pb = PathBuilder::new();
                    pb.move_to(sx - tail, sy - tail * 0.41);
                    pb.line_to(sx, sy);
                    if let Some(path) = pb.finish() {
                        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{render_anim_region, AnimRegionKind, AnimScene};
    use tiny_skia::Pixmap;

    #[test]
    fn test_scene_detection_and_render() {
        assert_eq!(
            AnimScene::from_wallpaper_path("/wallpapers/mango-lofi-fireplace-cabin.png"),
            Some(AnimScene::FireplaceCabin)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-lofi-bookshop-rain.png"),
            Some(AnimScene::CozyRain)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-lofi-window-4k.png"),
            Some(AnimScene::CozyRain)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-lofi-observatory-loft.png"),
            Some(AnimScene::StarryNight)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/lofi-bedroom-night-5120x2880-15300.jpg"),
            Some(AnimScene::StarryNight)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-lofi-liminal-forest.png"),
            Some(AnimScene::StarryNight)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-alpine-mist-4k.png"),
            None
        );

        assert_eq!(
            AnimScene::CozyRain.regions()[0].buffer_dims(1920, 1280, 2),
            (0, 0, 1920, 1280, 3840, 2560, 2)
        );
        for spec in AnimScene::FireplaceCabin.regions() {
            let (_, _, _, _, _, _, bs) = spec.buffer_dims(1920, 1280, 2);
            assert_eq!(bs, 2, "cabin region {:?} must use native scale 2", spec.kind);
        }

        for (kind, w, h) in [
            (AnimRegionKind::CabinFire, 140, 220),
            (AnimRegionKind::CabinMug, 100, 180),
            (AnimRegionKind::CabinWindow, 480, 260),
        ] {
            let mut p1 = Pixmap::new(w, h).expect("pixmap1");
            let mut p2 = Pixmap::new(w, h).expect("pixmap2");
            render_anim_region(kind, "", &mut p1, 0.5);
            render_anim_region(kind, "", &mut p2, 1.2);
            assert_ne!(p1.data(), p2.data(), "{kind:?} should animate between frames");
        }
    }
}
