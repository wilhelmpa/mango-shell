use crate::icons::{draw_icon, IconResolver, UiIcon};
use crate::menu::BgMessage;
use crate::render::{Canvas, TextEngine};
use crate::system::{home_dir, load_or_build_thumb_rgba, spawn_detached, BarEdge, ThumbRgba};
use crate::theme::{Rgba, Theme};
use calloop::channel::Sender as CalloopSender;
use std::collections::{HashMap, HashSet};
use std::ffi::{CString, OsString};
use std::fs;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const TARGET_CELL_W: f32 = 94.0;
const TARGET_CELL_H: f32 = 102.0;
const GRID_MARGIN: f32 = 12.0;
const ICON_SZ: f32 = 44.0;
const LABEL_FONT_SZ: f32 = 13.0;
const LABEL_LINE_H: f32 = 16.0;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_add_watch(fd: i32, pathname: *const i8, mask: u32) -> i32;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
}

pub fn desktop_dir() -> PathBuf {
    let user = home_dir();
    let de = user.join("Schreibtisch");
    if de.is_dir() {
        de
    } else {
        user.join("Desktop")
    }
}

pub fn trash_files_dir() -> PathBuf {
    home_dir().join(".local/share/Trash/files")
}

pub fn trash_is_non_empty() -> bool {
    let Ok(mut rd) = fs::read_dir(trash_files_dir()) else {
        return false;
    };
    rd.next().is_some()
}

pub fn empty_trash() {
    spawn_detached("gio", &["trash", "--empty"]);
}

