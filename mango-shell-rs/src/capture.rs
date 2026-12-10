use crate::icons::{draw_icon, UiIcon};
use crate::render::{Canvas, TextEngine};
use crate::system::{home_dir, run_capture, spawn_detached, ClientInfo};
use crate::theme::{Rgba, Theme};
use chrono::Local;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;
use tiny_skia::{BlendMode, Color, Paint, Rect, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureScope {
    Region,
    Screen,
    Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureKind {
    Photo,
    Video,
}

#[derive(Clone, Debug)]
pub enum CaptureHitAction {
    SetScope(CaptureScope),
    SetKind(CaptureKind),
    ToggleAudio,
    StartCapture,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct CaptureHit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: CaptureHitAction,
}

#[derive(Clone, Debug)]
pub enum CaptureEvent {
    None,
    Redraw,
    Cancel,
    Execute {
        monitor: String,
        mon_x: i32,
        mon_y: i32,
        scope: CaptureScope,
        kind: CaptureKind,
        rect: Option<(i32, i32, i32, i32)>,
        with_audio: bool,
    },
}

pub struct CaptureState {
    pub monitor: String,
    pub mon_x: i32,
    pub mon_y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: i32,

    pub scope: CaptureScope,
    pub kind: CaptureKind,
    pub record_audio: bool,

    pub dragging: bool,
    pub drag_start: (f32, f32),
    pub drag_cur: (f32, f32),
    pub selected_rect: Option<(f32, f32, f32, f32)>,

    pub clients_on_mon: Vec<ClientInfo>,
    pub hover_client: Option<usize>,
    pub hover_hit: Option<usize>,
    pub hits: Vec<CaptureHit>,
    pub toolbar_rect: (f32, f32, f32, f32),
}

impl CaptureState {
    pub fn new(
        monitor: String,
        mon_x: i32,
        mon_y: i32,
        width: u32,
        height: u32,
        scale: i32,
        clients: Vec<ClientInfo>,
    ) -> Self {
        let clients_on_mon = clients
            .into_iter()
            .filter(|c| c.monitor == monitor && c.is_visible && !c.is_minimized && c.width > 10 && c.height > 10)
            .collect();
        Self {
            monitor,
            mon_x,
            mon_y,
            width,
            height,
            scale: scale.max(1),
            scope: CaptureScope::Region,
            kind: CaptureKind::Photo,
            record_audio: false,
            dragging: false,
            drag_start: (0.0, 0.0),
            drag_cur: (0.0, 0.0),
            selected_rect: None,
            clients_on_mon,
            hover_client: None,
            hover_hit: None,
            hits: Vec::new(),
            toolbar_rect: (0.0, 0.0, 0.0, 0.0),
        }
    }

    fn local_client_rect(&self, c: &ClientInfo) -> (f32, f32, f32, f32) {
        (
            (c.x - self.mon_x) as f32,
            (c.y - self.mon_y) as f32,
            c.width as f32,
            c.height as f32,
        )
    }

    fn active_cutout(&self) -> Option<(f32, f32, f32, f32)> {
        match self.scope {
            CaptureScope::Screen => Some((0.0, 0.0, self.width as f32, self.height as f32)),
            CaptureScope::Region => {
                if self.dragging {
                    let x0 = self.drag_start.0.min(self.drag_cur.0);
                    let y0 = self.drag_start.1.min(self.drag_cur.1);
                    let rw = (self.drag_cur.0 - self.drag_start.0).abs();
                    let rh = (self.drag_cur.1 - self.drag_start.1).abs();
                    if rw >= 4.0 && rh >= 4.0 {
                        Some((x0, y0, rw, rh))
                    } else {
                        None
                    }
                } else {
                    self.selected_rect
                }
            }
            CaptureScope::Window => {
                self.hover_client
                    .and_then(|idx| self.clients_on_mon.get(idx))
                    .map(|c| self.local_client_rect(c))
                    .or(self.selected_rect)
            }
        }
    }

    fn in_toolbar(&self, x: f32, y: f32) -> bool {
        let (tx, ty, tw, th) = self.toolbar_rect;
        x >= tx && x <= tx + tw && y >= ty && y <= ty + th
    }

    pub fn render(&mut self, theme: &Theme, text: &mut TextEngine) -> Option<Canvas> {
        let w = self.width.max(1);
        let h = self.height.max(1);
        let mut canvas = Canvas::new(w, h, self.scale)?;
        self.hits.clear();

        let wf = w as f32;
        let hf = h as f32;
        let sc = self.scale as f32;

        // Scrim over entire monitor
        canvas.fill_rect(0.0, 0.0, wf, hf, Rgba::new(0, 0, 0, 125));

        // Clear selected/hovered cutout
        if let Some((rx, ry, rw, rh)) = self.active_cutout() {
            let cx = rx.clamp(0.0, wf);
            let cy = ry.clamp(0.0, hf);
            let cw = rw.min(wf - cx).max(1.0);
            let ch = rh.min(hf - cy).max(1.0);
            if let Some(rect) = Rect::from_xywh(cx * sc, cy * sc, cw * sc, ch * sc) {
                let mut clear_paint = Paint::default();
                clear_paint.blend_mode = BlendMode::Source;
                clear_paint.set_color(Color::TRANSPARENT);
                canvas.pixmap.fill_rect(rect, &clear_paint, Transform::identity(), None);
            }
            if self.scope != CaptureScope::Screen {
                canvas.stroke_rounded_rect(cx, cy, cw, ch, 4.0, 2.0, theme.active_bg);
                let dim_lbl = format!("{} × {}", cw.round() as i32, ch.round() as i32);
                let bw = text.measure_width(&dim_lbl, 11.5) + 16.0;
                let bx = cx.min(wf - bw - 8.0).max(8.0);
                let by = if cy >= 28.0 { cy - 26.0 } else { cy + 8.0 };
                canvas.fill_rounded_rect(bx, by, bw, 22.0, 6.0, theme.bg);
                canvas.draw_text_center(text, &dim_lbl, bx + bw * 0.5, by + 11.0, 11.5, theme.fg_main, None);
            } else {
                canvas.stroke_rounded_rect(2.0, 2.0, wf - 4.0, hf - 4.0, 0.0, 3.0, theme.active_bg);
            }
        } else if self.scope == CaptureScope::Region {
            let hint = "Drag to select region or pick a mode below  ·  Esc to cancel";
            let hw = text.measure_width(hint, 13.0) + 28.0;
            let hx = (wf - hw) * 0.5;
            let hy = hf * 0.42;
            canvas.fill_rounded_rect(hx, hy, hw, 34.0, 9.0, theme.bg);
            canvas.stroke_rounded_rect(hx, hy, hw, 34.0, 9.0, 1.0, theme.border);
            canvas.draw_text_center(text, hint, wf * 0.5, hy + 17.0, 13.0, theme.fg_main, None);
        }

        // Bottom floating GNOME-like capture toolbar
        let bar_h = 46.0f32;
        let show_audio = self.kind == CaptureKind::Video;
        let bar_w = if show_audio { 624.0f32 } else { 546.0f32 };
        let bar_x = (wf - bar_w) * 0.5;
        let bar_y = (hf - bar_h - 42.0).max(20.0);
        self.toolbar_rect = (bar_x, bar_y, bar_w, bar_h);

        canvas.fill_rounded_rect(bar_x, bar_y, bar_w, bar_h, 13.0, theme.bg);
        canvas.stroke_rounded_rect(bar_x, bar_y, bar_w, bar_h, 13.0, 1.0, theme.border_strong);

        let cy = bar_y + bar_h * 0.5;
        let btn_h = 30.0f32;
        let btn_y = bar_y + (bar_h - btn_h) * 0.5;
        let mut x = bar_x + 10.0;

        let push_btn = |canvas: &mut Canvas,
                            text: &mut TextEngine,
                            hits: &mut Vec<CaptureHit>,
                            bx: f32,
                            bw: f32,
                            ico: Option<UiIcon>,
                            lbl: &str,
                            active: bool,
                            accent: bool,
                            act: CaptureHitAction| {
            let hidx = hits.len();
            let hov = self.hover_hit == Some(hidx);
            let (bg, fg) = if accent {
                (theme.active_bg, theme.fg_dark)
            } else if active {
                (theme.elevated, theme.fg_main)
            } else if hov {
                (theme.popover, theme.fg_main)
            } else {
                (theme.dialog, theme.fg_soft)
            };
            canvas.fill_rounded_rect(bx, btn_y, bw, btn_h, 8.0, bg);
            if active && !accent {
                canvas.stroke_rounded_rect(bx, btn_y, bw, btn_h, 8.0, 1.0, theme.border_focus);
            }
            match (ico, lbl.is_empty()) {
                (Some(ic), true) => draw_icon(canvas, ic, bx + bw * 0.5, cy, 14.0, fg),
                (Some(ic), false) => {
                    let tw = text.measure_width(lbl, 12.0);
                    let sx = bx + (bw - (13.0 + 5.0 + tw)) * 0.5;
                    draw_icon(canvas, ic, sx + 6.5, cy, 13.0, fg);
                    canvas.draw_text_left(text, lbl, sx + 18.0, cy, 12.0, fg, None);
                }
                (None, _) => {
                    canvas.draw_text_center(text, lbl, bx + bw * 0.5, cy, 12.0, fg, None);
                }
            }
            hits.push(CaptureHit {
                x: bx,
                y: btn_y,
                w: bw,
                h: btn_h,
                action: act,
            });
        };

        // Scopes
        for (lbl, sc_val, bw) in [
            ("Region", CaptureScope::Region, 68.0f32),
            ("Monitor", CaptureScope::Screen, 68.0),
            ("Window", CaptureScope::Window, 68.0),
        ] {
            push_btn(
                &mut canvas,
                text,
                &mut self.hits,
                x,
                bw,
                None,
                lbl,
                self.scope == sc_val,
                false,
                CaptureHitAction::SetScope(sc_val),
            );
            x += bw + 4.0;
        }

        // Sep
        canvas.fill_rect(x + 3.0, btn_y + 4.0, 1.0, btn_h - 8.0, theme.sep);
        x += 10.0;

        // Kind (Photo / Video)
        push_btn(
            &mut canvas,
            text,
            &mut self.hits,
            x,
            68.0,
            Some(UiIcon::Camera),
            "Photo",
            self.kind == CaptureKind::Photo,
            false,
            CaptureHitAction::SetKind(CaptureKind::Photo),
        );
        x += 72.0;
        push_btn(
            &mut canvas,
            text,
            &mut self.hits,
            x,
            68.0,
            Some(UiIcon::Video),
            "Video",
            self.kind == CaptureKind::Video,
            false,
            CaptureHitAction::SetKind(CaptureKind::Video),
        );
        x += 72.0;

        if show_audio {
            push_btn(
                &mut canvas,
                text,
                &mut self.hits,
                x,
                74.0,
                Some(if self.record_audio { UiIcon::Volume } else { UiIcon::VolumeMute }),
                "Audio",
                self.record_audio,
                false,
                CaptureHitAction::ToggleAudio,
            );
            x += 78.0;
        }

        canvas.fill_rect(x + 3.0, btn_y + 4.0, 1.0, btn_h - 8.0, theme.sep);
        x += 10.0;

        // Primary capture button
        let cap_lbl = if self.kind == CaptureKind::Photo { "Capture" } else { "Record" };
        let cap_w = if self.kind == CaptureKind::Photo { 88.0 } else { 82.0 };
        push_btn(
            &mut canvas,
            text,
            &mut self.hits,
            x,
            cap_w,
            None,
            cap_lbl,
            true,
            true,
            CaptureHitAction::StartCapture,
        );
        x += cap_w + 6.0;

        push_btn(
            &mut canvas,
            text,
            &mut self.hits,
            x,
            30.0,
            Some(UiIcon::Close),
            "",
            false,
            false,
            CaptureHitAction::Cancel,
        );

        Some(canvas)
    }

    pub fn handle_motion(&mut self, x: f32, y: f32) -> bool {
        let mut changed = false;
        let nh = self
            .hits
            .iter()
            .position(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h);
        if self.hover_hit != nh {
            self.hover_hit = nh;
            changed = true;
        }

        if self.dragging {
            self.drag_cur = (x, y);
            return true;
        }

        if self.scope == CaptureScope::Window && !self.in_toolbar(x, y) {
            let hc = self.clients_on_mon.iter().position(|c| {
                let (cx, cy, cw, ch) = self.local_client_rect(c);
                x >= cx && x <= cx + cw && y >= cy && y <= cy + ch
            });
            if self.hover_client != hc {
                self.hover_client = hc;
                changed = true;
            }
        }
        changed
    }

    pub fn handle_press(&mut self, x: f32, y: f32, right_click: bool) -> CaptureEvent {
        if right_click {
            return CaptureEvent::Cancel;
        }
        if let Some(hit) = self
            .hits
            .iter()
            .find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h)
            .cloned()
        {
            return match hit.action {
                CaptureHitAction::SetScope(s) => {
                    self.scope = s;
                    CaptureEvent::Redraw
                }
                CaptureHitAction::SetKind(k) => {
                    self.kind = k;
                    CaptureEvent::Redraw
                }
                CaptureHitAction::ToggleAudio => {
                    self.record_audio = !self.record_audio;
                    CaptureEvent::Redraw
                }
                CaptureHitAction::Cancel => CaptureEvent::Cancel,
                CaptureHitAction::StartCapture => self.build_execute_event(),
            };
        }

        match self.scope {
            CaptureScope::Region => {
                self.dragging = true;
                self.drag_start = (x, y);
                self.drag_cur = (x, y);
                self.selected_rect = None;
                CaptureEvent::Redraw
            }
            CaptureScope::Window => {
                if let Some(idx) = self.hover_client {
                    if let Some(c) = self.clients_on_mon.get(idx) {
                        self.selected_rect = Some(self.local_client_rect(c));
                        return self.build_execute_event();
                    }
                }
                CaptureEvent::None
            }
            CaptureScope::Screen => self.build_execute_event(),
        }
    }

    pub fn handle_release(&mut self, x: f32, y: f32) -> CaptureEvent {
        if !self.dragging {
            return CaptureEvent::None;
        }
        self.dragging = false;
        self.drag_cur = (x, y);
        let x0 = self.drag_start.0.min(self.drag_cur.0);
        let y0 = self.drag_start.1.min(self.drag_cur.1);
        let rw = (self.drag_cur.0 - self.drag_start.0).abs();
        let rh = (self.drag_cur.1 - self.drag_start.1).abs();
        if rw >= 8.0 && rh >= 8.0 {
            self.selected_rect = Some((x0, y0, rw, rh));
        }
        CaptureEvent::Redraw
    }

    pub fn build_execute_event(&self) -> CaptureEvent {
        let rect = match self.scope {
            CaptureScope::Screen => None,
            CaptureScope::Region | CaptureScope::Window => {
                let Some((lx, ly, lw, lh)) = self.selected_rect else {
                    if self.scope == CaptureScope::Region {
                        return CaptureEvent::Redraw;
                    }
                    return CaptureEvent::None;
                };
                Some((
                    lx.round() as i32,
                    ly.round() as i32,
                    lw.round().max(8.0) as i32,
                    lh.round().max(8.0) as i32,
                ))
            }
        };
        CaptureEvent::Execute {
            monitor: self.monitor.clone(),
            mon_x: self.mon_x,
            mon_y: self.mon_y,
            scope: self.scope,
            kind: self.kind,
            rect,
            with_audio: self.record_audio,
        }
    }
}

pub fn run_photo_capture(
    monitor: String,
    mon_x: i32,
    mon_y: i32,
    scope: CaptureScope,
    rect: Option<(i32, i32, i32, i32)>,
) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(90));
        let home = home_dir();
        let pic_root = if home.join("Pictures").is_dir() || !home.join("Bilder").is_dir() {
            home.join("Pictures")
        } else {
            home.join("Bilder")
        };
        let dir = pic_root.join("Screenshots");
        let _ = fs::create_dir_all(&dir);
        let ts = Local::now().format("%Y-%m-%d_%H-%M-%S");
        let fname = format!("Screenshot_{ts}.png");
        let out_path = dir.join(&fname);
        let out_str = out_path.to_string_lossy().to_string();

        let mut args: Vec<String> = Vec::new();
        if scope == CaptureScope::Screen {
            args.push("-o".into());
            args.push(monitor);
        } else if let Some((lx, ly, lw, lh)) = rect {
            args.push("-g".into());
            args.push(format!("{},{} {}x{}", mon_x + lx, mon_y + ly, lw, lh));
        } else {
            args.push("-o".into());
            args.push(monitor);
        }
        args.push(out_str.clone());

        let str_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let ok = Command::new("grim")
            .args(&str_refs)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if ok {
            if let Ok(bytes) = fs::read(&out_path) {
                if let Ok(mut ch) = Command::new("wl-copy")
                    .args(["--type", "image/png"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    if let Some(mut stdin) = ch.stdin.take() {
                        let _ = stdin.write_all(&bytes);
                    }
                    let _ = ch.wait();
                }
            }
            spawn_detached(
                "notify-send",
                &[
                    "-a",
                    "Screenshot",
                    "Screenshot saved",
                    &format!("{fname} (copied to clipboard)"),
                ],
            );
        } else {
            spawn_detached(
                "notify-send",
                &["-a", "Screenshot", "Screenshot failed", "grim failed to capture."],
            );
        }
    });
}

