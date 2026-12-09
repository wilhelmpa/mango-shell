use crate::system::{
    config_dir, get_all_clients, get_all_monitors, home_dir, list_mango_layouts,
    load_desktop_apps, mmsg_dispatch_sync, run_capture, spawn_detached, AppEntry, ClientInfo,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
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

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '=' | '@' | '+' | ','))
    {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn join_shell_cmd(argv: &[String]) -> String {
    argv.iter()
        .map(|a| shell_quote(a))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Debug)]
struct ProcInfo {
    pid: i32,
    ppid: i32,
    argv: Vec<String>,
}

fn read_all_procs() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    for ent in entries.flatten() {
        let name = ent.file_name();
        let Ok(pid) = name.to_string_lossy().parse::<i32>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let Some(rparen) = stat.rfind(')') else {
            continue;
        };
        let rest = stat.get(rparen + 2..).unwrap_or("");
        let mut fields = rest.split_whitespace();
        let _state = fields.next();
        let Ok(ppid) = fields.next().unwrap_or("0").parse::<i32>() else {
            continue;
        };
        let argv = read_proc_cmdline(pid);
        if !argv.is_empty() {
            out.push(ProcInfo { pid, ppid, argv });
        }
    }
    out.sort_by_key(|p| p.pid);
    out
}

fn read_proc_cwd(pid: i32) -> Option<String> {
    let link = fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    let s = link.to_string_lossy().to_string();
    if s.is_empty() || s.contains(" (deleted)") {
        None
    } else {
        Some(s)
    }
}

fn exe_basename(arg0: &str) -> &str {
    let base = arg0.rsplit('/').next().unwrap_or(arg0);
    base.strip_prefix('-').unwrap_or(base)
}

fn is_shell_exe(arg0: &str) -> bool {
    matches!(
        exe_basename(arg0).to_ascii_lowercase().as_str(),
        "bash" | "zsh" | "fish" | "sh" | "dash" | "nu" | "elvish"
    )
}

fn is_terminal_appid(appid: &str) -> bool {
    let low = appid.to_ascii_lowercase();
    low.contains("ghostty")
        || low.contains("kitty")
        || low.contains("alacritty")
        || low.contains("foot")
        || low.contains("wezterm")
}

#[derive(Clone, Debug)]
struct TermShellSession {
    shell_pid: i32,
    cwd: Option<String>,
    fg_argv: Vec<String>,
}

fn unwrap_shell_command(pid: i32, procs: &[ProcInfo], depth: u8) -> Vec<String> {
    if depth > 3 {
        return Vec::new();
    }
    let Some(proc_info) = procs.iter().find(|p| p.pid == pid) else {
        return Vec::new();
    };
    if is_shell_exe(&proc_info.argv[0]) {
        // Look for an inner child process first (e.g. `bash -lc "agy ..."` -> `agy`)
        if let Some(child) = procs.iter().filter(|p| p.ppid == pid).min_by_key(|p| p.pid) {
            let inner = unwrap_shell_command(child.pid, procs, depth + 1);
            if !inner.is_empty() {
                return inner;
            }
        }
        return Vec::new();
    }
    proc_info.argv.clone()
}

fn collect_terminal_shells(term_pid: i32, procs: &[ProcInfo]) -> Vec<TermShellSession> {
    let mut shells: Vec<TermShellSession> = procs
        .iter()
        .filter(|p| p.ppid == term_pid && is_shell_exe(&p.argv[0]))
        .map(|sh| {
            let fg_argv = procs
                .iter()
                .filter(|c| c.ppid == sh.pid)
                .filter_map(|c| {
                    let unwrapped = unwrap_shell_command(c.pid, procs, 0);
                    if unwrapped.is_empty() {
                        None
                    } else {
                        Some((c.pid, unwrapped))
                    }
                })
                .min_by_key(|(pid, _)| *pid)
                .map(|(_, argv)| argv)
                .unwrap_or_default();
            TermShellSession {
                shell_pid: sh.pid,
                cwd: read_proc_cwd(sh.pid),
                fg_argv,
            }
        })
        .collect();
    shells.sort_by_key(|s| s.shell_pid);
    shells
}

