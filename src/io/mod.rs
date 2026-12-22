//! CAD exchange: the DXF and DWG reader and writer behind `file import` / `file export`.
//!
//! The command bus owns the flow, so this module is plain functions over
//! [`Model`](crate::model::Model): `file import "<file>"` resolves to
//! `Effect::ImportDrawing`, `dispatch_commands` asks [`import::plan_file`] for the
//! change and applies the resulting `ModelEdit` through the one history entry every
//! model change goes through; `file export "<file>"` is written by [`export::write`]
//! and changes nothing. No systems, no resources, no GUI here.
//!
//! The engine is the `acadrust` crate (MPL-2.0, GPL-3.0 compatible): pure Rust,
//! DXF (ASCII and binary, R12-R2018+) and native binary DWG (R12-R2018+) - the same
//! engine the GPL-3.0 Open CAD Studio uses for its read/write operations.
//!
//! Only what the model represents is exchanged: straight lines, the segments of a
//! polyline (each one a member) and points (each one a node). Layers become the
//! model's groups, whose colour paints the members.
//!
//! The **project document** ([`project`]) is the other side of this module: `file open` /
//! `file save` read and write the model itself, with the project units, the grid's
//! project-level fields and the reserved sections of the features that will consume it.
//!
//! The **user section library** ([`section_file`]) is the third: one `*.toml` per saved beam
//! profile in the user's `sections/` folder, so a section can be reused in another project
//! (`section user`).
//!
//! The **material libraries** ([`material_file`]) are the fourth: the default library shipped
//! with the software (`res/materials/default.toml`, read-only) and the user's own file
//! (`user_settings/materials.toml`), both in the same format (`material load`, `material
//! user`).

mod export;
mod import;
pub(crate) mod material_file;
pub(crate) mod project;
pub(crate) mod section_file;

use std::path::Path;

use thiserror::Error;

use crate::app::settings::LengthUnit;

pub(crate) use export::write;
pub(crate) use import::plan_file;
pub use project::ProjectPlugin;

/// Drawing format of an import or export file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CadFormat {
    /// Drawing exchange format, ASCII or binary.
    Dxf,
    /// Native binary AutoCAD drawing.
    Dwg,
}

impl CadFormat {
    /// Every format, in the order the picker lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Dxf, Self::Dwg];

    /// The file extension the format uses, without the dot.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Dxf => "dxf",
            Self::Dwg => "dwg",
        }
    }

    /// The format's name, as the picker shows it and as the log names it.
    ///
    /// A product name, not a translatable label: `DXF` is `DXF` in every language.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Dxf => "DXF",
            Self::Dwg => "DWG",
        }
    }

    /// The format `path` names, or `None` while its extension is neither `.dxf` nor `.dwg`.
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        Self::ALL
            .into_iter()
            .find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }

    /// The format a command token names (`dxf`, `dwg`, `DXF`, …).
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL
            .into_iter()
            .find(|format| format.extension().eq_ignore_ascii_case(text))
    }
}

impl std::fmt::Display for CadFormat {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.name())
    }
}

/// The drawing release an export is written as.
///
/// Both formats share the same list: DXF and native DWG from R14 to R2018. The
/// `acadrust` writers down-save their document to the release; an older release never
/// carries an entity it cannot hold (the writers convert or omit the newer ones).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum DrawingVersion {
    /// AutoCAD 2018 (DXF AC1032).
    #[default]
    R2018,
    /// AutoCAD 2013 (AC1027).
    R2013,
    /// AutoCAD 2010 (AC1024).
    R2010,
    /// AutoCAD 2007 (AC1021).
    R2007,
    /// AutoCAD 2004 (AC1018).
    R2004,
    /// AutoCAD 2000 (AC1015).
    R2000,
    /// AutoCAD Release 14 (AC1014).
    R14,
}

impl DrawingVersion {
    /// Every release, newest first - the order the menu and the docs list them.
    pub(crate) const ALL: [Self; 7] = [
        Self::R2018,
        Self::R2013,
        Self::R2010,
        Self::R2007,
        Self::R2004,
        Self::R2000,
        Self::R14,
    ];

