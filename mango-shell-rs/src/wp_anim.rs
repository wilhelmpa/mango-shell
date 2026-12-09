use std::f32::consts::TAU;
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

impl AnimScene {
    pub fn from_wallpaper_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.contains("lofi-fireplace-cabin") {
            Some(Self::FireplaceCabin)
        } else if lower.contains("lofi-rainy-desk")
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
        {
            Some(Self::StarryNight)
        } else {
            None
        }
    }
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
    clip: Option<&Mask>,
) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(186, 208, 232, alpha);
    paint.anti_alias = true;
    let mut stroke = Stroke::default();
    stroke.line_cap = LineCap::Round;
    stroke.width = (w * 0.00095).clamp(0.9, 1.8);

    let mut pb = PathBuilder::new();
    for i in 0..count {
        let s = (i + seed_off) as f32;
        let rx = ((s * 0.618_034 + (s * 12.9898).sin() * 0.5).fract().abs()) * 1.12 - 0.06;
        let phase = ((s * 0.381_966 + (s * 78.233).cos() * 0.5).fract().abs() + t * speed * (0.85 + 0.3 * (i % 3) as f32)) % 1.0;
        let len = (0.022 + 0.018 * ((i % 4) as f32 / 3.0)) * h;
        let dx = len * 0.16;
        let x = rx * w + phase * 0.04 * w;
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
    clip: Option<&Mask>,
) {
    for (idx, &(nx, ny, phase0)) in stars.iter().enumerate() {
        let tw = (t * (1.3 + (idx % 3) as f32 * 0.5) + phase0).sin() * 0.5 + 0.5;
        let a = (28.0 + tw * 92.0).round() as u8;
        let rad = (w * (0.0012 + tw * 0.0008)).clamp(1.0, 2.8);
        let cx = nx * w;
        let cy = ny * h;
        fill_radial_glow(
            pixmap,
            cx,
            cy,
            rad * 2.6,
            &[(0.0, (225, 236, 255, a)), (1.0, (225, 236, 255, 0))],
            clip,
        );
    }
}

