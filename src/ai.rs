//! AI control: the app polls the MCP relay (see mcp/) and applies what an AI client sends.
//! It only polls while the editor is being drawn, so a hidden app receives nothing.

use crate::app::Editor;
use crate::math::{v3, V3};
use crate::mesh::Shape;
use crate::platform;
use crate::scene::{Component, Effect, Material, Object, Project};
use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

pub const SERVER: &str = match option_env!("BLEND_MCP_URL") {
    Some(url) => url,
    None => "https://axion-mcp.axmcp.workers.dev",
};
const PAUSE: Duration = Duration::from_millis(1000);
const AFTER_ERROR: Duration = Duration::from_secs(5);
const MAX_OBJECTS: usize = 2000;
/// The server gives up on a command after 20 s. A reply older than this (the app was
/// hidden meanwhile) is dropped, so nothing changes after the AI was told it failed.
const STALE: Duration = Duration::from_secs(18);

#[derive(Deserialize)]
pub struct Command {
    pub id: u64,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Serialize)]
struct Outcome {
    id: u64,
    ok: bool,
    message: String,
}

#[derive(Deserialize)]
struct Reply {
    commands: Vec<Command>,
}

#[derive(Default)]
pub struct Ai {
    pub enabled: bool,
    /// The secret part of the link. Empty until AI control is first turned on.
    pub key: String,
    pub status: String,
    results: Vec<Outcome>,
    request: Option<(Instant, Receiver<Result<String, String>>)>,
    next: Option<Instant>,
}

/// 32 random characters: this is the only thing protecting the link.
pub fn new_key() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    #[allow(unused_mut)]
    let mut bytes = [0u8; 32];
    #[cfg(not(target_arch = "wasm32"))]
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    if bytes == [0; 32] {
        return String::new();
    }
    bytes.iter().map(|b| LETTERS[(b & 63) as usize] as char).collect()
}

impl Ai {
    pub fn new(key: String) -> Self {
        Ai { key, ..Default::default() }
    }

    pub fn link(&self) -> String {
        format!("{SERVER}/mcp/{}", self.key)
    }

    pub fn set_enabled(&mut self, on: bool) {
        if on && self.key.is_empty() {
            self.key = new_key();
        }
        self.enabled = on && !self.key.is_empty();
        self.forget_request();
        self.status = if self.enabled { "Connecting..." } else { "" }.into();
    }

    /// Cancels the old link by switching to a new one.
    pub fn renew(&mut self) {
        self.key = new_key();
        self.forget_request();
    }

    fn forget_request(&mut self) {
        self.request = None;
        self.next = None;
        self.results.clear();
    }

