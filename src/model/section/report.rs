//! What the custom-section editor reads from the contour being drawn.
//!
//! The draft is a set of *closed loops* the user is building: as soon as one loop closes, the
//! section has properties, and a second contour (a hole, an island) changes them while the
//! first one stays. A chain that is still open is **not** part of the section yet, so the report
//! measures the closed loops only and says `open` so the `Section Properties` frame can warn
//! that someone is editing an unclosed contour.
//!
//! The numbers are **SI** (`m`, `m²`, `m³`, `m⁴`), exactly like the model. Which read-out family
//! they are printed in - millimetres or centimetres - depends on how large the section is
//! ([`SectionUnits`]), so a 10 mm bar and a 300 mm beam both read as ordinary numbers.

use bevy::math::DVec2;

use super::contour::{Contours, Loop, TOLERANCE};
use super::draft::SectionDraft;
use super::mesh::MESH_CHORD;
use super::region::Regions;

/// The extent, in metres, at which a section switches from millimetre to centimetre read-outs.
///
/// Below it a section is drawn in millimetres (a 20 mm bar answers `mm²` and `mm⁴`), above it
/// in centimetres (a 300 mm beam answers `cm²` and `cm⁴`): either way the number stays readable.
const CENTIMETRE_THRESHOLD: f64 = 0.05;

/// Distance from the origin, in metres, below which the centroid of a section counts as centred
/// (`section center cog`).
///
/// A nanometre - the distance within which the draft merges two points - so centring a section
/// that only floats a rounding error off the origin is the no-op the console says it is.
pub(crate) const CENTRED_TOLERANCE: f64 = 1e-9;

/// Which read-out family the properties of a section are printed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionUnits {
    /// Millimetres (`mm`, `mm2`, `mm3`, `mm4`): a small section.
    Millimetres,
    /// Centimetres (`cm`, `cm2`, `cm3`, `cm4`): a section large enough to read in cm.
    Centimetres,
}

impl SectionUnits {
    /// The family a section whose largest extent is `extent` metres reads best in.
    pub(crate) fn of(extent: f64) -> Self {
        if extent < CENTIMETRE_THRESHOLD {
            Self::Millimetres
        } else {
            Self::Centimetres
        }
    }

    /// How many metres one unit is.
    fn metres(self) -> f64 {
        match self {
            Self::Millimetres => 1e-3,
            Self::Centimetres => 1e-2,
        }
    }

    /// A length `metres` in the unit.
    fn length(self, metres: f64) -> f64 {
        metres / self.metres()
    }

    /// An area in square units.
    fn area(self, square_metres: f64) -> f64 {
        square_metres / self.metres().powi(2)
    }

    /// A section modulus in cubic units.
    fn cubic(self, cubic_metres: f64) -> f64 {
        cubic_metres / self.metres().powi(3)
    }

    /// A second moment in fourth-power units.
    fn fourth(self, fourth_metres: f64) -> f64 {
        fourth_metres / self.metres().powi(4)
    }

    /// The suffix of a length read-out, e.g. `mm`.
    pub(crate) fn length_unit(self) -> &'static str {
        match self {
            Self::Millimetres => "mm",
            Self::Centimetres => "cm",
        }
    }

    /// The suffix of an area read-out, e.g. `mm2`.
    pub(crate) fn area_unit(self) -> &'static str {
        match self {
            Self::Millimetres => "mm2",
            Self::Centimetres => "cm2",
        }
    }

    /// The suffix of a section-modulus read-out, e.g. `mm3`.
    pub(crate) fn cubic_unit(self) -> &'static str {
        match self {
            Self::Millimetres => "mm3",
            Self::Centimetres => "cm3",
        }
    }

    /// The suffix of a second-moment read-out, e.g. `mm4`.
    pub(crate) fn fourth_unit(self) -> &'static str {
        match self {
            Self::Millimetres => "mm4",
            Self::Centimetres => "cm4",
        }
    }
}

