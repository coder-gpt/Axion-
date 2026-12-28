//! Axion Filmmaker: a film-making mode built on the animation timeline. It has an animation
//! set editor (exact values and keys for the selected object), a motion editor (every
//! object's keys on one timeline), a graph editor (the motion as curves), shots that cut
//! between cameras, and a renderer that writes the film out as a numbered picture sequence.

use crate::animate::Clock;
use crate::icons::{icon_button, Icon};
use crate::math::{v3, V3};
use crate::raytrace::{self, Engine, Job, Quality, Scene};
use crate::mesh::Shape;
use crate::scene::{default_bezier, pose_of, Ease, Key, Layer, Library, Object, Project, Shot};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Most pictures one film may have.
pub const MAX_FRAMES: usize = 600;
const GAP: f32 = 0.01;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Set,
    Motion,
    Graph,
    Shots,
    Voice,
    Render,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Position,
    Rotation,
    Size,
}

impl Group {
    fn pick(self, k: &crate::scene::Key) -> V3 {
        match self {
            Group::Position => k.pos,
            Group::Rotation => k.rot,
            Group::Size => k.size,
        }
    }

    fn pick_mut(self, k: &mut crate::scene::Key) -> &mut V3 {
        match self {
            Group::Position => &mut k.pos,
            Group::Rotation => &mut k.rot,
            Group::Size => &mut k.size,
        }
    }
}

fn comp(v: V3, axis: usize) -> f32 {
    [v.x, v.y, v.z][axis]
}

fn set_comp(v: &mut V3, axis: usize, value: f32) {
    match axis {
        0 => v.x = value,
        1 => v.y = value,
        _ => v.z = value,
    }
}

const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(235, 80, 80), Color32::from_rgb(90, 200, 110), Color32::from_rgb(90, 150, 240)];

/// A film being rendered on another thread.
pub struct FilmJob {
    pub total: usize,
    pub done: AtomicUsize,
    pub cancel: AtomicBool,
    pub finished: AtomicBool,
    pub files: Mutex<Vec<(String, Vec<u8>)>>,
    pub error: Mutex<String>,
}

pub struct FilmUi {
    pub tab: Tab,
    /// The key being edited: object index and key index.
    sel: Option<(usize, usize)>,
    group: Group,
    axes: [bool; 3],
    /// Look through the shot's camera instead of the work view.
    pub camera_view: bool,
    /// Animation layer being edited on the selected object: 0 is the base animation.
    pub layer: usize,
    layer_obj: Option<usize>,
    line: String,
    line_start: f32,
    line_rate: f32,
    blips: bool,
    sfx: crate::sound::Sfx,
    quality: Quality,
    engine: Engine,
    job: Option<Arc<FilmJob>>,
    pub status: String,
    /// Objects as they were before the edit in progress, for Undo.
    pub pending: Option<Vec<Object>>,
}

impl Default for FilmUi {
    fn default() -> Self {
        FilmUi {
            tab: Tab::Set,
            sel: None,
            group: Group::Position,
            axes: [true; 3],
            camera_view: false,
            layer: 0,
            layer_obj: None,
            line: String::new(),
            line_start: 0.0,
            line_rate: 11.0,
            blips: true,
            sfx: crate::sound::Sfx::Beep,
            quality: Quality::Draft,
            engine: Engine::Fast,
            job: None,
            status: String::new(),
            pending: None,
        }
    }
}

/// Which camera object films at time `t`: the shot's camera, else the selected or first one.
pub fn camera_index(project: &Project, t: f32, selected: Option<usize>) -> Option<usize> {
    let is_cam = |i: &usize| project.objects[*i].shape == Shape::Camera;
    project
        .shot_at(t)
        .and_then(|s| project.objects.iter().position(|o| o.name == s.camera && o.shape == Shape::Camera))
        .or_else(|| selected.filter(|&i| i < project.objects.len()).filter(is_cam))
        .or_else(|| (0..project.objects.len()).find(is_cam))
}

/// Draws the film: every frame is rendered through the shot camera of its moment.
pub fn render_frames(project: &Project, quality: Quality, engine: Engine, job: &FilmJob) {
    let library = Library::new();
    let stem = crate::scene::file_stem(&project.name);
    let mut p = project.clone();
    let fps = project.fps.max(1) as f32;
    let (w, h, _) = quality.size();
    for f in 0..job.total {
        if job.cancel.load(Ordering::Relaxed) {
            break;
        }
        let t = f as f32 / fps;
        for o in &mut p.objects {
            o.follow(t);
        }
        crate::rig::solve(&mut p.objects);
        let Some(cam) = camera_index(&p, t, None).and_then(|i| raytrace::scene_camera(&p, Some(i))) else {
            *job.error.lock().unwrap() = "Add a camera first (Add > Camera).".into();
            break;
        };
        let scene = Scene::build(&p, &library, true);
        let frame = Job::new(w, h);
        raytrace::render_with(&scene, cam, quality, engine, &frame);
        if let Some(px) = frame.result.lock().unwrap().take() {
            job.files.lock().unwrap().push((format!("{stem}_{:04}.png", f + 1), raytrace::png(&px, w, h)));
        }
        job.done.store(f + 1, Ordering::Relaxed);
    }
    if !project.sounds.is_empty() && !job.cancel.load(Ordering::Relaxed) && job.error.lock().unwrap().is_empty() {
        job.files.lock().unwrap().push((format!("{stem}_sound.wav"), crate::sound::wav(&crate::sound::mix(project))));
    }
    job.finished.store(true, Ordering::Relaxed);
}

