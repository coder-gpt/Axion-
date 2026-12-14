//! Start screen and editor.

use crate::export::{export, Format};
use crate::keyboard::name_field;
use crate::math::{v3, V3};
use crate::mesh::{Mesh, Shape};
use crate::platform;
use crate::render::{pick, Camera, Canvas, Hit, View};
use crate::scene::{Library, Object, Project, Template};
use crate::sculpt::{self, Brush};
use crate::update;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

const STORAGE_KEY: &str = "projects";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Move,
    Rotate,
    Resize,
    Sculpt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Free,
    X,
    Y,
    Z,
}

impl Axis {
    fn dir(self) -> V3 {
        match self {
            Axis::Free => V3::default(),
            Axis::X => V3::X,
            Axis::Y => V3::Y,
            Axis::Z => V3::Z,
        }
    }
}

/// What the current pointer drag is doing.
enum Drag {
    Orbit,
    Pan,
    Transform { start: Object, total: Vec2 },
    Stroke { last: Pos2 },
    Grab { start: Mesh, center: V3, total: Vec2 },
}

struct Editor {
    project: usize,
    camera: Camera,
    tool: Tool,
    axis: Axis,
    snap: bool,
    brush: Brush,
    radius: f32,
    strength: f32,
    mirror: bool,
    selected: Option<usize>,
    drag: Option<Drag>,
    undo: Vec<Vec<Object>>,
    redo: Vec<Vec<Object>>,
    show_panel: bool,
}

impl Editor {
    fn new(project: usize) -> Self {
        Editor {
            project,
            camera: Camera::default(),
            tool: Tool::Move,
            axis: Axis::Free,
            snap: true,
            brush: Brush::Draw,
            radius: 1.2,
            strength: 0.5,
            mirror: false,
            selected: None,
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            show_panel: false,
        }
    }