    /// Call every frame while a project is open.
    pub fn tick(&mut self, ctx: &egui::Context, project: &mut Project, ed: &mut Editor) {
        if !self.enabled {
            return;
        }
        if let Some((sent, request)) = &self.request {
            let stale = sent.elapsed() > STALE;
            // Applying in the middle of a drag would pull objects from under the finger.
            if ed.dragging() {
                return;
            }
            match request.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                reply => {
                    self.request = None;
                    let reply = reply.unwrap_or_else(|_| Err("request stopped".into()));
                    let parsed = reply.and_then(|text| {
                        serde_json::from_str::<Reply>(&text).map_err(|_| "unexpected reply".to_string())
                    });
                    match parsed {
                        Ok(reply) => {
                            self.results.clear();
                            self.status = "Ready".into();
                            self.next = Some(Instant::now() + PAUSE);
                            for command in reply.commands.into_iter().filter(|_| !stale) {
                                self.run(command, project, ed);
                                self.next = None; // report back straight away
                            }
                        }
                        Err(e) => {
                            self.status = format!("Can't reach the server: {e}");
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

        let url = format!("{SERVER}/app/{}/poll", self.key);
        let body = json!({ "scene": describe(project), "results": self.results }).to_string();
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(platform::post_json(&url, &body));
            ctx.request_repaint();
        });
        self.request = Some((Instant::now(), receive));
    }

    fn run(&mut self, command: Command, project: &mut Project, ed: &mut Editor) {
        let before = project.objects.clone();
        let outcome = apply(project, &command.tool, &command.args);
        let (ok, message) = match outcome {
            Ok(message) => {
                ed.remember(before, project.objects.len());
                (true, message)
            }
            Err(message) => {
                project.objects = before;
                (false, message)
            }
        };
        self.results.push(Outcome { id: command.id, ok, message });
    }
}

/// The scene as the AI sees it.
pub fn describe(project: &Project) -> Value {
    let round = |v: V3| v.to_array().map(|n| (n * 1000.0).round() / 1000.0);
    project
        .objects
        .iter()
        .map(|o| {
            let [r, g, b] = o.color;
            json!({
                "name": o.name,
                "shape": o.shape.name(),
                "position": round(o.pos),
                "size": round(o.size),
                "rotation": round(o.rot),
                "color": format!("#{r:02x}{g:02x}{b:02x}"),
                "sculpted": o.sculpted.is_some(),
                "anchored": o.anchored,
                "collide": o.collide,
                "material": format!("{:?}", o.material),
                "transparency": o.transparency,
                "bounce": o.bounce,
                "friction": o.friction,
                "components": o.components.iter().map(component_json).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn component_json(c: &Component) -> Value {
    match c {
        Component::Light { spot, color, brightness, range } => {
            let [r, g, b] = *color;
            json!({"type": if *spot { "SpotLight" } else { "PointLight" }, "color": format!("#{r:02x}{g:02x}{b:02x}"), "brightness": brightness, "range": range})
        }
        Component::Sound { id, volume, looped } => json!({"type": "Sound", "sound_id": id, "volume": volume, "loop": looped}),
        Component::Effect(e) => json!({"type": e.name()}),
        Component::Water { quality, fill } => json!({"type": "Water", "quality": quality.name(), "fill": fill}),
        Component::Script { name, source } => json!({"type": "Script", "name": name, "source": source}),
    }
}

fn hex_color(text: &str) -> Result<[u8; 3], String> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    let value = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or("color must be #rrggbb")?;
    let [_, r, g, b] = value.to_be_bytes();
    Ok([r, g, b])
}

fn number(item: &Value, key: &str, low: f64, high: f64) -> Result<Option<f32>, String> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|x| (low..=high).contains(x))
            .map(|x| Some(x as f32))
            .ok_or_else(|| format!("{key} must be {low} to {high}")),
    }
}

fn parse_component(item: &Value) -> Result<Component, String> {
    let kind = item["type"].as_str().unwrap_or("");
    Ok(match kind {
        "PointLight" | "SpotLight" => {
            let color = item["color"].as_str().map(hex_color).transpose()?.unwrap_or([255, 220, 150]);
            Component::Light {
                spot: kind == "SpotLight",
                color,
                brightness: number(item, "brightness", 0.0, 20.0)?.unwrap_or(2.0),
                range: number(item, "range", 0.0, 60.0)?.unwrap_or(16.0),
            }
        }
        "Sound" => Component::Sound {
            id: item["sound_id"].as_str().unwrap_or("").chars().take(100).collect(),
            volume: number(item, "volume", 0.0, 10.0)?.unwrap_or(0.5),
            looped: item["loop"].as_bool().unwrap_or(true),
        },
        "Fire" => Component::Effect(Effect::Fire),
        "Smoke" => Component::Effect(Effect::Smoke),
        "Sparkles" => Component::Effect(Effect::Sparkles),
        "Particles" => Component::Effect(Effect::Particles),
        "Magic" => Component::Effect(Effect::Magic),
        "Rain" => Component::Effect(Effect::Rain),
        "Snow" => Component::Effect(Effect::Snow),
        "Water" => {
            let quality = match item["quality"].as_str() {
                Some("Low") => crate::fluid::Quality::Low,
                Some("High") => crate::fluid::Quality::High,
                _ => crate::fluid::Quality::Medium,
            };
            Component::Water { quality, fill: number(item, "fill", 0.05, 0.95)?.unwrap_or(0.5) }
        }
        "Script" => Component::Script {
            name: item["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or("Script").chars().take(40).collect(),
            source: item["source"].as_str().unwrap_or("").chars().take(20_000).collect(),
        },
        _ => return Err("unknown component type".into()),
    })
}

fn vector(value: &Value, what: &str) -> Result<Option<V3>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let bad = || format!("{what} must be three numbers within 2048");
    let list = value.as_array().filter(|a| a.len() == 3).ok_or_else(bad)?;
    let mut n = [0.0f32; 3];
    for (slot, item) in n.iter_mut().zip(list) {
        *slot = item.as_f64().filter(|x| x.abs() <= 2048.0).ok_or_else(bad)? as f32;
    }
    Ok(Some(v3(n[0], n[1], n[2])))
}

/// Sets whichever of position, size, rotation and color are given.
fn set_fields(o: &mut Object, args: &Value) -> Result<(), String> {
    if let Some(p) = vector(&args["position"], "position")? {
        o.pos = p;
    }
    if let Some(s) = vector(&args["size"], "size")? {
        if s.x < 0.05 || s.y < 0.05 || s.z < 0.05 {
            return Err("size must be at least 0.05".into());
        }
        o.size = s;
    }
    if let Some(r) = vector(&args["rotation"], "rotation")? {
        o.rot = r;
    }
    if let Some(text) = args["color"].as_str() {
        o.color = hex_color(text)?;
    }
    if let Some(on) = args["anchored"].as_bool() {
        o.anchored = on;
    }
    if let Some(on) = args["collide"].as_bool() {
        o.collide = on;
    }
    if let Some(name) = args["material"].as_str() {
        let wanted = name.to_ascii_lowercase();
        o.material = Material::ALL
            .into_iter()
            .find(|m| format!("{m:?}").to_ascii_lowercase() == wanted)
            .ok_or("unknown material")?;
    }
    if let Some(t) = number(args, "transparency", 0.0, 1.0)? {
        o.transparency = t;
    }
    if let Some(b) = number(args, "bounce", 0.0, 1.0)? {
        o.bounce = b;
    }
    if let Some(f) = number(args, "friction", 0.0, 1.0)? {
        o.friction = f;
    }
    if let Some(list) = args["components"].as_array() {
        if list.len() > 12 {
            return Err("at most 12 components".into());
        }
        o.components = list.iter().map(parse_component).collect::<Result<_, _>>()?;
    }
    Ok(())
}

/// `wanted` if no object has it yet, otherwise the first free "wanted 2", "wanted 3", ...
fn free_name(project: &Project, wanted: &str) -> String {
    let wanted: String = wanted.trim().chars().take(40).collect();
    if project.objects.iter().all(|o| o.name != wanted) {
        wanted
    } else {
        project.unique_name(&wanted)
    }
}

/// Carries out one tool call. On error the caller restores the objects.
pub fn apply(project: &mut Project, tool: &str, args: &Value) -> Result<String, String> {
    match tool {
        "add_objects" => {
            let list = args["objects"].as_array().ok_or("objects is missing")?;
            if project.objects.len() + list.len() > MAX_OBJECTS {
                return Err(format!("a project can't go past {MAX_OBJECTS} objects through AI control"));
            }
            let mut names = Vec::new();
            for item in list {
                let shape = Shape::ALL
                    .into_iter()
                    .find(|s| item["shape"] == s.name())
                    .ok_or("unknown shape")?;
                let name = match item["name"].as_str().filter(|n| !n.trim().is_empty()) {
                    Some(n) => free_name(project, n),
                    None => project.unique_name(shape.name()),
                };
                let mut o = Object::new(shape, name.clone());
                set_fields(&mut o, item)?;
                project.objects.push(o);
                names.push(name);
            }
            Ok(format!("Added {}: {}", names.len(), names.join(", ")))
        }
        "update_object" => {
            let name = args["name"].as_str().ok_or("name is missing")?;
            let i = project
                .objects
                .iter()
                .position(|o| o.name == name)
                .ok_or_else(|| format!("there is no object called {name}"))?;
            set_fields(&mut project.objects[i], args)?;
            if let Some(new) = args["new_name"].as_str().filter(|n| !n.trim().is_empty() && *n != name) {
                project.objects[i].name = free_name(project, new);
            }
            Ok(format!("Updated {}", project.objects[i].name))
        }
        "delete_objects" => {
            let names: Vec<&str> = args["names"]
                .as_array()
                .ok_or("names is missing")?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let count = project.objects.len();
            project.objects.retain(|o| !names.contains(&o.name.as_str()));
            match count - project.objects.len() {
                0 => Err("no objects have those names".into()),
                n => Ok(format!("Deleted {n} object(s)")),
            }
        }
        _ => Err("this version of the app doesn't know that tool".into()),
    }
}