/// Frames the whole film would have.
pub fn frame_count(project: &Project) -> usize {
    ((project.length * project.fps as f32).round() as usize).clamp(1, MAX_FRAMES)
}

/// Time axis shared by the motion and graph editors.
#[derive(Clone, Copy)]
struct TimeAxis {
    left: f32,
    width: f32,
    length: f32,
}

impl TimeAxis {
    fn x(&self, t: f32) -> f32 {
        self.left + self.width * (t / self.length).clamp(0.0, 1.0)
    }

    fn t(&self, x: f32, fps: u32) -> f32 {
        let t = ((x - self.left) / self.width * self.length).clamp(0.0, self.length);
        let f = fps.max(1) as f32;
        (t * f).round() / f
    }
}

/// Play controls and the film's frame counter.
fn transport(ui: &mut egui::Ui, clock: &mut Clock, project: &mut Project, film: &mut FilmUi) {
    ui.horizontal_wrapped(|ui| {
        if icon_button(ui, Icon::Rewind, false).on_hover_text("To start").clicked() {
            clock.time = 0.0;
        }
        let icon = if clock.playing { Icon::Pause } else { Icon::Play };
        if icon_button(ui, icon, clock.playing).on_hover_text("Play").clicked() {
            if !clock.playing && clock.time >= project.length {
                clock.time = 0.0;
            }
            clock.playing = !clock.playing;
        }
        let fps = project.fps.max(1) as f32;
        ui.monospace(format!("frame {} / {}   {:.2} s", (clock.time * fps).round() as usize, (project.length * fps).round() as usize, clock.time));
        ui.add(egui::DragValue::new(&mut project.fps).range(1..=60).suffix(" fps"));
        ui.add(egui::DragValue::new(&mut project.length).range(0.5..=60.0).speed(0.05).suffix(" s"));
        clock.time = clock.time.min(project.length);
        ui.checkbox(&mut project.looping, "Loop");
        ui.checkbox(&mut film.camera_view, "Camera view").on_hover_text("See the film through the shot's camera");
    });
}

/// A strip to scrub along. Returns the time axis for lining other things up with it.
fn ruler(ui: &mut egui::Ui, clock: &mut Clock, project: &Project, label_width: f32) -> (Rect, TimeAxis) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click_and_drag());
    let axis = TimeAxis { left: rect.left() + label_width, width: (rect.width() - label_width - 10.0).max(40.0), length: project.length.max(0.1) };
    if response.is_pointer_button_down_on() {
        if let Some(at) = response.interact_pointer_pos() {
            if at.x >= axis.left - 6.0 {
                clock.time = axis.t(at.x, project.fps);
                clock.playing = false;
            }
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_black_alpha(90));
    let step = if project.length > 20.0 { 5.0 } else if project.length > 6.0 { 1.0 } else { 0.5 };
    let mut s = 0.0;
    while s <= project.length + 1e-3 {
        let x = axis.x(s);
        painter.line_segment([Pos2::new(x, rect.bottom() - 7.0), Pos2::new(x, rect.bottom())], Stroke::new(1.0_f32, Color32::from_gray(120)));
        painter.text(Pos2::new(x + 2.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("{s:.1}"), egui::FontId::proportional(9.0), Color32::from_gray(150));
        s += step;
    }
    (rect, axis)
}

fn playhead(ui: &egui::Ui, rect: Rect, axis: TimeAxis, time: f32) {
    let x = axis.x(time);
    let accent = Color32::from_rgb(255, 60, 120);
    let painter = ui.painter_at(rect);
    painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.5_f32, accent));
}

/// The layer being edited for object `i`: only the selected object can have one picked.
fn lay(selected: Option<usize>, layer: usize, i: usize) -> usize {
    if selected == Some(i) { layer } else { 0 }
}

/// A number that changes when the object's pose or any animation key changes.
fn signature(o: &Object) -> f32 {
    let mut s = o.pos.x + o.pos.y * 3.0 + o.pos.z * 5.0 + o.rot.x * 7.0 + o.rot.y * 11.0 + o.rot.z * 13.0 + o.size.x * 17.0 + o.size.y * 19.0 + o.size.z * 23.0 + o.fov * 29.0;
    let mut keys_sum = |keys: &[Key]| -> f32 {
        let mut a = keys.len() as f32 * 31.0;
        for (n, k) in keys.iter().enumerate() {
            let m = (n + 1) as f32;
            a += m * (k.t * 37.0 + k.pos.x + k.pos.y * 3.0 + k.pos.z * 5.0 + k.rot.x * 7.0 + k.rot.y * 11.0 + k.rot.z * 13.0 + k.size.x * 17.0 + k.size.y * 19.0 + k.size.z * 23.0 + (k.ease as u8) as f32 * 41.0 + k.bez[0] * 43.0 + k.bez[1] * 47.0 + k.bez[2] * 53.0 + k.bez[3] * 59.0);
        }
        a
    };
    s += keys_sum(&o.keys);
    for l in &o.layers {
        s += keys_sum(&l.keys) + l.weight * 61.0 + if l.on { 67.0 } else { 0.0 } + l.name.len() as f32;
    }
    s
}