fn render_fireplace_cabin(pixmap: &mut Pixmap, t: f32) {
    let w_u = pixmap.width();
    let h_u = pixmap.height();
    let w = w_u as f32;
    let h = h_u as f32;

    // 1. Ambient room floor + window glow synchronized subtly with the fire
    let pulse = 0.5 + 0.30 * (t * 4.7).sin() + 0.20 * (t * 7.9 + 1.1).sin();
    let floor_a = (10.0 + pulse * 16.0).round() as u8;
    fill_radial_glow(
        pixmap,
        0.215 * w,
        0.84 * h,
        0.18 * w,
        &[
            (0.0, (255, 138, 42, floor_a)),
            (0.55, (235, 102, 24, floor_a / 2)),
            (1.0, (220, 88, 16, 0)),
        ],
        None,
    );
    let refl_a = (12.0 + pulse * 18.0).round() as u8;
    fill_radial_glow(
        pixmap,
        0.302 * w,
        0.595 * h,
        0.045 * w,
        &[(0.0, (255, 148, 48, refl_a)), (1.0, (255, 120, 32, 0))],
        None,
    );

    // 2. Fireplace firebox clipped exactly to the glass firebox trapezoid
    let firebox_poly: [(f32, f32); 4] = [
        (0.084, 0.576),
        (0.151, 0.570),
        (0.151, 0.715),
        (0.084, 0.752),
    ];
    if let Some(fire_clip) = draw_poly_clip(w_u, h_u, &[&firebox_poly]) {
        fill_radial_glow(
            pixmap,
            0.114 * w,
            0.692 * h,
            0.068 * w,
            &[
                (0.0, (255, 182, 68, (64.0 + pulse * 46.0).round() as u8)),
                (0.5, (255, 110, 26, (44.0 + pulse * 30.0).round() as u8)),
                (1.0, (200, 60, 10, 0)),
            ],
            Some(&fire_clip),
        );

        let flames = [
            (0.100, 0.722, 0.024, 0.095, 4.1, 0.0),
            (0.112, 0.716, 0.028, 0.118, 5.4, 1.3),
            (0.123, 0.710, 0.022, 0.088, 6.3, 2.4),
            (0.106, 0.720, 0.017, 0.068, 7.1, 3.7),
            (0.116, 0.713, 0.016, 0.062, 8.2, 4.9),
        ];
        for (i, &(nx, ny, nw, nh, freq, ph)) in flames.iter().enumerate() {
            let f_h = (0.86 + 0.22 * (t * freq + ph).sin() + 0.10 * (t * (freq * 1.7)).cos()) * nh * h;
            let sway = (t * (freq * 0.8) + ph).sin() * 0.008 * w;
            draw_flame_tongue(
                pixmap,
                nx * w,
                ny * h,
                nw * w,
                f_h,
                sway,
                255,
                if i < 3 { 122 } else { 155 },
                24,
                74,
                &fire_clip,
            );
            draw_flame_tongue(
                pixmap,
                nx * w + sway * 0.25,
                ny * h,
                nw * 0.56 * w,
                f_h * 0.64,
                sway * 0.65,
                255,
                218,
                96,
                82,
                &fire_clip,
            );
        }

        // Embers rising inside firebox
        for e in 0..12 {
            let ef = e as f32;
            let life = (t * (0.42 + (e % 4) as f32 * 0.11) + ef * 0.19) % 1.0;
            let ex = (0.095 + ((ef * 0.618).fract()) * 0.040 + (life * TAU + ef).sin() * 0.006) * w;
            let ey = (0.715 - life * 0.132) * h;
            let alpha = ((1.0 - life).powf(0.75) * 145.0).round() as u8;
            let r = (w * (0.0014 - life * 0.0005)).max(0.8);
            fill_radial_glow(
                pixmap,
                ex,
                ey,
                r * 2.2,
                &[(0.0, (255, 210, 110, alpha)), (1.0, (255, 130, 30, 0))],
                Some(&fire_clip),
            );
        }
    }

    // 3. Steaming coffee mug on the table (rim center at 0.429, 0.740)
    for strand in 0..4 {
        let sf = strand as f32;
        for step in 0..14 {
            let p = step as f32 / 14.0;
            let phase = (t * (0.28 + sf * 0.045) + sf * 0.25 + p) % 1.0;
            let sx = (0.429
                + (sf - 1.5) * 0.0022
                + (phase * TAU * 1.4 + sf * 1.7 + t * 1.1).sin() * (0.003 + phase * 0.008))
                * w;
            let sy = (0.736 - phase * 0.145) * h;
            let fade = (phase * std::f32::consts::PI).sin().clamp(0.0, 1.0);
            let a = (fade * 30.0).round() as u8;
            if a < 2 {
                continue;
            }
            let rad = (0.0045 + phase * 0.011) * w;
            fill_radial_glow(
                pixmap,
                sx,
                sy,
                rad,
                &[(0.0, (230, 224, 215, a)), (1.0, (230, 224, 215, 0))],
                None,
            );
        }
    }

    // 4. Outdoor weather clipped cleanly to panoramic window glass (never touching sofa or room interior)
    let win_top: [(f32, f32); 4] = [(0.245, 0.266), (0.755, 0.266), (0.755, 0.358), (0.245, 0.358)];
    let win_left: [(f32, f32); 4] = [(0.245, 0.368), (0.300, 0.368), (0.300, 0.664), (0.245, 0.664)];
    let win_mid: [(f32, f32); 4] = [(0.300, 0.368), (0.704, 0.368), (0.704, 0.590), (0.300, 0.590)];
    let win_right_back: [(f32, f32); 4] = [(0.704, 0.368), (0.755, 0.368), (0.755, 0.664), (0.704, 0.664)];
    let win_right_side: [(f32, f32); 4] = [(0.785, 0.258), (0.998, 0.058), (0.998, 0.780), (0.785, 0.672)];

    if let Some(win_clip) = draw_poly_clip(
        w_u,
        h_u,
        &[&win_top, &win_left, &win_mid, &win_right_back, &win_right_side],
    ) {
        // Gentle drifting forest mist bands outside
        for m in 0..4 {
            let mf = m as f32;
            let prog = (t * 0.022 + mf * 0.25) % 1.0;
            let mx = (0.20 + prog * 0.85) * w;
            let my = (0.50 + mf * 0.04) * h;
            fill_radial_glow(
                pixmap,
                mx,
                my,
                0.14 * w,
                &[(0.0, (148, 174, 200, 14)), (1.0, (148, 174, 200, 0))],
                Some(&win_clip),
            );
        }

        // Subtle star twinkle in upper dark night sky panes
        let stars = [
            (0.285, 0.292, 0.2),
            (0.390, 0.282, 1.4),
            (0.478, 0.310, 2.7),
            (0.562, 0.286, 0.9),
            (0.688, 0.296, 3.8),
            (0.840, 0.238, 2.1),
            (0.955, 0.145, 4.4),
        ];
        draw_twinkling_stars(pixmap, w, h, t, &stars, Some(&win_clip));

        // 2-depth atmospheric drizzle outside
        draw_rain_streaks(pixmap, w, h, t, 56, 11, 0.72, 44, Some(&win_clip));
        draw_rain_streaks(pixmap, w, h, t, 36, 97, 1.05, 68, Some(&win_clip));
    }
}

