//! The snapping marks that are drawn in more than one place.
//!
//! The **tangent** mark - a circle with a line touching it at 45 degrees - is the status bar's
//! `Tangent` icon *and* the mark the section editor paints on the point its line tool captured:
//! one drawing at two sizes, so both call [`paint_tangent_glyph`] instead of each keeping a copy.

use bevy_egui::egui;

/// Cosine and sine of 45 degrees, as a fraction of the radius: how far the tangent point sits
/// from the circle's centre along each screen axis.
const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Paints the tangent snapping mark: a circle of `radius` around `center`, and the line that
/// **touches** it at 45 degrees.
///
/// The line touches the circle at its upper-right 45-degree point - `center + radius * (cos -45°,
/// sin -45°)` in screen coordinates, where `y` grows down - and runs along the down-right diagonal,
/// reaching `radius` either side of that point. The radius through the touch point is
/// perpendicular to the line, which is what makes the line tangent: its nearest point to the
/// centre is `radius` away, never closer.
pub(crate) fn paint_tangent_glyph(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    stroke: egui::Stroke,
) {
    painter.circle_stroke(center, radius, stroke);
    // The touch point sits on the circle's upper-right diagonal.
    let touch = center + egui::vec2(DIAGONAL, -DIAGONAL) * radius;
    // The line runs perpendicular to that radius, along the down-right diagonal.
    let along = egui::vec2(DIAGONAL, DIAGONAL) * radius;
    painter.line_segment([touch - along, touch + along], stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tangent_glyph_is_a_circle_with_a_line_touching_it_at_45_degrees() {
        let ctx = egui::Context::default();
        let center = egui::pos2(50.0, 60.0);
        let radius = 10.0_f32;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            paint_tangent_glyph(
                ui.painter(),
                center,
                radius,
                egui::Stroke::new(1.5, egui::Color32::WHITE),
            );
        });
        // The delta belongs to a renderer this test does not have; dropping it
        // without clearing it trips epaint's debug assertion.
        output.textures_delta.clear();

        let mut circle = None;
        let mut line = None;
        for clipped in &output.shapes {
            match &clipped.shape {
                egui::Shape::Circle(shape) => circle = Some((shape.center, shape.radius)),
                egui::Shape::LineSegment { points, .. } => line = Some(*points),
                _ => {}
            }
        }

        // A circle, where it was asked for and of the radius it was asked for.
        let (at, drawn) = circle.expect("the glyph paints its circle");
        assert_eq!(at, center);
        assert!((drawn - radius).abs() < 1e-6, "{drawn}");

        // A line at 45 degrees on the screen: its direction is the down-right diagonal.
        let [start, end] = line.expect("the glyph paints its tangent line");
        let along = end - start;
        let unit = along / along.length();
        assert!(
            (unit.x - DIAGONAL).abs() < 1e-5 && (unit.y - DIAGONAL).abs() < 1e-5,
            "the tangent line is not at 45 degrees: {unit:?}"
        );

        // ... and it is **tangent**: it touches the circle at the upper-right diagonal point, so
        // that point is on the line and the radius there is perpendicular to it.
        let touch = center + egui::vec2(DIAGONAL, -DIAGONAL) * radius;
        let foot = start + unit * (touch - start).dot(unit);
        assert!(
            (foot - touch).length() < 1e-4,
            "the line does not touch the circle at 45 degrees: {foot:?} vs {touch:?}"
        );
        // The nearest point of the line to the centre is exactly one radius away: it touches,
        // never crosses.
        let to_center = center - start;
        let distance = (to_center - unit * to_center.dot(unit)).length();
        assert!(
            (distance - radius).abs() < 1e-3,
            "the line is not tangent to the circle: {distance}"
        );
    }
}
