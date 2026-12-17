//! Live editing: several people share one scene through a room on the relay, with chat.
//!
//! Every couple of seconds the app syncs. Changes are merged per object name: whatever you
//! changed since the last sync wins on your side, everything else follows the room. Two
//! people editing the very same object at once means the later sync wins for that object.

use crate::app::Editor;
use crate::platform;
use crate::scene::Project;
use eframe::egui;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_millis(1500);
const AFTER_ERROR: Duration = Duration::from_secs(5);
/// What the relay accepts for one scene.
const MAX_SCENE: usize = 900 * 1024;

#[derive(Deserialize, Clone)]
pub struct Line {
    pub id: i64,
    pub who: String,
    pub text: String,
}

#[derive(Deserialize)]
struct Reply {
    rev: i64,
    accepted: bool,
    scene: Option<String>,
    #[serde(default)]
    chat: Vec<Line>,
    #[serde(default)]
    members: Vec<String>,
}

struct Sent {
    scene: Option<Value>,
    said: bool,
}

#[derive(Default)]
pub struct Live {
    pub active: bool,
    pub code: String,
    pub name: String,
    pub draft: String,
    pub status: String,
    pub chat: Vec<Line>,
    pub members: Vec<String>,
    pub unread: bool,
    rev: i64,
    since: i64,
    /// The scene as of the last sync; None until the room's state is known.
    base: Option<Value>,
    /// True once we know whether the room already had a scene.
    ready: bool,
    outbox: Vec<String>,
    request: Option<(Receiver<Result<String, String>>, Sent)>,
    next: Option<Instant>,
}

pub fn new_code() -> String {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    #[allow(unused_mut)]
    let mut bytes = [0u8; 16];
    #[cfg(not(target_arch = "wasm32"))]
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    if bytes == [0; 16] {
        return String::new();
    }
    bytes.iter().map(|b| LETTERS[(*b as usize) % 36] as char).collect()
}

pub fn valid_code(code: &str) -> bool {
    (12..=40).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The shared part of a project: everything but its name.
fn shared(project: &Project) -> Value {
    let mut v = serde_json::to_value(project).unwrap_or(Value::Null);
    if let Some(map) = v.as_object_mut() {
        map.remove("name");
    }
    v
}

fn by_name(v: &Value, key: &str) -> Vec<(String, Value)> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|o| (o["name"].as_str().unwrap_or("").to_string(), o.clone())).collect())
        .unwrap_or_default()
}