fn extract_ssh_target(argv: &[String]) -> Option<String> {
    let first = argv.first()?;
    if !exe_basename(first).eq_ignore_ascii_case("ssh") {
        return None;
    }
    // Options in OpenSSH that consume a separate following argument
    const OPTS_WITH_VAL: &str = "bcDEeFIiJLlmOopQRSWw";
    let mut skip_next = false;
    let mut positional: Vec<&str> = Vec::new();
    for tok in &argv[1..] {
        if skip_next {
            skip_next = false;
            continue;
        }
        if let Some(rest) = tok.strip_prefix('-') {
            if !rest.is_empty() && rest.chars().count() == 1 && OPTS_WITH_VAL.contains(rest) {
                skip_next = true;
            }
            continue;
        }
        positional.push(tok.as_str());
    }
    positional.first().map(|s| (*s).to_string())
}

fn probe_remote_ssh_commands(host: &str) -> VecDeque<String> {
    let mut out = VecDeque::new();
    let Some(raw) = run_capture(
        "ssh",
        &[
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=2",
            host,
            "ps -eo pid,ppid,tty,args",
        ],
    ) else {
        return out;
    };

    #[derive(Clone)]
    struct RemoteProc {
        pid: i32,
        ppid: i32,
        cmd: String,
    }

    let mut list = Vec::new();
    for line in raw.lines().skip(1) {
        let trimmed = line.trim_start();
        let mut parts = trimmed.splitn(4, char::is_whitespace);
        let Some(Ok(pid)) = parts.next().map(|s| s.parse::<i32>()) else {
            continue;
        };
        let Some(Ok(ppid)) = parts.next().map(|s| s.trim_start().parse::<i32>()) else {
            continue;
        };
        let rest_after_ppid = parts.next().unwrap_or("");
        let rest_all = format!(
            "{} {}",
            rest_after_ppid,
            parts.next().unwrap_or("")
        );
        let mut tparts = rest_all.trim_start().splitn(2, char::is_whitespace);
        let tty = tparts.next().unwrap_or("");
        let cmd = tparts.next().unwrap_or("").trim().to_string();
        if !tty.starts_with("pts/") || cmd.is_empty() {
            continue;
        }
        list.push(RemoteProc { pid, ppid, cmd });
    }

    // Group shells on pts/* ordered by PID creation order (Linux recycles pts/N indices)
    let mut shells: Vec<&RemoteProc> = list
        .iter()
        .filter(|p| {
            let exe = p.cmd.split_whitespace().next().unwrap_or("");
            is_shell_exe(exe)
        })
        .collect();
    shells.sort_by_key(|s| s.pid);

    for sh in shells {
        let mut children: Vec<&RemoteProc> = list.iter().filter(|c| c.ppid == sh.pid).collect();
        children.sort_by_key(|c| c.pid);
        let fg = children
            .into_iter()
            .find(|c| {
                let exe = c.cmd.split_whitespace().next().unwrap_or("");
                let base = exe_basename(exe);
                !is_shell_exe(exe) && base != "ps" && base != "sshd"
            })
            .map(|c| c.cmd.clone())
            .unwrap_or_default();
        out.push_back(fg);
    }
    out
}

