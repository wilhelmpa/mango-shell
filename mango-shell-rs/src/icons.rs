use crate::system::home_dir;
use crate::theme::Rgba;
use crate::render::Canvas;
use image::imageops::FilterType;
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Rect, Stroke, Transform,
};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Apps,
    List,
    Fan,
    FanOff,
    FanMid,
    FanHigh,
    FanFull,
    Perf,
    Balanced,
    Eco,
    Brightness,
    BrightnessMid,
    BrightnessLow,
    Wallpaper,
    Volume,
    VolumeMid,
    VolumeLow,
    VolumeMute,
    Bluetooth,
    WifiHigh,
    WifiMid,
    WifiLow,
    WifiOff,
    Ethernet,
    Lock,
    Shield,
    Power,
    Minimized,
    Search,
    Refresh,
    Moon,
    LogOut,
    AppFallback,
    Pin,
    Close,
    Bell,
    BellOff,
    ChevronLeft,
    ChevronRight,
    Calculator,
    File,
    Filter,
    Camera,
    Video,
    Stop,
    Folder,
    Trash,
    Terminal,
    Desktop,
    MediaPrev,
    MediaPlay,
    MediaPause,
    MediaNext,
}

#[derive(Clone)]
pub struct CachedIcon {
    pub width: u32,
    pub height: u32,
    pub premul_rgba: Vec<u8>,
}

static ICON_SCALE_PCT: AtomicU8 = AtomicU8::new(100);
static APP_ICON_SCALE_PCT: AtomicU8 = AtomicU8::new(100);

pub fn set_icon_scale_pct(pct: u8) {
    ICON_SCALE_PCT.store(pct.clamp(75, 135), Ordering::Relaxed);
}

pub fn icon_scale_factor() -> f32 {
    (ICON_SCALE_PCT.load(Ordering::Relaxed) as f32) / 100.0
}

pub fn set_app_icon_scale_pct(pct: u8) {
    APP_ICON_SCALE_PCT.store(pct.clamp(60, 140), Ordering::Relaxed);
}

pub fn app_icon_scale_factor() -> f32 {
    (APP_ICON_SCALE_PCT.load(Ordering::Relaxed) as f32) / 100.0
}

