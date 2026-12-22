//! The material record: what a group's members are made of.
//!
//! A material is the **physical law** of the members of a group
//! ([`super::group::Group::material`]): its strength (yield and tensile), its elastic constants
//! (Young's modulus, Poisson's ratio, shear modulus), its mass (density), its thermal expansion
//! and conductivity and its specific heat capacity - the nine characteristics the solver, the
//! thermal check and the mass summary consume.
//!
//! Like a group and a section, a material is **project** state: it lives in the model, so
//! `io/` saves it with the project document and it is never written to the user settings
//! file, and every change to it is a [`super::ModelEdit`] the undo history can replay.
//!
//! The model stores every characteristic in **SI** (`Pa`, `kg/m³`, `1/K`, `W/(m·K)`,
//! `J/(kg·K)`) like every other number it holds. What the user types - the `material set`
//! command, the fields of the `Materials` tab, the library files - is in the engineering
//! unit [`MaterialField::unit`] names (`GPa`, `MPa`, `1e-6/K`, …), and [`MaterialField::to_si`]
//! / [`MaterialField::to_unit`] are the one place that converts between the two.

use std::fmt;

/// Identifier of a material.
///
/// Like [`super::GroupId`] and [`super::SectionId`], the number is attributed by the model
/// ([`super::Model::next_material_id`]) and is **never reused**: deleting a material leaves
/// its number unused for the rest of the project, so a group can never end up naming a
/// different material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct MaterialId(u64);

impl MaterialId {
    /// The id `value` stands for.
    pub(crate) fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number, exactly as it is typed on the command line.
    pub(crate) fn get(self) -> u64 {
        self.0
    }

    /// Parses the bare integer a command names a material with.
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

impl fmt::Display for MaterialId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// One characteristic a material carries.
///
/// [`Self::ALL`] is the order the `Materials` tab lists the fields in and the order the material
/// library table shows its columns in - yield strength first, then the tensile strength, then
/// the elastic, mass and thermal constants. `material list` prints them in a read-out order of
/// its own (the elastic constants first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MaterialField {
    /// Yield strength, in Pa (typed in MPa).
    Yield,
    /// Tensile (ultimate) strength, in Pa (typed in MPa).
    Tensile,
    /// Young's modulus, in Pa (typed in GPa).
    Young,
    /// Poisson's ratio, dimensionless.
    Poisson,
    /// Shear modulus, in Pa (typed in GPa).
    Shear,
    /// Density, in kg/m³.
    Density,
    /// Coefficient of thermal expansion, in 1/K (typed in 1e-6/K).
    Expansion,
    /// Thermal conductivity, in W/(m·K).
    Conductivity,
    /// Specific heat capacity, in J/(kg·K).
    SpecificHeat,
}

impl MaterialField {
    /// Every characteristic, in the order the fields are listed.
    pub(crate) const ALL: [Self; 9] = [
        Self::Yield,
        Self::Tensile,
        Self::Young,
        Self::Poisson,
        Self::Shear,
        Self::Density,
        Self::Expansion,
        Self::Conductivity,
        Self::SpecificHeat,
    ];

    /// Name used on the command line (`material set young 210`).
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Yield => "yield",
            Self::Tensile => "tensile",
            Self::Young => "young",
            Self::Poisson => "poisson",
            Self::Shear => "shear",
            Self::Density => "density",
            Self::Expansion => "expansion",
            Self::Conductivity => "conductivity",
            Self::SpecificHeat => "specific-heat",
        }
    }

    /// Parses a [`Self::token`], ignoring case.
    pub(crate) fn from_token(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|field| field.token().eq_ignore_ascii_case(text))
    }

    /// The engineering unit the user types and reads the characteristic in.
    ///
    /// A unit symbol is a physical notation, not chrome: it is never translated and it is
    /// the same suffix the library files document.
    pub(crate) fn unit(self) -> &'static str {
        match self {
            Self::Young | Self::Shear => "GPa",
            Self::Poisson => "-",
            Self::Density => "kg/m3",
            Self::Expansion => "1e-6/K",
            Self::Yield | Self::Tensile => "MPa",
            Self::Conductivity => "W/(m.K)",
            Self::SpecificHeat => "J/(kg.K)",
        }
    }

    /// How many SI units one engineering unit is worth.
    fn scale(self) -> f64 {
        match self {
            Self::Young | Self::Shear => 1e9,
            Self::Poisson | Self::Density | Self::Conductivity | Self::SpecificHeat => 1.0,
            Self::Expansion => 1e-6,
            Self::Yield | Self::Tensile => 1e6,
        }
    }

    /// The value in SI, from the value the user typed in [`Self::unit`].
    pub(crate) fn to_si(self, value: f64) -> f64 {
        value * self.scale()
    }

    /// The value in [`Self::unit`], from the SI value the model stores.
    pub(crate) fn to_unit(self, value: f64) -> f64 {
        value / self.scale()
    }
}

