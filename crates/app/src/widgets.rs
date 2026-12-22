//! The pieces the pages are made of.

use chummer_core::engine::Stat;
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo,
    WidgetType,
};

use crate::theme::{fade, heading, mono, strong, Palette};

/// A rectangle with two corners cut off.
fn cut(r: Rect, by: f32) -> Vec<Pos2> {
    vec![
        r.left_top() + Vec2::new(by, 0.0),
        r.right_top(),
        r.right_bottom() - Vec2::new(0.0, by),
        r.right_bottom() - Vec2::new(by, 0.0),
        r.left_bottom(),
        r.left_top() + Vec2::new(0.0, by),
    ]
}

fn neon_frame(r: Rect, by: f32, fill: Color32, line: Color32, glow: f32) -> Vec<Shape> {
    let mut out = vec![Shape::convex_polygon(cut(r, by), fill, Stroke::NONE)];
    for (width, alpha) in [(7.0_f32, 0.05), (4.0_f32, 0.10), (1.2_f32, 0.9)] {
        let alpha = if width > 2.0_f32 { alpha * glow } else { alpha };
        out.push(Shape::closed_line(cut(r, by), Stroke::new(width, fade(line, alpha))));
    }
    out
}

/// A titled panel with a neon outline.
pub fn card<R>(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let slot = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            ui.label(RichText::new(title.to_uppercase()).font(heading(14.0)).color(p.primary));
            ui.add_space(2.0);
        }
        add(ui)
    });
    let r = inner.response.rect;
    ui.painter().set(slot, Shape::Vec(neon_frame(r, 12.0, fade(p.panel, 0.94), p.primary, 1.0)));
    ui.add_space(6.0);
    inner.inner
}

/// The breakdown of a number, for tooltips.
pub fn breakdown(ui: &mut Ui, p: &Palette, title: &str, parts: &[(String, i32)], total: i32) {
    ui.label(RichText::new(title).font(strong(17.0)).color(p.primary));
    egui::Grid::new("breakdown").num_columns(2).show(ui, |ui| {
        for (name, v) in parts {
            ui.label(name);
            ui.label(RichText::new(format!("{v:+}")).font(mono(15.0)).color(p.accent));
            ui.end_row();
        }
        ui.label(RichText::new("Total").font(strong(16.0)));
        ui.label(RichText::new(total.to_string()).font(mono(16.0)).color(p.warm));
        ui.end_row();
    });
}

/// A name with a number under it. Glows when it can be clicked.
pub fn tile(
    ui: &mut Ui,
    p: &Palette,
    size: Vec2,
    name: &str,
    value: &str,
    sub: &str,
    click: bool,
) -> Response {
    let sense = if click { Sense::click() } else { Sense::hover() };
    let (r, response) = ui.allocate_exact_size(size, sense);
    let label = format!("{name} {value}");
    let kind = if click { WidgetType::Button } else { WidgetType::Label };
    response.widget_info(|| WidgetInfo::labeled(kind, true, &label));
    if ui.is_rect_visible(r) {
        let hot = response.hovered() || response.has_focus();
        let line = if hot { p.accent } else { fade(p.accent, 0.45) };
        let glow = if hot { 2.5 } else { 0.0 };
        let paint = ui.painter();
        paint.extend(neon_frame(r.shrink(1.0), 7.0, p.raised, line, glow));
        let center = r.center();
        let small = |y: f32, text: &str, color| {
            // Shrink long names until they fit.
            let mut size = 13.5;
            loop {
                let g = paint.layout_no_wrap(text.to_string(), strong(size), color);
                if g.size().x <= r.width() - 8.0 || size < 9.0 {
                    paint.galley(Pos2::new(center.x - g.size().x / 2.0, y - g.size().y / 2.0), g, color);
                    break;
                }
                size -= 0.5;
            }
        };
        small(r.top() + 13.0, name, p.dim);
        let y = if sub.is_empty() { center.y + 8.0 } else { center.y + 2.0 };
        paint.text(Pos2::new(center.x, y), Align2::CENTER_CENTER, value, mono(25.0), p.accent);
        if !sub.is_empty() {
            small(r.bottom() - 11.0, sub, p.warm);
        }
    }
    if click {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A [`tile`] for a stat, with its breakdown on hover.
pub fn stat_tile(ui: &mut Ui, p: &Palette, size: Vec2, name: &str, stat: &Stat, click: bool) -> Response {
    tile(ui, p, size, name, &stat.value.to_string(), "", click)
        .on_hover_ui(|ui| breakdown(ui, p, name, &stat.parts, stat.value))
}

/// Lays out tiles in rows that fill the width. Returns the size of one.
pub fn tile_size(ui: &Ui, min_width: f32, height: f32) -> Vec2 {
    let gap = ui.spacing().item_spacing.x;
    let columns = ((ui.available_width() + gap) / (min_width + gap)).floor().max(1.0);
    Vec2::new((ui.available_width() + gap) / columns - gap - 0.01, height)
}

/// The boxes of a condition monitor. Returns the new number of filled boxes
/// when one is clicked: clicking the last filled box clears it. Every full
/// row costs dice, unless `row` is 0. Of a name such as "Matrix of Eagle"
/// only the first part is shown.
pub fn monitor(
    ui: &mut Ui,
    p: &Palette,
    name: &str,
    filled: i32,
    (boxes, overflow): (i32, i32),
    row: i32,
) -> Option<i32> {
    let mut out = None;
    let (penalties, row) = (row > 0, if row > 0 { row } else { 10 });
    let shown = name.split(" of ").next().unwrap_or(name);
    let size = Vec2::new(32.0, 24.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(shown).font(strong(16.0)));
            let color = if filled > 0 { p.danger } else { p.dim };
            ui.label(RichText::new(format!("{filled} / {boxes}")).font(mono(15.0)).color(color));
        });
        let all = boxes + overflow;
        for start in (0..all).step_by(row as usize) {
            ui.horizontal(|ui| {
                for i in start..(start + row).min(all) {
                    let (r, response) = ui.allocate_exact_size(size, Sense::click());
                    let on = i < filled;
                    let label = format!("{name} box {}", i + 1);
                    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, &label));
                    let over = i >= boxes;
                    let line = match (response.hovered() || response.has_focus(), over) {
                        (true, _) => p.accent,
                        (false, true) => fade(p.warm, 0.6),
                        (false, false) => fade(p.danger, 0.7),
                    };
                    let fill = if on { p.danger } else { p.bg };
                    ui.painter().extend(neon_frame(
                        r.shrink(1.0),
                        5.0,
                        fill,
                        line,
                        if on { 2.0 } else { 0.0 },
                    ));
                    // The last box of a row is where the penalty grows.
                    if penalties && !over && (i + 1) % row == 0 {
                        let text = format!("-{}", (i + 1) / row);
                        let color = if on { p.bg } else { p.dim };
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, text, mono(13.0), color);
                    }
                    if response.clicked() {
                        out = Some(if filled == i + 1 { i } else { i + 1 });
                    }
                }
            });
        }
    });
    out
}

