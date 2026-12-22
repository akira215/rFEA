//! The section record: the profile a group's members are made of.
//!
//! A section is the **cross-section** of the members of a group ([`super::group::Group::section`]).
//! It carries the geometry it was built from ([`contour::Contours`]) and the values the
//! solver consumes ([`properties::SectionProperties`]) - area, the two second moments,
//! the Saint-Venant torsion constant and the two shear correction factors - so a beam can
//! never describe a profile the section does not hold.
//!
//! Like a group, a section is **project** state: it lives in the model, so `io/` saves it
//! with the project document and it is never written to the user settings file, and every
//! change to it is a [`super::ModelEdit`] the undo history can replay.
//!
//! This build knows the three solid parametric families of [`shapes::Shape`]; a custom
//! outline, a variable section (one profile at each end) and the commercial library
//! arrive as new constructors beside [`Section::new`], with the same record underneath.

mod contour;
mod draft;
mod mesh;
mod profile;
mod properties;
mod region;
mod report;
mod shapes;
mod tessellation;

use region::{RegionError, Regions};
use shapes::ShapeError;

pub(crate) use contour::{ContourError, Contours, Edge, Loop};
pub(crate) use draft::{
    ArcHandle, ArcHandleError, ArcHandleSpot, ContourClose, CopyPlan, Corner, CornerError,
    CornerKind, CurveSnap, DraftArc, DraftError, DraftLine, OffsetError, PlaneTransform,
    RadiusError, SectionDraft, Split, SplitKind, arc_by_center_angle, arc_by_center_end,
    arc_points, arc_steps, arc_through, circle_steps, circumcircle, rectangle_corners,
};
#[cfg(test)]
pub(crate) use mesh::MESH_CHORD;
pub(crate) use mesh::SectionMesh;
pub(crate) use profile::Profile;
pub(crate) use properties::SectionProperties;
pub(crate) use report::{CENTRED_TOLERANCE, SectionMeasurements, SectionReport};
pub(crate) use shapes::{Dimensions, Shape};
pub(crate) use tessellation::{
    DEFAULT_SIZE as DEFAULT_MESH_SIZE, DENSITY_DISTANCE as DEFAULT_DENSITY_DISTANCE,
    DENSITY_FACTOR as DEFAULT_DENSITY_FACTOR, DensityTarget, MIN_SIZE as MESH_MIN_SIZE, SizeCurve,
    SizeSite, Tessellation, TessellationError, TessellationSettings, TessellationSummary,
};

/// Identifier of a section.
///
/// Like [`super::GroupId`], the number is attributed by the model
/// ([`super::Model::next_section_id`]) and is **never reused**: deleting a section leaves
/// its number unused for the rest of the project, so a group can never end up naming a
/// different profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct SectionId(u64);

impl SectionId {
    /// The id `value` stands for.
    pub(crate) fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number, exactly as it is typed on the command line.
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// Parses the bare integer a command names a section with.
    ///
    /// Ids start at one, so `0`, an empty argument and anything that is not a run of digits
    /// are rejected.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || !text.chars().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        text.parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(Self)
    }
}

