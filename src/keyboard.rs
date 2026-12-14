//! A name field that works on Android, where NativeActivity gets no soft-keyboard text.

use eframe::egui::{self, Vec2};

const BUILT_IN: bool = cfg!(target_os = "android");

pub fn name_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    if !BUILT_IN {
        return ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY));
    }
    let open_id = ui.make_persistent_id(("keys", hint));
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let shown = if text.is_empty() { hint } else { text.as_str() };
    let mut response = ui.button(shown);
    if response.clicked() {
        open = !open;
    }
    if open {
        let before = text.clone();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(3.0);
            ui.spacing_mut().button_padding = Vec2::new(0.0, 6.0);
            let width = ((ui.available_width() - 27.0) / 10.0).clamp(20.0, 40.0);
            for row in ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"] {
                ui.horizontal(|ui| {
                    for key in row.chars() {
                        // Capitalise the first letter of each word.
                        let key = if text.is_empty() || text.ends_with(' ') { key.to_ascii_uppercase() } else { key };
                        if ui.add(egui::Button::new(key.to_string()).min_size(Vec2::new(width, 34.0))).clicked()
                            && text.chars().count() < 40
                        {
                            text.push(key);
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("space").min_size(Vec2::new(width * 4.0, 34.0))).clicked() {
                    text.push(' ');
                }
                if ui.add(egui::Button::new("delete").min_size(Vec2::new(width * 2.0, 34.0))).clicked() {
                    text.pop();
                }
                if ui.add(egui::Button::new("done").min_size(Vec2::new(width * 2.0, 34.0))).clicked() {
                    open = false;
                }
            });
        });
        if *text != before {
            response.mark_changed();
        }
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    response
}
