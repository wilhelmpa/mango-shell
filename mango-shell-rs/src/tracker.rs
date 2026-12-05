use crate::menu::BgMessage;
use crate::system::{get_all_clients, mmsg_dispatch_sync, ClientInfo};
use calloop::channel::Sender as CalloopSender;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
struct SavedWindowState {
    is_floating: bool,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    slot_index: usize,
    peers_before: Vec<i64>,
}

#[derive(Deserialize)]
struct ClientsPayload {
    clients: Vec<ClientInfo>,
}

struct TrackerInner {
    prev_clients: Vec<ClientInfo>,
    saved_states: HashMap<i64, SavedWindowState>,
    restoring_ids: HashSet<i64>,
    batch_hiding: HashSet<i64>,
    watch_child: Option<Child>,
}

pub struct MinimizePositionTracker {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<TrackerInner>>,
    restore_lock: Arc<Mutex<()>>,
}

impl MinimizePositionTracker {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            state: Arc::new(Mutex::new(TrackerInner {
                prev_clients: Vec::new(),
                saved_states: HashMap::new(),
                restoring_ids: HashSet::new(),
                batch_hiding: HashSet::new(),
                watch_child: None,
            })),
            restore_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn record_batch_snapshot(&self, all_clients: &[ClientInfo], target_ids: &[i64]) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        for &cid in target_ids {
            let Some(c) = all_clients.iter().find(|c| c.id == cid && !c.is_minimized) else {
                continue;
            };
            let peers = tiled_peers(all_clients, &c.monitor, c.tags.first().copied());
            let slot_index = peers.iter().position(|&id| id == cid).unwrap_or(0);
            let peers_before = if peers.contains(&cid) {
                peers[..slot_index].to_vec()
            } else {
                Vec::new()
            };
            guard.saved_states.insert(
                cid,
                SavedWindowState {
                    is_floating: c.is_floating,
                    x: c.x,
                    y: c.y,
                    width: c.width,
                    height: c.height,
                    slot_index,
                    peers_before,
                },
            );
            guard.batch_hiding.insert(cid);
        }
    }

    pub fn suppress_ids(&self, ids: &[i64]) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        for &cid in ids {
            guard.restoring_ids.insert(cid);
            guard.saved_states.remove(&cid);
            guard.batch_hiding.remove(&cid);
        }
    }

    pub fn unsuppress_ids(&self, ids: &[i64]) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        for &cid in ids {
            guard.restoring_ids.remove(&cid);
        }
    }

    pub fn start(&self, bg_tx: CalloopSender<BgMessage>) {
        let stop = Arc::clone(&self.stop);
        let state = Arc::clone(&self.state);
        let restore_lock = Arc::clone(&self.restore_lock);

        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let mut child = match Command::new("mmsg")
                    .args(["watch", "all-clients"])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(c) => c,
                    Err(_) => {
                        thread::sleep(Duration::from_millis(500));
                        continue;
                    }
                };

                let stdout = child.stdout.take();
                {
                    if let Ok(mut guard) = state.lock() {
                        guard.watch_child = Some(child);
                    }
                }

                if let Some(out) = stdout {
                    let reader = BufReader::new(out);
                    for line_res in reader.lines() {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let Ok(line) = line_res else { break };
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Ok(payload) = serde_json::from_str::<ClientsPayload>(trimmed) {
                            let _ = bg_tx.send(BgMessage::ClientsUpdate(payload.clients.clone()));
                            handle_snapshot(&state, &restore_lock, payload.clients);
                        }
                    }
                }

                if let Ok(mut guard) = state.lock() {
                    if let Some(mut ch) = guard.watch_child.take() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                    }
                }

                if !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(500));
                }
            }
        });
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.state.lock() {
            if let Some(mut ch) = guard.watch_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }
}

fn tiled_peers(clients: &[ClientInfo], monitor: &str, tag: Option<i32>) -> Vec<i64> {
    clients
        .iter()
        .filter(|c| {
            let c_tag = c.tags.first().copied();
            c.monitor == monitor && c_tag == tag && !c.is_floating && !c.is_minimized
        })
        .map(|c| c.id)
        .collect()
}

