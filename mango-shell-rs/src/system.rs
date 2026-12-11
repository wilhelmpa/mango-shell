use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

pub fn script_path(name: &str) -> String {
    home_dir()
        .join(".config/mango/scripts")
        .join(name)
        .to_string_lossy()
        .into_owned()
}
pub const K12_DEV: &str = "/sys/class/ec_gmktec_k12";
pub const K12_HELPER: &str = "/usr/local/libexec/k12-fan-control";

pub fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_string()))
}

pub fn config_dir() -> PathBuf {
    home_dir().join(".config/mango")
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
    pub pid: i32,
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
    pub is_global: bool,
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TagState {
    pub index: i32,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub is_urgent: bool,
    #[serde(default)]
    pub layout: String,
    #[serde(default)]
    pub client_count: i32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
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
    #[serde(default = "default_monitor_scale")]
    pub scale: f32,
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
        "tile" => "Tile (Default)",
        "scroller" => "Scroller",
        "monocle" => "Monocle (Fullscreen)",
        "grid" => "Grid",
        "deck" => "Deck",
        "center_tile" => "Center Tile",
        "vertical_tile" => "Vertical Tile",
        "vertical_scroller" => "Vertical Scroller",
        "right_tile" => "Right Tile",
        "vertical_grid" => "Vertical Grid",
        "vertical_deck" => "Vertical Deck",
        "dwindle" => "Dwindle",
        "fair" => "Fair",
        "vertical_fair" => "Vertical Fair",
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

pub fn format_clock() -> String {
    let now = Local::now();
    let wd = match now.weekday().num_days_from_monday() {
        0 => "Mon",
        1 => "Tue",
        2 => "Wed",
        3 => "Thu",
        4 => "Fri",
        5 => "Sat",
        _ => "Sun",
    };
    let mon = match now.month() {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };
    format!("{wd} {} {mon}  ·  {}", now.day(), now.format("%H:%M"))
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
            "GenericName" if generic.is_empty() => generic = v.to_string(),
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
            .unwrap_or("Output Device")
            .to_string();
        out.push(AudioSink {
            id,
            desc,
            active: id == def_id,
        });
    }
    out
}

fn default_monitor_scale() -> f32 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareCapabilities {
    pub has_brightness: bool,
    pub has_power_profiles: bool,
    pub has_fan_control: bool,
    pub has_hwmon_fan: bool,
}

impl Default for HardwareCapabilities {
    fn default() -> Self {
        Self {
            has_brightness: true,
            has_power_profiles: true,
            has_fan_control: true,
            has_hwmon_fan: false,
        }
    }
}

impl HardwareCapabilities {
    pub fn has_fan(self) -> bool {
        self.has_fan_control || self.has_hwmon_fan
    }
}

pub fn has_internal_backlight() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/backlight") else {
        return false;
    };
    entries.flatten().any(|ent| {
        let p = ent.path();
        p.join("brightness").is_file() && p.join("max_brightness").is_file()
    })
}

fn command_exists(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file())
}

