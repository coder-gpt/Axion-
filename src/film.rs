//! Axion Filmmaker: a film-making mode built on the animation timeline. It has an animation
//! set editor (exact values and keys for the selected object), a motion editor (every
//! object's keys on one timeline), a graph editor (the motion as curves), shots that cut
//! between cameras, and a renderer that writes the film out as a numbered picture sequence.

use crate::animate::Clock;
use crate::icons::{icon_button, Icon};
use crate::math::{v3, V3};
use crate::raytrace::{self, Engine, Job, Quality, Scene};
use crate::mesh::Shape;
use crate::scene::{Ease, Library, Object, Project, Shot};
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
        for (tab, name) in [(Tab::Set, "Animation set"), (Tab::Motion, "Motion editor"), (Tab::Graph, "Graph editor"), (Tab::Shots, "Shots"), (Tab::Render, "Render film")] {
            ui.selectable_value(&mut film.tab, tab, name);
        }
    });
    ui.separator();
    // Undo bookkeeping: remember the selected object before this frame's edits.
    let watched = selected.filter(|&i| i < project.objects.len());
    let before = watched.map(|i| {
        let o = &project.objects[i];
        (o.pos, o.rot, o.size, o.fov, o.keys.clone())
    });
    match film.tab {
        Tab::Set => animation_set(ui, clock, film, selected, project),
        Tab::Motion => motion_editor(ui, clock, film, selected, project),
        Tab::Graph => graph_editor(ui, clock, film, selected, project),
        Tab::Shots => shots(ui, clock, project),
        Tab::Render => render_tab(ui, film, project, ctx),
    }
    if let (Some(i), Some(b)) = (watched, before) {
        if let Some(o) = project.objects.get(i) {
            let now = (o.pos, o.rot, o.size, o.fov, &o.keys);
            let changed = b.0 != now.0 || b.1 != now.1 || b.2 != now.2 || b.3 != now.3 || b.4.len() != now.4.len() || b.4.iter().zip(now.4.iter()).any(|(x, y)| x.t != y.t || x.pos != y.pos || x.rot != y.rot || x.size != y.size || x.ease != y.ease);
            if changed && film.pending.is_none() {
                let mut all = project.objects.clone();
                all[i].pos = b.0;
                all[i].rot = b.1;
                all[i].size = b.2;
                all[i].fov = b.3;
                all[i].keys = b.4;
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
        let o = &mut project.objects[i];
        ui.strong(&o.name);
        let before = o.clone_transform();
        let mut changed = false;
        for (name, group, range, speed) in [("Position", Group::Position, 200.0, 0.1), ("Rotation", Group::Rotation, 360.0, 1.0), ("Size", Group::Size, 100.0, 0.05)] {
            ui.horizontal(|ui| {
                ui.label(name);
                let v = match group {
                    Group::Position => &mut o.pos,
                    Group::Rotation => &mut o.rot,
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
        ui.weak(format!("{} keys. Drag the numbers, then move the playhead and change them again to animate.", o.keys.len()));
    });
}

/// Every object's keys on one timeline.
fn motion_editor(ui: &mut egui::Ui, clock: &mut Clock, film: &mut FilmUi, selected: &mut Option<usize>, project: &mut Project) {
    let rows: Vec<usize> = (0..project.objects.len()).filter(|&i| !project.objects[i].keys.is_empty() || *selected == Some(i)).collect();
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
            for k in 0..project.objects[i].keys.len() {
                let key = project.objects[i].keys[k];
                let at = Pos2::new(axis.x(key.t), y + 11.5);
                let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(20.0)), ui.id().with(("key", i, k)), Sense::click_and_drag());
                if hit.clicked() || hit.drag_started() {
                    *selected = Some(i);
                    film.sel = Some((i, k));
                }
                if hit.dragged() {
                    if let Some(p) = hit.interact_pointer_pos() {
                        let (lo, hi) = time_limits(&project.objects[i].keys, k, length);
                        project.objects[i].keys[k].t = axis.t(p.x, fps).clamp(lo, hi);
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
    let valid = film.sel.filter(|&(i, k)| project.objects.get(i).is_some_and(|o| k < o.keys.len()));
    ui.horizontal_wrapped(|ui| {
        let Some((i, k)) = valid else {
            ui.weak("Tap a key to edit it. Drag keys to retime them.");
            return;
        };
        let fps = project.fps.max(1) as f32;
        let key = &mut project.objects[i].keys[k];
        ui.label(format!("Key at frame {}", (key.t * fps).round() as i32));
        egui::ComboBox::from_id_salt("ease").selected_text(format!("Ease: {}", key.ease.name())).show_ui(ui, |ui| {
            for e in Ease::ALL {
                ui.selectable_value(&mut key.ease, e, e.name());
            }
        });
        if ui.button("Copy to playhead").clicked() {
            let mut copy = *key;
            copy.t = clock.time;
            let keys = &mut project.objects[i].keys;
            if let Some(existing) = keys.iter().position(|x| (x.t - copy.t).abs() < GAP) {
                keys[existing] = copy;
            } else {
                keys.push(copy);
                keys.sort_by(|a, b| a.t.total_cmp(&b.t));
            }
            film.sel = None;
        }
        if ui.button("Delete key").clicked() {
            project.objects[i].keys.remove(k);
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
    let o = &project.objects[i];
    if o.keys.is_empty() {
        painter.text(plot.center(), egui::Align2::CENTER_CENTER, "No keys yet. Change a value in Animation set.", egui::FontId::proportional(12.0), Color32::from_gray(150));
        return;
    }
    // Value range of everything shown.
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for k in &o.keys {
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
                let (pos, rot, size) = o.pose_at(t)?;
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
    let key_count = project.objects[i].keys.len();
    for k in 0..key_count {
        for a in 0..3 {
            if !film.axes[a] {
                continue;
            }
            let key = project.objects[i].keys[k];
            let at = Pos2::new(axis.x(key.t), y_of(comp(group.pick(&key), a)));
            let hit = ui.interact(Rect::from_center_size(at, Vec2::splat(22.0)), ui.id().with(("gk", k, a)), Sense::click_and_drag());
            if hit.clicked() || hit.drag_started() {
                film.sel = Some((i, k));
            }
            if hit.dragged() {
                if let Some(p) = hit.interact_pointer_pos() {
                    let keys = &mut project.objects[i].keys;
                    let (tlo, thi) = time_limits(keys, k, length);
                    keys[k].t = axis.t(p.x, fps).clamp(tlo, thi);
                    set_comp(group.pick_mut(&mut keys[k]), a, v_of(p.y.clamp(plot.top(), plot.bottom())));
                }
            }
            let chosen = film.sel == Some((i, k));
            painter.circle(at, if chosen { 6.5 } else { 4.5 }, if chosen { Color32::from_rgb(255, 220, 80) } else { AXIS_COLORS[a] }, Stroke::new(1.0_f32, Color32::BLACK));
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
                    Ok(where_) => format!("{} pictures. {where_}", files.len()),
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