/// Draw a normalized 24x24 Lucide-style vector icon centered at `(cx, cy)` with uniform `size`.
pub fn draw_icon(canvas: &mut Canvas, icon: UiIcon, cx: f32, cy: f32, size: f32, color: Rgba) {
    let size = size * icon_scale_factor();
    let sc = canvas.scale.max(1) as f32;
    let unit = (size * sc) / 24.0;
    let ox = (cx - size * 0.5) * sc;
    let oy = (cy - size * 0.5) * sc;

    let pt = |x: f32, y: f32| -> (f32, f32) { (ox + x * unit, oy + y * unit) };

    let mut stroke = Stroke::default();
    stroke.width = (unit * 1.9).max(1.2);
    stroke.line_cap = LineCap::Round;
    stroke.line_join = LineJoin::Round;

    let mut paint = Paint::default();
    paint.set_color(color.to_skia());
    paint.anti_alias = true;

    let mut fill_soft = Paint::default();
    let soft = Rgba::new(color.r, color.g, color.b, ((color.a as u32 * 48) / 255) as u8);
    fill_soft.set_color(soft.to_skia());
    fill_soft.anti_alias = true;

    let stroke_path = |pb: PathBuilder, pm: &mut tiny_skia::Pixmap| {
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    };

    let fill_circle_24 = |x: f32, y: f32, r: f32, p: &Paint, pm: &mut tiny_skia::Pixmap| {
        let (px, py) = pt(x, y);
        if let Some(path) = PathBuilder::from_circle(px, py, r * unit) {
            pm.fill_path(&path, p, FillRule::Winding, Transform::identity(), None);
        }
    };

    let stroke_circle_24 = |x: f32, y: f32, r: f32, pm: &mut tiny_skia::Pixmap| {
        let (px, py) = pt(x, y);
        if let Some(path) = PathBuilder::from_circle(px, py, r * unit) {
            pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    };

    let push_arc_24 = |pb: &mut PathBuilder,
                       ax: f32,
                       ay: f32,
                       r: f32,
                       start_deg: f32,
                       end_deg: f32,
                       move_first: bool| {
        let steps = 20usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let rad = (start_deg + (end_deg - start_deg) * t) * (PI / 180.0);
            let (px, py) = pt(ax + r * rad.cos(), ay + r * rad.sin());
            if i == 0 && move_first {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
    };

    let pm = &mut canvas.pixmap;

    match icon {
        UiIcon::Apps => {
            for &(rx, ry) in &[
                (3.5f32, 3.5f32),
                (13.5, 3.5),
                (3.5, 13.5),
                (13.5, 13.5),
            ] {
                let Some(path) = rounded_rect_24(ox, oy, unit, rx, ry, 7.0, 7.0, 2.0) else {
                    continue;
                };
                pm.fill_path(&path, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::List => {
            for &ry in &[6.5f32, 12.0, 17.5] {
                fill_circle_24(4.5, ry, 1.0, &paint, pm);
                let mut line = PathBuilder::new();
                let (x0, y0) = pt(8.5, ry);
                let (x1, y1) = pt(19.5, ry);
                line.move_to(x0, y0);
                line.line_to(x1, y1);
                stroke_path(line, pm);
            }
        }
        UiIcon::Fan | UiIcon::FanOff | UiIcon::FanMid | UiIcon::FanHigh => {
            let scale_f = if matches!(icon, UiIcon::FanMid | UiIcon::FanHigh) {
                0.76
            } else {
                1.0
            };
            let ft = |lx: f32, ly: f32| -> (f32, f32) {
                pt(12.0 + (lx - 12.0) * scale_f, 12.0 + (ly - 12.0) * scale_f)
            };
            stroke_circle_24(12.0, 12.0, 2.4 * scale_f, pm);
            for k in 0..4 {
                let ang = (k as f32) * (PI * 0.5);
                let cos = ang.cos();
                let sin = ang.sin();
                let rot = |lx: f32, ly: f32| -> (f32, f32) {
                    let dx = lx - 12.0;
                    let dy = ly - 12.0;
                    ft(12.0 + dx * cos - dy * sin, 12.0 + dx * sin + dy * cos)
                };
                let mut pb = PathBuilder::new();
                let (x0, y0) = rot(12.0, 9.5);
                let (c1x, c1y) = rot(9.2, 4.2);
                let (x1, y1) = rot(14.8, 3.3);
                let (c2x, c2y) = rot(17.5, 6.2);
                let (x2, y2) = rot(14.2, 10.6);
                pb.move_to(x0, y0);
                pb.quad_to(c1x, c1y, x1, y1);
                pb.quad_to(c2x, c2y, x2, y2);
                stroke_path(pb, pm);
            }
            match icon {
                UiIcon::FanOff => {
                    let mut sl = PathBuilder::new();
                    let (sx0, sy0) = pt(4.5, 4.5);
                    let (sx1, sy1) = pt(19.5, 19.5);
                    sl.move_to(sx0, sy0);
                    sl.line_to(sx1, sy1);
                    stroke_path(sl, pm);
                }
                UiIcon::FanMid => {
                    for (a0, a1) in [(-35.0f32, 25.0f32), (145.0, 205.0)] {
                        let mut arc = PathBuilder::new();
                        push_arc_24(&mut arc, 12.0, 12.0, 9.8, a0, a1, true);
                        stroke_path(arc, pm);
                    }
                }
                UiIcon::FanHigh => {
                    for (a0, a1) in [(-42.0f32, 22.0f32), (48.0, 112.0), (138.0, 202.0), (228.0, 292.0)] {
                        let mut arc = PathBuilder::new();
                        push_arc_24(&mut arc, 12.0, 12.0, 10.0, a0, a1, true);
                        stroke_path(arc, pm);
                    }
                }
                _ => {}
            }
        }
        UiIcon::FanFull => {
            // Sharp double chevron wind blades
            for dx in [-3.8f32, 3.2] {
                let mut pb = PathBuilder::new();
                let (p0x, p0y) = pt(9.0 + dx, 5.0);
                let (p1x, p1y) = pt(15.2 + dx, 12.0);
                let (p2x, p2y) = pt(9.0 + dx, 19.0);
                pb.move_to(p0x, p0y);
                pb.line_to(p1x, p1y);
                pb.line_to(p2x, p2y);
                stroke_path(pb, pm);
            }
        }
        UiIcon::Perf => {
            // Lucide Zap: crisp lightning bolt with subtle fill
            let mut pb = PathBuilder::new();
            let pts = [
                (13.5, 2.2),
                (4.8, 13.4),
                (11.4, 13.4),
                (10.5, 21.8),
                (19.2, 10.6),
                (12.6, 10.6),
            ];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Balanced => {
            // Gauge arc (145° .. 395°) + needle pointing balanced/right-up
            let mut pb = PathBuilder::new();
            push_arc_24(&mut pb, 12.0, 13.2, 8.2, 145.0, 395.0, true);
            stroke_path(pb, pm);
            let mut needle = PathBuilder::new();
            let (nx0, ny0) = pt(12.0, 13.2);
            let (nx1, ny1) = pt(16.2, 8.8);
            needle.move_to(nx0, ny0);
            needle.line_to(nx1, ny1);
            stroke_path(needle, pm);
            fill_circle_24(12.0, 13.2, 1.5, &paint, pm);
        }
        UiIcon::Eco => {
            // Lucide-style Leaf
            let mut pb = PathBuilder::new();
            let (s0x, s0y) = pt(5.5, 19.5);
            let (tipx, tipy) = pt(19.5, 4.5);
            let (c1x, c1y) = pt(5.0, 7.5);
            let (c2x, c2y) = pt(13.5, 4.5);
            let (c3x, c3y) = pt(19.5, 11.5);
            let (c4x, c4y) = pt(16.0, 19.0);
            pb.move_to(s0x, s0y);
            pb.cubic_to(c1x, c1y, c2x, c2y, tipx, tipy);
            pb.cubic_to(c3x, c3y, c4x, c4y, s0x, s0y);
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            let mut stem = PathBuilder::new();
            let (bx, by) = pt(4.5, 20.5);
            let (mx, my) = pt(13.8, 11.2);
            stem.move_to(bx, by);
            stem.line_to(mx, my);
            stroke_path(stem, pm);
        }
        UiIcon::Brightness => {
            stroke_circle_24(12.0, 12.0, 4.1, pm);
            let mut pb = PathBuilder::new();
            for k in 0..8 {
                let rad = (k as f32) * (PI * 0.25);
                let (x0, y0) = pt(12.0 + 7.2 * rad.cos(), 12.0 + 7.2 * rad.sin());
                let (x1, y1) = pt(12.0 + 9.8 * rad.cos(), 12.0 + 9.8 * rad.sin());
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
            }
            stroke_path(pb, pm);
        }
        UiIcon::BrightnessMid => {
            // Half-filled sun: solid left semicircle + stroked full core + 8 medium rays
            let mut half = PathBuilder::new();
            push_arc_24(&mut half, 12.0, 12.0, 4.1, 90.0, 270.0, true);
            half.close();
            if let Some(p) = half.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
            stroke_circle_24(12.0, 12.0, 4.1, pm);
            let mut pb = PathBuilder::new();
            for k in 0..8 {
                let rad = (k as f32) * (PI * 0.25);
                let (x0, y0) = pt(12.0 + 7.2 * rad.cos(), 12.0 + 7.2 * rad.sin());
                let (x1, y1) = pt(12.0 + 9.4 * rad.cos(), 12.0 + 9.4 * rad.sin());
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
            }
            stroke_path(pb, pm);
        }
        UiIcon::BrightnessLow => {
            stroke_circle_24(12.0, 12.0, 3.6, pm);
            let mut pb = PathBuilder::new();
            for k in 0..4 {
                let rad = (k as f32) * (PI * 0.5);
                let (x0, y0) = pt(12.0 + 6.8 * rad.cos(), 12.0 + 6.8 * rad.sin());
                let (x1, y1) = pt(12.0 + 8.8 * rad.cos(), 12.0 + 8.8 * rad.sin());
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
            }
            stroke_path(pb, pm);
        }
        UiIcon::Wallpaper => {
            // Crisp landscape image frame (Lucide Image)
            if let Some(frame) = rounded_rect_24(ox, oy, unit, 3.0, 4.0, 18.0, 16.0, 2.8) {
                pm.fill_path(&frame, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&frame, &paint, &stroke, Transform::identity(), None);
            }
            fill_circle_24(8.4, 9.0, 1.45, &paint, pm);
            let mut mt = PathBuilder::new();
            let (m0x, m0y) = pt(3.8, 17.2);
            let (m1x, m1y) = pt(8.8, 12.2);
            let (m2x, m2y) = pt(12.4, 15.6);
            let (m3x, m3y) = pt(15.6, 11.6);
            let (m4x, m4y) = pt(20.2, 16.8);
            mt.move_to(m0x, m0y);
            mt.line_to(m1x, m1y);
            mt.line_to(m2x, m2y);
            mt.line_to(m3x, m3y);
            mt.line_to(m4x, m4y);
            stroke_path(mt, pm);
        }
        UiIcon::Volume | UiIcon::VolumeMid | UiIcon::VolumeLow | UiIcon::VolumeMute => {
            // Speaker cone
            let mut sp = PathBuilder::new();
            let pts = [
                (11.0, 5.2),
                (6.4, 8.8),
                (3.2, 8.8),
                (3.2, 15.2),
                (6.4, 15.2),
                (11.0, 18.8),
            ];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            sp.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                sp.line_to(tx, ty);
            }
            sp.close();
            if let Some(p) = sp.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            match icon {
                UiIcon::Volume => {
                    let mut wv1 = PathBuilder::new();
                    push_arc_24(&mut wv1, 12.0, 12.0, 4.0, -45.0, 45.0, true);
                    stroke_path(wv1, pm);
                    let mut wv2 = PathBuilder::new();
                    push_arc_24(&mut wv2, 12.0, 12.0, 7.2, -50.0, 50.0, true);
                    stroke_path(wv2, pm);
                }
                UiIcon::VolumeMid => {
                    let mut wv = PathBuilder::new();
                    push_arc_24(&mut wv, 12.0, 12.0, 4.6, -42.0, 42.0, true);
                    stroke_path(wv, pm);
                }
                UiIcon::VolumeLow => {
                    let mut wv = PathBuilder::new();
                    push_arc_24(&mut wv, 12.0, 12.0, 3.6, -35.0, 35.0, true);
                    stroke_path(wv, pm);
                }
                _ => {
                    let mut xm = PathBuilder::new();
                    let (a0, b0) = pt(15.6, 9.4);
                    let (a1, b1) = pt(20.4, 14.6);
                    let (c0, d0) = pt(20.4, 9.4);
                    let (c1, d1) = pt(15.6, 14.6);
                    xm.move_to(a0, b0);
                    xm.line_to(a1, b1);
                    xm.move_to(c0, d0);
                    xm.line_to(c1, d1);
                    stroke_path(xm, pm);
                }
            }
        }
        UiIcon::WifiHigh | UiIcon::WifiMid | UiIcon::WifiLow | UiIcon::WifiOff => {
            fill_circle_24(12.0, 19.0, 1.4, &paint, pm);
            let max_arcs = match icon {
                UiIcon::WifiHigh => 3,
                UiIcon::WifiMid | UiIcon::WifiOff => 2,
                _ => 1,
            };
            for (idx, radius) in [4.8f32, 8.4, 12.0].into_iter().take(max_arcs).enumerate() {
                let mut arc = PathBuilder::new();
                let spread = if idx == 2 { 46.0 } else { 44.0 };
                push_arc_24(&mut arc, 12.0, 19.0, radius, -90.0 - spread, -90.0 + spread, true);
                stroke_path(arc, pm);
            }
            if icon == UiIcon::WifiOff {
                let mut sl = PathBuilder::new();
                let (sx0, sy0) = pt(4.5, 4.5);
                let (sx1, sy1) = pt(19.5, 19.5);
                sl.move_to(sx0, sy0);
                sl.line_to(sx1, sy1);
                stroke_path(sl, pm);
            }
        }
        UiIcon::Ethernet => {
            if let Some(top) = rounded_rect_24(ox, oy, unit, 8.5, 3.5, 7.0, 5.0, 1.4) {
                pm.fill_path(&top, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&top, &paint, &stroke, Transform::identity(), None);
            }
            for rx in [3.5f32, 15.0f32] {
                if let Some(node) = rounded_rect_24(ox, oy, unit, rx, 15.5, 5.5, 5.0, 1.4) {
                    pm.fill_path(&node, &fill_soft, FillRule::Winding, Transform::identity(), None);
                    pm.stroke_path(&node, &paint, &stroke, Transform::identity(), None);
                }
            }
            let mut bus = PathBuilder::new();
            let (s0x, s0y) = pt(12.0, 8.5);
            let (s1x, s1y) = pt(12.0, 12.6);
            let (h0x, h0y) = pt(6.25, 12.6);
            let (h1x, h1y) = pt(17.75, 12.6);
            let (l0x, l0y) = pt(6.25, 15.5);
            let (r0x, r0y) = pt(17.75, 15.5);
            bus.move_to(s0x, s0y);
            bus.line_to(s1x, s1y);
            bus.move_to(h0x, h0y);
            bus.line_to(h1x, h1y);
            bus.move_to(h0x, h0y);
            bus.line_to(l0x, l0y);
            bus.move_to(h1x, h1y);
            bus.line_to(r0x, r0y);
            stroke_path(bus, pm);
        }
        UiIcon::Lock => {
            if let Some(body) = rounded_rect_24(ox, oy, unit, 5.5, 11.0, 13.0, 9.5, 2.2) {
                pm.fill_path(&body, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let mut shackle = PathBuilder::new();
            let (s0x, s0y) = pt(8.5, 11.0);
            let (s1x, s1y) = pt(8.5, 8.0);
            shackle.move_to(s0x, s0y);
            shackle.line_to(s1x, s1y);
            push_arc_24(&mut shackle, 12.0, 8.0, 3.5, 180.0, 360.0, false);
            let (s2x, s2y) = pt(15.5, 11.0);
            shackle.line_to(s2x, s2y);
            stroke_path(shackle, pm);
        }
        UiIcon::Shield => {
            let mut pb = PathBuilder::new();
            let pts = [
                (12.0, 3.2),
                (19.0, 6.2),
                (19.0, 11.8),
                (12.0, 20.8),
                (5.0, 11.8),
                (5.0, 6.2),
            ];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Bluetooth => {
            let mut pb = PathBuilder::new();
            let seq = [
                (7.5, 7.2),
                (16.5, 15.8),
                (12.0, 20.0),
                (12.0, 4.0),
                (16.5, 8.2),
                (7.5, 16.8),
            ];
            let (sx, sy) = pt(seq[0].0, seq[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &seq[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            stroke_path(pb, pm);
        }
        UiIcon::Power => {
            let mut pb = PathBuilder::new();
            push_arc_24(&mut pb, 12.0, 12.8, 7.6, -50.0, 230.0, true);
            stroke_path(pb, pm);
            let mut bar = PathBuilder::new();
            let (x0, y0) = pt(12.0, 3.0);
            let (x1, y1) = pt(12.0, 11.4);
            bar.move_to(x0, y0);
            bar.line_to(x1, y1);
            stroke_path(bar, pm);
        }
        UiIcon::Minimized => {
            if let Some(win) = rounded_rect_24(ox, oy, unit, 3.5, 4.5, 17.0, 15.0, 2.6) {
                pm.fill_path(&win, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&win, &paint, &stroke, Transform::identity(), None);
            }
            let mut line = PathBuilder::new();
            let (x0, y0) = pt(7.5, 15.0);
            let (x1, y1) = pt(16.5, 15.0);
            line.move_to(x0, y0);
            line.line_to(x1, y1);
            stroke_path(line, pm);
        }
        UiIcon::Search => {
            stroke_circle_24(10.5, 10.5, 6.2, pm);
            let mut hnd = PathBuilder::new();
            let (x0, y0) = pt(15.2, 15.2);
            let (x1, y1) = pt(20.0, 20.0);
            hnd.move_to(x0, y0);
            hnd.line_to(x1, y1);
            stroke_path(hnd, pm);
        }
        UiIcon::Refresh => {
            let mut arc = PathBuilder::new();
            push_arc_24(&mut arc, 12.0, 12.0, 7.2, -30.0, 245.0, true);
            stroke_path(arc, pm);
            // Small arrowhead near angle -30° (~18.2, 8.4)
            let mut arr = PathBuilder::new();
            let (a0, b0) = pt(15.0, 5.4);
            let (a1, b1) = pt(18.8, 8.2);
            let (a2, b2) = pt(14.8, 9.6);
            arr.move_to(a0, b0);
            arr.line_to(a1, b1);
            arr.line_to(a2, b2);
            stroke_path(arr, pm);
        }
        UiIcon::Moon => {
            // Crescent moon built with outer + inner arcs
            let mut pb = PathBuilder::new();
            push_arc_24(&mut pb, 12.4, 12.0, 7.6, -75.0, 165.0, true);
            push_arc_24(&mut pb, 15.2, 9.5, 5.6, 145.0, -55.0, false);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::LogOut => {
            let mut door = PathBuilder::new();
            let pts = [(9.5, 4.0), (4.5, 4.0), (4.5, 20.0), (9.5, 20.0)];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            door.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                door.line_to(tx, ty);
            }
            stroke_path(door, pm);

            let mut arr = PathBuilder::new();
            let (lx0, ly0) = pt(10.0, 12.0);
            let (lx1, ly1) = pt(20.0, 12.0);
            let (ax0, ay0) = pt(16.0, 8.0);
            let (ax1, ay1) = pt(20.0, 12.0);
            let (ax2, ay2) = pt(16.0, 16.0);
            arr.move_to(lx0, ly0);
            arr.line_to(lx1, ly1);
            arr.move_to(ax0, ay0);
            arr.line_to(ax1, ay1);
            arr.line_to(ax2, ay2);
            stroke_path(arr, pm);
        }
        UiIcon::AppFallback => {
            if let Some(win) = rounded_rect_24(ox, oy, unit, 3.8, 3.8, 16.4, 16.4, 3.5) {
                pm.fill_path(&win, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&win, &paint, &stroke, Transform::identity(), None);
            }
            fill_circle_24(12.0, 12.0, 2.2, &paint, pm);
        }
        UiIcon::Pin => {
            let mut pb = PathBuilder::new();
            let pts = [(8.0, 4.5), (16.0, 4.5), (15.0, 10.5), (18.0, 14.0), (6.0, 14.0), (9.0, 10.5)];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            let mut needle = PathBuilder::new();
            let (x0, y0) = pt(12.0, 14.0);
            let (x1, y1) = pt(12.0, 20.5);
            needle.move_to(x0, y0);
            needle.line_to(x1, y1);
            stroke_path(needle, pm);
        }
        UiIcon::Close => {
            let mut pb = PathBuilder::new();
            let (a0, b0) = pt(6.5, 6.5);
            let (a1, b1) = pt(17.5, 17.5);
            let (c0, d0) = pt(17.5, 6.5);
            let (c1, d1) = pt(6.5, 17.5);
            pb.move_to(a0, b0);
            pb.line_to(a1, b1);
            pb.move_to(c0, d0);
            pb.line_to(c1, d1);
            stroke_path(pb, pm);
        }
        UiIcon::Bell | UiIcon::BellOff => {
            let mut pb = PathBuilder::new();
            push_arc_24(&mut pb, 12.0, 9.8, 5.4, -180.0, 0.0, true);
            let (r0, r1) = pt(17.4, 14.8);
            let (r2, r3) = pt(19.2, 16.8);
            let (l2, l3) = pt(4.8, 16.8);
            let (l0, l1) = pt(6.6, 14.8);
            pb.line_to(r0, r1);
            pb.line_to(r2, r3);
            pb.line_to(l2, l3);
            pb.line_to(l0, l1);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            let mut clapper = PathBuilder::new();
            push_arc_24(&mut clapper, 12.0, 17.2, 2.3, 15.0, 165.0, true);
            stroke_path(clapper, pm);
            if icon == UiIcon::BellOff {
                let mut sl = PathBuilder::new();
                let (sx0, sy0) = pt(4.5, 4.5);
                let (sx1, sy1) = pt(19.5, 19.5);
                sl.move_to(sx0, sy0);
                sl.line_to(sx1, sy1);
                stroke_path(sl, pm);
            }
        }
        UiIcon::ChevronLeft => {
            let mut pb = PathBuilder::new();
            let (p0x, p0y) = pt(14.8, 5.8);
            let (p1x, p1y) = pt(8.6, 12.0);
            let (p2x, p2y) = pt(14.8, 18.2);
            pb.move_to(p0x, p0y);
            pb.line_to(p1x, p1y);
            pb.line_to(p2x, p2y);
            stroke_path(pb, pm);
        }
        UiIcon::ChevronRight => {
            let mut pb = PathBuilder::new();
            let (p0x, p0y) = pt(9.2, 5.8);
            let (p1x, p1y) = pt(15.4, 12.0);
            let (p2x, p2y) = pt(9.2, 18.2);
            pb.move_to(p0x, p0y);
            pb.line_to(p1x, p1y);
            pb.line_to(p2x, p2y);
            stroke_path(pb, pm);
        }
        UiIcon::Calculator => {
            if let Some(rect) = rounded_rect_24(ox, oy, unit, 4.5, 3.0, 15.0, 18.0, 2.4) {
                pm.fill_path(&rect, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&rect, &paint, &stroke, Transform::identity(), None);
            }
            let mut scr = PathBuilder::new();
            let (x0, y0) = pt(8.0, 7.2);
            let (x1, y1) = pt(16.0, 7.2);
            scr.move_to(x0, y0);
            scr.line_to(x1, y1);
            stroke_path(scr, pm);
            for gy in [11.6f32, 15.8f32] {
                for gx in [8.5f32, 12.0f32, 15.5f32] {
                    fill_circle_24(gx, gy, 1.05, &paint, pm);
                }
            }
        }
        UiIcon::File => {
            let mut pb = PathBuilder::new();
            let pts = [(6.0, 3.5), (14.0, 3.5), (18.0, 7.5), (18.0, 20.5), (6.0, 20.5)];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
            let mut fold = PathBuilder::new();
            let (f0x, f0y) = pt(14.0, 3.5);
            let (f1x, f1y) = pt(14.0, 7.8);
            let (f2x, f2y) = pt(18.0, 7.8);
            fold.move_to(f0x, f0y);
            fold.line_to(f1x, f1y);
            fold.line_to(f2x, f2y);
            stroke_path(fold, pm);
        }
        UiIcon::Filter => {
            let mut pb = PathBuilder::new();
            let pts = [(4.0, 5.5), (20.0, 5.5), (13.8, 12.6), (13.8, 18.8), (10.2, 17.0), (10.2, 12.6)];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Camera => {
            if let Some(body) = rounded_rect_24(ox, oy, unit, 3.0, 6.2, 18.0, 13.8, 2.8) {
                pm.fill_path(&body, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let mut top = PathBuilder::new();
            let (t0x, t0y) = pt(8.2, 6.2);
            let (t1x, t1y) = pt(9.8, 4.0);
            let (t2x, t2y) = pt(14.2, 4.0);
            let (t3x, t3y) = pt(15.8, 6.2);
            top.move_to(t0x, t0y);
            top.line_to(t1x, t1y);
            top.line_to(t2x, t2y);
            top.line_to(t3x, t3y);
            stroke_path(top, pm);
            stroke_circle_24(12.0, 13.0, 3.4, pm);
        }
        UiIcon::Video => {
            if let Some(box_r) = rounded_rect_24(ox, oy, unit, 3.0, 6.5, 13.0, 11.0, 2.5) {
                pm.fill_path(&box_r, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&box_r, &paint, &stroke, Transform::identity(), None);
            }
            let mut lens = PathBuilder::new();
            let (l0x, l0y) = pt(16.0, 10.2);
            let (l1x, l1y) = pt(21.0, 7.2);
            let (l2x, l2y) = pt(21.0, 16.8);
            let (l3x, l3y) = pt(16.0, 13.8);
            lens.move_to(l0x, l0y);
            lens.line_to(l1x, l1y);
            lens.line_to(l2x, l2y);
            lens.line_to(l3x, l3y);
            lens.close();
            if let Some(p) = lens.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Stop => {
            if let Some(sq) = rounded_rect_24(ox, oy, unit, 5.5, 5.5, 13.0, 13.0, 2.5) {
                pm.fill_path(&sq, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        UiIcon::Folder => {
            let mut pb = PathBuilder::new();
            let pts = [
                (3.5, 5.5),
                (9.8, 5.5),
                (11.8, 8.0),
                (20.5, 8.0),
                (20.5, 19.0),
                (3.5, 19.0),
            ];
            let (sx, sy) = pt(pts[0].0, pts[0].1);
            pb.move_to(sx, sy);
            for &(px, py) in &pts[1..] {
                let (tx, ty) = pt(px, py);
                pb.line_to(tx, ty);
            }
            pb.close();
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Trash => {
            let mut top = PathBuilder::new();
            let (t0x, t0y) = pt(4.5, 6.8);
            let (t1x, t1y) = pt(19.5, 6.8);
            top.move_to(t0x, t0y);
            top.line_to(t1x, t1y);
            stroke_path(top, pm);
            let mut lid = PathBuilder::new();
            let (l0x, l0y) = pt(9.0, 6.8);
            let (l1x, l1y) = pt(9.8, 4.2);
            let (l2x, l2y) = pt(14.2, 4.2);
            let (l3x, l3y) = pt(15.0, 6.8);
            lid.move_to(l0x, l0y);
            lid.line_to(l1x, l1y);
            lid.line_to(l2x, l2y);
            lid.line_to(l3x, l3y);
            stroke_path(lid, pm);
            if let Some(can) = rounded_rect_24(ox, oy, unit, 6.2, 6.8, 11.6, 13.4, 2.0) {
                pm.fill_path(&can, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&can, &paint, &stroke, Transform::identity(), None);
            }
        }
        UiIcon::Terminal => {
            if let Some(bx) = rounded_rect_24(ox, oy, unit, 3.2, 4.5, 17.6, 15.0, 2.8) {
                pm.fill_path(&bx, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&bx, &paint, &stroke, Transform::identity(), None);
            }
            let mut ch = PathBuilder::new();
            let (c0x, c0y) = pt(7.2, 9.2);
            let (c1x, c1y) = pt(10.8, 12.2);
            let (c2x, c2y) = pt(7.2, 15.2);
            ch.move_to(c0x, c0y);
            ch.line_to(c1x, c1y);
            ch.line_to(c2x, c2y);
            stroke_path(ch, pm);
            let mut bar = PathBuilder::new();
            let (b0x, b0y) = pt(12.5, 15.2);
            let (b1x, b1y) = pt(16.8, 15.2);
            bar.move_to(b0x, b0y);
            bar.line_to(b1x, b1y);
            stroke_path(bar, pm);
        }
        UiIcon::Desktop => {
            if let Some(scr) = rounded_rect_24(ox, oy, unit, 3.0, 4.2, 18.0, 11.8, 2.2) {
                pm.fill_path(&scr, &fill_soft, FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&scr, &paint, &stroke, Transform::identity(), None);
            }
            let mut stand = PathBuilder::new();
            let (s0x, s0y) = pt(12.0, 16.0);
            let (s1x, s1y) = pt(12.0, 19.6);
            stand.move_to(s0x, s0y);
            stand.line_to(s1x, s1y);
            let (b0x, b0y) = pt(7.6, 19.6);
            let (b1x, b1y) = pt(16.4, 19.6);
            stand.move_to(b0x, b0y);
            stand.line_to(b1x, b1y);
            stroke_path(stand, pm);
        }
        UiIcon::MediaPrev => {
            let mut bar = PathBuilder::new();
            let (bx0, by0) = pt(5.5, 6.2);
            let (bx1, by1) = pt(5.5, 17.8);
            bar.move_to(bx0, by0);
            bar.line_to(bx1, by1);
            stroke_path(bar, pm);

            let mut tri = PathBuilder::new();
            let (x0, y0) = pt(18.2, 6.0);
            let (x1, y1) = pt(9.2, 12.0);
            let (x2, y2) = pt(18.2, 18.0);
            tri.move_to(x0, y0);
            tri.line_to(x1, y1);
            tri.line_to(x2, y2);
            tri.close();
            if let Some(p) = tri.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        UiIcon::MediaPlay => {
            let mut tri = PathBuilder::new();
            let (x0, y0) = pt(7.2, 5.4);
            let (x1, y1) = pt(19.0, 12.0);
            let (x2, y2) = pt(7.2, 18.6);
            tri.move_to(x0, y0);
            tri.line_to(x1, y1);
            tri.line_to(x2, y2);
            tri.close();
            if let Some(p) = tri.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
        UiIcon::MediaPause => {
            for px in [6.5f32, 13.7] {
                if let Some(r) = rounded_rect_24(ox, oy, unit, px, 5.5, 3.8, 13.0, 1.2) {
                    pm.fill_path(&r, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        UiIcon::MediaNext => {
            let mut tri = PathBuilder::new();
            let (x0, y0) = pt(5.8, 6.0);
            let (x1, y1) = pt(14.8, 12.0);
            let (x2, y2) = pt(5.8, 18.0);
            tri.move_to(x0, y0);
            tri.line_to(x1, y1);
            tri.line_to(x2, y2);
            tri.close();
            if let Some(p) = tri.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
            }

            let mut bar = PathBuilder::new();
            let (bx0, by0) = pt(18.5, 6.2);
            let (bx1, by1) = pt(18.5, 17.8);
            bar.move_to(bx0, by0);
            bar.line_to(bx1, by1);
            stroke_path(bar, pm);
        }
    }
}

fn rounded_rect_24(
    ox: f32,
    oy: f32,
    unit: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) -> Option<tiny_skia::Path> {
    let px = ox + x * unit;
    let py = oy + y * unit;
    let pw = w * unit;
    let ph = h * unit;
    let pr = (r * unit).min(pw * 0.5).min(ph * 0.5);
    let mut pb = PathBuilder::new();
    if pr <= 0.1 {
        let rect = Rect::from_xywh(px, py, pw, ph)?;
        pb.push_rect(rect);
        return pb.finish();
    }
    let k = pr * 0.552_284_8;
    pb.move_to(px + pr, py);
    pb.line_to(px + pw - pr, py);
    pb.cubic_to(px + pw - pr + k, py, px + pw, py + pr - k, px + pw, py + pr);
    pb.line_to(px + pw, py + ph - pr);
    pb.cubic_to(
        px + pw,
        py + ph - pr + k,
        px + pw - pr + k,
        py + ph,
        px + pw - pr,
        py + ph,
    );
    pb.line_to(px + pr, py + ph);
    pb.cubic_to(px + pr - k, py + ph, px, py + ph - pr + k, px, py + ph - pr);
    pb.line_to(px, py + pr);
    pb.cubic_to(px, py + pr - k, px + pr - k, py, px + pr, py);
    pb.close();
    pb.finish()
}

pub struct IconResolver {
    search_dirs: Vec<PathBuf>,
    pixmaps_dir: PathBuf,
    path_cache: HashMap<String, Option<PathBuf>>,
    raster_cache: HashMap<(String, u32), Option<CachedIcon>>,
}

impl IconResolver {
    pub fn new() -> Self {
        let primary = detect_icon_theme();
        let home = home_dir();
        let bases = [
            home.join(".local/share/icons"),
            PathBuf::from("/usr/share/icons"),
            PathBuf::from("/var/lib/flatpak/exports/share/icons"),
            home.join(".local/share/flatpak/exports/share/icons"),
        ];

        let mut themes = Vec::new();
        let mut seen = HashSet::new();
        collect_theme_chain(&primary, &bases, &mut themes, &mut seen, 0);
        for fb in ["hicolor", "Adwaita", "breeze"] {
            if seen.insert(fb.to_string()) {
                themes.push(fb.to_string());
            }
        }

        let subdirs = [
            "apps/scalable",
            "scalable/apps",
            "apps/64",
            "apps/48",
            "64x64/apps",
            "48x48/apps",
            "128x128/apps",
            "apps/32",
            "32x32/apps",
            "apps/24",
            "apps/22",
            "256x256/apps",
            "places/scalable",
            "scalable/places",
            "256x256@2x/places",
            "256x256/places",
            "128x128/places",
            "64x64/places",
            "48x48@2x/places",
            "48x48/places",
            "32x32@2x/places",
            "32x32/places",
            "24x24@2x/places",
            "24x24/places",
            "places/64",
            "places/48",
            "places/32",
            "categories/scalable",
            "devices/scalable",
            "status/scalable",
            "mimetypes/scalable",
            "actions/scalable",
        ];

        let mut search_dirs = Vec::new();
        for theme in &themes {
            for base in &bases {
                let tdir = base.join(theme);
                if !tdir.is_dir() {
                    continue;
                }
                for sub in &subdirs {
                    let full = tdir.join(sub);
                    if full.is_dir() {
                        search_dirs.push(full);
                    }
                }
            }
        }

        Self {
            search_dirs,
            pixmaps_dir: PathBuf::from("/usr/share/pixmaps"),
            path_cache: HashMap::new(),
            raster_cache: HashMap::new(),
        }
    }

    pub fn resolve_icon_path(&mut self, icon_name: &str) -> Option<PathBuf> {
        let name = icon_name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some(cached) = self.path_cache.get(name) {
            return cached.clone();
        }

        let resolved = self.find_icon_uncached(name);
        self.path_cache.insert(name.to_string(), resolved.clone());
        resolved
    }

    fn find_icon_uncached(&self, name: &str) -> Option<PathBuf> {
        let p = Path::new(name);
        if p.is_absolute() && p.is_file() {
            return Some(p.to_path_buf());
        }

        let mut candidates = vec![name.to_string()];
        let low = name.to_lowercase();
        if low != name {
            candidates.push(low.clone());
        }
        if let Some((_, tail)) = name.rsplit_once('.') {
            if !tail.is_empty() {
                candidates.push(tail.to_string());
                let tlow = tail.to_lowercase();
                if tlow != tail {
                    candidates.push(tlow);
                }
            }
        }

        let exts = ["svg", "svgz", "png"];
        for dir in &self.search_dirs {
            for cand in &candidates {
                let direct = dir.join(cand);
                if direct.is_file() {
                    return Some(direct);
                }
                for ext in &exts {
                    let f = dir.join(format!("{cand}.{ext}"));
                    if f.is_file() {
                        return Some(f);
                    }
                }
            }
        }

        if self.pixmaps_dir.is_dir() {
            for cand in &candidates {
                let direct = self.pixmaps_dir.join(cand);
                if direct.is_file() {
                    return Some(direct);
                }
                for ext in &exts {
                    let f = self.pixmaps_dir.join(format!("{cand}.{ext}"));
                    if f.is_file() {
                        return Some(f);
                    }
                }
            }
        }
        None
    }

    pub fn clear_cache(&mut self) {
        self.path_cache.clear();
        self.raster_cache.clear();
    }

    pub fn get_icon(&mut self, icon_name: &str, target_px: u32) -> Option<CachedIcon> {
        let key_name = icon_name.trim();
        if key_name.is_empty() {
            return None;
        }
        let key = (key_name.to_string(), target_px);
        if let Some(hit) = self.raster_cache.get(&key) {
            return hit.clone();
        }
        let loaded = self
            .resolve_icon_path(key_name)
            .and_then(|path| render_icon_file(&path, target_px));
        self.raster_cache.insert(key, loaded.clone());
        loaded
    }
}

pub fn detect_icon_theme() -> String {
    let home = home_dir();
    for ini in [
        home.join(".config/gtk-4.0/settings.ini"),
        home.join(".config/gtk-3.0/settings.ini"),
    ] {
        if let Ok(raw) = fs::read_to_string(&ini) {
            for line in raw.lines() {
                let t = line.trim();
                if let Some((k, v)) = t.split_once('=') {
                    if k.trim() == "gtk-icon-theme-name" {
                        let theme = v.trim().trim_matches('\'').trim_matches('"');
                        if !theme.is_empty() {
                            return theme.to_string();
                        }
                    }
                }
            }
        }
    }
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_matches('\'')
                .trim_matches('"')
                .to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "Colloid-Nord-Yaru-Blue".to_string()
}

fn collect_theme_chain(
    name: &str,
    bases: &[PathBuf],
    out: &mut Vec<String>,
    seen: &mut HashSet<String>,
    depth: usize,
) {
    if name.is_empty() || depth > 2 || !seen.insert(name.to_string()) {
        return;
    }
    out.push(name.to_string());
    for base in bases {
        let idx = base.join(name).join("index.theme");
        let Ok(raw) = fs::read_to_string(&idx) else {
            continue;
        };
        for line in raw.lines() {
            let t = line.trim();
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == "Inherits" {
                    for parent in v.split(',') {
                        collect_theme_chain(parent.trim(), bases, out, seen, depth + 1);
                    }
                    return;
                }
            }
        }
    }
}

fn render_icon_file(path: &Path, target_px: u32) -> Option<CachedIcon> {
    let target_px = target_px.max(16);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    if ext == "svg" || ext == "svgz" {
        let bytes = fs::read(path).ok()?;
        let mut opt = resvg::usvg::Options::default();
        if let Some(parent) = path.parent() {
            opt.resources_dir = Some(parent.to_path_buf());
        }
        let tree = resvg::usvg::Tree::from_data(&bytes, &opt).ok()?;
        let size = tree.size();
        let sw = size.width().max(1.0);
        let sh = size.height().max(1.0);
        let scale = (target_px as f32 / sw).min(target_px as f32 / sh);
        let dx = ((target_px as f32) - sw * scale) * 0.5;
        let dy = ((target_px as f32) - sh * scale) * 0.5;
        let mut pm = resvg::tiny_skia::Pixmap::new(target_px, target_px)?;
        let tf = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
        resvg::render(&tree, tf, &mut pm.as_mut());
        return Some(CachedIcon {
            width: target_px,
            height: target_px,
            premul_rgba: pm.take(),
        });
    }

    let img = image::open(path).ok()?;
    let resized = img.resize(target_px, target_px, FilterType::Triangle);
    let rgba = resized.into_rgba8();
    let w = rgba.width();
    let h = rgba.height();
    let raw = rgba.into_raw();
    let mut premul = Vec::with_capacity(raw.len());
    for ch in raw.chunks_exact(4) {
        let a = ch[3] as u32;
        premul.push(((ch[0] as u32 * a + 127) / 255) as u8);
        premul.push(((ch[1] as u32 * a + 127) / 255) as u8);
        premul.push(((ch[2] as u32 * a + 127) / 255) as u8);
        premul.push(ch[3]);
    }
    Some(CachedIcon {
        width: w,
        height: h,
        premul_rgba: premul,
    })
}