/// What the closed loops of a draft measure, with the principal axes resolved.
///
/// `u` and `v` are the **principal** axes of the section: `u` is the axis about which the second
/// moment is the larger one (`Iu >= Iv`), and `angle` is its direction in the section plane,
/// measured from the horizontal `Y` axis towards the vertical `Z` axis (`+Y` to `+Z` is positive).
/// The matrix `[[Iy, Iyz], [Iyz, Iz]]` is about the centroidal `Y`/`Z` axes and is kept beside the
/// principal values, because that is the tensor the principal axes are the eigenvectors of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SectionMeasurements {
    /// Length of every closed loop, holes included, in metres.
    perimeter: f64,
    /// The enclosed area, holes subtracted, in square metres.
    area: f64,
    /// The centroid of the material, in the section plane (metres).
    centroid: DVec2,
    /// Second moment about the horizontal (`Y`) axis through the centroid, in `m⁴`.
    iy: f64,
    /// Second moment about the vertical (`Z`) axis through the centroid, in `m⁴`.
    iz: f64,
    /// Product of inertia about the centroidal axes, in `m⁴`.
    iyz: f64,
    /// The larger principal second moment (about the `u` axis), in `m⁴`.
    iu: f64,
    /// The smaller principal second moment (about the `v` axis), in `m⁴`.
    iv: f64,
    /// Direction of the `u` axis, in radians from `+Y` towards `+Z`.
    angle: f64,
    /// Radius of gyration about the `u` axis, in metres.
    rgu: f64,
    /// Radius of gyration about the `v` axis, in metres.
    rgv: f64,
    /// Elastic section modulus about the `u` axis, in cubic metres.
    wel_u: f64,
    /// Elastic section modulus about the `v` axis, in cubic metres.
    wel_v: f64,
    /// The largest bounding-box extent of the closed loops, in metres.
    extent: f64,
}

impl SectionMeasurements {
    /// Measures the closed `loops`, answering `None` when they do not describe a section.
    fn of(loops: &[Loop]) -> Option<Self> {
        let contours = Contours::of(loops.to_vec());
        let moments = contours.measure(TOLERANCE).ok()?;
        let area = moments.area;
        if !area.is_finite() || area <= 0.0 {
            return None;
        }
        let centroid = DVec2::new(moments.sx / area, moments.sy / area);
        // The parallel-axis theorem, about the centroid - the same formulas `SectionProperties`
        // uses, so the frame and the section sheet can never disagree.
        let iz = (moments.iz - area * centroid.x * centroid.x).max(0.0);
        let iy = (moments.iy - area * centroid.y * centroid.y).max(0.0);
        let iyz = moments.iyz - area * centroid.x * centroid.y;
        let mean = (iy + iz) * 0.5;
        let radius = (((iy - iz) * 0.5).powi(2) + iyz * iyz).sqrt();
        let iu = mean + radius;
        let iv = mean - radius;
        // The stationary point that maximises `Iu`: `Y` is the `u` axis of a section symmetric
        // about `Y` (`Iyz = 0`), and a rotation of the section turns `angle` with it.
        let angle = (-2.0 * iyz).atan2(iy - iz) * 0.5;
        let perimeter = loops.iter().map(Loop::perimeter).sum();
        let (sin, cos) = angle.sin_cos();
        let (along_u, along_v) = (DVec2::new(cos, sin), DVec2::new(-sin, cos));
        let mut u_max = 0.0_f64;
        let mut v_max = 0.0_f64;
        let mut min = DVec2::splat(f64::INFINITY);
        let mut max = DVec2::splat(f64::NEG_INFINITY);
        for point in loops.iter().flat_map(|ring| ring.polyline(MESH_CHORD)) {
            min = min.min(point);
            max = max.max(point);
            let offset = point - centroid;
            u_max = u_max.max(offset.dot(along_u).abs());
            v_max = v_max.max(offset.dot(along_v).abs());
        }
        let extent = (max - min).max_element();
        Some(Self {
            perimeter,
            area,
            centroid,
            iy,
            iz,
            iyz,
            iu,
            iv,
            angle,
            rgu: (iu / area).max(0.0).sqrt(),
            rgv: (iv / area).max(0.0).sqrt(),
            wel_u: if v_max > 0.0 { iu / v_max } else { 0.0 },
            wel_v: if u_max > 0.0 { iv / u_max } else { 0.0 },
            extent,
        })
    }
}