pub fn start_desktop_watcher(bg_tx: CalloopSender<BgMessage>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        let dir = desktop_dir();
        let Ok(c_path) = CString::new(dir.to_string_lossy().as_bytes()) else {
            return;
        };
        let trash_dir = trash_files_dir();
        let _ = fs::create_dir_all(&trash_dir);
        let c_trash = CString::new(trash_dir.to_string_lossy().as_bytes()).ok();

        const IN_NONBLOCK: i32 = 0x800;
        const IN_CLOEXEC: i32 = 0x8_0000;
        const MASK: u32 = 0x0000_03CC; // ATTRIB | CLOSE_WRITE | MOVED_FROM | MOVED_TO | CREATE | DELETE
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
        if fd < 0 {
            return;
        }
        let mut inotify_file = unsafe { fs::File::from_raw_fd(fd) };
        let wd = unsafe { inotify_add_watch(fd, c_path.as_ptr(), MASK) };
        if wd < 0 {
            return;
        }
        if let Some(ref ct) = c_trash {
            let _ = unsafe { inotify_add_watch(fd, ct.as_ptr(), MASK) };
        }
        let mut buf = [0u8; 4096];
        while !stop.load(Ordering::Relaxed) {
            let mut pfd = PollFd {
                fd,
                events: 0x0001,
                revents: 0,
            };
            let rc = unsafe { poll(&mut pfd, 1, 2000) };
            if rc > 0 && (pfd.revents & 0x0001) != 0 {
                while matches!(inotify_file.read(&mut buf), Ok(n) if n > 0) {}
                thread::sleep(Duration::from_millis(80));
                while matches!(inotify_file.read(&mut buf), Ok(n) if n > 0) {}
                let _ = bg_tx.send(BgMessage::DesktopChanged);
            }
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopEntryKind {
    File,
    Home,
    Trash,
}

#[derive(Clone, Debug)]
pub struct DesktopEntry {
    pub file_name: String,
    pub path: PathBuf,
    pub label: String,
    pub icon_name: String,
    pub is_dir: bool,
    pub is_desktop: bool,
    pub is_image: bool,
    pub kind: DesktopEntryKind,
    pub col: usize,
    pub row: usize,
}

#[derive(Clone, Debug)]
pub enum DesktopClickOutcome {
    None,
    Redraw,
    OpenContext(Option<PathBuf>),
    OpenEntry(PathBuf),
}

pub struct DesktopState {
    pub width: u32,
    pub height: u32,
    pub entries: Vec<DesktopEntry>,
    pub selected: HashSet<String>,
    pub hover_idx: Option<usize>,
    pub positions: HashMap<String, (usize, usize)>,
    pub thumbs: HashMap<String, ThumbRgba>,

    pub drag_item: Option<(usize, (f32, f32), (f32, f32), bool)>,
    pub drag_target_cell: Option<(usize, usize)>,
    pub marquee: Option<((f32, f32), (f32, f32))>,
    pub last_click: Option<(String, Instant)>,
    pub ctrl_held: bool,
    pub cut_paths: HashSet<PathBuf>,
    pub bar_edge: BarEdge,
    pub bar_thickness: u32,
}

impl DesktopState {
    pub fn new() -> Self {
        let positions = load_positions();
        let mut s = Self {
            width: 1920,
            height: 1280,
            entries: Vec::new(),
            selected: HashSet::new(),
            hover_idx: None,
            positions,
            thumbs: HashMap::new(),
            drag_item: None,
            drag_target_cell: None,
            marquee: None,
            last_click: None,
            ctrl_held: false,
            cut_paths: HashSet::new(),
            bar_edge: BarEdge::Bottom,
            bar_thickness: crate::bar::BAR_HEIGHT,
        };
        s.reload_entries();
        s
    }

    pub fn set_bar_layout(&mut self, edge: BarEdge, thickness: u32) {
        self.bar_edge = edge;
        self.bar_thickness = thickness;
        self.reload_entries();
    }

    fn grid_origins(&self) -> (f32, f32, f32, f32) {
        let bt = self.bar_thickness as f32;
        let left_res = if self.bar_edge == BarEdge::Left { bt } else { 0.0 };
        let right_res = if self.bar_edge == BarEdge::Right { bt } else { 0.0 };
        let top_res = if self.bar_edge == BarEdge::Top { bt } else { 0.0 };
        let bot_res = if self.bar_edge == BarEdge::Bottom { bt } else { 0.0 };
        let origin_x = left_res + GRID_MARGIN;
        let origin_y = top_res + GRID_MARGIN;
        let avail_w = ((self.width as f32) - left_res - right_res - 2.0 * GRID_MARGIN).max(TARGET_CELL_W);
        let avail_h = ((self.height as f32) - top_res - bot_res - 2.0 * GRID_MARGIN).max(TARGET_CELL_H);
        (origin_x, origin_y, avail_w, avail_h)
    }

    fn grid_metrics(&self) -> (usize, usize, f32, f32) {
        let (_, _, avail_w, avail_h) = self.grid_origins();
        let cols = (avail_w / TARGET_CELL_W).round().max(1.0) as usize;
        let rows = (avail_h / TARGET_CELL_H).round().max(1.0) as usize;
        (cols, rows, avail_w / (cols as f32), avail_h / (rows as f32))
    }

    pub fn cell_size(&self) -> (f32, f32) {
        let (_, _, cw, ch) = self.grid_metrics();
        (cw, ch)
    }

    fn rows_per_col(&self) -> usize {
        self.grid_metrics().1
    }

    fn cols_max(&self) -> usize {
        self.grid_metrics().0
    }

    fn cell_rect(&self, col: usize, row: usize) -> (f32, f32, f32, f32) {
        let (ox, oy, _, _) = self.grid_origins();
        let (_, _, cw, ch) = self.grid_metrics();
        (
            ox + (col as f32) * cw,
            oy + (row as f32) * ch,
            cw,
            ch,
        )
    }

    fn point_to_cell(&self, x: f32, y: f32) -> (usize, usize) {
        let (ox, oy, _, _) = self.grid_origins();
        let (cols, rows, cw, ch) = self.grid_metrics();
        let col = (((x - ox) / cw).floor().max(0.0) as usize)
            .min(cols.saturating_sub(1));
        let row = (((y - oy) / ch).floor().max(0.0) as usize)
            .min(rows.saturating_sub(1));
        (col, row)
    }

    pub fn reload_entries(&mut self) {
        let mut raw_items: Vec<DesktopEntry> = vec![
            DesktopEntry {
                file_name: "__home__".to_string(),
                path: home_dir(),
                label: "Persönlicher Ordner".to_string(),
                icon_name: "user-home".to_string(),
                is_dir: true,
                is_desktop: false,
                is_image: false,
                kind: DesktopEntryKind::Home,
                col: 0,
                row: 0,
            },
            DesktopEntry {
                file_name: "__trash__".to_string(),
                path: PathBuf::from("trash:///"),
                label: "Papierkorb".to_string(),
                icon_name: if trash_is_non_empty() {
                    "user-trash-full".to_string()
                } else {
                    "user-trash".to_string()
                },
                is_dir: true,
                is_desktop: false,
                is_image: false,
                kind: DesktopEntryKind::Trash,
                col: 0,
                row: 0,
            },
        ];

        let dir = desktop_dir();
        if let Ok(rd) = fs::read_dir(&dir) {
            for ent in rd.flatten() {
                let p = ent.path();
                let Some(fname) = p.file_name().map(|s| s.to_string_lossy().to_string()) else {
                    continue;
                };
                if fname.starts_with('.') {
                    continue;
                }
                let is_dir = p.is_dir();
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_lowercase())
                    .unwrap_or_default();
                let is_desktop = !is_dir && ext == "desktop";
                let is_image = !is_dir && matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp");

                let (label, icon_name) = if is_desktop {
                    parse_desktop_label_icon(&p).unwrap_or_else(|| {
                        (
                            fname.trim_end_matches(".desktop").to_string(),
                            "application-x-executable".to_string(),
                        )
                    })
                } else if is_dir {
                    (fname.clone(), "folder".to_string())
                } else {
                    (fname.clone(), mime_icon_for_ext(&ext).to_string())
                };

                raw_items.push(DesktopEntry {
                    file_name: fname,
                    path: p,
                    label,
                    icon_name,
                    is_dir,
                    is_desktop,
                    is_image,
                    kind: DesktopEntryKind::File,
                    col: 0,
                    row: 0,
                });
            }
        }

        raw_items.sort_by_key(entry_sort_key);

        let max_cols = self.cols_max();
        let max_rows = self.rows_per_col();
        let mut occupied: HashSet<(usize, usize)> = HashSet::new();
        let mut unplaced = Vec::new();

        for (idx, it) in raw_items.iter_mut().enumerate() {
            if let Some(&(c, r)) = self.positions.get(&it.file_name) {
                let cc = c.min(max_cols.saturating_sub(1));
                let rr = r.min(max_rows.saturating_sub(1));
                if occupied.insert((cc, rr)) {
                    it.col = cc;
                    it.row = rr;
                    continue;
                }
            }
            unplaced.push(idx);
        }

        let mut next_c = 0usize;
        let mut next_r = 0usize;
        let mut pos_changed = false;
        for idx in unplaced {
            while occupied.contains(&(next_c, next_r)) {
                next_r += 1;
                if next_r >= max_rows {
                    next_r = 0;
                    next_c += 1;
                }
            }
            occupied.insert((next_c, next_r));
            raw_items[idx].col = next_c;
            raw_items[idx].row = next_r;
            self.positions
                .insert(raw_items[idx].file_name.clone(), (next_c, next_r));
            pos_changed = true;
        }

        let live_names: HashSet<String> = raw_items.iter().map(|e| e.file_name.clone()).collect();
        self.selected.retain(|n| live_names.contains(n));
        self.thumbs.retain(|p, _| {
            raw_items
                .iter()
                .any(|e| e.is_image && e.path.to_string_lossy() == p.as_str())
        });
        for it in &raw_items {
            if it.is_image {
                let pstr = it.path.to_string_lossy().to_string();
                if !self.thumbs.contains_key(&pstr) {
                    if let Some(th) = load_or_build_thumb_rgba(&pstr, 88, 88) {
                        self.thumbs.insert(pstr, th);
                    }
                }
            }
        }

        if pos_changed {
            save_positions(&self.positions);
        }
        self.entries = raw_items;
    }

    pub fn sort_by_name(&mut self) {
        self.entries.sort_by_key(entry_sort_key);
        let max_rows = self.rows_per_col();
        self.positions.clear();
        let mut c = 0usize;
        let mut r = 0usize;
        for e in &mut self.entries {
            e.col = c;
            e.row = r;
            self.positions.insert(e.file_name.clone(), (c, r));
            r += 1;
            if r >= max_rows {
                r = 0;
                c += 1;
            }
        }
        save_positions(&self.positions);
    }

    pub fn open_selected_or_path(&self, path_opt: Option<&Path>) {
        if let Some(p) = path_opt {
            if p == Path::new("trash:///") {
                spawn_detached("gio", &["open", "trash:///"]);
                return;
            }
            if let Some(e) = self.entries.iter().find(|x| x.path == p) {
                open_desktop_entry(e);
                return;
            }
            spawn_detached("xdg-open", &[&p.to_string_lossy()]);
            return;
        }
        for e in &self.entries {
            if self.selected.contains(&e.file_name) {
                open_desktop_entry(e);
            }
        }
    }

    pub fn trash_selected(&mut self, fallback: Option<&Path>) {
        let mut targets: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.kind == DesktopEntryKind::File && self.selected.contains(&e.file_name))
            .map(|e| e.path.clone())
            .collect();
        if targets.is_empty() {
            if let Some(p) = fallback {
                let home = home_dir();
                if p != home.as_path() && p != Path::new("trash:///") {
                    targets.push(p.to_path_buf());
                }
            }
        }
        for p in targets {
            spawn_detached("gio", &["trash", &p.to_string_lossy()]);
        }
    }

    pub fn select_all(&mut self) -> bool {
        let before = self.selected.len();
        self.selected.clear();
        for e in &self.entries {
            if e.kind == DesktopEntryKind::File {
                self.selected.insert(e.file_name.clone());
            }
        }
        before != self.selected.len() || !self.selected.is_empty()
    }

    pub fn copy_selected(&mut self, fallback: Option<&Path>, cut: bool) -> bool {
        let mut paths: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.kind == DesktopEntryKind::File && self.selected.contains(&e.file_name))
            .map(|e| e.path.clone())
            .collect();
        if paths.is_empty() {
            if let Some(p) = fallback {
                let home = home_dir();
                if p != home.as_path() && p != Path::new("trash:///") {
                    paths.push(p.to_path_buf());
                }
            }
        }
        if paths.is_empty() {
            return false;
        }
        write_file_clipboard(cut, &paths);
        self.cut_paths.clear();
        if cut {
            for p in paths {
                self.cut_paths.insert(p);
            }
        }
        true
    }

    pub fn paste_into(&mut self, target_dir_opt: Option<&Path>) -> bool {
        let Some((cut, paths)) = read_file_clipboard() else {
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        let dest_dir = target_dir_opt
            .filter(|p| p.is_dir())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(desktop_dir);
        self.cut_paths.clear();

        thread::spawn(move || {
            for src in paths {
                if !src.exists() {
                    continue;
                }
                if cut {
                    if src == dest_dir || src.parent() == Some(dest_dir.as_path()) {
                        continue;
                    }
                    let _ = Command::new("gio")
                        .args(["move", &src.to_string_lossy(), &dest_dir.to_string_lossy()])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                } else {
                    let dst = unique_copy_target(&dest_dir, &src);
                    let _ = Command::new("gio")
                        .args(["copy", &src.to_string_lossy(), &dst.to_string_lossy()])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
            if cut {
                let _ = Command::new("wl-copy")
                    .arg("--clear")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
        true
    }

    pub fn create_new_folder(&self) {
        let base = desktop_dir();
        let mut cand = base.join("Neuer Ordner");
        let mut n = 2;
        while cand.exists() {
            cand = base.join(format!("Neuer Ordner {n}"));
            n += 1;
        }
        let _ = fs::create_dir_all(cand);
    }

    fn hit_test_entry(&self, x: f32, y: f32) -> Option<usize> {
        self.entries.iter().position(|e| {
            let (cx, cy, cw, ch) = self.cell_rect(e.col, e.row);
            x >= cx + 4.0 && x <= cx + cw - 4.0 && y >= cy + 4.0 && y <= cy + ch - 4.0
        })
    }

    pub fn handle_motion(&mut self, x: f32, y: f32) -> bool {
        if let Some((idx, start, _, mut moved)) = self.drag_item {
            let was_moved = moved;
            if !moved && (x - start.0).hypot(y - start.1) > 6.0 {
                moved = true;
            }
            self.drag_item = Some((idx, start, (x, y), moved));
            if moved {
                let cell = self.point_to_cell(x, y);
                if !was_moved || self.drag_target_cell != Some(cell) {
                    self.drag_target_cell = Some(cell);
                    return true;
                }
            }
            return false;
        }
        if let Some((start, _)) = self.marquee {
            self.marquee = Some((start, (x, y)));
            let x0 = start.0.min(x);
            let y0 = start.1.min(y);
            let x1 = start.0.max(x);
            let y1 = start.1.max(y);
            self.selected.clear();
            for e in &self.entries {
                let (cx, cy, cw, ch) = self.cell_rect(e.col, e.row);
                if cx + 6.0 < x1 && cx + cw - 6.0 > x0 && cy + 6.0 < y1 && cy + ch - 6.0 > y0 {
                    self.selected.insert(e.file_name.clone());
                }
            }
            return true;
        }
        let nh = self.hit_test_entry(x, y);
        if self.hover_idx != nh {
            self.hover_idx = nh;
            return true;
        }
        false
    }

    pub fn handle_press(&mut self, x: f32, y: f32, right_click: bool) -> DesktopClickOutcome {
        if let Some(idx) = self.hit_test_entry(x, y) {
            let fname = self.entries[idx].file_name.clone();
            let path = self.entries[idx].path.clone();
            if right_click {
                if !self.selected.contains(&fname) {
                    self.selected.clear();
                    self.selected.insert(fname);
                }
                return DesktopClickOutcome::OpenContext(Some(path));
            }
            // Check double click (< 400ms on same icon)
            if let Some((ref prev_name, ts)) = self.last_click {
                if prev_name == &fname && ts.elapsed() < Duration::from_millis(400) {
                    self.last_click = None;
                    return DesktopClickOutcome::OpenEntry(path);
                }
            }
            self.last_click = Some((fname.clone(), Instant::now()));
            if self.ctrl_held {
                if self.selected.contains(&fname) {
                    self.selected.remove(&fname);
                } else {
                    self.selected.insert(fname);
                }
            } else {
                self.selected.clear();
                self.selected.insert(fname);
            }
            self.drag_item = Some((idx, (x, y), (x, y), false));
            return DesktopClickOutcome::Redraw;
        }

        if right_click {
            self.selected.clear();
            return DesktopClickOutcome::OpenContext(None);
        }

        self.last_click = None;
        if !self.ctrl_held {
            self.selected.clear();
        }
        self.marquee = Some(((x, y), (x, y)));
        DesktopClickOutcome::Redraw
    }

    pub fn active_drag_info(&self) -> Option<(usize, f32, f32)> {
        match self.drag_item {
            Some((idx, _, (mx, my), true)) => Some((idx, mx, my)),
            _ => None,
        }
    }

    pub fn cancel_drag(&mut self) -> bool {
        let mut changed = false;
        if self.drag_item.take().is_some() {
            changed = true;
        }
        if self.drag_target_cell.take().is_some() {
            changed = true;
        }
        if self.marquee.take().is_some() {
            changed = true;
        }
        changed
    }

    pub fn handle_release(&mut self, x: f32, y: f32) -> bool {
        let mut changed = false;
        self.drag_target_cell = None;
        if let Some((idx, _, _, moved)) = self.drag_item.take() {
            if moved && idx < self.entries.len() {
                let (tcol, trow) = self.point_to_cell(x, y);
                let old_col = self.entries[idx].col;
                let old_row = self.entries[idx].row;
                if tcol != old_col || trow != old_row {
                    let other_opt = self
                        .entries
                        .iter()
                        .position(|e| e.col == tcol && e.row == trow);
                    if self.entries[idx].kind == DesktopEntryKind::File {
                        if let Some(other) = other_opt {
                            if self.entries[other].kind == DesktopEntryKind::Trash {
                                let pstr = self.entries[idx].path.to_string_lossy().to_string();
                                spawn_detached("gio", &["trash", &pstr]);
                                self.positions.remove(&self.entries[idx].file_name);
                                save_positions(&self.positions);
                                return true;
                            }
                            if self.entries[other].kind == DesktopEntryKind::Home
                                || (self.entries[other].kind == DesktopEntryKind::File
                                    && self.entries[other].is_dir)
                            {
                                let src = self.entries[idx].path.to_string_lossy().to_string();
                                let dst = self.entries[other].path.to_string_lossy().to_string();
                                spawn_detached("gio", &["move", &src, &dst]);
                                self.positions.remove(&self.entries[idx].file_name);
                                save_positions(&self.positions);
                                return true;
                            }
                        }
                    }
                    if let Some(other) = other_opt {
                        self.entries[other].col = old_col;
                        self.entries[other].row = old_row;
                        self.positions
                            .insert(self.entries[other].file_name.clone(), (old_col, old_row));
                    }
                    self.entries[idx].col = tcol;
                    self.entries[idx].row = trow;
                    self.positions
                        .insert(self.entries[idx].file_name.clone(), (tcol, trow));
                    save_positions(&self.positions);
                }
                changed = true;
            }
        }
        if self.marquee.take().is_some() {
            changed = true;
        }
        changed
    }

    pub fn render_drag_ghost(
        &self,
        idx: usize,
        scale: i32,
        theme: &Theme,
        text: &mut TextEngine,
        icon_resolver: &mut IconResolver,
    ) -> Option<Canvas> {
        let e = self.entries.get(idx)?;
        let (cw, ch) = self.cell_size();
        let mut canvas = Canvas::new(cw.ceil() as u32, ch.ceil() as u32, scale)?;
        let card_bg = Rgba::new(theme.elevated.r, theme.elevated.g, theme.elevated.b, 170);
        let card_bd = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 220);
        canvas.fill_rounded_rect(3.0, 3.0, cw - 6.0, ch - 6.0, 10.0, card_bg);
        canvas.stroke_rounded_rect(3.0, 3.0, cw - 6.0, ch - 6.0, 10.0, 1.5, card_bd);

        let icon_target_px = (ICON_SZ as u32 * scale.max(1) as u32).max(32);
        let ix = (cw - ICON_SZ) * 0.5;
        let iy = 9.0;
        let pstr = e.path.to_string_lossy().to_string();
        if e.is_image {
            if let Some(th) = self.thumbs.get(&pstr) {
                canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, th.width, th.height, &th.data, false, 0.88);
            } else if let Some(cached) = icon_resolver.get_icon(&e.icon_name, icon_target_px) {
                canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, cached.width, cached.height, &cached.premul_rgba, true, 0.88);
            }
        } else if let Some(cached) = icon_resolver.get_icon(&e.icon_name, icon_target_px) {
            canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, cached.width, cached.height, &cached.premul_rgba, true, 0.88);
        } else {
            let fb = if e.is_dir { UiIcon::Folder } else { UiIcon::File };
            draw_icon(&mut canvas, fb, cw * 0.5, iy + ICON_SZ * 0.5, 30.0, theme.fg_main);
        }

        let lines = wrap_two_lines(text, &e.label, LABEL_FONT_SZ, cw - 8.0);
        let shadow = Rgba::new(0, 0, 0, 195);
        for (li, ltxt) in lines.iter().enumerate() {
            let ly = iy + ICON_SZ + 14.5 + (li as f32) * LABEL_LINE_H;
            canvas.draw_text_center(text, ltxt, cw * 0.5 + 0.8, ly + 0.8, LABEL_FONT_SZ, shadow, None);
            canvas.draw_text_center(text, ltxt, cw * 0.5, ly, LABEL_FONT_SZ, theme.fg_main, None);
        }
        Some(canvas)
    }

    pub fn render_into(
        &mut self,
        canvas: &mut Canvas,
        theme: &Theme,
        text: &mut TextEngine,
        icon_resolver: &mut IconResolver,
    ) {
        canvas.pixmap.data_mut().fill(0);
        let scale = canvas.scale;
        let icon_target_px = (ICON_SZ as u32 * scale.max(1) as u32).max(32);
        let lifted_idx = match self.drag_item {
            Some((d_idx, _, _, true)) => Some(d_idx),
            _ => None,
        };

        for (i, e) in self.entries.iter().enumerate() {
            let (cx, cy, cw, ch) = self.cell_rect(e.col, e.row);
            let is_sel = self.selected.contains(&e.file_name);
            let is_hov = self.hover_idx == Some(i) && lifted_idx.is_none();

            if is_sel {
                let sel_bg = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 72);
                let sel_bd = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 200);
                canvas.fill_rounded_rect(cx + 3.0, cy + 3.0, cw - 6.0, ch - 6.0, 10.0, sel_bg);
                canvas.stroke_rounded_rect(cx + 3.0, cy + 3.0, cw - 6.0, ch - 6.0, 10.0, 1.2, sel_bd);
            } else if is_hov {
                let hov_bg = Rgba::new(theme.elevated.r, theme.elevated.g, theme.elevated.b, 145);
                canvas.fill_rounded_rect(cx + 3.0, cy + 3.0, cw - 6.0, ch - 6.0, 10.0, hov_bg);
            }

            let ix = cx + (cw - ICON_SZ) * 0.5;
            let iy = cy + 9.0;
            let is_cut = self.cut_paths.contains(&e.path);
            let icon_alpha = if lifted_idx == Some(i) {
                0.35
            } else if is_cut {
                0.52
            } else {
                1.0
            };
            let pstr = e.path.to_string_lossy().to_string();
            if e.is_image {
                if let Some(th) = self.thumbs.get(&pstr) {
                    if icon_alpha < 0.99 {
                        canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, th.width, th.height, &th.data, false, icon_alpha);
                    } else {
                        canvas.blit_rgba_rounded(ix, iy, ICON_SZ, ICON_SZ, 7.0, th.width, th.height, &th.data);
                    }
                } else if let Some(cached) = icon_resolver.get_icon(&e.icon_name, icon_target_px) {
                    canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, cached.width, cached.height, &cached.premul_rgba, true, icon_alpha);
                }
            } else if let Some(cached) = icon_resolver.get_icon(&e.icon_name, icon_target_px) {
                canvas.blit_rgba_alpha(ix, iy, ICON_SZ, ICON_SZ, cached.width, cached.height, &cached.premul_rgba, true, icon_alpha);
            } else {
                let fb = if e.is_dir { UiIcon::Folder } else { UiIcon::File };
                draw_icon(canvas, fb, cx + cw * 0.5, iy + ICON_SZ * 0.5, 30.0, theme.fg_main);
            }

            // 2-line wrapped centered label with dark shadow for contrast over any wallpaper
            let lines = wrap_two_lines(text, &e.label, LABEL_FONT_SZ, cw - 8.0);
            let shadow = Rgba::new(0, 0, 0, 195);
            for (li, ltxt) in lines.iter().enumerate() {
                let ly = iy + ICON_SZ + 14.5 + (li as f32) * LABEL_LINE_H;
                canvas.draw_text_center(text, ltxt, cx + cw * 0.5 + 0.8, ly + 0.8, LABEL_FONT_SZ, shadow, None);
                canvas.draw_text_center(text, ltxt, cx + cw * 0.5, ly, LABEL_FONT_SZ, theme.fg_main, None);
            }
        }

        // Target grid cell outline (ghost icon itself rides smoothly on mango-drag-ghost overlay)
        if let Some(d_idx) = lifted_idx {
            if let Some((tcol, trow)) = self.drag_target_cell {
                let (tx, ty, tw, th) = self.cell_rect(tcol, trow);
                let dragging_file = self
                    .entries
                    .get(d_idx)
                    .map_or(false, |e| e.kind == DesktopEntryKind::File);
                let drop_target = if dragging_file {
                    self.entries.iter().find(|e| e.col == tcol && e.row == trow)
                } else {
                    None
                };
                match drop_target.map(|e| (e.kind, e.is_dir)) {
                    Some((DesktopEntryKind::Trash, _)) => {
                        let fill = Rgba::new(theme.alert_bg.r, theme.alert_bg.g, theme.alert_bg.b, 140);
                        canvas.fill_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, fill);
                        canvas.stroke_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, 2.0, theme.alert_fg);
                    }
                    Some((DesktopEntryKind::Home, _)) | Some((DesktopEntryKind::File, true)) => {
                        let fill = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 95);
                        canvas.fill_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, fill);
                        canvas.stroke_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, 2.0, theme.active_bg);
                    }
                    _ => {
                        let ghost_bd = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 190);
                        let ghost_bg = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 36);
                        canvas.fill_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, ghost_bg);
                        canvas.stroke_rounded_rect(tx + 3.0, ty + 3.0, tw - 6.0, th - 6.0, 10.0, 1.5, ghost_bd);
                    }
                }
            }
        }

        // Rubberband marquee selection
        if let Some(((x0, y0), (x1, y1))) = self.marquee {
            let rx = x0.min(x1);
            let ry = y0.min(y1);
            let rw = (x1 - x0).abs();
            let rh = (y1 - y0).abs();
            if rw >= 3.0 && rh >= 3.0 {
                let mfill = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 48);
                let mbd = Rgba::new(theme.active_bg.r, theme.active_bg.g, theme.active_bg.b, 210);
                canvas.fill_rounded_rect(rx, ry, rw, rh, 4.0, mfill);
                canvas.stroke_rounded_rect(rx, ry, rw, rh, 4.0, 1.5, mbd);
            }
        }
    }
}