    fn checkpoint(&mut self, p: &Project) {
        self.undo.push(p.objects.clone());
        if self.undo.len() > 40 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn step_history(&mut self, p: &mut Project, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(objects) = from.pop() {
            to.push(std::mem::replace(&mut p.objects, objects));
            self.selected = self.selected.filter(|&i| i < p.objects.len());
            self.drag = None;
        }
    }
}

pub struct App {
    projects: Vec<Project>,
    library: Library,
    editor: Option<Editor>,
    new_name: String,
    template: Template,
    confirm_delete: Option<usize>,
    message: String,
    texture: Option<egui::TextureHandle>,
    update: update::Shared,
    /// The version the user chose "Later" for.
    skipped: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut message = String::new();
        let projects = match cc.storage.and_then(|s| s.get_string(STORAGE_KEY)) {
            Some(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                message = format!("Saved projects could not be read: {e}");
                Vec::new()
            }),
            None => Vec::new(),
        };
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.all_styles_mut(|s| {
            // Finger-sized controls for phones.
            s.spacing.button_padding = Vec2::new(10.0, 7.0);
            s.spacing.item_spacing = Vec2::new(8.0, 8.0);
            s.spacing.interact_size.y = 30.0;
        });
        let update = update::Shared::default();
        update::check(update.clone(), cc.egui_ctx.clone());
        App {
            update,
            skipped: None,
            projects,
            library: Library::new(),
            editor: None,
            new_name: String::new(),
            template: Template::Block,
            confirm_delete: None,
            message,
            texture: None,
        }
    }

    fn start_screen(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_max_width((ui.available_width() - 12.0).min(520.0));
                ui.add_space(12.0);
                ui.heading("Blend-rust");
                ui.label("Model, sculpt and export to Roblox.");
                if cfg!(target_os = "android") {
                    self.update_row(ui);
                }
                ui.add_space(12.0);

                ui.group(|ui| {
                    ui.strong("New project");
                    name_field(ui, &mut self.new_name, "Project name");
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.template, Template::Block, "One block");
                        ui.selectable_value(&mut self.template, Template::Empty, "Empty");
                        ui.selectable_value(&mut self.template, Template::Baseplate, "Baseplate");
                    });
                    if ui.button("Create project").clicked() {
                        let typed = self.new_name.trim();
                        let name = if typed.is_empty() {
                            format!("Project {}", self.projects.len() + 1)
                        } else {
                            typed.to_string()
                        };
                        self.projects.push(Project::new(name, self.template));
                        self.open(self.projects.len() - 1);
                        self.new_name.clear();
                    }
                });

                ui.add_space(12.0);
                ui.strong("Your projects");
                if self.projects.is_empty() {
                    ui.weak("None yet.");
                }
                let (mut open, mut copy, mut delete) = (None, None, None);
                for (i, p) in self.projects.iter().enumerate().rev() {
                    ui.group(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(&p.name).size(17.0));
                        ui.weak(format!("{} object(s)", p.objects.len()));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open").clicked() {
                                open = Some(i);
                            }
                            if ui.button("Duplicate").clicked() {
                                copy = Some(i);
                            }
                            if self.confirm_delete == Some(i) {
                                if ui.button("Really delete").clicked() {
                                    delete = Some(i);
                                }
                                if ui.button("Keep").clicked() {
                                    self.confirm_delete = None;
                                }
                            } else if ui.button("Delete").clicked() {
                                self.confirm_delete = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = open {
                    self.open(i);
                }
                if let Some(i) = copy {
                    let mut p = self.projects[i].clone();
                    p.name += " copy";
                    self.projects.push(p);
                    self.confirm_delete = None;
                }
                if let Some(i) = delete {
                    self.projects.remove(i);
                    self.confirm_delete = None;
                }
                if !self.message.is_empty() {
                    ui.colored_label(Color32::YELLOW, &self.message);
                }
            });
        });
    }

    fn update_status(&self) -> update::Status {
        self.update.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn update_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.weak(format!("Version {}", update::CURRENT));
            let status = self.update_status();
            let busy = matches!(status, update::Status::Checking | update::Status::Downloading(_));
            if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                self.skipped = None;
                update::check(self.update.clone(), ui.ctx().clone());
            }
            match status {
                update::Status::Checking => {
                    ui.spinner();
                }
                update::Status::UpToDate => {
                    ui.weak("Up to date.");
                }
                update::Status::Failed(e) => {
                    ui.colored_label(Color32::YELLOW, e);
                }
                _ => {}
            }
        });
    }

    /// Shown on either screen once a newer build is found.
    fn update_prompt(&mut self, ctx: &egui::Context) {
        let (release, downloading) = match self.update_status() {
            update::Status::Available(r) if self.skipped.as_ref() != Some(&r.version) => (r, false),
            update::Status::Downloading(r) => (r, true),
            _ => return,
        };
        egui::Window::new("Update available")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("Version {} is ready. You have {}.", release.version, update::CURRENT));
                if downloading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Downloading...");
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() {
                        update::install(release.clone(), self.update.clone(), ui.ctx().clone());
                    }
                    if ui.button("Later").clicked() {
                        self.skipped = Some(release.version.clone());
                    }
                });
            });
    }

    fn open(&mut self, i: usize) {
        self.editor = Some(Editor::new(i));
        self.confirm_delete = None;
        self.message.clear();
    }

    fn editor_screen(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = self.editor.as_mut() else { return };
        let project = &mut self.projects[ed.project];
        let library = &self.library;
        let message = &mut self.message;
        let wide = ui.available_width() > 800.0;
        let mut leave = false;

        egui::Panel::top("top").show_inside(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                leave = ui.button("< Projects").clicked();
                ui.strong(&project.name);
                if ui.add_enabled(!ed.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                    ed.step_history(project, false);
                }
                if ui.add_enabled(!ed.redo.is_empty(), egui::Button::new("Redo")).clicked() {
                    ed.step_history(project, true);
                }
                ui.menu_button("Add", |ui| {
                    for shape in Shape::ALL {
                        if ui.button(shape.name()).clicked() {
                            ed.checkpoint(project);
                            project.add(shape);
                            ed.selected = Some(project.objects.len() - 1);
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Export", |ui| {
                    for format in Format::ALL {
                        if ui.button(format.label()).clicked() {
                            let out = export(project, library, format);
                            *message = match platform::save_files(&out.files) {
                                Ok(done) => done,
                                Err(e) => format!("Export failed: {e}"),
                            };
                            for note in out.notes {
                                message.push('\n');
                                message.push_str(&note);
                            }
                            ui.close();
                        }
                    }
                });
                if !wide {
                    ui.toggle_value(&mut ed.show_panel, "Objects");
                }
            });
        });

        egui::Panel::bottom("tools").show_inside(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (tool, name) in [
                    (Tool::Select, "Select"),
                    (Tool::Move, "Move"),
                    (Tool::Rotate, "Rotate"),
                    (Tool::Resize, "Resize"),
                    (Tool::Sculpt, "Sculpt"),
                ] {
                    ui.selectable_value(&mut ed.tool, tool, name);
                }
            });
            match ed.tool {
                Tool::Move | Tool::Rotate | Tool::Resize => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Axis");
                        for (axis, name) in [(Axis::Free, "Free"), (Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
                            ui.selectable_value(&mut ed.axis, axis, name);
                        }
                        ui.checkbox(&mut ed.snap, "Snap");
                    });
                }
                Tool::Sculpt => {
                    ui.horizontal_wrapped(|ui| {
                        for b in Brush::ALL {
                            ui.selectable_value(&mut ed.brush, b, format!("{b:?}"));
                        }
                    });
                    ui.add(egui::Slider::new(&mut ed.radius, 0.2..=8.0).logarithmic(true).text("Size"));
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Slider::new(&mut ed.strength, 0.05..=1.0).text("Strength"));
                        ui.checkbox(&mut ed.mirror, "Mirror X");
                    });
                }
                Tool::Select => {
                    ui.weak("Tap an object to select it. Drag to orbit, pinch or scroll to zoom.");
                }
            }
            if !message.is_empty() {
                ui.horizontal(|ui| {
                    if ui.small_button("x").clicked() {
                        message.clear();
                    }
                    ui.add(egui::Label::new(egui::RichText::new(message.as_str()).color(Color32::YELLOW)).wrap());
                });
            }
        });

        if wide {
            egui::Panel::right("objects").default_size(230.0).show_inside(ui, |ui| object_panel(ui, ed, project));
        } else if ed.show_panel {
            egui::Panel::bottom("objects_narrow")
                .exact_size((ui.available_height() * 0.45).round())
                .show_inside(ui, |ui| object_panel(ui, ed, project));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| viewport(ui, ed, project, library, &mut self.texture));

        if leave {
            self.editor = None;
            self.message.clear();
        }
    }
}

