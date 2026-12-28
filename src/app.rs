//! App state and the editor screen.

use crate::ai::Ai;
use crate::animate::{self, Clock, Request};
use crate::physics::Sim;
use crate::export::{export, Format};
use crate::icons::{icon_button, Icon};
use crate::keyboard::name_field;
use crate::math::{v3, V3};
use crate::mesh::{Mesh, Primitive, Shape};
use crate::meshedit::{self, Op, SelMode, Selection};
use crate::modifiers::{Axis3, Kind, Modifier};
use crate::raytrace::{self, Cam, Job, Quality, Scene};
use crate::render::TexMap;
use crate::rig;
use crate::texture::{Pattern, Texture};
use crate::live::{self, Live};
use crate::particles;
use std::sync::Arc;
use crate::platform;
use crate::render::{pick, Camera, Canvas, Hit, View};
use crate::scene::{Component, Effect, Library, Material, Object, Project, Template};
use crate::sculpt::{self, Brush};
use crate::splash::Page;
use crate::theme;
use crate::update;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

const STORAGE_KEY: &str = "projects";
const LAST_KEY: &str = "last_project";
const AI_KEY: &str = "ai_key";
const LANG_KEY: &str = "language";
const SIZE_KEY: &str = "app_size";
const EXT_KEY: &str = "extensions";
const GUEST_KEY: &str = "guest";
const TOKEN_KEY: &str = "session_token";
const USER_KEY: &str = "session_user";
pub const ORANGE: Color32 = Color32::from_rgb(255, 160, 40);
const AXIS_COLORS: [(Axis, &str, Color32); 3] = [
    (Axis::X, "X", Color32::from_rgb(230, 76, 92)),
    (Axis::Y, "Y", Color32::from_rgb(128, 180, 50)),
    (Axis::Z, "Z", Color32::from_rgb(70, 130, 230)),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Resize,
    Sculpt,
    /// Vertex, edge and face editing; the move/rotate/resize choice lives in `EditState`.
    Edit,
    /// Grease Pencil drawing.
    Pencil,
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
    /// Moving the selected vertices of the object being edited.
    EditXform { start: Mesh, total: Vec2 },
}

/// Edit mode state: what a tap selects, what a drag does, and what is selected.
pub struct EditState {
    select: SelMode,
    op: Op,
    sel: Selection,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Object,
    Sculpt,
    Edit,
    Pencil,
    Animate,
    /// Axion Filmmaker.
    Film,
}

pub struct Editor {
    pub project: usize,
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
    show_ai: bool,
    /// Animate mode: the timeline is open and edits become keyframes.
    animate: bool,
    clock: Clock,
    /// Running physics preview. Objects change while it runs; Reset puts them back.
    sim: Option<Sim>,
    edit: EditState,
    render: RenderUi,
    tex: TexUi,
    pub settings_open: bool,
    /// Viewport look: ambient occlusion, glow and a sky.
    pub eevee: bool,
    shaders_open: bool,
    geo_open: bool,
    film_mode: bool,
    film: crate::film::FilmUi,
    /// The user's own view, kept while looking through a film camera.
    work_camera: Option<Camera>,
    ext_open: bool,
    ext_draft: String,
    ext_status: String,
    pencil_color: [u8; 3],
    pencil_width: f32,
    /// View direction the stroke being drawn lies across.
    pencil_plane: Option<V3>,
    /// Objects as they were before the geometry-node edit in progress, for Undo.
    geo_before: Option<Vec<Object>>,
    shader_handle: Option<egui::TextureHandle>,
    live_open: bool,
}

/// The texture editor window.
pub struct TexUi {
    open: bool,
    current: usize,
    color: [u8; 3],
    color2: [u8; 3],
    radius: f32,
    soft: bool,
    pattern: Pattern,
    cells: u32,
    seed: u32,
    size: u32,
    last: Option<Pos2>,
    backup: Option<Texture>,
    handle: Option<egui::TextureHandle>,
    dirty: bool,
    status: String,
}

impl Default for TexUi {
    fn default() -> Self {
        TexUi {
            open: false,
            current: 0,
            color: [200, 196, 186],
            color2: [168, 68, 48],
            radius: 6.0,
            soft: false,
            pattern: Pattern::Bricks,
            cells: 6,
            seed: 1,
            size: 128,
            last: None,
            backup: None,
            handle: None,
            dirty: true,
            status: String::new(),
        }
    }
}

/// The "Render image" window.
#[derive(Default)]
pub struct RenderUi {
    open: bool,
    quality: Option<Quality>,
    engine: raytrace::Engine,
    job: Option<Arc<Job>>,
    texture: Option<egui::TextureHandle>,
    size: (usize, usize),
    pixels: Vec<u8>,
    status: String,
}

impl Editor {
    pub fn new(project: usize) -> Self {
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
            show_ai: false,
            animate: false,
            clock: Clock::default(),
            sim: None,
            edit: EditState { select: SelMode::Vertex, op: Op::Move, sel: Selection::new() },
            render: RenderUi::default(),
            tex: TexUi::default(),
            settings_open: false,
            eevee: false,
            shaders_open: false,
            geo_open: false,
            film_mode: false,
            film: crate::film::FilmUi::default(),
            work_camera: None,
            ext_open: false,
            ext_draft: String::new(),
            ext_status: String::new(),
            pencil_color: [30, 30, 30],
            pencil_width: 0.08,
            pencil_plane: None,
            geo_before: None,
            shader_handle: None,
            live_open: false,
        }
    }

    fn checkpoint(&mut self, p: &Project) {
        self.undo.push(p.objects.clone());
        if self.undo.len() > 40 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Records an outside change so Undo can take it back.
    pub fn remember(&mut self, before: Vec<Object>, count: usize) {
        self.undo.push(before);
        if self.undo.len() > 40 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.selected = self.selected.filter(|&i| i < count);
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Dragging or simulating: the scene must not change underneath.
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.sim.is_some()
    }

    pub fn selected_name(&self, project: &Project) -> Option<String> {
        self.selected.and_then(|i| project.objects.get(i)).map(|o| o.name.clone())
    }

    pub fn select_named(&mut self, project: &Project, name: Option<String>) {
        self.selected = name.and_then(|n| project.objects.iter().position(|o| o.name == n));
        self.edit.sel.clear();
    }

    /// Whether an object is being moved, rotated or resized by hand right now.
    fn transforming(&self) -> bool {
        matches!(self.drag, Some(Drag::Transform { .. }))
    }

    fn set_mode(&mut self, mode: Mode) {
        self.animate = matches!(mode, Mode::Animate | Mode::Film);
        self.film_mode = mode == Mode::Film;
        self.clock.playing = false;
        match mode {
            Mode::Sculpt => self.tool = Tool::Sculpt,
            Mode::Edit => self.tool = Tool::Edit,
            Mode::Pencil => self.tool = Tool::Pencil,
            _ if matches!(self.tool, Tool::Sculpt | Tool::Edit | Tool::Pencil) => self.tool = Tool::Move,
            _ => {}
        }
    }

    fn mode(&self) -> Mode {
        match (self.animate, self.tool) {
            (true, _) if self.film_mode => Mode::Film,
            (true, _) => Mode::Animate,
            (false, Tool::Sculpt) => Mode::Sculpt,
            (false, Tool::Edit) => Mode::Edit,
            (false, Tool::Pencil) => Mode::Pencil,
            _ => Mode::Object,
        }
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
            self.edit.sel.clear();
        }
    }
}

