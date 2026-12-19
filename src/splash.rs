//! The start screen: a centred panel with New File and Getting Started columns.

use crate::app::App;
use crate::i18n::{tr, Lang};
use crate::icons::{menu_row, paint, Icon};
use crate::keyboard::{name_field, password_field};
use crate::scene::Template;
use crate::theme;
use crate::update;
use eframe::egui::{self, Color32, Sense, Vec2};

const REPOSITORY: &str = "https://github.com/coder-gpt/Axion-";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Splash,
    Open,
    Manual,
    Notes,
    Credits,
    Login,
    Settings,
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
                                self.language_row(ui);
                                match self.page {
                                    Page::Splash => self.splash(ui),
                                    Page::Login => self.login_page(ui),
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
                ui.label(egui::RichText::new(tr(self.lang, "3D modeling and animation")).size(12.5).color(theme::DIM));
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
        let l = self.lang;
        self.account_row(ui);
        if menu_row(ui, Icon::Key, tr(l, "Settings")).clicked() {
            self.page = Page::Settings;
        }
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr(l, "New project")).size(12.0).color(theme::DIM));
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
                    if tile(column, *icon, tr(l, title), tr(l, note), width).clicked() {
                        self.create(title, *template);
                    }
                }
            });
        }
        ui.add_space(6.0);
        if menu_row(ui, Icon::Folder, tr(l, "Open...")).clicked() {
            self.page = Page::Open;
        }
        let recover = ui.add_enabled_ui(has_last, |ui| menu_row(ui, Icon::Clock, tr(l, "Recover Last Session")));
        if recover.inner.clicked() {
            if let Some(i) = self.last.filter(|&i| i < self.projects.len()) {
                self.open(i);
            }
        }
        ui.separator();
        for (label, page) in [("Manual", Page::Manual), ("Release Notes", Page::Notes), ("Credits", Page::Credits)] {
            if menu_row(ui, Icon::Globe, tr(l, label)).clicked() {
                self.page = page;
            }
        }
        if menu_row(ui, Icon::Globe, tr(l, "Website")).clicked() {
            open_website(ui);
        }
        if cfg!(target_os = "android") {
            self.update_row(ui);
        }
        if !self.message.is_empty() {
            ui.colored_label(Color32::YELLOW, &self.message);
        }
    }

    fn language_row(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(tr(self.lang, "Language")).size(12.0).color(theme::DIM));
            egui::ComboBox::from_id_salt("language").selected_text(self.lang.name()).show_ui(ui, |ui| {
                for lang in Lang::ALL {
                    ui.selectable_value(&mut self.lang, lang, lang.name());
                }
            });
        });
    }

    fn account_row(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        match self.auth.account.clone() {
            Some(account) => {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{} {}", tr(l, "Signed in as"), account.name)).color(theme::TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr(l, "Sign out")).clicked() {
                            self.auth.sign_out();
                            self.page = Page::Login;
                        }
                    });
                });
            }
            None => {
                if menu_row(ui, Icon::Globe, tr(l, "Sign in")).clicked() {
                    self.page = Page::Login;
                }
            }
        }
        ui.add_space(4.0);
    }

    /// App size, language and account. Shown as a page on the start screen and as a window in the editor.
    pub fn settings_body(&mut self, ui: &mut egui::Ui, with_language: bool) {
        let l = self.lang;
        ui.label(egui::RichText::new(tr(l, "App size")).size(12.0).color(theme::DIM));
        egui::ComboBox::from_id_salt("app-size").selected_text(tr(l, self.app_size.name())).show_ui(ui, |ui| {
            for size in crate::settings::AppSize::ALL {
                ui.selectable_value(&mut self.app_size, size, tr(l, size.name()));
            }
        });
        if self.app_size == crate::settings::AppSize::Desktop {
            ui.weak(tr(l, "Desktop lays the app out at least 720 dp wide, like a computer. Everything gets smaller."));
        }
        ui.add_space(8.0);
        if with_language {
            self.language_row(ui);
            ui.add_space(8.0);
        }
        self.account_row(ui);
    }

    pub fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new(tr(self.lang, "Settings")).open(&mut open).collapsible(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            self.settings_body(ui, true);
        });
        if !open {
            if let Some(e) = &mut self.editor {
                e.settings_open = false;
            }
        }
    }

    fn login_page(&mut self, ui: &mut egui::Ui) {
        let l = self.lang;
        ui.add_space(8.0);
        let title = if self.auth.register { "Create account" } else { "Sign in" };
        ui.label(egui::RichText::new(tr(l, title)).size(20.0).strong().color(theme::TEXT));
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tr(l, "Username")).size(12.0).color(theme::DIM));
        name_field(ui, &mut self.auth.name, tr(l, "Username"));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr(l, "Password")).size(12.0).color(theme::DIM));
        let entered = password_field(ui, &mut self.auth.password, tr(l, "Password"));
        if self.auth.register {
            ui.weak(tr(l, "8 or more characters"));
        }
        let enter = entered.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let go = ui.add_enabled(
                !self.auth.busy && !self.auth.waiting_for_discord(),
                egui::Button::new(egui::RichText::new(tr(l, title)).strong().color(Color32::WHITE)).fill(theme::RUST).min_size(Vec2::new(150.0, 34.0)),
            );
            if go.clicked() || enter {
                self.auth.submit(ui.ctx());
            }
            if self.auth.busy {
                ui.spinner();
            }
        });
        let other = if self.auth.register { "I already have an account" } else { "Create account" };
        if ui.link(tr(l, other)).clicked() {
            self.auth.register = !self.auth.register;
            self.auth.error.clear();
        }
        if !self.auth.error.is_empty() {
            ui.add_space(4.0);
            ui.colored_label(Color32::from_rgb(255, 120, 110), self.auth.error.clone());
        }
        if crate::account::Auth::discord_available() {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            if self.auth.waiting_for_discord() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr(l, "Waiting for Discord..."));
                });
                ui.weak(tr(l, "Finish in your browser, then come back here."));
                if ui.button(tr(l, "Cancel")).clicked() {
                    self.auth.cancel_discord();
                }
            } else if ui
                .add(
                    egui::Button::new(egui::RichText::new(tr(l, "Sign in with Discord")).strong().color(Color32::WHITE))
                        .fill(Color32::from_rgb(88, 101, 242))
                        .min_size(Vec2::new(ui.available_width(), 36.0)),
                )
                .clicked()
            {
                self.auth.start_discord(ui.ctx());
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        if ui.button(tr(l, "Continue as guest")).clicked() {
            self.auth.guest = true;
            self.page = Page::Splash;
        }
        ui.weak(tr(l, "Accounts are optional. Guests can use everything on this device."));
    }

    fn update_row(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let status = self.update_status();
            let busy = matches!(status, update::Status::Checking | update::Status::Downloading(_));
            if ui.add_enabled(!busy, egui::Button::new(tr(self.lang, "Check for updates"))).clicked() {
                self.skipped = None;
                update::check(self.update.clone(), ui.ctx().clone());
            }
            match status {
                update::Status::Checking => {
                    ui.spinner();
                }
                update::Status::UpToDate => {
                    ui.weak(tr(self.lang, "Up to date."));
                }
                update::Status::Failed(e) => {
                    ui.colored_label(Color32::YELLOW, e);
                }
                _ => {}
            }
        });
    }

    fn subpage(&mut self, ui: &mut egui::Ui, page: Page) {
        if ui.button(tr(self.lang, "< Back")).clicked() {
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
            Page::Splash | Page::Login => {}
            Page::Settings => self.settings_body(ui, false),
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