    /// The release as the command line, the menu and the log name it, e.g. `R14`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::R2018 => "2018",
            Self::R2013 => "2013",
            Self::R2010 => "2010",
            Self::R2007 => "2007",
            Self::R2004 => "2004",
            Self::R2000 => "2000",
            Self::R14 => "R14",
        }
    }

    /// The release a command token names; case-insensitive, so `r14` works too.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL
            .into_iter()
            .find(|version| version.name().eq_ignore_ascii_case(text))
    }

    /// The `acadrust` file version this release is written as.
    pub(crate) fn dxf_version(self) -> acadrust::types::DxfVersion {
        use acadrust::types::DxfVersion;
        match self {
            Self::R2018 => DxfVersion::AC1032,
            Self::R2013 => DxfVersion::AC1027,
            Self::R2010 => DxfVersion::AC1024,
            Self::R2007 => DxfVersion::AC1021,
            Self::R2004 => DxfVersion::AC1018,
            Self::R2000 => DxfVersion::AC1015,
            Self::R14 => DxfVersion::AC1014,
        }
    }
}

impl std::fmt::Display for DrawingVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.name())
    }
}

/// Why a drawing could not be read, written or turned into model changes.
#[derive(Debug, Error)]
pub(crate) enum CadError {
    /// The file name carries neither a `.dxf` nor a `.dwg` extension.
    #[error("the file name needs a .dxf or .dwg extension")]
    UnsupportedFormat,
    /// The drawing holds nothing the model represents.
    #[error("the drawing holds no lines, polylines or points")]
    NothingToImport,
    /// Everything the drawing holds is already in the model.
    #[error("the drawing adds nothing the model does not already hold")]
    NothingNew,
    /// The drawing could not be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// The file that was read.
        path: std::path::PathBuf,
        /// What the reader reported.
        source: acadrust::DxfError,
    },
    /// The drawing could not be written.
    #[error("cannot write {}: {source}", path.display())]
    Write {
        /// The file that was written.
        path: std::path::PathBuf,
        /// What the writer reported.
        source: acadrust::DxfError,
    },
    /// The document could not be assembled from the model.
    #[error("cannot build the drawing: {0}")]
    Build(acadrust::DxfError),
}

/// Metres per drawing unit for an AutoCAD `$INSUNITS` code.
///
/// Codes 1 to 24 are the ones AutoCAD defines; 0 is *unitless* and unknown codes
/// have no factor, so both answer `None` and the caller falls back to the project
/// length unit.
pub(crate) fn insunits_metres(code: i16) -> Option<f64> {
    // The US survey units are defined by their exact ratio to the international
    // foot, so they are written as the ratio instead of a rounded decimal.
    const SURVEY_FOOT: f64 = 1200.0 / 3937.0;
    let metres = match code {
        1 => 0.0254,                    // inch
        2 => 0.3048,                    // foot
        3 => 1_609.344,                 // mile
        4 => 0.001,                     // millimetre
        5 => 0.01,                      // centimetre
        6 => 1.0,                       // metre
        7 => 1_000.0,                   // kilometre
        8 => 0.0254e-6,                 // microinch
        9 => 0.0254e-3,                 // mil
        10 => 0.9144,                   // yard
        11 => 1e-10,                    // angstrom
        12 => 1e-9,                     // nanometre
        13 => 1e-6,                     // micron
        14 => 0.1,                      // decimetre
        15 => 10.0,                     // decametre
        16 => 100.0,                    // hectometre
        17 => 1e9,                      // gigametre
        18 => 1.495_978_707e11,         // astronomical unit
        19 => 9.460_730_472_580_8e15,   // light year
        20 => 3.085_677_581_491_367e16, // parsec
        21 => SURVEY_FOOT,              // US survey foot
        22 => SURVEY_FOOT / 12.0,       // US survey inch
        23 => SURVEY_FOOT * 3.0,        // US survey yard
        24 => SURVEY_FOOT * 5_280.0,    // US survey mile
        _ => return None,
    };
    Some(metres)
}