fn wrap_two_lines(text: &mut TextEngine, label: &str, font_px: f32, max_w: f32) -> Vec<String> {
    if text.measure_width(label, font_px) <= max_w {
        return vec![label.to_string()];
    }
    let chars: Vec<char> = label.chars().collect();
    let mut split = chars.len();
    for i in 1..chars.len() {
        let s: String = chars[..i].iter().collect();
        if text.measure_width(&s, font_px) > max_w {
            split = i.saturating_sub(1).max(1);
            break;
        }
    }
    // Prefer breaking at space/hyphen near split
    let search_start = split.saturating_sub(6);
    if let Some(pos) = chars[search_start..split]
        .iter()
        .rposition(|&c| c == ' ' || c == '-' || c == '_')
    {
        let idx = search_start + pos + 1;
        if idx > 1 && idx < chars.len() {
            split = idx;
        }
    }
    let l1: String = chars[..split].iter().collect::<String>().trim_end().to_string();
    let rest: String = chars[split..].iter().collect::<String>().trim_start().to_string();
    let l2 = text.ellipsize(&rest, font_px, max_w);
    vec![l1, l2]
}

fn parse_desktop_label_icon(path: &Path) -> Option<(String, String)> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = String::new();
    let mut icon = String::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            if in_entry {
                break;
            }
            in_entry = t == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            match k.trim() {
                "Name" if name.is_empty() => name = v.trim().to_string(),
                "Name[de]" => name = v.trim().to_string(),
                "Icon" => icon = v.trim().to_string(),
                _ => {}
            }
        }
    }
    if name.is_empty() {
        None
    } else {
        Some((
            name,
            if icon.is_empty() {
                "application-x-executable".to_string()
            } else {
                icon
            },
        ))
    }
}

