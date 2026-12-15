//! The animation timeline: play controls, a strip to scrub along, and keyframe markers.

use crate::icons::{icon_button, paint, Icon};
use crate::scene::Project;
use eframe::egui::{self, Color32, Pos2, Sense, Stroke, Vec2};

const STEP: f32 = 0.05;

#[derive(Default)]
pub struct Clock {
    pub time: f32,
    pub playing: bool,
}

impl Clock {
    /// Moves time on while playing. Returns true if the picture needs redrawing.
    pub fn advance(&mut self, dt: f32, project: &Project) -> bool {
        if !self.playing {
            return false;
        }
        self.time += dt;
        if self.time >= project.length {
            if project.looping {
                self.time %= project.length.max(STEP);
            } else {
                self.time = project.length;
                self.playing = false;
            }
        }
        true
    }
}

/// What the user asked for that the caller has to carry out, since it changes objects.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    KeySelected,
    KeyAll,
    DeleteKey,
}

pub fn timeline(ui: &mut egui::Ui, clock: &mut Clock, project: &mut Project, selected: Option<usize>) -> Option<Request> {
    let mut request = None;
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
        ui.monospace(format!("{:.2} / {:.2} s", clock.time, project.length));
    });
    ui.horizontal_wrapped(|ui| {
        let some = selected.is_some();
        if ui.add_enabled(some, egui::Button::new("Key")).on_hover_text("Keyframe the selected object here").clicked() {
            request = Some(Request::KeySelected);
        }
        if ui.button("Key all").clicked() {
            request = Some(Request::KeyAll);
        }
        if ui.add_enabled(some, egui::Button::new("Delete key")).clicked() {
            request = Some(Request::DeleteKey);
        }
    });
    strip(ui, clock, project, selected);
    ui.horizontal_wrapped(|ui| {
        ui.label("Length");
        let drag = egui::DragValue::new(&mut project.length).range(0.5..=120.0).speed(0.05).suffix(" s");
        if ui.add(drag).changed() {
            clock.time = clock.time.min(project.length);
        }
        ui.checkbox(&mut project.looping, "Loop");
    });
    request
}

/// The scrub bar. Tap or drag to set the time; diamonds mark keyframes.
fn strip(ui: &mut egui::Ui, clock: &mut Clock, project: &Project, selected: Option<usize>) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click_and_drag());
    let inner = rect.shrink2(Vec2::new(12.0, 0.0));
    let x_of = |t: f32| inner.left() + inner.width() * (t / project.length).clamp(0.0, 1.0);
    if response.is_pointer_button_down_on() {
        if let Some(at) = response.interact_pointer_pos() {
            let t = (at.x - inner.left()) / inner.width() * project.length;
            clock.time = ((t / STEP).round() * STEP).clamp(0.0, project.length);
            clock.playing = false;
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 10.0, Color32::from_black_alpha(90));
    // A tick every half second, longer on whole seconds.
    let mut n = 0;
    while n as f32 * 0.5 <= project.length {
        let x = x_of(n as f32 * 0.5);
        let long = n % 2 == 0;
        let top = rect.bottom() - if long { 12.0 } else { 7.0 };
        painter.line_segment([Pos2::new(x, top), Pos2::new(x, rect.bottom() - 3.0)], Stroke::new(1.0_f32, Color32::from_gray(110)));
        if long && n % 4 == 0 {
            painter.text(Pos2::new(x + 3.0, rect.top() + 3.0), egui::Align2::LEFT_TOP, format!("{}s", n / 2), egui::FontId::proportional(10.0), Color32::from_gray(140));
        }
        n += 1;
    }
    let row = rect.center().y + 2.0;
    for (i, o) in project.objects.iter().enumerate() {
        let chosen = selected == Some(i);
        for key in &o.keys {
            let color = if chosen { crate::app::ORANGE } else { Color32::from_gray(120) };
            let size = if chosen { 11.0 } else { 7.0 };
            paint(&painter, Icon::Key, Pos2::new(x_of(key.t), row), size, color);
        }
    }
    let x = x_of(clock.time);
    let accent = Color32::from_rgb(255, 60, 120);
    painter.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0_f32, accent));
    painter.circle_filled(Pos2::new(x, rect.top() + 4.0), 5.0, accent);
}