/// Object list and exact values for the selection.
fn object_panel(ui: &mut egui::Ui, ed: &mut Editor, project: &mut Project) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.strong("Objects");
        if project.objects.is_empty() {
            ui.weak("Use Add to create one.");
        }
        for (i, o) in project.objects.iter().enumerate() {
            if ui.selectable_label(ed.selected == Some(i), &o.name).clicked() {
                ed.selected = Some(i);
            }
        }
        let Some(i) = ed.selected.filter(|&i| i < project.objects.len()) else { return };
        ui.separator();

        let before = project.objects.clone();
        let mut edited = false;
        let mut began = false;
        let mut track = |r: egui::Response| {
            edited |= r.changed();
            began |= r.drag_started() || r.gained_focus();
        };
        let o = &mut project.objects[i];
        let renamed = name_field(ui, &mut o.name, "Object name");
        let typed_here = cfg!(target_os = "android") && renamed.changed();
        track(renamed);
        for (label, value, speed, low) in [
            ("Position", &mut o.pos, 0.1, -2048.0),
            ("Rotation", &mut o.rot, 1.0, -360.0),
            ("Size", &mut o.size, 0.1, 0.05),
        ] {
            ui.label(label);
            ui.horizontal(|ui| {
                for v in [&mut value.x, &mut value.y, &mut value.z] {
                    track(ui.add(egui::DragValue::new(v).speed(speed).range(low..=2048.0)));
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Color");
            track(ui.color_edit_button_srgb(&mut o.color));
        });

        // One undo step per edit, taken from before the first change.
        let pending = egui::Id::new("panel_edit");
        if began {
            ui.data_mut(|d| d.insert_temp(pending, true));
        }
        if edited && (began || typed_here || ui.data_mut(|d| d.remove_temp::<bool>(pending)).is_some()) {
            ed.undo.push(before);
            ed.redo.clear();
        }

        ui.horizontal(|ui| {
            if ui.button("Duplicate").clicked() {
                ed.checkpoint(project);
                let mut copy = project.objects[i].clone();
                copy.name = project.unique_name(copy.shape.name());
                copy.pos.x += copy.size.x;
                project.objects.push(copy);
                ed.selected = Some(project.objects.len() - 1);
            }
            if ui.button("Delete").clicked() {
                ed.checkpoint(project);
                project.objects.remove(i);
                ed.selected = None;
            }
        });
        if ed.selected == Some(i) && project.objects[i].sculpted.is_some() && ui.button("Reset sculpt").clicked() {
            ed.checkpoint(project);
            project.objects[i].sculpted = None;
        }
    });
}