fn first_hwmon_cpu_temp() -> Option<i32> {
    let entries = fs::read_dir("/sys/class/hwmon").ok()?;
    let mut best: Option<(u8, i32)> = None;
    for ent in entries.flatten() {
        let dir = ent.path();
        let name = fs::read_to_string(dir.join("name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let prio = match name.as_str() {
            "coretemp" | "k10temp" | "zenpower" => 0u8,
            "acpitz" => 1,
            _ => continue,
        };
        if let Ok(files) = fs::read_dir(&dir) {
            for f in files.flatten() {
                let fname = f.file_name().to_string_lossy().to_string();
                if fname.starts_with("temp") && fname.ends_with("_input") {
                    if let Ok(raw) = fs::read_to_string(f.path()) {
                        if let Ok(milli) = raw.trim().parse::<i32>() {
                            let c = milli / 1000;
                            if (10..120).contains(&c) {
                                if best.map_or(true, |(bp, _)| prio < bp) {
                                    best = Some((prio, c));
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, c)| c)
}

fn collect_hwmon_fan_rpms() -> Vec<String> {
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for ent in entries.flatten() {
        let dir = ent.path();
        if let Ok(files) = fs::read_dir(&dir) {
            for f in files.flatten() {
                let fname = f.file_name().to_string_lossy().to_string();
                if fname.starts_with("fan") && fname.ends_with("_input") {
                    paths.push(f.path());
                }
            }
        }
    }
    paths.sort();
    paths
        .into_iter()
        .take(2)
        .filter_map(|p| fs::read_to_string(p).ok())
        .map(|s| format_rpm(Some(s.trim())))
        .filter(|s| s != "—")
        .collect()
}

pub fn detect_hardware_capabilities() -> HardwareCapabilities {
    let has_brightness = has_internal_backlight() || command_exists("ddcutil");
    let has_power_profiles = get_power_profile_opt().is_some();
    let has_fan_control = Path::new(K12_DEV).is_dir();
    let has_hwmon_fan = !collect_hwmon_fan_rpms().is_empty();
    HardwareCapabilities {
        has_brightness,
        has_power_profiles,
        has_fan_control,
        has_hwmon_fan,
    }
}

const ACPI_PLATFORM_PROFILE: &str = "/sys/firmware/acpi/platform_profile";

pub fn get_power_profile_opt() -> Option<String> {
    for (dest, path, iface) in [
        (
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
        ),
        (
            "net.hadess.PowerProfiles",
            "/net/hadess/PowerProfiles",
            "net.hadess.PowerProfiles",
        ),
    ] {
        if let Some(raw) = run_capture("busctl", &["get-property", dest, path, iface, "ActiveProfile"]) {
            if let Some((_, right)) = raw.split_once('"') {
                if let Some((val, _)) = right.split_once('"') {
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
    }
    if let Ok(raw) = fs::read_to_string(ACPI_PLATFORM_PROFILE) {
        return match raw.trim() {
            "low-power" => Some("power-saver".to_string()),
            "balanced" | "balanced-performance" => Some("balanced".to_string()),
            "performance" => Some("performance".to_string()),
            _ => None,
        };
    }
    None
}

pub fn get_power_profile() -> String {
    get_power_profile_opt().unwrap_or_else(|| "balanced".to_string())
}

pub fn set_power_profile(profile: &str) {
    for (dest, path, iface) in [
        (
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
            "org.freedesktop.UPower.PowerProfiles",
        ),
        (
            "net.hadess.PowerProfiles",
            "/net/hadess/PowerProfiles",
            "net.hadess.PowerProfiles",
        ),
    ] {
        if let Ok(st) = Command::new("busctl")
            .args(["set-property", dest, path, iface, "ActiveProfile", "s", profile])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            if st.success() {
                return;
            }
        }
    }
    let acpi_val = match profile {
        "power-saver" => "low-power",
        other => other,
    };
    let _ = fs::write(ACPI_PLATFORM_PROFILE, acpi_val);
}

#[derive(Clone, Debug, Default)]
pub struct K12FanState {
    pub present: bool,
    pub writable: bool,
    pub source_label: String,
    pub temp: String,
    pub mode: String,
    pub level: String,
    pub rpm1: String,
    pub rpm2: String,
    pub duty1: Option<u8>,
    pub duty2: Option<u8>,
}

fn read_sysfs(rel: &str) -> Option<String> {
    fs::read_to_string(Path::new(K12_DEV).join(rel))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn format_rpm(raw: Option<&str>) -> String {
    let Some(v) = raw else {
        return "—".to_string();
    };
    let Ok(n) = v.trim().parse::<u64>() else {
        return "—".to_string();
    };
    if n >= 1000 {
        let s = n.to_string();
        let split = s.len() - 3;
        format!("{},{} RPM", &s[..split], &s[split..])
    } else {
        format!("{n} RPM")
    }
}

pub fn read_fan_state() -> K12FanState {
    if !Path::new(K12_DEV).is_dir() {
        let rpms = collect_hwmon_fan_rpms();
        if rpms.is_empty() {
            return K12FanState::default();
        }
        let temp = first_hwmon_cpu_temp()
            .map(|c| format!("{c}°C"))
            .unwrap_or_else(|| "—".to_string());
        return K12FanState {
            present: true,
            writable: false,
            source_label: "Linux hwmon".to_string(),
            temp,
            mode: "hwmon".to_string(),
            level: "—".to_string(),
            rpm1: rpms.first().cloned().unwrap_or_else(|| "—".to_string()),
            rpm2: rpms.get(1).cloned().unwrap_or_else(|| "—".to_string()),
            duty1: None,
            duty2: None,
        };
    }
    let temp = read_sysfs("temp1/temp")
        .or_else(|| read_sysfs("temp"))
        .and_then(|t| t.parse::<i32>().ok())
        .filter(|&v| (10..120).contains(&v))
        .map(|v| format!("{v}°C"))
        .unwrap_or_else(|| "—".to_string());
    let mode = read_sysfs("fan1/mode")
        .or_else(|| read_sysfs("fan2/mode"))
        .unwrap_or_else(|| "auto".to_string());
    let level = read_sysfs("fan1/level")
        .or_else(|| read_sysfs("fan2/level"))
        .unwrap_or_else(|| "—".to_string());
    let rpm1 = format_rpm(read_sysfs("fan1/rpm").as_deref());
    let rpm2 = format_rpm(read_sysfs("fan2/rpm").as_deref());
    let duty1 = read_sysfs("fan1/duty").and_then(|d| d.parse::<u8>().ok());
    let duty2 = read_sysfs("fan2/duty").and_then(|d| d.parse::<u8>().ok());
    K12FanState {
        present: true,
        writable: true,
        source_label: "K12 EC".to_string(),
        temp,
        mode,
        level,
        rpm1,
        rpm2,
        duty1,
        duty2,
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
            "Failed to change fan mode.".to_string()
        } else {
            msg
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NetworkKind {
    Ethernet,
    Wifi,
    #[default]
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BarNetworkStatus {
    pub kind: NetworkKind,
    pub wifi_enabled: bool,
    pub signal: u8,
    pub label: String,
    pub vpn_active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    pub active: bool,
    pub saved: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NetworkState {
    pub kind: NetworkKind,
    pub wifi_enabled: bool,
    pub active_name: String,
    pub active_device: String,
    pub ip_addr: String,
    pub signal: u8,
    pub vpn_name: Option<String>,
    pub ethernet_device: String,
    pub ethernet_connected: bool,
    pub ethernet_plugged: bool,
    pub networks: Vec<WifiNetwork>,
}

pub fn split_nmcli_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            } else {
                cur.push('\\');
            }
        } else if c == ':' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

fn read_device_ipv4(device: &str) -> String {
    if device.is_empty() {
        return String::new();
    }
    let Some(raw) = run_capture("nmcli", &["-t", "-f", "IP4.ADDRESS", "dev", "show", device]) else {
        return String::new();
    };
    for line in raw.lines() {
        let fields = split_nmcli_terse(line);
        if fields.len() >= 2 {
            let addr = fields[1].trim();
            if !addr.is_empty() {
                return addr.split('/').next().unwrap_or(addr).trim().to_string();
            }
        }
    }
    String::new()
}

pub fn read_bar_network_status() -> BarNetworkStatus {
    let wifi_enabled = run_capture("nmcli", &["radio", "wifi"])
        .map(|s| s.trim().eq_ignore_ascii_case("enabled"))
        .unwrap_or(false);
    let mut kind = NetworkKind::Offline;
    let mut eth_label = String::new();
    let mut wifi_label = String::new();
    let mut vpn_active = false;
    if let Some(raw) = run_capture("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev", "status"]) {
        for line in raw.lines() {
            let f = split_nmcli_terse(line);
            if f.len() < 4 {
                continue;
            }
            let dtype = f[1].trim();
            let state = f[2].trim();
            let conn = f[3].trim();
            let is_conn = state == "connected" || state.starts_with("connected ");
            if dtype == "ethernet" && is_conn && kind != NetworkKind::Ethernet {
                kind = NetworkKind::Ethernet;
                eth_label = if conn.is_empty() { "Wired".to_string() } else { conn.to_string() };
            } else if dtype == "wifi" && is_conn && wifi_label.is_empty() {
                if kind == NetworkKind::Offline {
                    kind = NetworkKind::Wifi;
                }
                wifi_label = conn.to_string();
            } else if matches!(dtype, "tun" | "vpn" | "wireguard") && is_conn {
                vpn_active = true;
            }
        }
    }
    let mut signal = 0u8;
    if kind == NetworkKind::Wifi {
        if let Some(raw) = run_capture("nmcli", &["-t", "-f", "IN-USE,SIGNAL", "dev", "wifi", "list", "--rescan", "no"]) {
            for line in raw.lines() {
                let f = split_nmcli_terse(line);
                if f.len() >= 2 && f[0].trim() == "*" {
                    signal = f[1].trim().parse::<u8>().unwrap_or(0).min(100);
                    break;
                }
            }
        }
    }
    let label = match kind {
        NetworkKind::Ethernet => eth_label,
        NetworkKind::Wifi => wifi_label,
        NetworkKind::Offline => String::new(),
    };
    BarNetworkStatus {
        kind,
        wifi_enabled,
        signal,
        label,
        vpn_active,
    }
}

pub fn read_network_state(rescan: bool) -> NetworkState {
    let mut st = NetworkState::default();
    st.wifi_enabled = run_capture("nmcli", &["radio", "wifi"])
        .map(|s| s.trim().eq_ignore_ascii_case("enabled"))
        .unwrap_or(false);

    let mut wifi_dev = String::new();
    let mut wifi_conn = String::new();
    let mut wifi_connected = false;
    let mut eth_conn_name = String::new();

    if let Some(raw) = run_capture("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev", "status"]) {
        for line in raw.lines() {
            let f = split_nmcli_terse(line);
            if f.len() < 4 {
                continue;
            }
            let dev = f[0].trim();
            let dtype = f[1].trim();
            let state = f[2].trim();
            let conn = f[3].trim();
            let is_conn = state == "connected" || state.starts_with("connected ");
            if dtype == "ethernet" {
                if st.ethernet_device.is_empty() || is_conn || state != "unavailable" {
                    st.ethernet_device = dev.to_string();
                }
                if is_conn {
                    st.ethernet_connected = true;
                    st.ethernet_plugged = true;
                    st.ethernet_device = dev.to_string();
                    eth_conn_name = if conn.is_empty() { "Wired".to_string() } else { conn.to_string() };
                } else if state != "unavailable" && !state.is_empty() {
                    st.ethernet_plugged = true;
                }
            } else if dtype == "wifi" {
                if wifi_dev.is_empty() || is_conn {
                    wifi_dev = dev.to_string();
                }
                if is_conn {
                    wifi_connected = true;
                    wifi_conn = conn.to_string();
                }
            } else if matches!(dtype, "tun" | "vpn" | "wireguard") && is_conn && st.vpn_name.is_none() {
                st.vpn_name = Some(if conn.is_empty() { dev.to_string() } else { conn.to_string() });
            }
        }
    }

    if st.ethernet_connected {
        st.kind = NetworkKind::Ethernet;
        st.active_device = st.ethernet_device.clone();
        st.active_name = eth_conn_name;
    } else if wifi_connected {
        st.kind = NetworkKind::Wifi;
        st.active_device = wifi_dev;
        st.active_name = wifi_conn;
    } else {
        st.kind = NetworkKind::Offline;
    }

    if !st.active_device.is_empty() {
        st.ip_addr = read_device_ipv4(&st.active_device);
    }

    let mut saved_ssids = HashSet::new();
    if let Some(raw) = run_capture("nmcli", &["-t", "-f", "NAME,TYPE", "con", "show"]) {
        for line in raw.lines() {
            let f = split_nmcli_terse(line);
            if f.len() >= 2 && f[1].trim() == "802-11-wireless" {
                let name = f[0].trim();
                if !name.is_empty() {
                    saved_ssids.insert(name.to_string());
                }
            }
        }
    }

    if st.wifi_enabled {
        let rescan_arg = if rescan { "yes" } else { "no" };
        if let Some(raw) = run_capture(
            "nmcli",
            &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list", "--rescan", rescan_arg],
        ) {
            let mut by_ssid: BTreeMap<String, WifiNetwork> = BTreeMap::new();
            for line in raw.lines() {
                let f = split_nmcli_terse(line);
                if f.len() < 4 {
                    continue;
                }
                let active = f[0].trim() == "*";
                let ssid = f[1].trim().to_string();
                if ssid.is_empty() {
                    continue;
                }
                let signal = f[2].trim().parse::<u8>().unwrap_or(0).min(100);
                let security = f[3].trim().to_string();
                let saved = saved_ssids.contains(&ssid);
                if active {
                    st.signal = signal;
                    if st.kind == NetworkKind::Wifi && st.active_name.is_empty() {
                        st.active_name = ssid.clone();
                    }
                }
                match by_ssid.get_mut(&ssid) {
                    Some(prev) => {
                        if active && !prev.active {
                            prev.active = true;
                            prev.signal = prev.signal.max(signal);
                        } else if signal > prev.signal {
                            prev.signal = signal;
                        }
                        if prev.security.is_empty() && !security.is_empty() {
                            prev.security = security;
                        }
                    }
                    None => {
                        by_ssid.insert(
                            ssid.clone(),
                            WifiNetwork {
                                ssid,
                                signal,
                                security,
                                active,
                                saved,
                            },
                        );
                    }
                }
            }
            let mut nets: Vec<WifiNetwork> = by_ssid.into_values().collect();
            nets.sort_by(|a, b| {
                b.active
                    .cmp(&a.active)
                    .then_with(|| b.saved.cmp(&a.saved))
                    .then_with(|| b.signal.cmp(&a.signal))
                    .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
            });
            st.networks = nets;
        }
    }
    st
}

fn run_nmcli_action(args: &[&str]) -> Result<(), String> {
    let out = Command::new("nmcli")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err
        };
        Err(if msg.is_empty() {
            "Network command failed.".to_string()
        } else {
            msg
        })
    }
}

pub fn set_wifi_enabled(enabled: bool) -> Result<(), String> {
    run_nmcli_action(&["radio", "wifi", if enabled { "on" } else { "off" }])
}

pub fn connect_wifi(ssid: &str, password: Option<&str>, saved: bool) -> Result<(), String> {
    if let Some(pw) = password {
        return run_nmcli_action(&["dev", "wifi", "connect", ssid, "password", pw]);
    }
    if saved && run_nmcli_action(&["con", "up", "id", ssid]).is_ok() {
        return Ok(());
    }
    run_nmcli_action(&["dev", "wifi", "connect", ssid])
}

pub fn disconnect_network_device(device: &str) -> Result<(), String> {
    if device.trim().is_empty() {
        return Err("No active interface.".to_string());
    }
    run_nmcli_action(&["dev", "disconnect", device])
}

pub fn connect_network_device(device: &str) -> Result<(), String> {
    if device.trim().is_empty() {
        return Err("No interface found.".to_string());
    }
    run_nmcli_action(&["dev", "connect", device])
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

pub fn builtin_wallpapers_dir() -> PathBuf {
    home_dir().join(".config/mango/wallpapers")
}

fn wallpaper_dir_file() -> PathBuf {
    home_dir().join(".config/mango/wallpaper-dir")
}

fn expand_home_prefix(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

pub fn get_custom_wallpaper_dir() -> Option<PathBuf> {
    let raw = fs::read_to_string(wallpaper_dir_file()).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = expand_home_prefix(trimmed);
    if p.is_dir() {
        Some(fs::canonicalize(&p).unwrap_or(p))
    } else {
        None
    }
}

pub fn set_custom_wallpaper_dir(dir: Option<&str>) {
    let file = wallpaper_dir_file();
    match dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let p = expand_home_prefix(raw);
            if !p.is_dir() {
                return;
            }
            let canonical = fs::canonicalize(&p).unwrap_or(p);
            if let Some(parent) = file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let tmp = file.with_extension("tmp");
            if fs::write(&tmp, format!("{}\n", canonical.to_string_lossy())).is_ok() {
                let _ = fs::rename(&tmp, &file);
            }
        }
        None => {
            let _ = fs::remove_file(&file);
        }
    }
}

pub fn active_wallpaper_dir_path() -> PathBuf {
    get_custom_wallpaper_dir().unwrap_or_else(builtin_wallpapers_dir)
}

pub fn active_wallpaper_dir_display() -> (String, bool) {
    let Some(p) = get_custom_wallpaper_dir() else {
        return ("Built-in".to_string(), false);
    };
    let home = home_dir();
    let label = if let Ok(rel) = p.strip_prefix(&home) {
        let rel_s = rel.to_string_lossy();
        if rel_s.is_empty() {
            "~".to_string()
        } else {
            format!("~/{rel_s}")
        }
    } else {
        p.to_string_lossy().to_string()
    };
    (label, true)
}

pub fn list_wallpapers() -> Vec<WallpaperItem> {
    let dir = active_wallpaper_dir_path();
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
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
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "svg") {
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

pub fn find_svg_source_for_wallpaper(path: &str, tint: &SvgTintState) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    if tint.active && !tint.tinted_path.is_empty() && path == tint.tinted_path {
        let sp = Path::new(&tint.source_path);
        if sp.is_file() {
            return Some(
                fs::canonicalize(sp)
                    .unwrap_or_else(|_| sp.to_path_buf())
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    let p = Path::new(path);
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    if ext == "svg" && p.is_file() {
        return Some(
            fs::canonicalize(p)
                .unwrap_or_else(|_| p.to_path_buf())
                .to_string_lossy()
                .to_string(),
        );
    }
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        if let (Some(parent), Some(stem)) = (p.parent(), p.file_stem()) {
            let mut candidate = parent.join("svg").join(stem);
            candidate.set_extension("svg");
            if candidate.is_file() {
                return Some(
                    fs::canonicalize(&candidate)
                        .unwrap_or(candidate)
                        .to_string_lossy()
                        .to_string(),
                );
            }
        }
    }
    None
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SvgTintState {
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub tinted_path: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub hue: u16,
    #[serde(default)]
    pub sat: u8,
}

fn svg_tint_file() -> PathBuf {
    home_dir().join(".config/mango/svg-tint")
}

pub fn load_svg_tint_state() -> SvgTintState {
    fs::read_to_string(svg_tint_file())
        .ok()
        .and_then(|s| serde_json::from_str::<SvgTintState>(&s).ok())
        .unwrap_or_default()
}

pub fn save_svg_tint_state(st: &SvgTintState) {
    let file = svg_tint_file();
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(st) {
        let tmp = file.with_extension("tmp");
        if fs::write(&tmp, format!("{json}\n")).is_ok() {
            let _ = fs::rename(&tmp, &file);
        }
    }
}

fn hsl_to_rgb_u8(h_deg: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = h_deg.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s <= 1e-6 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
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
    let r = (hue2rgb(h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (hue2rgb(h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue2rgb(h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    (r, g, b)
}

fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let b = hex.as_bytes();
    if b.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let bl = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some((r, g, bl))
    } else if b.len() == 3 {
        let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
        let bl = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
        Some((r, g, bl))
    } else {
        None
    }
}

fn map_svg_hex_colors<F>(svg: &str, mut map_rgb: F) -> String
where
    F: FnMut(u8, u8, u8) -> Option<(u8, u8, u8)>,
{
    let bytes = svg.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 64);
    let mut last_copy = 0usize;
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'#' {
            i += 1;
            continue;
        }
        let prev_ok = i > 0
            && matches!(
                bytes[i - 1],
                b'"' | b'\'' | b':' | b',' | b' ' | b'\t' | b'\n' | b'\r'
            );
        if !prev_ok {
            i += 1;
            continue;
        }
        // Protect IDs / URL / href references such as url(#id), href="#id", id="deadbf"
        let prefix = &svg[..i];
        let trim_prefix = prefix.trim_end();
        let is_ref = trim_prefix.ends_with("url(")
            || prefix.ends_with("href=\"")
            || prefix.ends_with("href='")
            || prefix.ends_with("id=\"")
            || prefix.ends_with("id='");
        if is_ref {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < len && bytes[j].is_ascii_hexdigit() {
            j += 1;
        }
        let hex_len = j - (i + 1);
        let after_ok = j >= len
            || !(bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_' || bytes[j] == b'-');
        if after_ok && (hex_len == 6 || hex_len == 3) {
            if let Some((r, g, b)) = parse_hex_color(&svg[i + 1..j]) {
                if let Some((nr, ng, nb)) = map_rgb(r, g, b) {
                    out.push_str(&svg[last_copy..i]);
                    out.push_str(&format!("#{nr:02x}{ng:02x}{nb:02x}"));
                    last_copy = j;
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }

    if last_copy < len {
        out.push_str(&svg[last_copy..]);
    }
    out
}

pub fn recolor_svg_content(svg: &str, hue_deg: u16, sat_pct: u8) -> String {
    let new_h = (hue_deg % 360) as f32;
    map_svg_hex_colors(svg, |r, g, b| {
        let rf = r as f32 / 255.0;
        let gf = g as f32 / 255.0;
        let bf = b as f32 / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let l = (max + min) * 0.5;
        if l <= 0.004 || l >= 0.996 {
            return None;
        }
        let d = max - min;
        let orig_s = if d < 1e-6 {
            0.0
        } else if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let new_s = if sat_pct == 0 {
            0.0
        } else {
            let target_s = (sat_pct as f32 / 100.0).clamp(0.0, 1.0);
            let mid_curve = (1.0 - (2.0 * l - 1.0).abs()).clamp(0.0, 1.0).powf(0.65);
            let base_chroma = (orig_s * 1.15).max(0.32 * mid_curve);
            (base_chroma * (target_s / 0.65)).clamp(0.0, 0.88)
        };
        Some(hsl_to_rgb_u8(new_h, new_s, l))
    })
}

pub fn build_tinted_svg(source_svg: &str, hue_deg: u16, sat_pct: u8) -> Option<String> {
    let p = Path::new(source_svg);
    if !p.is_file() {
        return None;
    }
    let meta = fs::metadata(p).ok()?;
    let mtime_ns = meta.mtime() as i128 * 1_000_000_000 + meta.mtime_nsec() as i128;
    let key = format!("{source_svg}:{mtime_ns}:{}:{hue_deg}:{sat_pct}", meta.size());
    let digest = Sha256::digest(key.as_bytes());
    let hex: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
    let cache_dir = home_dir().join(".cache/mango-menu/svg-tinted");
    let target = cache_dir.join(format!("{hex}.svg"));
    if !target.is_file() {
        let raw = fs::read_to_string(p).ok()?;
        let recolored = recolor_svg_content(&raw, hue_deg, sat_pct);
        let _ = fs::create_dir_all(&cache_dir);
        let tmp = cache_dir.join(format!("{hex}.tmp.{}", std::process::id()));
        if fs::write(&tmp, recolored).is_ok() {
            let _ = fs::rename(&tmp, &target);
        } else {
            return None;
        }
    }
    Some(
        fs::canonicalize(&target)
            .unwrap_or(target)
            .to_string_lossy()
            .to_string(),
    )
}

pub fn load_wallpaper_dynamic_image(
    src_path: &str,
    max_w: u32,
    max_h: u32,
) -> Option<image::DynamicImage> {
    let p = Path::new(src_path);
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    if ext == "svg" || ext == "svgz" {
        let bytes = fs::read(p).ok()?;
        let mut opt = resvg::usvg::Options::default();
        if let Some(parent) = p.parent() {
            opt.resources_dir = Some(parent.to_path_buf());
        }
        let tree = resvg::usvg::Tree::from_data(&bytes, &opt).ok()?;
        let size = tree.size();
        let sw = size.width().max(1.0);
        let sh = size.height().max(1.0);
        let scale = (max_w.max(64) as f32 / sw).min(max_h.max(64) as f32 / sh);
        let out_w = (sw * scale).round().max(1.0) as u32;
        let out_h = (sh * scale).round().max(1.0) as u32;
        let sx = out_w as f32 / sw;
        let sy = out_h as f32 / sh;
        let mut pm = resvg::tiny_skia::Pixmap::new(out_w, out_h)?;
        let tf = resvg::tiny_skia::Transform::from_scale(sx, sy);
        resvg::render(&tree, tf, &mut pm.as_mut());
        let mut raw = pm.take();
        for ch in raw.chunks_exact_mut(4) {
            let a = ch[3] as u16;
            if a > 0 && a < 255 {
                ch[0] = ((ch[0] as u16 * 255 + a / 2) / a).min(255) as u8;
                ch[1] = ((ch[1] as u16 * 255 + a / 2) / a).min(255) as u8;
                ch[2] = ((ch[2] as u16 * 255 + a / 2) / a).min(255) as u8;
            }
        }
        let rgba = image::RgbaImage::from_raw(out_w, out_h, raw)?;
        return Some(image::DynamicImage::ImageRgba8(rgba));
    }
    image::open(src_path).ok()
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

    let img = load_wallpaper_dynamic_image(src_path, target_w.max(492), target_h.max(288))?;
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
    3500
}

fn default_bar_opacity() -> u8 {
    50
}

fn default_custom_hue() -> u16 {
    41
}

fn default_custom_sat() -> u8 {
    100
}

fn default_bar_tone() -> i8 {
    0
}

fn default_blur_strength() -> u8 {
    15
}

fn default_font_scale() -> u8 {
    100
}

fn default_dock_size() -> u8 {
    36
}

fn default_widget_opacity() -> u8 {
    10
}

fn default_widget_tone() -> i8 {
    100
}

fn default_icon_scale() -> u8 {
    100
}

fn default_app_icon_scale() -> u8 {
    110
}

fn default_font_weight() -> u16 {
    400
}

fn default_border_hue() -> u16 {
    360
}

fn default_folder_accent_hue() -> u16 {
    34
}

fn default_folder_accent_sat() -> u8 {
    78
}

fn default_widget_padding() -> u8 {
    7
}

fn default_widget_padding_v() -> u8 {
    10
}

fn default_window_gap() -> u8 {
    10
}

fn default_window_opacity() -> u8 {
    50
}

fn default_fg_main_light() -> u8 {
    100
}

fn default_fg_muted_light() -> u8 {
    74
}

fn default_border_radius() -> u8 {
    16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    Full,
    Floating,
    Dock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockIconStyle {
    Active,
    Pill,
    #[default]
    Icon,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarWidgetsConfig {
    #[serde(default = "default_true")]
    pub show_power: bool,
    #[serde(default = "default_true")]
    pub show_audio: bool,
    #[serde(default)]
    pub label_audio: bool,
    #[serde(default = "default_true")]
    pub show_network: bool,
    #[serde(default)]
    pub label_network: bool,
    #[serde(default = "default_true")]
    pub show_brightness: bool,
    #[serde(default)]
    pub label_brightness: bool,
    #[serde(default = "default_true")]
    pub show_powerprofile: bool,
    #[serde(default)]
    pub label_powerprofile: bool,
    #[serde(default = "default_true")]
    pub show_fan: bool,
    #[serde(default)]
    pub label_fan: bool,
    #[serde(default = "default_true")]
    pub show_capture: bool,
    #[serde(default = "default_true")]
    pub show_wallpaper: bool,
}

impl Default for BarWidgetsConfig {
    fn default() -> Self {
        Self {
            show_power: true,
            show_audio: true,
            label_audio: false,
            show_network: true,
            label_network: false,
            show_brightness: true,
            label_brightness: false,
            show_powerprofile: true,
            label_powerprofile: false,
            show_fan: true,
            label_fan: false,
            show_capture: true,
            show_wallpaper: true,
        }
    }
}

impl Default for BarStyle {
    fn default() -> Self {
        Self::Full
    }
}

pub fn bar_float_margin(style: BarStyle, window_gap_outer: u8) -> i32 {
    match style {
        BarStyle::Full => 0,
        BarStyle::Floating | BarStyle::Dock => (window_gap_outer.min(24) as i32).max(4),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetBgMode {
    Dark,
    Default,
    Bright,
}

impl Default for WidgetBgMode {
    fn default() -> Self {
        Self::Default
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl Default for BarEdge {
    fn default() -> Self {
        Self::Bottom
    }
}

impl BarEdge {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

pub fn bar_thickness(edge: BarEdge, dock_size: u8, _widget_padding_v: u8) -> u32 {
    let base = (dock_size.clamp(20, 36) as u32) + 13;
    if edge.is_vertical() {
        base.max(44)
    } else {
        base
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShellConfig {
    #[serde(default)]
    pub pinned_apps: Vec<String>,
    #[serde(default)]
    pub pinned_apps_by_monitor: BTreeMap<String, Vec<String>>,
    #[serde(default = "default_true")]
    pub dock_workspace_isolated: bool,
    #[serde(default)]
    pub night_light_enabled: bool,
    #[serde(default = "default_night_temp")]
    pub night_light_temp: u32,
    #[serde(default = "default_true")]
    pub tonal_from_wallpaper: bool,
    #[serde(default = "default_custom_hue")]
    pub custom_hue: u16,
    #[serde(default = "default_custom_sat")]
    pub custom_sat: u8,
    #[serde(default = "default_bar_opacity")]
    pub bar_opacity: u8,
    #[serde(default = "default_bar_tone")]
    pub bar_tone: i8,
    #[serde(default = "default_true")]
    pub blur_enabled: bool,
    #[serde(default = "default_blur_strength")]
    pub blur_strength: u8,
    #[serde(default = "default_font_scale")]
    pub font_scale: u8,
    #[serde(default = "default_dock_size")]
    pub dock_size: u8,
    #[serde(default)]
    pub bar_edge: BarEdge,
    #[serde(default)]
    pub bar_style: BarStyle,
    #[serde(default)]
    pub dock_icon_style: DockIconStyle,
    #[serde(default)]
    pub dock_icon_radius: u8,
    #[serde(default = "default_border_radius")]
    pub border_radius: u8,
    #[serde(default = "default_true")]
    pub goth_corners: bool,
    #[serde(default)]
    pub bar_auto_hide: bool,
    #[serde(default)]
    pub wallpaper_anim_enabled: bool,
    #[serde(default, skip_serializing)]
    pub calendar_ics_urls: Vec<String>,
    #[serde(default)]
    pub overlay_border: bool,
    #[serde(default)]
    pub inner_border: bool,
    #[serde(default = "default_widget_opacity")]
    pub widget_opacity: u8,
    #[serde(default, skip_serializing)]
    pub widget_bg_mode: WidgetBgMode,
    #[serde(default = "default_widget_tone")]
    pub widget_tone: i8,
    #[serde(default = "default_icon_scale")]
    pub icon_scale: u8,
    #[serde(default = "default_app_icon_scale")]
    pub app_icon_scale: u8,
    #[serde(default = "default_font_weight")]
    pub font_weight: u16,
    #[serde(default)]
    pub border_custom_color: bool,
    #[serde(default = "default_border_hue")]
    pub border_hue: u16,
    #[serde(default)]
    pub border_sat: u8,
    #[serde(default)]
    pub folder_accent_from_wallpaper: bool,
    #[serde(default = "default_true")]
    pub folder_accent_custom: bool,
    #[serde(default = "default_folder_accent_hue")]
    pub folder_accent_hue: u16,
    #[serde(default = "default_folder_accent_sat")]
    pub folder_accent_sat: u8,
    #[serde(default = "default_widget_padding")]
    pub widget_padding: u8,
    #[serde(default = "default_widget_padding_v")]
    pub widget_padding_v: u8,
    #[serde(default = "default_window_gap")]
    pub window_gap_inner: u8,
    #[serde(default = "default_window_gap")]
    pub window_gap_outer: u8,
    #[serde(default)]
    pub wallpaper_dim: u8,
    #[serde(default = "default_true")]
    pub window_blur_enabled: bool,
    #[serde(default = "default_window_opacity")]
    pub window_opacity: u8,
    #[serde(default = "default_true")]
    pub window_sync_bar: bool,
    #[serde(default = "default_true")]
    pub fg_main_custom: bool,
    #[serde(default)]
    pub fg_main_hue: u16,
    #[serde(default)]
    pub fg_main_sat: u8,
    #[serde(default = "default_fg_main_light")]
    pub fg_main_light: u8,
    #[serde(default = "default_true")]
    pub fg_muted_custom: bool,
    #[serde(default)]
    pub fg_muted_hue: u16,
    #[serde(default)]
    pub fg_muted_sat: u8,
    #[serde(default = "default_fg_muted_light")]
    pub fg_muted_light: u8,
    #[serde(default)]
    pub workspace_names: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub workspace_show_names: bool,
    #[serde(default)]
    pub workspace_show_numbers: bool,
    #[serde(default)]
    pub workspace_show_icons: bool,
    #[serde(default)]
    pub workspace_show_layout: bool,
    #[serde(default = "default_true")]
    pub workspace_show_dividers: bool,
    #[serde(default = "default_true")]
    pub apps_grid_view: bool,
    #[serde(default = "default_true")]
    pub apps_grid_labels: bool,
    #[serde(default)]
    pub auto_restore_session: bool,
    #[serde(default)]
    pub bar_widgets: BarWidgetsConfig,
}

pub fn compute_workspace_remap(orig_visible: &[i32], target_visible: &[i32]) -> BTreeMap<i32, i32> {
    let mut remap = BTreeMap::new();
    if orig_visible.len() < 2 || orig_visible.len() != target_visible.len() {
        return remap;
    }
    for (&old_tag, &new_tag) in target_visible.iter().zip(orig_visible.iter()) {
        if old_tag != new_tag {
            remap.insert(old_tag, new_tag);
        }
    }
    remap
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            pinned_apps: Vec::new(),
            pinned_apps_by_monitor: BTreeMap::new(),
            dock_workspace_isolated: true,
            night_light_enabled: false,
            night_light_temp: 3500,
            tonal_from_wallpaper: true,
            custom_hue: 41,
            custom_sat: 100,
            bar_opacity: 50,
            bar_tone: 0,
            blur_enabled: true,
            blur_strength: 15,
            font_scale: 100,
            dock_size: 36,
            bar_edge: BarEdge::Bottom,
            bar_style: BarStyle::Full,
            dock_icon_style: DockIconStyle::Icon,
            dock_icon_radius: 0,
            border_radius: 16,
            goth_corners: true,
            bar_auto_hide: false,
            wallpaper_anim_enabled: false,
            calendar_ics_urls: Vec::new(),
            overlay_border: false,
            inner_border: false,
            widget_opacity: 10,
            widget_bg_mode: WidgetBgMode::Default,
            widget_tone: 100,
            icon_scale: 100,
            app_icon_scale: 110,
            font_weight: 400,
            border_custom_color: false,
            border_hue: 360,
            border_sat: 0,
            folder_accent_from_wallpaper: false,
            folder_accent_custom: true,
            folder_accent_hue: 34,
            folder_accent_sat: 78,
            widget_padding: 7,
            widget_padding_v: 10,
            window_gap_inner: 10,
            window_gap_outer: 10,
            wallpaper_dim: 0,
            window_blur_enabled: true,
            window_opacity: 50,
            window_sync_bar: true,
            fg_main_custom: true,
            fg_main_hue: 0,
            fg_main_sat: 0,
            fg_main_light: 100,
            fg_muted_custom: true,
            fg_muted_hue: 0,
            fg_muted_sat: 0,
            fg_muted_light: 74,
            workspace_names: BTreeMap::new(),
            workspace_show_names: true,
            workspace_show_numbers: false,
            workspace_show_icons: false,
            workspace_show_layout: false,
            workspace_show_dividers: true,
            apps_grid_view: true,
            apps_grid_labels: true,
            auto_restore_session: false,
            bar_widgets: BarWidgetsConfig::default(),
        }
    }
}

impl ShellConfig {
    pub fn reset_design_to_default(&mut self) {
        let mut def = Self::default();
        def.pinned_apps = std::mem::take(&mut self.pinned_apps);
        def.pinned_apps_by_monitor = std::mem::take(&mut self.pinned_apps_by_monitor);
        def.dock_workspace_isolated = self.dock_workspace_isolated;
        def.night_light_enabled = self.night_light_enabled;
        def.night_light_temp = self.night_light_temp;
        def.calendar_ics_urls = std::mem::take(&mut self.calendar_ics_urls);
        def.workspace_names = std::mem::take(&mut self.workspace_names);
        def.auto_restore_session = self.auto_restore_session;
        *self = def;
    }

    pub fn workspace_name(&self, connector: &str, tag: i32) -> Option<&str> {
        if !connector.is_empty() {
            let key = format!("{connector}:{tag}");
            if let Some(val) = self.workspace_names.get(&key) {
                let tr = val.trim();
                if !tr.is_empty() {
                    return Some(tr);
                }
            }
        }
        let fallback = tag.to_string();
        if let Some(val) = self.workspace_names.get(&fallback) {
            let tr = val.trim();
            if !tr.is_empty() {
                return Some(tr);
            }
        }
        None
    }

    pub fn set_workspace_name(&mut self, connector: &str, tag: i32, name: &str) {
        let key = if connector.is_empty() {
            tag.to_string()
        } else {
            format!("{connector}:{tag}")
        };
        let clean: String = name.trim().chars().take(16).collect();
        let clean = clean.trim().to_string();
        if clean.is_empty() {
            self.workspace_names.remove(&key);
        } else {
            self.workspace_names.insert(key, clean);
        }
    }

    pub fn remap_workspace_names(&mut self, connector: &str, remap: &BTreeMap<i32, i32>) {
        if remap.is_empty() {
            return;
        }
        let snapshot: Vec<(i32, Option<String>)> = remap
            .iter()
            .map(|(&old_tag, &new_tag)| {
                (new_tag, self.workspace_name(connector, old_tag).map(str::to_string))
            })
            .collect();
        for (new_tag, old_name) in snapshot {
            self.set_workspace_name(connector, new_tag, old_name.as_deref().unwrap_or(""));
        }
    }

    pub fn pinned_for_monitor(&self, connector: &str) -> &[String] {
        if !connector.is_empty() {
            if let Some(list) = self.pinned_apps_by_monitor.get(connector) {
                return list.as_slice();
            }
        }
        self.pinned_apps.as_slice()
    }

    pub fn pinned_for_monitor_mut(&mut self, connector: &str) -> &mut Vec<String> {
        if connector.is_empty() {
            return &mut self.pinned_apps;
        }
        self.pinned_apps_by_monitor
            .entry(connector.to_string())
            .or_insert_with(|| self.pinned_apps.clone())
    }

    pub fn is_pinned_on_monitor(&self, connector: &str, did: &str) -> bool {
        self.pinned_for_monitor(connector)
            .iter()
            .any(|p| p.eq_ignore_ascii_case(did))
    }

    pub fn is_default_design(&self) -> bool {
        let d = Self::default();
        self.tonal_from_wallpaper == d.tonal_from_wallpaper
            && (self.tonal_from_wallpaper
                || (self.custom_hue == d.custom_hue && self.custom_sat == d.custom_sat))
            && self.bar_opacity == d.bar_opacity
            && self.bar_tone == d.bar_tone
            && self.blur_enabled == d.blur_enabled
            && self.blur_strength == d.blur_strength
            && self.font_scale == d.font_scale
            && self.dock_size == d.dock_size
            && self.bar_edge == d.bar_edge
            && self.bar_style == d.bar_style
            && self.dock_icon_style == d.dock_icon_style
            && self.dock_icon_radius == d.dock_icon_radius
            && self.border_radius == d.border_radius
            && self.goth_corners == d.goth_corners
            && self.bar_auto_hide == d.bar_auto_hide
            && self.wallpaper_anim_enabled == d.wallpaper_anim_enabled
            && self.overlay_border == d.overlay_border
            && self.inner_border == d.inner_border
            && self.widget_opacity == d.widget_opacity
            && self.widget_tone == d.widget_tone
            && self.icon_scale == d.icon_scale
            && self.app_icon_scale == d.app_icon_scale
            && self.font_weight == d.font_weight
            && self.border_custom_color == d.border_custom_color
            && (!self.border_custom_color
                || (self.border_hue == d.border_hue && self.border_sat == d.border_sat))
            && self.folder_accent_from_wallpaper == d.folder_accent_from_wallpaper
            && self.folder_accent_custom == d.folder_accent_custom
            && (!self.folder_accent_custom
                || self.folder_accent_from_wallpaper
                || (self.folder_accent_hue == d.folder_accent_hue
                    && self.folder_accent_sat == d.folder_accent_sat))
            && self.widget_padding == d.widget_padding
            && self.widget_padding_v == d.widget_padding_v
            && self.window_gap_inner == d.window_gap_inner
            && self.window_gap_outer == d.window_gap_outer
            && self.wallpaper_dim == d.wallpaper_dim
            && self.window_sync_bar == d.window_sync_bar
            && (self.window_sync_bar
                || (self.window_blur_enabled == d.window_blur_enabled
                    && self.window_opacity == d.window_opacity))
            && self.fg_main_custom == d.fg_main_custom
            && (!self.fg_main_custom
                || (self.fg_main_hue == d.fg_main_hue
                    && self.fg_main_sat == d.fg_main_sat
                    && self.fg_main_light == d.fg_main_light))
            && self.fg_muted_custom == d.fg_muted_custom
            && (!self.fg_muted_custom
                || (self.fg_muted_hue == d.fg_muted_hue
                    && self.fg_muted_sat == d.fg_muted_sat
                    && self.fg_muted_light == d.fg_muted_light))
            && self.workspace_show_names == d.workspace_show_names
            && self.workspace_show_numbers == d.workspace_show_numbers
            && self.workspace_show_icons == d.workspace_show_icons
            && self.workspace_show_layout == d.workspace_show_layout
            && self.workspace_show_dividers == d.workspace_show_dividers
            && self.apps_grid_view == d.apps_grid_view
            && self.apps_grid_labels == d.apps_grid_labels
            && self.bar_widgets == d.bar_widgets
    }
}

pub fn read_clipboard_text() -> Option<String> {
    let raw = run_capture("wl-paste", &["--no-newline"])
        .or_else(|| run_capture("wl-paste", &[]))?;
    let t = raw.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

pub fn set_wallpaper_theme_enabled(enabled: bool, current_wp: &str) {
    let flag = home_dir().join(".config/mango/disable-wallpaper-theme");
    if enabled {
        let _ = fs::remove_file(&flag);
        if !current_wp.is_empty() && Path::new(current_wp).is_file() {
            let script = script_path("wallpaper-theme.py");
            spawn_detached(&script, &["apply", current_wp]);
        }
    } else {
        let _ = fs::write(&flag, "disabled\n");
    }
}

static MANGO_CONF_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn apply_mango_window_style(
    blur_enabled: bool,
    blur_strength: u8,
    sync_border: bool,
    border_on: bool,
    border_rgba: [u8; 4],
    focus_rgba: [u8; 4],
) {
    let _guard = MANGO_CONF_LOCK.get_or_init(|| Mutex::new(())).lock();
    let cfg_path = home_dir().join(".config/mango/config.conf");
    let Ok(raw) = fs::read_to_string(&cfg_path) else {
        return;
    };
    let s = blur_strength.clamp(1, 15);
    // Keep scenefx Kawase passes/radius bounded while delivering silky window blur (bar uses native blur)
    let (passes, radius) = match s {
        1..=2 => (1u8, 2u8),
        3..=5 => (2, 3),
        6..=8 => (2, 4),
        9..=11 => (3, 5),
        12..=14 => (3, 6),
        _ => (4, 6),
    };
    let b_val = if blur_enabled { "1" } else { "0" };
    let border_px = if border_on { "1" } else { "0" };
    let (border_hex, focus_hex) = if border_on {
        (
            format!(
                "0x{:02x}{:02x}{:02x}{:02x}",
                border_rgba[0], border_rgba[1], border_rgba[2], border_rgba[3]
            ),
            format!(
                "0x{:02x}{:02x}{:02x}{:02x}",
                focus_rgba[0], focus_rgba[1], focus_rgba[2], focus_rgba[3]
            ),
        )
    } else {
        ("0x00000000".to_string(), "0x00000000".to_string())
    };

    let mut out = String::with_capacity(raw.len() + 32);
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("blur=") {
            out.push_str(&format!("blur={b_val}\n"));
        } else if t.starts_with("blur_layer=") {
            out.push_str(&format!("blur_layer={b_val}\n"));
        } else if t.starts_with("unfocused_opacity=") {
            out.push_str("unfocused_opacity=1.0\n");
        } else if t.starts_with("blur_params_radius") {
            out.push_str(&format!("blur_params_radius = {radius}\n"));
        } else if t.starts_with("blur_params_num_passes") {
            out.push_str(&format!("blur_params_num_passes = {passes}\n"));
        } else if sync_border && t.starts_with("border_px=") {
            out.push_str(&format!("border_px={border_px}\n"));
        } else if sync_border && t.starts_with("border_color=") {
            out.push_str(&format!("border_color={border_hex}\n"));
        } else if sync_border && t.starts_with("focus_color=") {
            out.push_str(&format!("focus_color={focus_hex}\n"));
        } else if (t.contains("layer_name:^mango-bar$") || t.contains("layer_name:^mango-menu$"))
            && t.contains("no_blur:0")
        {
            out.push_str(&line.replace("no_blur:0", "no_blur:1"));
            out.push('\n');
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
    if out == norm_raw {
        return;
    }
    let tmp = cfg_path.with_extension("conf.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &cfg_path);
        mmsg_dispatch_sync(&["reload_config"]);
    }
}

fn recolor_folder_accent_pixel(r: u8, g: u8, b: u8, hue: u16, sat: u8) -> (u8, u8, u8) {
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    let (_, l, s) = crate::theme::rgb_to_hls(crate::theme::Rgba::new(r, g, b, 255));
    if s <= 0.12 || chroma <= 18 {
        return (r, g, b);
    }
    let out = if sat <= 2 {
        let new_l = if hue >= 180 {
            (l * 1.18).clamp(0.0, 0.84)
        } else {
            (l * 0.62).clamp(0.16, 1.0)
        };
        crate::theme::hls_to_rgba(0.0, new_l, 0.0, 255)
    } else {
        let new_h = (hue % 360) as f32;
        let new_s = (s * (sat as f32 / 75.0)).clamp(0.0, 1.0);
        crate::theme::hls_to_rgba(new_h, l, new_s, 255)
    };
    (out.r, out.g, out.b)
}

fn collect_places_icon_files(dir: &Path, theme_root: &Path, in_places: bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if meta.is_dir() {
            if name == "symbolic" {
                continue;
            }
            collect_places_icon_files(&path, theme_root, in_places || name == "places", out);
        } else if meta.is_file() && in_places {
            let low = name.to_ascii_lowercase();
            if low.ends_with(".png") || low.ends_with(".svg") {
                if let Ok(rel) = path.strip_prefix(theme_root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
}

pub fn recolor_folder_svg(raw: &str, hue: u16, sat: u8) -> String {
    map_svg_hex_colors(raw, |r, g, b| {
        let (nr, ng, nb) = recolor_folder_accent_pixel(r, g, b, hue, sat);
        if (nr, ng, nb) == (r, g, b) {
            None
        } else {
            Some((nr, ng, nb))
        }
    })
}

static LAST_APPLIED_FOLDER_ACCENT: OnceLock<Mutex<Option<(bool, u16, u8)>>> = OnceLock::new();

pub fn apply_folder_accent_theme(custom: bool, hue: u16, sat: u8) -> bool {
    let _guard = MANGO_CONF_LOCK.get_or_init(|| Mutex::new(())).lock();
    let last_lock = LAST_APPLIED_FOLDER_ACCENT.get_or_init(|| Mutex::new(None));
    if let Ok(last) = last_lock.lock() {
        if *last == Some((custom, hue, sat)) {
            return false;
        }
    }
    let theme_name = crate::icons::detect_icon_theme();
    let icons_base = home_dir().join(".local/share/icons");
    let theme_dir = icons_base.join(&theme_name);
    if !theme_dir.is_dir() {
        return false;
    }
    let backup_dir = icons_base.join(format!(".{theme_name}-places-orig"));
    if !custom && !backup_dir.is_dir() {
        return false;
    }

    let mut rel_files = Vec::new();
    collect_places_icon_files(&theme_dir, &theme_dir, false, &mut rel_files);
    for extra_rel in [
        "apps/scalable/file-manager.svg",
        "apps/22/system-file-manager.svg",
        "apps/scalable/nautilus.svg",
        "apps/scalable/system-file-manager.svg",
    ] {
        let p = theme_dir.join(extra_rel);
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if meta.is_file() && !meta.file_type().is_symlink() {
                rel_files.push(PathBuf::from(extra_rel));
            }
        }
    }
    if rel_files.is_empty() {
        return false;
    }

    let mut touched = 0usize;
    for rel in &rel_files {
        let live_path = theme_dir.join(rel);
        let orig_path = backup_dir.join(rel);
        if !orig_path.is_file() {
            if let Some(parent) = orig_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(&live_path, &orig_path).is_err() {
                continue;
            }
        }
        let low = rel.to_string_lossy().to_ascii_lowercase();
        if !custom {
            if fs::copy(&orig_path, &live_path).is_ok() {
                touched += 1;
            }
        } else if low.ends_with(".png") {
            let Ok(img) = image::open(&orig_path) else {
                continue;
            };
            let mut rgba = img.to_rgba8();
            for px in rgba.pixels_mut() {
                if px[3] > 0 {
                    let (nr, ng, nb) = recolor_folder_accent_pixel(px[0], px[1], px[2], hue, sat);
                    px[0] = nr;
                    px[1] = ng;
                    px[2] = nb;
                }
            }
            if rgba.save_with_format(&live_path, image::ImageFormat::Png).is_ok() {
                touched += 1;
            }
        } else if low.ends_with(".svg") {
            let Ok(raw) = fs::read_to_string(&orig_path) else {
                continue;
            };
            let updated = recolor_folder_svg(&raw, hue, sat);
            if fs::write(&live_path, updated).is_ok() {
                touched += 1;
            }
        }
    }

    if touched == 0 {
        return false;
    }

    let _ = Command::new("gtk-update-icon-cache")
        .args(["-f", "-t"])
        .arg(&theme_dir)
        .output();
    let _ = Command::new("gtk4-update-icon-cache")
        .args(["-f", "-t"])
        .arg(&theme_dir)
        .output();

    if theme_name != "Adwaita" {
        if let Some(cur) = run_capture("gsettings", &["get", "org.gnome.desktop.interface", "icon-theme"]) {
            let clean = cur.trim().trim_matches('\'').trim_matches('"');
            if clean == theme_name {
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "icon-theme", "Adwaita"])
                    .output();
                std::thread::sleep(std::time::Duration::from_millis(30));
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "icon-theme", &theme_name])
                    .output();
            }
        }
    }
    if let Ok(mut last) = last_lock.lock() {
        *last = Some((custom, hue, sat));
    }
    true
}

pub fn apply_mango_geometry_config(inner: u8, outer: u8, border_radius: u8) {
    let _guard = MANGO_CONF_LOCK.get_or_init(|| Mutex::new(())).lock();
    let cfg_path = home_dir().join(".config/mango/config.conf");
    let Ok(raw) = fs::read_to_string(&cfg_path) else {
        return;
    };
    let gi = inner.min(24);
    let go = outer.min(24);
    let br = border_radius.min(24);
    let mut out = String::with_capacity(raw.len() + 32);
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("gap_inner_horizontal=") {
            out.push_str(&format!("gap_inner_horizontal={gi}\n"));
        } else if t.starts_with("gap_inner_vertical=") {
            out.push_str(&format!("gap_inner_vertical={gi}\n"));
        } else if t.starts_with("gap_outer_horizontal=") {
            out.push_str(&format!("gap_outer_horizontal={go}\n"));
        } else if t.starts_with("gap_outer_vertical=") {
            out.push_str(&format!("gap_outer_vertical={go}\n"));
        } else if t.starts_with("border_radius=") {
            out.push_str(&format!("border_radius={br}\n"));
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
    if out == norm_raw {
        return;
    }
    let tmp = cfg_path.with_extension("conf.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &cfg_path);
        mmsg_dispatch_sync(&["reload_config"]);
    }
}

pub fn running_mango_supports_minimize_direction() -> bool {
    static SUPPORTS: OnceLock<bool> = OnceLock::new();
    *SUPPORTS.get_or_init(|| {
        let Some(pids) = run_capture("pgrep", &["-x", "mango"]) else {
            return false;
        };
        let Some(pid) = pids.lines().next().map(str::trim).filter(|s| !s.is_empty()) else {
            return false;
        };
        let Ok(bytes) = fs::read(format!("/proc/{pid}/exe")) else {
            return false;
        };
        bytes.windows(18).any(|w| w == b"minimize_direction")
    })
}

pub fn sync_mango_minimize_direction(edge: BarEdge) {
    if !running_mango_supports_minimize_direction() {
        return;
    }
    let dir = match edge {
        BarEdge::Top => "top",
        BarEdge::Bottom => "bottom",
        BarEdge::Left => "left",
        BarEdge::Right => "right",
    };
    let _guard = MANGO_CONF_LOCK.get_or_init(|| Mutex::new(())).lock();
    let cfg_path = home_dir().join(".config/mango/config.conf");
    let Ok(raw) = fs::read_to_string(&cfg_path) else {
        return;
    };
    let has_existing = raw
        .lines()
        .any(|l| l.trim().starts_with("minimize_direction="));
    let mut out = String::with_capacity(raw.len() + 32);
    let mut found = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("minimize_direction=") {
            if !found {
                out.push_str(&format!("minimize_direction={dir}\n"));
                found = true;
            }
        } else {
            out.push_str(line);
            out.push('\n');
            if !has_existing && !found && t.starts_with("tag_animation_direction=") {
                out.push_str(&format!("minimize_direction={dir}\n"));
                found = true;
            }
        }
    }
    if !found {
        out.push_str(&format!("minimize_direction={dir}\n"));
    }
    let norm_raw = if raw.ends_with('\n') {
        raw
    } else {
        format!("{raw}\n")
    };
    if out == norm_raw {
        return;
    }
    let tmp = cfg_path.with_extension("conf.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &cfg_path);
        mmsg_dispatch_sync(&["reload_config"]);
    }
}

pub fn list_drm_modes(connector: &str) -> Vec<(i32, i32)> {
    let mut modes = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return modes;
    };
    let suffix = format!("-{connector}");
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if !name.ends_with(&suffix) {
            continue;
        }
        let Ok(raw) = fs::read_to_string(ent.path().join("modes")) else {
            continue;
        };
        for line in raw.lines() {
            if let Some((ws, hs)) = line.trim().split_once('x') {
                if let (Ok(w), Ok(h)) = (ws.parse::<i32>(), hs.parse::<i32>()) {
                    if w > 0 && h > 0 && !modes.contains(&(w, h)) {
                        modes.push((w, h));
                    }
                }
            }
        }
    }
    modes.sort_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1)).then(b.0.cmp(&a.0)));
    modes.truncate(6);
    modes
}

fn extract_monitor_rule_name(rule_body: &str) -> Option<String> {
    for part in rule_body.split(',') {
        let p = part.trim();
        if let Some(val) = p.strip_prefix("name:") {
            let clean = val.trim().trim_start_matches('^').trim_end_matches('$');
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

pub fn parse_primary_monitor_from_conf(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            continue;
        }
        let Some(body) = t.strip_prefix("monitor_rule=") else {
            continue;
        };
        let is_primary = body.split(',').any(|p| p.trim() == "primary:1");
        if is_primary {
            if let Some(name) = extract_monitor_rule_name(body) {
                return Some(name);
            }
        }
    }
    None
}

pub fn preferred_primary_monitor_from_config() -> Option<String> {
    let raw = fs::read_to_string(home_dir().join(".config/mango/config.conf")).ok()?;
    parse_primary_monitor_from_conf(&raw)
}

pub fn read_monitor_rule_from_conf(connector: &str) -> Option<(i32, i32, f32, bool)> {
    let raw = fs::read_to_string(home_dir().join(".config/mango/config.conf")).ok()?;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            continue;
        }
        let Some(body) = t.strip_prefix("monitor_rule=") else {
            continue;
        };
        if extract_monitor_rule_name(body).as_deref() != Some(connector) {
            continue;
        }
        let mut w = 0i32;
        let mut h = 0i32;
        let mut scale = 1.0f32;
        let mut primary = false;
        for part in body.split(',') {
            let p = part.trim();
            if let Some(v) = p.strip_prefix("width:") {
                w = v.parse().unwrap_or(w);
            } else if let Some(v) = p.strip_prefix("height:") {
                h = v.parse().unwrap_or(h);
            } else if let Some(v) = p.strip_prefix("scale:") {
                scale = v.parse().unwrap_or(scale);
            } else if p == "primary:1" {
                primary = true;
            }
        }
        return Some((w, h, scale, primary));
    }
    None
}

fn format_monitor_scale(scale: f32) -> String {
    let pct = (scale * 100.0).round() as i32;
    if pct % 100 == 0 {
        format!("{}", pct / 100)
    } else if pct % 10 == 0 {
        format!("{:.1}", pct as f32 / 100.0)
    } else {
        format!("{:.2}", pct as f32 / 100.0)
    }
}

pub fn update_monitor_rule_in_conf(
    raw: &str,
    connector: &str,
    width: i32,
    height: i32,
    scale: f32,
    set_primary: bool,
) -> String {
    let scale_str = format_monitor_scale(scale.clamp(0.5, 4.0));
    let mut found = false;
    let mut out = String::with_capacity(raw.len() + 96);

    let rewrite_other = |body: &str| -> String {
        if !set_primary {
            return format!("monitor_rule={body}");
        }
        let parts: Vec<&str> = body
            .split(',')
            .map(str::trim)
            .filter(|p| !p.starts_with("primary:"))
            .collect();
        format!("monitor_rule={}", parts.join(","))
    };

    let build_target = |existing_body: Option<&str>| -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut had_name = false;
        let mut had_w = false;
        let mut had_h = false;
        let mut had_scale = false;
        let mut had_primary = false;
        if let Some(body) = existing_body {
            for p in body.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if p.starts_with("name:") {
                    had_name = true;
                    parts.push(p.to_string());
                } else if p.starts_with("width:") {
                    had_w = true;
                    parts.push(format!("width:{width}"));
                } else if p.starts_with("height:") {
                    had_h = true;
                    parts.push(format!("height:{height}"));
                } else if p.starts_with("scale:") {
                    had_scale = true;
                    parts.push(format!("scale:{scale_str}"));
                } else if p.starts_with("primary:") {
                    had_primary = true;
                    parts.push(if set_primary {
                        "primary:1".to_string()
                    } else {
                        p.to_string()
                    });
                } else {
                    parts.push(p.to_string());
                }
            }
        }
        if !had_name {
            parts.insert(0, format!("name:^{connector}$"));
        }
        if !had_w {
            parts.push(format!("width:{width}"));
        }
        if !had_h {
            parts.push(format!("height:{height}"));
        }
        if !had_scale {
            parts.push(format!("scale:{scale_str}"));
        }
        if set_primary && !had_primary {
            parts.push("primary:1".to_string());
        }
        format!("monitor_rule={}", parts.join(","))
    };

    let mut inserted_after_hdr = false;
    let has_any_rule = raw.lines().any(|l| {
        let t = l.trim();
        !t.starts_with('#')
            && t.strip_prefix("monitor_rule=")
                .and_then(extract_monitor_rule_name)
                .as_deref()
                == Some(connector)
    });

    for line in raw.lines() {
        let t = line.trim();
        if !t.starts_with('#') {
            if let Some(body) = t.strip_prefix("monitor_rule=") {
                if extract_monitor_rule_name(body).as_deref() == Some(connector) {
                    if !found {
                        out.push_str(&build_target(Some(body)));
                        out.push('\n');
                        found = true;
                    }
                    continue;
                }
                out.push_str(&rewrite_other(body));
                out.push('\n');
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        if !has_any_rule && !inserted_after_hdr && t.starts_with("# Monitors") {
            out.push_str(&build_target(None));
            out.push('\n');
            found = true;
            inserted_after_hdr = true;
        }
    }
    if !found {
        out.push_str(&build_target(None));
        out.push('\n');
    }
    out
}

pub fn apply_mango_monitor_rule(
    connector: &str,
    width: i32,
    height: i32,
    scale: f32,
    set_primary: bool,
) {
    let _guard = MANGO_CONF_LOCK.get_or_init(|| Mutex::new(())).lock();
    let cfg_path = home_dir().join(".config/mango/config.conf");
    let Ok(raw) = fs::read_to_string(&cfg_path) else {
        return;
    };
    let out = update_monitor_rule_in_conf(&raw, connector, width, height, scale, set_primary);
    let norm_raw = if raw.ends_with('\n') {
        raw
    } else {
        format!("{raw}\n")
    };
    if out == norm_raw {
        return;
    }
    let tmp = cfg_path.with_extension("conf.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &cfg_path);
        mmsg_dispatch_sync(&["reload_config"]);
    }
}

fn shell_config_path() -> PathBuf {
    home_dir().join(".config/mango/shell-config.json")
}

fn calendar_urls_path() -> PathBuf {
    home_dir().join(".config/mango/calendar-urls.local.json")
}

pub fn save_calendar_urls(urls: &[String]) {
    let p = calendar_urls_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(urls) {
        let tmp = p.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() {
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            let _ = fs::rename(&tmp, &p);
        }
    }
}

pub fn load_shell_config() -> ShellConfig {
    let mut cfg = match fs::read_to_string(shell_config_path()) {
        Ok(raw) => {
            let mut c: ShellConfig = serde_json::from_str(&raw).unwrap_or_default();
            if !raw.contains("\"widget_tone\"") {
                c.widget_tone = match c.widget_bg_mode {
                    WidgetBgMode::Dark => -35,
                    WidgetBgMode::Default => 0,
                    WidgetBgMode::Bright => 35,
                };
            }
            c
        }
        Err(_) => ShellConfig::default(),
    };

    let legacy_urls = std::mem::take(&mut cfg.calendar_ics_urls);
    if let Ok(raw_urls) = fs::read_to_string(calendar_urls_path()) {
        if let Ok(urls) = serde_json::from_str::<Vec<String>>(&raw_urls) {
            cfg.calendar_ics_urls = urls;
        }
    }

    if !legacy_urls.is_empty() {
        for url in legacy_urls {
            if !cfg.calendar_ics_urls.iter().any(|u| u == &url) {
                cfg.calendar_ics_urls.push(url);
            }
        }
        save_shell_config(&cfg);
        save_calendar_urls(&cfg.calendar_ics_urls);
    }

    cfg
}

pub fn save_shell_config(cfg: &ShellConfig) {
    let p = shell_config_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let tmp = p.with_extension("json.tmp");
        if fs::write(&tmp, &json).is_ok() {
            let _ = fs::rename(&tmp, &p);
        }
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
    pub desktop_entry: String,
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

fn current_mako_pid() -> u32 {
    run_capture("pgrep", &["-xo", "mako"])
        .and_then(|s| s.lines().next().and_then(|l| l.trim().parse::<u32>().ok()))
        .unwrap_or(0)
}

fn notif_cleared_path() -> PathBuf {
    home_dir().join(".cache/mango/notif-cleared")
}

fn read_cleared_notif_watermark() -> Option<(u32, u32)> {
    let raw = fs::read_to_string(notif_cleared_path()).ok()?;
    let mut parts = raw.split_whitespace();
    let pid = parts.next()?.parse::<u32>().ok()?;
    let max_id = parts.next()?.parse::<u32>().ok()?;
    Some((pid, max_id))
}

fn parse_mako_text(raw: &str) -> Vec<NotifItem> {
    let mut items = Vec::new();
    let mut cur: Option<NotifItem> = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("Notification ") {
            if let Some(prev) = cur.take() {
                items.push(prev);
            }
            if let Some((id_s, summary)) = rest.split_once(':') {
                let id = id_s.trim().parse::<u32>().unwrap_or(0);
                cur = Some(NotifItem {
                    id,
                    desktop_entry: String::new(),
                    app_name: String::new(),
                    summary: summary.trim().to_string(),
                });
            }
        } else if let Some(ref mut it) = cur {
            let tl = line.trim();
            if let Some(app) = tl.strip_prefix("App name:") {
                it.app_name = app.trim().to_string();
            } else if let Some(de) = tl.strip_prefix("Desktop entry:") {
                it.desktop_entry = de.trim().to_string();
            }
        }
    }
    if let Some(last) = cur {
        items.push(last);
    }
    items
}

fn all_mako_notifications() -> Vec<NotifItem> {
    let mut items = Vec::new();
    let mut seen_ids = HashSet::new();
    for args in [&["list"][..], &["history"][..]] {
        if let Some(raw) = run_capture("makoctl", args) {
            for it in parse_mako_text(&raw) {
                if it.id == 0 || seen_ids.insert(it.id) {
                    items.push(it);
                }
            }
        }
    }
    items.sort_by(|a, b| b.id.cmp(&a.id));
    items
}

pub fn list_mako_history() -> Vec<NotifItem> {
    let cur_pid = current_mako_pid();
    let cleared_max = read_cleared_notif_watermark()
        .filter(|&(saved_pid, _)| saved_pid != 0 && saved_pid == cur_pid)
        .map(|(_, max_id)| max_id);

    let mut items = all_mako_notifications();
    if let Some(max_id) = cleared_max {
        items.retain(|it| it.id > max_id);
    }
    items.truncate(20);
    items
}

pub fn dismiss_all_mako() {
    let mut max_id = all_mako_notifications()
        .into_iter()
        .map(|it| it.id)
        .max()
        .unwrap_or(0);
    let _ = run_capture("makoctl", &["dismiss", "-a", "-h"]);
    if let Some(m2) = all_mako_notifications().into_iter().map(|it| it.id).max() {
        max_id = max_id.max(m2);
    }
    let cur_pid = current_mako_pid();
    if cur_pid != 0 && max_id > 0 {
        let p = notif_cleared_path();
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = p.with_extension("tmp");
        if fs::write(&tmp, format!("{cur_pid} {max_id}\n")).is_ok() {
            let _ = fs::rename(&tmp, &p);
        }
    }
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
    let pick_dir = |primary: &str, fallback: &str| {
        let p = home.join(primary);
        if p.is_dir() { p } else { home.join(fallback) }
    };
    let roots = [
        ("Desktop", pick_dir("Desktop", "Schreibtisch")),
        ("Documents", pick_dir("Documents", "Dokumente")),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaStatus {
    pub bus_name: String,
    pub pid: Option<i32>,
    pub process_name: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
}

fn parse_instance_pid(bus_name: &str) -> Option<i32> {
    let (_, tail) = bus_name.rsplit_once(".instance")?;
    tail.parse::<i32>().ok().filter(|&p| p > 0)
}

fn list_mpris_players_with_meta() -> Vec<(String, Option<i32>, String)> {
    let Some(raw) = run_capture("busctl", &["--user", "--no-pager", "--no-legend", "list"]) else {
        return Vec::new();
    };
    let mut players = Vec::new();
    for line in raw.lines() {
        let mut cols = line.split_whitespace();
        let Some(name) = cols.next() else {
            continue;
        };
        if !name.starts_with("org.mpris.MediaPlayer2.") {
            continue;
        }
        let pid = cols
            .next()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|&p| p > 0)
            .or_else(|| parse_instance_pid(name));
        let proc_name = cols
            .next()
            .filter(|&s| s != "-")
            .unwrap_or("")
            .to_string();
        players.push((name.to_string(), pid, proc_name));
    }
    players
}

fn mpris_playback_status(bus: &str) -> String {
    let Some(raw) = run_capture(
        "busctl",
        &[
            "--user",
            "--json=short",
            "get-property",
            bus,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            "PlaybackStatus",
        ],
    ) else {
        return String::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return String::new();
    };
    val.get("data")
        .and_then(|d| d.as_str())
        .unwrap_or("")
        .to_string()
}

fn read_mpris_player_props(bus: &str) -> Option<(String, String, String)> {
    if let Some(raw) = run_capture(
        "busctl",
        &[
            "--user",
            "--json=short",
            "call",
            bus,
            "/org/mpris/MediaPlayer2",
            "org.freedesktop.DBus.Properties",
            "GetAll",
            "s",
            "org.mpris.MediaPlayer2.Player",
        ],
    ) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(props) = val
                .get("data")
                .and_then(|d| d.as_array())
                .and_then(|a| a.first())
                .and_then(|o| o.as_object())
            {
                let status = props
                    .get("PlaybackStatus")
                    .and_then(|x| x.get("data"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut title = String::new();
                let mut artist = String::new();
                if let Some(map) = props
                    .get("Metadata")
                    .and_then(|x| x.get("data"))
                    .and_then(|d| d.as_object())
                {
                    if let Some(t) = map
                        .get("xesam:title")
                        .and_then(|x| x.get("data"))
                        .and_then(|s| s.as_str())
                    {
                        title = t.trim().to_string();
                    }
                    if let Some(arr) = map
                        .get("xesam:artist")
                        .and_then(|x| x.get("data"))
                        .and_then(|a| a.as_array())
                    {
                        if let Some(a0) = arr.first().and_then(|s| s.as_str()) {
                            artist = a0.trim().to_string();
                        }
                    }
                }
                return Some((status, title, artist));
            }
        }
    }

    let st = mpris_playback_status(bus);
    if st.is_empty() {
        None
    } else {
        Some((st, String::new(), String::new()))
    }
}

pub fn read_all_media_statuses() -> Vec<MediaStatus> {
    let players = list_mpris_players_with_meta();
    let mut out = Vec::with_capacity(players.len());
    for (bus_name, pid, process_name) in players {
        let Some((st, mut title, artist)) = read_mpris_player_props(&bus_name) else {
            continue;
        };
        let playing = match st.as_str() {
            "Playing" => true,
            "Paused" => false,
            _ => continue,
        };
        if title.is_empty() && artist.is_empty() {
            if !playing {
                continue;
            }
            title = bus_name
                .trim_start_matches("org.mpris.MediaPlayer2.")
                .split('.')
                .next()
                .unwrap_or("Media")
                .to_string();
        }
        out.push(MediaStatus {
            bus_name,
            pid,
            process_name,
            playing,
            title,
            artist,
        });
    }
    out
}

pub fn is_browser_mpris(bus_name: &str) -> bool {
    let low = bus_name.to_ascii_lowercase();
    [
        "brave", "chromium", "chrome", "firefox", "zen", "vivaldi", "opera", "edge",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

pub fn match_media_player_client<'a>(
    player: &MediaStatus,
    clients: &'a [ClientInfo],
) -> Option<&'a ClientInfo> {
    let title_low = player.title.trim().to_lowercase();
    let title_match = |c: &ClientInfo| -> bool {
        !title_low.is_empty() && c.title.to_lowercase().contains(&title_low)
    };

    if let Some(pid) = player.pid.filter(|&p| p > 0) {
        if let Some(c) = clients
            .iter()
            .filter(|c| c.pid == pid)
            .max_by_key(|c| (title_match(c), c.is_focused, c.is_visible))
        {
            return Some(c);
        }
    }

    if player.title.chars().count() >= 4 {
        if let Some(c) = clients
            .iter()
            .filter(|c| title_match(c))
            .max_by_key(|c| (c.is_focused, c.is_visible))
        {
            return Some(c);
        }
    }

    let trimmed = player.bus_name.trim_start_matches("org.mpris.MediaPlayer2.");
    let without_instance = match trimmed.rsplit_once(".instance") {
        Some((head, tail)) if !tail.is_empty() && tail.chars().all(|ch| ch.is_ascii_digit()) => head,
        _ => trimmed,
    };
    let bus_short = without_instance.to_lowercase();
    let proc_low = player.process_name.to_lowercase();
    let browser = is_browser_mpris(&player.bus_name);

    clients
        .iter()
        .filter(|c| {
            let app = c.appid.to_lowercase();
            if app.is_empty() {
                return false;
            }
            app == bus_short
                || (!bus_short.is_empty() && app.ends_with(&format!(".{bus_short}")))
                || (!proc_low.is_empty()
                    && (app == proc_low || app.ends_with(&format!(".{proc_low}"))))
                || (!browser && bus_short.ends_with(&format!(".{app}")))
        })
        .max_by_key(|c| (c.is_focused, c.is_visible))
}

pub fn select_media_for_monitor<'a>(
    players: &'a [MediaStatus],
    clients: &[ClientInfo],
    connector: &str,
    last_bus_on_monitor: Option<&str>,
) -> Option<&'a MediaStatus> {
    if players.is_empty() {
        return None;
    }
    if let Some((best, _)) = players
        .iter()
        .filter_map(|p| {
            let c = match_media_player_client(p, clients)?;
            (c.monitor == connector).then_some((p, c))
        })
        .max_by_key(|(p, c)| {
            (
                p.playing,
                c.is_focused,
                c.is_visible,
                last_bus_on_monitor == Some(p.bus_name.as_str()),
                !is_browser_mpris(&p.bus_name),
            )
        })
    {
        return Some(best);
    }

    players.iter().max_by_key(|p| {
        (
            p.playing,
            last_bus_on_monitor == Some(p.bus_name.as_str()),
            !is_browser_mpris(&p.bus_name),
        )
    })
}

pub fn select_media_for_key<'a>(
    players: &'a [MediaStatus],
    clients: &[ClientInfo],
    focused_connector: Option<&str>,
    last_bus_per_mon: &std::collections::HashMap<String, String>,
) -> Option<&'a MediaStatus> {
    if players.is_empty() {
        return None;
    }
    if let Some(conn) = focused_connector {
        let last_bus = last_bus_per_mon.get(conn).map(|s| s.as_str());
        let mapped: Vec<(&MediaStatus, &ClientInfo)> = players
            .iter()
            .filter_map(|p| {
                let c = match_media_player_client(p, clients)?;
                (c.monitor == conn).then_some((p, c))
            })
            .collect();
        if let Some((p, _)) = mapped
            .iter()
            .filter(|(p, _)| p.playing)
            .max_by_key(|(p, c)| {
                (
                    c.is_focused,
                    c.is_visible,
                    last_bus == Some(p.bus_name.as_str()),
                    !is_browser_mpris(&p.bus_name),
                )
            })
        {
            return Some(*p);
        }
        if let Some((p, _)) = mapped
            .iter()
            .filter(|(_, c)| c.is_visible)
            .max_by_key(|(p, c)| {
                (
                    c.is_focused,
                    last_bus == Some(p.bus_name.as_str()),
                    !is_browser_mpris(&p.bus_name),
                )
            })
        {
            return Some(*p);
        }
    }

    if let Some(p) = players
        .iter()
        .filter(|p| p.playing)
        .max_by_key(|p| !is_browser_mpris(&p.bus_name))
    {
        return Some(p);
    }

    if let Some(conn) = focused_connector {
        let last_bus = last_bus_per_mon.get(conn).map(|s| s.as_str());
        return select_media_for_monitor(players, clients, conn, last_bus);
    }

    players
        .iter()
        .max_by_key(|p| !is_browser_mpris(&p.bus_name))
}

pub fn control_media(preferred_bus: Option<&str>, action: &str) {
    let method = match action {
        "play-pause" | "toggle" => "PlayPause",
        "play" => "Play",
        "pause" => "Pause",
        "next" => "Next",
        "prev" | "previous" => "Previous",
        "stop" => "Stop",
        _ => return,
    };

    let players: Vec<String> = list_mpris_players_with_meta()
        .into_iter()
        .map(|(b, _, _)| b)
        .collect();
    if players.is_empty() {
        return;
    }

    let target = if let Some(pref) = preferred_bus {
        if players.iter().any(|p| p == pref) {
            Some(pref.to_string())
        } else {
            None
        }
    } else {
        None
    }
    .or_else(|| {
        let mut paused = None;
        for b in &players {
            let st = mpris_playback_status(b);
            if st == "Playing" {
                return Some(b.clone());
            } else if st == "Paused" && paused.is_none() {
                paused = Some(b.clone());
            }
        }
        paused
    })
    .or_else(|| {
        players
            .iter()
            .find(|b| {
                let low = b.to_ascii_lowercase();
                !low.contains("brave") && !low.contains("chromium") && !low.contains("firefox")
            })
            .cloned()
    })
    .or_else(|| players.into_iter().next());

    if let Some(bus) = target {
        let _ = run_capture(
            "busctl",
            &[
                "--user",
                "call",
                &bus,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                method,
            ],
        );
    }
}

#[derive(Clone, Debug)]
pub struct CalendarEvent {
    pub date: NaiveDate,
    pub start_hhmm: Option<String>,
    pub end_hhmm: Option<String>,
    pub title: String,
    pub all_day: bool,
    pub url: Option<String>,
}

pub fn extract_first_url(s: &str) -> Option<String> {
    let idx = match (s.find("https://"), s.find("http://")) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    let rest = &s[idx..];
    let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    let cleaned = rest[..end].trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | '>' | ']' | '"' | '\''));
    if cleaned.len() > 8 {
        Some(cleaned.to_string())
    } else {
        None
    }
}

fn unfold_ics_lines(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = out.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        out.push(line.to_string());
    }
    out
}

fn unescape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn parse_ics_dt(val: &str) -> Option<(NaiveDate, Option<NaiveTime>, bool)> {
    let v = val.trim();
    if v.len() == 8 {
        let y: i32 = v[0..4].parse().ok()?;
        let m: u32 = v[4..6].parse().ok()?;
        let d: u32 = v[6..8].parse().ok()?;
        return Some((NaiveDate::from_ymd_opt(y, m, d)?, None, true));
    }
    if v.len() >= 15 && v.as_bytes().get(8) == Some(&b'T') {
        let y: i32 = v[0..4].parse().ok()?;
        let m: u32 = v[4..6].parse().ok()?;
        let d: u32 = v[6..8].parse().ok()?;
        let hh: u32 = v[9..11].parse().ok()?;
        let mm: u32 = v[11..13].parse().ok()?;
        let ss: u32 = v[13..15].parse().ok()?;
        let nd = NaiveDate::from_ymd_opt(y, m, d)?;
        let nt = NaiveTime::from_hms_opt(hh, mm, ss)?;
        if v.ends_with('Z') {
            let utc_dt = Utc.from_utc_datetime(&NaiveDateTime::new(nd, nt));
            let loc = utc_dt.with_timezone(&Local);
            return Some((loc.date_naive(), Some(loc.time()), false));
        }
        return Some((nd, Some(nt), false));
    }
    None
}

fn parse_rrule_weekday(tok: &str) -> Option<Weekday> {
    let clean = tok.trim_start_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
    match clean {
        "MO" => Some(Weekday::Mon),
        "TU" => Some(Weekday::Tue),
        "WE" => Some(Weekday::Wed),
        "TH" => Some(Weekday::Thu),
        "FR" => Some(Weekday::Fri),
        "SA" => Some(Weekday::Sat),
        "SU" => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_ics_events(raw: &str, win_start: NaiveDate, win_end: NaiveDate) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let lines = unfold_ics_lines(raw);

    let mut in_event = false;
    let mut summary = String::new();
    let mut dtstart_raw = String::new();
    let mut dtend_raw = String::new();
    let mut rrule_raw = String::new();
    let mut url_raw = String::new();
    let mut location_raw = String::new();
    let mut desc_raw = String::new();
    let mut exdates: HashSet<NaiveDate> = HashSet::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed == "BEGIN:VEVENT" {
            in_event = true;
            summary.clear();
            dtstart_raw.clear();
            dtend_raw.clear();
            rrule_raw.clear();
            url_raw.clear();
            location_raw.clear();
            desc_raw.clear();
            exdates.clear();
            continue;
        }
        if trimmed == "END:VEVENT" {
            if in_event && !summary.is_empty() && !dtstart_raw.is_empty() {
                if let Some((start_date, start_time, all_day)) = parse_ics_dt(&dtstart_raw) {
                    let end_parsed = parse_ics_dt(&dtend_raw);
                    let start_hhmm = start_time.map(|t| t.format("%H:%M").to_string());
                    let end_hhmm = if !all_day {
                        end_parsed.and_then(|(_, et, _)| et.map(|t| t.format("%H:%M").to_string()))
                    } else {
                        None
                    };
                    let span_days = if all_day {
                        end_parsed
                            .map(|(ed, _, _)| (ed - start_date).num_days().clamp(1, 14))
                            .unwrap_or(1)
                    } else {
                        1
                    };

                    let mut occ_starts: Vec<NaiveDate> = Vec::new();
                    if rrule_raw.is_empty() {
                        occ_starts.push(start_date);
                    } else {
                        let mut freq = "";
                        let mut interval: u32 = 1;
                        let mut count_limit: usize = 500;
                        let mut until_date = win_end;
                        let mut bydays: Vec<Weekday> = Vec::new();
                        for part in rrule_raw.split(';') {
                            if let Some((k, v)) = part.split_once('=') {
                                match k {
                                    "FREQ" => freq = v,
                                    "INTERVAL" => interval = v.parse().unwrap_or(1).max(1),
                                    "COUNT" => count_limit = v.parse().unwrap_or(500).min(1000),
                                    "UNTIL" => {
                                        if let Some((ud, _, _)) = parse_ics_dt(v) {
                                            if ud < until_date {
                                                until_date = ud;
                                            }
                                        }
                                    }
                                    "BYDAY" => {
                                        for tok in v.split(',') {
                                            if let Some(wd) = parse_rrule_weekday(tok) {
                                                bydays.push(wd);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if bydays.is_empty() {
                            bydays.push(start_date.weekday());
                        }
                        match freq {
                            "DAILY" => {
                                let mut d = start_date;
                                let mut produced = 0usize;
                                while d <= until_date && produced < count_limit {
                                    if d >= win_start {
                                        occ_starts.push(d);
                                    }
                                    produced += 1;
                                    d += chrono::Duration::days(interval as i64);
                                }
                            }
                            "WEEKLY" => {
                                let week_anchor = start_date
                                    - chrono::Duration::days(
                                        start_date.weekday().num_days_from_monday() as i64,
                                    );
                                let mut w_idx = 0i64;
                                let mut produced = 0usize;
                                loop {
                                    let mon = week_anchor
                                        + chrono::Duration::days(w_idx * 7 * (interval as i64));
                                    if mon > until_date || produced >= count_limit {
                                        break;
                                    }
                                    for off in 0..7i64 {
                                        let d = mon + chrono::Duration::days(off);
                                        if d < start_date || d > until_date {
                                            continue;
                                        }
                                        if bydays.contains(&d.weekday()) {
                                            if d >= win_start {
                                                occ_starts.push(d);
                                            }
                                            produced += 1;
                                            if produced >= count_limit {
                                                break;
                                            }
                                        }
                                    }
                                    w_idx += 1;
                                }
                            }
                            "MONTHLY" => {
                                let mut ym = start_date.year() * 12 + (start_date.month0() as i32);
                                let target_day = start_date.day();
                                let mut produced = 0usize;
                                loop {
                                    let y = ym.div_euclid(12);
                                    let m = (ym.rem_euclid(12) + 1) as u32;
                                    if let Some(d) = NaiveDate::from_ymd_opt(y, m, target_day) {
                                        if d > until_date || produced >= count_limit {
                                            break;
                                        }
                                        if d >= start_date {
                                            if d >= win_start {
                                                occ_starts.push(d);
                                            }
                                            produced += 1;
                                        }
                                    } else if NaiveDate::from_ymd_opt(y, m, 1)
                                        .map_or(true, |d| d > until_date)
                                    {
                                        break;
                                    }
                                    ym += interval as i32;
                                }
                            }
                            "YEARLY" => {
                                let mut y = start_date.year();
                                let mut produced = 0usize;
                                loop {
                                    if let Some(d) =
                                        NaiveDate::from_ymd_opt(y, start_date.month(), start_date.day())
                                    {
                                        if d > until_date || produced >= count_limit {
                                            break;
                                        }
                                        if d >= win_start {
                                            occ_starts.push(d);
                                        }
                                        produced += 1;
                                    } else if y > until_date.year() {
                                        break;
                                    }
                                    y += interval as i32;
                                }
                            }
                            _ => occ_starts.push(start_date),
                        }
                    }

                    let event_url = extract_first_url(&url_raw)
                        .or_else(|| extract_first_url(&location_raw))
                        .or_else(|| extract_first_url(&desc_raw));
                    for occ in occ_starts {
                        if exdates.contains(&occ) {
                            continue;
                        }
                        for day_off in 0..span_days {
                            let d = occ + chrono::Duration::days(day_off);
                            if d >= win_start && d <= win_end {
                                events.push(CalendarEvent {
                                    date: d,
                                    start_hhmm: if all_day { None } else { start_hhmm.clone() },
                                    end_hhmm: if all_day { None } else { end_hhmm.clone() },
                                    title: summary.clone(),
                                    all_day,
                                    url: event_url.clone(),
                                });
                            }
                        }
                    }
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((key_full, val)) = line.split_once(':') else {
            continue;
        };
        let key = key_full.split(';').next().unwrap_or(key_full);
        match key {
            "SUMMARY" => summary = unescape_ics_text(val),
            "DTSTART" => dtstart_raw = val.trim().to_string(),
            "DTEND" => dtend_raw = val.trim().to_string(),
            "RRULE" => rrule_raw = val.trim().to_string(),
            "URL" => url_raw = unescape_ics_text(val),
            "LOCATION" => location_raw = unescape_ics_text(val),
            "DESCRIPTION" => desc_raw = unescape_ics_text(val),
            "EXDATE" => {
                for tok in val.split(',') {
                    if let Some((ed, _, _)) = parse_ics_dt(tok) {
                        exdates.insert(ed);
                    }
                }
            }
            _ => {}
        }
    }
    events
}

pub fn fetch_and_parse_calendars(urls: &[String], force_refresh: bool) -> Vec<CalendarEvent> {
    let today = Local::now().date_naive();
    let win_start = today - chrono::Duration::days(45);
    let win_end = today + chrono::Duration::days(120);
    let cache_dir = home_dir().join(".cache/mango/calendar");
    let _ = fs::create_dir_all(&cache_dir);

    let mut all_events = Vec::new();
    for (idx, raw_url) in urls.iter().enumerate() {
        let u = raw_url.trim();
        if u.is_empty() {
            continue;
        }
        let raw_ics = if u.starts_with('/') || u.starts_with("~/") {
            let expanded = if let Some(rest) = u.strip_prefix("~/") {
                home_dir().join(rest)
            } else {
                PathBuf::from(u)
            };
            fs::read_to_string(expanded).ok()
        } else {
            let cache_file = cache_dir.join(format!("cal_{idx}.ics"));
            let cache_fresh = !force_refresh
                && fs::metadata(&cache_file)
                    .and_then(|m| m.modified())
                    .and_then(|t| t.elapsed().map_err(|_| std::io::Error::other("clock")))
                    .map(|el| el < std::time::Duration::from_secs(600))
                    .unwrap_or(false);
            if cache_fresh {
                fs::read_to_string(&cache_file).ok()
            } else if let Some(body) = run_capture("curl", &["-fsSL", "--max-time", "10", u]) {
                let _ = fs::write(&cache_file, &body);
                Some(body)
            } else {
                fs::read_to_string(&cache_file).ok()
            }
        };
        if let Some(txt) = raw_ics {
            all_events.extend(parse_ics_events(&txt, win_start, win_end));
        }
    }

    all_events.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| (!a.all_day).cmp(&(!b.all_day)))
            .then_with(|| a.start_hhmm.cmp(&b.start_hhmm))
            .then_with(|| a.title.cmp(&b.title))
    });
    all_events.dedup_by(|a, b| {
        a.date == b.date
            && a.all_day == b.all_day
            && a.start_hhmm == b.start_hhmm
            && a.title == b.title
    });
    all_events
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarAlert {
    pub key: String,
    pub title: String,
    pub body: String,
}

pub fn parse_gmail_unread_from_title(title: &str) -> Option<u32> {
    let low = title.to_ascii_lowercase();
    let idx = low
        .find("posteingang (")
        .map(|i| i + "posteingang (".len())
        .or_else(|| low.find("inbox (").map(|i| i + "inbox (".len()))?;
    let rest = &title[idx..];
    let end = rest.find(')')?;
    let digits: String = rest[..end].chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn parse_hhmm_minutes(hhmm: &str) -> Option<i32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let hh = h.parse::<i32>().ok()?;
    let mm = m.parse::<i32>().ok()?;
    if (0..24).contains(&hh) && (0..60).contains(&mm) {
        Some(hh * 60 + mm)
    } else {
        None
    }
}

pub fn collect_due_calendar_alerts(
    events: &[CalendarEvent],
    today: NaiveDate,
    now_mins: i32,
    already_sent: &HashSet<String>,
) -> (Vec<CalendarAlert>, bool) {
    let mut alerts = Vec::new();
    let mut has_soon = false;
    for ev in events {
        if ev.date != today || ev.all_day {
            continue;
        }
        let Some(ref start_s) = ev.start_hhmm else {
            continue;
        };
        let Some(start_mins) = parse_hhmm_minutes(start_s) else {
            continue;
        };
        let mins_until = start_mins - now_mins;
        if (0..=15).contains(&mins_until) {
            has_soon = true;
        }
        if (1..=15).contains(&mins_until) {
            let key = format!("{today}|{start_s}|{}|15m", ev.title);
            if !already_sent.contains(&key) {
                alerts.push(CalendarAlert {
                    key,
                    title: format!("Event in {mins_until} min"),
                    body: format!("{start_s} · {}", ev.title),
                });
            }
        } else if (-1..=0).contains(&mins_until) {
            let key = format!("{today}|{start_s}|{}|now", ev.title);
            if !already_sent.contains(&key) {
                alerts.push(CalendarAlert {
                    key,
                    title: "Event starting now".to_string(),
                    body: format!("{start_s} · {}", ev.title),
                });
            }
        }
    }
    (alerts, has_soon)
}

#[derive(Serialize, Deserialize)]
struct CalNotifiedState {
    date: String,
    keys: Vec<String>,
}

fn cal_notified_path() -> PathBuf {
    home_dir().join(".cache/mango/cal-notified.json")
}

pub fn load_cal_notified_keys(today: NaiveDate) -> HashSet<String> {
    let Ok(raw) = fs::read_to_string(cal_notified_path()) else {
        return HashSet::new();
    };
    let Ok(st) = serde_json::from_str::<CalNotifiedState>(&raw) else {
        return HashSet::new();
    };
    if st.date == today.format("%Y-%m-%d").to_string() {
        st.keys.into_iter().collect()
    } else {
        HashSet::new()
    }
}

pub fn save_cal_notified_keys(today: NaiveDate, keys: &HashSet<String>) {
    let p = cal_notified_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut list: Vec<String> = keys.iter().cloned().collect();
    list.sort();
    let st = CalNotifiedState {
        date: today.format("%Y-%m-%d").to_string(),
        keys: list,
    };
    if let Ok(json) = serde_json::to_string_pretty(&st) {
        let tmp = p.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &p);
        }
    }
}

pub fn send_desktop_notification(app_name: &str, icon: &str, summary: &str, body: &str) {
    spawn_detached(
        "notify-send",
        &["-a", app_name, "-i", icon, "-u", "normal", summary, body],
    );
}

pub fn has_local_mail_config() -> bool {
    config_dir().join("mail.local.json").is_file()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MailPreview {
    pub from: String,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MailCheckResult {
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub unseen: u32,
    #[serde(default, rename = "new")]
    pub new_items: Vec<MailPreview>,
}

pub fn check_local_imap_mail() -> Option<MailCheckResult> {
    if !has_local_mail_config() {
        return None;
    }
    let script = script_path("mail-check.py");
    let raw = run_capture("python3", &[&script])?;
    serde_json::from_str::<MailCheckResult>(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::{
        match_media_player_client, recolor_svg_content, select_media_for_key,
        select_media_for_monitor, split_nmcli_terse, ClientInfo, DockIconStyle, MediaStatus,
        ShellConfig,
    };
    use std::collections::HashMap;

    #[test]
    fn test_recolor_svg_preserves_ids_and_recolors() {
        let sample = r##"<svg><defs><linearGradient id="dune1"><stop stop-color="#252e3a"/><stop stop-color="#000000"/><stop stop-color="#ffffff"/></linearGradient></defs><g id="abcdef"><path d="M0 0" fill="url(#dune1)" stroke="#abc"/><use href="#foo"/></g></svg>"##;
        let green = recolor_svg_content(sample, 156, 72);
        assert!(green.contains(r##"id="dune1""##));
        assert!(green.contains(r##"id="abcdef""##));
        assert!(green.contains(r##"url(#dune1)"##));
        assert!(green.contains(r##"href="#foo""##));
        assert!(green.contains(r##"stop-color="#000000""##));
        assert!(green.contains(r##"stop-color="#ffffff""##));
        assert!(!green.contains("#252e3a"));
        assert!(!green.contains("#abc"));

        let mono = recolor_svg_content(sample, 156, 0);
        // Mono conversion sets r == g == b for #252e3a
        let pos = mono.find("stop-color=\"#").expect("stop-color present");
        let hex = &mono[pos + 13..pos + 19];
        assert_eq!(&hex[0..2], &hex[2..4]);
        assert_eq!(&hex[2..4], &hex[4..6]);
    }

    #[test]
    fn test_bar_style_and_float_margin() {
        use super::{bar_float_margin, BarStyle, ShellConfig};
        let cfg: ShellConfig = serde_json::from_str("{}").expect("default ShellConfig");
        assert_eq!(cfg.bar_style, BarStyle::Full);
        assert_eq!(cfg.border_radius, 16);
        assert!(!cfg.wallpaper_anim_enabled);
        assert_eq!(bar_float_margin(BarStyle::Full, 12), 0);
        assert_eq!(bar_float_margin(BarStyle::Floating, 0), 4);
        assert_eq!(bar_float_margin(BarStyle::Floating, 12), 12);
        assert_eq!(bar_float_margin(BarStyle::Dock, 30), 24);
    }

    #[test]
    fn test_recolor_folder_accent_pixel() {
        use super::recolor_folder_accent_pixel;
        // Neutral gray folder body must stay untouched
        assert_eq!(recolor_folder_accent_pixel(110, 110, 110, 152, 70), (110, 110, 110));
        // Saturated Yaru blue shifts to emerald green
        let (gr, gg, gb) = recolor_folder_accent_pixel(12, 110, 214, 152, 70);
        assert!(gg > gr && gg > gb, "expected green dominance, got ({gr},{gg},{gb})");
        // Monochrome graphite / silver produces r == g == b
        let (mr, mg, mb) = recolor_folder_accent_pixel(12, 110, 214, 360, 0);
        assert_eq!(mr, mg);
        assert_eq!(mg, mb);
    }

    #[test]
    fn test_recolor_folder_svg_preserves_body_and_tints_tab() {
        use super::recolor_folder_svg;
        let sample = r##"<svg><defs><linearGradient id="v1-tab"><stop offset="0" stop-color="#0056ac"/><stop offset=".5" stop-color="#0073e5"/></linearGradient><linearGradient id="v1-body"><stop offset="0" stop-color="#535863"/><stop offset="1" stop-color="#3a3e46"/></linearGradient></defs><rect fill="url(#v1-tab)"/><rect fill="url(#v1-body)"/><rect fill="#f6f8fb"/></svg>"##;
        let green = recolor_folder_svg(sample, 152, 70);
        assert!(green.contains(r##"id="v1-tab""##));
        assert!(green.contains(r##"url(#v1-tab)"##));
        assert!(green.contains("#535863"));
        assert!(green.contains("#3a3e46"));
        assert!(green.contains("#f6f8fb"));
        assert!(!green.contains("#0073e5"));
    }

    #[test]
    fn test_workspace_names_config_roundtrip() {
        use super::{DockIconStyle, ShellConfig};
        let mut cfg = ShellConfig::default();
        cfg.set_workspace_name("DP-3", 1, "  Work & Code  ");
        cfg.set_workspace_name("DP-3", 2, "VeryLongWorkspaceName12345");
        assert_eq!(cfg.workspace_name("DP-3", 1), Some("Work & Code"));
        assert_eq!(
            cfg.workspace_name("DP-3", 2).map(|s| s.chars().count()),
            Some(16)
        );
        cfg.set_workspace_name("DP-3", 1, "   ");
        assert_eq!(cfg.workspace_name("DP-3", 1), None);

        assert!(cfg.workspace_show_names);
        assert!(!cfg.workspace_show_numbers);
        assert!(!cfg.workspace_show_icons);
        assert!(!cfg.workspace_show_layout);
        assert!(cfg.workspace_show_dividers);
        assert!(cfg.apps_grid_view);
        assert!(cfg.apps_grid_labels);
        assert!(!cfg.folder_accent_from_wallpaper);
        assert_eq!(cfg.dock_icon_style, DockIconStyle::Icon);
        assert_eq!(cfg.dock_icon_radius, 0);
        cfg.workspace_show_names = false;
        cfg.workspace_show_numbers = true;
        cfg.workspace_show_icons = true;
        cfg.workspace_show_layout = true;
        cfg.workspace_show_dividers = false;
        cfg.apps_grid_view = false;
        cfg.apps_grid_labels = false;
        cfg.folder_accent_from_wallpaper = true;
        cfg.dock_icon_style = DockIconStyle::Pill;
        cfg.dock_icon_radius = 8;
        cfg.auto_restore_session = true;
        let json = serde_json::to_string(&cfg).expect("serialize ShellConfig");
        let parsed: ShellConfig = serde_json::from_str(&json).expect("deserialize ShellConfig");
        assert!(!parsed.workspace_show_names);
        assert!(parsed.workspace_show_numbers);
        assert!(parsed.workspace_show_icons);
        assert!(parsed.workspace_show_layout);
        assert!(!parsed.workspace_show_dividers);
        assert!(!parsed.apps_grid_view);
        assert!(!parsed.apps_grid_labels);
        assert!(parsed.folder_accent_from_wallpaper);
        assert_eq!(parsed.dock_icon_style, DockIconStyle::Pill);
        assert_eq!(parsed.dock_icon_radius, 8);
        assert!(parsed.auto_restore_session);
        assert_eq!(parsed.workspace_name("DP-3", 2), cfg.workspace_name("DP-3", 2));
    }

    #[test]
    fn test_workspace_remap_and_names() {
        use super::{compute_workspace_remap, ShellConfig};
        let remap = compute_workspace_remap(&[1, 2, 3, 4], &[4, 1, 2, 3]);
        assert_eq!(remap.get(&4), Some(&1));
        assert_eq!(remap.get(&1), Some(&2));
        assert_eq!(remap.get(&2), Some(&3));
        assert_eq!(remap.get(&3), Some(&4));

        let sparse = compute_workspace_remap(&[1, 3, 5], &[5, 1, 3]);
        assert_eq!(sparse.get(&5), Some(&1));
        assert_eq!(sparse.get(&1), Some(&3));
        assert_eq!(sparse.get(&3), Some(&5));

        let mut cfg = ShellConfig::default();
        cfg.set_workspace_name("DP-3", 1, "Brave");
        cfg.set_workspace_name("DP-3", 2, "Mail");
        cfg.set_workspace_name("DP-3", 4, "WA");
        cfg.remap_workspace_names("DP-3", &remap);
        assert_eq!(cfg.workspace_name("DP-3", 1), Some("WA"));
        assert_eq!(cfg.workspace_name("DP-3", 2), Some("Brave"));
        assert_eq!(cfg.workspace_name("DP-3", 3), Some("Mail"));
        assert_eq!(cfg.workspace_name("DP-3", 4), None);
    }

    #[test]
    fn test_parse_gmail_unread_from_title() {
        use super::parse_gmail_unread_from_title;
        assert_eq!(
            parse_gmail_unread_from_title("Posteingang (2.286) - user@example.com - Gmail"),
            Some(2286)
        );
        assert_eq!(
            parse_gmail_unread_from_title("Inbox (1,042) - work@example.com - Gmail"),
            Some(1042)
        );
        assert_eq!(
            parse_gmail_unread_from_title("Posteingang (7) - user@example.com - Gmail"),
            Some(7)
        );
        assert_eq!(
            parse_gmail_unread_from_title("Re: Projektplan (1) - user@example.com - Gmail"),
            None
        );
    }

    #[test]
    fn test_collect_due_calendar_alerts() {
        use super::{collect_due_calendar_alerts, CalendarEvent};
        use chrono::NaiveDate;
        use std::collections::HashSet;

        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let events = vec![
            CalendarEvent {
                date: today,
                start_hhmm: None,
                end_hhmm: None,
                title: "All Day".into(),
                all_day: true,
                url: None,
            },
            CalendarEvent {
                date: today,
                start_hhmm: Some("12:10".into()),
                end_hhmm: Some("12:40".into()),
                title: "Daily Sync".into(),
                all_day: false,
                url: None,
            },
            CalendarEvent {
                date: today,
                start_hhmm: Some("12:00".into()),
                end_hhmm: Some("12:15".into()),
                title: "Standup".into(),
                all_day: false,
                url: None,
            },
            CalendarEvent {
                date: today,
                start_hhmm: Some("14:00".into()),
                end_hhmm: Some("15:00".into()),
                title: "Later".into(),
                all_day: false,
                url: None,
            },
        ];

        let mut sent = HashSet::new();
        sent.insert("2026-12-10|12:00|Standup|now".to_string());
        let (alerts, soon) = collect_due_calendar_alerts(&events, today, 12 * 60, &sent);
        assert!(soon);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "Event in 10 min");
        assert_eq!(alerts[0].body, "12:10 · Daily Sync");

        let (later_alerts, later_soon) =
            collect_due_calendar_alerts(&events, today, 12 * 60 + 20, &sent);
        assert!(!later_soon);
        assert!(later_alerts.is_empty());
    }

    fn mk_client(
        id: i64,
        pid: i32,
        appid: &str,
        title: &str,
        monitor: &str,
        visible: bool,
        focused: bool,
    ) -> ClientInfo {
        ClientInfo {
            id,
            pid,
            title: title.to_string(),
            appid: appid.to_string(),
            monitor: monitor.to_string(),
            tags: vec![1],
            is_floating: false,
            is_minimized: false,
            is_focused: focused,
            is_urgent: false,
            is_visible: visible,
            is_fullscreen: false,
            is_maximized: false,
            is_global: false,
            x: 0,
            y: 0,
            width: 1000,
            height: 800,
        }
    }

    fn mk_media(bus: &str, pid: Option<i32>, proc_name: &str, playing: bool, title: &str) -> MediaStatus {
        MediaStatus {
            bus_name: bus.to_string(),
            pid,
            process_name: proc_name.to_string(),
            playing,
            title: title.to_string(),
            artist: String::new(),
        }
    }

    #[test]
    fn test_select_media_for_monitor_splits_youtube_and_music() {
        let yt = mk_media(
            "org.mpris.MediaPlayer2.brave.instance1654",
            Some(1654),
            "brave",
            false,
            "How Old ROMs Worked",
        );
        let cider = mk_media(
            "org.mpris.MediaPlayer2.cider",
            Some(3676),
            "Cider",
            true,
            "Midnight City",
        );
        let podcasts = mk_media(
            "org.mpris.MediaPlayer2.org.gnome.Podcasts",
            Some(3471),
            "gnome-podcasts",
            false,
            "Episode 289",
        );
        let players = vec![yt.clone(), cider.clone(), podcasts.clone()];
        let clients = vec![
            mk_client(1, 1654, "brave-www.youtube.com__-Default", "How Old ROMs Worked - YouTube", "DP-2", false, false),
            mk_client(2, 3676, "cider", "Cider", "DP-3", false, false),
            mk_client(3, 3471, "org.gnome.Podcasts", "Podcasts", "DP-3", true, false),
        ];

        assert_eq!(
            select_media_for_monitor(&players, &clients, "DP-2", None).map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.brave.instance1654")
        );
        assert_eq!(
            select_media_for_monitor(&players, &clients, "DP-3", None).map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.cider")
        );

        let paused_players = vec![yt, mk_media("org.mpris.MediaPlayer2.cider", Some(3676), "Cider", false, "Midnight City"), podcasts];
        let focused_pod_clients = vec![
            mk_client(1, 1654, "brave-www.youtube.com__-Default", "How Old ROMs Worked - YouTube", "DP-2", false, false),
            mk_client(2, 3676, "cider", "Cider", "DP-3", false, false),
            mk_client(3, 3471, "org.gnome.Podcasts", "Podcasts", "DP-3", true, true),
        ];
        assert_eq!(
            select_media_for_monitor(&paused_players, &focused_pod_clients, "DP-3", Some("org.mpris.MediaPlayer2.cider"))
                .map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.org.gnome.Podcasts")
        );

        let hidden_clients = vec![
            mk_client(2, 3676, "cider", "Cider", "DP-3", false, false),
            mk_client(3, 3471, "org.gnome.Podcasts", "Podcasts", "DP-3", false, false),
        ];
        assert_eq!(
            select_media_for_monitor(&paused_players, &hidden_clients, "DP-3", Some("org.mpris.MediaPlayer2.cider"))
                .map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.cider")
        );
    }

    #[test]
    fn test_select_media_for_monitor_multi_window_browser_title_tiebreak() {
        let yt = mk_media(
            "org.mpris.MediaPlayer2.brave.instance1654",
            Some(1654),
            "brave",
            false,
            "My Video Title",
        );
        let players = vec![yt];
        let clients = vec![
            mk_client(1, 1654, "brave-www.youtube.com__-Default", "My Video Title - YouTube", "DP-2", false, false),
            mk_client(2, 1654, "brave-mail.google.com__-Default", "Inbox - Gmail", "DP-3", true, true),
        ];
        let matched = match_media_player_client(&players[0], &clients);
        assert_eq!(matched.map(|c| c.monitor.as_str()), Some("DP-2"));
        assert_eq!(
            select_media_for_monitor(&players, &clients, "DP-2", None).map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.brave.instance1654")
        );
        // DP-3 has no local media player; graceful fallback still gives the only available player.
        assert_eq!(
            select_media_for_monitor(&players, &clients, "DP-3", None).map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.brave.instance1654")
        );
    }

    #[test]
    fn test_select_media_for_key_prefers_global_playing_over_hidden_paused() {
        let yt = mk_media(
            "org.mpris.MediaPlayer2.brave.instance1654",
            Some(1654),
            "brave",
            false,
            "Some Video",
        );
        let cider = mk_media(
            "org.mpris.MediaPlayer2.cider",
            Some(3676),
            "Cider",
            true,
            "Track 1",
        );
        let players = vec![yt, cider];
        let last_map = HashMap::new();

        // DP-2 is focused with YouTube hidden & paused while Cider plays on DP-3 -> key controls Cider.
        let clients_hidden_yt = vec![
            mk_client(1, 1654, "brave-www.youtube.com__-Default", "Some Video - YouTube", "DP-2", false, false),
            mk_client(2, 3676, "cider", "Cider", "DP-3", false, false),
        ];
        assert_eq!(
            select_media_for_key(&players, &clients_hidden_yt, Some("DP-2"), &last_map)
                .map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.cider")
        );

        // When YouTube is visible on focused DP-2, media key targets visible YouTube on DP-2.
        let clients_visible_yt = vec![
            mk_client(1, 1654, "brave-www.youtube.com__-Default", "Some Video - YouTube", "DP-2", true, false),
            mk_client(2, 3676, "cider", "Cider", "DP-3", false, false),
        ];
        assert_eq!(
            select_media_for_key(&players, &clients_visible_yt, Some("DP-2"), &last_map)
                .map(|m| m.bus_name.as_str()),
            Some("org.mpris.MediaPlayer2.brave.instance1654")
        );
    }

    #[test]
    fn test_split_nmcli_terse_escaped_colons() {
        assert_eq!(
            split_nmcli_terse("*:Cafe\\:Wifi\\\\Home:82:WPA2"),
            vec!["*", "Cafe:Wifi\\Home", "82", "WPA2"]
        );
        assert_eq!(split_nmcli_terse("eno1:ethernet:unavailable:"), vec!["eno1", "ethernet", "unavailable", ""]);
    }

    #[test]
    fn test_shell_config_defaults_and_bar_widgets() {
        let mut cfg = ShellConfig::default();
        assert!(cfg.is_default_design());
        assert!(cfg.tonal_from_wallpaper);
        assert_eq!(cfg.bar_opacity, 50);
        assert_eq!(cfg.bar_tone, 0);
        assert_eq!(cfg.dock_size, 36);
        assert_eq!(cfg.dock_icon_style, DockIconStyle::Icon);
        assert!(cfg.goth_corners);
        assert!(cfg.window_sync_bar);
        assert!(cfg.folder_accent_custom);
        assert!(!cfg.folder_accent_from_wallpaper);
        assert_eq!(cfg.folder_accent_hue, 34);
        assert_eq!(cfg.folder_accent_sat, 78);
        assert!(cfg.workspace_show_names);
        assert!(cfg.bar_widgets.show_network);
        assert!(!cfg.bar_widgets.label_audio);
        assert!(!cfg.bar_widgets.label_brightness);
        assert!(!cfg.bar_widgets.label_powerprofile);
        assert!(!cfg.bar_widgets.label_fan);
        assert!(!cfg.bar_widgets.label_network);

        // Changing custom_hue while tonal_from_wallpaper is enabled keeps design recognized as default.
        cfg.custom_hue = 210;
        assert!(cfg.is_default_design());
    }

    #[test]
    fn test_monitor_rule_parse_and_update() {
        use super::{parse_primary_monitor_from_conf, update_monitor_rule_in_conf};
        let sample = "# Monitors\n# monitor_rule=name:^HDMI-A-1$,width:1920,height:1080\nmonitor_rule=name:^DP-2$,width:3840,height:2560,refresh:60,scale:2,x:0,y:0\nmonitor_rule=name:^DP-3$,width:3840,height:2560,refresh:60,scale:2,x:1920,y:0,primary:1\n";
        assert_eq!(parse_primary_monitor_from_conf(sample).as_deref(), Some("DP-3"));

        let updated = update_monitor_rule_in_conf(sample, "DP-2", 3600, 2400, 1.5, true);
        assert!(updated.contains("monitor_rule=name:^DP-2$,width:3600,height:2400,refresh:60,scale:1.5,x:0,y:0,primary:1"));
        assert!(updated.contains("monitor_rule=name:^DP-3$,width:3840,height:2560,refresh:60,scale:2,x:1920,y:0\n"));
        assert_eq!(parse_primary_monitor_from_conf(&updated).as_deref(), Some("DP-2"));

        let single_cfg = "# Monitors\n# example\nblur=1\n";
        let added = update_monitor_rule_in_conf(single_cfg, "eDP-1", 2560, 1600, 1.25, true);
        assert!(added.contains("# Monitors\nmonitor_rule=name:^eDP-1$,width:2560,height:1600,scale:1.25,primary:1\n"));
    }
}
