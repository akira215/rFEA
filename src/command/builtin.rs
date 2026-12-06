//! The built-in commands.
//!
//! Every command is a plain function over the parsed arguments and the
//! [`CommandContext`] snapshot: nothing here touches a Bevy resource, which keeps
//! the whole command set unit-testable.

use super::parser::parse_color;
use super::registry::{CommandContext, CommandOutcome, CommandSpec};
use super::{CommandError, Effect};
use crate::app::settings::{
    BackgroundMode, BackgroundTheme, DockSide, GradientDirection, GuiColors,
};

/// Usage line of the `colors` command, also used by its sub-command errors.
const COLORS_USAGE: &str = "colors [set background solid <#rrggbb> | \
                            set background gradient <#start> <#end> [<direction>] | \
                            set console <#background> <#text> | reset]";

/// Usage line of the `console` command.
const CONSOLE_USAGE: &str = "console <show|hide|toggle|dock <side>|size <points>|focus>";

/// Every built-in command, in the order `help` lists them.
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "help",
            usage: "help [command]",
            summary: "Open the command reference dialog, or describe one command.",
            run: help,
        },
        CommandSpec {
            name: "echo",
            usage: "echo <text...>",
            summary: "Print the given text.",
            run: echo,
        },
        CommandSpec {
            name: "clear",
            usage: "clear",
            summary: "Empty the console log.",
            run: clear,
        },
        CommandSpec {
            name: "console",
            usage: CONSOLE_USAGE,
            summary: "Show, hide, dock, resize or focus the console.",
            run: console,
        },
        CommandSpec {
            name: "colors",
            usage: COLORS_USAGE,
            summary: "Print or change the GUI and console colors.",
            run: colors,
        },
        CommandSpec {
            name: "gui",
            usage: "gui colors",
            summary: "Open the GUI Colors dialog.",
            run: gui,
        },
        CommandSpec {
            name: "view",
            usage: "view reset",
            summary: "Put the camera back to its starting pose.",
            run: view,
        },
        CommandSpec {
            name: "quit",
            usage: "quit",
            summary: "Close the application.",
            run: quit,
        },
    ]
}

/// The usage error for a command that received the wrong arguments.
fn usage(usage_line: &'static str) -> CommandError {
    CommandError::Usage { usage: usage_line }
}

/// Rejects trailing arguments a command has no use for.
fn no_more_args(args: &[String], usage_line: &'static str) -> Result<(), CommandError> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(usage(usage_line))
    }
}

/// Parses a positive, finite size in egui points.
fn parse_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a positive size in points",
    };
    match text.parse::<f32>() {
        Ok(points) if points.is_finite() && points > 0.0 => Ok(points),
        _ => Err(invalid()),
    }
}

/// Prints `colors` as the commands that would set them again.
fn describe(colors: GuiColors) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::color_commands(colors) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `help [command]`: opens the command reference, or describes one command.
///
/// The full list belongs to the Command Reference dialog, not to the log: a
/// listing of every verb would push the session history out of the console.
fn help(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(name) = args.first() else {
        // The count is the only listing detail the log gets: it confirms the
        // dialog is not empty without pushing the history out of the console.
        let count = context.registry.specs().len();
        let confirmation = format!("opened the command reference ({count} commands)");
        return Ok(CommandOutcome::text(confirmation).effect(Effect::OpenHelpDialog));
    };

    no_more_args(&args[1..], "help [command]")?;
    let spec = context
        .registry
        .find(&name.to_lowercase())
        .ok_or_else(|| CommandError::Unknown { name: name.clone() })?;
    Ok(CommandOutcome::text(format!(
        "{} - {}",
        spec.usage, spec.summary
    )))
}

/// `echo <text...>`: prints its arguments separated by single spaces.
fn echo(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    Ok(CommandOutcome::text(args.join(" ")))
}

/// `clear`: drops every line of the log.
fn clear(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, "clear")?;
    Ok(CommandOutcome::default().effect(Effect::ClearLog))
}