impl SectionMeasurements {
    /// The read-out family this section is printed in: millimetres or centimetres, by its size.
    pub(crate) fn units(&self) -> SectionUnits {
        SectionUnits::of(self.extent)
    }

    /// The centroid, in the section plane (SI metres).
    pub(crate) fn centroid(&self) -> DVec2 {
        self.centroid
    }

    /// The centroid, in millimetres (`Y`, `Z`).
    pub(crate) fn centroid_mm(&self) -> DVec2 {
        self.centroid * 1e3
    }

    /// The direction of the `u` axis, in degrees from `+Y` towards `+Z`.
    pub(crate) fn angle_degrees(&self) -> f64 {
        self.angle.to_degrees()
    }

    /// The direction of the `u` axis, in radians from `+Y` towards `+Z`.
    pub(crate) fn angle_radians(&self) -> f64 {
        self.angle
    }

    /// The perimeter, in `units`.
    pub(crate) fn perimeter(&self, units: SectionUnits) -> f64 {
        units.length(self.perimeter)
    }

    /// The area, in `units`.
    pub(crate) fn area(&self, units: SectionUnits) -> f64 {
        units.area(self.area)
    }

    /// The second moment about the horizontal centroidal axis, in `units`.
    pub(crate) fn iy(&self, units: SectionUnits) -> f64 {
        units.fourth(self.iy)
    }

    /// The second moment about the vertical centroidal axis, in `units`.
    pub(crate) fn iz(&self, units: SectionUnits) -> f64 {
        units.fourth(self.iz)
    }

    /// The product of inertia about the centroidal axes, in `units`.
    pub(crate) fn iyz(&self, units: SectionUnits) -> f64 {
        units.fourth(self.iyz)
    }

    /// The larger principal second moment, in `units`.
    pub(crate) fn iu(&self, units: SectionUnits) -> f64 {
        units.fourth(self.iu)
    }

    /// The smaller principal second moment, in `units`.
    pub(crate) fn iv(&self, units: SectionUnits) -> f64 {
        units.fourth(self.iv)
    }

    /// The radius of gyration about the `u` axis, in `units`.
    pub(crate) fn rgu(&self, units: SectionUnits) -> f64 {
        units.length(self.rgu)
    }

    /// The radius of gyration about the `v` axis, in `units`.
    pub(crate) fn rgv(&self, units: SectionUnits) -> f64 {
        units.length(self.rgv)
    }

    /// The elastic section modulus about the `u` axis, in `units`.
    pub(crate) fn wel_u(&self, units: SectionUnits) -> f64 {
        units.cubic(self.wel_u)
    }

    /// The elastic section modulus about the `v` axis, in `units`.
    pub(crate) fn wel_v(&self, units: SectionUnits) -> f64 {
        units.cubic(self.wel_v)
    }
}

/// What the draft of the custom-section editor measures right now.
///
/// `measurements` is `None` while no closed loop encloses an area (or while the closed loops
/// cross each other). `open` is true while a point of the draft is not met by exactly two lines -
/// the draft holds an unclosed contour the numbers do not take into account.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SectionReport {
    /// The properties of the closed loops, if there is one to measure.
    pub(crate) measurements: Option<SectionMeasurements>,
    /// Whether an unclosed contour is part of the draft.
    pub(crate) open: bool,
}