pub struct App {
    pub projects: Vec<Project>,
    pub library: Library,
    pub editor: Option<Editor>,
    /// The project to return to with "Recover Last Session".
    pub last: Option<usize>,
    /// What the start screen is showing.
    pub page: Page,
    pub confirm_delete: Option<usize>,
    pub message: String,
    texture: Option<egui::TextureHandle>,
    pub logo: egui::TextureHandle,
    icons: Icons,
    pub update: update::Shared,
    /// The version the user chose "Later" for.
    pub skipped: Option<String>,
    ai: Ai,
    live: Live,
    pub lang: crate::i18n::Lang,
    pub app_size: crate::settings::AppSize,
    pub auth: crate::account::Auth,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut message = String::new();
        let projects: Vec<Project> = match cc.storage.and_then(|s| s.get_string(STORAGE_KEY)) {
            Some(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                message = format!("Saved projects could not be read: {e}");
                Vec::new()
            }),
            None => Vec::new(),
        };
        let last = cc
            .storage
            .and_then(|s| s.get_string(LAST_KEY))
            .and_then(|t| t.parse().ok())
            .filter(|&i| i < projects.len());
        crate::theme::apply(&cc.egui_ctx);
        // Written by tools/make_icons.py.
        let pixels = include_bytes!("../assets/logo-96.rgba");
        let image = egui::ColorImage::from_rgba_unmultiplied([96, 96], pixels);
        let logo = cc.egui_ctx.load_texture("logo", image, egui::TextureOptions::LINEAR);
        let update = update::Shared::default();
        update::check(update.clone(), cc.egui_ctx.clone());
        let saved = |key: &str| cc.storage.and_then(|s| s.get_string(key)).unwrap_or_default();
        // The browser preview has no server to sign in to, so it starts as a guest.
        let guest = cfg!(target_arch = "wasm32") || saved(GUEST_KEY) == "1";
        let mut auth = crate::account::Auth::new(saved(TOKEN_KEY), saved(USER_KEY), guest);
        auth.verify(&cc.egui_ctx);
        let first_page = if auth.account.is_none() && !auth.guest { Page::Login } else { Page::Splash };
        crate::extensions::load(&saved(EXT_KEY));
        App {
            projects,
            library: Library::new(),
            editor: None,
            last,
            page: first_page,
            lang: crate::i18n::Lang::from_code(&saved(LANG_KEY)),
            app_size: crate::settings::AppSize::from_code(&saved(SIZE_KEY)),
            auth,
            confirm_delete: None,
            message,
            texture: None,
            logo,
            update,
            skipped: None,
            live: Live::new(),
            icons: load_icons(&cc.egui_ctx),
            ai: Ai::new(cc.storage.and_then(|s| s.get_string(AI_KEY)).unwrap_or_default()),
        }
    }

    pub fn open(&mut self, i: usize) {
        let mut editor = Editor::new(i);
        // A sculpting project opens ready to sculpt.
        if self.projects[i].name.starts_with("Sculpting") {
            editor.tool = Tool::Sculpt;
        }
        editor.selected = (!self.projects[i].objects.is_empty()).then_some(0);
        self.editor = Some(editor);
        self.last = Some(i);
        self.page = Page::Splash;
        self.confirm_delete = None;
        self.message.clear();
    }

    /// "New File": a project with the first free numbered name.
    pub fn create(&mut self, stem: &str, template: Template) {
        let name = (1..)
            .map(|n| format!("{stem} {n}"))
            .find(|n| self.projects.iter().all(|p| &p.name != n))
            .unwrap();
        self.projects.push(Project::new(name, template));
        self.open(self.projects.len() - 1);
    }

    pub fn delete(&mut self, i: usize) {
        self.projects.remove(i);
        self.last = match self.last {
            Some(l) if l == i => None,
            Some(l) if l > i => Some(l - 1),
            other => other,
        };
        self.confirm_delete = None;
    }

    pub fn update_status(&self) -> update::Status {
        self.update.lock().map(|s| s.clone()).unwrap_or_default()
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
            .order(egui::Order::Foreground)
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

    fn editor_screen(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = self.editor.as_mut() else { return };
        let project = &mut self.projects[ed.project];
        let library = &self.library;
        let icons = &self.icons;
        let message = &mut self.message;
        let logo = egui::Image::new((self.logo.id(), Vec2::splat(30.0))).corner_radius(8);
        let wide = ui.available_width() > if self.app_size == crate::settings::AppSize::Desktop { 700.0 } else { 800.0 };
        let mut leave = false;
        let mut key_request = None;
        let mut sim_end = None;
        let bar = || egui::Frame::new().fill(theme::SURFACE).inner_margin(8);

        egui::Panel::top("top").frame(bar()).show_inside(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                leave = ui.add(egui::Button::image(logo)).on_hover_text("Start screen").clicked();
                let mut mode = ed.mode();
                for (m, name) in [(Mode::Object, "Object"), (Mode::Sculpt, "Sculpt"), (Mode::Edit, "Edit"), (Mode::Pencil, "Pencil"), (Mode::Animate, "Animate"), (Mode::Film, "Filmmaker")] {
                    ui.selectable_value(&mut mode, m, name);
                }
                if mode != ed.mode() {
                    ed.set_mode(mode);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.x = 9.0;
                ui.menu_button("View", |ui| view_menu(ui, ed, project));
                ui.menu_button("Select", |ui| {
                    for (i, o) in project.objects.iter().enumerate() {
                        if ui.selectable_label(ed.selected == Some(i), &o.name).clicked() {
                            ed.selected = Some(i);
                            ui.close();
                        }
                    }
                    if ui.button("None").clicked() {
                        ed.selected = None;
                        ui.close();
                    }
                });
                ui.menu_button("Add", |ui| {
                    for shape in Shape::ALL {
                        let key = if shape == Shape::Cylinder { "cylinder-part".to_string() } else { shape.name().to_lowercase() };
                        if icon_item(ui, icons, &key, shape.name()).clicked() {
                            ed.checkpoint(project);
                            project.add(shape);
                            ed.selected = Some(project.objects.len() - 1);
                            ui.close();
                        }
                    }
                    ui.menu_button("Mesh", |ui| {
                        for p in Primitive::ALL {
                            if icon_item(ui, icons, &p.name().to_lowercase().replace(' ', "-"), p.name()).clicked() {
                                ed.checkpoint(project);
                                project.add_primitive(p);
                                ed.selected = Some(project.objects.len() - 1);
                                ui.close();
                            }
                        }
                    });
                    if ui.button("Character rig").on_hover_text("A person made of bones you can pose and animate").clicked() {
                        ed.checkpoint(project);
                        let hips = rig::add_humanoid(project);
                        ed.selected = project.objects.iter().position(|o| o.name == hips);
                        ui.close();
                    }
                    if icon_item(ui, icons, "camera", "Camera").clicked() {
                        ed.checkpoint(project);
                        project.add(Shape::Camera);
                        ed.selected = Some(project.objects.len() - 1);
                        ui.close();
                    }
                });
                ui.menu_button("Object", |ui| object_menu(ui, ed, project));
                ui.menu_button("Extensions", |ui| {
                    let list: Vec<(String, String, String)> = crate::extensions::with(|v| v.iter().filter(|e| e.on).map(|e| (e.name.clone(), e.about.clone(), e.source.clone())).collect());
                    for (name, about, source) in list {
                        if ui.button(&name).on_hover_text(about).clicked() {
                            ed.checkpoint(project);
                            *message = match crate::extensions::run(&source, project, ed.selected) {
                                Ok(done) => format!("{name}: {done}"),
                                Err(e) => format!("{name} stopped: {e}"),
                            };
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Manage extensions...").clicked() {
                        ed.ext_open = true;
                        ui.close();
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
            });
        });

        egui::Panel::bottom("tools").frame(bar()).show_inside(ui, |ui| {
            if ed.sim.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Simulating").strong().color(theme::RUST));
                    if ui.button("Keep result").clicked() {
                        sim_end = Some(true);
                    }
                    if ui.button("Reset").clicked() {
                        sim_end = Some(false);
                    }
                });
                ui.separator();
            }
            if ed.animate && !ed.film_mode {
                key_request = animate::timeline(ui, &mut ed.clock, project, ed.selected);
                ui.separator();
            }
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
                    ui.add(egui::Slider::new(&mut ed.radius, 0.2..=8.0).logarithmic(true).text("Size"));
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::Slider::new(&mut ed.strength, 0.05..=1.0).text("Strength"));
                        ui.checkbox(&mut ed.mirror, "Mirror X");
                    });
                }
                Tool::Select => {
                    ui.weak("Tap an object to select it. Drag to orbit, pinch to zoom.");
                }
                Tool::Edit => edit_bar(ui, ed, project, library),
                Tool::Pencil => pencil_bar(ui, ed, project),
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

        if ed.film_mode {
            let height = (ui.available_height() * 0.45).clamp(150.0, 420.0);
            egui::Panel::bottom("film").frame(bar()).resizable(true).default_size(height).show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Axion Filmmaker\u{2122}");
                });
                let ctx = ui.ctx().clone();
                crate::film::dock(ui, &mut ed.clock, &mut ed.film, &mut ed.selected, project, &ctx);
            });
        }
        // One Undo step per Filmmaker edit, taken when the pointer is released.
        if ed.film.pending.is_some() && !ui.input(|i| i.pointer.any_down()) {
            if let Some(before) = ed.film.pending.take() {
                let n = project.objects.len();
                ed.remember(before, n);
            }
        }
        // Look through the shot's camera: the work view is kept and put back afterwards.
        if ed.film_mode && ed.film.camera_view {
            if let Some(cam) = crate::film::through_camera(project, ed.clock.time, ed.selected, &ed.camera) {
                ed.work_camera.get_or_insert(ed.camera);
                ed.camera = cam;
            }
        } else if let Some(cam) = ed.work_camera.take() {
            ed.camera = cam;
        }

        if let Some(keep) = sim_end {
            if let Some(sim) = ed.sim.take() {
                if keep {
                    let end = std::mem::replace(&mut project.objects, sim.saved().to_vec());
                    ed.checkpoint(project);
                    project.objects = end;
                } else {
                    project.objects = sim.saved().to_vec();
                }
            }
        }

        if let Some(request) = key_request {
            ed.checkpoint(project);
            let t = ed.clock.time;
            let selected = ed.selected.and_then(|i| project.objects.get_mut(i));
            match request {
                Request::KeySelected => {
                    if let Some(o) = selected {
                        let before = o.clone();
                        o.auto_key(t, &before);
                    }
                }
                Request::KeyAll => {
                    for o in &mut project.objects {
                        let before = o.clone();
                        o.auto_key(t, &before);
                    }
                }
                Request::DeleteKey => {
                    if let Some(o) = selected {
                        o.delete_key_near(t);
                    }
                }
            }
        }

        if wide {
            egui::Panel::right("objects").default_size(240.0).show_inside(ui, |ui| object_panel(ui, ed, project));
        } else if ed.show_panel {
            egui::Panel::bottom("objects_narrow")
                .exact_size((ui.available_height() * 0.5).round())
                .show_inside(ui, |ui| object_panel(ui, ed, project));
        }

        // Objects with keyframes follow the animation, unless the user is holding one.
        if ed.animate && !ed.transforming() {
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            if ed.clock.advance(dt, project) {
                ui.ctx().request_repaint();
            }
            for o in &mut project.objects {
                o.follow(ed.clock.time);
            }
        }
        rig::solve(&mut project.objects);

        let holding = ed.transforming();
        if let Some(sim) = ed.sim.as_mut() {
            if !holding {
                sim.step(&mut project.objects, ui.input(|i| i.stable_dt));
            }
            ui.ctx().request_repaint();
        }

        let viewport_rect = ui.available_rect_before_wrap();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show_inside(ui, |ui| viewport(ui, ed, project, library, &mut self.texture));

        // Round buttons floating on the right of the view.
        egui::Area::new(egui::Id::new("quick"))
            .fixed_pos(viewport_rect.right_top() + Vec2::new(-70.0, 96.0))
            .show(ui.ctx(), |ui| {
                ui.set_width(62.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                let size = Vec2::new(62.0, 34.0);
                if ui.add_enabled(!ed.undo.is_empty(), egui::Button::new("Undo").min_size(size)).clicked() {
                    ed.step_history(project, false);
                }
                if ui.add_enabled(!ed.redo.is_empty(), egui::Button::new("Redo").min_size(size)).clicked() {
                    ed.step_history(project, true);
                }
                let running = ed.sim.is_some();
                if ui.add(egui::Button::new(if running { "Reset" } else { "Sim" }).min_size(size)).on_hover_text("Physics preview").clicked() {
                    if running {
                        if let Some(sim) = ed.sim.take() {
                            project.objects = sim.saved().to_vec();
                        }
                    } else {
                        ed.sim = Some(Sim::start(&project.objects));
                        ed.clock.playing = false;
                    }
                }
                if !wide {
                    ui.add(egui::Button::new("Scene").min_size(size).selected(ed.show_panel))
                        .clicked()
                        .then(|| ed.show_panel = !ed.show_panel);
                }
                if cfg!(not(target_arch = "wasm32")) {
                    let label = if self.live.active { if self.live.unread && !ed.live_open { "Live *" } else { "Live" } } else { "Live" };
                    if ui.add(egui::Button::new(label).min_size(size).selected(self.live.active)).clicked() {
                        ed.live_open = !ed.live_open;
                        self.live.unread = false;
                    }
                    let label = if self.ai.enabled { "AI on" } else { "AI" };
                    let button = egui::Button::new(label).min_size(size).selected(ed.show_ai);
                    if ui.add(button).clicked() {
                        ed.show_ai = !ed.show_ai;
                    }
                }
            });

        if ed.show_ai {
            ai_window(ui.ctx(), &mut self.ai, &mut ed.show_ai);
        }
        if ed.render.open {
            render_window(ui.ctx(), ed, project, library);
        }
        if ed.tex.open {
            texture_window(ui.ctx(), ed, project);
        }
        if ed.shaders_open {
            shader_window(ui.ctx(), ed, project);
        }
        if ed.geo_open {
            geo_window(ui.ctx(), ed, project);
        }
        if ed.ext_open {
            extensions_window(ui.ctx(), ed, project);
        }
        if ed.live_open {
            live_window(ui.ctx(), &mut self.live, &mut ed.live_open);
        }
        self.ai.tick(ui.ctx(), project, ed);
        self.live.tick(ui.ctx(), project, ed);

        if leave {
            // AI control is only for the project it was turned on in.
            self.ai.set_enabled(false);
            self.live.leave();
            self.editor = None;
            self.page = Page::Splash;
            self.message.clear();
        }
    }
}