/// Puts a key at `t`, replacing one already there, keeping the keys in order.
fn put_key(keys: &mut Vec<Key>, t: f32, pos: V3, rot: V3, size: V3) {
    match keys.iter().position(|k| (k.t - t).abs() < GAP) {
        Some(i) => {
            keys[i].pos = pos;
            keys[i].rot = rot;
            keys[i].size = size;
        }
        None => {
            keys.push(Key { t, pos, rot, size, ease: Ease::default(), bez: default_bezier() });
            keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
    }
}

/// Neighbouring keys limit how far a key may be dragged in time.
fn time_limits(keys: &[crate::scene::Key], i: usize, length: f32) -> (f32, f32) {
    let lo = if i == 0 { 0.0 } else { keys[i - 1].t + GAP };
    let hi = if i + 1 >= keys.len() { length } else { keys[i + 1].t - GAP };
    (lo, hi.max(lo))
}

pub fn dock(
    ui: &mut egui::Ui,
    clock: &mut Clock,
    film: &mut FilmUi,
    selected: &mut Option<usize>,
    project: &mut Project,
    ctx: &egui::Context,
) {
    transport(ui, clock, project, film);
    ui.horizontal_wrapped(|ui| {
        for (tab, name) in [(Tab::Set, "Animation set"), (Tab::Motion, "Motion editor"), (Tab::Graph, "Graph editor"), (Tab::Shots, "Shots"), (Tab::Voice, "Voice and sound"), (Tab::Render, "Render film")] {
            ui.selectable_value(&mut film.tab, tab, name);
        }
    });
    ui.separator();
    // The layer pick belongs to one object.
    if film.layer_obj != *selected {
        film.layer_obj = *selected;
        film.layer = 0;
        film.sel = None;
    }
    // Undo bookkeeping: remember the selected object before this frame's edits.
    let watched = selected.filter(|&i| i < project.objects.len());
    let before = watched.map(|i| {
        let o = &project.objects[i];
        (signature(o), (o.pos, o.rot, o.size, o.fov, o.keys.clone(), o.layers.clone()))
    });
    match film.tab {
        Tab::Set => animation_set(ui, clock, film, selected, project),
        Tab::Motion => motion_editor(ui, clock, film, selected, project),
        Tab::Graph => graph_editor(ui, clock, film, selected, project),
        Tab::Shots => shots(ui, clock, project),
        Tab::Voice => voice_tab(ui, clock, film, *selected, project),
        Tab::Render => render_tab(ui, film, project, ctx),
    }
    if let (Some(i), Some((sig, old))) = (watched, before) {
        if let Some(o) = project.objects.get(i) {
            if signature(o) != sig && film.pending.is_none() {
                let mut all = project.objects.clone();
                (all[i].pos, all[i].rot, all[i].size, all[i].fov, all[i].keys, all[i].layers) = old;
                film.pending = Some(all);
            }
        }
    }
}

/// Exact values for the selected object, keyed at the playhead as you change them.
fn animation_set(ui: &mut egui::Ui, clock: &mut Clock, film: &mut FilmUi, selected: &mut Option<usize>, project: &mut Project) {
    let t = clock.time;
    let Some(i) = selected.filter(|&i| i < project.objects.len()) else {
        ui.weak("Select an object (Select menu, or tap it) to animate it. Changes are keyed at the playhead.");
        return;
    };
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let all_keys = ui.horizontal_wrapped(|ui| ui.button("Key everything here").clicked()).inner;
        if all_keys {
            film.pending.get_or_insert_with(|| project.objects.clone());
            for o in &mut project.objects {
                let before = o.clone();
                o.auto_key(t, &before);
            }
        }
        let mut rig_action: Option<(String, bool)> = None;
        let o = &mut project.objects[i];
        ui.strong(&o.name);
        layer_bar(ui, film, o);
        if film.layer > 0 && film.layer <= o.layers.len() {
            layer_values(ui, o, film.layer - 1, t);
            return;
        }
        let before = o.clone_transform();
        let mut changed = false;
        let is_bone = o.bone.is_some();
        if let Some(b) = &o.bone {
            ui.weak(format!("Bone of {}. Rotation is relative to its parent.", b.parent));
        }
        for (name, group, range, speed) in [("Position", Group::Position, 200.0, 0.1), ("Rotation", Group::Rotation, 360.0, 1.0), ("Size", Group::Size, 100.0, 0.05)] {
            if is_bone && group == Group::Position {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(name);
                let v = match group {
                    Group::Position => &mut o.pos,
                    Group::Rotation => match o.bone.as_mut() {
                        Some(b) => &mut b.local,
                        None => &mut o.rot,
                    },
                    Group::Size => &mut o.size,
                };
                let lo = if group == Group::Size { 0.05 } else { -range };
                for (axis, color) in AXIS_COLORS.iter().enumerate() {
                    let mut value = comp(*v, axis);
                    let edited = ui
                        .scope(|ui| {
                            ui.visuals_mut().override_text_color = Some(*color);
                            ui.add(egui::DragValue::new(&mut value).speed(speed).range(lo..=range)).changed()
                        })
                        .inner;
                    if edited {
                        set_comp(v, axis, value);
                        changed = true;
                    }
                }
            });
        }
        if o.shape == Shape::Camera {
            ui.horizontal(|ui| {
                ui.label("Field of view");
                changed |= ui.add(egui::Slider::new(&mut o.fov, 15.0..=110.0)).changed();
            });
        }
        if changed {
            // Every change is a keyframe at the playhead.
            o.auto_key(t, &before);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Key this object").clicked() {
                let b = o.clone();
                o.auto_key(t, &b);
            }
            if ui.button("Delete key here").clicked() {
                o.delete_key_near(t);
            }
        });
        if let Some(prefix) = rig_prefix(&o.name) {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Walk cycle").on_hover_text("Key a one second walk on this rig's arms and legs").clicked() {
                    rig_action = Some((prefix.clone(), true));
                }
                if ui.button("Clear rig animation").clicked() {
                    rig_action = Some((prefix.clone(), false));
                }
            });
        }
        ui.weak(format!("{} keys. Drag the numbers, then move the playhead and change them again to animate.", o.keys.len()));
        if let Some((prefix, walk)) = rig_action {
            if walk {
                crate::rig::walk_cycle(project, &prefix);
            } else {
                for o in project.objects.iter_mut().filter(|o| o.name.starts_with(&prefix)) {
                    o.keys.clear();
                    o.layers.clear();
                    if let Some(b) = o.bone.as_mut() {
                        b.local = V3::default();
                    }
                }
            }
        }
    });
}

