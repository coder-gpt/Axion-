//! Name fields. On Android they open a system dialog, because NativeActivity gets no
//! soft-keyboard text; elsewhere they are ordinary text boxes.

use eframe::egui;

#[cfg(not(target_os = "android"))]
pub fn name_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY))
}

#[cfg(target_os = "android")]
pub fn name_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    use crate::platform;

    // Remembers which field the open dialog belongs to.
    let pending = egui::Id::new("keyboard_field");
    let id = ui.make_persistent_id(hint);
    let shown = if text.is_empty() { hint } else { text.as_str() };
    let mut response = ui.add(egui::Button::new(shown).min_size(egui::vec2(ui.available_width(), 0.0)));
    if response.clicked() && platform::show_keyboard(hint, text).is_ok() {
        ui.data_mut(|d| d.insert_temp(pending, id));
    }
    if ui.data(|d| d.get_temp::<egui::Id>(pending)) == Some(id) {
        match platform::poll_keyboard() {
            Ok(None) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(150)),
            reply => {
                ui.data_mut(|d| d.remove::<egui::Id>(pending));
                if let Ok(Some(Some(typed))) = reply {
                    let typed: String = typed.trim().chars().take(40).collect();
                    if !typed.is_empty() && typed != *text {
                        *text = typed;
                        response.mark_changed();
                    }
                }
            }
        }
    }
    response
}