fn world_meshes(project: &Project, library: &Library) -> Vec<Mesh> {
    project.objects.iter().map(|o| o.world_mesh(library.get(o.shape))).collect()
}

fn viewport(
    ui: &mut egui::Ui,
    ed: &mut Editor,
    project: &mut Project,
    library: &Library,
    texture: &mut Option<egui::TextureHandle>,
) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    navigate(ui, ed, &response, rect);
    let view = ed.camera.view(rect);
    interact(ui, ed, project, library, &response, &view);

    // Draw after input so this frame shows the newest state.
    let view = ed.camera.view(rect);
    let meshes = world_meshes(project, library);
    let mut canvas = Canvas::new(rect, ui.ctx().pixels_per_point().min(1.25));
    for i in -16..=16 {
        let s = i as f32 * 2.0;
        let color = |axis: Color32| if i == 0 { axis } else { Color32::from_gray(62) };
        canvas.line(&view, v3(s, 0.0, -32.0), v3(s, 0.0, 32.0), color(Color32::from_rgb(70, 100, 190)));
        canvas.line(&view, v3(-32.0, 0.0, s), v3(32.0, 0.0, s), color(Color32::from_rgb(180, 70, 70)));
    }
    for (i, (o, m)) in project.objects.iter().zip(&meshes).enumerate() {
        canvas.mesh(&view, m, o.color, ed.selected == Some(i));
    }
    let image = canvas.image;
    let options = egui::TextureOptions::LINEAR;
    match texture {
        Some(t) => t.set(image, options),
        None => *texture = Some(ui.ctx().load_texture("viewport", image, options)),
    }
    let painter = ui.painter_at(rect);
    if let Some(t) = texture {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(t.id(), rect, uv, Color32::WHITE);
    }
    overlay(&painter, ed, project, &meshes, &view, response.hover_pos().or(response.interact_pointer_pos()));
}

/// Camera controls: two fingers, scroll wheel, right and middle drag.
fn navigate(ui: &egui::Ui, ed: &mut Editor, response: &egui::Response, rect: Rect) {
    let view = ed.camera.view(rect);
    if let Some(touch) = ui.input(|i| i.multi_touch()) {
        ed.drag = None;
        ed.camera.distance /= touch.zoom_delta;
        pan(&mut ed.camera, &view, touch.translation_delta);
    } else if response.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        ed.camera.distance *= (-scroll * 0.002).exp() / zoom;
    }
    ed.camera.distance = ed.camera.distance.clamp(2.0, 300.0);
}

fn pan(camera: &mut Camera, view: &View, delta: Vec2) {
    let k = view.units_per_point(camera.target);
    camera.target = camera.target - view.right * (delta.x * k) + view.up * (delta.y * k);
}