/// "Rig 2 " for an object called "Rig 2 Head".
fn rig_prefix(name: &str) -> Option<String> {
    let rest = name.strip_prefix("Rig ")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty() && rest[digits.len()..].starts_with(' ')).then(|| format!("Rig {digits} "))
}

/// Pick, add and tune the animation layers of an object.
fn layer_bar(ui: &mut egui::Ui, film: &mut FilmUi, o: &mut Object) {
    let before = film.layer;
    ui.horizontal_wrapped(|ui| {
        ui.label("Layer");
        let shown = if film.layer == 0 || film.layer > o.layers.len() { "Base".to_string() } else { o.layers[film.layer - 1].name.clone() };
        egui::ComboBox::from_id_salt("layer").selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut film.layer, 0, "Base");
            for (n, l) in o.layers.iter().enumerate() {
                ui.selectable_value(&mut film.layer, n + 1, &l.name);
            }
        });
        if ui.button("+ Layer").on_hover_text("Add an animation on top of the base one").clicked() {
            if o.keys.is_empty() {
                o.set_key(0.0);
            }
            o.layers.push(Layer { name: format!("Layer {}", o.layers.len() + 1), on: true, weight: 1.0, keys: Vec::new() });
            film.layer = o.layers.len();
        }
    });
    if film.layer > 0 && film.layer <= o.layers.len() {
        let mut delete = false;
        let l = &mut o.layers[film.layer - 1];
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut l.on, "On");
            ui.add(egui::Slider::new(&mut l.weight, -1.0..=2.0).text("Weight"));
            delete = ui.button("Delete layer").clicked();
        });
        if delete {
            o.layers.remove(film.layer - 1);
            film.layer = 0;
        }
    }
    if film.layer != before {
        film.sel = None;
    }
}

/// A layer's own offsets at the playhead. Changing one keys it on that layer.
fn layer_values(ui: &mut egui::Ui, o: &mut Object, li: usize, t: f32) {
    ui.weak("This layer adds to the base animation. Values here are offsets.");
    let (mut pos, mut rot, mut size) = pose_of(&o.layers[li].keys, t).unwrap_or_default();
    let mut changed = false;
    for (name, v, range) in [("Move", &mut pos, 100.0), ("Turn", &mut rot, 360.0), ("Grow", &mut size, 50.0)] {
        ui.horizontal(|ui| {
            ui.label(name);
            for (axis, color) in AXIS_COLORS.iter().enumerate() {
                let mut value = comp(*v, axis);
                let edited = ui
                    .scope(|ui| {
                        ui.visuals_mut().override_text_color = Some(*color);
                        ui.add(egui::DragValue::new(&mut value).speed(0.1).range(-range..=range)).changed()
                    })
                    .inner;
                if edited {
                    set_comp(v, axis, value);
                    changed = true;
                }
            }
        });
    }
    if changed {
        put_key(&mut o.layers[li].keys, t, pos, rot, size);
    }
    if ui.button("Delete key here").clicked() {
        let keys = &mut o.layers[li].keys;
        if let Some(i) = keys.iter().position(|k| (k.t - t).abs() < 0.1) {
            keys.remove(i);
        }
    }
    ui.weak(format!("{} keys on this layer.", o.layers[li].keys.len()));
}