impl fmt::Display for MaterialField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.token())
    }
}

/// Why a material record was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum MaterialError {
    /// The material carries no name.
    #[error("a material needs a name")]
    EmptyName,
    /// A characteristic is not a finite number.
    #[error("the {0} of the material is not a finite number")]
    NotFinite(MaterialField),
    /// A characteristic that has to be strictly positive is zero or negative.
    #[error("the {0} of the material must be greater than zero")]
    NotPositive(MaterialField),
    /// A characteristic that may be zero but never negative is negative.
    #[error("the {0} of the material cannot be negative")]
    Negative(MaterialField),
    /// Poisson's ratio lies outside the range a stable elastic material can hold.
    #[error("the Poisson ratio of the material must lie between -1 and 0.5")]
    PoissonOutOfRange,
}

/// One material of the model: a named set of the nine characteristics.
///
/// The name is unique in the model (the `material` commands make it so with
/// [`super::Model::unique_material_name`]), and the record is immutable: a change builds
/// another record, which is what keeps the undo history exact.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Material {
    /// Unique id of the material.
    pub(crate) id: MaterialId,
    /// Name the user gave it - unique in the model.
    pub(crate) name: String,
    /// The standard the material refers to, e.g. `EN 10025-2` or `ASTM A572/A572M`.
    pub(crate) standard: Option<String>,
    /// Young's modulus, in Pa.
    pub(crate) young: f64,
    /// Poisson's ratio, dimensionless.
    pub(crate) poisson: f64,
    /// Shear modulus, in Pa.
    pub(crate) shear: f64,
    /// Density, in kg/m³.
    pub(crate) density: f64,
    /// Coefficient of thermal expansion, in 1/K.
    pub(crate) expansion: f64,
    /// Yield strength, in Pa.
    pub(crate) yield_strength: f64,
    /// Tensile (ultimate) strength, in Pa.
    pub(crate) tensile_strength: f64,
    /// Thermal conductivity, in W/(m·K).
    pub(crate) conductivity: f64,
    /// Specific heat capacity, in J/(kg·K).
    pub(crate) specific_heat: f64,
}

impl Material {
    /// A material `id` named `name`, every characteristic at zero and no standard.
    ///
    /// The blank record a custom material starts from: the user fills the fields in, and
    /// [`Self::validated`] refuses it until the ones a material needs are greater than zero.
    pub(crate) fn new(id: MaterialId, name: String) -> Self {
        Self {
            id,
            name,
            standard: None,
            young: 0.0,
            poisson: 0.0,
            shear: 0.0,
            density: 0.0,
            expansion: 0.0,
            yield_strength: 0.0,
            tensile_strength: 0.0,
            conductivity: 0.0,
            specific_heat: 0.0,
        }
    }

    /// The same material, named `name`.
    pub(crate) fn with_name(&self, name: String) -> Self {
        Self {
            name,
            ..self.clone()
        }
    }

    /// The same material, referring to `standard` (or to none, when it is `None`).
    pub(crate) fn with_standard(&self, standard: Option<String>) -> Self {
        Self {
            standard,
            ..self.clone()
        }
    }

    /// The same material with `field` set to `value`, in SI.
    pub(crate) fn with_field(&self, field: MaterialField, value: f64) -> Self {
        let mut next = self.clone();
        match field {
            MaterialField::Young => next.young = value,
            MaterialField::Poisson => next.poisson = value,
            MaterialField::Shear => next.shear = value,
            MaterialField::Density => next.density = value,
            MaterialField::Expansion => next.expansion = value,
            MaterialField::Yield => next.yield_strength = value,
            MaterialField::Tensile => next.tensile_strength = value,
            MaterialField::Conductivity => next.conductivity = value,
            MaterialField::SpecificHeat => next.specific_heat = value,
        }
        next
    }