fn handle_snapshot(
    state: &Arc<Mutex<TrackerInner>>,
    restore_lock: &Arc<Mutex<()>>,
    clients: Vec<ClientInfo>,
) {
    let cur_by_id: HashMap<i64, &ClientInfo> = clients.iter().map(|c| (c.id, c)).collect();
    let mut to_restore: Vec<(i64, SavedWindowState)> = Vec::new();

    {
        let Ok(mut guard) = state.lock() else {
            return;
        };
        let TrackerInner {
            prev_clients,
            saved_states,
            restoring_ids,
            batch_hiding,
            ..
        } = &mut *guard;

        let prev_by_id: HashMap<i64, &ClientInfo> =
            prev_clients.iter().map(|c| (c.id, c)).collect();

        if !prev_clients.is_empty() {
            for (&cid, cur_c) in &cur_by_id {
                let Some(prev_c) = prev_by_id.get(&cid) else {
                    continue;
                };
                if !prev_c.is_minimized && cur_c.is_minimized {
                    if batch_hiding.remove(&cid) {
                        continue;
                    }
                    let mon = prev_c.monitor.as_str();
                    let tag = prev_c.tags.first().copied();
                    let peers = tiled_peers(prev_clients, mon, tag);
                    let slot_index = peers.iter().position(|&id| id == cid).unwrap_or(0);
                    let peers_before = if peers.contains(&cid) {
                        peers[..slot_index].to_vec()
                    } else {
                        Vec::new()
                    };
                    saved_states.insert(
                        cid,
                        SavedWindowState {
                            is_floating: cur_c.is_floating,
                            x: cur_c.x,
                            y: cur_c.y,
                            width: cur_c.width,
                            height: cur_c.height,
                            slot_index,
                            peers_before,
                        },
                    );
                } else if prev_c.is_minimized && !cur_c.is_minimized {
                    if !restoring_ids.contains(&cid) {
                        if let Some(saved) = saved_states.remove(&cid) {
                            restoring_ids.insert(cid);
                            to_restore.push((cid, saved));
                        }
                    }
                }
            }
        }

        let live_ids: HashSet<i64> = cur_by_id.keys().copied().collect();
        saved_states.retain(|cid, _| live_ids.contains(cid));
        batch_hiding.retain(|cid| live_ids.contains(cid));
        *prev_clients = clients;
    }

    for (cid, saved) in to_restore {
        let state_ref = Arc::clone(state);
        let rlock = Arc::clone(restore_lock);
        thread::spawn(move || {
            restore_position(cid, saved, &state_ref, &rlock);
        });
    }
}

fn restore_position(
    cid: i64,
    saved: SavedWindowState,
    state: &Arc<Mutex<TrackerInner>>,
    restore_lock: &Arc<Mutex<()>>,
) {
    thread::sleep(Duration::from_millis(20));
    {
        let _rguard = restore_lock.lock();
        let clients = get_all_clients();
        if let Some(cur) = clients.into_iter().collect::<Vec<_>>().into_iter().find(|c| c.id == cid) {
            if !cur.is_minimized {
                if saved.is_floating {
                    let dx = saved.x - cur.x;
                    let dy = saved.y - cur.y;
                    if dx != 0 || dy != 0 {
                        mmsg_dispatch_sync(&[&format!("movewin,{dx:+},{dy:+}"), &format!("client,{cid}")]);
                    }
                    let dw = saved.width - cur.width;
                    let dh = saved.height - cur.height;
                    if dw != 0 || dh != 0 {
                        mmsg_dispatch_sync(&[&format!("resizewin,{dw:+},{dh:+}"), &format!("client,{cid}")]);
                    }
                } else if !cur.is_floating {
                    let all_clients = get_all_clients();
                    let cur_tag = cur.tags.first().copied();
                    let peers = tiled_peers(&all_clients, &cur.monitor, cur_tag);
                    if let Some(mut cur_idx) = peers.iter().position(|&id| id == cid) {
                        let target_idx = if !saved.peers_before.is_empty() {
                            let still_before = saved
                                .peers_before
                                .iter()
                                .filter(|&&pid| pid != cid && peers.contains(&pid))
                                .count();
                            if still_before == 0 && saved.slot_index > 0 && peers.len() > 1 {
                                saved.slot_index.min(peers.len() - 1)
                            } else {
                                still_before.min(peers.len() - 1)
                            }
                        } else {
                            saved.slot_index.min(peers.len() - 1)
                        };

                        let cid_arg = format!("client,{cid}");
                        while cur_idx < target_idx {
                            mmsg_dispatch_sync(&["exchange_stack_client,next", &cid_arg]);
                            cur_idx += 1;
                        }
                        while cur_idx > target_idx {
                            mmsg_dispatch_sync(&["exchange_stack_client,prev", &cid_arg]);
                            cur_idx -= 1;
                        }
                    }
                }
            }
        }
    }

    if let Ok(mut inner) = state.lock() {
        inner.restoring_ids.remove(&cid);
    }
}
