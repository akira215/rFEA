//! The computed properties of a section: area, centroid, second moments and the
//! stiffness values the solver consumes.
//!
//! Everything here is derived from the [`Contours`] - there is one source of truth for
//! the geometry, so a section can never carry a value that its outline contradicts. The
//! numbers are **SI** (`m²`, `m⁴`), exactly like the model; the read-outs the console and
//! the sheets show are the ones the user asked for, `cm²` and `cm⁴`.
//!
//! The torsion constant `J` and the shear factors `kY`/`kZ` are not integrals of the
//! outline: they depend on the profile family (a thin-walled tube and a solid bar of the
//! same area do not twist alike), so the family supplies them
//! ([`super::shapes::Shape::torsion`]) and records how it got them ([`Method`]).

use super::contour::{ContourError, Contours};

/// How a property that is not an integral of the outline was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    /// A closed-form value for the profile family - exact for the geometry it assumes.
    Exact,
    /// Not computed yet: a drawn outline's torsion constant and shear factors come from a
    /// torsion finite element computation on its tessellation, which lands in a later phase.
    Pending,
}

impl Method {
    /// The word the console prints next to the value, e.g. `exact`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Pending => "pending",
        }
    }
}

/// What a section is worth to the beam it describes.
///
/// The axes are the section's own: `u` is horizontal (the beam's reference axis, `Y`) and
/// `v` vertical (`Z`), as in [`Contours`]. `iy` is therefore the second moment about the
/// horizontal axis (the strong axis of an I profile standing on its web), and `iz` the
/// one about the vertical axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SectionProperties {
    /// The enclosed area, in `m²`.
    pub(crate) area: f64,
    /// Second moment about the horizontal (`Y`) axis through the centroid, in `m⁴`.
    pub(crate) iy: f64,
    /// Second moment about the vertical (`Z`) axis through the centroid, in `m⁴`.
    pub(crate) iz: f64,
    /// Product of inertia about the centroidal axes, in `m⁴`.
    pub(crate) iyz: f64,
    /// Saint-Venant torsion constant, in `m⁴`.
    pub(crate) j: f64,
    /// Shear correction factor about the `Y` axis (dimensionless).
    pub(crate) ky: f64,
    /// Shear correction factor about the `Z` axis (dimensionless).
    pub(crate) kz: f64,
    /// Horizontal coordinate of the centroid, in metres.
    pub(crate) y: f64,
    /// Vertical coordinate of the centroid, in metres.
    pub(crate) z: f64,
    /// How `j` was obtained.
    pub(crate) method: Method,
}

impl SectionProperties {
    /// Measures `contours`, with the torsion constant and shear factors of the family.
    ///
    /// # Errors
    ///
    /// [`ContourError`] when the contours are not a section (open, empty, or with a value
    /// that is not finite).
    pub(crate) fn of(
        contours: &Contours,
        torsion: (f64, Method),
        shear: (f64, f64),
    ) -> Result<Self, ContourError> {
        let moments = contours.measure(super::contour::TOLERANCE)?;
        let area = moments.area;
        let y = moments.sx / area;
        let z = moments.sy / area;
        // The parallel-axis theorem, about the centroid. A second moment cannot be
        // negative; a tiny negative value is the last bit of a very thin section, not a
        // contradiction, so it is floored instead of refused.
        let iz = (moments.iz - area * y * y).max(0.0);
        let iy = (moments.iy - area * z * z).max(0.0);
        let iyz = moments.iyz - area * y * z;
        Ok(Self {
            area,
            iy,
            iz,
            iyz,
            j: torsion.0,
            ky: shear.0,
            kz: shear.1,
            y,
            z,
            method: torsion.1,
        })
    }

    /// The area in `cm²`, the unit the console and the sheets print.
    pub(crate) fn area_cm2(&self) -> f64 {
        self.area * 1e4
    }

    /// A second moment in `cm⁴`, from the `m⁴` the model holds.
    pub(crate) fn cm4(value: f64) -> f64 {
        value * 1e8
    }

    /// The read-out line the console prints, e.g. `A 30.6 cm2, J 1.2 cm4, ...`.
    pub(crate) fn text(&self) -> String {
        format!(
            "A {} cm2, J {} cm4, Iy {} cm4, Iz {} cm4, ky {}, kz {} ({})",
            number(self.area_cm2()),
            number(Self::cm4(self.j)),
            number(Self::cm4(self.iy)),
            number(Self::cm4(self.iz)),
            number(self.ky),
            number(self.kz),
            self.method.name()
        )
    }
}