    /// The characteristic `field`, in SI.
    pub(crate) fn value(&self, field: MaterialField) -> f64 {
        match field {
            MaterialField::Young => self.young,
            MaterialField::Poisson => self.poisson,
            MaterialField::Shear => self.shear,
            MaterialField::Density => self.density,
            MaterialField::Expansion => self.expansion,
            MaterialField::Yield => self.yield_strength,
            MaterialField::Tensile => self.tensile_strength,
            MaterialField::Conductivity => self.conductivity,
            MaterialField::SpecificHeat => self.specific_heat,
        }
    }

    /// Whether the material is named `name`.
    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.name == name
    }

    /// Checks that the record describes a material a solver can use.
    ///
    /// Every characteristic must be a finite number; Young's modulus, the shear modulus, the
    /// density and the specific heat must be greater than zero; the yield strength, the tensile
    /// strength and the thermal conductivity may be zero but not negative; Poisson's ratio must
    /// lie strictly between `-1` and `0.5`; the expansion coefficient may be negative.
    ///
    /// # Errors
    ///
    /// [`MaterialError`] naming the first characteristic that fails its rule, or
    /// [`MaterialError::EmptyName`] for a blank name.
    pub(crate) fn validated(&self) -> Result<(), MaterialError> {
        if self.name.trim().is_empty() {
            return Err(MaterialError::EmptyName);
        }
        for field in MaterialField::ALL {
            let value = self.value(field);
            if !value.is_finite() {
                return Err(MaterialError::NotFinite(field));
            }
        }
        for field in [
            MaterialField::Young,
            MaterialField::Shear,
            MaterialField::Density,
            MaterialField::SpecificHeat,
        ] {
            if self.value(field) <= 0.0 {
                return Err(MaterialError::NotPositive(field));
            }
        }
        for field in [
            MaterialField::Yield,
            MaterialField::Tensile,
            MaterialField::Conductivity,
        ] {
            if self.value(field) < 0.0 {
                return Err(MaterialError::Negative(field));
            }
        }
        if self.poisson <= -1.0 || self.poisson >= 0.5 {
            return Err(MaterialError::PoissonOutOfRange);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid steel-like material for the tests.
    fn steel(id: u64) -> Material {
        Material::new(MaterialId::new(id), "S235".to_owned())
            .with_standard(Some("EN 10025-2".to_owned()))
            .with_field(MaterialField::Young, 210e9)
            .with_field(MaterialField::Poisson, 0.3)
            .with_field(MaterialField::Shear, 81e9)
            .with_field(MaterialField::Density, 7850.0)
            .with_field(MaterialField::Expansion, 12e-6)
            .with_field(MaterialField::Yield, 235e6)
            .with_field(MaterialField::Tensile, 360e6)
            .with_field(MaterialField::Conductivity, 50.0)
            .with_field(MaterialField::SpecificHeat, 450.0)
    }

    #[test]
    fn an_id_is_the_bare_integer_the_command_line_uses() {
        let id = MaterialId::new(12);
        assert_eq!(id.to_string(), "12");
        assert_eq!(id.get(), 12);
        assert_eq!(MaterialId::parse("12"), Some(id));
        assert_eq!(MaterialId::parse(" 4 "), Some(MaterialId::new(4)));
        for text in ["0", "", " ", "-1", "1.5", "1a", "steel", "1 2"] {
            assert_eq!(MaterialId::parse(text), None, "{text:?} was accepted");
        }
    }

    #[test]
    fn a_material_holds_its_name_its_standard_and_its_nine_fields() {
        let material = steel(1);
        assert_eq!(material.id, MaterialId::new(1));
        assert_eq!(material.name, "S235");
        assert_eq!(material.standard.as_deref(), Some("EN 10025-2"));
        assert!(material.is_named("S235"));
        assert!(!material.is_named("s235"));
        for field in MaterialField::ALL {
            assert_eq!(material.value(field), steel(1).value(field));
        }
        assert_eq!(material.value(MaterialField::Young), 210e9);
        assert_eq!(material.value(MaterialField::Yield), 235e6);
        assert_eq!(material.value(MaterialField::Tensile), 360e6);
        assert_eq!(material.validated(), Ok(()));
    }

    #[test]
    fn the_yield_strength_is_the_first_characteristic_and_the_tensile_strength_follows() {
        assert_eq!(
            MaterialField::ALL.map(MaterialField::token),
            [
                "yield",
                "tensile",
                "young",
                "poisson",
                "shear",
                "density",
                "expansion",
                "conductivity",
                "specific-heat",
            ]
        );
    }

    #[test]
    fn a_rename_or_a_new_standard_keeps_the_identity() {
        let material = steel(3);
        let renamed = material.with_name("S355".to_owned());
        assert_eq!(renamed.id, material.id);
        assert_eq!(renamed.name, "S355");
        assert_eq!(renamed.young, material.young);
        let plain = renamed.with_standard(None);
        assert_eq!(plain.standard, None);
        assert_eq!(plain.name, "S355");
    }

    #[test]
    fn a_blank_material_is_refused_until_its_fields_are_filled() {
        let blank = Material::new(MaterialId::new(2), "New Material".to_owned());
        assert_eq!(
            blank.validated(),
            Err(MaterialError::NotPositive(MaterialField::Young))
        );
        let filled = steel(2);
        assert_eq!(filled.validated(), Ok(()));
        // No name is no material, whatever the numbers say.
        let nameless = filled.with_name("  ".to_owned());
        assert_eq!(nameless.validated(), Err(MaterialError::EmptyName));
    }

    #[test]
    fn every_characteristic_is_checked_against_its_rule() {
        let base = steel(1);
        assert_eq!(
            base.with_field(MaterialField::Shear, 0.0).validated(),
            Err(MaterialError::NotPositive(MaterialField::Shear))
        );
        assert_eq!(
            base.with_field(MaterialField::Density, -1.0).validated(),
            Err(MaterialError::NotPositive(MaterialField::Density))
        );
        assert_eq!(
            base.with_field(MaterialField::SpecificHeat, f64::NAN)
                .validated(),
            Err(MaterialError::NotFinite(MaterialField::SpecificHeat))
        );
        assert_eq!(
            base.with_field(MaterialField::Yield, -1.0).validated(),
            Err(MaterialError::Negative(MaterialField::Yield))
        );
        assert_eq!(
            base.with_field(MaterialField::Tensile, -1.0).validated(),
            Err(MaterialError::Negative(MaterialField::Tensile))
        );
        assert_eq!(
            base.with_field(MaterialField::Conductivity, -1.0)
                .validated(),
            Err(MaterialError::Negative(MaterialField::Conductivity))
        );
        assert_eq!(
            base.with_field(MaterialField::Poisson, 0.5).validated(),
            Err(MaterialError::PoissonOutOfRange)
        );
        assert_eq!(
            base.with_field(MaterialField::Poisson, -1.0).validated(),
            Err(MaterialError::PoissonOutOfRange)
        );
        // A zero yield strength and a negative expansion coefficient are legitimate.
        assert_eq!(
            base.with_field(MaterialField::Yield, 0.0)
                .with_field(MaterialField::Expansion, -5e-6)
                .validated(),
            Ok(())
        );
    }

    #[test]
    fn the_engineering_unit_of_each_field_round_trips_through_si() {
        let cases = [
            (MaterialField::Young, 210.0, 210e9),
            (MaterialField::Poisson, 0.3, 0.3),
            (MaterialField::Shear, 81.0, 81e9),
            (MaterialField::Density, 7850.0, 7850.0),
            (MaterialField::Expansion, 12.0, 12e-6),
            (MaterialField::Yield, 235.0, 235e6),
            (MaterialField::Tensile, 360.0, 360e6),
            (MaterialField::Conductivity, 50.0, 50.0),
            (MaterialField::SpecificHeat, 450.0, 450.0),
        ];
        for (field, typed, si) in cases {
            assert!(
                (field.to_si(typed) - si).abs() <= si.abs() * 1e-9,
                "{field} to_si({typed}) = {}",
                field.to_si(typed)
            );
            assert!(
                (field.to_unit(si) - typed).abs() <= typed.abs() * 1e-9,
                "{field} to_unit({si}) = {}",
                field.to_unit(si)
            );
        }
    }

    #[test]
    fn the_field_tokens_round_trip_and_are_listed_in_order() {
        for field in MaterialField::ALL {
            assert_eq!(MaterialField::from_token(field.token()), Some(field));
            assert_eq!(field.to_string(), field.token());
        }
        assert_eq!(
            MaterialField::from_token("SPECIFIC-HEAT"),
            Some(MaterialField::SpecificHeat)
        );
        assert_eq!(MaterialField::from_token("youngs"), None);
        assert_eq!(
            MaterialField::ALL.map(MaterialField::token),
            [
                "yield",
                "tensile",
                "young",
                "poisson",
                "shear",
                "density",
                "expansion",
                "conductivity",
                "specific-heat",
            ]
        );
    }
}
