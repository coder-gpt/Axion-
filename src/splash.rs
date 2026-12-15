//! The start screen: a centred panel with New File and Getting Started columns.

use crate::app::App;
use crate::icons::{menu_row, Icon};
use crate::keyboard::name_field;
use crate::scene::Template;
use crate::update;
use eframe::egui::{self, Color32, Vec2};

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
        let backdrop = egui::Frame::new().fill(Color32::from_gray(57)).inner_margin(10);
        egui::CentralPanel::default().frame(backdrop).show_inside(ui, |ui| {
            // A faint grid, like an empty viewport behind the splash.
            let area = ui.max_rect().expand(10.0);
            let stroke = egui::Stroke::new(1.0_f32, Color32::from_gray(68));
            let mut x = area.left();
            while x < area.right() {
                ui.painter().vline(x, area.y_range(), stroke);
                x += 36.0;
            }
            let mut y = area.top();
            while y < area.bottom() {
                ui.painter().hline(area.x_range(), y, stroke);
                y += 36.0;
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width().min(460.0);
                let side = (ui.available_width() - width) / 2.0;
                ui.add_space((ui.available_height() * 0.08).min(60.0));
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    egui::Frame::new()
                        .fill(Color32::from_gray(28))
                        .corner_radius(8)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(width - 24.0);
                                self.header(ui);
                                ui.separator();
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
            ui.add(egui::Image::new((self.logo.id(), Vec2::splat(40.0))));
            ui.label(egui::RichText::new("Blend-rust").size(22.0).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("v {}", update::CURRENT));
            });
        });
    }

    fn splash(&mut self, ui: &mut egui::Ui) {
        let has_last = self.last.is_some();
        ui.columns(2, |columns| {
            let left = &mut columns[0];
            left.weak("New File");
            for (label, stem, template) in [
                ("General", "General", Template::Block),
                ("Sculpting", "Sculpting", Template::Sculpt),
                ("Baseplate", "Baseplate", Template::Baseplate),
                ("Empty", "Empty", Template::Empty),
            ] {
                if menu_row(left, Icon::NewFile, label).clicked() {
                    self.create(stem, template);
                }
            }
            let right = &mut columns[1];
            right.weak("Getting Started");
            for (label, page) in [("Manual", Page::Manual), ("Release Notes", Page::Notes), ("Credits", Page::Credits)] {
                if menu_row(right, Icon::Globe, label).clicked() {
                    self.page = page;
                }
            }
            if menu_row(right, Icon::Globe, "Website").clicked() {
                open_website(right);
            }
        });
        ui.add_space(8.0);
        if menu_row(ui, Icon::Folder, "Open...").clicked() {
            self.page = Page::Open;
        }
        let recover = ui.add_enabled_ui(has_last, |ui| menu_row(ui, Icon::Clock, "Recover Last Session"));
        if recover.inner.clicked() {
            if let Some(i) = self.last.filter(|&i| i < self.projects.len()) {
                self.open(i);
            }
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
                    "Choose Sculpt Mode at the top to get the brushes.",
                    "Tap an end of the axis ball to view from that side.",
                    "Scene lists objects; tap a name there to rename it.",
                    "Export makes Roblox, OBJ, STL and glTF files.",
                ] {
                    ui.label(line);
                }
            }
            Page::Notes => {
                ui.strong(format!("Version {}", update::CURRENT));
                for line in [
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