fn mime_icon_for_ext(ext: &str) -> &'static str {
    match ext {
        "md" | "markdown" => "text-markdown",
        "html" | "htm" => "text-html",
        "pdf" => "application-pdf",
        "appimage" | "sh" => "application-x-executable",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "package-x-generic",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" => "audio-x-generic",
        "mp4" | "mkv" | "webm" | "mov" => "video-x-generic",
        "png" | "jpg" | "jpeg" | "webp" | "svg" => "image-x-generic",
        _ => "text-x-generic",
    }
}

fn entry_sort_key(e: &DesktopEntry) -> (u8, String) {
    let rank = match e.kind {
        DesktopEntryKind::Home => 0,
        DesktopEntryKind::Trash => 1,
        DesktopEntryKind::File => {
            if e.is_dir {
                2
            } else {
                3
            }
        }
    };
    (rank, e.label.to_lowercase())
}

fn open_desktop_entry(e: &DesktopEntry) {
    match e.kind {
        DesktopEntryKind::Home => {
            spawn_detached("xdg-open", &[&home_dir().to_string_lossy()]);
        }
        DesktopEntryKind::Trash => {
            spawn_detached("gio", &["open", "trash:///"]);
        }
        DesktopEntryKind::File => {
            let pstr = e.path.to_string_lossy().to_string();
            if e.is_desktop {
                spawn_detached("gio", &["launch", &pstr]);
            } else {
                spawn_detached("xdg-open", &[&pstr]);
            }
        }
    }
}