pub fn start_video_recording(
    monitor: &str,
    mon_x: i32,
    mon_y: i32,
    scope: CaptureScope,
    rect: Option<(i32, i32, i32, i32)>,
    with_audio: bool,
) -> Result<(Child, String), String> {
    if run_capture("which", &["wf-recorder"]).is_none() {
        spawn_detached(
            "notify-send",
            &[
                "-a",
                "Screen Recording",
                "wf-recorder not installed",
                "Please install wf-recorder for video recordings",
            ],
        );
        return Err("wf-recorder missing".into());
    }
    let dir = home_dir().join("Videos/Recordings");
    let _ = fs::create_dir_all(&dir);
    let ts = Local::now().format("%Y-%m-%d_%H-%M-%S");
    let out_path = dir.join(format!("Recording_{ts}.mp4"));
    let out_str = out_path.to_string_lossy().to_string();

    let mut args: Vec<String> = vec![
        "-c".into(),
        "h264_vaapi".into(),
        "-d".into(),
        "/dev/dri/renderD128".into(),
    ];
    if scope == CaptureScope::Screen {
        args.push("-o".into());
        args.push(monitor.to_string());
    } else if let Some((lx, ly, lw, lh)) = rect {
        args.push("-g".into());
        args.push(format!("{},{} {}x{}", mon_x + lx, mon_y + ly, lw, lh));
    } else {
        args.push("-o".into());
        args.push(monitor.to_string());
    }
    if with_audio {
        args.push("--audio".into());
    }
    args.push("-f".into());
    args.push(out_str.clone());

    thread::sleep(Duration::from_millis(90));
    let child = Command::new("wf-recorder")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok((child, out_str))
}

pub fn stop_video_recording(mut child: Child, out_path: String) {
    let pid = child.id();
    thread::spawn(move || {
        let _ = Command::new("kill")
            .args(["-INT", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.wait();
        let fname = PathBuf::from(&out_path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(out_path);
        spawn_detached(
            "notify-send",
            &["-a", "Capture", "Recording saved", &fname],
        );
    });
}