pub fn build_ghostty_restore_cmd(
    cwd: Option<&str>,
    fg_argv: &[String],
    remote_cmd: Option<&str>,
) -> Vec<String> {
    if let Some(host) = extract_ssh_target(fg_argv) {
        let qhost = shell_quote(&host);
        let script = if let Some(rcmd) = remote_cmd.map(str::trim).filter(|s| !s.is_empty()) {
            let remote_script = format!(
                "export PATH=\"$HOME/.local/bin:$HOME/bin:$PATH\"; {rcmd}; exec $SHELL -l"
            );
            let qremote = shell_quote(&remote_script);
            format!(
                "for _i in $(seq 1 25); do ssh -o BatchMode=yes -o ConnectTimeout=2 {qhost} true 2>/dev/null && break; sleep 1; done; ssh -t {qhost} {qremote}; exec bash"
            )
        } else {
            format!(
                "for _i in $(seq 1 25); do ssh -o BatchMode=yes -o ConnectTimeout=2 {qhost} true 2>/dev/null && break; sleep 1; done; ssh {qhost}; exec bash"
            )
        };
        return vec![
            "ghostty".to_string(),
            "--gtk-single-instance=false".to_string(),
            "-e".to_string(),
            "bash".to_string(),
            "-lc".to_string(),
            script,
        ];
    }

    if !fg_argv.is_empty() {
        let mut cmd = vec![
            "ghostty".to_string(),
            "--gtk-single-instance=false".to_string(),
        ];
        if let Some(dir) = cwd.filter(|d| !d.is_empty()) {
            cmd.push(format!("--working-directory={dir}"));
        }
        cmd.push("-e".to_string());
        cmd.push("bash".to_string());
        cmd.push("-lc".to_string());
        cmd.push(format!(
            "export PATH=\"$HOME/.local/bin:$HOME/bin:$PATH\"; {}; exec bash",
            join_shell_cmd(fg_argv)
        ));
        return cmd;
    }

    if let Some(dir) = cwd.filter(|d| !d.is_empty()) {
        let home_str = home_dir().to_string_lossy().to_string();
        if dir != home_str {
            return vec![
                "ghostty".to_string(),
                "--gtk-single-instance=false".to_string(),
                format!("--working-directory={dir}"),
            ];
        }
    }

    vec![
        "ghostty".to_string(),
        "--gtk-single-instance=true".to_string(),
    ]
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

    // Known webapp mappings only for Chrome/Brave app-mode IDs (never hijack normal browser searches by tab title)
    if app_low.starts_with("brave-")
        && app_low != "brave-origin"
        && app_low != "brave-browser"
    {
        let title_low = c.title.to_ascii_lowercase();
        let webapp_hint = if app_low.contains("youtube") || title_low.contains("youtube") {
            Some("youtube-webapp")
        } else if app_low.contains("gmail") || title_low.contains("gmail") {
            Some("gmail-webapp")
        } else if app_low.contains("whatsapp") || title_low.contains("whatsapp") {
            Some("whatsapp-webapp")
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

    let mut clients = get_all_clients();
    clients.retain(|c| !should_skip_client(c));
    // Stable ordering so multi-window terminals match left-to-right / creation order deterministically
    clients.sort_by(|a, b| {
        let at = a.tags.first().copied().unwrap_or(1);
        let bt = b.tags.first().copied().unwrap_or(1);
        a.monitor
            .cmp(&b.monitor)
            .then_with(|| at.cmp(&bt))
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.id.cmp(&b.id))
    });

    let all_procs = read_all_procs();
    let mut term_shells_by_pid: HashMap<i32, Vec<TermShellSession>> = HashMap::new();
    let mut remote_cmds_by_host: HashMap<String, VecDeque<String>> = HashMap::new();

    // First pass: assign the best matching shell per terminal client
    let mut assigned_term_shell: HashMap<i64, TermShellSession> = HashMap::new();
    let term_indices: Vec<usize> = clients
        .iter()
        .enumerate()
        .filter(|(_, c)| is_terminal_appid(&c.appid))
        .map(|(i, _)| i)
        .collect();

    // Pre-collect shells for every terminal PID once
    for &idx in &term_indices {
        let pid = clients[idx].pid;
        term_shells_by_pid
            .entry(pid)
            .or_insert_with(|| collect_terminal_shells(pid, &all_procs));
    }

    // Score match between window title and shell command/cwd so e.g. `agy` matches `'agy ...'` and `ssh m5` matches `'@m5:'`
    let mut used_shells: HashSet<i32> = HashSet::new();
    for pass in 0..2 {
        for &idx in &term_indices {
            let c = &clients[idx];
            if assigned_term_shell.contains_key(&c.id) {
                continue;
            }
            let Some(shells) = term_shells_by_pid.get(&c.pid) else {
                continue;
            };
            let tlow = c.title.to_ascii_lowercase();
            let chosen = if pass == 0 {
                shells.iter().find(|sh| {
                    if used_shells.contains(&sh.shell_pid) || sh.fg_argv.is_empty() {
                        return false;
                    }
                    if let Some(host) = extract_ssh_target(&sh.fg_argv) {
                        tlow.contains(&host.to_ascii_lowercase())
                    } else {
                        let base = exe_basename(&sh.fg_argv[0]).to_ascii_lowercase();
                        !base.is_empty() && tlow.contains(&base)
                    }
                })
            } else {
                shells.iter().find(|sh| !used_shells.contains(&sh.shell_pid))
            };
            if let Some(sh) = chosen {
                used_shells.insert(sh.shell_pid);
                assigned_term_shell.insert(c.id, sh.clone());
            }
        }
    }

    // Pre-assign remote SSH commands in ascending local shell_pid order so moving windows across monitors preserves pts/0 vs pts/2 mapping
    let mut assigned_pairs: Vec<(i64, String, Vec<String>, i32)> = Vec::new();
    for (&cid, sh) in &assigned_term_shell {
        if let Some(host) = extract_ssh_target(&sh.fg_argv) {
            assigned_pairs.push((cid, host, sh.fg_argv.clone(), sh.shell_pid));
        }
    }
    assigned_pairs.sort_by_key(|(_, _, _, shell_pid)| *shell_pid);
    let mut remote_cmd_for_client: HashMap<i64, String> = HashMap::new();
    for (cid, host, _, _) in assigned_pairs {
        let q = remote_cmds_by_host
            .entry(host.clone())
            .or_insert_with(|| probe_remote_ssh_commands(&host));
        if let Some(rcmd) = q.pop_front().filter(|s| !s.is_empty()) {
            remote_cmd_for_client.insert(cid, rcmd);
        }
    }

    let apps = load_desktop_apps();
    let mut windows = Vec::new();
    for c in clients {
        let exec_cmd = if is_terminal_appid(&c.appid) {
            if let Some(sh) = assigned_term_shell.get(&c.id) {
                let remote_cmd = remote_cmd_for_client.get(&c.id).map(String::as_str);
                if c.appid.to_ascii_lowercase().contains("ghostty") {
                    build_ghostty_restore_cmd(
                        sh.cwd.as_deref(),
                        &sh.fg_argv,
                        remote_cmd,
                    )
                } else {
                    resolve_client_exec(&c, &apps)
                }
            } else {
                resolve_client_exec(&c, &apps)
            }
        } else {
            resolve_client_exec(&c, &apps)
        };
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
    if cur.monitor != saved.monitor || cur.tags.as_slice() != [saved.tag] {
        mmsg_dispatch_sync(&[&format!("focusmon,{}", saved.monitor)]);
        mmsg_dispatch_sync(&[&format!("tag,{},0", saved.tag), &cid_arg]);
    }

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

        // Phase B: sort so rightmost tiled clients spawn first and leftmost (master) spawn last for new_is_master=1
        let mut ordered_windows = session.windows.clone();
        ordered_windows.sort_by_key(|w| {
            (
                w.monitor.clone(),
                w.tag,
                w.is_floating,
                Reverse(w.x),
                Reverse(w.y),
            )
        });

        let mut used_ids: HashSet<i64> = HashSet::new();
        for sw in &ordered_windows {
            let current = get_all_clients();
            let has_explicit_cmd = sw.exec_cmd.iter().any(|a| a == "-e");
            if !has_explicit_cmd {
                if let Some(existing) = current
                    .iter()
                    .find(|c| !used_ids.contains(&c.id) && c.appid.eq_ignore_ascii_case(&sw.appid))
                {
                    used_ids.insert(existing.id);
                    place_client(existing, sw);
                    continue;
                }
            }

            let before_ids: HashSet<i64> = current.iter().map(|c| c.id).collect();
            mmsg_dispatch_sync(&[&format!("focusmon,{}", sw.monitor)]);
            mmsg_dispatch_sync(&[&format!("view,{},0", sw.tag)]);
            if !spawn_session_cmd(&sw.exec_cmd) {
                continue;
            }

            let deadline = Instant::now() + Duration::from_millis(5500);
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

    #[test]
    fn test_terminal_restore_cmd_and_quoting() {
        use super::{build_ghostty_restore_cmd, join_shell_cmd, shell_quote};
        assert_eq!(shell_quote("simple-arg"), "simple-arg");
        assert_eq!(shell_quote("two words"), "'two words'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(
            join_shell_cmd(&["agy".into(), "--continue".into(), "with space".into()]),
            "agy --continue 'with space'"
        );

        let local_cmd = build_ghostty_restore_cmd(
            Some("/tmp/proj"),
            &[
                "agy".into(),
                "--dangerously-skip-permissions".into(),
                "--continue".into(),
            ],
            None,
        );
        assert_eq!(local_cmd[0], "ghostty");
        assert!(local_cmd.contains(&"--gtk-single-instance=false".to_string()));
        assert!(local_cmd.contains(&"--working-directory=/tmp/proj".to_string()));
        assert!(local_cmd.last().unwrap().contains(
            r#"export PATH="$HOME/.local/bin:$HOME/bin:$PATH"; agy --dangerously-skip-permissions --continue; exec bash"#
        ));

        let ssh_cmd = build_ghostty_restore_cmd(
            Some("/tmp"),
            &["ssh".into(), "workbox".into()],
            Some("btop"),
        );
        let script = ssh_cmd.last().unwrap();
        assert!(script.contains("ssh -o BatchMode=yes -o ConnectTimeout=2 workbox true"));
        assert!(script.contains(
            r#"ssh -t workbox 'export PATH="$HOME/.local/bin:$HOME/bin:$PATH"; btop; exec $SHELL -l'; exec bash"#
        ));
    }
}
