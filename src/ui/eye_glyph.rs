//! The eye glyph of the interface's show/hide controls.
//!
//! One drawing serves every eye a panel shows: the mesh eye heading the `Tessellation` frame of
//! the `sections` pane, and the two eyes of every row of the `Beams` sheet - the line and the
//! profile of a member. Plain painter primitives and fractions of the box, like the tab glyphs,
//! so the eye stays crisp at any DPI and at any menu font size; the *lit* and *dimmed* colours
//! are the control's business, not the glyph's.

use bevy_egui::egui;

/// Thickness of the eye's strokes, in egui points.
const STROKE_WIDTH: f32 = 1.3;

/// Paints an open eye inside `glyph`, in `color`: two curved lids meeting at the corners of the
/// box, with the pupil ringed on their crossing and a dot at its centre.
pub(crate) fn paint_eye(painter: &egui::Painter, glyph: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| glyph.lerp_inside(egui::vec2(x, y));
    let stroke = egui::Stroke::new(STROKE_WIDTH, color);
    // Each lid is a sampled arc through the middle of the box: the upper one bows up to 0.16,
    // the lower one down to 0.84, and both end on the corners at 0.04 and 0.96.
    let steps = 10;
    let mut previous_upper = point(0.04, 0.50);
    let mut previous_lower = previous_upper;
    for step in 1..=steps {
        let across = step as f32 / steps as f32;
        let x = 0.04 + 0.92 * across;
        let bow = (std::f32::consts::PI * across).sin() * 0.34;
        let upper = point(x, 0.50 - bow);
        let lower = point(x, 0.50 + bow);
        painter.line_segment([previous_upper, upper], stroke);
        painter.line_segment([previous_lower, lower], stroke);
        previous_upper = upper;
        previous_lower = lower;
    }
    // The pupil: a ring on the crossing with a dot at its centre.
    painter.circle_stroke(glyph.center(), glyph.width() * 0.17, stroke);
    painter.circle_filled(glyph.center(), glyph.width() * 0.07, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_glyph_stays_inside_its_box() {
        let ctx = egui::Context::default();
        let box_ = egui::Rect::from_min_size(egui::pos2(4.0, 6.0), egui::Vec2::splat(20.0));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_eye(ui.painter(), box_, egui::Color32::WHITE);
        });
        output.textures_delta.clear();
        let mut points = Vec::new();
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Circle(circle) => {
                    let radius = egui::vec2(circle.radius, circle.radius);
                    points.push(circle.center - radius);
                    points.push(circle.center + radius);
                }
                egui::Shape::LineSegment { points: ends, .. } => points.extend_from_slice(ends),
                _ => {}
            }
        }
        assert!(!points.is_empty(), "the eye glyph painted nothing");
        let painted = egui::Rect::from_points(&points);
        assert!(
            box_.contains_rect(painted),
            "the eye glyph paints outside its box: {painted:?} vs {box_:?}"
        );
        // The eye fills the box it is given, which is what makes the icon readable at 22 pt - and
        // in the 14 pt cell of the `Beams` sheet.
        assert!(
            painted.width() > box_.width() * 0.6 && painted.height() > box_.height() * 0.6,
            "the eye glyph only paints {painted:?}"
        );
    }
}