/// A die face.
pub fn die(ui: &mut Ui, p: &Palette, value: u8) {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("die {value}")));
    let color = match value {
        5 | 6 => p.accent,
        1 => p.danger,
        _ => p.dim,
    };
    let glow = if value >= 5 { 2.0 } else { 0.0 };
    ui.painter().extend(neon_frame(r.shrink(1.5), 5.0, p.raised, color, glow));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, value.to_string(), mono(17.0), color);
}

/// Dimmed text for places with nothing to show.
pub fn nothing(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).color(p.dim));
}

/// Sunset over a neon grid. `time` moves the grid.
pub fn horizon(ui: &Ui, p: &Palette, r: Rect, time: f32) {
    let paint = ui.painter().with_clip_rect(r);
    let y = r.top() + r.height() * 0.62;
    let mut sky = egui::Mesh::default();
    for (i, (yy, color)) in [(r.top(), p.sky[0]), (y, p.sky[1])].into_iter().enumerate() {
        sky.colored_vertex(Pos2::new(r.left(), yy), color);
        sky.colored_vertex(Pos2::new(r.right(), yy), color);
        if i == 0 {
            sky.add_triangle(0, 1, 2);
            sky.add_triangle(1, 2, 3);
        }
    }
    paint.add(sky);

    let sun = Pos2::new(r.right() - r.width() * 0.2, y - r.height() * 0.12);
    let radius = r.height() * 0.42;
    let mut at = -radius;
    // Horizontal slices, with gaps that widen toward the horizon.
    while at < radius && sun.y + at < y {
        let t = (at + radius) / (2.0 * radius);
        let half = (radius * radius - at * at).max(0.0).sqrt();
        let gap = ((t - 0.35) * 9.0).max(0.0);
        if at.rem_euclid(11.0) >= gap {
            let color = p.warm.lerp_to_gamma(p.primary, t);
            paint.hline(sun.x - half..=sun.x + half, sun.y + at, Stroke::new(1.3_f32, fade(color, 0.85)));
        }
        at += 1.0;
    }

    paint.rect_filled(Rect::from_min_max(Pos2::new(r.left(), y), r.max), 0.0, p.bg);
    let depth = r.bottom() - y;
    for i in 0..10 {
        let t = (i as f32 + time.fract()) / 10.0;
        let yy = y + depth * t * t;
        paint.hline(r.x_range(), yy, Stroke::new(1.0_f32, fade(p.primary, 0.15 + 0.6 * t)));
    }
    for i in -24..=24 {
        let x = r.center().x + i as f32 * 26.0;
        let far = r.center().x + i as f32 * 150.0;
        paint.line_segment(
            [Pos2::new(x, y), Pos2::new(far, r.bottom())],
            Stroke::new(1.0_f32, fade(p.primary, 0.35)),
        );
    }
    paint.hline(r.x_range(), y, Stroke::new(2.0_f32, p.primary));
}

/// Text with a colored ghost on each side.
pub fn neon_title(ui: &Ui, p: &Palette, at: Pos2, text: &str, size: f32) {
    let paint = ui.painter();
    for (dx, color) in [(-2.0, p.accent), (2.0, p.primary)] {
        paint.text(at + Vec2::new(dx, 0.0), Align2::LEFT_CENTER, text, heading(size), fade(color, 0.75));
    }
    paint.text(at, Align2::LEFT_CENTER, text, heading(size), p.text);
}

/// Faint lines across the whole window, like an old monitor.
pub fn scanlines(ctx: &egui::Context) {
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("scanlines"));
    let paint = ctx.layer_painter(layer);
    let r = ctx.screen_rect();
    let mut y = r.top();
    while y < r.bottom() {
        paint.hline(r.x_range(), y, Stroke::new(1.0_f32, Color32::from_black_alpha(34)));
        y += 3.0;
    }
}