/// Every object's keys on one timeline.
fn motion_editor(ui: &mut egui::Ui, clock: &mut Clock, film: &mut FilmUi, selected: &mut Option<usize>, project: &mut Project) {
    let (layer, sel0) = (film.layer, *selected);
    let rows: Vec<usize> = (0..project.objects.len()).filter(|&i| !project.objects[i].keys_ref(lay(sel0, layer, i)).is_empty() || sel0 == Some(i)).collect();
    let (ruler_rect, axis) = ruler(ui, clock, project, 96.0);
    let height = (rows.len() as f32 * 24.0).max(24.0);
    let body_h = (ui.available_height() - 40.0).max(60.0).min(height);
    let mut top = ruler_rect.bottom();
    egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, true]).show(ui, |ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        top = area.top();
        let painter = ui.painter_at(area);
        for (r, &i) in rows.iter().enumerate() {
            let y = area.top() + r as f32 * 24.0;
            let row = Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), 23.0));
            let chosen = *selected == Some(i);
            painter.rect_filled(row, 3.0, if chosen { Color32::from_rgba_unmultiplied(255, 140, 40, 40) } else { Color32::from_black_alpha(50) });
            painter.text(Pos2::new(area.left() + 4.0, y + 11.5), egui::Align2::LEFT_CENTER, &project.objects[i].name, egui::FontId::proportional(12.0), Color32::from_gray(210));
            let label = ui.interact(Rect::from_min_size(row.min, Vec2::new(90.0, 23.0)), ui.id().with(("row", i)), Sense::click());
            if label.clicked() {
                *selected = Some(i);
            }
            let length = project.length;
            let fps = project.fps;
            let l = lay(sel0, layer, i);
            for k in 0..project.objects[i].keys_ref(l).len() {
                let key = project.objects[i].keys_ref(l)[k];
                let at = Pos2::new(axis.x(key.t), y + 11.5);
                let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(20.0)), ui.id().with(("key", i, k)), Sense::click_and_drag());
                if hit.clicked() || hit.drag_started() {
                    *selected = Some(i);
                    film.sel = Some((i, k));
                }
                if hit.dragged() {
                    if let Some(p) = hit.interact_pointer_pos() {
                        let (lo, hi) = time_limits(project.objects[i].keys_ref(l), k, length);
                        project.objects[i].keys_mut(l)[k].t = axis.t(p.x, fps).clamp(lo, hi);
                    }
                }
                let is_sel = film.sel == Some((i, k));
                let color = if is_sel { Color32::from_rgb(255, 220, 80) } else if chosen { crate::app::ORANGE } else { Color32::from_gray(150) };
                let r = if is_sel { 7.0 } else { 5.5 };
                let pts = vec![at + Vec2::new(0.0, -r), at + Vec2::new(r, 0.0), at + Vec2::new(0.0, r), at + Vec2::new(-r, 0.0)];
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::new(1.0_f32, Color32::BLACK)));
            }
        }
        playhead(ui, area, axis, clock.time);
    });
    key_tools(ui, clock, film, selected, project);
    let _ = top;
}

/// Ease, delete and copy for the key picked in the motion or graph editor.
fn key_tools(ui: &mut egui::Ui, clock: &mut Clock, film: &mut FilmUi, selected: &mut Option<usize>, project: &mut Project) {
    let layer = film.layer;
    let sel_now = *selected;
    let valid = film.sel.filter(|&(i, k)| project.objects.get(i).is_some_and(|o| k < o.keys_ref(lay(sel_now, layer, i)).len()));
    ui.horizontal_wrapped(|ui| {
        let Some((i, k)) = valid else {
            ui.weak("Tap a key to edit it. Drag keys to retime them.");
            return;
        };
        let fps = project.fps.max(1) as f32;
        let l = lay(sel_now, layer, i);
        let key = &mut project.objects[i].keys_mut(l)[k];
        ui.label(format!("Key at frame {}", (key.t * fps).round() as i32));
        egui::ComboBox::from_id_salt("ease").selected_text(format!("Ease: {}", key.ease.name())).show_ui(ui, |ui| {
            for e in Ease::ALL {
                ui.selectable_value(&mut key.ease, e, e.name());
            }
        });
        if ui.button("Copy to playhead").clicked() {
            let mut copy = *key;
            copy.t = clock.time;
            let keys = project.objects[i].keys_mut(l);
            if let Some(existing) = keys.iter().position(|x| (x.t - copy.t).abs() < GAP) {
                keys[existing] = copy;
            } else {
                keys.push(copy);
                keys.sort_by(|a, b| a.t.total_cmp(&b.t));
            }
            film.sel = None;
        }
        if ui.button("Delete key").clicked() {
            project.objects[i].keys_mut(l).remove(k);
            film.sel = None;
            *selected = Some(i);
        }
    });
}