fn interact(
    ui: &egui::Ui,
    ed: &mut Editor,
    project: &mut Project,
    library: &Library,
    response: &egui::Response,
    view: &View,
) {
    if ui.input(|i| i.multi_touch().is_some()) {
        return;
    }
    let hit_at = |project: &Project, at: Pos2| -> Option<Hit> {
        pick(&world_meshes(project, library), view.eye, view.ray(at))
    };

    if response.clicked() {
        if let Some(at) = response.interact_pointer_pos() {
            let hit = hit_at(project, at);
            if ed.tool == Tool::Sculpt {
                if let Some(h) = hit {
                    ed.checkpoint(project);
                    stamp(ed, project, library, h);
                }
            } else {
                ed.selected = hit.map(|h| h.object);
            }
        }
    }

    if response.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin());
        ed.drag = origin.map(|at| {
            if response.dragged_by(egui::PointerButton::Middle) {
                return Drag::Pan;
            }
            if response.dragged_by(egui::PointerButton::Secondary) || ed.tool == Tool::Select {
                return Drag::Orbit;
            }
            // Dragging on empty space always orbits.
            let Some(h) = hit_at(project, at) else { return Drag::Orbit };
            ed.selected = Some(h.object);
            ed.checkpoint(project);
            if ed.tool != Tool::Sculpt {
                return Drag::Transform { start: project.objects[h.object].clone(), total: Vec2::ZERO };
            }
            if ed.brush == Brush::Grab {
                let o = &mut project.objects[h.object];
                let start = sculpt::begin(o, library.get(o.shape)).clone();
                return Drag::Grab { start, center: h.point, total: at - at };
            }
            stamp(ed, project, library, h);
            Drag::Stroke { last: at }
        });
    }

    if response.dragged() {
        let delta = response.drag_delta();
        let pointer = response.interact_pointer_pos();
        let mut drag = ed.drag.take();
        match &mut drag {
            Some(Drag::Orbit) => {
                ed.camera.yaw -= delta.x * 0.008;
                ed.camera.pitch = (ed.camera.pitch + delta.y * 0.008).clamp(-1.5, 1.5);
            }
            Some(Drag::Pan) => pan(&mut ed.camera, view, delta),
            Some(Drag::Transform { start, total }) => {
                *total += delta;
                if let Some(o) = ed.selected.and_then(|i| project.objects.get_mut(i)) {
                    transform(o, start, *total, ed.tool, ed.axis, ed.snap, view);
                }
            }
            Some(Drag::Stroke { last }) => {
                // Space dabs evenly however fast the pointer moves.
                if let Some(at) = pointer {
                    while last.distance(at) >= 7.0 {
                        *last += (at - *last).normalized() * 7.0;
                        if let Some(h) = hit_at(project, *last) {
                            if ed.selected == Some(h.object) {
                                stamp(ed, project, library, h);
                            }
                        }
                    }
                }
            }
            Some(Drag::Grab { start, center, total }) => {
                *total += delta;
                let k = view.units_per_point(*center);
                let mut pull = view.right * (total.x * k) - view.up * (total.y * k);
                if let Some(o) = ed.selected.and_then(|i| project.objects.get_mut(i)) {
                    sculpt::grab(o, start, *center, pull, ed.radius);
                    if ed.mirror {
                        let flip = |p: V3| v3(2.0 * o.pos.x - p.x, p.y, p.z);
                        let pulled = o.sculpted.clone().unwrap_or_else(|| start.clone());
                        pull.x = -pull.x;
                        sculpt::grab(o, &pulled, flip(*center), pull, ed.radius);
                    }
                }
            }
            None => {}
        }
        ed.drag = drag;
    }

    if response.drag_stopped() {
        ed.drag = None;
    }
}

/// Applies the brush at a hit, mirrored across the object's own X centre if asked.
fn stamp(ed: &mut Editor, project: &mut Project, library: &Library, hit: Hit) {
    ed.selected = Some(hit.object);
    let o = &mut project.objects[hit.object];
    if ed.brush == Brush::Grab {
        return;
    }
    sculpt::begin(o, library.get(o.shape));
    sculpt::dab(o, ed.brush, hit.point, hit.normal, ed.radius, ed.strength);
    if ed.mirror {
        let r = o.rotation();
        let flip = |v: V3| v3(-v.x, v.y, v.z);
        let point = r.apply(flip(r.unapply(hit.point - o.pos))) + o.pos;
        let normal = r.apply(flip(r.unapply(hit.normal)));
        sculpt::dab(o, ed.brush, point, normal, ed.radius, ed.strength);
    }
}