/// Three-way merge of two scenes that both started from `base`.
pub fn merge(base: &Value, local: &Value, server: &Value, me: &str) -> Value {
    let mut out = match server {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    };
    // Plain settings (length, looping ...): mine if I changed them, otherwise the room's.
    if let Some(l) = local.as_object() {
        for (k, v) in l {
            if !v.is_array() && base.get(k) != Some(v) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    for key in ["objects", "textures"] {
        let (b, l, s) = (by_name(base, key), by_name(local, key), by_name(server, key));
        let find = |list: &[(String, Value)], n: &str| list.iter().find(|(x, _)| x == n).map(|(_, v)| v.clone());
        let mut names: Vec<String> = s.iter().map(|(n, _)| n.clone()).collect();
        for (n, _) in l.iter().chain(b.iter()) {
            if !names.contains(n) {
                names.push(n.clone());
            }
        }
        let mut items = Vec::new();
        for n in names {
            let (bv, lv, sv) = (find(&b, &n), find(&l, &n), find(&s, &n));
            let (mine, theirs) = (lv != bv, sv != bv);
            match (mine, theirs) {
                (false, _) => items.extend(sv),
                (true, false) => items.extend(lv),
                (true, true) => match (lv, sv) {
                    // We both made something with this name: keep both.
                    (Some(mut l), Some(s)) if bv.is_none() => {
                        l["name"] = json!(format!("{n} ({me})"));
                        items.push(s);
                        items.push(l);
                    }
                    // Edits beat deletes.
                    (None, s) => items.extend(s),
                    (l, _) => items.extend(l),
                },
            }
        }
        out.insert(key.into(), Value::Array(items));
    }
    Value::Object(out)
}

/// Puts a merged scene into the project, keeping the same object selected by name.
fn apply(project: &mut Project, scene: &Value, ed: &mut Editor) -> bool {
    let Ok(mut next) = serde_json::from_value::<Project>({
        let mut v = scene.clone();
        v["name"] = json!(project.name);
        v
    }) else {
        return false;
    };
    let selected = ed.selected_name(project);
    std::mem::swap(&mut project.objects, &mut next.objects);
    std::mem::swap(&mut project.textures, &mut next.textures);
    project.length = next.length;
    project.looping = next.looping;
    ed.select_named(project, selected);
    true
}

impl Live {
    /// Use the account name in rooms, unless the player picked their own.
    pub fn use_name(&mut self, name: &str) {
        if self.name.starts_with("Player-") {
            self.name = name.chars().take(24).collect();
        }
    }

    pub fn new() -> Self {
        let tag: String = new_code().chars().take(3).collect();
        Live { name: format!("Player-{tag}"), ..Default::default() }
    }

    pub fn join(&mut self, code: String) {
        *self = Live { active: true, code, name: std::mem::take(&mut self.name), since: -1, rev: -1, status: "Connecting...".into(), ..Default::default() };
    }

    pub fn leave(&mut self) {
        let name = std::mem::take(&mut self.name);
        *self = Live { name, ..Default::default() };
    }

    pub fn say(&mut self) {
        let text = self.draft.trim().to_string();
        if !text.is_empty() {
            self.outbox.push(text);
            self.draft.clear();
            self.next = None;
        }
    }

    /// Call every frame while a project is open.
    pub fn tick(&mut self, ctx: &egui::Context, project: &mut Project, ed: &mut Editor) {
        if !self.active {
            return;
        }
        if let Some((receive, _)) = &self.request {
            match receive.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                reply => {
                    let (_, sent) = self.request.take().unwrap();
                    let parsed = reply
                        .unwrap_or_else(|_| Err("request stopped".into()))
                        .and_then(|t| serde_json::from_str::<Reply>(&t).map_err(|_| "unexpected reply".to_string()));
                    match parsed {
                        Ok(reply) => self.received(reply, sent, project, ed),
                        Err(e) => {
                            self.status = format!("Can't reach the room: {e}");
                            self.next = Some(Instant::now() + AFTER_ERROR);
                        }
                    }
                }
            }
        }
        if let Some(next) = self.next {
            let now = Instant::now();
            if now < next {
                ctx.request_repaint_after(next - now);
                return;
            }
        }
        // A scene is never pushed or replaced under someone's finger, or during Sim.
        let busy = ed.busy();
        let local = shared(project);
        let mut scene = None;
        if self.ready && !busy && self.base.as_ref() != Some(&local) {
            let text = local.to_string();
            if text.len() > MAX_SCENE {
                self.status = "The scene is over 900 KB, too big to share. Remove textures or objects.".into();
            } else {
                scene = Some(text);
            }
        }
        let say = self.outbox.first().cloned();
        let body = json!({ "rev": self.rev, "name": self.name, "since": self.since, "scene": scene, "say": say }).to_string();
        let url = format!("{}/live/{}/sync", crate::ai::SERVER, self.code);
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(platform::post_json(&url, &body));
            ctx.request_repaint();
        });
        let pushed = scene.map(|_| local);
        self.request = Some((receive, Sent { scene: pushed, said: say.is_some() }));
    }

    fn received(&mut self, reply: Reply, sent: Sent, project: &mut Project, ed: &mut Editor) {
        self.next = Some(Instant::now() + PAUSE);
        if sent.said && !self.outbox.is_empty() {
            self.outbox.remove(0);
            self.next = None;
        }
        if let Some(last) = reply.chat.last() {
            self.since = self.since.max(last.id);
            self.unread = true;
        }
        for line in reply.chat {
            if !self.chat.iter().any(|l| l.id == line.id) {
                self.chat.push(line);
            }
        }
        if self.chat.len() > 200 {
            self.chat.drain(..self.chat.len() - 200);
        }
        self.members = reply.members;
        self.status = format!("Live: {} here", self.members.len());

        if reply.accepted {
            self.rev = reply.rev;
            self.base = sent.scene.or(self.base.take());
            self.ready = true;
            return;
        }
        let busy = ed.busy();
        match reply.scene {
            // The room is new and empty: our scene becomes the room's.
            Some(text) if text.is_empty() => {
                self.rev = reply.rev;
                self.ready = true;
            }
            Some(text) if !busy => {
                let Ok(server) = serde_json::from_str::<Value>(&text) else { return };
                let local = shared(project);
                let before = project.objects.clone();
                let merged = match (&self.base, self.ready) {
                    (Some(base), true) => merge(base, &local, &server, &self.name),
                    // Joining: take the room's scene as it is. Undo brings the old one back.
                    _ => server.clone(),
                };
                if merged != local && apply(project, &merged, ed) {
                    ed.remember(before, project.objects.len());
                }
                self.base = Some(server);
                self.rev = reply.rev;
                self.ready = true;
                if self.base.as_ref() != Some(&shared(project)) {
                    self.next = None; // push the merge straight away
                }
            }
            _ => {}
        }
    }
}

/// The names in a flat map, handy for tests.
#[allow(dead_code)]
pub fn names(v: &Value, key: &str) -> HashMap<String, Value> {
    by_name(v, key).into_iter().collect()
}
