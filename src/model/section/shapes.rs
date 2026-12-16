//! The parametric profile families a section can be built from.
//!
//! A family is a name, the dimensions it takes, and the way those dimensions become
//! [`Contours`] - plus the two values the outline alone cannot answer: the Saint-Venant
//! torsion constant and the shear correction factors.
//!
//! Dimensions are **SI metres**, like the rest of the model. The console takes them in
//! the project's length unit and the dialog shows them in it, so a profile typed as
//! `h=200` in a millimetre project is the same 0.2 m this module sees.
//!
//! The first three families are here; the rest of the catalogue (square and rectangular
//! tubes, the thin-walled L/U/I/T shapes and the builds with inner fillets) arrives as
//! new variants beside them, with the same three methods to fill.

use bevy::math::DVec2;

use super::contour::{Contours, Outline};
use super::properties::Method;

/// One dimension a profile takes: the name a command and the file spell it with, and the
/// value the dialog starts from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Dimension {
    /// The name, e.g. `d` or `h`.
    pub(crate) name: &'static str,
    /// The value the creation dialog starts from, in metres.
    pub(crate) default: f64,
}

/// The values a profile was built with, in the family's own dimension order.
///
/// The order is the one [`Shape::dimensions`] lists, so the console, the file and the
/// dialog always read a profile the same way round.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dimensions {
    /// Every dimension of the family, in its canonical order.
    values: Vec<(&'static str, f64)>,
}

impl Dimensions {
    /// The values `pairs` gives, checked against the dimensions `shape` takes.
    ///
    /// # Errors
    ///
    /// [`ShapeError`] naming a dimension the family does not take, one it needs and did
    /// not get, a value given twice, or a value that is not a positive, finite number.
    pub(crate) fn of(
        shape: Shape,
        pairs: impl IntoIterator<Item = (&'static str, f64)>,
    ) -> Result<Self, ShapeError> {
        let mut values: Vec<(&'static str, f64)> = Vec::new();
        for (name, value) in pairs {
            if shape.dimension(name).is_none() {
                return Err(ShapeError::Unknown {
                    shape: shape.label(),
                    name: name.to_owned(),
                });
            }
            if values.iter().any(|(seen, _)| *seen == name) {
                return Err(ShapeError::Repeated { name });
            }
            if !value.is_finite() || value <= 0.0 {
                return Err(ShapeError::NotPositive { name });
            }
            values.push((name, value));
        }
        for dimension in shape.dimensions() {
            if !values.iter().any(|(name, _)| *name == dimension.name) {
                return Err(ShapeError::Missing {
                    shape: shape.label(),
                    name: dimension.name,
                });
            }
        }
        // The family's own order, whatever order the pairs came in.
        let ordered = shape
            .dimensions()
            .iter()
            .map(|dimension| {
                let value = values
                    .iter()
                    .find(|(name, _)| *name == dimension.name)
                    .map(|(_, value)| *value)
                    .unwrap_or(dimension.default);
                (dimension.name, value)
            })
            .collect();
        let dimensions = Self { values: ordered };
        shape.check(&dimensions)?;
        Ok(dimensions)
    }

    /// The values the dialog starts from: every dimension at its default.
    #[cfg(test)]
    pub(crate) fn defaults(shape: Shape) -> Self {
        Self {
            values: shape
                .dimensions()
                .iter()
                .map(|dimension| (dimension.name, dimension.default))
                .collect(),
        }
    }

    /// The value of the dimension named `name`.
    ///
    /// # Panics
    ///
    /// Panics when the dimension is not one the section was built with - the constructor
    /// only accepts the family's own dimensions, so a call site cannot reach this.
    pub(crate) fn get(&self, name: &str) -> f64 {
        self.values
            .iter()
            .find(|(dimension, _)| *dimension == name)
            .map(|(_, value)| *value)
            .expect("the section holds every dimension of its profile")
    }

    /// Every value, in the family's canonical order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&'static str, f64)> + '_ {
        self.values.iter().copied()
    }
}

/// Why a profile cannot be built from the dimensions it was given.
#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum ShapeError {
    /// A dimension the family does not take.
    #[error("\"{name}\" is not a dimension of the {shape} profile")]
    Unknown {
        /// The family's label, e.g. `round bar`.
        shape: &'static str,
        /// The dimension as it was typed.
        name: String,
    },
    /// A dimension given twice.
    #[error("the dimension \"{name}\" was given twice")]
    Repeated {
        /// The dimension.
        name: &'static str,
    },
    /// A dimension the family needs and did not get.
    #[error("the {shape} profile needs the dimension \"{name}\"")]
    Missing {
        /// The family's label.
        shape: &'static str,
        /// The missing dimension.
        name: &'static str,
    },
    /// A value that is not a positive, finite length.
    #[error("the dimension \"{name}\" must be positive")]
    NotPositive {
        /// The dimension.
        name: &'static str,
    },
    /// Two dimensions together describe no opening (the wall swallows the hole).
    #[error("\"{name}\" leaves no opening - it has to stay below {limit}")]
    TooThick {
        /// The dimension.
        name: &'static str,
        /// What the value has to stay below.
        limit: String,
    },
}

