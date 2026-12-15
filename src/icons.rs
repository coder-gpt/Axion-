//! Small toolbar and menu icons, drawn as lines so they need no image files.

use eframe::egui::{self, Color32, Pos2, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Select,
    Move,
    Rotate,
    Scale,
    Draw,
    Carve,
    Inflate,
    Smooth,
    Grab,
    NewFile,
    Globe,
    Folder,
    Clock,
    Play,
    Pause,
    Rewind,
    Key,
}

/// Draws `icon` inside a square of side `size` centred on `center`.
pub fn paint(painter: &egui::Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let k = size / 20.0;
    let at = |x: f32, y: f32| center + Vec2::new(x, y) * k;
    let stroke = Stroke::new((1.6 * k).max(1.2), color);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(points.iter().map(|&(x, y)| at(x, y)).collect(), stroke));
    };
    let ring = |x: f32, y: f32, r: f32| {
        painter.circle_stroke(at(x, y), r * k, stroke);
    };
    let arrow = |dx: f32, dy: f32| {
        let (tx, ty) = (dx * 9.0, dy * 9.0);
        line(&[(0.0, 0.0), (tx, ty)]);
        line(&[(tx - 3.0 * (dx + dy), ty - 3.0 * (dy - dx)), (tx, ty), (tx - 3.0 * (dx - dy), ty - 3.0 * (dy + dx))]);
    };
    match icon {
        Icon::Select => line(&[(-5.0, -8.0), (-5.0, 7.0), (-1.0, 3.0), (2.0, 9.0), (5.0, 7.5), (2.0, 2.0), (7.0, 2.0), (-5.0, -8.0)]),
        Icon::Move => {
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                arrow(x, y);
            }
        }
        Icon::Rotate => {
            let arc: Vec<(f32, f32)> = (0..=20)
                .map(|i| {
                    let a = 0.6 + i as f32 / 20.0 * 5.0;
                    (8.0 * a.cos(), 8.0 * a.sin())
                })
                .collect();
            line(&arc);
            line(&[(8.5, -7.0), (6.2, -5.0), (2.8, -6.5)]);
        }
        Icon::Scale => {
            line(&[(-8.0, 0.0), (0.0, 0.0), (0.0, 8.0), (-8.0, 8.0), (-8.0, 0.0)]);
            line(&[(0.0, 0.0), (8.0, -8.0)]);
            line(&[(3.0, -8.0), (8.0, -8.0), (8.0, -3.0)]);
        }
        Icon::Draw => {
            line(&[(-9.0, 6.0), (-4.0, 4.0), (0.0, -3.0), (4.0, 4.0), (9.0, 6.0)]);
            line(&[(0.0, -9.0), (0.0, -6.0)]);
        }
        Icon::Carve => {
            line(&[(-9.0, -2.0), (-4.0, 0.0), (0.0, 7.0), (4.0, 0.0), (9.0, -2.0)]);
            line(&[(0.0, -9.0), (0.0, -1.0)]);
        }
        Icon::Inflate => {
            ring(0.0, 0.0, 4.0);
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                line(&[(x * 6.0, y * 6.0), (x * 9.0, y * 9.0)]);
            }
        }
        Icon::Smooth => {
            for y in [-3.0, 4.0] {
                let wave: Vec<(f32, f32)> = (0..=16)
                    .map(|i| {
                        let x = -9.0 + i as f32 * 18.0 / 16.0;
                        (x, y + 2.0 * (x * 0.7).sin())
                    })
                    .collect();
                line(&wave);
            }
        }
        Icon::Grab => {
            ring(-3.0, 3.0, 5.0);
            line(&[(0.0, 0.0), (8.0, -8.0)]);
            line(&[(3.0, -8.0), (8.0, -8.0), (8.0, -3.0)]);
        }
        Icon::NewFile => {
            line(&[(1.0, -8.0), (-6.0, -8.0), (-6.0, 8.0), (6.0, 8.0), (6.0, -1.0)]);
            line(&[(3.0, -5.0), (9.0, -5.0)]);
            line(&[(6.0, -8.0), (6.0, -2.0)]);
        }
        Icon::Globe => {
            ring(0.0, 0.0, 8.0);
            line(&[(-8.0, 0.0), (8.0, 0.0)]);
            line(&[(0.0, -8.0), (-4.0, 0.0), (0.0, 8.0), (4.0, 0.0), (0.0, -8.0)]);
        }
        Icon::Folder => line(&[(-8.0, -6.0), (-2.0, -6.0), (0.0, -3.0), (8.0, -3.0), (8.0, 7.0), (-8.0, 7.0), (-8.0, -6.0)]),
        Icon::Clock => {
            ring(0.0, 0.0, 8.0);
            line(&[(0.0, -5.0), (0.0, 0.0), (4.0, 2.0)]);
        }
        Icon::Play => {
            let points = [(-5.0, -8.0), (-5.0, 8.0), (8.0, 0.0)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [-6.0, 2.0] {
                painter.rect_filled(egui::Rect::from_min_max(at(x, -8.0), at(x + 4.0, 8.0)), 1.0, color);
            }
        }
        Icon::Rewind => {
            painter.rect_filled(egui::Rect::from_min_max(at(-8.0, -8.0), at(-5.0, 8.0)), 1.0, color);
            let points = [(8.0, -8.0), (8.0, 8.0), (-4.0, 0.0)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Key => {
            let points = [(0.0, -8.0), (8.0, 0.0), (0.0, 8.0), (-8.0, 0.0)].iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
    }
}

/// A square toolbar button.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
    let fill = if selected {
        ui.visuals().selection.bg_fill
    } else if response.hovered() {
        crate::theme::HOVER
    } else {
        crate::theme::RAISED
    };
    ui.painter().rect_filled(rect, 12.0, fill);
    paint(ui.painter(), icon, rect.center(), 22.0, Color32::from_gray(235));
    response
}

/// A menu row: icon then label.
pub fn menu_row(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 10.0, crate::theme::RAISED);
    }
    paint(ui.painter(), icon, Pos2::new(rect.left() + 13.0, rect.center().y), 17.0, Color32::from_gray(225));
    ui.painter().text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        Color32::from_gray(230),
    );
    response
}
