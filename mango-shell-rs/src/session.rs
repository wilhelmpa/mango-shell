use crate::system::{
    config_dir, get_all_clients, get_all_monitors, list_mango_layouts, load_desktop_apps,
    mmsg_dispatch_sync, spawn_detached, AppEntry, ClientInfo,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedTagLayout {
    pub monitor: String,
    pub tag: i32,
    pub layout: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedWindow {
    pub appid: String,
    pub exec_cmd: Vec<String>,
    pub monitor: String,
    pub tag: i32,
    pub is_floating: bool,
    pub is_maximized: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedSession {
    pub saved_at: String,
    #[serde(default)]
    pub active_tags: BTreeMap<String, i32>,
    #[serde(default)]
    pub tag_layouts: Vec<SavedTagLayout>,
    #[serde(default)]
    pub windows: Vec<SavedWindow>,
}

pub fn saved_session_path() -> PathBuf {
    config_dir().join("saved-session.json")
}

pub fn load_saved_session() -> Option<SavedSession> {
    let raw = fs::read_to_string(saved_session_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn session_summary(session: &SavedSession) -> String {
    let mons = session.active_tags.len().max(1);
    let time_part = session
        .saved_at
        .split_whitespace()
        .last()
        .unwrap_or(&session.saved_at);
    format!(
        "{} Apps · {} Monitore · {}",
        session.windows.len(),
        mons,
        time_part
    )
}

/// Split a `.desktop` `Exec=` string into argv tokens and strip freedesktop field codes (`%u`, `%F`, etc.).
pub fn strip_desktop_exec(exec_str: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = exec_str.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if !in_single => {
                if let Some(nc) = chars.next() {
                    cur.push(nc);
                }
            }
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            ch if ch.is_whitespace() && !in_single && !in_double => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            other => cur.push(other),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }

    out.into_iter()
        .filter(|tok| {
            !matches!(
                tok.as_str(),
                "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m"
            )
        })
        .collect()
}

fn should_skip_client(c: &ClientInfo) -> bool {
    if c.is_minimized || c.appid.trim().is_empty() {
        return true;
    }
    let low = c.appid.to_ascii_lowercase();
    low.contains("xdg-desktop-portal")
        || low.contains("polkit-agent")
        || low.contains("lxqt-policykit")
}

fn read_proc_cmdline(pid: i32) -> Vec<String> {
    if pid <= 0 {
        return Vec::new();
    }
    let Ok(bytes) = fs::read(format!("/proc/{pid}/cmdline")) else {
        return Vec::new();
    };
    bytes
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect()
}

fn resolve_client_exec(c: &ClientInfo, apps: &[AppEntry]) -> Vec<String> {
    let app_low = c.appid.to_ascii_lowercase();

    // Known wrapper / webapp mappings first so WebApps reopen cleanly via their desktop launcher
    if app_low.starts_with("brave-") || app_low == "brave-browser" {
        let title_low = c.title.to_ascii_lowercase();
        let webapp_hint = if app_low.contains("youtube") || title_low.contains("youtube") {
            Some("youtube-webapp")
        } else if app_low.contains("gmail") || title_low.contains("gmail") {
            Some("gmail-webapp")
        } else if app_low.contains("whatsapp") || title_low.contains("whatsapp") {
            Some("whatsapp-webapp")
        } else if app_low.contains("ava.volition.one") || title_low == "ava" {
            Some("ava-webapp")
        } else if app_low.contains("calendar") || title_low.contains("google calendar") {
            Some("google-calendar-webapp")
        } else if title_low.contains("google docs") {
            Some("google-docs-webapp")
        } else if title_low.contains("google sheets") || title_low.contains("google tabellen") {
            Some("google-sheets-webapp")
        } else if title_low.contains("google slides") || title_low.contains("google präsentationen") {
            Some("google-slides-webapp")
        } else {
            None
        };
        if let Some(hint) = webapp_hint {
            if let Some(app) = apps.iter().find(|a| a.desktop_id.eq_ignore_ascii_case(hint)) {
                let cmd = strip_desktop_exec(&app.exec_cmd);
                if !cmd.is_empty() {
                    return cmd;
                }
            }
        }
    }

    if let Some(app) = apps.iter().find(|a| {
        a.desktop_id.eq_ignore_ascii_case(&app_low)
            || (!a.wm_class_low.is_empty() && a.wm_class_low == app_low)
    }) {
        let cmd = strip_desktop_exec(&app.exec_cmd);
        if !cmd.is_empty() {
            return cmd;
        }
    }

    if let Some(short) = app_low.rsplit('.').next() {
        if let Some(app) = apps.iter().find(|a| {
            a.desktop_id
                .rsplit('.')
                .next()
                .map_or(false, |s| s.eq_ignore_ascii_case(short))
        }) {
            let cmd = strip_desktop_exec(&app.exec_cmd);
            if !cmd.is_empty() {
                return cmd;
            }
        }
    }

    read_proc_cmdline(c.pid)
}

pub fn save_current_session() -> Result<SavedSession, String> {
    let monitors = get_all_monitors();
    if monitors.is_empty() {
        return Err("Keine aktiven Monitore gefunden".into());
    }
    let layouts = list_mango_layouts();
    let sym_to_name: HashMap<String, String> = layouts
        .into_iter()
        .map(|l| (l.symbol, l.name))
        .collect();

    let mut active_tags = BTreeMap::new();
    let mut tag_layouts = Vec::new();
    for mon in &monitors {
        if let Some(active_t) = mon.tags.iter().find(|t| t.is_active) {
            active_tags.insert(mon.name.clone(), active_t.index);
        }
        for t in &mon.tags {
            let sym = if t.layout.is_empty() {
                mon.layout_symbol.as_str()
            } else {
                t.layout.as_str()
            };
            let lay_name = sym_to_name
                .get(sym)
                .cloned()
                .unwrap_or_else(|| "tile".to_string());
            if t.is_active || t.client_count > 0 || lay_name != "tile" {
                tag_layouts.push(SavedTagLayout {
                    monitor: mon.name.clone(),
                    tag: t.index,
                    layout: lay_name,
                });
            }
        }
    }

    let clients = get_all_clients();
    let apps = load_desktop_apps();
    let mut windows = Vec::new();
    for c in clients {
        if should_skip_client(&c) {
            continue;
        }
        let exec_cmd = resolve_client_exec(&c, &apps);
        if exec_cmd.is_empty() {
            continue;
        }
        let tag = c
            .tags
            .first()
            .copied()
            .or_else(|| active_tags.get(&c.monitor).copied())
            .unwrap_or(1);
        windows.push(SavedWindow {
            appid: c.appid,
            exec_cmd,
            monitor: c.monitor,
            tag,
            is_floating: c.is_floating,
            is_maximized: c.is_maximized,
            x: c.x,
            y: c.y,
            width: c.width,
            height: c.height,
        });
    }

    let session = SavedSession {
        saved_at: Local::now().format("%d.%m. %H:%M").to_string(),
        active_tags,
        tag_layouts,
        windows,
    };

    let path = saved_session_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Verzeichnis-Fehler: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(&session)
        .map_err(|e| format!("Serialisierungs-Fehler: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("Schreibfehler: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("Rename-Fehler: {e}"))?;
    Ok(session)
}

fn spawn_session_cmd(argv: &[String]) -> bool {
    let Some((prog, args)) = argv.split_first() else {
        return false;
    };
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    spawn_detached(prog, &arg_refs);
    true
}

fn place_client(cur: &ClientInfo, saved: &SavedWindow) {
    let cid_arg = format!("client,{}", cur.id);
    if cur.monitor != saved.monitor {
        mmsg_dispatch_sync(&[&format!("focusmon,{}", cur.monitor)]);
        mmsg_dispatch_sync(&[&format!("tagmon,{}", saved.monitor), &cid_arg]);
    }
    mmsg_dispatch_sync(&[&format!("focusmon,{}", saved.monitor)]);
    mmsg_dispatch_sync(&[&format!("tag,{},0", saved.tag), &cid_arg]);

    if cur.is_floating != saved.is_floating {
        mmsg_dispatch_sync(&["togglefloating", &cid_arg]);
    }
    if saved.is_floating && saved.width > 40 && saved.height > 40 {
        let updated = get_all_clients()
            .into_iter()
            .find(|c| c.id == cur.id)
            .unwrap_or_else(|| cur.clone());
        let dx = saved.x - updated.x;
        let dy = saved.y - updated.y;
        if dx != 0 || dy != 0 {
            mmsg_dispatch_sync(&[&format!("movewin,{dx:+},{dy:+}"), &cid_arg]);
        }
        let dw = saved.width - updated.width;
        let dh = saved.height - updated.height;
        if dw != 0 || dh != 0 {
            mmsg_dispatch_sync(&[&format!("resizewin,{dw:+},{dh:+}"), &cid_arg]);
        }
    } else if saved.is_maximized && !cur.is_maximized {
        mmsg_dispatch_sync(&["togglemaximized", &cid_arg]);
    }
}

pub fn restore_saved_session_async() {
    let Some(session) = load_saved_session() else {
        return;
    };
    thread::spawn(move || {
        // Phase A: restore layout per saved monitor+tag
        for tl in &session.tag_layouts {
            mmsg_dispatch_sync(&[&format!("focusmon,{}", tl.monitor)]);
            mmsg_dispatch_sync(&[&format!("view,{},0", tl.tag)]);
            mmsg_dispatch_sync(&[&format!("setlayout,{}", tl.layout)]);
        }

        // Phase B: place matching already-open clients or spawn missing ones
        let mut used_ids: HashSet<i64> = HashSet::new();
        for sw in &session.windows {
            let current = get_all_clients();
            if let Some(existing) = current
                .iter()
                .find(|c| !used_ids.contains(&c.id) && c.appid.eq_ignore_ascii_case(&sw.appid))
            {
                used_ids.insert(existing.id);
                place_client(existing, sw);
                continue;
            }

            let before_ids: HashSet<i64> = current.iter().map(|c| c.id).collect();
            mmsg_dispatch_sync(&[&format!("focusmon,{}", sw.monitor)]);
            mmsg_dispatch_sync(&[&format!("view,{},0", sw.tag)]);
            if !spawn_session_cmd(&sw.exec_cmd) {
                continue;
            }

            let deadline = Instant::now() + Duration::from_millis(4500);
            while Instant::now() < deadline {
                thread::sleep(Duration::from_millis(180));
                let after = get_all_clients();
                let found = after
                    .iter()
                    .find(|c| {
                        !used_ids.contains(&c.id)
                            && !before_ids.contains(&c.id)
                            && c.appid.eq_ignore_ascii_case(&sw.appid)
                    })
                    .or_else(|| {
                        after
                            .iter()
                            .find(|c| !used_ids.contains(&c.id) && !before_ids.contains(&c.id))
                    });
                if let Some(new_c) = found {
                    used_ids.insert(new_c.id);
                    place_client(new_c, sw);
                    break;
                }
            }
        }

        // Phase C: re-apply layouts and restore active tags per monitor
        for tl in &session.tag_layouts {
            mmsg_dispatch_sync(&[&format!("focusmon,{}", tl.monitor)]);
            mmsg_dispatch_sync(&[&format!("view,{},0", tl.tag)]);
            mmsg_dispatch_sync(&[&format!("setlayout,{}", tl.layout)]);
        }
        for (mon, tag) in &session.active_tags {
            mmsg_dispatch_sync(&[&format!("focusmon,{mon}")]);
            mmsg_dispatch_sync(&[&format!("view,{tag},0")]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{session_summary, strip_desktop_exec, SavedSession, SavedTagLayout, SavedWindow};
    use std::collections::BTreeMap;

    #[test]
    fn test_strip_desktop_exec_and_roundtrip() {
        assert_eq!(
            strip_desktop_exec(r#"env VAR=1 "/usr/bin/ghostty" --gtk-single-instance %U"#),
            vec!["env", "VAR=1", "/usr/bin/ghostty", "--gtk-single-instance"]
        );
        assert_eq!(
            strip_desktop_exec("brave-browser --app=https://example.org %u"),
            vec!["brave-browser", "--app=https://example.org"]
        );

        let mut active = BTreeMap::new();
        active.insert("DP-3".to_string(), 1);
        let sess = SavedSession {
            saved_at: "09.12. 21:30".to_string(),
            active_tags: active,
            tag_layouts: vec![SavedTagLayout {
                monitor: "DP-3".to_string(),
                tag: 1,
                layout: "scroller".to_string(),
            }],
            windows: vec![SavedWindow {
                appid: "com.mitchellh.ghostty".to_string(),
                exec_cmd: vec!["ghostty".to_string()],
                monitor: "DP-3".to_string(),
                tag: 1,
                is_floating: false,
                is_maximized: false,
                x: 1932,
                y: 12,
                width: 1896,
                height: 1213,
            }],
        };
        let json = serde_json::to_string(&sess).expect("serialize session");
        let back: SavedSession = serde_json::from_str(&json).expect("deserialize session");
        assert_eq!(back, sess);
        assert_eq!(session_summary(&back), "1 Apps · 1 Monitore · 21:30");
    }
}