/// The profile families this build knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A solid circular bar.
    Round,
    /// A circular tube: an outer circle and a concentric hole.
    Pipe,
    /// A solid rectangle, `h` tall and `b` wide.
    Rect,
    /// An outline drawn in the custom-section editor: it has no dimension recipe, its stored
    /// contours are the whole geometry.
    Custom,
}

impl Shape {
    /// Every parametric family, in the order the dialog and `help` list them.
    ///
    /// `Custom` is not one of them: it has no dimensions and no recipe - its outline comes from
    /// the editor and is stored as it was drawn.
    pub(crate) const ALL: [Self; 3] = [Self::Round, Self::Pipe, Self::Rect];

    /// The token a command line and the project document name the family with.
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Round => "round",
            Self::Pipe => "pipe",
            Self::Rect => "rect",
            Self::Custom => "custom",
        }
    }

    /// The human name the console prints, e.g. `round bar`.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Round => "round bar",
            Self::Pipe => "round tube",
            Self::Rect => "rectangular bar",
            Self::Custom => "custom profile",
        }
    }

    /// The family `token` names, or `None`.
    pub(crate) fn from_token(token: &str) -> Option<Self> {
        if token == "custom" {
            return Some(Self::Custom);
        }
        Self::ALL.into_iter().find(|shape| shape.token() == token)
    }

    /// The dimensions the family takes, in the order they are typed and printed.
    pub(crate) fn dimensions(self) -> &'static [Dimension] {
        const ROUND: [Dimension; 1] = [Dimension {
            name: "d",
            default: 0.02,
        }];
        const PIPE: [Dimension; 2] = [
            Dimension {
                name: "d",
                default: 0.02,
            },
            Dimension {
                name: "t",
                default: 0.002,
            },
        ];
        const RECT: [Dimension; 2] = [
            Dimension {
                name: "h",
                default: 0.1,
            },
            Dimension {
                name: "b",
                default: 0.05,
            },
        ];
        match self {
            Self::Round => &ROUND,
            Self::Pipe => &PIPE,
            Self::Rect => &RECT,
            Self::Custom => &[],
        }
    }

    /// The dimension `name`, or `None` when the family does not take it.
    pub(crate) fn dimension(self, name: &str) -> Option<&'static Dimension> {
        self.dimensions()
            .iter()
            .find(|dimension| dimension.name == name)
    }

    /// Refuses dimensions that are positive one by one but describe no profile together.
    ///
    /// # Errors
    ///
    /// [`ShapeError::TooThick`] when a wall leaves no opening.
    pub(crate) fn check(self, dimensions: &Dimensions) -> Result<(), ShapeError> {
        if self == Self::Pipe {
            let outer = dimensions.get("d");
            let wall = dimensions.get("t");
            if 2.0 * wall >= outer {
                return Err(ShapeError::TooThick {
                    name: "t",
                    // Reported in the unit the dimensions are typed in, so the limit reads
                    // like the value the user has to change.
                    limit: crate::model::units::format_length(
                        crate::model::units::SECTION_UNIT,
                        outer / 2.0,
                    ),
                });
            }
        }
        Ok(())
    }

    /// The geometry of a profile built with `dimensions`.
    ///
    /// The outline is counter-clockwise and every hole clockwise, which is what makes the
    /// hull subtract them.
    pub(crate) fn build(self, dimensions: &Dimensions) -> Contours {
        match self {
            Self::Round => {
                let radius = dimensions.get("d") / 2.0;
                Contours::of(closed(circle(radius, true)))
            }
            Self::Pipe => {
                let outer = dimensions.get("d") / 2.0;
                let inner = outer - dimensions.get("t");
                let mut loops = closed(circle(outer, true));
                loops.extend(closed(circle(inner, false)));
                Contours::of(loops)
            }
            Self::Rect => {
                let half_height = dimensions.get("h") / 2.0;
                let half_width = dimensions.get("b") / 2.0;
                let mut outline = Outline::new(DVec2::new(-half_width, -half_height));
                outline.line(DVec2::new(half_width, -half_height));
                outline.line(DVec2::new(half_width, half_height));
                outline.line(DVec2::new(-half_width, half_height));
                outline.line(DVec2::new(-half_width, -half_height));
                Contours::of(closed(outline))
            }
            // A custom outline has no recipe to build from: its stored contours are its geometry.
            Self::Custom => Contours::of(Vec::new()),
        }
    }

    /// The Saint-Venant torsion constant of the profile, in `m⁴`, with how it was found.
    pub(crate) fn torsion(self, dimensions: &Dimensions) -> (f64, Method) {
        use std::f64::consts::PI;
        let j = match self {
            Self::Round => {
                let diameter = dimensions.get("d");
                PI * diameter.powi(4) / 32.0
            }
            Self::Pipe => {
                let diameter = dimensions.get("d");
                let inner = diameter - 2.0 * dimensions.get("t");
                PI * (diameter.powi(4) - inner.powi(4)) / 32.0
            }
            Self::Rect => {
                let (height, width) = (dimensions.get("h"), dimensions.get("b"));
                let (long, short) = (height.max(width), height.min(width));
                // The closed form for a solid rectangle (a series truncated to better than
                // 1 % at any proportion).
                long * short.powi(3)
                    * (1.0 / 3.0
                        - 0.21 * (short / long) * (1.0 - short.powi(4) / (12.0 * long.powi(4))))
            }
            // The torsion constant of a drawn outline comes from a torsion finite element
            // computation on its tessellation, which lands in a later phase.
            Self::Custom => return (0.0, Method::Pending),
        };
        (j, Method::Exact)
    }

    /// The shear correction factors `(kY, kZ)` of the profile, dimensionless.
    pub(crate) fn shear(self) -> (f64, f64) {
        match self {
            Self::Round => (6.0 / 7.0, 6.0 / 7.0),
            Self::Pipe => (0.5, 0.5),
            Self::Rect => (5.0 / 6.0, 5.0 / 6.0),
            // Shear factors of a drawn outline follow its torsion computation (later phase).
            Self::Custom => (0.0, 0.0),
        }
    }
}

