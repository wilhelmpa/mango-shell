use chrono::{Datelike, Local};
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const FAN_SCRIPT: &str = "/home/wilhelmpa/.config/mango/scripts/fan-status.sh";
pub const POWER_PROFILE_SCRIPT: &str = "/home/wilhelmpa/.config/mango/scripts/power-profile.sh";
pub const BRIGHTNESS_SCRIPT: &str = "/home/wilhelmpa/.config/mango/scripts/brightness.sh";
pub const WALLPAPER_SCRIPT: &str = "/home/wilhelmpa/.config/mango/scripts/wallpaper.sh";
pub const K12_DEV: &str = "/sys/class/ec_gmktec_k12";
pub const K12_HELPER: &str = "/usr/local/libexec/k12-fan-control";

pub fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/home/wilhelmpa".to_string()))
}

pub fn spawn_detached(prog: &str, args: &[&str]) {
    let mut cmd = Command::new(prog);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            let _ = nix_setsid();
            Ok(())
        });
    }
    let _ = cmd.spawn();
}

unsafe fn nix_setsid() -> i32 {
    extern "C" {
        fn setsid() -> i32;
    }
    setsid()
}

pub fn run_capture(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn mmsg_dispatch(args: &[&str]) {
    let mut full = Vec::with_capacity(1 + args.len());
    full.push("dispatch");
    full.extend_from_slice(args);
    spawn_detached("mmsg", &full);
}

pub fn mmsg_dispatch_sync(args: &[&str]) {
    let mut full = Vec::with_capacity(1 + args.len());
    full.push("dispatch");
    full.extend_from_slice(args);
    let _ = Command::new("mmsg")
        .args(&full)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[derive(Clone, Debug, Deserialize)]
pub struct ClientInfo {
    pub id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub appid: String,
    #[serde(default)]
    pub monitor: String,
    #[serde(default)]
    pub tags: Vec<i32>,
    #[serde(default)]
    pub is_floating: bool,
    #[serde(default)]
    pub is_minimized: bool,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub is_urgent: bool,
    #[serde(default)]
    pub is_visible: bool,
    #[serde(default)]
    pub is_fullscreen: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub is_maximized: bool,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
}

#[derive(Deserialize)]
struct AllClientsResp {
    clients: Vec<ClientInfo>,
}

pub fn get_all_clients() -> Vec<ClientInfo> {
    let Some(raw) = run_capture("mmsg", &["get", "all-clients"]) else {
        return Vec::new();
    };
    serde_json::from_str::<AllClientsResp>(&raw)
        .map(|r| r.clients)
        .unwrap_or_default()
}

pub fn list_minimized_clients() -> Vec<ClientInfo> {
    get_all_clients()
        .into_iter()
        .filter(|c| c.is_minimized)
        .collect()
}

#[derive(Clone, Debug, Deserialize)]
pub struct TagState {
    pub index: i32,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub is_urgent: bool,
    #[serde(default)]
    pub client_count: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MonitorState {
    pub name: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub layout_symbol: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub hide_clients: i32,
    #[serde(default)]
    pub tags: Vec<TagState>,
}

#[derive(Deserialize)]
struct AllMonitorsResp {
    monitors: Vec<MonitorState>,
}

pub fn get_all_monitors() -> Vec<MonitorState> {
    let Some(raw) = run_capture("mmsg", &["get", "all-monitors"]) else {
        return Vec::new();
    };
    serde_json::from_str::<AllMonitorsResp>(&raw)
        .map(|r| r.monitors)
        .unwrap_or_default()
}

pub fn get_cursor_pos() -> Option<(f64, f64)> {
    let raw = run_capture("mmsg", &["get", "cursorpos"])?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let x = v.get("x")?.as_f64()?;
    let y = v.get("y")?.as_f64()?;
    Some((x, y))
}

#[derive(Clone, Debug)]
pub struct LayoutOption {
    pub symbol: String,
    pub name: String,
    pub label: String,
    pub active: bool,
}

#[derive(Deserialize)]
struct LayoutItem {
    #[serde(default)]
    name: String,
    #[serde(default)]
    symbol: String,
}

#[derive(Deserialize)]
struct LayoutsResp {
    #[serde(default)]
    layouts: Vec<LayoutItem>,
}

fn layout_label(name: &str) -> String {
    match name {
        "tile" => "Tile (Standard)",
        "scroller" => "Scroller",
        "monocle" => "Monocle (Vollbild)",
        "grid" => "Grid",
        "deck" => "Deck (Stapel)",
        "center_tile" => "Center Tile",
        "vertical_tile" => "Vertikal Tile",
        "vertical_scroller" => "Vertikal Scroller",
        "right_tile" => "Rechts Tile",
        "vertical_grid" => "Vertikal Grid",
        "vertical_deck" => "Vertikal Deck",
        "dwindle" => "Dwindle",
        "fair" => "Fair",
        "vertical_fair" => "Vertikal Fair",
        _ => {
            return name
                .replace('_', " ")
                .split_whitespace()
                .map(|w| {
                    let mut c = w.chars();
                    match c.next() {
                        Some(f) => format!("{}{}", f.to_uppercase(), c.as_str()),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    .to_string()
}

pub fn list_mango_layouts() -> Vec<LayoutOption> {
    let active_sym = get_all_monitors()
        .into_iter()
        .find(|m| m.active)
        .or_else(|| get_all_monitors().into_iter().next())
        .map(|m| m.layout_symbol);

    let Some(raw) = run_capture("mmsg", &["get", "layouts"]) else {
        return Vec::new();
    };
    let Ok(resp) = serde_json::from_str::<LayoutsResp>(&raw) else {
        return Vec::new();
    };

    resp.layouts
        .into_iter()
        .filter(|it| !it.name.is_empty())
        .map(|it| {
            let active = active_sym.as_deref() == Some(it.symbol.as_str());
            LayoutOption {
                label: layout_label(&it.name),
                symbol: it.symbol,
                name: it.name,
                active,
            }
        })
        .collect()
}

pub fn format_de_clock() -> String {
    let now = Local::now();
    let wd = match now.weekday().num_days_from_monday() {
        0 => "Mo",
        1 => "Di",
        2 => "Mi",
        3 => "Do",
        4 => "Fr",
        5 => "Sa",
        _ => "So",
    };
    let mon = match now.month() {
        1 => "Jan",
        2 => "Feb",
        3 => "Mär",
        4 => "Apr",
        5 => "Mai",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Okt",
        11 => "Nov",
        _ => "Dez",
    };
    format!("{wd}, {:02}. {mon}  ·  {}", now.day(), now.format("%H:%M"))
}

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub desktop_path: String,
    pub desktop_id: String,
    pub wm_class_low: String,
    pub name: String,
    pub name_low: String,
    pub search_blob: String,
    pub exec_cmd: String,
    pub icon_name: String,
    pub terminal: bool,
}

fn parse_desktop_file(path: &Path) -> Option<AppEntry> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut typ = String::new();
    let mut name = String::new();
    let mut generic = String::new();
    let mut comment = String::new();
    let mut keywords = String::new();
    let mut exec_cmd = String::new();
    let mut icon_name = String::new();
    let mut wm_class = String::new();
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;

    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_entry {
                break;
            }
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let v = v.trim();
        match k {
            "Type" => typ = v.to_string(),
            "Name" if name.is_empty() => name = v.to_string(),
            "Name[de]" => name = v.to_string(),
            "GenericName" if generic.is_empty() => generic = v.to_string(),
            "GenericName[de]" => generic = v.to_string(),
            "Comment" if comment.is_empty() => comment = v.to_string(),
            "Keywords" if keywords.is_empty() => keywords = v.replace(';', " "),
            "Exec" => exec_cmd = v.to_string(),
            "Icon" => icon_name = v.to_string(),
            "StartupWMClass" => wm_class = v.to_string(),
            "NoDisplay" => no_display = v.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = v.eq_ignore_ascii_case("true"),
            "Terminal" => terminal = v.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if typ != "Application" || no_display || hidden || name.is_empty() || exec_cmd.is_empty() {
        return None;
    }

    let id = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let name_low = name.to_lowercase();
    let search_blob = format!("{name} {generic} {comment} {keywords} {id}").to_lowercase();
    Some(AppEntry {
        desktop_path: path.to_string_lossy().to_string(),
        desktop_id: id,
        wm_class_low: wm_class.to_lowercase(),
        name,
        name_low,
        search_blob,
        exec_cmd,
        icon_name,
        terminal,
    })
}

pub fn load_desktop_apps() -> Vec<AppEntry> {
    let home = home_dir();
    let dirs = [
        home.join(".local/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
    ];

    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();
    for dir in &dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|s| s.to_str()) != Some("desktop") {
                continue;
            }
            let Some(fname) = p.file_name().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            if !seen_ids.insert(fname) {
                continue;
            }
            if let Some(app) = parse_desktop_file(&p) {
                apps.push(app);
            }
        }
    }
    apps.sort_by(|a, b| a.name_low.cmp(&b.name_low));
    apps
}

pub fn launch_app(app: &AppEntry) {
    if app.terminal {
        let cleaned = strip_field_codes(&app.exec_cmd);
        if !cleaned.is_empty() {
            spawn_detached("ghostty", &["-e", "sh", "-c", &cleaned]);
            return;
        }
    }
    spawn_detached("gio", &["launch", &app.desktop_path]);
}

fn strip_field_codes(cmdline: &str) -> String {
    let mut out = String::new();
    let mut it = cmdline.chars().peekable();
    while let Some(c) = it.next() {
        if c == '%' {
            if let Some(&nc) = it.peek() {
                if nc == '%' {
                    out.push('%');
                }
                it.next();
                continue;
            }
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn fuzzy_subsequence(query: &str, target: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let mut gaps = 0i32;
    let mut prev: Option<usize> = None;
    let t_chars: Vec<char> = target.chars().collect();
    let mut ti = 0usize;
    for qch in query.chars() {
        let mut found = None;
        while ti < t_chars.len() {
            if t_chars[ti] == qch {
                found = Some(ti);
                ti += 1;
                break;
            }
            ti += 1;
        }
        let idx = found?;
        if let Some(p) = prev {
            gaps += (idx - p - 1) as i32;
        }
        prev = Some(idx);
    }
    Some(gaps)
}

#[derive(Clone, Debug)]
pub struct AudioSink {
    pub id: i64,
    pub desc: String,
    pub active: bool,
}

pub fn get_default_sink_info() -> (i64, i32, bool, bool) {
    let mut sink_id = -1i64;
    let mut is_bt = false;
    if let Some(insp) = run_capture("wpctl", &["inspect", "@DEFAULT_AUDIO_SINK@"]) {
        if insp.to_lowercase().contains("bluez") {
            is_bt = true;
        }
        for line in insp.lines() {
            if let Some(rest) = line.trim().strip_prefix("id ") {
                if let Some((num, _)) = rest.split_once(',') {
                    if let Ok(id) = num.trim().parse::<i64>() {
                        sink_id = id;
                    }
                }
                break;
            }
        }
    }

    let mut pct = 0i32;
    let mut muted = false;
    if let Some(out) = run_capture("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        muted = out.to_uppercase().contains("MUTED");
        for tok in out.split_whitespace() {
            let norm = tok.replace(',', ".");
            if let Ok(v) = norm.parse::<f64>() {
                pct = (v * 100.0).round() as i32;
                break;
            }
        }
    }
    (sink_id, pct.clamp(0, 150), muted, is_bt)
}

pub fn read_audio_label() -> String {
    let (_id, pct, muted, bt) = get_default_sink_info();
    let suffix = if bt { " BT" } else { "" };
    if muted {
        format!("♪ Mute{suffix}")
    } else {
        format!("♪ {pct}%{suffix}")
    }
}

pub fn list_audio_sinks() -> Vec<AudioSink> {
    let (def_id, _, _, _) = get_default_sink_info();
    let Some(raw) = run_capture("pw-dump", &[]) else {
        return Vec::new();
    };
    let Ok(vals) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for v in vals {
        if v.get("type").and_then(|x| x.as_str()) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let props = v.pointer("/info/props");
        if props.and_then(|p| p.get("media.class")).and_then(|x| x.as_str()) != Some("Audio/Sink") {
            continue;
        }
        let Some(id) = v.get("id").and_then(|x| x.as_i64()) else {
            continue;
        };
        let desc = props
            .and_then(|p| {
                p.get("node.description")
                    .or_else(|| p.get("node.nick"))
                    .or_else(|| p.get("node.name"))
                    .and_then(|x| x.as_str())
            })
            .unwrap_or("Ausgabegerät")
            .to_string();
        out.push(AudioSink {
            id,
            desc,
            active: id == def_id,
        });
    }
    out
}

pub fn get_power_profile() -> String {
    if let Some(raw) = run_capture(
        "busctl",
        &[
            "get-property",
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
        ],
    ) {
        if let Some((_, right)) = raw.split_once('"') {
            if let Some((val, _)) = right.split_once('"') {
                return val.to_string();
            }
        }
    }
    "balanced".to_string()
}

pub fn set_power_profile(profile: &str) {
    let _ = Command::new("busctl")
        .args([
            "set-property",
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
            "ActiveProfile",
            "s",
            profile,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[derive(Clone, Debug, Default)]
pub struct K12FanState {
    pub present: bool,
    pub temp: String,
    pub mode: String,
    pub level: String,
    pub rpm1: String,
    pub rpm2: String,
}

fn read_sysfs(rel: &str) -> Option<String> {
    fs::read_to_string(Path::new(K12_DEV).join(rel))
        .ok()
        .map(|s| s.trim().to_string())
}

pub fn format_rpm_de(raw: Option<&str>) -> String {
    let Some(v) = raw else {
        return "—".to_string();
    };
    let Ok(n) = v.trim().parse::<u64>() else {
        return "—".to_string();
    };
    if n >= 1000 {
        let s = n.to_string();
        let split = s.len() - 3;
        format!("{}.{} U/min", &s[..split], &s[split..])
    } else {
        format!("{n} U/min")
    }
}

pub fn read_fan_state() -> K12FanState {
    if !Path::new(K12_DEV).is_dir() {
        return K12FanState::default();
    }
    let temp = read_sysfs("temp")
        .map(|t| format!("{t}°C"))
        .unwrap_or_else(|| "—".to_string());
    let mode = read_sysfs("fan_mode").unwrap_or_else(|| "auto".to_string());
    let level = read_sysfs("fan_level").unwrap_or_else(|| "—".to_string());
    let rpm1 = format_rpm_de(read_sysfs("fan1_rpm").as_deref());
    let rpm2 = format_rpm_de(read_sysfs("fan2_rpm").as_deref());
    K12FanState {
        present: true,
        temp,
        mode,
        level,
        rpm1,
        rpm2,
    }
}

pub fn apply_fan_mode(spec: &str) -> Result<(), String> {
    let mut args = vec![K12_HELPER];
    let lvl_owned;
    if let Some(lvl) = spec.strip_prefix("fixed-") {
        lvl_owned = lvl.to_string();
        args.push("fixed");
        args.push(&lvl_owned);
    } else {
        args.push(spec);
    }
    let out = Command::new("pkexec")
        .args(&args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() {
            "Der Lüftermodus konnte nicht geändert werden.".to_string()
        } else {
            msg
        })
    }
}

#[derive(Clone, Debug)]
pub struct WallpaperItem {
    pub path: String,
    pub title: String,
    pub search_blob: String,
}

fn clean_wallpaper_name(filename: &str) -> String {
    let stem = Path::new(filename)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| filename.to_string());
    let spaced = stem.replace(['-', '_'], " ");
    let mut words = Vec::new();
    for tok in spaced.split_whitespace() {
        let low = tok.to_lowercase();
        if low == "4k" || low == "5k" || low == "8k" {
            continue;
        }
        if let Some((a, b)) = low.split_once('x') {
            if (3..=4).contains(&a.len())
                && (3..=4).contains(&b.len())
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_digit())
            {
                continue;
            }
        }
        if tok.chars().all(|c| c.is_ascii_digit())
            || (tok.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) && tok.len() <= 4)
            || tok.chars().any(|c| c.is_uppercase())
        {
            words.push(tok.to_string());
        } else {
            let mut ch = tok.chars();
            if let Some(first) = ch.next() {
                words.push(format!("{}{}", first.to_uppercase(), ch.as_str()));
            }
        }
    }
    if words.is_empty() {
        stem
    } else {
        words.join(" ")
    }
}

pub fn list_wallpapers() -> Vec<WallpaperItem> {
    let home = home_dir();
    let dirs = [
        home.join("Bilder/Wallpaper"),
        home.join("Wallpapers"),
        home.join("Pictures/Wallpaper"),
    ];
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for dir in &dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
                continue;
            }
            let real = fs::canonicalize(&p).unwrap_or(p);
            let real_str = real.to_string_lossy().to_string();
            if !seen.insert(real_str.clone()) {
                continue;
            }
            let fname = real
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let title = clean_wallpaper_name(&fname);
            let search_blob = format!("{} {}", title.to_lowercase(), fname.to_lowercase());
            items.push(WallpaperItem {
                path: real_str,
                title,
                search_blob,
            });
        }
    }
    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    items
}

pub fn get_current_wallpaper() -> String {
    let state_file = home_dir().join(".config/mango/current-wallpaper");
    if let Ok(raw) = fs::read_to_string(state_file) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return fs::canonicalize(trimmed)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| trimmed.to_string());
        }
    }
    String::new()
}

pub fn thumb_cache_path(src_path: &str) -> Option<PathBuf> {
    let meta = fs::metadata(src_path).ok()?;
    let mtime_ns = meta.mtime() as i128 * 1_000_000_000 + meta.mtime_nsec() as i128;
    let key = format!("{}:{}:{}", src_path, mtime_ns, meta.size());
    let digest = Sha256::digest(key.as_bytes());
    let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    Some(
        home_dir()
            .join(".cache/mango-menu/wallpapers")
            .join(format!("{hex}.jpg")),
    )
}

#[derive(Clone)]
pub struct ThumbRgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub fn load_or_build_thumb_rgba(src_path: &str, target_w: u32, target_h: u32) -> Option<ThumbRgba> {
    let cache = thumb_cache_path(src_path)?;
    if cache.is_file() {
        if let Ok(img) = image::open(&cache) {
            let rgba = if img.width() == target_w && img.height() == target_h {
                img.into_rgba8()
            } else {
                img.resize_to_fill(target_w, target_h, FilterType::Triangle)
                    .into_rgba8()
            };
            return Some(ThumbRgba {
                width: rgba.width(),
                height: rgba.height(),
                data: rgba.into_raw(),
            });
        }
    }

    let img = image::open(src_path).ok()?;
    let thumb = img.resize_to_fill(target_w, target_h, FilterType::Triangle);
    if let Some(parent) = cache.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = cache.with_extension(format!("tmp.{}", std::process::id()));
    if thumb.to_rgb8().save_with_format(&tmp, image::ImageFormat::Jpeg).is_ok() {
        let _ = fs::rename(&tmp, &cache);
    }
    let rgba = thumb.into_rgba8();
    Some(ThumbRgba {
        width: rgba.width(),
        height: rgba.height(),
        data: rgba.into_raw(),
    })
}

fn default_true() -> bool {
    true
}

fn default_night_temp() -> u32 {
    4500
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShellConfig {
    #[serde(default)]
    pub pinned_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub dock_workspace_isolated: bool,
    #[serde(default)]
    pub night_light_enabled: bool,
    #[serde(default = "default_night_temp")]
    pub night_light_temp: u32,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            pinned_apps: Vec::new(),
            dock_workspace_isolated: true,
            night_light_enabled: false,
            night_light_temp: 4500,
        }
    }
}

