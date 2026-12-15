//! Lengths and angles where the model meets the user.
//!
//! The model stores SI metres (`f64`); the project's [`LengthUnit`] only decides how
//! a length is typed on the command line, printed in the console and shown in the
//! tool bar. Both boundaries go through this module, so the command that creates a
//! node from the 3D view and the one typed into the prompt cannot disagree about
//! what `100` means in a project measured in millimetres.
//!
//! Angles work the same way: the model keeps **radians** (a beam's orientation), and
//! [`AngleUnit`] only decides how the value is typed and printed.
//!
//! Nothing here is state: a unit is passed in, a number comes out.

use crate::app::settings::{AngleUnit, LengthUnit};

/// How many metres one `unit` is.
///
/// The factors are exact powers of ten, so a value converted to metres and back is
/// the value the user typed.
const fn metres_per(unit: LengthUnit) -> f64 {
    match unit {
        LengthUnit::Meter => 1.0,
        LengthUnit::Centimeter => 0.01,
        LengthUnit::Millimeter => 0.001,
    }
}

/// The unit a **section profile's dimensions** are written in - always millimetres.
///
/// A steel profile is described in millimetres (`IPE 200` is `h=200`, `b=100`, `tw=5.6`),
/// whatever the project length unit is, so `section add …` and the Section dialog read and
/// print the dimensions in mm and the model still stores SI metres underneath. The project
/// document keeps SI too (see `docs/project-file.md`); only this interface is fixed.
pub(crate) const SECTION_UNIT: LengthUnit = LengthUnit::Millimeter;

/// The length `value`, given in `unit`, in metres.
pub(crate) fn to_metres(unit: LengthUnit, value: f64) -> f64 {
    value * metres_per(unit)
}

/// The length `metres`, expressed in `unit`.
pub(crate) fn from_metres(unit: LengthUnit, metres: f64) -> f64 {
    metres / metres_per(unit)
}

/// Parses a length typed in `unit` and returns it in metres.
///
/// Returns `None` for anything that is not a finite number, so the command that
/// asked can report `invalid value` instead of storing a `NaN` coordinate.
pub(crate) fn parse_length(unit: LengthUnit, text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then(|| to_metres(unit, value))
}

/// Formats the length `metres` for a user of `unit`.
pub(crate) fn format_length(unit: LengthUnit, metres: f64) -> String {
    format_number(from_metres(unit, metres))
}

/// How close two angles have to be to count as the same one, in radians.
///
/// A value converted to the project angle unit and back can move the last bit of the `f64`,
/// so an operation that must be a no-op - accepting an untouched dialog, or filling a
/// selection with an angle a member already has - compares with this tolerance instead of
/// `==`.
pub(crate) const SAME_ANGLE: f64 = 1e-9;

/// How many radians one `unit` is.
///
/// A degree is the only conversion, and it is not a power of ten: a value converted to
/// radians and back keeps its printed form to the precision [`format_number`] shows.
const fn radians_per(unit: AngleUnit) -> f64 {
    match unit {
        AngleUnit::Radian => 1.0,
        AngleUnit::Degree => std::f64::consts::PI / 180.0,
    }
}

/// The angle `value`, given in `unit`, in radians.
pub(crate) fn to_radians(unit: AngleUnit, value: f64) -> f64 {
    value * radians_per(unit)
}

/// The angle `radians`, expressed in `unit`.
pub(crate) fn from_radians(unit: AngleUnit, radians: f64) -> f64 {
    radians / radians_per(unit)
}

/// Parses an angle typed in `unit` and returns it in radians.
///
/// Returns `None` for anything that is not a finite number, so the command that asked
/// can report `invalid value` instead of storing a `NaN` orientation.
pub(crate) fn parse_angle(unit: AngleUnit, text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then(|| to_radians(unit, value))
}

/// Formats the angle `radians` for a user of `unit`.
pub(crate) fn format_angle(unit: AngleUnit, radians: f64) -> String {
    format_number(from_radians(unit, radians))
}

/// Formats `value` the way coordinates read: at most six decimals, no trailing
/// zeros, and never `-0`.
pub(crate) fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let mut text = format!("{value:.6}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if text.is_empty() || text == "-0" {
        "0".to_owned()
    } else {
        text
    }
}