/// The selected object's motion as curves. Drag a point to change when and how far.
fn graph_editor(ui: &mut egui::Ui, clock: &mut Clock, film: &mut FilmUi, selected: &mut Option<usize>, project: &mut Project) {
    let Some(i) = selected.filter(|&i| i < project.objects.len()) else {
        ui.weak("Select an object to see its curves.");
        return;
    };
    ui.horizontal_wrapped(|ui| {
        for (g, name) in [(Group::Position, "Position"), (Group::Rotation, "Rotation"), (Group::Size, "Size")] {
            ui.selectable_value(&mut film.group, g, name);
        }
        for (a, name) in ["X", "Y", "Z"].iter().enumerate() {
            let text = egui::RichText::new(*name).color(AXIS_COLORS[a]).strong();
            ui.toggle_value(&mut film.axes[a], text);
        }
    });
    let (ruler_rect, axis) = ruler(ui, clock, project, 40.0);
    let plot_h = (ui.available_height() - 36.0).clamp(60.0, 260.0);
    let (plot, _) = ui.allocate_exact_size(Vec2::new(ruler_rect.width(), plot_h), Sense::hover());
    let painter = ui.painter_at(plot);
    painter.rect_filled(plot, 4.0, Color32::from_black_alpha(80));
    let group = film.group;
    let layer = film.layer;
    let o = &project.objects[i];
    if o.keys_ref(layer).is_empty() {
        painter.text(plot.center(), egui::Align2::CENTER_CENTER, "No keys yet. Change a value in Animation set.", egui::FontId::proportional(12.0), Color32::from_gray(150));
        return;
    }
    // Value range of everything shown.
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for k in o.keys_ref(layer) {
        for a in 0..3 {
            if film.axes[a] {
                let v = comp(group.pick(k), a);
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    if lo > hi {
        return;
    }
    if hi - lo < 1e-3 {
        lo -= 1.0;
        hi += 1.0;
    }
    let pad = (hi - lo) * 0.15;
    let (lo, hi) = (lo - pad, hi + pad);
    let y_of = |v: f32| plot.bottom() - (v - lo) / (hi - lo) * plot.height();
    let v_of = |y: f32| lo + (plot.bottom() - y) / plot.height() * (hi - lo);
    for n in 0..=4 {
        let v = lo + (hi - lo) * n as f32 / 4.0;
        let y = y_of(v);
        painter.line_segment([Pos2::new(plot.left() + 36.0, y), Pos2::new(plot.right(), y)], Stroke::new(1.0_f32, Color32::from_white_alpha(18)));
        painter.text(Pos2::new(plot.left() + 2.0, y), egui::Align2::LEFT_CENTER, format!("{v:.1}"), egui::FontId::proportional(9.0), Color32::from_gray(140));
    }
    // Curves.
    for a in 0..3 {
        if !film.axes[a] {
            continue;
        }
        let steps = 120;
        let pts: Vec<Pos2> = (0..=steps)
            .filter_map(|s| {
                let t = project.length * s as f32 / steps as f32;
                let (pos, rot, size) = pose_of(o.keys_ref(layer), t)?;
                let v = match group {
                    Group::Position => pos,
                    Group::Rotation => rot,
                    Group::Size => size,
                };
                Some(Pos2::new(axis.x(t), y_of(comp(v, a))))
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, AXIS_COLORS[a])));
    }
    playhead(ui, plot, axis, clock.time);
    // Key points.
    let (length, fps) = (project.length, project.fps);
    let key_count = project.objects[i].keys_ref(layer).len();
    for k in 0..key_count {
        for a in 0..3 {
            if !film.axes[a] {
                continue;
            }
            let key = project.objects[i].keys_ref(layer)[k];
            let at = Pos2::new(axis.x(key.t), y_of(comp(group.pick(&key), a)));
            let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(22.0)), ui.id().with(("gk", k, a)), Sense::click_and_drag());
            if hit.clicked() || hit.drag_started() {
                film.sel = Some((i, k));
            }
            if hit.dragged() {
                if let Some(p) = hit.interact_pointer_pos() {
                    let keys = project.objects[i].keys_mut(layer);
                    let (tlo, thi) = time_limits(keys, k, length);
                    keys[k].t = axis.t(p.x, fps).clamp(tlo, thi);
                    set_comp(group.pick_mut(&mut keys[k]), a, v_of(p.y.clamp(plot.top(), plot.bottom())));
                }
            }
            let chosen = film.sel == Some((i, k));
            painter.circle(at, if chosen { 6.5 } else { 4.5 }, if chosen { Color32::from_rgb(255, 220, 80) } else { AXIS_COLORS[a] }, Stroke::new(1.0_f32, Color32::BLACK));
        }
    }
    // Bezier handles of the picked key's move to the next key, drawn on the first shown axis.
    if let (Some((si, sk)), Some(a)) = (film.sel, (0..3).find(|&a| film.axes[a])) {
        let keys = project.objects[i].keys_ref(layer);
        if si == i && sk + 1 < keys.len() && keys[sk].ease == Ease::Bezier {
            let (k0, k1) = (keys[sk], keys[sk + 1]);
            let (p0, p3) = (Pos2::new(axis.x(k0.t), y_of(comp(group.pick(&k0), a))), Pos2::new(axis.x(k1.t), y_of(comp(group.pick(&k1), a))));
            let (dx, mut dy) = (p3.x - p0.x, p3.y - p0.y);
            if dy.abs() < 6.0 {
                dy = if dy < 0.0 { -40.0 } else { 40.0 };
            }
            let mut bez = k0.bez;
            for (h, anchor) in [(0, p0), (1, p3)] {
                let at = p0 + Vec2::new(bez[h * 2] * dx, bez[h * 2 + 1] * dy);
                painter.line_segment([anchor, at], Stroke::new(1.0_f32, Color32::from_gray(190)));
                let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(26.0)), ui.id().with(("bez", h)), Sense::click_and_drag());
                if hit.dragged() {
                    if let Some(p) = hit.interact_pointer_pos() {
                        bez[h * 2] = ((p.x - p0.x) / dx.max(1.0)).clamp(0.0, 1.0);
                        bez[h * 2 + 1] = ((p.y - p0.y) / dy).clamp(-1.0, 2.0);
                    }
                }
                painter.circle(at, 6.0, Color32::WHITE, Stroke::new(1.5_f32, Color32::from_rgb(255, 140, 40)));
            }
            project.objects[i].keys_mut(layer)[sk].bez = bez;
        }
    }
    key_tools(ui, clock, film, selected, project);
}