fn shell_config_path() -> PathBuf {
    home_dir().join(".config/mango/shell-config.json")
}

pub fn load_shell_config() -> ShellConfig {
    let p = shell_config_path();
    let Ok(raw) = fs::read_to_string(p) else {
        return ShellConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_shell_config(cfg: &ShellConfig) {
    let p = shell_config_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(p, json);
    }
}

pub fn match_app_for_client<'a>(apps: &'a [AppEntry], appid: &str) -> Option<&'a AppEntry> {
    let low = appid.trim().to_lowercase();
    if low.is_empty() {
        return None;
    }
    let tail = low.rsplit('.').next().unwrap_or(low.as_str());
    apps.iter()
        .find(|a| !a.wm_class_low.is_empty() && a.wm_class_low == low)
        .or_else(|| apps.iter().find(|a| a.desktop_id.eq_ignore_ascii_case(&low)))
        .or_else(|| {
            apps.iter().find(|a| {
                a.desktop_id
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(tail)
                    || (!a.wm_class_low.is_empty() && a.wm_class_low == tail)
            })
        })
        .or_else(|| apps.iter().find(|a| a.name_low == low || a.name_low == tail))
}

#[derive(Clone, Debug)]
pub struct AudioStream {
    pub id: i64,
    pub name: String,
    pub pct: i32,
    pub muted: bool,
}