/// Share the scene with friends and chat.
fn live_window(ctx: &egui::Context, live: &mut Live, open: &mut bool) {
    live.unread = false;
    egui::Window::new("Live editing")
        .open(open)
        .collapsible(false)
        .default_width(300.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            if !live.active {
                ui.weak("Edit this scene together. Whoever starts the room shares its code; anyone with the code can join and edit.");
                ui.horizontal(|ui| {
                    ui.label("Your name");
                    let mut name = live.name.clone();
                    crate::keyboard::name_field(ui, &mut name, "Your name");
                    live.name = name.chars().take(24).collect();
                });
                if ui.button("Start a room").clicked() {
                    let code = live::new_code();
                    if !code.is_empty() {
                        live.join(code);
                    }
                }
                ui.separator();
                ui.label("Join with a code");
                let mut typed = std::mem::take(&mut live.draft);
                crate::keyboard::name_field(ui, &mut typed, "Room code");
                typed = typed.trim().to_lowercase();
                let ok = live::valid_code(&typed);
                if ui.add_enabled(ok, egui::Button::new("Join")).clicked() {
                    live.join(typed.clone());
                    typed.clear();
                }
                live.draft = typed;
                ui.weak("Joining replaces this project's objects with the shared scene. Undo brings yours back.");
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(&live.code).monospace().size(12.0));
                if ui.small_button("Copy").clicked() {
                    platform::copy_text(ui.ctx(), &live.code);
                }
            });
            ui.weak("Anyone with this code can edit. Share it only with people you trust.");
            ui.label(&live.status);
            if !live.members.is_empty() {
                ui.label(egui::RichText::new(live.members.join(", ")).color(theme::RUST));
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(180.0).stick_to_bottom(true).show(ui, |ui| {
                for line in &live.chat {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&line.who).strong());
                        ui.label(&line.text);
                    });
                }
                if live.chat.is_empty() {
                    ui.weak("No messages yet.");
                }
            });
            ui.horizontal(|ui| {
                let mut draft = std::mem::take(&mut live.draft);
                let response = crate::keyboard::name_field(ui, &mut draft, "Message");
                live.draft = draft;
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Send").clicked() || enter {
                    live.say();
                }
            });
            if ui.button("Leave room").clicked() {
                live.leave();
            }
        });
}

/// The AI control switch and the private link for the MCP connector.
fn ai_window(ctx: &egui::Context, ai: &mut Ai, open: &mut bool) {
    egui::Window::new("AI control")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(300.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let mut on = ai.enabled;
            if ui.checkbox(&mut on, "Let an AI edit this project").changed() {
                ai.set_enabled(on);
            }
            if !ai.enabled {
                ui.weak("Off. Nothing can change your project.");
                return;
            }
            ui.label(&ai.status);
            ui.add(egui::Label::new(egui::RichText::new(ai.link()).monospace().size(11.0)).wrap());
            ui.horizontal(|ui| {
                if ui.button("Copy link").clicked() {
                    platform::copy_text(ui.ctx(), &ai.link());
                    ai.status = "Link copied".into();
                }
                if ui.button("New link").clicked() {
                    ai.renew();
                }
            });
            ui.weak("Add the link in Claude as a custom connector. Anyone who has it can edit, so keep it private.");
            ui.weak("Keep this app on screen while the AI works, for example in split screen.");
        });
}

fn view_menu(ui: &mut egui::Ui, ed: &mut Editor, project: &Project) {
    use std::f32::consts::FRAC_PI_2;
    for (name, yaw, pitch) in [("Front", 0.0, 0.0), ("Right", FRAC_PI_2, 0.0), ("Top", 0.0, 1.5)] {
        if ui.button(name).clicked() {
            ed.camera.yaw = yaw;
            ed.camera.pitch = pitch;
            ui.close();
        }
    }
    if ui.button("Frame selected").clicked() {
        if let Some(o) = ed.selected.and_then(|i| project.objects.get(i)) {
            ed.camera.target = o.pos;
            ed.camera.distance = (o.size.len() * 3.0).clamp(4.0, 300.0);
        }
        ui.close();
    }
    if ui.button("Reset view").clicked() {
        ed.camera = Camera::default();
        ui.close();
    }
    ui.separator();
    ui.checkbox(&mut ed.eevee, "Eevee look (real-time)").on_hover_text("Soft contact shadows, glow and a sky in the viewport. Switch it off on a slow phone.");
    if ui.button("Render image...").clicked() {
        ed.render.open = true;
        ui.close();
    }
    if ui.button("Settings...").clicked() {
        ed.settings_open = true;
        ui.close();
    }
    if ui.button("Texture editor...").clicked() {
        ed.tex.open = true;
        ui.close();
    }
}

/// Paint textures by hand or generate bricks, wood, marble and more, then put them on objects.
fn texture_window(ctx: &egui::Context, ed: &mut Editor, project: &mut Project) {
    let mut open = true;
    let selected = ed.selected;
    let t = &mut ed.tex;
    egui::Window::new("Texture editor")
        .open(&mut open)
        .collapsible(false)
        .default_width(320.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 150.0).clamp(160.0, 560.0)).show(ui, |ui| {
                t.current = t.current.min(project.textures.len().saturating_sub(1));
                ui.horizontal_wrapped(|ui| {
                    for (i, tex) in project.textures.iter().enumerate() {
                        if ui.selectable_label(t.current == i, &tex.name).clicked() {
                            t.current = i;
                            t.dirty = true;
                            t.backup = None;
                        }
                    }
                    if ui.button("+ New").clicked() {
                        let mut n = project.textures.len() + 1;
                        while project.textures.iter().any(|x| x.name == format!("Texture {n}")) {
                            n += 1;
                        }
                        project.textures.push(Texture::new(format!("Texture {n}"), t.size, [200, 200, 200]));
                        t.current = project.textures.len() - 1;
                        t.dirty = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("New size");
                    for s in [64, 128, 256] {
                        ui.selectable_value(&mut t.size, s, format!("{s}"));
                    }
                });
                if project.textures.get(t.current).is_none() {
                    ui.weak("No textures yet. Tap + New.");
                    return;
                }
                let old_name = project.textures[t.current].name.clone();
                let mut name = old_name.clone();
                crate::keyboard::name_field(ui, &mut name, "Texture name");
                if name != old_name && !name.is_empty() && !project.textures.iter().any(|x| x.name == name) {
                    project.textures[t.current].name = name.clone();
                    for o in project.objects.iter_mut().filter(|o| o.texture.as_deref() == Some(old_name.as_str())) {
                        o.texture = Some(name.clone());
                    }
                }
                let tex = &mut project.textures[t.current];
                if t.dirty || t.handle.is_none() {
                    let image = egui::ColorImage::from_rgba_unmultiplied([tex.size as usize, tex.size as usize], &tex.rgba);
                    match &mut t.handle {
                        Some(h) => h.set(image, egui::TextureOptions::NEAREST),
                        None => t.handle = Some(ctx.load_texture("texture-editor", image, egui::TextureOptions::NEAREST)),
                    }
                    t.dirty = false;
                }
                let side = ui.available_width().min(220.0);
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
                if let Some(h) = &t.handle {
                    ui.painter().image(h.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                if response.drag_started() || response.clicked() {
                    t.backup = Some(tex.clone());
                    t.last = None;
                }
                if response.dragged() || response.clicked() {
                    if let Some(at) = response.interact_pointer_pos() {
                        let px = |p: Pos2| ((p.x - rect.min.x) / side * tex.size as f32, (p.y - rect.min.y) / side * tex.size as f32);
                        let to = px(at);
                        let from = t.last.map_or(to, px);
                        let steps = (((to.0 - from.0).hypot(to.1 - from.1)) / (t.radius * 0.5).max(0.5)).ceil().max(1.0) as u32;
                        for s in 1..=steps {
                            let f = s as f32 / steps as f32;
                            tex.paint(from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f, t.radius, t.color, if t.soft { 1.5 } else { 0.0 });
                        }
                        t.last = Some(at);
                        t.dirty = true;
                    }
                }
                if response.drag_stopped() {
                    t.last = None;
                }
                ui.horizontal(|ui| {
                    ui.label("Brush");
                    ui.color_edit_button_srgb(&mut t.color);
                    ui.add(egui::Slider::new(&mut t.radius, 1.0..=40.0).text("Size"));
                });
                ui.checkbox(&mut t.soft, "Soft edge");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Fill").clicked() {
                        t.backup = Some(tex.clone());
                        tex.fill(t.color);
                        t.dirty = true;
                    }
                    if ui.add_enabled(t.backup.is_some(), egui::Button::new("Undo")).clicked() {
                        if let Some(b) = t.backup.take() {
                            tex.rgba = b.rgba;
                            t.dirty = true;
                        }
                    }
                });
                ui.separator();
                ui.strong("Make a pattern");
                ui.horizontal_wrapped(|ui| {
                    for p in Pattern::ALL {
                        ui.selectable_value(&mut t.pattern, p, p.name());
                    }
                });
                ui.horizontal(|ui| {
                    ui.color_edit_button_srgb(&mut t.color);
                    ui.color_edit_button_srgb(&mut t.color2);
                    ui.add(egui::Slider::new(&mut t.cells, 1..=32).text("Scale"));
                });
                ui.horizontal(|ui| {
                    if ui.button("Generate").clicked() {
                        t.backup = Some(tex.clone());
                        t.seed = t.seed.wrapping_add(1);
                        tex.generate(t.pattern, t.color, t.color2, t.cells, t.seed);
                        t.dirty = true;
                    }
                    ui.weak("Colour 1 and 2 above.");
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(selected.is_some(), egui::Button::new("Apply to selected")).clicked() {
                        if let Some(o) = selected.and_then(|i| project.objects.get_mut(i)) {
                            o.texture = Some(project.textures[t.current].name.clone());
                            t.status = format!("Put on {}.", o.name);
                        }
                    }
                    if ui.button("Save PNG").clicked() {
                        let tex = &project.textures[t.current];
                        let name = format!("{}.png", crate::scene::file_stem(&tex.name));
                        t.status = match platform::save_files(&[(name, tex.png())]) {
                            Ok(w) => format!("Saved: {w}"),
                            Err(e) => format!("Could not save: {e}"),
                        };
                    }
                    if ui.button("Delete").clicked() {
                        let gone = project.textures.remove(t.current).name;
                        for o in project.objects.iter_mut().filter(|o| o.texture.as_deref() == Some(gone.as_str())) {
                            o.texture = None;
                        }
                        t.current = t.current.saturating_sub(1);
                        t.dirty = true;
                        t.backup = None;
                    }
                });
                if !t.status.is_empty() {
                    ui.weak(&t.status);
                }
            });
        });
    ed.tex.open = open;
}

/// One input of a shader node: a colour, or the result of an earlier node.
fn shader_source(ui: &mut egui::Ui, node: usize, label: &str, src: &mut crate::shader::Src, earlier: usize) -> bool {
    use crate::shader::Src;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let text = match src {
            Src::Color(_) => "Colour".to_string(),
            Src::Node(n) => format!("Node {}", *n + 1),
        };
        egui::ComboBox::from_id_salt(("shader-src", node, label)).selected_text(text).show_ui(ui, |ui| {
            if ui.selectable_label(matches!(src, Src::Color(_)), "Colour").clicked() && !matches!(src, Src::Color(_)) {
                *src = Src::Color([200, 200, 200]);
                changed = true;
            }
            for n in 0..earlier {
                if ui.selectable_label(*src == Src::Node(n), format!("Node {}", n + 1)).clicked() {
                    *src = Src::Node(n);
                    changed = true;
                }
            }
        });
        if let Src::Color(c) = src {
            changed |= ui.color_edit_button_srgb(c).changed();
        }
    });
    changed
}