/// `value` with three decimals at most, no trailing zeros.
fn number(value: f64) -> String {
    crate::model::units::format_number((value * 1e3).round() / 1e3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::contour::Outline;
    use bevy::math::DVec2;

    /// A rectangle `width` x `height` centred on the origin, counter-clockwise.
    fn rectangle(width: f64, height: f64) -> Contours {
        let (half_width, half_height) = (width / 2.0, height / 2.0);
        let mut outline = Outline::new(DVec2::new(-half_width, -half_height));
        outline.line(DVec2::new(half_width, -half_height));
        outline.line(DVec2::new(half_width, half_height));
        outline.line(DVec2::new(-half_width, half_height));
        outline.line(DVec2::new(-half_width, -half_height));
        Contours::of(vec![outline.close().expect("the rectangle closes")])
    }

    /// A circle of `radius` around the origin.
    fn circle(radius: f64) -> Contours {
        let mut outline = Outline::new(DVec2::new(radius, 0.0));
        outline.arc(DVec2::new(-radius, 0.0), DVec2::ZERO, radius, true);
        outline.arc(DVec2::new(radius, 0.0), DVec2::ZERO, radius, true);
        Contours::of(vec![outline.close().expect("the circle closes")])
    }

    /// The properties with placeholder stiffness values.
    fn measured(contours: &Contours) -> SectionProperties {
        SectionProperties::of(contours, (0.0, Method::Exact), (1.0, 1.0))
            .expect("the contours are a section")
    }

    #[test]
    fn a_rectangle_measures_its_area_and_its_two_axes() {
        let properties = measured(&rectangle(1.0, 2.0));
        assert!((properties.area - 2.0).abs() < 1e-12);
        // About the vertical axis: h b³ / 12; about the horizontal one: b h³ / 12.
        assert!((properties.iz - 2.0 * 1.0_f64.powi(3) / 12.0).abs() < 1e-12);
        assert!((properties.iy - 1.0 * 2.0_f64.powi(3) / 12.0).abs() < 1e-12);
        // The horizontal axis is the strong one for a section taller than it is wide.
        assert!(properties.iy > properties.iz);
        // Centred on the origin.
        assert!(properties.y.abs() < 1e-12);
        assert!(properties.z.abs() < 1e-12);
        assert!(properties.iyz.abs() < 1e-12);
    }

    #[test]
    fn a_circle_is_symmetric_in_both_axes() {
        let properties = measured(&circle(0.5));
        let expected_area = std::f64::consts::PI * 0.25;
        let expected_moment = std::f64::consts::PI * 0.5_f64.powi(4) / 4.0;
        assert!((properties.area - expected_area).abs() < 1e-12);
        assert!((properties.iz - expected_moment).abs() < 1e-12);
        assert!((properties.iy - expected_moment).abs() < 1e-12);
        assert!(properties.iyz.abs() < 1e-12);
    }

    #[test]
    fn a_section_off_the_origin_measures_about_its_own_centroid() {
        // The unit square moved to (3, 4): the second moments must not follow it,
        // the centroid must.
        let mut outline = Outline::new(DVec2::new(3.0, 4.0));
        outline.line(DVec2::new(4.0, 4.0));
        outline.line(DVec2::new(4.0, 5.0));
        outline.line(DVec2::new(3.0, 5.0));
        outline.line(DVec2::new(3.0, 4.0));
        let properties = measured(&Contours::of(vec![
            outline.close().expect("the square closes"),
        ]));
        assert!((properties.area - 1.0).abs() < 1e-12);
        assert!((properties.y - 3.5).abs() < 1e-12);
        assert!((properties.z - 4.5).abs() < 1e-12);
        assert!((properties.iy - 1.0 / 12.0).abs() < 1e-12);
        assert!((properties.iz - 1.0 / 12.0).abs() < 1e-12);
    }

    #[test]
    fn a_contour_with_no_area_is_refused() {
        let mut outline = Outline::new(DVec2::ZERO);
        outline.line(DVec2::new(1.0, 0.0));
        outline.line(DVec2::ZERO);
        let contours = Contours::of(vec![outline.close().expect("the line closes")]);
        assert_eq!(
            SectionProperties::of(&contours, (0.0, Method::Exact), (1.0, 1.0)),
            Err(ContourError::NoArea)
        );
    }

    #[test]
    fn the_read_out_is_in_centimetres() {
        // A 1 cm x 1 cm square: 1 cm² and 1/12 cm⁴ about both axes.
        let properties = measured(&rectangle(0.01, 0.01));
        let text = properties.text();
        assert!(text.starts_with("A 1 cm2"), "{text}");
        assert!(text.contains("Iy 0.083 cm4"), "{text}");
        assert!(text.contains("Iz 0.083 cm4"), "{text}");
        assert!(text.ends_with("(exact)"), "{text}");
    }
}
