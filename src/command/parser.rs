//! Command-line tokenizer plus the color syntax the color commands share.
//!
//! The syntax is deliberately tiny: whitespace separates tokens, double quotes
//! keep a token together, and every color is written as `#rrggbb`. Everything a
//! command does with its arguments is plain `String` handling, so the whole
//! module is testable without an egui context or a Bevy app.

use bevy_egui::egui::Color32;

use crate::app::settings::{format_hex, parse_hex};

use super::CommandError;

/// A parsed command line: the verb plus its already-split arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invocation {
    /// First token, lowercased: `console`, `colors`, ...
    verb: String,
    /// Everything after the verb, verbatim.
    args: Vec<String>,
}

impl Invocation {
    /// The command name, already lowercased.
    pub(crate) fn verb(&self) -> &str {
        &self.verb
    }

    /// The arguments that follow the command name.
    pub(crate) fn args(&self) -> &[String] {
        &self.args
    }
}

/// Splits `line` into a verb and its arguments.
///
/// Returns `Ok(None)` for a blank line, and an error for an unterminated quote.
pub(crate) fn parse_line(line: &str) -> Result<Option<Invocation>, CommandError> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    // Distinguishes "no token yet" from "an empty quoted token".
    let mut started = false;

    for character in line.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    tokens.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }

    if quoted {
        return Err(CommandError::Parse("unterminated quote".to_owned()));
    }
    if started {
        tokens.push(current);
    }

    let mut tokens = tokens.into_iter();
    let Some(verb) = tokens.next() else {
        return Ok(None);
    };
    Ok(Some(Invocation {
        verb: verb.to_lowercase(),
        args: tokens.collect(),
    }))
}

/// Parses a `#rrggbb` color; the leading `#` is optional.
///
/// The syntax itself belongs to [`crate::app::settings`], which is also what the
/// `settings.toml` file is read and written with, so both accept one color format.
pub(crate) fn parse_color(text: &str) -> Result<Color32, CommandError> {
    parse_hex(text).ok_or_else(|| CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a #rrggbb color",
    })
}

/// Formats a color as `#rrggbb`, the syntax [`parse_color`] accepts.
pub(crate) fn format_color(color: Color32) -> String {
    format_hex(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_verb_from_its_arguments() {
        let invocation = parse_line("console dock left").unwrap().unwrap();
        assert_eq!(invocation.verb(), "console");
        assert_eq!(invocation.args(), ["dock", "left"]);
    }

    #[test]
    fn lowercases_the_verb_but_not_the_arguments() {
        let invocation = parse_line("COLORS SET console #101014 #E0E0E0")
            .unwrap()
            .unwrap();
        assert_eq!(invocation.verb(), "colors");
        assert_eq!(invocation.args(), ["SET", "console", "#101014", "#E0E0E0"]);
    }

    #[test]
    fn collapses_repeated_whitespace() {
        let invocation = parse_line("  echo \t  spaced   out  ").unwrap().unwrap();
        assert_eq!(invocation.args(), ["spaced", "out"]);
    }

    #[test]
    fn keeps_quoted_arguments_together() {
        let invocation = parse_line(r#"echo "hello  world" tail"#).unwrap().unwrap();
        assert_eq!(invocation.args(), ["hello  world", "tail"]);
    }

    #[test]
    fn keeps_empty_quoted_arguments() {
        let invocation = parse_line(r#"echo """#).unwrap().unwrap();
        assert_eq!(invocation.args(), [""]);
    }

    #[test]
    fn rejects_an_unterminated_quote() {
        let error = parse_line(r#"echo "unfinished"#).unwrap_err();
        assert!(error.to_string().contains("unterminated"));
    }

    #[test]
    fn blank_input_yields_no_invocation() {
        assert_eq!(parse_line(""), Ok(None));
        assert_eq!(parse_line("   \t "), Ok(None));
    }

    #[test]
    fn parses_colors_with_and_without_the_hash() {
        let expected = Color32::from_rgb(0x12, 0xAB, 0xEF);
        assert_eq!(parse_color("#12abEF").unwrap(), expected);
        assert_eq!(parse_color("12ABEF").unwrap(), expected);
    }

    #[test]
    fn rejects_malformed_colors() {
        for text in ["#12345", "#1234567", "#GGGGGG", "#12 456", "blue"] {
            let error = parse_color(text).unwrap_err();
            assert!(
                error.to_string().contains("#rrggbb"),
                "{text} produced {error}"
            );
        }
    }

    #[test]
    fn formats_colors_in_the_syntax_it_parses() {
        let color = Color32::from_rgb(0x00, 0x0A, 0xFF);
        assert_eq!(format_color(color), "#000AFF");
        assert_eq!(parse_color(&format_color(color)).unwrap(), color);
    }
}