fn shader_node(ui: &mut egui::Ui, k: usize, node: &mut crate::shader::Kind) -> bool {
    use crate::shader::Kind;
    let mut changed = false;
    match node {
        Kind::Pattern { pattern, a, b, cells, seed } => {
            ui.horizontal_wrapped(|ui| {
                for p in Pattern::ALL {
                    changed |= ui.selectable_value(pattern, p, p.name()).changed();
                }
            });
            ui.horizontal(|ui| {
                changed |= ui.color_edit_button_srgb(a).changed();
                changed |= ui.color_edit_button_srgb(b).changed();
                changed |= ui.add(egui::Slider::new(cells, 1..=32).text("Scale")).changed();
            });
            if ui.small_button("Change the random look").clicked() {
                *seed = seed.wrapping_add(1);
                changed = true;
            }
        }
        Kind::Mix { a, b, amount } => {
            changed |= shader_source(ui, k, "A", a, k);
            changed |= shader_source(ui, k, "B", b, k);
            changed |= ui.add(egui::Slider::new(amount, 0.0..=1.0).text("Amount")).changed();
        }
        Kind::Multiply { a, b } | Kind::Add { a, b } => {
            changed |= shader_source(ui, k, "A", a, k);
            changed |= shader_source(ui, k, "B", b, k);
        }
        Kind::Invert { a } => changed |= shader_source(ui, k, "In", a, k),
        Kind::Brightness { a, amount } => {
            changed |= shader_source(ui, k, "In", a, k);
            changed |= ui.add(egui::Slider::new(amount, -1.0..=1.0).text("Amount")).changed();
        }
        Kind::Hue { a, degrees } => {
            changed |= shader_source(ui, k, "In", a, k);
            changed |= ui.add(egui::Slider::new(degrees, 0.0..=360.0).text("Degrees")).changed();
        }
    }
    changed
}

/// Node shaders: a graph of colour nodes, baked into a texture for the selected object.
fn shader_window(ctx: &egui::Context, ed: &mut Editor, project: &mut Project) {
    use crate::shader::{Graph, Kind};
    let mut open = true;
    let selected = ed.selected.filter(|i| *i < project.objects.len());
    let handle = &mut ed.shader_handle;
    egui::Window::new("Shader nodes")
        .open(&mut open)
        .collapsible(false)
        .default_width(330.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 150.0).clamp(160.0, 560.0)).show(ui, |ui| {
                let Some(i) = selected else {
                    ui.weak("Select an object first.");
                    return;
                };
                let (objects, textures) = (&mut project.objects, &mut project.textures);
                let o = &mut objects[i];
                ui.strong(format!("Shader for {}", o.name));
                let Some(mut g) = o.shader.take() else {
                    ui.weak("Make the look of this object from nodes: patterns, mixing and colour tweaks.");
                    if ui.button("Start a shader").clicked() {
                        let g = Graph::default();
                        g.apply(o, textures);
                        o.shader = Some(g);
                    }
                    return;
                };
                let mut changed = false;
                let mut remove = None;
                for k in 0..g.nodes.len() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.strong(format!("{}. {}", k + 1, g.nodes[k].name()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    remove = Some(k);
                                }
                            });
                        });
                        changed |= shader_node(ui, k, &mut g.nodes[k]);
                    });
                }
                if let Some(k) = remove {
                    g.remove(k);
                    changed = true;
                }
                if g.nodes.len() < 12 {
                    ui.menu_button("+ Add node", |ui| {
                        for (n, name) in Kind::NAMES.iter().enumerate() {
                            if ui.button(*name).clicked() {
                                g.add(n);
                                changed = true;
                                ui.close();
                            }
                        }
                    });
                }
                ui.group(|ui| {
                    ui.strong("Result");
                    changed |= shader_source(ui, 99, "Colour", &mut g.output.color, g.nodes.len());
                    changed |= ui.checkbox(&mut g.output.glow, "Glow").changed();
                    changed |= ui.add(egui::Slider::new(&mut g.output.see_through, 0.0..=1.0).text("See-through")).changed();
                    changed |= ui.add(egui::Slider::new(&mut g.output.repeats, 0.1..=16.0).logarithmic(true).text("Repeats")).changed();
                });
                if changed {
                    g.apply(o, textures);
                }
                let name = format!("Shader {}", o.name);
                if let Some(tex) = textures.iter().find(|t| t.name == name) {
                    let image = egui::ColorImage::from_rgba_unmultiplied([tex.size as usize, tex.size as usize], &tex.rgba);
                    match handle {
                        Some(h) => h.set(image, egui::TextureOptions::NEAREST),
                        None => *handle = Some(ui.ctx().load_texture("shader-preview", image, egui::TextureOptions::NEAREST)),
                    }
                    if let Some(h) = handle {
                        let side = ui.available_width().min(160.0);
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                        ui.painter().image(h.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                }
                let mut keep = true;
                if ui.button("Remove shader").clicked() {
                    textures.retain(|t| t.name != name);
                    o.texture = None;
                    keep = false;
                }
                if keep {
                    o.shader = Some(g);
                }
            });
        });
    ed.shaders_open = open;
}

/// Install, run, share and remove extensions (scripts).
fn extensions_window(ctx: &egui::Context, ed: &mut Editor, project: &mut Project) {
    let mut open = true;
    egui::Window::new("Extensions")
        .open(&mut open)
        .collapsible(false)
        .default_width(340.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 150.0).clamp(160.0, 580.0)).show(ui, |ui| {
                ui.weak("Extensions are small scripts that add objects to your project. They can't reach files or the internet. Only install scripts you trust or have read.");
                let mut run = None;
                let mut remove = None;
                let mut copy = None;
                crate::extensions::with(|list| {
                    for (k, e) in list.iter_mut().enumerate() {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut e.on, "");
                                ui.strong(&e.name);
                            });
                            if !e.about.is_empty() {
                                ui.weak(&e.about);
                            }
                            ui.horizontal(|ui| {
                                if ui.button("Run").clicked() {
                                    run = Some(k);
                                }
                                if ui.button("Copy script").clicked() {
                                    copy = Some(k);
                                }
                                if ui.button("Remove").clicked() {
                                    remove = Some(k);
                                }
                            });
                        });
                    }
                    if let Some(k) = copy {
                        ctx.copy_text(list[k].source.clone());
                        ed.ext_status = format!("Copied {}.", list[k].name);
                    }
                    if let Some(k) = remove {
                        list.remove(k);
                        run = None;
                    }
                    if let Some(k) = run {
                        let (name, source) = (list[k].name.clone(), list[k].source.clone());
                        ed.checkpoint(project);
                        ed.ext_status = match crate::extensions::run(&source, project, ed.selected) {
                            Ok(done) => format!("{name}: {done}"),
                            Err(e) => format!("{name} stopped: {e}"),
                        };
                    }
                });
                ui.separator();
                ui.strong("Install an extension");
                crate::keyboard::text_area(ui, &mut ed.ext_draft, "Paste or type a script");
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() && !ed.ext_draft.trim().is_empty() {
                        let e = crate::extensions::parse(&ed.ext_draft);
                        ed.ext_status = format!("Installed {}.", e.name);
                        crate::extensions::with(|list| {
                            list.retain(|x| x.name != e.name);
                            list.push(e);
                        });
                        ed.ext_draft.clear();
                    }
                });
                if !ed.ext_status.is_empty() {
                    ui.label(&ed.ext_status);
                }
                ui.collapsing("Script commands", |ui| {
                    ui.weak("add_block, add_ball, add_cylinder, add_wedge (name, x, y, z, width, height, depth)\ncolor(r, g, b), material(\"Neon\"), rotate(x, y, z), transparency(0..1), anchored(true)\nrand(), object_count(), selected_x(), selected_y(), selected_z()\nLoops and maths work too: for i in 0..10 { ... }, sin, cos, PI()\nStyle commands apply to the object added just before them.");
                });
            });
        });
    ed.ext_open = open;
}

/// Geometry nodes: a chain of procedural steps that rebuilds the object's mesh.
fn geo_window(ctx: &egui::Context, ed: &mut Editor, project: &mut Project) {
    use crate::geonodes::{Kind, Node};
    let mut open = true;
    let selected = ed.selected.filter(|i| *i < project.objects.len());
    let before_geo = selected.map(|i| project.objects[i].geo.clone());
    egui::Window::new("Geometry nodes")
        .open(&mut open)
        .collapsible(false)
        .default_width(330.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 150.0).clamp(160.0, 560.0)).show(ui, |ui| {
                let Some(i) = selected else {
                    ui.weak("Select an object first.");
                    return;
                };
                let o = &mut project.objects[i];
                ui.strong(format!("Geometry nodes for {}", o.name));
                ui.weak("Each card changes the geometry from the card above. The stored mesh is never changed.");
                let mut g = o.geo.take().unwrap_or_default();
                let mut remove = None;
                let mut swap = None;
                for k in 0..g.nodes.len() {
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut g.nodes[k].on, "");
                            ui.strong(format!("{}. {}", k + 1, g.nodes[k].kind.name()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    remove = Some(k);
                                }
                                if k > 0 && ui.small_button("Up").clicked() {
                                    swap = Some(k);
                                }
                            });
                        });
                        match &mut g.nodes[k].kind {
                            Kind::Array { count, offset } => {
                                ui.add(egui::Slider::new(count, 1..=32).text("Count"));
                                ui.add(egui::Slider::new(&mut offset.x, -3.0..=3.0).text("Offset X"));
                                ui.add(egui::Slider::new(&mut offset.y, -3.0..=3.0).text("Offset Y"));
                                ui.add(egui::Slider::new(&mut offset.z, -3.0..=3.0).text("Offset Z"));
                            }
                            Kind::Radial { count, radius } => {
                                ui.add(egui::Slider::new(count, 1..=48).text("Count"));
                                ui.add(egui::Slider::new(radius, 0.0..=20.0).text("Radius"));
                            }
                            Kind::Grid { x, z, gap } => {
                                ui.add(egui::Slider::new(x, 1..=16).text("Across"));
                                ui.add(egui::Slider::new(z, 1..=16).text("Deep"));
                                ui.add(egui::Slider::new(gap, 0.5..=4.0).text("Gap"));
                            }
                            Kind::Scatter { count, seed, shape, size } => {
                                ui.add(egui::Slider::new(count, 1..=600).text("Count"));
                                ui.add(egui::Slider::new(size, 0.02..=0.5).text("Size"));
                                ui.add(egui::Slider::new(seed, 1..=999).text("Seed"));
                                ui.horizontal(|ui| {
                                    for s in [Shape::Ball, Shape::Block, Shape::Cylinder, Shape::Wedge] {
                                        ui.selectable_value(shape, s, s.name());
                                    }
                                });
                            }
                            Kind::Noise { strength, scale, seed } => {
                                ui.add(egui::Slider::new(strength, 0.0..=1.0).text("Strength"));
                                ui.add(egui::Slider::new(scale, 0.5..=12.0).text("Scale"));
                                ui.add(egui::Slider::new(seed, 1..=999).text("Seed"));
                            }
                            Kind::Wave { amount, length, vertical } => {
                                ui.add(egui::Slider::new(amount, 0.0..=1.0).text("Height"));
                                ui.add(egui::Slider::new(length, 0.1..=4.0).text("Length"));
                                ui.checkbox(vertical, "Up and down");
                            }
                            Kind::Spherify { amount } => {
                                ui.add(egui::Slider::new(amount, -1.0..=1.0).text("Amount"));
                            }
                        }
                    });
                }
                if let Some(k) = remove {
                    g.nodes.remove(k);
                }
                if let Some(k) = swap {
                    g.nodes.swap(k, k - 1);
                }
                if g.nodes.len() < 10 {
                    ui.menu_button("+ Add node", |ui| {
                        for kind in Kind::presets() {
                            if ui.button(kind.name()).clicked() {
                                g.nodes.push(Node::new(kind));
                                ui.close();
                            }
                        }
                    });
                }
                if g.nodes.is_empty() {
                    o.geo = None;
                } else {
                    o.geo = Some(g);
                }
                if o.geo.is_some() && ui.button("Remove all nodes").clicked() {
                    o.geo = None;
                }
            });
        });
    // One Undo step per edit, taken when the pointer is released.
    if let (Some(i), Some(before_geo)) = (selected, before_geo) {
        if project.objects[i].geo != before_geo && ed.geo_before.is_none() {
            let mut before = project.objects.clone();
            before[i].geo = before_geo;
            ed.geo_before = Some(before);
        }
    }
    if ed.geo_before.is_some() && !ctx.input(|i| i.pointer.any_down()) {
        if let Some(before) = ed.geo_before.take() {
            ed.undo.push(before);
            if ed.undo.len() > 40 {
                ed.undo.remove(0);
            }
            ed.redo.clear();
        }
    }
    ed.geo_open = open;
}