impl SectionReport {
    /// Reads `draft`: its closed loops, and whether anything drawn is still open.
    pub(crate) fn of(draft: &SectionDraft) -> Self {
        let closed = draft.closed_loops();
        let measurements = if closed.loops.is_empty() {
            None
        } else {
            Regions::of(closed.loops).ok().and_then(|regions| {
                let loops: Vec<Loop> = regions
                    .regions
                    .iter()
                    .flat_map(|region| {
                        std::iter::once(region.outer.clone()).chain(region.holes.iter().cloned())
                    })
                    .collect();
                SectionMeasurements::of(&loops)
            })
        };
        Self {
            measurements,
            open: closed.open,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the closed rectangle from `low` to `high` (metres) into `draft`.
    fn rectangle(draft: &mut SectionDraft, low: DVec2, high: DVec2) {
        let corners = [
            DVec2::new(low.x, low.y),
            DVec2::new(high.x, low.y),
            DVec2::new(high.x, high.y),
            DVec2::new(low.x, high.y),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
    }

    /// The measurements of the closed loops of `draft`.
    fn measured(draft: &SectionDraft) -> SectionMeasurements {
        SectionReport::of(draft)
            .measurements
            .expect("the closed loops describe a section")
    }

    /// A 100 mm x 50 mm rectangle centred on the origin.
    fn plate() -> SectionDraft {
        let mut draft = SectionDraft::new("Plate".to_owned());
        rectangle(
            &mut draft,
            DVec2::new(-0.025, -0.05),
            DVec2::new(0.025, 0.05),
        );
        draft
    }

    #[test]
    fn a_rectangle_measures_its_area_perimeter_and_centroid() {
        let measurements = measured(&plate());
        assert!((measurements.perimeter - 0.3).abs() < 1e-12);
        assert!((measurements.area - 0.005).abs() < 1e-12);
        assert!(measurements.centroid.length() < 1e-12);
        // A 50 mm wide, 100 mm tall plate: about the horizontal axis `b h³ / 12`, about the
        // vertical one `h b³ / 12`.
        assert!((measurements.iy - 0.05 * 0.1_f64.powi(3) / 12.0).abs() < 1e-15);
        assert!((measurements.iz - 0.1 * 0.05_f64.powi(3) / 12.0).abs() < 1e-15);
        assert!(measurements.iyz.abs() < 1e-15);
        // Horizontal is the strong axis, so it is `u` and `Iu >= Iv`.
        assert!(measurements.iu >= measurements.iv);
        assert!((measurements.iu - measurements.iy).abs() < 1e-15);
        assert!((measurements.iv - measurements.iz).abs() < 1e-15);
        assert!(
            measurements.angle.abs() < 1e-12,
            "an axis-aligned plate has alpha 0"
        );
        // Radius of gyration and elastic modulus: the fibres stand 50 mm and 25 mm off the axes.
        assert!((measurements.rgu - (measurements.iu / 0.005).sqrt()).abs() < 1e-12);
        assert!((measurements.rgv - (measurements.iv / 0.005).sqrt()).abs() < 1e-12);
        assert!((measurements.wel_u - measurements.iu / 0.05).abs() < 1e-12);
        assert!((measurements.wel_v - measurements.iv / 0.025).abs() < 1e-12);
    }

    #[test]
    fn the_centroid_moves_with_the_section_and_the_moments_do_not() {
        let mut draft = SectionDraft::new("Off".to_owned());
        rectangle(&mut draft, DVec2::new(0.01, 0.02), DVec2::new(0.03, 0.06));
        let measurements = measured(&draft);
        assert!((measurements.area - 0.0008).abs() < 1e-12);
        let centroid = measurements.centroid_mm();
        assert!((centroid.x - 20.0).abs() < 1e-9, "{centroid:?}");
        assert!((centroid.y - 40.0).abs() < 1e-9, "{centroid:?}");
        // A 20 x 40 mm rectangle: I about its horizontal axis is 20 * 40³ / 12 in mm4.
        let units = measurements.units();
        assert!((measurements.iy(units) - 20.0 * 40.0_f64.powi(3) / 12.0).abs() < 1e-3);
        assert!((measurements.iz(units) - 40.0 * 20.0_f64.powi(3) / 12.0).abs() < 1e-3);
    }

    #[test]
    fn a_hole_is_cut_out_of_the_area_and_adds_its_perimeter() {
        let mut draft = plate();
        // A 20 mm square hole inside the plate.
        rectangle(&mut draft, DVec2::new(-0.01, -0.01), DVec2::new(0.01, 0.01));
        let measurements = measured(&draft);
        assert!((measurements.area - (0.005 - 0.0004)).abs() < 1e-12);
        assert!((measurements.perimeter - (0.3 + 0.08)).abs() < 1e-12);
        assert!(measurements.centroid.length() < 1e-12);
    }

    #[test]
    fn a_rotated_plate_reports_the_rotation_as_the_principal_axis() {
        // The 100 x 50 mm plate turned by 30 degrees about its centre: the principal `u` axis
        // turns with it, and the principal moments stay those of the plate.
        let angle = 30.0_f64.to_radians();
        let (sin, cos) = angle.sin_cos();
        let corners = [
            (-0.025_f64, -0.05_f64),
            (0.025, -0.05),
            (0.025, 0.05),
            (-0.025, 0.05),
        ]
        .map(|(y, z)| DVec2::new(y * cos - z * sin, y * sin + z * cos));
        let mut draft = SectionDraft::new("Turned".to_owned());
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let measurements = measured(&draft);
        assert!(
            (measurements.angle_degrees() - 30.0).abs() < 1e-9,
            "{}",
            measurements.angle_degrees()
        );
        assert!(measurements.iu >= measurements.iv);
        assert!((measurements.iu - 0.05 * 0.1_f64.powi(3) / 12.0).abs() < 1e-15);
        assert!((measurements.iv - 0.1 * 0.05_f64.powi(3) / 12.0).abs() < 1e-15);
        assert!(
            measurements.iyz.abs() > 1e-9,
            "the rotated plate has a product of inertia"
        );
        // The matrix is still the one of the rotated axes: its mean is the mean of the principal
        // moments and its spread equals theirs.
        assert!(
            ((measurements.iy + measurements.iz) * 0.5 - (measurements.iu + measurements.iv) * 0.5)
                .abs()
                < 1e-15
        );
        let spread = 2.0
            * measurements
                .iyz
                .hypot((measurements.iy - measurements.iz) * 0.5);
        assert!((measurements.iu - measurements.iv - spread).abs() < 1e-15);
    }

    #[test]
    fn the_units_follow_the_size_of_the_section() {
        assert_eq!(SectionUnits::of(0.02), SectionUnits::Millimetres);
        assert_eq!(SectionUnits::of(0.049), SectionUnits::Millimetres);
        assert_eq!(SectionUnits::of(0.05), SectionUnits::Centimetres);
        assert_eq!(SectionUnits::of(0.3), SectionUnits::Centimetres);
        assert_eq!(SectionUnits::Millimetres.length_unit(), "mm");
        assert_eq!(SectionUnits::Millimetres.area_unit(), "mm2");
        assert_eq!(SectionUnits::Millimetres.cubic_unit(), "mm3");
        assert_eq!(SectionUnits::Millimetres.fourth_unit(), "mm4");
        assert_eq!(SectionUnits::Centimetres.length_unit(), "cm");
        assert_eq!(SectionUnits::Centimetres.area_unit(), "cm2");
        assert_eq!(SectionUnits::Centimetres.cubic_unit(), "cm3");
        assert_eq!(SectionUnits::Centimetres.fourth_unit(), "cm4");

        // A 20 mm bar reads in millimetres, the 100 mm plate in centimetres.
        let mut bar = SectionDraft::new("Bar".to_owned());
        rectangle(&mut bar, DVec2::new(0.0, 0.0), DVec2::new(0.02, 0.02));
        let measurements = measured(&bar);
        assert_eq!(measurements.units(), SectionUnits::Millimetres);
        assert!((measurements.area(SectionUnits::Millimetres) - 400.0).abs() < 1e-9);
        let measurements = measured(&plate());
        assert_eq!(measurements.units(), SectionUnits::Centimetres);
        assert!((measurements.area(SectionUnits::Centimetres) - 50.0).abs() < 1e-9);
        // 50 mm wide, 100 mm tall in cm: 5 x 10, so Iy = 5 * 10³ / 12 cm⁴.
        assert!(
            (measurements.iy(SectionUnits::Centimetres) - 5.0 * 10.0_f64.powi(3) / 12.0).abs()
                < 1e-9
        );
    }

    #[test]
    fn an_open_chain_is_left_out_of_the_numbers_and_reported() {
        let mut draft = plate();
        // A chain that is still being drawn, off to the side.
        draft.push_line(DVec2::new(0.2, 0.0), DVec2::new(0.25, 0.0));
        draft.push_line(DVec2::new(0.25, 0.0), DVec2::new(0.25, 0.03));
        let report = SectionReport::of(&draft);
        assert!(report.open, "an open chain is reported");
        let measurements = report
            .measurements
            .expect("the closed plate still measures");
        assert!(
            (measurements.area - 0.005).abs() < 1e-12,
            "the open chain adds no area"
        );
        assert!(measurements.centroid.length() < 1e-12);

        // Closing the chain makes the draft a section again: the warning goes.
        draft.push_line(DVec2::new(0.25, 0.03), DVec2::new(0.2, 0.0));
        let report = SectionReport::of(&draft);
        assert!(!report.open);
        let measurements = report.measurements.expect("both loops measure");
        assert!((measurements.area - (0.005 + 0.05 * 0.03 * 0.5)).abs() < 1e-12);
    }

    #[test]
    fn a_dangling_line_does_not_take_the_closed_loop_down_with_it() {
        // A closed plate with one more line hanging from a corner: the corner meets three lines,
        // yet the plate is still closed - the dangling line is left out, the plate is measured.
        let mut draft = plate();
        draft.push_line(DVec2::new(-0.025, -0.05), DVec2::new(-0.1, -0.05));
        let report = SectionReport::of(&draft);
        assert!(report.open);
        let measurements = report.measurements.expect("the plate is still measured");
        assert!((measurements.area - 0.005).abs() < 1e-12);
        assert!((measurements.perimeter - 0.3).abs() < 1e-12);
    }

    #[test]
    fn only_open_contours_measure_nothing_and_say_so() {
        let mut draft = SectionDraft::new("Open".to_owned());
        draft.push_line(DVec2::ZERO, DVec2::new(0.1, 0.0));
        draft.push_line(DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.05));
        let report = SectionReport::of(&draft);
        assert!(report.open);
        assert!(report.measurements.is_none());

        // An empty draft has nothing open either.
        let report = SectionReport::of(&SectionDraft::new("Empty".to_owned()));
        assert!(!report.open);
        assert!(report.measurements.is_none());
    }

    #[test]
    fn a_self_crossing_contour_measures_nothing() {
        // A bow tie: closed, but the inside is not defined.
        let mut draft = SectionDraft::new("Bow".to_owned());
        let corners = [
            DVec2::ZERO,
            DVec2::new(0.1, 0.1),
            DVec2::new(0.1, 0.0),
            DVec2::new(0.0, 0.1),
        ];
        for index in 0..4 {
            draft.push_line(corners[index], corners[(index + 1) % 4]);
        }
        let report = SectionReport::of(&draft);
        assert!(report.measurements.is_none());
    }
}