/// Recomputes the dragged object from where it started, so snapping never drifts.
fn transform(o: &mut Object, start: &Object, total: Vec2, tool: Tool, axis: Axis, snap: bool, view: &View) {
    let snapped = |v: f32, step: f32| if snap { (v / step).round() * step } else { v };
    let k = view.units_per_point(start.pos);
    // Pointer distance along the chosen axis as it appears on screen, in world units.
    let along = || {
        let a = view.project(start.pos)?;
        let b = view.project(start.pos + axis.dir())?;
        let screen = b - a;
        let len2 = screen.length_sq();
        (len2 > 4.0).then(|| total.dot(screen) / len2)
    };
    match tool {
        Tool::Move => {
            let mut offset = match axis {
                Axis::Free => view.right * (total.x * k) - view.up * (total.y * k),
                _ => axis.dir() * snapped(along().unwrap_or(0.0), 0.5),
            };
            if axis == Axis::Free {
                offset = v3(snapped(offset.x, 0.5), snapped(offset.y, 0.5), snapped(offset.z, 0.5));
            }
            o.pos = start.pos + offset;
        }
        Tool::Rotate => {
            let turn = |d: f32| snapped(d * 0.6, 15.0);
            let wrap = |d: f32| (d + 180.0).rem_euclid(360.0) - 180.0;
            let r = start.rot;
            o.rot = match axis {
                Axis::Free => v3(wrap(r.x + turn(total.y)), wrap(r.y + turn(total.x)), r.z),
                Axis::X => v3(wrap(r.x + turn(total.x + total.y)), r.y, r.z),
                Axis::Y => v3(r.x, wrap(r.y + turn(total.x - total.y)), r.z),
                Axis::Z => v3(r.x, r.y, wrap(r.z + turn(-total.x - total.y))),
            };
        }
        Tool::Resize => {
            let min = 0.1;
            let grow = |s: f32, d: f32| snapped(s + d, 0.5).max(if snap { 0.5 } else { min });
            o.size = start.size;
            match axis {
                Axis::Free => {
                    let f = ((total.x - total.y) * 0.006).exp();
                    let s = start.size * f;
                    o.size = v3(grow(s.x, 0.0), grow(s.y, 0.0), grow(s.z, 0.0));
                }
                // Drag along the local axis; both sides grow around the centre.
                _ => {
                    let dir = o.rotation().apply(axis.dir());
                    let d = match (view.project(start.pos), view.project(start.pos + dir)) {
                        (Some(a), Some(b)) if (b - a).length_sq() > 4.0 => {
                            2.0 * total.dot(b - a) / (b - a).length_sq()
                        }
                        _ => 0.0,
                    };
                    match axis {
                        Axis::X => o.size.x = grow(start.size.x, d),
                        Axis::Y => o.size.y = grow(start.size.y, d),
                        _ => o.size.z = grow(start.size.z, d),
                    }
                }
            }
        }
        Tool::Select | Tool::Sculpt => {}
    }
}

/// Gizmo lines and the brush outline, drawn over the 3D image.
fn overlay(
    painter: &egui::Painter,
    ed: &Editor,
    project: &Project,
    meshes: &[Mesh],
    view: &View,
    pointer: Option<Pos2>,
) {
    if ed.tool == Tool::Sculpt {
        if let Some(at) = pointer {
            if let Some(h) = pick(meshes, view.eye, view.ray(at)) {
                let r = ed.radius / view.units_per_point(h.point);
                painter.circle_stroke(at, r, Stroke::new(1.5_f32, Color32::from_white_alpha(180)));
            }
        }
        return;
    }
    let Some(o) = ed.selected.and_then(|i| project.objects.get(i)) else { return };
    let length = view.units_per_point(o.pos) * 70.0;
    for (axis, name, color) in [
        (Axis::X, "X", Color32::from_rgb(235, 80, 80)),
        (Axis::Y, "Y", Color32::from_rgb(90, 210, 90)),
        (Axis::Z, "Z", Color32::from_rgb(90, 140, 250)),
    ] {
        // Resize works on the object's own axes, the others on world axes.
        let dir = if ed.tool == Tool::Resize { o.rotation().apply(axis.dir()) } else { axis.dir() };
        if let (Some(a), Some(b)) = (view.project(o.pos), view.project(o.pos + dir * length)) {
            let width = if ed.axis == axis { 5.0_f32 } else { 2.0 };
            painter.line_segment([a, b], Stroke::new(width, color));
            painter.text(b, egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(14.0), color);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.editor.is_some() {
            self.editor_screen(ui);
        } else {
            self.start_screen(ui);
        }
        self.update_prompt(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(text) = serde_json::to_string(&self.projects) {
            storage.set_string(STORAGE_KEY, text);
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(3)
    }
}