/// Where a stroke drawn at `at` lands: on a plane through the object, facing the camera.
fn pencil_point(o: &Object, normal: V3, view: &View, at: Pos2) -> Option<V3> {
    let ray = view.ray(at);
    let denom = ray.dot(normal);
    if denom.abs() < 1e-4 {
        return None;
    }
    let t = (o.pos - view.eye).dot(normal) / denom;
    (t > 0.0).then(|| o.rotation().unapply(view.eye + ray * t - o.pos))
}

fn pencil_interact(ed: &mut Editor, project: &mut Project, response: &egui::Response, view: &View, hit_at: &dyn Fn(&Project, Pos2) -> Option<Hit>) {
    let is_pencil = |p: &Project, i: usize| p.objects.get(i).is_some_and(|o| o.pencil.is_some());
    if response.clicked() {
        if let Some(h) = response.interact_pointer_pos().and_then(|at| hit_at(project, at)) {
            ed.selected = Some(h.object);
        }
    }
    let Some(i) = ed.selected.filter(|&i| is_pencil(project, i)) else {
        // Without a pencil object selected, dragging orbits.
        if response.dragged() {
            let d = response.drag_delta();
            ed.camera.yaw -= d.x * 0.01;
            ed.camera.pitch = (ed.camera.pitch + d.y * 0.01).clamp(-1.5, 1.5);
        }
        return;
    };
    if response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) {
        let d = response.drag_delta();
        ed.camera.yaw -= d.x * 0.01;
        ed.camera.pitch = (ed.camera.pitch + d.y * 0.01).clamp(-1.5, 1.5);
        return;
    }
    let time = ed.clock.time;
    let (color, width) = (ed.pencil_color, ed.pencil_width);
    if response.drag_started() {
        ed.checkpoint(project);
        ed.pencil_plane = Some(view.forward);
        let o = &mut project.objects[i];
        let first = response.interact_pointer_pos().and_then(|at| pencil_point(o, view.forward, view, at));
        if let (Some(p), Some(pencil)) = (first, o.pencil.as_mut()) {
            pencil.frame_at(time).strokes.push(crate::pencil::Stroke { points: vec![p], color, width });
        }
    }
    if response.dragged() {
        if let (Some(normal), Some(at)) = (ed.pencil_plane, response.interact_pointer_pos()) {
            let o = &mut project.objects[i];
            if let Some(p) = pencil_point(o, normal, view, at) {
                let min_gap = view.units_per_point(o.pos) * 2.5;
                if let Some(stroke) = o.pencil.as_mut().and_then(|pc| pc.frame_at(time).strokes.last_mut()) {
                    if stroke.points.last().is_none_or(|&l| (l - p).len() >= min_gap) {
                        stroke.points.push(p);
                    }
                }
            }
        }
    }
    if response.drag_stopped() {
        ed.pencil_plane = None;
    }
}

fn pencil_bar(ui: &mut egui::Ui, ed: &mut Editor, project: &mut Project) {
    let selected = ed.selected.filter(|&i| project.objects.get(i).is_some_and(|o| o.pencil.is_some()));
    ui.horizontal_wrapped(|ui| {
        if ui.button("+ New pencil").clicked() {
            ed.checkpoint(project);
            project.add_pencil();
            ed.selected = Some(project.objects.len() - 1);
        }
        egui::color_picker::color_edit_button_srgb(ui, &mut ed.pencil_color);
        ui.add(egui::Slider::new(&mut ed.pencil_width, 0.02..=0.5).logarithmic(true).text("Width"));
    });
    let Some(i) = selected else {
        ui.weak("Select or add a pencil object, then draw in the view. Dragging draws on a flat sheet facing the camera.");
        return;
    };
    let time = ed.clock.time;
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Slider::new(&mut ed.clock.time, 0.0..=10.0).text("Time (s)"));
        let o = &mut project.objects[i];
        let Some(pc) = o.pencil.as_mut() else { return };
        let here = pc.frames.iter().position(|f| (f.time - time).abs() < 1e-3);
        if ui.button("Undo stroke").clicked() {
            if let Some(f) = here.and_then(|k| pc.frames.get_mut(k)) {
                f.strokes.pop();
            }
        }
        if ui.button("Clear frame").clicked() {
            if let Some(k) = here {
                pc.frames[k].strokes.clear();
            }
        }
        if ui.button("Next blank frame").clicked() {
            ed.clock.time = (time + 0.25).min(10.0);
            pc.frame_at(ed.clock.time);
        }
    });
    let o = &project.objects[i];
    if let Some(pc) = &o.pencil {
        ui.weak(format!("{}: {} strokes on {} frames. Move the time slider and draw again to animate.", o.name, pc.stroke_count(), pc.frames.len()));
    }
}

/// Draws every pencil object's strokes for the current time.
fn draw_pencils(painter: &egui::Painter, ed: &Editor, project: &Project, view: &View) {
    for (i, o) in project.objects.iter().enumerate() {
        let Some(pc) = &o.pencil else { continue };
        let r = o.rotation();
        if let Some(c) = view.project(o.pos) {
            let col = if ed.selected == Some(i) { ORANGE } else { Color32::from_gray(150) };
            painter.line_segment([c - Vec2::new(6.0, 0.0), c + Vec2::new(6.0, 0.0)], Stroke::new(1.5_f32, col));
            painter.line_segment([c - Vec2::new(0.0, 6.0), c + Vec2::new(0.0, 6.0)], Stroke::new(1.5_f32, col));
        }
        let Some(frame) = pc.shown(ed.clock.time) else { continue };
        for s in &frame.strokes {
            let pts: Vec<Pos2> = s.points.iter().filter_map(|&p| view.project(r.apply(p) + o.pos)).collect();
            if pts.is_empty() {
                continue;
            }
            let px = (s.width / view.units_per_point(o.pos)).clamp(1.0, 60.0);
            let color = Color32::from_rgb(s.color[0], s.color[1], s.color[2]);
            if pts.len() == 1 {
                painter.circle_filled(pts[0], px * 0.5, color);
            } else {
                painter.add(egui::Shape::line(pts, Stroke::new(px, color)));
            }
        }
    }
}

/// Realistic still image: lights, shadows, metal, glass and glow.
fn render_window(ctx: &egui::Context, ed: &mut Editor, project: &Project, library: &Library) {
    let mut open = true;
    let quality = ed.render.quality.unwrap_or(Quality::Draft);
    let mut chosen = quality;
    let mut engine = ed.render.engine;
    let mut start = false;
    let mut save = false;
    egui::Window::new("Render image")
        .open(&mut open)
        .collapsible(false)
        .default_width(320.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let has_camera = raytrace::scene_camera(project, ed.selected).is_some();
            ui.weak(if has_camera { "Renders through your camera object." } else { "No camera object yet, so this renders your current view." });
            ui.horizontal_wrapped(|ui| {
                ui.label("Engine");
                for e in raytrace::Engine::ALL {
                    ui.selectable_value(&mut engine, e, e.name());
                }
            });
            if engine == raytrace::Engine::Path {
                ui.weak("Light bounces around the scene, so colours bleed and shadows soften. Slower than Fast, and it looks grainy at Draft.");
            }
            ui.horizontal_wrapped(|ui| {
                for q in Quality::ALL {
                    ui.selectable_value(&mut chosen, q, q.name());
                }
            });
            let busy = ed.render.job.as_ref().is_some_and(|j| j.result.lock().unwrap().is_none());
            if cfg!(target_arch = "wasm32") {
                ui.weak("Rendering needs the app; it is switched off in the web preview.");
            } else if busy {
                let job = ed.render.job.clone().unwrap();
                ui.add(egui::ProgressBar::new(job.progress()).show_percentage());
                if ui.button("Cancel").clicked() {
                    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    ed.render.job = None;
                }
            } else if ui.button("Render").clicked() {
                start = true;
            }
            if !ed.render.status.is_empty() {
                ui.weak(&ed.render.status);
            }
            if let Some(tex) = &ed.render.texture {
                let w = ui.available_width().min(520.0);
                let (iw, ih) = ed.render.size;
                ui.image((tex.id(), Vec2::new(w, w * ih as f32 / iw as f32)));
                save = ui.button("Save PNG").clicked();
            }
        });
    ed.render.quality = Some(chosen);
    ed.render.engine = engine;
    ed.render.open = open;
    if start {
        let scene = Scene::build(project, library, true);
        let cam = raytrace::scene_camera(project, ed.selected).unwrap_or_else(|| {
            let v = ed.camera.view(Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 640.0)));
            Cam { eye: v.eye, forward: v.forward, up: v.up, fov: 50.0 }
        });
        let (w, h, _) = chosen.size();
        let job = Arc::new(Job::new(w, h));
        ed.render.job = Some(job.clone());
        ed.render.status.clear();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            raytrace::render_with(&scene, cam, chosen, engine, &job);
            ctx2.request_repaint();
        });
    }
    if let Some(job) = ed.render.job.clone() {
        let done = job.result.lock().unwrap().take();
        match done {
            Some(px) => {
                let image = egui::ColorImage::from_rgba_unmultiplied([job.width, job.height], &px);
                ed.render.texture = Some(ctx.load_texture("render", image, egui::TextureOptions::LINEAR));
                ed.render.size = (job.width, job.height);
                ed.render.pixels = px;
                ed.render.job = None;
            }
            None => ctx.request_repaint(),
        }
    }
    if save {
        let (w, h) = ed.render.size;
        let file = raytrace::png(&ed.render.pixels, w, h);
        ed.render.status = match platform::save_files(&[("axion-render.png".to_string(), file)]) {
            Ok(where_) => format!("Saved: {where_}"),
            Err(e) => format!("Could not save: {e}"),
        };
    }
}