/// `console <show|hide|toggle|dock <side>|size <points>|focus>`.
fn console(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(usage(CONSOLE_USAGE));
    };
    let rest = &args[1..];
    let mut layout = context.console;

    match subcommand {
        "show" | "hide" | "toggle" => {
            no_more_args(rest, CONSOLE_USAGE)?;
            layout.visible = match subcommand {
                "show" => true,
                "hide" => false,
                _ => !layout.visible,
            };
            let state = if layout.visible { "visible" } else { "hidden" };
            Ok(CommandOutcome::text(format!("console {state}")).effect(Effect::Console(layout)))
        }
        "dock" => {
            let [side] = rest else {
                return Err(usage(CONSOLE_USAGE));
            };
            let dock = DockSide::from_name(side).ok_or_else(|| CommandError::InvalidValue {
                value: side.clone(),
                expected: "bottom, top, left or right",
            })?;
            // Docking a hidden console without showing it would look like the
            // command did nothing.
            layout.dock = dock;
            layout.visible = true;
            Ok(
                CommandOutcome::text(format!("console docked {}", dock.name()))
                    .effect(Effect::Console(layout)),
            )
        }
        "size" => {
            let [size] = rest else {
                return Err(usage(CONSOLE_USAGE));
            };
            layout.size = parse_size(size)?;
            Ok(
                CommandOutcome::text(format!("console size {} points", layout.size))
                    .effect(Effect::Console(layout)),
            )
        }
        "focus" => {
            no_more_args(rest, CONSOLE_USAGE)?;
            Ok(CommandOutcome::default().effect(Effect::FocusConsole))
        }
        _ => Err(usage(CONSOLE_USAGE)),
    }
}

/// `colors [set …|reset]`: prints or changes the GUI and console colors.
fn colors(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe(context.colors));
    };

    if subcommand.eq_ignore_ascii_case("reset") {
        no_more_args(&args[1..], COLORS_USAGE)?;
        let defaults = GuiColors::default();
        let mut outcome = describe(defaults);
        outcome.lines.insert(0, "colors reset".to_owned());
        return Ok(outcome.effect(Effect::Colors(defaults)));
    }

    if !subcommand.eq_ignore_ascii_case("set") {
        return Err(usage(COLORS_USAGE));
    }
    let Some(target) = args.get(1) else {
        return Err(usage(COLORS_USAGE));
    };
    let rest = &args[2..];
    let mut colors = context.colors;

    match target.as_str() {
        "background" => set_background(&mut colors.background, rest)?,
        "console" => {
            let [background, text] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.console.background = parse_color(background)?;
            colors.console.text = parse_color(text)?;
        }
        _ => return Err(usage(COLORS_USAGE)),
    }

    Ok(describe(colors).effect(Effect::Colors(colors)))
}

/// Applies `set background …` to `background`.
fn set_background(background: &mut BackgroundTheme, args: &[String]) -> Result<(), CommandError> {
    let Some(mode) = args.first().map(String::as_str) else {
        return Err(usage(COLORS_USAGE));
    };
    let rest = &args[1..];

    match mode {
        "solid" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            background.color = parse_color(color)?;
            background.mode = BackgroundMode::Solid;
        }
        "gradient" => {
            if rest.len() > 3 {
                return Err(usage(COLORS_USAGE));
            }
            let (Some(start), Some(end)) = (rest.first(), rest.get(1)) else {
                return Err(usage(COLORS_USAGE));
            };
            let direction = match rest.get(2) {
                Some(name) => GradientDirection::from_name(name).ok_or_else(|| {
                    CommandError::InvalidValue {
                        value: name.clone(),
                        expected: "vertical, horizontal, diagonal-down or diagonal-up",
                    }
                })?,
                // Keep the current direction when the command omits it.
                None => background.gradient.direction,
            };
            background.color = parse_color(start)?;
            background.gradient.end_color = parse_color(end)?;
            background.gradient.direction = direction;
            background.mode = BackgroundMode::Gradient;
        }
        _ => return Err(usage(COLORS_USAGE)),
    }

    Ok(())
}

/// `gui colors`: opens the modal color dialog.
fn gui(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    const USAGE: &str = "gui colors";

    match args.first().map(String::as_str) {
        Some("colors") => {
            no_more_args(&args[1..], USAGE)?;
            Ok(CommandOutcome::text("opened the GUI Colors dialog")
                .effect(Effect::OpenColorsDialog))
        }
        _ => Err(usage(USAGE)),
    }
}