/// The `$INSUNITS` code of a project length unit.
///
/// `export` writes its coordinates in the project unit, so the drawing says what
/// they mean: 4 millimetres, 5 centimetres, 6 metres.
pub(crate) fn insunits_code(unit: LengthUnit) -> i16 {
    match unit {
        LengthUnit::Millimeter => 4,
        LengthUnit::Centimeter => 5,
        LengthUnit::Meter => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_format_is_named_by_its_extension() {
        assert_eq!(
            CadFormat::from_path(Path::new("plan.dxf")),
            Some(CadFormat::Dxf)
        );
        assert_eq!(
            CadFormat::from_path(Path::new("Plan.DWG")),
            Some(CadFormat::Dwg)
        );
        assert_eq!(
            CadFormat::from_path(Path::new(r"C:\jobs\plan.DXF")),
            Some(CadFormat::Dxf)
        );
        for name in ["plan.txt", "plan", "plan.dwg.bak", "plan.dxfz"] {
            assert_eq!(CadFormat::from_path(Path::new(name)), None, "{name}");
        }
        assert_eq!(CadFormat::Dxf.extension(), "dxf");
        assert_eq!(CadFormat::Dwg.name(), "DWG");
        assert_eq!(CadFormat::ALL.len(), 2);
    }

    #[test]
    fn the_unit_codes_cover_the_metric_and_imperial_units() {
        assert_eq!(insunits_metres(4), Some(0.001));
        assert_eq!(insunits_metres(5), Some(0.01));
        assert_eq!(insunits_metres(6), Some(1.0));
        assert_eq!(insunits_metres(1), Some(0.0254));
        // Unitless and unknown codes have no factor: the caller uses the project unit.
        assert_eq!(insunits_metres(0), None);
        assert_eq!(insunits_metres(99), None);
        // The survey foot is the exact 1200/3937 ratio.
        let survey = insunits_metres(21).expect("the survey foot has a factor");
        assert!((survey - 0.304_800_609_6).abs() < 1e-9);

        assert_eq!(insunits_code(LengthUnit::Millimeter), 4);
        assert_eq!(insunits_code(LengthUnit::Centimeter), 5);
        assert_eq!(insunits_code(LengthUnit::Meter), 6);
    }

    #[test]
    fn every_export_release_has_a_name_a_token_and_a_file_version() {
        assert_eq!(DrawingVersion::default(), DrawingVersion::R2018);
        let names: Vec<&str> = DrawingVersion::ALL
            .iter()
            .map(|version| version.name())
            .collect();
        assert_eq!(
            names,
            ["2018", "2013", "2010", "2007", "2004", "2000", "R14"]
        );

        for version in DrawingVersion::ALL {
            assert_eq!(DrawingVersion::parse(version.name()), Some(version));
            assert_eq!(
                DrawingVersion::parse(&version.name().to_lowercase()),
                Some(version),
                "{}",
                version.name()
            );
        }
        // R14 is typed as `r14` or `R14`; a release that does not exist is refused.
        assert_eq!(DrawingVersion::parse("r14"), Some(DrawingVersion::R14));
        assert_eq!(DrawingVersion::parse("2015"), None);
        assert_eq!(DrawingVersion::parse(""), None);

        assert_eq!(
            DrawingVersion::R2018.dxf_version(),
            acadrust::types::DxfVersion::AC1032
        );
        assert_eq!(
            DrawingVersion::R14.dxf_version(),
            acadrust::types::DxfVersion::AC1014
        );
        // The format tokens the menu and the command line use.
        assert_eq!(CadFormat::parse("dxf"), Some(CadFormat::Dxf));
        assert_eq!(CadFormat::parse("DWG"), Some(CadFormat::Dwg));
        assert_eq!(CadFormat::parse("pdf"), None);
    }
}
