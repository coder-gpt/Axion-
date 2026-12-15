//! The start screen: a centred panel with New File and Getting Started columns.

use crate::app::App;
use crate::icons::{menu_row, paint, Icon};
use crate::keyboard::name_field;
use crate::scene::Template;
use crate::theme;
use crate::update;
use eframe::egui::{self, Color32, Sense, Vec2};

const REPOSITORY: &str = "https://github.com/coder-gpt/Blend-rust";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Splash,
    Open,
    Manual,
    Notes,
    Credits,
}

impl App {
    pub fn start_screen(&mut self, ui: &mut egui::Ui) {
        let backdrop = egui::Frame::new().fill(theme::BG).inner_margin(12);
        egui::CentralPanel::default().frame(backdrop).show_inside(ui, |ui| {
            // Soft rust-coloured glow in the corner: stacked, nearly transparent circles.
            let area = ui.max_rect();
            let glow = area.left_top() + Vec2::new(area.width() * 0.2, 40.0);
            for step in 0..14 {
                let radius = 60.0 + step as f32 * 34.0;
                ui.painter().circle_filled(glow, radius, Color32::from_rgba_unmultiplied(255, 85, 0, 4));
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width().min(480.0);
                let side = (ui.available_width() - width) / 2.0;
                ui.add_space((ui.available_height() * 0.04).min(30.0));
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    egui::Frame::new()
                        .fill(theme::SURFACE)
                        .stroke(egui::Stroke::new(1.0_f32, Color32::from_white_alpha(22)))
                        .corner_radius(20)
                        .inner_margin(16)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(width - 32.0);
                                self.header(ui);
                                ui.add_space(6.0);
                                match self.page {
                                    Page::Splash => self.splash(ui),
                                    page => self.subpage(ui, page),
                                }
                            });
                        });
                });
            });
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((self.logo.id(), Vec2::splat(56.0))).corner_radius(14));
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.label(egui::RichText::new("Axion").size(28.0).strong().color(theme::TEXT));
                    ui.label(egui::RichText::new("TM").size(10.0).color(theme::DIM));
                });
                ui.label(egui::RichText::new("3D modeling and animation").size(12.5).color(theme::DIM));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                egui::Frame::new()
                    .fill(theme::RAISED)
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| ui.label(egui::RichText::new(format!("v {}", update::CURRENT)).size(12.0).color(theme::DIM)));
            });
        });
    }

    fn splash(&mut self, ui: &mut egui::Ui) {
        let has_last = self.last.is_some();
        ui.add_space(4.0);
        ui.label(egui::RichText::new("New project").size(12.0).color(theme::DIM));
        let tiles = [
            (Icon::Move, "General", "One block", Template::Block),
            (Icon::Draw, "Sculpting", "A ball to shape", Template::Sculpt),
            (Icon::Scale, "Baseplate", "Flat ground", Template::Baseplate),
            (Icon::NewFile, "Empty", "Start from nothing", Template::Empty),
        ];
        for row in tiles.chunks(2) {
            ui.columns(2, |columns| {
                for (column, (icon, title, note, template)) in columns.iter_mut().zip(row) {
                    let width = column.available_width();
                    if tile(column, *icon, title, note, width).clicked() {
                        self.create(title, *template);
                    }
                }
            });
        }
        ui.add_space(6.0);
        if menu_row(ui, Icon::Folder, "Open...").clicked() {
            self.page = Page::Open;
        }
        let recover = ui.add_enabled_ui(has_last, |ui| menu_row(ui, Icon::Clock, "Recover Last Session"));
        if recover.inner.clicked() {
            if let Some(i) = self.last.filter(|&i| i < self.projects.len()) {
                self.open(i);
            }
        }
        ui.separator();
        for (label, page) in [("Manual", Page::Manual), ("Release Notes", Page::Notes), ("Credits", Page::Credits)] {
            if menu_row(ui, Icon::Globe, label).clicked() {
                self.page = page;
            }
        }
        if menu_row(ui, Icon::Globe, "Website").clicked() {
            open_website(ui);
        }
        if cfg!(target_os = "android") {
            self.update_row(ui);
        }
        if !self.message.is_empty() {
            ui.colored_label(Color32::YELLOW, &self.message);
        }
    }

    fn update_row(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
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

    fn subpage(&mut self, ui: &mut egui::Ui, page: Page) {
        if ui.button("< Back").clicked() {
            self.page = Page::Splash;
            self.confirm_delete = None;
        }
        match page {
            Page::Open => self.open_list(ui),
            Page::Manual => {
                for line in [
                    "Drag an object to use the selected tool.",
                    "Drag empty space to orbit. Pinch to zoom, two fingers to pan.",
                    "Left strip: Select, Move, Rotate, Resize.",
                    "Sculpt at the top gives you the brushes.",
                    "Animate at the top opens the timeline: set the time, drag an object, and a keyframe is made. Tap the strip to scrub, then Play.",
                    "Select an object and open Scene to set its physics and add components. Untick Anchored and press Sim to drop it; Keep result or Reset ends it.",
                    "Export, then Roblox model + animation, makes a model with a script that plays your animation.",
                    "Tap an end of the axis ball to view from that side.",
                    "Scene lists objects; tap a name there to rename it.",
                    "Export makes Roblox, OBJ, STL and glTF files.",
                    "AI lets an AI app like Claude build in your project.",
                ] {
                    ui.label(line);
                }
            }
            Page::Notes => {
                ui.strong(format!("Version {}", update::CURRENT));
                for line in [
                    "Physics: Anchored, Collides, Material, See-through, Bounce, Friction, and a Sim button to watch things fall.",
                    "Components: lights, sounds, fire, smoke, sparkles, particles and scripts, all exported to Roblox.",
                    "Axion: new name, new icon and a new look.",
                    "Animate mode with a timeline and keyframes.",
                    "Export animations to Roblox as a model with a script.",
                    "AI control: let an AI app build in your project (the AI button).",
                    "New start screen and editor layout.",
                    "Names are typed with your phone's keyboard.",
                    "New app icon.",
                    "Selected objects get an orange outline.",
                ] {
                    ui.label(line);
                }
            }
            Page::Credits => {
                ui.label("Ferris the crab, by Karen Rustad Tölva (public domain).");
                ui.label("Axion™ © 2026 Axion Corporation.");
                ui.label("Built with Rust and egui.");
            }
            Page::Splash => {}
        }
    }

    fn open_list(&mut self, ui: &mut egui::Ui) {
        if self.projects.is_empty() {
            ui.weak("No projects yet. Pick one under New File.");
        }
        let (mut open, mut copy, mut delete) = (None, None, None);
        for i in (0..self.projects.len()).rev() {
            ui.push_id(i, |ui| {
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    name_field(ui, &mut self.projects[i].name, "Project name");
                    ui.weak(format!("{} object(s)", self.projects[i].objects.len()));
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
            self.delete(i);
        }
    }
}

#[cfg(target_os = "android")]
fn open_website(ui: &egui::Ui) {
    if crate::platform::open_url(REPOSITORY).is_err() {
        ui.ctx().copy_text(REPOSITORY.into());
    }
}

#[cfg(not(target_os = "android"))]
fn open_website(ui: &egui::Ui) {
    ui.ctx().open_url(egui::OpenUrl::new_tab(REPOSITORY));
}

/// A large card button with an icon, a title and a one-line note.
fn tile(ui: &mut egui::Ui, icon: Icon, title: &str, note: &str, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 84.0), Sense::click());
    let hot = response.hovered() || response.is_pointer_button_down_on();
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, if hot { theme::HOVER } else { theme::RAISED });
    if hot {
        painter.rect_stroke(rect, 14.0, egui::Stroke::new(1.5_f32, theme::RUST), egui::StrokeKind::Inside);
    }
    paint(painter, icon, rect.left_top() + Vec2::new(26.0, 24.0), 22.0, theme::RUST);
    painter.text(rect.left_bottom() + Vec2::new(14.0, -28.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(15.5), theme::TEXT);
    painter.text(rect.left_bottom() + Vec2::new(14.0, -11.0), egui::Align2::LEFT_CENTER, note, egui::FontId::proportional(11.5), theme::DIM);
    response
}