/// Which camera shows which part of the film.
fn shots(ui: &mut egui::Ui, clock: &mut Clock, project: &mut Project) {
    let cameras: Vec<String> = project.objects.iter().filter(|o| o.shape == Shape::Camera).map(|o| o.name.clone()).collect();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if cameras.is_empty() {
            ui.weak("Add a camera (Add > Camera), move it, and make shots from it. Cameras can be animated like any object.");
        }
        let length = project.length;
        let mut remove = None;
        for (n, s) in project.shots.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&s.name);
                    egui::ComboBox::from_id_salt(("shotcam", n)).selected_text(if s.camera.is_empty() { "Camera".to_string() } else { s.camera.clone() }).show_ui(ui, |ui| {
                        for c in &cameras {
                            ui.selectable_value(&mut s.camera, c.clone(), c);
                        }
                    });
                    if ui.small_button("Delete").clicked() {
                        remove = Some(n);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("From");
                    ui.add(egui::DragValue::new(&mut s.start).range(0.0..=length).speed(0.05).suffix(" s"));
                    ui.label("to");
                    ui.add(egui::DragValue::new(&mut s.end).range(0.0..=length).speed(0.05).suffix(" s"));
                    if ui.small_button("Go").clicked() {
                        clock.time = s.start;
                        clock.playing = false;
                    }
                });
                if s.end < s.start + 0.05 {
                    s.end = (s.start + 0.05).min(length.max(s.start + 0.05));
                }
            });
        }
        if let Some(n) = remove {
            project.shots.remove(n);
        }
        if ui.button("+ Add shot").clicked() {
            let start = project.shots.iter().map(|s| s.end).fold(0.0, f32::max).min((project.length - 0.1).max(0.0));
            let camera = cameras.first().cloned().unwrap_or_default();
            project.shots.push(Shot { name: format!("Shot {}", project.shots.len() + 1), camera, start, end: project.length });
        }
        ui.weak("While the film plays, the view cuts to the shot's camera. With no shots, the selected or first camera is used.");
    });
}