fn positions_path() -> PathBuf {
    home_dir().join(".config/mango/desktop-positions.json")
}

fn url_encode_path(p: &Path) -> String {
    let mut out = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/');
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn url_decode_file_uri(raw: &str) -> Option<PathBuf> {
    let t = raw.trim();
    let rest = if let Some(s) = t.strip_prefix("file://localhost") {
        s
    } else if let Some(s) = t.strip_prefix("file://") {
        s
    } else {
        return None;
    };
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(OsString::from_vec(out)))
}

fn write_file_clipboard(cut: bool, paths: &[PathBuf]) {
    let mut uris = Vec::with_capacity(paths.len());
    for p in paths {
        uris.push(url_encode_path(p));
    }
    let payload = format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n"));
    thread::spawn(move || {
        if let Ok(mut ch) = Command::new("wl-copy")
            .args(["--type", "x-special/gnome-copied-files"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = ch.stdin.take() {
                let _ = stdin.write_all(payload.as_bytes());
            }
            let _ = ch.wait();
        }
    });
}

pub fn has_clipboard_files() -> bool {
    let Ok(out) = Command::new("wl-paste")
        .arg("--list-types")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    txt.lines()
        .any(|l| matches!(l.trim(), "x-special/gnome-copied-files" | "text/uri-list"))
}

fn read_file_clipboard() -> Option<(bool, Vec<PathBuf>)> {
    if let Ok(out) = Command::new("wl-paste")
        .args(["--no-newline", "--type", "x-special/gnome-copied-files"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            let mut lines = txt.lines();
            let mode = lines.next().unwrap_or("").trim().to_lowercase();
            let cut = mode == "cut";
            let paths: Vec<PathBuf> = lines.filter_map(url_decode_file_uri).collect();
            if !paths.is_empty() {
                return Some((cut, paths));
            }
        }
    }
    if let Ok(out) = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/uri-list"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            let paths: Vec<PathBuf> = txt
                .lines()
                .filter(|l| !l.trim().starts_with('#'))
                .filter_map(url_decode_file_uri)
                .collect();
            if !paths.is_empty() {
                return Some((false, paths));
            }
        }
    }
    None
}

fn unique_copy_target(dest_dir: &Path, src: &Path) -> PathBuf {
    let fname = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Kopie".to_string());
    let cand = dest_dir.join(&fname);
    if !cand.exists() {
        return cand;
    }
    let (stem, ext) = if src.is_dir() {
        (fname.as_str(), String::new())
    } else if let Some(dot) = fname.rfind('.') {
        if dot > 0 {
            (&fname[..dot], fname[dot..].to_string())
        } else {
            (fname.as_str(), String::new())
        }
    } else {
        (fname.as_str(), String::new())
    };
    let first = dest_dir.join(format!("{stem} (Kopie){ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let c = dest_dir.join(format!("{stem} (Kopie {n}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    first
}

fn load_positions() -> HashMap<String, (usize, usize)> {
    let Ok(raw) = fs::read_to_string(positions_path()) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_positions(pos: &HashMap<String, (usize, usize)>) {
    let p = positions_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(pos) {
        let _ = fs::write(p, json);
    }
}