/// `view reset`: puts the orbit camera back to its spawn pose.
fn view(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    const USAGE: &str = "view reset";

    match args.first().map(String::as_str) {
        Some("reset") => {
            no_more_args(&args[1..], USAGE)?;
            Ok(CommandOutcome::text("camera reset").effect(Effect::ResetCamera))
        }
        _ => Err(usage(USAGE)),
    }
}

/// `quit`: closes the application.
fn quit(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, "quit")?;
    Ok(CommandOutcome::text("closing").effect(Effect::Exit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::ConsoleLayout;
    use crate::command::registry::CommandRegistry;
    use bevy_egui::egui::Color32;

    /// Runs the command `name` with `args` against the default app state.
    fn run(name: &str, args: &[&str]) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            registry: &registry,
        };
        let spec = registry.find(name).expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
    }

    /// The layout an outcome changes the console to.
    fn layout(outcome: CommandOutcome) -> ConsoleLayout {
        match outcome.effects[0] {
            Effect::Console(layout) => layout,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The colors an outcome applies.
    fn colors(outcome: CommandOutcome) -> GuiColors {
        match outcome.effects[0] {
            Effect::Colors(colors) => colors,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    #[test]
    fn help_opens_the_command_reference_instead_of_printing_the_list() {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            registry: &registry,
        };
        let outcome = help(&context, &[]).unwrap();

        assert_eq!(outcome.effects, [Effect::OpenHelpDialog]);
        assert_eq!(
            outcome.lines,
            [format!(
                "opened the command reference ({} commands)",
                registry.specs().len()
            )]
        );

        // The listing lives in the dialog: no command's usage line reaches the log.
        let text = outcome.lines.join("\n");
        for spec in registry.specs() {
            assert!(
                !text.contains(spec.usage),
                "help printed the usage of \"{}\" in the console",
                spec.name
            );
        }
    }

    #[test]
    fn help_describes_one_command_or_rejects_unknown_ones() {
        let described = run("help", &["console"]).unwrap();
        assert!(described.lines[0].contains("console"));
        assert!(described.lines[0].contains("dock"));

        assert!(run("help", &["nope"]).is_err());
        assert!(run("help", &["echo", "extra"]).is_err());
    }

    #[test]
    fn echo_joins_its_arguments() {
        assert_eq!(
            run("echo", &["hello", "world"]).unwrap().lines,
            ["hello world"]
        );
        assert_eq!(run("echo", &[]).unwrap().lines, [""]);
    }

    #[test]
    fn clear_only_clears_the_log() {
        let outcome = run("clear", &[]).unwrap();
        assert_eq!(outcome.effects, [Effect::ClearLog]);
        assert!(outcome.lines.is_empty());
    }

    #[test]
    fn console_shows_hides_and_toggles() {
        assert!(!layout(run("console", &["hide"]).unwrap()).visible);
        assert!(layout(run("console", &["show"]).unwrap()).visible);
        // The default panel is visible, so toggling it hides it.
        assert!(!layout(run("console", &["toggle"]).unwrap()).visible);
    }

    #[test]
    fn console_docks_and_shows_the_panel() {
        let docked = layout(run("console", &["dock", "LEFT"]).unwrap());
        assert_eq!(docked.dock, DockSide::Left);
        assert!(docked.visible);
    }

    #[test]
    fn console_resizes_to_the_requested_points() {
        assert_eq!(
            layout(run("console", &["size", "400"]).unwrap()).size,
            400.0
        );
    }

    #[test]
    fn console_focus_asks_for_the_prompt() {
        let outcome = run("console", &["focus"]).unwrap();
        assert_eq!(outcome.effects, [Effect::FocusConsole]);
    }

    #[test]
    fn console_rejects_bad_arguments() {
        for args in [
            vec![],
            vec!["nonsense"],
            vec!["dock"],
            vec!["dock", "middle"],
            vec!["dock", "left", "now"],
            vec!["size"],
            vec!["size", "big"],
            vec!["size", "0"],
            vec!["size", "-3"],
            vec!["size", "nan"],
            vec!["focus", "now"],
            vec!["show", "now"],
        ] {
            assert!(run("console", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn colors_prints_the_current_palette_as_commands() {
        let outcome = run("colors", &[]).unwrap();
        assert_eq!(outcome.lines.len(), 2);
        assert!(outcome.lines[0].starts_with("colors set background gradient"));
        assert!(outcome.lines[1].starts_with("colors set console"));
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn colors_set_background_solid_or_gradient() {
        let solid = colors(run("colors", &["set", "background", "solid", "#102030"]).unwrap());
        assert_eq!(solid.background.mode, BackgroundMode::Solid);
        assert_eq!(solid.background.color, Color32::from_rgb(0x10, 0x20, 0x30));

        // The direction is only replaced when the command names one.
        let unset = colors(
            run(
                "colors",
                &["set", "background", "gradient", "#000000", "#FFFFFF"],
            )
            .unwrap(),
        );
        assert_eq!(unset.background.mode, BackgroundMode::Gradient);
        assert_eq!(
            unset.background.gradient.direction,
            GradientDirection::Vertical
        );

        let named = colors(
            run(
                "colors",
                &[
                    "set",
                    "background",
                    "gradient",
                    "#000000",
                    "#FFFFFF",
                    "diagonal-up",
                ],
            )
            .unwrap(),
        );
        assert_eq!(
            named.background.gradient.direction,
            GradientDirection::DiagonalUp
        );
        assert_eq!(named.background.gradient.end_color, Color32::WHITE);
    }

    #[test]
    fn colors_set_console_replaces_the_palette() {
        let palette = colors(run("colors", &["set", "console", "#010203", "#040506"]).unwrap());
        assert_eq!(palette.console.background, Color32::from_rgb(1, 2, 3));
        assert_eq!(palette.console.text, Color32::from_rgb(4, 5, 6));
        // The background theme is untouched by a console color change.
        assert_eq!(
            palette.background,
            GuiColors::default().background,
            "console colors must not change the viewport background"
        );
    }

    #[test]
    fn colors_reset_restores_the_defaults() {
        let outcome = run("colors", &["reset"]).unwrap();
        assert_eq!(outcome.effects, [Effect::Colors(GuiColors::default())]);
        assert_eq!(
            outcome.lines.first().map(String::as_str),
            Some("colors reset")
        );
    }

    #[test]
    fn colors_rejects_bad_arguments() {
        for args in [
            vec!["set"],
            vec!["set", "background"],
            vec!["set", "background", "solid"],
            vec!["set", "background", "solid", "#12"],
            vec!["set", "background", "solid", "#102030", "extra"],
            vec!["set", "background", "gradient", "#000000"],
            vec![
                "set",
                "background",
                "gradient",
                "#000000",
                "#FFFFFF",
                "sideways",
            ],
            vec![
                "set",
                "background",
                "gradient",
                "#000000",
                "#FFFFFF",
                "vertical",
                "x",
            ],
            vec!["set", "console", "#000000"],
            vec!["set", "console", "#000000", "#FFFFFF", "extra"],
            vec!["set", "nonsense"],
            vec!["reset", "now"],
            vec!["nonsense"],
        ] {
            assert!(run("colors", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn gui_view_and_quit_publish_their_effects() {
        let outcome = run("gui", &["colors"]).unwrap();
        assert_eq!(outcome.effects, [Effect::OpenColorsDialog]);

        let outcome = run("view", &["reset"]).unwrap();
        assert_eq!(outcome.effects, [Effect::ResetCamera]);

        let outcome = run("quit", &[]).unwrap();
        assert_eq!(outcome.effects, [Effect::Exit]);
    }

    #[test]
    fn unknown_subcommands_are_rejected() {
        for (name, args) in [
            ("gui", vec![]),
            ("gui", vec!["nonsense"]),
            ("gui", vec!["colors", "now"]),
            ("view", vec![]),
            ("view", vec!["orbit"]),
            ("quit", vec!["now"]),
            ("clear", vec!["all"]),
        ] {
            assert!(run(name, &args).is_err(), "{name} accepted {args:?}");
        }
    }
}