impl std::fmt::Display for SectionId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// Why a section could not be built from its dimensions.
#[derive(Debug, thiserror::Error, PartialEq)]
pub(crate) enum SectionError {
    /// The family refused the dimensions.
    #[error("{0}")]
    Shape(#[from] ShapeError),
    /// The outline the dimensions describe is not a section.
    #[error("{0}")]
    Contour(#[from] ContourError),
    /// The closed rings of the section do not describe an inside.
    #[error("{0}")]
    Region(#[from] RegionError),
    /// The tessellation does not cover the section.
    #[error("{0}")]
    Tessellation(#[from] TessellationError),
    /// The draft is not a closed contour.
    #[error("{0}")]
    Draft(#[from] DraftError),
}

/// One section of the model: a named profile and everything derived from it.
///
/// The name is unique in the model (the `section add|rename` commands make it so with
/// [`super::Model::unique_section_name`]), and the record is immutable: a change builds
/// another record, which is what keeps the undo history exact.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Section {
    /// Unique id of the section.
    pub(crate) id: SectionId,
    /// Name the user gave it - unique in the model.
    pub(crate) name: String,
    /// The parametric family the profile was built from.
    pub(crate) shape: Shape,
    /// The values the family was built with, in its own order.
    pub(crate) dimensions: Dimensions,
    /// The outline the dimensions describe.
    pub(crate) geometry: Contours,
    /// What the outline is worth to a beam.
    pub(crate) properties: SectionProperties,
    /// The quality mesh of the outline, when one was generated and saved with the section.
    pub(crate) tessellation: Option<Tessellation>,
    /// The **construction** curves of a custom section: guides the tessellation never lets a
    /// triangle cross, kept apart so `section edit` can restore them to the editor. A parametric
    /// section has none.
    pub(crate) construction: Vec<Edge>,
}

impl Section {
    /// A section `id` named `name`, built from `dimensions` of `shape`.
    ///
    /// # Errors
    ///
    /// [`SectionError`] when the dimensions describe no closed profile with an area - a
    /// wall swallowing its hole, or a family whose outline did not close.
    pub(crate) fn new(
        id: SectionId,
        name: String,
        shape: Shape,
        dimensions: Dimensions,
    ) -> Result<Self, SectionError> {
        let geometry = shape.build(&dimensions);
        let properties =
            SectionProperties::of(&geometry, shape.torsion(&dimensions), shape.shear())?;
        Ok(Self {
            id,
            name,
            shape,
            dimensions,
            geometry,
            properties,
            tessellation: None,
            construction: Vec::new(),
        })
    }

    /// A custom section `id` named `name`, made of the drawn `geometry`, its `tessellation` and
    /// the `construction` curves that guided the mesh.
    ///
    /// The outline is the whole profile: `shape` is [`Shape::Custom`], its dimension table is
    /// empty and its area and second moments are measured from the outline as they are. The
    /// tessellation, when given, is checked against the material the outline encloses.
    ///
    /// # Errors
    ///
    /// [`SectionError`] when the outline is not a section or the tessellation does not cover it.
    pub(crate) fn new_custom(
        id: SectionId,
        name: String,
        geometry: Contours,
        tessellation: Option<Tessellation>,
        construction: Vec<Edge>,
    ) -> Result<Self, SectionError> {
        let shape = Shape::Custom;
        let dimensions = Dimensions::of(shape, [])?;
        let geometry = if geometry.loops.is_empty() {
            return Err(SectionError::Contour(ContourError::NoArea));
        } else {
            geometry
        };
        let properties =
            SectionProperties::of(&geometry, shape.torsion(&dimensions), shape.shear())?;
        let tessellation = checked_tessellation(&geometry, tessellation)?;
        Ok(Self {
            id,
            name,
            shape,
            dimensions,
            geometry,
            properties,
            tessellation,
            construction,
        })
    }

    /// A section read back from its stored outline.
    ///
    /// The outline is authoritative: a document that carries one is measured as it is, and
    /// the dimensions are kept so the profile can be opened for editing again. A file whose
    /// outline is missing is rebuilt from the dimensions instead.
    ///
    /// # Errors
    ///
    /// [`SectionError`] when the stored outline is not a section or a stored tessellation does
    /// not cover it.
    pub(crate) fn restore(
        id: SectionId,
        name: String,
        shape: Shape,
        dimensions: Dimensions,
        geometry: Contours,
        tessellation: Option<Tessellation>,
        construction: Vec<Edge>,
    ) -> Result<Self, SectionError> {
        let geometry = if geometry.loops.is_empty() {
            shape.build(&dimensions)
        } else {
            geometry
        };
        let properties =
            SectionProperties::of(&geometry, shape.torsion(&dimensions), shape.shear())?;
        let tessellation = checked_tessellation(&geometry, tessellation)?;
        Ok(Self {
            id,
            name,
            shape,
            dimensions,
            geometry,
            properties,
            tessellation,
            construction,
        })
    }

    /// The same section, named `name`.
    pub(crate) fn with_name(&self, name: String) -> Self {
        Self {
            name,
            ..self.clone()
        }
    }

    /// Whether the section is named `name`.
    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.name == name
    }

    /// The section as the 3D view extrudes it along a member: the boundary rings of each solid
    /// part and the caps that close the two ends of a member ([`Profile`]).
    ///
    /// Derived from the outline like the properties and the tessellation, never stored. `None`
    /// when the outline describes no inside to cap, which a section the model holds never is -
    /// [`Section::new`] measured it through the same regions already.
    pub(crate) fn profile(&self) -> Option<Profile> {
        Profile::of(&self.geometry)
    }

    /// The profile as the command line spells it, e.g. `round d=20`.
    ///
    /// The dimensions are written in **millimetres**, the unit the command and the dialog take
    /// them in ([`crate::model::units::SECTION_UNIT`]), so the line reproduces the profile when
    /// it is typed again.
    pub(crate) fn profile_text(&self) -> String {
        let mut text = self.shape.token().to_owned();
        for (name, value) in self.dimensions.iter() {
            text.push(' ');
            text.push_str(name);
            text.push('=');
            text.push_str(&crate::model::units::format_length(
                crate::model::units::SECTION_UNIT,
                value,
            ));
        }
        text
    }
}

/// The tessellation a section carries, checked against the material its outline encloses.
///
/// A mesh that does not cover the section is refused instead of being kept: the solver must
/// never discretise a geometry the section does not describe.
///
/// # Errors
///
/// [`SectionError::Region`] when the outline does not describe an inside, and
/// [`SectionError::Tessellation`] when the mesh does not cover it.
fn checked_tessellation(
    geometry: &Contours,
    tessellation: Option<Tessellation>,
) -> Result<Option<Tessellation>, SectionError> {
    let Some(mesh) = tessellation else {
        return Ok(None);
    };
    let regions = Regions::of(geometry.loops.clone())?;
    mesh.validate(&regions)?;
    Ok(Some(mesh))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dimensions of `shape` with the given values.
    fn dimensions(shape: Shape, pairs: &[(&'static str, f64)]) -> Dimensions {
        Dimensions::of(shape, pairs.iter().copied()).expect("the dimensions fit")
    }

    #[test]
    fn an_id_is_the_bare_integer_the_command_line_uses() {
        let id = SectionId::new(7);
        assert_eq!(id.to_string(), "7");
        assert_eq!(id.get(), 7);
        assert_eq!(SectionId::parse("7"), Some(id));
        for text in ["0", "", " ", "-1", "1.5", "1a", "i"] {
            assert_eq!(SectionId::parse(text), None, "{text:?} was accepted");
        }
    }

    #[test]
    fn a_new_section_measures_its_profile() {
        let section = Section::new(
            SectionId::new(1),
            "Bar".to_owned(),
            Shape::Round,
            dimensions(Shape::Round, &[("d", 0.1)]),
        )
        .expect("a round bar is a section");
        assert_eq!(section.id, SectionId::new(1));
        assert_eq!(section.name, "Bar");
        assert!((section.properties.area - std::f64::consts::PI * 0.0025).abs() < 1e-12);
        assert!((section.properties.j - std::f64::consts::PI * 1e-4 / 32.0).abs() < 1e-15);
        // The profile is printed in millimetres: 0.1 m is 100 mm.
        assert_eq!(section.profile_text(), "round d=100");
    }

    #[test]
    fn renaming_keeps_the_profile_and_its_id() {
        let section = Section::new(
            SectionId::new(3),
            "Bar".to_owned(),
            Shape::Rect,
            dimensions(Shape::Rect, &[("h", 0.2), ("b", 0.1)]),
        )
        .expect("a rectangle is a section");
        let renamed = section.with_name("Beam 3".to_owned());
        assert_eq!(renamed.id, section.id);
        assert_eq!(renamed.name, "Beam 3");
        assert_eq!(renamed.geometry, section.geometry);
        assert_eq!(renamed.properties, section.properties);
        assert!(renamed.is_named("Beam 3"));
        assert!(!renamed.is_named("Beam 4"));
    }

    #[test]
    fn a_stored_outline_is_measured_as_it_is() {
        // A half-metre square stored with a profile that says otherwise: the outline wins,
        // because it is the geometry the document carries.
        let outline = Shape::Rect.build(&dimensions(Shape::Rect, &[("h", 0.5), ("b", 0.5)]));
        let restored = Section::restore(
            SectionId::new(2),
            "Stored".to_owned(),
            Shape::Rect,
            dimensions(Shape::Rect, &[("h", 0.1), ("b", 0.1)]),
            outline,
            None,
            Vec::new(),
        )
        .expect("the stored outline is a section");
        assert!((restored.properties.area - 0.25).abs() < 1e-12);
    }

    #[test]
    fn a_section_without_a_stored_outline_is_rebuilt_from_its_dimensions() {
        let restored = Section::restore(
            SectionId::new(2),
            "Rebuilt".to_owned(),
            Shape::Round,
            dimensions(Shape::Round, &[("d", 0.02)]),
            Contours::of(Vec::new()),
            None,
            Vec::new(),
        )
        .expect("the dimensions describe a section");
        assert!((restored.properties.area - std::f64::consts::PI * 1e-4).abs() < 1e-12);
    }

    #[test]
    fn an_outline_that_encloses_nothing_is_refused() {
        // A single straight edge closes on itself but encloses no area.
        let mut outline = crate::model::section::contour::Outline::new(bevy::math::DVec2::ZERO);
        outline.line(bevy::math::DVec2::new(1.0, 0.0));
        outline.line(bevy::math::DVec2::ZERO);
        let broken = Contours::of(vec![outline.close().expect("the line closes")]);
        let error = Section::restore(
            SectionId::new(1),
            "Broken".to_owned(),
            Shape::Round,
            dimensions(Shape::Round, &[("d", 1.0)]),
            broken,
            None,
            Vec::new(),
        )
        .expect_err("a line is not a section");
        assert!(matches!(error, SectionError::Contour(ContourError::NoArea)));
    }
}