fn object_menu(ui: &mut egui::Ui, ed: &mut Editor, project: &mut Project) {
    let Some(i) = ed.selected.filter(|&i| i < project.objects.len()) else {
        ui.weak("Nothing selected");
        return;
    };
    if ui.button("Duplicate").clicked() {
        duplicate(ed, project, i);
        ui.close();
    }
    if ui.button("Delete").clicked() {
        ed.checkpoint(project);
        project.objects.remove(i);
        ed.selected = None;
        ui.close();
    } else if project.objects[i].sculpted.is_some() && ui.button("Reset sculpt").clicked() {
        ed.checkpoint(project);
        project.objects[i].sculpted = None;
        ui.close();
    }
}

fn duplicate(ed: &mut Editor, project: &mut Project, i: usize) {
    ed.checkpoint(project);
    let mut copy = project.objects[i].clone();
    copy.name = project.unique_name(copy.shape.name());
    copy.pos.x += copy.size.x;
    project.objects.push(copy);
    ed.selected = Some(project.objects.len() - 1);
}

/// Object list and exact values for the selection.
fn object_panel(ui: &mut egui::Ui, ed: &mut Editor, project: &mut Project) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.weak("Project");
        name_field(ui, &mut project.name, "Project name");
        ui.strong("Scene Collection");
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
        let mut look = false;
        if o.shape == Shape::Camera {
            ui.separator();
            ui.strong("Camera");
            track(ui.add(egui::Slider::new(&mut o.fov, 15.0..=120.0).text("Field of view")));
            look = ui.button("Look through camera").clicked();
        }
        let modified = modifiers_section(ui, o, &mut track);
        if o.shape != Shape::Camera {
            ui.separator();
            ui.strong("Texture");
            let current = o.texture.clone().unwrap_or_else(|| "None".into());
            egui::ComboBox::from_label("Image").selected_text(current).show_ui(ui, |ui| {
                track(ui.selectable_value(&mut o.texture, None, "None"));
                for t in &project.textures {
                    track(ui.selectable_value(&mut o.texture, Some(t.name.clone()), &t.name));
                }
            });
            if o.texture.is_some() {
                track(ui.add(egui::Slider::new(&mut o.tex_scale, 0.1..=16.0).logarithmic(true).text("Repeats")));
            }
            if ui.button("Texture editor...").clicked() {
                ed.tex.open = true;
            }
            if ui.button("Shader nodes...").clicked() {
                ed.shaders_open = true;
            }
        }
        if o.shape != Shape::Camera && ui.button("Geometry nodes...").clicked() {
            ed.geo_open = true;
        }
        if o.shape != Shape::Camera {
            physics_section(ui, o, &mut track);
        }
        let structural = components_section(ui, o, &mut track) | modified;
        if look {
            let o = &project.objects[i];
            let forward = o.rotation().apply(v3(0.0, 0.0, -1.0));
            ed.camera.yaw = forward.x.atan2(forward.z) + std::f32::consts::PI;
            ed.camera.pitch = (-forward.y).asin().clamp(-1.5, 1.5);
            ed.camera.target = o.pos + forward * ed.camera.distance;
        }
        if structural {
            edited = true;
            began = true;
        }

        if edited && ed.animate && transform_changed(&project.objects[i], &before[i]) {
            let t = ed.clock.time;
            project.objects[i].auto_key(t, &before[i]);
        }

        // One undo step per edit, taken from before the first change.
        let pending = egui::Id::new("panel_edit");
        if began {
            ui.data_mut(|d| d.insert_temp(pending, true));
        }
        if edited && (began || typed_here || ui.data_mut(|d| d.remove_temp::<bool>(pending)).is_some()) {
            ed.undo.push(before);
            ed.redo.clear();
        }

    });
}

fn physics_section(ui: &mut egui::Ui, o: &mut Object, track: &mut dyn FnMut(egui::Response)) {
    ui.separator();
    ui.strong("Physics");
    ui.horizontal_wrapped(|ui| {
        track(ui.checkbox(&mut o.anchored, "Anchored"));
        track(ui.checkbox(&mut o.collide, "Collides"));
    });
    egui::ComboBox::from_label("Material").selected_text(o.material.name()).show_ui(ui, |ui| {
        for m in Material::ALL {
            track(ui.selectable_value(&mut o.material, m, m.name()));
        }
    });
    track(ui.add(egui::Slider::new(&mut o.transparency, 0.0..=1.0).text("See-through")));
    track(ui.add(egui::Slider::new(&mut o.bounce, 0.0..=1.0).text("Bounce")));
    track(ui.add(egui::Slider::new(&mut o.friction, 0.0..=1.0).text("Friction")));
    if !o.anchored {
        ui.weak("Not anchored: press Sim to watch it fall.");
    }
}

/// Lights, sounds, effects and scripts on the object. Returns true if one was added or removed.
fn components_section(ui: &mut egui::Ui, o: &mut Object, track: &mut dyn FnMut(egui::Response)) -> bool {
    let mut structural = false;
    ui.separator();
    ui.strong("Components");
    let mut remove = None;
    for (n, c) in o.components.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(c.label()).color(theme::RUST).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Remove").clicked() {
                    remove = Some(n);
                }
            });
        });
        match c {
            Component::Light { spot, color, brightness, range } => {
                track(ui.checkbox(spot, "Spot light"));
                ui.horizontal(|ui| {
                    ui.label("Color");
                    track(ui.color_edit_button_srgb(color));
                });
                track(ui.add(egui::Slider::new(brightness, 0.0..=10.0).text("Brightness")));
                track(ui.add(egui::Slider::new(range, 4.0..=60.0).text("Range")));
            }
            Component::Sound { id, volume, looped } => {
                track(name_field(ui, id, "Sound ID (numbers)"));
                track(ui.add(egui::Slider::new(volume, 0.0..=2.0).text("Volume")));
                track(ui.checkbox(looped, "Loop"));
            }
            Component::Effect(e) => {
                ui.horizontal_wrapped(|ui| {
                    for v in Effect::ALL {
                        track(ui.selectable_value(e, v, v.name()));
                    }
                });
            }
            Component::Water { quality, fill } => {
                ui.horizontal(|ui| {
                    for q in crate::fluid::Quality::ALL {
                        track(ui.selectable_value(quality, q, q.name()));
                    }
                });
                track(ui.add(egui::Slider::new(fill, 0.05..=0.95).text("Water level")));
                ui.weak("The object is the tank. Make it see-through, then press Sim.");
            }
            Component::Script { name, source } => {
                track(name_field(ui, name, "Script name"));
                track(crate::keyboard::text_area(ui, source, "Script source"));
            }
        }
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        o.components.remove(n);
        structural = true;
    }
    ui.menu_button("+ Add component", |ui| {
        let spot = Component::Light { spot: true, color: [255, 255, 255], brightness: 3.0, range: 30.0 };
        let choices = [
            ("Point light", Component::light()),
            ("Spot light", spot),
            ("Sound", Component::sound()),
            ("Fire", Component::Effect(Effect::Fire)),
            ("Smoke", Component::Effect(Effect::Smoke)),
            ("Sparkles", Component::Effect(Effect::Sparkles)),
            ("Particles", Component::Effect(Effect::Particles)),
            ("Magic", Component::Effect(Effect::Magic)),
            ("Rain", Component::Effect(Effect::Rain)),
            ("Snow", Component::Effect(Effect::Snow)),
            ("Water", Component::water()),
            ("Script", Component::script()),
        ];
        for (label, component) in choices {
            if ui.button(label).clicked() {
                if matches!(component, Component::Water { .. }) {
                    // Water is drawn inside the object, so the tank must be see-through.
                    o.transparency = o.transparency.max(0.85);
                }
                o.components.push(component);
                structural = true;
                ui.close();
            }
        }
    });
    structural
}

/// `raw` names an object to show without its modifiers (the one being edited).
fn world_meshes(project: &Project, library: &Library, raw: Option<usize>) -> Vec<Mesh> {
    project.objects.iter().enumerate().map(|(i, o)| o.world_mesh_with(library.shown(o), raw != Some(i))).collect()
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
    let meshes = world_meshes(project, library, editing(ed));
    let mut canvas = Canvas::new(rect, ui.ctx().pixels_per_point().min(1.25));
    if ed.eevee {
        canvas.sky();
    }
    for i in -16..=16 {
        let s = i as f32 * 2.0;
        let color = |axis: Color32| if i == 0 { axis } else { Color32::from_gray(78) };
        canvas.line(&view, v3(s, 0.0, -32.0), v3(s, 0.0, 32.0), color(AXIS_COLORS[2].2));
        canvas.line(&view, v3(-32.0, 0.0, s), v3(32.0, 0.0, s), color(AXIS_COLORS[0].2));
    }
    for (i, (o, m)) in project.objects.iter().zip(&meshes).enumerate() {
        let tex = o.texture.as_ref().and_then(|name| project.textures.iter().find(|t| &t.name == name));
        match tex {
            Some(tex) => {
                let r = o.rotation();
                let local: Vec<V3> = m.verts.iter().map(|&w| r.unapply(w - o.pos)).collect();
                canvas.mesh_tex(&view, m, shown_color(o), ed.selected == Some(i), Some(TexMap { tex, local: &local, scale: o.tex_scale }));
            }
            None => canvas.mesh(&view, m, shown_color(o), ed.selected == Some(i)),
        }
    }
    if ed.eevee {
        canvas.eevee();
    }
    canvas.outline(ORANGE);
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
    hud(&painter, ed, project, rect);
    toolbar(ui, ed, rect);
    navigation_gizmo(ui, ed, &view, rect);
}