/// Formats `value` rounded to **two decimals**, with a `,` every three digits of the integer
/// part, e.g. `1,234.57`.
///
/// What the `Section Properties` frame reads: a fixed two-decimal read-out so a column of numbers
/// lines up, and a thousand separator so a moment in `mm4` stays countable. A value that is not a
/// finite number reads `0.00`, and a value that rounds to zero never prints a minus sign.
pub(crate) fn format_grouped(value: f64) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    let rounded = (value * 1e2).round() / 1e2;
    let text = format!("{:.2}", rounded.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if rounded < 0.0 { "-" } else { "" };
    format!("{sign}{grouped}.{fraction}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unit_converts_to_metres_and_back() {
        for (unit, metres) in [
            (LengthUnit::Meter, 2.5),
            (LengthUnit::Centimeter, 0.025),
            (LengthUnit::Millimeter, 0.0025),
        ] {
            let typed = from_metres(unit, metres);
            assert!((to_metres(unit, typed) - metres).abs() < 1e-12, "{unit:?}");
        }
        // The symbol the user picks is the factor the model applies.
        assert_eq!(to_metres(LengthUnit::Meter, 1.5), 1.5);
        assert_eq!(to_metres(LengthUnit::Centimeter, 100.0), 1.0);
        assert_eq!(to_metres(LengthUnit::Millimeter, 250.0), 0.25);
    }

    #[test]
    fn a_length_is_typed_in_the_project_unit() {
        assert_eq!(parse_length(LengthUnit::Centimeter, "100"), Some(1.0));
        assert_eq!(parse_length(LengthUnit::Meter, "-2.5"), Some(-2.5));
        assert_eq!(parse_length(LengthUnit::Meter, " 3 "), Some(3.0));
    }

    #[test]
    fn a_length_that_is_not_a_number_is_rejected() {
        for text in ["", " ", "abc", "1m", "NaN", "inf", "1,5"] {
            assert_eq!(parse_length(LengthUnit::Meter, text), None, "{text:?}");
        }
    }

    #[test]
    fn a_length_reads_in_the_project_unit() {
        assert_eq!(format_length(LengthUnit::Meter, 1.0), "1");
        assert_eq!(format_length(LengthUnit::Centimeter, 1.0), "100");
        assert_eq!(format_length(LengthUnit::Millimeter, 1.0), "1000");
        assert_eq!(format_length(LengthUnit::Meter, -0.5), "-0.5");
    }

    #[test]
    fn numbers_lose_their_trailing_zeros() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(1.0), "1");
        assert_eq!(format_number(1.50), "1.5");
        assert_eq!(format_number(1.234_567_8), "1.234568");
        assert_eq!(format_number(-2.25), "-2.25");
        // A value the formatter cannot show stays readable instead of printing `NaN`.
        assert_eq!(format_number(f64::NAN), "0");
        assert_eq!(format_number(f64::INFINITY), "0");
    }

    #[test]
    fn a_grouped_number_keeps_two_decimals_and_a_thousand_separator() {
        assert_eq!(format_grouped(0.0), "0.00");
        assert_eq!(format_grouped(-0.0), "0.00");
        assert_eq!(format_grouped(5.0), "5.00");
        assert_eq!(format_grouped(1.234), "1.23");
        assert_eq!(format_grouped(1.236), "1.24");
        assert_eq!(format_grouped(999.0), "999.00");
        // Rounding can carry into the next thousand - and the carry is grouped too.
        assert_eq!(format_grouped(999.999), "1,000.00");
        assert_eq!(format_grouped(1234.5678), "1,234.57");
        assert_eq!(format_grouped(-1234.5678), "-1,234.57");
        assert_eq!(format_grouped(1234567.891), "1,234,567.89");
        assert_eq!(format_grouped(1234567890.0), "1,234,567,890.00");
        // A value that rounds to zero does not print a minus sign, and no NaN leaks out.
        assert_eq!(format_grouped(-0.004), "0.00");
        assert_eq!(format_grouped(f64::NAN), "0.00");
        assert_eq!(format_grouped(f64::INFINITY), "0.00");
    }

    #[test]
    fn formatting_is_the_inverse_of_parsing() {
        for unit in LengthUnit::ALL {
            for metres in [0.0, 1.0, -3.25, 0.125] {
                let text = format_length(unit, metres);
                let parsed = parse_length(unit, &text).expect("the formatter wrote a number");
                assert!(
                    (parsed - metres).abs() < 1e-9,
                    "{unit:?} {metres} -> {text}"
                );
            }
        }
    }

    #[test]
    fn an_angle_is_stored_in_radians_and_read_in_the_project_unit() {
        // A quarter turn is `pi / 2` radians or `90` degrees, whichever the project shows.
        assert!((to_radians(AngleUnit::Degree, 90.0) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((from_radians(AngleUnit::Degree, std::f64::consts::FRAC_PI_2) - 90.0).abs() < 1e-9);
        assert_eq!(to_radians(AngleUnit::Radian, 0.5), 0.5);
        assert_eq!(from_radians(AngleUnit::Radian, 0.5), 0.5);
    }

    #[test]
    fn an_angle_is_typed_in_the_project_unit() {
        assert_eq!(parse_angle(AngleUnit::Radian, "0.25"), Some(0.25));
        assert_eq!(
            parse_angle(AngleUnit::Degree, " 90 "),
            Some(std::f64::consts::FRAC_PI_2)
        );
        for text in ["", "deg", "NaN", "inf"] {
            assert_eq!(parse_angle(AngleUnit::Degree, text), None, "{text:?}");
        }
        assert_eq!(format_angle(AngleUnit::Radian, 0.5), "0.5");
        assert_eq!(
            format_angle(AngleUnit::Degree, std::f64::consts::FRAC_PI_2),
            "90"
        );
    }
}