/// A circle of `radius` around the origin, counter-clockwise or clockwise (a hole).
fn circle(radius: f64, ccw: bool) -> Outline {
    let mut outline = Outline::new(DVec2::new(radius, 0.0));
    outline.arc(DVec2::new(-radius, 0.0), DVec2::ZERO, radius, ccw);
    outline.arc(DVec2::new(radius, 0.0), DVec2::ZERO, radius, ccw);
    outline
}

/// The loop `outline` closes; an outline that cannot close yields no loop, which the
/// contour check then refuses as a section with no area instead of panicking here.
fn closed(outline: Outline) -> Vec<super::contour::Loop> {
    outline.close().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::section::properties::SectionProperties;

    use std::f64::consts::PI;

    /// The properties of `shape` built with `pairs`.
    fn measure(shape: Shape, pairs: &[(&'static str, f64)]) -> SectionProperties {
        let dimensions = Dimensions::of(shape, pairs.iter().copied()).expect("the dimensions fit");
        let contours = shape.build(&dimensions);
        SectionProperties::of(&contours, shape.torsion(&dimensions), shape.shear())
            .expect("a profile builds a section")
    }

    #[test]
    fn a_round_bar_measures_its_circle() {
        let properties = measure(Shape::Round, &[("d", 0.02)]);
        assert!((properties.area - PI * 0.000_1).abs() < 1e-12);
        // I = pi d^4 / 64 about both axes, J = pi d^4 / 32.
        assert!((properties.iy - PI * 0.02_f64.powi(4) / 64.0).abs() < 1e-12);
        assert!((properties.iz - properties.iy).abs() < 1e-15);
        assert!((properties.j - PI * 0.02_f64.powi(4) / 32.0).abs() < 1e-15);
        assert!((properties.ky - 6.0 / 7.0).abs() < 1e-12);
    }

    #[test]
    fn a_pipe_is_a_hole_in_a_circle() {
        let (outer, wall) = (0.02, 0.002);
        let properties = measure(Shape::Pipe, &[("d", outer), ("t", wall)]);
        let inner = outer - 2.0 * wall;
        let area = PI / 4.0 * (outer.powi(2) - inner.powi(2));
        let polar = PI / 32.0 * (outer.powi(4) - inner.powi(4));
        assert!((properties.area - area).abs() < 1e-12);
        assert!((properties.j - polar).abs() < 1e-15);
        // A thin-walled tube is a circle of the mean diameter: I = J / 2.
        assert!((properties.iy - polar / 2.0).abs() < 1e-15);
        assert!((properties.ky - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_pipe_hole_is_turned_the_other_way_round() {
        let dimensions = Dimensions::of(Shape::Pipe, [("d", 0.02), ("t", 0.002)]).unwrap();
        let contours = Shape::Pipe.build(&dimensions);
        assert_eq!(contours.loops.len(), 2);
        assert!(contours.loops[0].signed_area() > 0.0, "the outline adds");
        assert!(contours.loops[1].signed_area() < 0.0, "the hole subtracts");
    }

    #[test]
    fn a_rectangle_measures_its_two_axes() {
        let properties = measure(Shape::Rect, &[("h", 0.2), ("b", 0.1)]);
        assert!((properties.area - 0.02).abs() < 1e-12);
        // About the vertical axis: h b^3 / 12; about the horizontal one: b h^3 / 12.
        assert!((properties.iz - 0.2 * 0.1_f64.powi(3) / 12.0).abs() < 1e-12);
        assert!((properties.iy - 0.1 * 0.2_f64.powi(3) / 12.0).abs() < 1e-12);
        assert!(properties.iy > properties.iz);
        // A square bar twists like 0.1406 a^4.
        let square = measure(Shape::Rect, &[("h", 0.1), ("b", 0.1)]);
        assert!((square.j / 0.1_f64.powi(4) - 0.1406).abs() < 1e-3);
    }

    #[test]
    fn the_dimensions_keep_the_family_order() {
        let dimensions = Dimensions::of(Shape::Rect, [("b", 0.05), ("h", 0.1)]).unwrap();
        let names: Vec<&str> = dimensions.iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["h", "b"]);
        assert_eq!(dimensions.get("h"), 0.1);
        assert_eq!(dimensions.get("b"), 0.05);
    }

    #[test]
    fn a_missing_unknown_repeated_or_unusable_dimension_is_refused() {
        assert_eq!(
            Dimensions::of(Shape::Rect, [("h", 0.1)]),
            Err(ShapeError::Missing {
                shape: "rectangular bar",
                name: "b",
            })
        );
        assert_eq!(
            Dimensions::of(Shape::Round, [("d", 0.02), ("b", 0.1)]),
            Err(ShapeError::Unknown {
                shape: "round bar",
                name: "b".to_owned(),
            })
        );
        assert_eq!(
            Dimensions::of(Shape::Round, [("d", 0.02), ("d", 0.03)]),
            Err(ShapeError::Repeated { name: "d" })
        );
        assert_eq!(
            Dimensions::of(Shape::Round, [("d", 0.0)]),
            Err(ShapeError::NotPositive { name: "d" })
        );
        assert_eq!(
            Dimensions::of(Shape::Round, [("d", f64::NAN)]),
            Err(ShapeError::NotPositive { name: "d" })
        );
        // A wall that swallows the hole is refused before anything is built, and the limit
        // reads in millimetres - the unit the dimensions are typed in.
        assert_eq!(
            Dimensions::of(Shape::Pipe, [("d", 0.02), ("t", 0.01)]),
            Err(ShapeError::TooThick {
                name: "t",
                limit: "10".to_owned(),
            })
        );
    }

    #[test]
    fn every_family_has_a_default_profile() {
        for shape in Shape::ALL {
            let dimensions = Dimensions::defaults(shape);
            let contours = shape.build(&dimensions);
            assert_eq!(
                contours.validate(super::super::contour::TOLERANCE),
                Ok(()),
                "{} has no usable default profile",
                shape.token()
            );
        }
    }
}
