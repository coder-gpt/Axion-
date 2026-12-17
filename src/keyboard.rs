//! Name fields. On Android they open a system dialog, because NativeActivity gets no
//! soft-keyboard text; elsewhere they are ordinary text boxes.

use eframe::egui;

#[cfg(not(target_os = "android"))]
pub fn name_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY))
}

/// Like a name field, but the text is hidden.
#[cfg(not(target_os = "android"))]
pub fn password_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(egui::TextEdit::singleline(text).password(true).hint_text(hint).desired_width(f32::INFINITY))
}

/// A big box for code. Elsewhere it is an ordinary multi-line text edit.
#[cfg(not(target_os = "android"))]
pub fn text_area(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(
        egui::TextEdit::multiline(text)
            .hint_text(hint)
            .code_editor()
            .desired_rows(6)
            .desired_width(f32::INFINITY),
    )
}

#[cfg(target_os = "android")]
pub fn name_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    dialog_field(ui, text, hint, false, false)
}

#[cfg(target_os = "android")]
pub fn password_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    dialog_field(ui, text, hint, false, true)
}

#[cfg(target_os = "android")]
pub fn text_area(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    dialog_field(ui, text, hint, true, false)
}

#[cfg(target_os = "android")]
fn dialog_field(ui: &mut egui::Ui, text: &mut String, hint: &str, multi: bool, mask: bool) -> egui::Response {
    use crate::platform;

    // Remembers which field the open dialog belongs to.
    let pending = egui::Id::new("keyboard_field");
    let id = ui.make_persistent_id(hint);
    let first_line = text.lines().next().unwrap_or("");
    let shown = if text.is_empty() {
        hint.to_string()
    } else if mask {
        "\u{2022}".repeat(text.chars().count().min(24))
    } else if multi {
        format!("{first_line}  ...  ({} lines)", text.lines().count())
    } else {
        text.clone()
    };
    let mut response = ui.add(egui::Button::new(shown).min_size(egui::vec2(ui.available_width(), 0.0)));
    let title = if multi { format!("#{hint}") } else { hint.to_string() };
    if response.clicked() && platform::show_keyboard(&title, text).is_ok() {
        ui.data_mut(|d| d.insert_temp(pending, id));
    }
    if ui.data(|d| d.get_temp::<egui::Id>(pending)) == Some(id) {
        match platform::poll_keyboard() {
            Ok(None) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(150)),
            reply => {
                ui.data_mut(|d| d.remove::<egui::Id>(pending));
                if let Ok(Some(Some(typed))) = reply {
                    let typed: String = if multi {
                        typed.chars().take(20_000).collect()
                    } else if mask {
                        typed.chars().take(128).collect()
                    } else {
                        typed.trim().chars().take(40).collect()
                    };
                    if (multi || !typed.is_empty()) && typed != *text {
                        *text = typed;
                        response.mark_changed();
                    }
                }
            }
        }
    }
    response
}