fn render_tab(ui: &mut egui::Ui, film: &mut FilmUi, project: &Project, ctx: &egui::Context) {
    if let Some(job) = film.job.clone() {
        if job.finished.load(Ordering::Relaxed) {
            let err = std::mem::take(&mut *job.error.lock().unwrap());
            let files = std::mem::take(&mut *job.files.lock().unwrap());
            film.job = None;
            film.status = if !err.is_empty() {
                err
            } else if files.is_empty() {
                "Stopped.".into()
            } else {
                match crate::platform::save_files(&files) {
                    Ok(where_) => format!("{} files. {where_}", files.len()),
                    Err(e) => format!("Could not save: {e}"),
                }
            };
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            ui.add(egui::ProgressBar::new(job.done.load(Ordering::Relaxed) as f32 / job.total.max(1) as f32).text(format!("Frame {} of {}", job.done.load(Ordering::Relaxed), job.total)));
            if ui.button("Cancel").clicked() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
    }
    let n = frame_count(project);
    ui.horizontal_wrapped(|ui| {
        ui.label("Engine");
        for e in Engine::ALL {
            ui.selectable_value(&mut film.engine, e, e.name());
        }
    });
    ui.horizontal_wrapped(|ui| {
        for q in Quality::ALL {
            ui.selectable_value(&mut film.quality, q, q.name());
        }
    });
    let (w, h, _) = film.quality.size();
    ui.weak(format!("{n} pictures of {w} x {h} at {} fps. They are saved as numbered PNG files you can join into a video in any editor.", project.fps));
    if project.length * project.fps as f32 > MAX_FRAMES as f32 {
        ui.colored_label(Color32::YELLOW, format!("Only the first {MAX_FRAMES} frames are made. Lower the fps or length for the whole film."));
    }
    if cfg!(target_arch = "wasm32") {
        ui.weak("Rendering needs the app; it is switched off in the web preview.");
    } else if ui.button("Render film").clicked() {
        let job = Arc::new(FilmJob { total: n, done: AtomicUsize::new(0), cancel: AtomicBool::new(false), finished: AtomicBool::new(false), files: Mutex::new(Vec::new()), error: Mutex::new(String::new()) });
        film.status.clear();
        film.job = Some(job.clone());
        let (p, q, e, c) = (project.clone(), film.quality, film.engine, ctx.clone());
        std::thread::spawn(move || {
            render_frames(&p, q, e, &job);
            c.request_repaint();
        });
    }
    if !film.status.is_empty() {
        ui.label(&film.status);
    }
}

/// The work camera, moved to look through the film's camera at time `t`.
pub fn through_camera(project: &Project, t: f32, selected: Option<usize>, current: &crate::render::Camera) -> Option<crate::render::Camera> {
    let cam = camera_index(project, t, selected).and_then(|i| raytrace::scene_camera(project, Some(i)))?;
    let back = -cam.forward;
    Some(crate::render::Camera { target: cam.eye + cam.forward * current.distance, yaw: back.x.atan2(back.z), pitch: back.y.clamp(-1.0, 1.0).asin(), distance: current.distance })
}

#[allow(dead_code)]
fn unused(_: V3) -> V3 {
    v3(0.0, 0.0, 0.0)
}

/// Lip sync from typed dialogue and sound effects on the timeline.
fn voice_tab(ui: &mut egui::Ui, clock: &Clock, film: &mut FilmUi, selected: Option<usize>, project: &mut Project) {
    use crate::sound::{Sfx, SoundClip};
    ui.strong("Lip sync");
    match selected.and_then(|i| project.objects.get(i).map(|o| (i, o.name.clone()))) {
        Some((_, name)) => ui.label(format!("Mouth or jaw: {name}")),
        None => ui.weak("Select the object that is the mouth (or a rig jaw)."),
    };
    crate::keyboard::text_area(ui, &mut film.line, "Type what the character says");
    ui.horizontal_wrapped(|ui| {
        ui.label("Start");
        ui.add(egui::DragValue::new(&mut film.line_start).range(0.0..=60.0).speed(0.05).suffix(" s"));
        if ui.small_button("Playhead").clicked() {
            film.line_start = clock.time;
        }
        ui.label("Speed");
        ui.add(egui::DragValue::new(&mut film.line_rate).range(3.0..=30.0).suffix(" sounds/s"));
        ui.checkbox(&mut film.blips, "Talk blips");
    });
    let ready = selected.is_some() && film.line.chars().any(|c| c.is_alphabetic());
    if ui.add_enabled(ready, egui::Button::new("Make mouth animation")).clicked() {
        if let Some(o) = selected.and_then(|i| project.objects.get_mut(i)) {
            let made = crate::lipsync::apply(o, &film.line, film.line_start, film.line_rate);
            let end = made.last().map_or(0.0, |m| m.0);
            if film.blips {
                project.sounds.retain(|c| c.kind != Sfx::Blip || c.start < film.line_start || c.start > end);
                for (t, shape) in made.iter().filter(|m| m.1.vowel) {
                    project.sounds.push(SoundClip { kind: Sfx::Blip, start: *t, volume: 0.35, pitch: 0.8 + shape.open * 0.5 });
                }
            }
            project.length = project.length.max(end + 0.5).min(60.0);
            film.layer = 0;
            film.status = format!("Mouth keys are on the \"{}\" layer.", crate::lipsync::LAYER_NAME);
        }
    }
    ui.weak("The letters become mouth shapes on their own layer, so the base animation is not touched. It follows the text, not recorded audio.");
    ui.separator();
    ui.strong("Sounds");
    ui.horizontal_wrapped(|ui| {
        for s in Sfx::ALL {
            ui.selectable_value(&mut film.sfx, s, s.name());
        }
    });
    if ui.button(format!("Add {} at the playhead", film.sfx.name())).clicked() {
        project.sounds.push(SoundClip { kind: film.sfx, start: clock.time, volume: 0.8, pitch: 1.0 });
        project.sounds.sort_by(|a, b| a.start.total_cmp(&b.start));
    }
    let mut gone = None;
    egui::ScrollArea::vertical().max_height(110.0).id_salt("sounds").show(ui, |ui| {
        for (i, c) in project.sounds.iter_mut().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.label(c.kind.name());
                ui.add(egui::DragValue::new(&mut c.start).range(0.0..=60.0).speed(0.02).suffix(" s"));
                ui.add(egui::Slider::new(&mut c.volume, 0.0..=1.0).text("vol"));
                ui.add(egui::DragValue::new(&mut c.pitch).range(0.25..=4.0).speed(0.01).prefix("pitch "));
                if ui.small_button("Remove").clicked() {
                    gone = Some(i);
                }
            });
        }
    });
    if let Some(i) = gone {
        project.sounds.remove(i);
    }
    if !project.sounds.is_empty() && ui.button("Remove all sounds").clicked() {
        project.sounds.clear();
    }
    ui.weak("Sounds are made by Axion and mixed into a .wav saved with the film's pictures. Importing audio and playing sound in the app are not supported yet.");
}