/// Text in the corner, as in Blender.
fn hud(painter: &egui::Painter, ed: &Editor, project: &Project, rect: Rect) {
    let selected = ed.selected.and_then(|i| project.objects.get(i)).map_or("-", |o| o.name.as_str());
    let tool = match ed.tool {
        Tool::Select => "Select".to_string(),
        Tool::Move => "Move".to_string(),
        Tool::Rotate => "Rotate".to_string(),
        Tool::Resize => "Resize".to_string(),
        Tool::Sculpt => format!("{:?} brush", ed.brush),
        Tool::Pencil => "Grease Pencil".to_string(),
        Tool::Edit => format!("Edit {} | {} selected", ["Vertex", "Edge", "Face"][ed.edit.select as usize], ed.edit.sel.len()),
    };
    let tool = if ed.animate { format!("Animate {:.2}s | {tool}", ed.clock.time) } else { tool };
    for (line, text) in ["User Perspective".to_string(), format!("{} | {selected}", project.name), tool]
        .into_iter()
        .enumerate()
    {
        painter.text(
            rect.min + Vec2::new(56.0, 8.0 + line as f32 * 16.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(12.5),
            Color32::from_gray(225),
        );
    }
}

/// The vertical tool strip on the left.
fn toolbar(ui: &mut egui::Ui, ed: &mut Editor, rect: Rect) {
    let area = Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::new(44.0, rect.height() - 12.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.spacing_mut().item_spacing.y = 2.0;
    if ed.tool == Tool::Sculpt {
        let icons = [Icon::Draw, Icon::Carve, Icon::Inflate, Icon::Smooth, Icon::Grab];
        for (n, brush) in Brush::ALL.into_iter().enumerate() {
            let clicked = match icons.get(n) {
                Some(&icon) => icon_button(&mut child, icon, ed.brush == brush).on_hover_text(format!("{brush:?}")).clicked(),
                None => child.add_sized([44.0, 28.0], egui::Button::new(egui::RichText::new(brush.short()).size(11.0)).selected(ed.brush == brush)).on_hover_text(format!("{brush:?}")).clicked(),
            };
            if clicked {
                ed.brush = brush;
            }
        }
    } else if ed.tool == Tool::Edit {
        for (op, icon, name) in [(Op::Move, Icon::Move, "Move"), (Op::Rotate, Icon::Rotate, "Rotate"), (Op::Resize, Icon::Scale, "Resize")] {
            if icon_button(&mut child, icon, ed.edit.op == op).on_hover_text(name).clicked() {
                ed.edit.op = op;
            }
        }
    } else {
        for (tool, icon, name) in [
            (Tool::Select, Icon::Select, "Select"),
            (Tool::Move, Icon::Move, "Move"),
            (Tool::Rotate, Icon::Rotate, "Rotate"),
            (Tool::Resize, Icon::Scale, "Resize"),
        ] {
            if icon_button(&mut child, icon, ed.tool == tool).on_hover_text(name).clicked() {
                ed.tool = tool;
            }
        }
    }
}

/// The axis ball in the top right corner; tap an end to look from there.
fn navigation_gizmo(ui: &mut egui::Ui, ed: &mut Editor, view: &View, rect: Rect) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let center = Pos2::new(rect.right() - 44.0, rect.top() + 44.0);
    let painter = ui.painter_at(rect);
    let mut ends = Vec::new();
    for (axis, name, color) in AXIS_COLORS {
        for sign in [1.0_f32, -1.0] {
            let d = axis.dir() * sign;
            let at = center + Vec2::new(d.dot(view.right), -d.dot(view.up)) * 28.0;
            ends.push((d.dot(view.forward), at, axis, sign, name, color));
        }
    }
    // Far ends first so near ones sit on top.
    ends.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (n, &(_, at, axis, sign, name, color)) in ends.iter().enumerate() {
        if sign > 0.0 {
            painter.line_segment([center, at], Stroke::new(2.0_f32, color));
            painter.circle_filled(at, 9.0, color);
            painter.text(at, egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.0), Color32::BLACK);
        } else {
            painter.circle(at, 7.0, color.gamma_multiply(0.45), Stroke::new(1.0_f32, color));
        }
        let hit = Rect::from_center_size(at, Vec2::splat(22.0));
        if ui.interact(hit, ui.id().with(("gizmo", n)), Sense::click()).clicked() {
            let (yaw, pitch) = match axis {
                Axis::X => (FRAC_PI_2 * sign, 0.0),
                Axis::Y => (0.0, 1.5 * sign),
                _ => (if sign > 0.0 { 0.0 } else { PI }, 0.0),
            };
            ed.camera.yaw = yaw;
            ed.camera.pitch = pitch;
        }
    }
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
    let raw = editing(ed);
    let hit_at = |project: &Project, at: Pos2| -> Option<Hit> {
        pick(&world_meshes(project, library, raw), view.eye, view.ray(at))
    };
    if ed.tool == Tool::Edit {
        edit_interact(ed, project, library, response, view);
        return;
    }
    if ed.tool == Tool::Pencil {
        pencil_interact(ed, project, response, view, &hit_at);
        return;
    }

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
                ed.clock.playing = false;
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
            Some(Drag::EditXform { .. }) | None => {}
        }
        ed.drag = drag;
    }

    if response.drag_stopped() {
        // In Animate mode, letting go of an object records where it ended up.
        if let Some(Drag::Transform { start, .. }) = ed.drag.take() {
            let t = ed.clock.time;
            if let Some(o) = ed.selected.and_then(|i| project.objects.get_mut(i)) {
                if ed.animate && transform_changed(o, &start) {
                    o.auto_key(t, &start);
                }
            }
        }
        ed.drag = None;
    }
}

/// The object shown without modifiers because its mesh is being edited.
fn editing(ed: &Editor) -> Option<usize> {
    if ed.tool == Tool::Edit { ed.selected } else { None }
}

/// Taps pick vertices, edges or faces; dragging near the selection moves it, elsewhere orbits.
fn edit_interact(ed: &mut Editor, project: &mut Project, library: &Library, response: &egui::Response, view: &View) {
    // Make the selected object editable the first time it is edited.
    if let Some(o) = ed.selected.and_then(|i| project.objects.get_mut(i)) {
        if o.shape != Shape::Camera {
            sculpt::begin(o, library.get(o.shape));
        }
    }
    let count = ed.selected.and_then(|i| project.objects.get(i)).and_then(|o| o.sculpted.as_ref()).map_or(0, |m| m.verts.len());
    ed.edit.sel.retain(|&v| (v as usize) < count);

    if response.clicked() {
        if let Some(at) = response.interact_pointer_pos() {
            let element = ed
                .selected
                .and_then(|i| project.objects.get(i))
                .and_then(|o| meshedit::pick_element(o, view, at, ed.edit.select));
            if let Some(e) = element {
                meshedit::toggle(&mut ed.edit.sel, &e);
            } else {
                ed.edit.sel.clear();
                let hit = pick(&world_meshes(project, library, editing(ed)), view.eye, view.ray(at));
                if let Some(h) = hit.filter(|h| project.objects[h.object].shape != Shape::Camera) {
                    ed.selected = Some(h.object);
                }
            }
        }
    }

    if response.drag_started() {
        let origin = ui_origin(response);
        let near_selection = || {
            let o = ed.selected.and_then(|i| project.objects.get(i))?;
            let c = meshedit::centroid(o, &ed.edit.sel)?;
            let at = view.project(c)?;
            Some(at.distance(origin?) < 80.0)
        };
        ed.drag = Some(if response.dragged_by(egui::PointerButton::Middle) {
            Drag::Pan
        } else if response.dragged_by(egui::PointerButton::Secondary) || near_selection() != Some(true) {
            Drag::Orbit
        } else {
            let start = ed.selected.and_then(|i| project.objects.get(i)).and_then(|o| o.sculpted.clone());
            match start {
                Some(start) => {
                    ed.checkpoint(project);
                    Drag::EditXform { start, total: Vec2::ZERO }
                }
                None => Drag::Orbit,
            }
        });
    }

    if response.dragged() {
        let delta = response.drag_delta();
        let mut drag = ed.drag.take();
        match &mut drag {
            Some(Drag::Orbit) => {
                ed.camera.yaw -= delta.x * 0.008;
                ed.camera.pitch = (ed.camera.pitch + delta.y * 0.008).clamp(-1.5, 1.5);
            }
            Some(Drag::Pan) => pan(&mut ed.camera, view, delta),
            Some(Drag::EditXform { start, total }) => {
                *total += delta;
                let axis = (ed.axis != Axis::Free).then(|| ed.axis.dir());
                if let Some(o) = ed.selected.and_then(|i| project.objects.get_mut(i)) {
                    meshedit::transform_selection(o, start, &ed.edit.sel, *total, ed.edit.op, axis, view);
                }
            }
            _ => {}
        }
        ed.drag = drag;
    }
    if response.drag_stopped() {
        ed.drag = None;
    }
}

fn ui_origin(response: &egui::Response) -> Option<Pos2> {
    response.ctx.input(|i| i.pointer.press_origin())
}

/// Vertices, edges and the selection drawn over the object being edited.
fn edit_overlay(painter: &egui::Painter, ed: &Editor, project: &Project, view: &View) {
    let Some(o) = ed.selected.and_then(|i| project.objects.get(i)) else { return };
    let Some(m) = o.sculpted.as_ref() else { return };
    let world = meshedit::world_verts(o);
    let screen: Vec<Option<Pos2>> = world.iter().map(|&p| view.project(p)).collect();
    let sel = &ed.edit.sel;
    let light = m.tris.len() <= 1500;
    let closed = m.is_closed();
    let normal = sculpt::normals(&world, &m.tris);
    let facing = |i: usize| !closed || normal[i].dot(view.eye - world[i]) > 0.0;
    let hot = Color32::from_rgb(255, 160, 40);
    for &f in &meshedit::selected_faces(m, sel) {
        let pts: Option<Vec<Pos2>> = m.tris[f].iter().map(|&v| screen[v as usize]).collect();
        if let Some(pts) = pts {
            painter.add(egui::Shape::convex_polygon(pts, hot.gamma_multiply(0.35), Stroke::NONE));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !seen.insert((a.min(b), a.max(b))) {
                continue;
            }
            let both = sel.contains(&a) && sel.contains(&b);
            if !light && !both {
                continue;
            }
            if !both && !(facing(a as usize) && facing(b as usize)) {
                continue;
            }
            if let (Some(p), Some(q)) = (screen[a as usize], screen[b as usize]) {
                let stroke = if both { Stroke::new(2.5_f32, hot) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(90)) };
                painter.line_segment([p, q], stroke);
            }
        }
    }
    for (i, p) in screen.iter().enumerate() {
        let Some(p) = *p else { continue };
        if sel.contains(&(i as u32)) {
            painter.circle_filled(p, 5.0, hot);
        } else if light && facing(i) {
            painter.circle_filled(p, 2.0, Color32::from_gray(225));
        }
    }
    if let Some(at) = meshedit::centroid(o, sel).and_then(|c| view.project(c)) {
        painter.circle_stroke(at, 16.0, Stroke::new(2.0_f32, hot));
        painter.circle_filled(at, 3.0, hot);
    }
}