fn parse_wpctl_volume(out: &str) -> (i32, bool) {
    let muted = out.to_uppercase().contains("MUTED");
    let mut pct = 100i32;
    for tok in out.split_whitespace() {
        let norm = tok.replace(',', ".");
        if let Ok(v) = norm.parse::<f64>() {
            pct = (v * 100.0).round() as i32;
            break;
        }
    }
    (pct.clamp(0, 150), muted)
}

pub fn list_audio_streams() -> Vec<AudioStream> {
    let Some(raw) = run_capture("pw-dump", &[]) else {
        return Vec::new();
    };
    let Ok(vals) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for v in vals {
        if v.get("type").and_then(|x| x.as_str()) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(props) = v.pointer("/info/props") else {
            continue;
        };
        if props.get("media.class").and_then(|x| x.as_str()) != Some("Stream/Output/Audio") {
            continue;
        }
        let Some(app_name) = props.get("application.name").and_then(|x| x.as_str()) else {
            continue;
        };
        if app_name.trim().is_empty() {
            continue;
        }
        let Some(id) = v.get("id").and_then(|x| x.as_i64()) else {
            continue;
        };
        let (pct, muted) = run_capture("wpctl", &["get-volume", &id.to_string()])
            .map(|o| parse_wpctl_volume(&o))
            .unwrap_or((100, false));
        let media = props
            .get("media.name")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        let label = if !media.is_empty()
            && !media.eq_ignore_ascii_case(app_name)
            && !media.to_lowercase().contains("playback")
        {
            format!("{app_name} · {media}")
        } else {
            app_name.to_string()
        };
        out.push(AudioStream {
            id,
            name: label,
            pct,
            muted,
        });
    }
    out
}