pub fn render_anim_frame(scene: AnimScene, pixmap: &mut Pixmap, t: f32) {
    pixmap.fill(Color::TRANSPARENT);
    let w = pixmap.width() as f32;
    let h = pixmap.height() as f32;
    match scene {
        AnimScene::FireplaceCabin => render_fireplace_cabin(pixmap, t),
        AnimScene::CozyRain => {
            draw_rain_streaks(pixmap, w, h, t, 52, 5, 0.78, 42, None);
            draw_rain_streaks(pixmap, w, h, t, 32, 73, 1.12, 66, None);
            let glow_a = (8.0 + 6.0 * (t * 0.9).sin()).round() as u8;
            fill_radial_glow(
                pixmap,
                0.5 * w,
                0.45 * h,
                0.28 * w,
                &[(0.0, (255, 185, 95, glow_a)), (1.0, (255, 185, 95, 0))],
                None,
            );
        }
        AnimScene::StarryNight => {
            let stars = [
                (0.16, 0.18, 0.3),
                (0.28, 0.14, 1.7),
                (0.41, 0.21, 2.9),
                (0.54, 0.12, 0.8),
                (0.67, 0.19, 3.5),
                (0.79, 0.15, 2.2),
                (0.88, 0.24, 4.1),
                (0.35, 0.30, 1.1),
                (0.61, 0.28, 3.0),
                (0.74, 0.33, 0.5),
            ];
            draw_twinkling_stars(pixmap, w, h, t, &stars, None);
            let glow_a = (6.0 + 5.0 * (t * 0.75).sin()).round() as u8;
            fill_radial_glow(
                pixmap,
                0.48 * w,
                0.58 * h,
                0.24 * w,
                &[(0.0, (255, 178, 86, glow_a)), (1.0, (255, 178, 86, 0))],
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{render_anim_frame, AnimScene};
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
            AnimScene::from_wallpaper_path("/tmp/mango-lofi-observatory-loft.png"),
            Some(AnimScene::StarryNight)
        );
        assert_eq!(
            AnimScene::from_wallpaper_path("/tmp/mango-alpine-mist-4k.png"),
            None
        );

        let mut pm = Pixmap::new(640, 427).expect("pixmap");
        render_anim_frame(AnimScene::FireplaceCabin, &mut pm, 1.25);
        let px = pm.data();
        // Check firebox center (x=0.112, y=0.69) has visible warm alpha
        let fx = (0.112 * 640.0) as usize;
        let fy = (0.690 * 427.0) as usize;
        let f_alpha = px[(fy * 640 + fx) * 4 + 3];
        assert!(f_alpha > 20, "expected flame alpha in firebox, got {f_alpha}");

        // Check ceiling/beam area far away from fire/cup/windows stays transparent
        let cx = (0.50 * 640.0) as usize;
        let cy = (0.05 * 427.0) as usize;
        let c_alpha = px[(cy * 640 + cx) * 4 + 3];
        assert_eq!(c_alpha, 0, "ceiling should remain transparent");
    }
}