/// Bottom bar of Edit mode.
fn edit_bar(ui: &mut egui::Ui, ed: &mut Editor, project: &mut Project, library: &Library) {
    let target = ed.selected.filter(|&i| i < project.objects.len() && project.objects[i].shape != Shape::Camera);
    ui.horizontal_wrapped(|ui| {
        for (m, name) in [(SelMode::Vertex, "Vertex"), (SelMode::Edge, "Edge"), (SelMode::Face, "Face")] {
            ui.selectable_value(&mut ed.edit.select, m, name);
        }
        ui.separator();
        for (axis, name) in [(Axis::Free, "Free"), (Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
            ui.selectable_value(&mut ed.axis, axis, name);
        }
    });
    let Some(i) = target else {
        ui.weak("Tap an object, then edit its vertices, edges and faces.");
        return;
    };
    let mut note = "";
    ui.horizontal_wrapped(|ui| {
        let sel = ed.edit.sel.clone();
        if ui.button("Extrude").clicked() {
            ed.checkpoint(project);
            let o = &mut project.objects[i];
            let mesh = sculpt::begin(o, library.get(o.shape));
            if meshedit::selected_faces(mesh, &sel).is_empty() {
                note = "Select a face to extrude, or the corners of one.";
                ed.undo.pop();
            } else {
                ed.edit.sel = meshedit::extrude(mesh, &sel);
                ed.edit.op = Op::Move;
                note = "Drag the new faces out.";
            }
        }
        if ui.button("Subdivide").clicked() {
            ed.checkpoint(project);
            let o = &mut project.objects[i];
            let mesh = sculpt::begin(o, library.get(o.shape));
            if mesh.tris.len() < 60_000 {
                ed.edit.sel = meshedit::subdivide(mesh, &sel);
            } else {
                note = "That mesh is already very dense.";
            }
        }
        if ui.button("Delete").clicked() {
            ed.checkpoint(project);
            let o = &mut project.objects[i];
            let mesh = sculpt::begin(o, library.get(o.shape));
            meshedit::delete_faces(mesh, &sel);
            ed.edit.sel.clear();
        }
        if ui.button("All").clicked() {
            let n = project.objects[i].sculpted.as_ref().map_or(0, |m| m.verts.len());
            ed.edit.sel = (0..n as u32).collect();
        }
        if ui.button("None").clicked() {
            ed.edit.sel.clear();
        }
    });
    if note.is_empty() {
        ui.weak("Tap to select. Drag the orange ring to move, turn or scale the selection.");
    } else {
        ui.weak(note);
    }
}

fn modifiers_section(ui: &mut egui::Ui, o: &mut Object, track: &mut dyn FnMut(egui::Response)) -> bool {
    let mut structural = false;
    ui.separator();
    ui.strong("Modifiers");
    let mut remove = None;
    for (n, m) in o.modifiers.iter_mut().enumerate() {
        let label = m.label();
        ui.horizontal(|ui| {
            track(ui.checkbox(&mut m.on, egui::RichText::new(label).color(theme::RUST).strong()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Remove").clicked() {
                    remove = Some(n);
                }
            });
        });
        match &mut m.kind {
            Kind::Subdivision { levels } => track(ui.add(egui::Slider::new(levels, 1..=3).text("Levels"))),
            Kind::Mirror { axis } => {
                ui.horizontal(|ui| {
                    for a in Axis3::ALL {
                        track(ui.selectable_value(axis, a, format!("{a:?}")));
                    }
                });
            }
            Kind::Array { count, offset } => {
                track(ui.add(egui::Slider::new(count, 1..=20).text("Count")));
                ui.horizontal(|ui| {
                    ui.label("Offset");
                    for v in [&mut offset.x, &mut offset.y, &mut offset.z] {
                        track(ui.add(egui::DragValue::new(v).speed(0.02).range(-5.0..=5.0)));
                    }
                });
            }
            Kind::Solidify { thickness } => track(ui.add(egui::Slider::new(thickness, 0.0..=0.5).text("Thickness"))),
            Kind::Smooth { factor, passes } => {
                track(ui.add(egui::Slider::new(factor, 0.0..=1.0).text("Factor")));
                track(ui.add(egui::Slider::new(passes, 1..=10).text("Passes")));
            }
            Kind::Twist { axis, angle } => {
                ui.horizontal(|ui| {
                    for a in Axis3::ALL {
                        track(ui.selectable_value(axis, a, format!("{a:?}")));
                    }
                });
                track(ui.add(egui::Slider::new(angle, -360.0..=360.0).text("Angle")));
            }
        }
        ui.add_space(4.0);
    }
    if let Some(n) = remove {
        o.modifiers.remove(n);
        structural = true;
    }
    ui.menu_button("+ Add modifier", |ui| {
        for preset in Modifier::presets() {
            if ui.button(preset.label()).clicked() {
                o.modifiers.push(preset);
                structural = true;
                ui.close();
            }
        }
    });
    structural
}

/// Small pictures for the Add menu, rendered by the same ray tracer as Render image.
const ICONS: [(&str, &[u8]); 15] = [
    ("plane", include_bytes!("../assets/icons/plane.rgba")),
    ("cube", include_bytes!("../assets/icons/cube.rgba")),
    ("circle", include_bytes!("../assets/icons/circle.rgba")),
    ("uv-sphere", include_bytes!("../assets/icons/uv-sphere.rgba")),
    ("ico-sphere", include_bytes!("../assets/icons/ico-sphere.rgba")),
    ("cylinder", include_bytes!("../assets/icons/cylinder.rgba")),
    ("cone", include_bytes!("../assets/icons/cone.rgba")),
    ("torus", include_bytes!("../assets/icons/torus.rgba")),
    ("grid", include_bytes!("../assets/icons/grid.rgba")),
    ("capsule", include_bytes!("../assets/icons/capsule.rgba")),
    ("camera", include_bytes!("../assets/icons/camera.rgba")),
    ("block", include_bytes!("../assets/icons/block.rgba")),
    ("ball", include_bytes!("../assets/icons/ball.rgba")),
    ("wedge", include_bytes!("../assets/icons/wedge.rgba")),
    ("cylinder-part", include_bytes!("../assets/icons/cylinder-part.rgba")),
];

pub type Icons = std::collections::HashMap<&'static str, egui::TextureHandle>;

fn load_icons(ctx: &egui::Context) -> Icons {
    ICONS
        .iter()
        .filter(|(_, px)| px.len() == 48 * 48 * 4)
        .map(|(name, px)| (*name, ctx.load_texture(format!("icon-{name}"), egui::ColorImage::from_rgba_unmultiplied([48, 48], px), egui::TextureOptions::LINEAR)))
        .collect()
}

/// A menu entry with its picture in front.
fn icon_item(ui: &mut egui::Ui, icons: &Icons, key: &str, label: &str) -> egui::Response {
    match icons.get(key) {
        Some(t) => ui.add(egui::Button::image_and_text(egui::Image::new((t.id(), Vec2::splat(22.0))), label)),
        None => ui.button(label),
    }
}

/// Colour as drawn: see-through objects fade towards the background, neon ones glow.
fn shown_color(o: &Object) -> [u8; 3] {
    let mix = |c: u8, to: f32, k: f32| (c as f32 + (to - c as f32) * k).clamp(0.0, 255.0) as u8;
    let mut c = o.color;
    if o.material == Material::Neon {
        c = c.map(|v| mix(v, 255.0, 0.35));
    }
    let fade = o.transparency.clamp(0.0, 1.0) * 0.8;
    c.map(|v| mix(v, 70.0, fade))
}

fn transform_changed(a: &Object, b: &Object) -> bool {
    a.pos != b.pos || a.rot != b.rot || a.size != b.size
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
        Tool::Select | Tool::Sculpt | Tool::Edit | Tool::Pencil => {}
    }
}

/// Plays every Effect component as glowing sprites over the viewport.
fn draw_effects(painter: &egui::Painter, project: &Project, view: &View, sim: Option<&Sim>) {
    let time = painter.ctx().input(|i| i.time) as f32;
    let mut any = false;
    for (idx, o) in project.objects.iter().enumerate() {
        for c in &o.components {
            let Component::Water { quality, fill } = c else { continue };
            any = true;
            // While Sim runs the live water is drawn; otherwise the water at rest.
            let live = sim.and_then(|s| s.water().iter().find(|(i, _)| *i == idx)).map(|(_, f)| f);
            let rest;
            let (points, spacing): (&[V3], f32) = match live {
                Some(f) => (&f.pos, f.spacing),
                None => {
                    rest = crate::fluid::initial(crate::fluid::Tank::of(o.pos, o.size), *fill, *quality);
                    (&rest.0, rest.1)
                }
            };
            let mut order: Vec<(f32, usize)> = points.iter().enumerate().map(|(k, p)| ((*p - view.eye).len(), k)).collect();
            order.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, k) in order {
                let p = points[k];
                let Some(at) = view.project(p) else { continue };
                let px = (spacing * 0.8 / view.units_per_point(p)).clamp(1.0, 40.0);
                // Fast water turns white, like foam; calm water stays deep blue.
                let foam = live.map_or(0.0, |f| (f.speed(k) / 60.0).clamp(0.0, 1.0));
                let (r, g, b) = (40.0 + 200.0 * foam, 130.0 + 100.0 * foam, 235.0 + 20.0 * foam);
                painter.circle_filled(at, px * 1.4, Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, 38));
                painter.circle_filled(at, px, Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, 170));
            }
        }
        for c in &o.components {
            let Component::Effect(e) = c else { continue };
            any = true;
            for d in particles::dots(*e, o.pos, o.size, time) {
                let Some(p) = view.project(d.pos) else { continue };
                let px = (d.radius / view.units_per_point(d.pos)).clamp(0.6, 90.0);
                let [r, g, b] = d.color;
                let tone = |a: f32| Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8);
                if let Some(tail) = d.tail {
                    if let Some(q) = view.project(d.pos + tail) {
                        painter.line_segment([p, q], Stroke::new(1.2_f32, tone(d.alpha)));
                    }
                    continue;
                }
                if d.glow {
                    painter.circle_filled(p, px * 2.6, tone(d.alpha * 0.07));
                    painter.circle_filled(p, px * 1.7, tone(d.alpha * 0.16));
                    painter.circle_filled(p, px, tone(d.alpha * 0.8));
                    painter.circle_filled(p, px * 0.45, Color32::from_rgba_unmultiplied(255, 255, 255, (d.alpha * 140.0) as u8));
                } else {
                    painter.circle_filled(p, px, tone(d.alpha));
                }
            }
        }
    }
    if any {
        painter.ctx().request_repaint();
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
    draw_effects(painter, project, view, ed.sim.as_ref());
    draw_pencils(painter, ed, project, view);
    if ed.tool == Tool::Edit {
        edit_overlay(painter, ed, project, view);
        return;
    }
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
    for (axis, name, color) in AXIS_COLORS {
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
        match self.auth.tick(ui.ctx()) {
            Some(crate::account::Event::SignedIn) => {
                self.page = Page::Splash;
                self.message.clear();
                // Live rooms show the account name instead of a made-up one.
                if let Some(a) = &self.auth.account {
                    self.live.use_name(&a.name);
                }
            }
            Some(crate::account::Event::Expired) => {
                self.page = Page::Login;
                self.auth.error = "Your session ended. Sign in again.".into();
            }
            None => {}
        }
        self.app_size.apply(ui.ctx());
        if self.editor.is_some() {
            self.editor_screen(ui);
            if self.editor.as_ref().is_some_and(|e| e.settings_open) {
                self.settings_window(ui.ctx());
            }
        } else {
            self.start_screen(ui);
        }
        self.update_prompt(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(text) = serde_json::to_string(&self.projects) {
            storage.set_string(STORAGE_KEY, text);
        }
        storage.set_string(AI_KEY, self.ai.key.clone());
        storage.set_string(LANG_KEY, self.lang.code().to_string());
        storage.set_string(SIZE_KEY, self.app_size.code().to_string());
        storage.set_string(EXT_KEY, crate::extensions::save_text());
        storage.set_string(GUEST_KEY, if self.auth.guest { "1" } else { "" }.to_string());
        let (token, user) = self.auth.account.as_ref().map_or((String::new(), String::new()), |a| (a.token.clone(), a.name.clone()));
        storage.set_string(TOKEN_KEY, token);
        storage.set_string(USER_KEY, user);
        storage.set_string(LAST_KEY, self.last.map_or_else(String::new, |i| i.to_string()));
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(3)
    }
}