pub fn set_stream_volume(id: i64, pct: i32) {
    let id_s = id.to_string();
    let pct_s = format!("{}%", pct.clamp(0, 150));
    spawn_detached("wpctl", &["set-volume", "-l", "1.5", &id_s, &pct_s]);
}

pub fn toggle_stream_mute(id: i64) {
    let id_s = id.to_string();
    spawn_detached("wpctl", &["set-mute", &id_s, "toggle"]);
}

#[derive(Clone, Debug)]
pub struct NotifItem {
    #[allow(dead_code)]
    pub id: u32,
    pub app_name: String,
    pub summary: String,
}

pub fn is_dnd_enabled() -> bool {
    run_capture("makoctl", &["mode"])
        .map(|s| s.lines().any(|l| l.trim() == "do-not-disturb"))
        .unwrap_or(false)
}

pub fn toggle_dnd() {
    let _ = run_capture("makoctl", &["mode", "-t", "do-not-disturb"]);
}

pub fn list_mako_history() -> Vec<NotifItem> {
    let Some(raw) = run_capture("makoctl", &["history"]) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let mut cur: Option<NotifItem> = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("Notification ") {
            if let Some(prev) = cur.take() {
                items.push(prev);
                if items.len() >= 20 {
                    break;
                }
            }
            if let Some((id_s, summary)) = rest.split_once(':') {
                let id = id_s.trim().parse::<u32>().unwrap_or(0);
                cur = Some(NotifItem {
                    id,
                    app_name: String::new(),
                    summary: summary.trim().to_string(),
                });
            }
        } else if let Some(ref mut it) = cur {
            if let Some(app) = line.trim().strip_prefix("App name:") {
                it.app_name = app.trim().to_string();
            }
        }
    }
    if let Some(last) = cur {
        if items.len() < 20 {
            items.push(last);
        }
    }
    items
}

pub fn dismiss_all_mako() {
    let _ = run_capture("makoctl", &["dismiss", "-a"]);
}

pub fn copy_to_clipboard(text: &str) {
    let data = text.to_string();
    std::thread::spawn(move || {
        if let Ok(mut ch) = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = ch.stdin.take() {
                let _ = stdin.write_all(data.as_bytes());
            }
            let _ = ch.wait();
        }
    });
}

#[derive(Clone, Debug)]
enum MathTok {
    Num(f64),
    Op(char),
    LParen,
    RParen,
}

pub fn eval_math_expr(input: &str) -> Option<String> {
    let s = input.trim().strip_prefix('=').unwrap_or(input.trim()).trim();
    if s.is_empty() {
        return None;
    }
    let has_op = s.chars().any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^' | '('));
    if !has_op {
        return None;
    }
    let mut toks = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' || ch == ',' {
            let start = i;
            let mut dots = 0;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',') {
                if chars[i] == '.' || chars[i] == ',' {
                    dots += 1;
                    if dots > 1 {
                        return None;
                    }
                }
                i += 1;
            }
            let num_s: String = chars[start..i].iter().collect::<String>().replace(',', ".");
            let v: f64 = num_s.parse().ok()?;
            toks.push(MathTok::Num(v));
            continue;
        }
        match ch {
            '+' | '-' | '*' | '/' | '%' | '^' => toks.push(MathTok::Op(ch)),
            '(' => toks.push(MathTok::LParen),
            ')' => toks.push(MathTok::RParen),
            _ => return None,
        }
        i += 1;
    }
    if toks.is_empty() {
        return None;
    }
    let mut pos = 0usize;
    let val = parse_expr(&toks, &mut pos)?;
    if pos != toks.len() || !val.is_finite() {
        return None;
    }
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        Some(format!("{}", val.round() as i64))
    } else {
        let formatted = format!("{:.6}", val);
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        Some(trimmed.replace('.', ","))
    }
}

fn parse_expr(toks: &[MathTok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_term(toks, pos)?;
    while let Some(MathTok::Op(op @ ('+' | '-'))) = toks.get(*pos) {
        let op = *op;
        *pos += 1;
        let rhs = parse_term(toks, pos)?;
        lhs = if op == '+' { lhs + rhs } else { lhs - rhs };
    }
    Some(lhs)
}

fn parse_term(toks: &[MathTok], pos: &mut usize) -> Option<f64> {
    let mut lhs = parse_power(toks, pos)?;
    while let Some(MathTok::Op(op @ ('*' | '/' | '%'))) = toks.get(*pos) {
        let op = *op;
        *pos += 1;
        let rhs = parse_power(toks, pos)?;
        lhs = match op {
            '*' => lhs * rhs,
            '/' => {
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs / rhs
            }
            _ => {
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs % rhs
            }
        };
    }
    Some(lhs)
}

fn parse_power(toks: &[MathTok], pos: &mut usize) -> Option<f64> {
    let base = parse_unary(toks, pos)?;
    if let Some(MathTok::Op('^')) = toks.get(*pos) {
        *pos += 1;
        let exp = parse_power(toks, pos)?;
        Some(base.powf(exp))
    } else {
        Some(base)
    }
}

fn parse_unary(toks: &[MathTok], pos: &mut usize) -> Option<f64> {
    match toks.get(*pos) {
        Some(MathTok::Op('+')) => {
            *pos += 1;
            parse_unary(toks, pos)
        }
        Some(MathTok::Op('-')) => {
            *pos += 1;
            Some(-parse_unary(toks, pos)?)
        }
        _ => parse_primary(toks, pos),
    }
}

fn parse_primary(toks: &[MathTok], pos: &mut usize) -> Option<f64> {
    match toks.get(*pos)? {
        MathTok::Num(v) => {
            *pos += 1;
            Some(*v)
        }
        MathTok::LParen => {
            *pos += 1;
            let v = parse_expr(toks, pos)?;
            if !matches!(toks.get(*pos), Some(MathTok::RParen)) {
                return None;
            }
            *pos += 1;
            Some(v)
        }
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct FileHit {
    pub name: String,
    pub path: String,
    pub parent_label: String,
}

pub fn search_user_files(query: &str, max_results: usize) -> Vec<FileHit> {
    let q = query.trim().to_lowercase();
    if q.len() < 2 || max_results == 0 {
        return Vec::new();
    }
    let home = home_dir();
    let roots = [
        ("Schreibtisch", home.join("Schreibtisch")),
        ("Dokumente", home.join("Dokumente")),
        ("Downloads", home.join("Downloads")),
    ];
    let mut hits = Vec::new();
    for (root_lbl, root_dir) in &roots {
        collect_files_shallow(root_dir, root_lbl, &q, 0, 2, max_results, &mut hits);
        if hits.len() >= max_results {
            break;
        }
    }
    hits
}

fn collect_files_shallow(
    dir: &Path,
    label: &str,
    q: &str,
    depth: usize,
    max_depth: usize,
    max_results: usize,
    out: &mut Vec<FileHit>,
) {
    if depth > max_depth || out.len() >= max_results {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        let Some(fname) = p.file_name().map(|s| s.to_string_lossy().to_string()) else {
            continue;
        };
        if fname.starts_with('.') {
            continue;
        }
        if fname.to_lowercase().contains(q) {
            out.push(FileHit {
                name: fname.clone(),
                path: p.to_string_lossy().to_string(),
                parent_label: label.to_string(),
            });
            if out.len() >= max_results {
                return;
            }
        }
        if p.is_dir() && depth < max_depth {
            subdirs.push((p, format!("{label}/{fname}")));
        }
    }
    for (sub, sub_lbl) in subdirs {
        collect_files_shallow(&sub, &sub_lbl, q, depth + 1, max_depth, max_results, out);
        if out.len() >= max_results {
            break;
        }
    }
}
