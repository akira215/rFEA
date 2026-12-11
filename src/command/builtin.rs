//! The built-in commands.
//!
//! Every command is a plain function over the parsed arguments and the
//! [`CommandContext`] snapshot: nothing here touches a Bevy resource, which keeps
//! the whole command set unit-testable.

use std::path::{Path, PathBuf};

use bevy::math::DVec3;

use super::parser::parse_color;
use super::registry::{CommandContext, CommandOutcome, CommandSpec, Scope, SettingsPaths};
use super::{CommandError, Effect};
use crate::app::settings::{
    AngleUnit, BackgroundMode, BackgroundTheme, DockSide, FONT_SIZE_DEFAULT, FontSettings,
    ForceUnit, GizmoCorner, GizmoSettings, GradientDirection, GridColorTarget, GridSettings,
    GuiColors, LengthUnit, MenuSettings, NavigationStyle, NodeDisplay, NodeTableLayout,
    SidebarLayout, SidebarSide, SidebarTab, SnapSettings, UnitSettings, clamp_font_size,
    clamp_gizmo_size, clamp_grid_fade, clamp_grid_scale, clamp_grid_subdivision,
    clamp_highlight_diameter, clamp_menu_opacity, clamp_node_size, clamp_node_table_width,
    clamp_sidebar_width,
};
use crate::i18n::Language;
use crate::model::units::{format_length, parse_length};
use crate::model::{ModelEdit, Node, NodeId};
use crate::viewport::{ViewAxis, ViewProjection};

/// Usage line of the `colors` command, also used by its sub-command errors.
const COLORS_USAGE: &str = "colors [set background solid <#rrggbb> | \
                            set background gradient <#start> <#end> [<direction>] | \
                            set frame <#rrggbb> | set dialog <#rrggbb> | set top <#rrggbb> | \
                            set intermediate <#rrggbb> | set highlighted <#rrggbb> | \
                            set edge <#rrggbb> | set console <#background> <#text> | reset]";

/// Usage line of the `console` command.
const CONSOLE_USAGE: &str = "console <show|hide|toggle|dock <side>|size <points>|focus>";

/// Usage line of the `sidebar` command.
const SIDEBAR_USAGE: &str = "sidebar [show|hide|toggle | dock <left|right> | \
                             tab <geometry|transform|materials|sections|joints|supports|loads> | \
                             width <points>]";

/// Usage line of the `nodetable` command.
const NODETABLE_USAGE: &str = "nodetable [show|hide|toggle | width <points>]";

/// Usage line of the `nodes` command.
const NODES_USAGE: &str = "nodes [size <centimetres> | color <#rrggbb> | \
                           hover [diameter <points> | color <#rrggbb>] | \
                           selection [diameter <points> | color <#rrggbb>]]";

/// Usage line of the `select` command.
const SELECT_USAGE: &str = "select [node <id>... [add|remove|toggle] | clear]";

/// The modifiers a `select node …` line may end with.
const SELECT_MODES: [&str; 3] = ["add", "remove", "toggle"];

/// Usage line of the `font` command.
const FONT_USAGE: &str = "font [menu|console] [size <points>|reset]";

/// Usage line of the `menu` command.
const MENU_USAGE: &str = "menu [background <#rrggbb> <opacity 0…1> | text <#rrggbb> | \
                          font size <points> | reset]";

/// Usage line of the `language` command.
const LANGUAGE_USAGE: &str = "language [en|fr]";

/// Usage line of the `settings` command.
const SETTINGS_USAGE: &str = "settings [path | save | save as [<file>] | load [<file>]]";

/// Usage line of the `view` command.
const VIEW_USAGE: &str = "view [reset | navigation [blender|autocad|maya|viewer] | \
                          axis <x|-x|y|-y|z|-z> | projection [perspective|parallel]]";

/// Usage line of the `gizmo` command.
const GIZMO_USAGE: &str = "gizmo [corner <top-right|top-left|bottom-right|bottom-left> | \
                           size <points>]";

/// Usage line of the `grid` command.
const GRID_USAGE: &str = "grid [show|hide|toggle | scale <units> | subdivision <cells> | \
                          fade <units> | color <minor|major> <#rrggbb> | reset]";

/// Usage line of the `snap` command.
const SNAP_USAGE: &str = "snap [grid [on|off|toggle]]";

/// Usage line of the `units` command.
const UNITS_USAGE: &str = "units [length <m|cm|mm> | angle <deg|rad> | force <N|daN|kN> | dialog]";

/// Usage line of the `model` command.
const MODEL_USAGE: &str = "model node [list | add <x> <y> <z> | move [<id> <x> <y> <z>] | \
                           delete <id> | tool [on|off|toggle]]";

/// What `model node move` with no node says while nothing is selected.
const NO_SELECTION_TO_MOVE: &str = "no nodes are selected - select the nodes to move first";

/// What `model node list` prints while the model holds no node.
const NO_NODES: &str = "no nodes in the model";

/// Usage line of the `undo` command.
const UNDO_USAGE: &str = "undo";

/// Usage line of the `redo` command.
const REDO_USAGE: &str = "redo";

/// Every built-in command, in the order `help` lists them.
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            name: "help",
            usage: "help [command]",
            summary: "Open the command reference dialog, or describe one command.",
            scope: Scope::View,
            run: help,
        },
        CommandSpec {
            name: "echo",
            usage: "echo <text...>",
            summary: "Print the given text.",
            scope: Scope::View,
            run: echo,
        },
        CommandSpec {
            name: "clear",
            usage: "clear",
            summary: "Empty the console log.",
            scope: Scope::View,
            run: clear,
        },
        CommandSpec {
            name: "undo",
            usage: UNDO_USAGE,
            summary: "Revert the last change made to the model.",
            scope: Scope::View,
            run: undo,
        },
        CommandSpec {
            name: "redo",
            usage: REDO_USAGE,
            summary: "Re-apply the change the last undo reverted.",
            scope: Scope::View,
            run: redo,
        },
        CommandSpec {
            name: "console",
            usage: CONSOLE_USAGE,
            summary: "Show, hide, dock, resize or focus the console.",
            scope: Scope::View,
            run: console,
        },
        CommandSpec {
            name: "sidebar",
            usage: SIDEBAR_USAGE,
            summary: "Show, hide, dock or resize the tool bar, or switch its tab.",
            scope: Scope::View,
            run: sidebar,
        },
        CommandSpec {
            name: "nodetable",
            usage: NODETABLE_USAGE,
            summary: "Show, hide or resize the node table.",
            scope: Scope::View,
            run: nodetable,
        },
        CommandSpec {
            name: "nodes",
            usage: NODES_USAGE,
            summary: "Print or change how the node markers are drawn: their size and colour.",
            scope: Scope::View,
            run: nodes,
        },
        CommandSpec {
            name: "select",
            usage: SELECT_USAGE,
            summary: "Print or change the nodes selected in the 3D view.",
            scope: Scope::View,
            run: select,
        },
        CommandSpec {
            name: "colors",
            usage: COLORS_USAGE,
            summary: "Print or change the GUI and console colors.",
            scope: Scope::View,
            run: colors,
        },
        CommandSpec {
            name: "font",
            usage: FONT_USAGE,
            summary: "Print or change the menu and command-line font sizes.",
            scope: Scope::View,
            run: font,
        },
        CommandSpec {
            name: "menu",
            usage: MENU_USAGE,
            summary: "Print or change the contextual menu colours and text size.",
            scope: Scope::View,
            run: menu,
        },
        CommandSpec {
            name: "language",
            usage: LANGUAGE_USAGE,
            summary: "Print or change the interface language (commands stay English).",
            scope: Scope::View,
            run: language,
        },
        CommandSpec {
            name: "ui",
            usage: "ui settings",
            summary: "Open the UI Settings dialog.",
            scope: Scope::View,
            run: ui,
        },
        CommandSpec {
            name: "view",
            usage: VIEW_USAGE,
            summary: "Reset the camera, align it to an axis, choose the projection, or \
                      print/change the 3D navigation style.",
            scope: Scope::View,
            run: view,
        },
        CommandSpec {
            name: "gizmo",
            usage: GIZMO_USAGE,
            summary: "Print or change where the orientation gizmo sits and how big it is.",
            scope: Scope::View,
            run: gizmo,
        },
        CommandSpec {
            name: "grid",
            usage: GRID_USAGE,
            summary: "Print or change the ground grid: visibility, cell size, subdivisions, colours.",
            scope: Scope::View,
            run: grid,
        },
        CommandSpec {
            name: "snap",
            usage: SNAP_USAGE,
            summary: "Print or change the snapping mode of the editing tools.",
            scope: Scope::View,
            run: snap,
        },
        CommandSpec {
            name: "units",
            usage: UNITS_USAGE,
            summary: "Print or change the display units of the project, or open the Units dialog.",
            scope: Scope::View,
            run: units,
        },
        CommandSpec {
            name: "model",
            usage: MODEL_USAGE,
            summary: "Print, create, move or delete the nodes of the model, or arm the node \
                      tool.",
            scope: Scope::Model,
            run: model,
        },
        CommandSpec {
            name: "settings",
            usage: SETTINGS_USAGE,
            summary: "Show the settings files, save the active one, or switch to another.",
            scope: Scope::View,
            run: settings,
        },
        CommandSpec {
            name: "quit",
            usage: "quit",
            summary: "Close the application.",
            scope: Scope::View,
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

/// `undo`: reverts the last change made to the model.
///
/// The history only ever holds model changes - a camera move, a projection
/// switch, a panel resize or a settings value is never recorded - so `undo` cannot
/// touch the view. The stacks belong to the dispatcher, which applies the inverse of
/// the entry it takes and prints the result: `undid <the line the command printed>`,
/// or the documented `nothing to undo …` while the history is empty.
fn undo(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, UNDO_USAGE)?;
    Ok(CommandOutcome::default().effect(Effect::Undo))
}

/// `redo`: re-applies the change the last `undo` reverted.
///
/// Like [`undo`], the work happens in the dispatcher: it takes the entry, replays it
/// and files it back on the undo side, so the two verbs step through one history.
fn redo(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, REDO_USAGE)?;
    Ok(CommandOutcome::default().effect(Effect::Redo))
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

/// `sidebar <show|hide|toggle|dock <side>|tab <tab>|width <points>>`: prints or
/// changes the docked tool bar.
///
/// Selecting a tab or docking the bar also shows it: a command that arranges a
/// hidden panel without revealing it would look like it did nothing.
fn sidebar(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_sidebar(context.sidebar));
    };
    let rest = &args[1..];
    let mut layout = context.sidebar.clamped();

    match subcommand {
        "show" | "hide" | "toggle" => {
            no_more_args(rest, SIDEBAR_USAGE)?;
            layout.visible = match subcommand {
                "show" => true,
                "hide" => false,
                _ => !layout.visible,
            };
        }
        "dock" => {
            let [side] = rest else {
                return Err(usage(SIDEBAR_USAGE));
            };
            layout.side =
                SidebarSide::from_name(side).ok_or_else(|| CommandError::InvalidValue {
                    value: side.clone(),
                    expected: SidebarSide::EXPECTED_NAMES,
                })?;
            layout.visible = true;
        }
        "tab" => {
            let [name] = rest else {
                return Err(usage(SIDEBAR_USAGE));
            };
            layout.tab = SidebarTab::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                value: name.clone(),
                expected: SidebarTab::EXPECTED_NAMES,
            })?;
            layout.visible = true;
        }
        "width" => {
            let [width] = rest else {
                return Err(usage(SIDEBAR_USAGE));
            };
            layout.width = parse_sidebar_width(width)?;
        }
        _ => return Err(usage(SIDEBAR_USAGE)),
    }

    Ok(describe_sidebar(layout).effect(Effect::Sidebar(layout)))
}

/// Prints `layout` as the commands that would set it again, visibility first.
fn describe_sidebar(layout: SidebarLayout) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::sidebar_commands(layout) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses a tool bar width in egui points, clamped into the allowed range.
fn parse_sidebar_width(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a width in points",
    };
    match text.parse::<f32>() {
        Ok(points) if points.is_finite() => Ok(clamp_sidebar_width(points)),
        _ => Err(invalid()),
    }
}

/// `nodetable [show|hide|toggle | width <points>]`: prints or changes the node table.
///
/// The table is a docked panel, so this is **view** state: the verb prints the
/// commands that reproduce it, the `Nodes` frame of the tool sidedock queues the
/// toggle with its icon, and dragging the panel's edge writes the same width.
fn nodetable(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let mut layout = context.node_table;
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_node_table(layout));
    };
    let rest = &args[1..];

    match subcommand {
        "show" | "hide" | "toggle" => {
            no_more_args(rest, NODETABLE_USAGE)?;
            layout.visible = match subcommand {
                "show" => true,
                "hide" => false,
                _ => !layout.visible,
            };
            let state = if layout.visible { "visible" } else { "hidden" };
            Ok(
                CommandOutcome::text(format!("nodetable {state}"))
                    .effect(Effect::NodeTable(layout)),
            )
        }
        "width" => {
            let [size] = rest else {
                return Err(usage(NODETABLE_USAGE));
            };
            layout.width = clamp_node_table_width(parse_size(size)?);
            // A width only makes sense for a table the user can see.
            layout.visible = true;
            Ok(
                CommandOutcome::text(format!("nodetable width {} points", layout.width()))
                    .effect(Effect::NodeTable(layout)),
            )
        }
        _ => Err(usage(NODETABLE_USAGE)),
    }
}

/// Prints the node table layout as the commands that would set it again.
fn describe_node_table(layout: NodeTableLayout) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::node_table_commands(layout) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `nodes [size <centimetres> | color <#rrggbb> | hover … | selection …]`: prints or
/// changes how the nodes and their highlight circles are drawn.
///
/// The markers are display glyphs, not geometry: the model keeps neither a size nor a
/// colour, so both are view settings stored per user in `[nodes]` of the settings file.
/// A node is never painted on its own - one colour applies to the whole model - and the
/// command is the only way it changes: the fields of the `Nodes` frame queue the very
/// lines the user could have typed.
///
/// The circles around a hovered and around a selected node are preferences for the same
/// reason, and they read the same way: `nodes hover|selection` prints the pair, and
/// `… diameter <points>` / `… color <#rrggbb>` sets one of them.
fn nodes(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut display = context.nodes.clamped();
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_node_display(display));
    };
    let rest = &args[1..];

    let line = match subcommand {
        "size" => {
            let [size] = rest else {
                return Err(usage(NODES_USAGE));
            };
            display.size = parse_node_size(size)?;
            super::node_size_command(display.size())
        }
        "color" => {
            let [color] = rest else {
                return Err(usage(NODES_USAGE));
            };
            display.color = parse_color(color)?;
            super::node_color_command(display.color())
        }
        "hover" | "selection" => {
            let circle = if subcommand == "hover" {
                Circle::Hover
            } else {
                Circle::Selection
            };
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the circle without an attribute only asks for its pair.
                return Ok(describe_circle(display, circle));
            };
            let [value] = value else {
                return Err(usage(NODES_USAGE));
            };
            circle.set(&mut display, attribute, value)?
        }
        _ => return Err(usage(NODES_USAGE)),
    };
    Ok(CommandOutcome::text(line).effect(Effect::Nodes(display)))
}

/// Which of the two highlight circles a `nodes hover …` / `nodes selection …` form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Circle {
    /// The circle drawn around the node the pointer is on.
    Hover,
    /// The circle drawn around a selected node.
    Selection,
}

impl Circle {
    /// The pair of canonical lines that reproduce this circle.
    fn commands(self, display: NodeDisplay) -> [String; 2] {
        match self {
            Self::Hover => super::node_hover_commands(display),
            Self::Selection => super::node_selection_commands(display),
        }
    }

    /// Sets one attribute of this circle on `display`, and returns the line that
    /// reproduces the value it stored.
    fn set(
        self,
        display: &mut NodeDisplay,
        attribute: &str,
        value: &str,
    ) -> Result<String, CommandError> {
        match attribute {
            "diameter" => {
                let diameter = parse_highlight_diameter(value)?;
                let line = match self {
                    Self::Hover => {
                        display.hover_diameter = diameter;
                        super::node_hover_diameter_command(display.hover_diameter())
                    }
                    Self::Selection => {
                        display.selection_diameter = diameter;
                        super::node_selection_diameter_command(display.selection_diameter())
                    }
                };
                Ok(line)
            }
            "color" => {
                let color = parse_color(value)?;
                let line = match self {
                    Self::Hover => {
                        display.hover_color = color;
                        super::node_hover_color_command(display.hover_color())
                    }
                    Self::Selection => {
                        display.selection_color = color;
                        super::node_selection_color_command(display.selection_color())
                    }
                };
                Ok(line)
            }
            _ => Err(usage(NODES_USAGE)),
        }
    }
}

/// Prints the marker size and colour as the commands that would set them again.
fn describe_node_display(display: NodeDisplay) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::nodes_commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Prints the two values of `circle` as the commands that would set them again.
fn describe_circle(display: NodeDisplay, circle: Circle) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in circle.commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `select [node <id>... [add|remove|toggle] | clear]`: prints or changes the nodes
/// selected in the 3D view.
///
/// Selection is **view** state - the model says nothing about it - so nothing here is
/// undoable and nothing is written to the project. Every form prints the selection it
/// produced as one canonical line (`select node 1 3`, or `select clear`), which is what
/// a replay of the log would set again. The `toggle` form is what a `Shift`+click queues:
/// the widget never decides whether a click adds or drops a node, the selection does.
fn select(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut selected = context.selection.selected().clone();
    let Some(target) = args.first().map(String::as_str) else {
        return Ok(CommandOutcome::text(super::selection_command(&selected)));
    };

    match target {
        "clear" => {
            no_more_args(&args[1..], SELECT_USAGE)?;
            selected.clear();
        }
        "node" => {
            let rest = &args[1..];
            // The ids come first and the mode, if any, is the last word.
            let (ids, mode) = match rest.split_last() {
                Some((last, ids)) if SELECT_MODES.contains(&last.as_str()) => {
                    (ids, Some(last.as_str()))
                }
                Some(_) => (rest, None),
                None => return Err(usage(SELECT_USAGE)),
            };
            if ids.is_empty() {
                return Err(usage(SELECT_USAGE));
            }
            // Every id has to exist: naming one the model does not hold fails the whole
            // line, like every other command that names a node.
            let mut named = Vec::with_capacity(ids.len());
            for id in ids {
                named.push(existing_node(context, id)?.id);
            }

            match mode {
                Some("add") => selected.extend(named),
                Some("remove") => selected.retain(|id| !named.contains(id)),
                Some("toggle") => {
                    for id in named {
                        if !selected.remove(&id) {
                            selected.insert(id);
                        }
                    }
                }
                // `SELECT_MODES` is the only set of words that gets here, so this arm
                // is unreachable until one is added without a branch.
                Some(_) => return Err(usage(SELECT_USAGE)),
                None => selected = named.into_iter().collect(),
            }
        }
        _ => return Err(usage(SELECT_USAGE)),
    }

    Ok(CommandOutcome::text(super::selection_command(&selected))
        .effect(Effect::Selection(selected)))
}

/// Parses a node marker diameter in centimetres, clamped into the allowed range.
///
/// The value is rounded to a tenth of a centimetre - the resolution the field of the
/// `Nodes` frame offers - so the line the command prints reproduces exactly what it
/// stored, whatever the user typed.
fn parse_node_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in centimetres",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_node_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the extra diameter of a highlight circle, in points, rounded to a tenth and
/// clamped into the allowed range.
///
/// `0` is allowed: the circle then sits on the marker itself instead of around it.
fn parse_highlight_diameter(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a diameter in points",
    };
    match text.parse::<f32>() {
        Ok(diameter) if diameter.is_finite() => {
            let diameter = clamp_highlight_diameter(diameter);
            Ok((diameter * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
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
        "frame" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.background_frame = parse_color(color)?;
        }
        "dialog" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.background_dialog = parse_color(color)?;
        }
        "top" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.background_top = parse_color(color)?;
        }
        "intermediate" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.background_intermediate = parse_color(color)?;
        }
        "highlighted" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.background_highlighted = parse_color(color)?;
        }
        "edge" => {
            let [color] = rest else {
                return Err(usage(COLORS_USAGE));
            };
            colors.drag_edge = parse_color(color)?;
        }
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

/// Which text size a `font` sub-command edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FontTarget {
    /// Menu, dialog and label text.
    Menu,
    /// Command-line console text.
    Console,
}

impl FontTarget {
    /// Parses the first argument of the `font` command.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "menu" => Some(Self::Menu),
            "console" => Some(Self::Console),
            _ => None,
        }
    }

    /// Name used on the command line.
    fn name(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Console => "console",
        }
    }

    /// The size `fonts` currently has for this target.
    fn size(self, fonts: FontSettings) -> f32 {
        match self {
            Self::Menu => fonts.menu(),
            Self::Console => fonts.console(),
        }
    }

    /// The field of `fonts` this target edits.
    fn field(self, fonts: &mut FontSettings) -> &mut f32 {
        match self {
            Self::Menu => &mut fonts.menu,
            Self::Console => &mut fonts.console,
        }
    }
}

/// Prints `fonts` as the commands that would set them again, menu first.
fn describe_fonts(fonts: FontSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::font_commands(fonts) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses a font size in egui points, clamped into the allowed range.
fn parse_font_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a font size in points",
    };
    match text.parse::<f32>() {
        Ok(points) if points.is_finite() => Ok(clamp_font_size(points)),
        _ => Err(invalid()),
    }
}

/// `font [menu|console] [size <points>|reset]`: prints or changes one text size.
///
/// The menu and command-line sizes are separate settings with the same limits, so
/// each sub-command names the one it edits and leaves the other alone.
fn font(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(name) = args.first() else {
        return Ok(describe_fonts(context.fonts));
    };
    let target = FontTarget::from_name(name).ok_or_else(|| usage(FONT_USAGE))?;
    let rest = &args[1..];

    if rest.is_empty() {
        // Print only the size the command names; `font` prints both.
        return Ok(CommandOutcome::text(format!(
            "font {} size {}",
            target.name(),
            target.size(context.fonts)
        )));
    }

    let mut fonts = context.fonts;
    let echo = match rest.first().map(String::as_str) {
        Some("size") => {
            let [size] = &rest[1..] else {
                return Err(usage(FONT_USAGE));
            };
            *target.field(&mut fonts) = parse_font_size(size)?;
            None
        }
        Some("reset") => {
            no_more_args(&rest[1..], FONT_USAGE)?;
            *target.field(&mut fonts) = FONT_SIZE_DEFAULT;
            // The reset is echoed like `colors reset` is.
            Some(format!("font {} reset", target.name()))
        }
        _ => return Err(usage(FONT_USAGE)),
    };

    let mut outcome = describe_fonts(fonts);
    if let Some(echo) = echo {
        outcome.lines.insert(0, echo);
    }
    Ok(outcome.effect(Effect::Fonts(fonts)))
}

/// `menu [background <#rrggbb> <opacity> | reset]`: prints or changes the
/// contextual menu appearance.
///
/// The colour is stored opaque and the transparency separately, so `reset` and a
/// hand-edited `settings.toml` never have to deal with a faded colour value. The
/// text size lives here rather than in `font` because a menu is the only surface it
/// sizes.
fn menu(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_menu(context.menu));
    };
    let rest = &args[1..];

    if subcommand.eq_ignore_ascii_case("reset") {
        no_more_args(rest, MENU_USAGE)?;
        let defaults = MenuSettings::default();
        let mut outcome = describe_menu(defaults);
        outcome.lines.insert(0, "menu reset".to_owned());
        return Ok(outcome.effect(Effect::Menu(defaults)));
    }

    let mut settings = context.menu.clamped();
    match subcommand {
        "background" => {
            let [color, opacity] = rest else {
                return Err(usage(MENU_USAGE));
            };
            settings.background = parse_color(color)?;
            settings.opacity = parse_opacity(opacity)?;
        }
        "text" => {
            let [color] = rest else {
                return Err(usage(MENU_USAGE));
            };
            settings.text = parse_color(color)?;
        }
        "font" => {
            let [size, points] = rest else {
                return Err(usage(MENU_USAGE));
            };
            if !size.eq_ignore_ascii_case("size") {
                return Err(usage(MENU_USAGE));
            }
            settings.font_size = parse_font_size(points)?;
        }
        _ => return Err(usage(MENU_USAGE)),
    }

    Ok(describe_menu(settings).effect(Effect::Menu(settings)))
}

/// Prints `settings` as the commands that would set them again, background first.
fn describe_menu(settings: MenuSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::menu_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses an opacity in `0 … 1`, clamped into the allowed range.
fn parse_opacity(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "an opacity between 0 and 1",
    };
    match text.parse::<f32>() {
        Ok(opacity) if opacity.is_finite() => Ok(clamp_menu_opacity(opacity)),
        _ => Err(invalid()),
    }
}

/// `language [<code>]`: prints or changes the interface language.
///
/// The verb and its argument are always English, like every other command; only
/// the interface chrome is translated.
fn language(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(name) = args.first() else {
        return Ok(CommandOutcome::text(super::language_command(
            context.language,
        )));
    };
    no_more_args(&args[1..], LANGUAGE_USAGE)?;
    let selected = Language::from_name(name).ok_or_else(|| CommandError::InvalidValue {
        value: name.clone(),
        expected: "en or fr",
    })?;
    Ok(CommandOutcome::text(super::language_command(selected)).effect(Effect::Language(selected)))
}

/// `ui settings`: opens the modal UI settings dialog.
fn ui(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    const USAGE: &str = "ui settings";

    match args.first().map(String::as_str) {
        Some("settings") => {
            no_more_args(&args[1..], USAGE)?;
            Ok(CommandOutcome::text("opened the UI Settings dialog")
                .effect(Effect::OpenUiSettingsDialog))
        }
        _ => Err(usage(USAGE)),
    }
}

/// `view [reset | navigation [<style>] | axis <a> | projection [<mode>]]`.
///
/// The names accepted here are the ones the `View control` tab and the
/// orientation gizmo use; the mapping itself belongs to the camera controller,
/// which reads the resources and messages the effects land in.
///
/// `axis` has no printing form: an axis view is an impulse, not a piece of state
/// the camera keeps, so it is printed only as the line it applied.
fn view(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(usage(VIEW_USAGE));
    };
    let rest = &args[1..];

    match subcommand {
        "reset" => {
            no_more_args(rest, VIEW_USAGE)?;
            // The spawn pose is a perspective one, so the reset restores the
            // projection too - and says so, like every other setter.
            Ok(CommandOutcome::text("camera reset")
                .line(super::projection_command(ViewProjection::Perspective))
                .effect(Effect::ResetCamera)
                .effect(Effect::Projection(ViewProjection::Perspective)))
        }
        "navigation" => {
            let Some(name) = rest.first() else {
                // Print the canonical line, like `font menu` prints one size.
                return Ok(CommandOutcome::text(super::navigation_command(
                    context.navigation,
                )));
            };
            no_more_args(&rest[1..], VIEW_USAGE)?;
            let selected =
                NavigationStyle::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: NavigationStyle::EXPECTED_NAMES,
                })?;
            Ok(CommandOutcome::text(super::navigation_command(selected))
                .effect(Effect::Navigation(selected)))
        }
        "axis" => {
            let [name] = rest else {
                return Err(usage(VIEW_USAGE));
            };
            let axis = ViewAxis::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                value: name.clone(),
                expected: ViewAxis::EXPECTED_NAMES,
            })?;
            Ok(CommandOutcome::text(format!("view axis {}", axis.name()))
                .effect(Effect::ViewAxis(axis)))
        }
        "projection" => {
            let Some(name) = rest.first() else {
                // A piece of state, so it prints like `view navigation` does.
                return Ok(CommandOutcome::text(super::projection_command(
                    context.projection,
                )));
            };
            no_more_args(&rest[1..], VIEW_USAGE)?;
            let mode =
                ViewProjection::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: ViewProjection::EXPECTED_NAMES,
                })?;
            Ok(CommandOutcome::text(super::projection_command(mode))
                .effect(Effect::Projection(mode)))
        }
        _ => Err(usage(VIEW_USAGE)),
    }
}

/// `gizmo [corner <corner> | size <points>]`: prints or changes the orientation
/// gizmo placement.
fn gizmo(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_gizmo(context.gizmo));
    };
    let rest = &args[1..];
    let mut settings = context.gizmo.clamped();

    match subcommand {
        "corner" => {
            let [name] = rest else {
                return Err(usage(GIZMO_USAGE));
            };
            settings.corner =
                GizmoCorner::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: GizmoCorner::EXPECTED_NAMES,
                })?;
        }
        "size" => {
            let [size] = rest else {
                return Err(usage(GIZMO_USAGE));
            };
            settings.size = parse_gizmo_size(size)?;
        }
        _ => return Err(usage(GIZMO_USAGE)),
    }

    Ok(describe_gizmo(settings).effect(Effect::Gizmo(settings)))
}

/// Prints `settings` as the commands that would set them again, corner first.
fn describe_gizmo(settings: GizmoSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::gizmo_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses a gizmo size in egui points, clamped into the allowed range.
fn parse_gizmo_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(points) if points.is_finite() => Ok(clamp_gizmo_size(points)),
        _ => Err(invalid()),
    }
}

/// `grid [show|hide|toggle | scale <units> | subdivision <cells> |
/// color <target> <#rrggbb> | reset]`: prints or changes the ground grid.
///
/// The cell size and the subdivision count describe the ground plane of the
/// model, so they are project state; the colours are the part stored per user in
/// `settings.toml`. The command itself is the only way both are changed, and it
/// prints the lines that reproduce whatever it just applied.
fn grid(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_grid(context.grid));
    };
    let rest = &args[1..];
    let mut settings = context.grid.clamped();

    match subcommand {
        "show" | "hide" | "toggle" => {
            no_more_args(rest, GRID_USAGE)?;
            settings.visible = match subcommand {
                "show" => true,
                "hide" => false,
                _ => !settings.visible,
            };
        }
        "scale" => {
            let [units] = rest else {
                return Err(usage(GRID_USAGE));
            };
            settings.scale = parse_grid_scale(units)?;
        }
        "subdivision" => {
            let [cells] = rest else {
                return Err(usage(GRID_USAGE));
            };
            settings.subdivision = parse_grid_subdivision(cells)?;
        }
        "fade" => {
            let [units] = rest else {
                return Err(usage(GRID_USAGE));
            };
            settings.fade = parse_grid_fade(units)?;
        }
        "color" => {
            let [name, color] = rest else {
                return Err(usage(GRID_USAGE));
            };
            let target =
                GridColorTarget::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: GridColorTarget::EXPECTED_NAMES,
                })?;
            settings.colors.set(target, parse_color(color)?);
        }
        "reset" => {
            no_more_args(rest, GRID_USAGE)?;
            settings = GridSettings::default();
        }
        _ => return Err(usage(GRID_USAGE)),
    }

    Ok(describe_grid(settings).effect(Effect::Grid(settings)))
}

/// Prints `settings` as the commands that would set the grid again.
fn describe_grid(settings: GridSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::grid_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses a minor cell size in world units, clamped into the allowed range.
fn parse_grid_scale(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a cell size in units",
    };
    match text.parse::<f32>() {
        Ok(units) if units.is_finite() => Ok(clamp_grid_scale(units)),
        _ => Err(invalid()),
    }
}

/// Parses a subdivision count, clamped into the allowed range.
fn parse_grid_subdivision(text: &str) -> Result<u32, CommandError> {
    match text.parse::<u32>() {
        Ok(cells) => Ok(clamp_grid_subdivision(cells)),
        Err(_) => Err(CommandError::InvalidValue {
            value: text.to_owned(),
            expected: "a number of cells",
        }),
    }
}

/// Parses a fading distance in world units, clamped into the allowed range.
fn parse_grid_fade(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a fading distance in units",
    };
    match text.parse::<f32>() {
        Ok(units) if units.is_finite() => Ok(clamp_grid_fade(units)),
        _ => Err(invalid()),
    }
}

/// `snap [grid [on|off|toggle]]`: prints or changes the snapping modes.
///
/// `grid` is the only target today: it makes the editing tools land on the nodes of
/// the ground grid. Nothing snaps yet - the tools that do arrive with `model/` - so
/// the command records the mode and prints the line that reproduces it; the status
/// bar's first icon queues `snap grid toggle` and is the GUI control of this verb.
fn snap(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(target) = args.first() else {
        return Ok(describe_snap(context.snap));
    };
    if !target.eq_ignore_ascii_case("grid") {
        return Err(usage(SNAP_USAGE));
    }
    let rest = &args[1..];
    let Some(action) = rest.first() else {
        // Naming the target without an action only asks for its state.
        return Ok(describe_snap(context.snap));
    };
    no_more_args(&rest[1..], SNAP_USAGE)?;

    let mut settings = context.snap;
    settings.grid = match action.as_str() {
        "on" => true,
        "off" => false,
        "toggle" => !settings.grid,
        _ => return Err(usage(SNAP_USAGE)),
    };
    Ok(describe_snap(settings).effect(Effect::Snap(settings)))
}

/// Prints `settings` as the commands that would set the snapping modes again.
fn describe_snap(settings: SnapSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::snap_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `units [length <unit> | angle <unit> | force <unit> | dialog]`: prints or
/// changes the display units of the project, or opens the Units dialog.
///
/// Units are project state, not user settings: this command changes the session
/// only, and `io/` will save them with the project file. The SI symbols are the
/// argument tokens, so they stay the same in every language.
fn units(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_units(context.units));
    };
    let rest = &args[1..];

    if subcommand.eq_ignore_ascii_case("dialog") {
        no_more_args(rest, UNITS_USAGE)?;
        return Ok(CommandOutcome::text("opened the Units dialog").effect(Effect::OpenUnitsDialog));
    }

    let mut settings = context.units;
    match subcommand {
        "length" => {
            let [name] = rest else {
                return Err(usage(UNITS_USAGE));
            };
            settings.length =
                LengthUnit::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: LengthUnit::EXPECTED_NAMES,
                })?;
        }
        "angle" => {
            let [name] = rest else {
                return Err(usage(UNITS_USAGE));
            };
            settings.angle =
                AngleUnit::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: AngleUnit::EXPECTED_NAMES,
                })?;
        }
        "force" => {
            let [name] = rest else {
                return Err(usage(UNITS_USAGE));
            };
            settings.force =
                ForceUnit::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: ForceUnit::EXPECTED_NAMES,
                })?;
        }
        _ => return Err(usage(UNITS_USAGE)),
    }

    Ok(describe_units(settings).effect(Effect::Units(settings)))
}

/// Prints `settings` as the commands that would set the units again, length first.
fn describe_units(settings: UnitSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::unit_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `model node [list|add|move|delete|tool]`: prints or changes the nodes of the model.
///
/// Every form that changes the model returns one `Effect::Model`, carrying the
/// change and the line it printed: the dispatcher applies it and records it on the
/// undo history, so `undo` reverts exactly this change and names it the same way.
/// The reading forms (`model`, `model node`, `model node list`) change nothing.
fn model(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(target) = args.first() else {
        return Ok(describe_nodes(context));
    };
    if !target.eq_ignore_ascii_case("node") {
        return Err(usage(MODEL_USAGE));
    }
    let rest = &args[1..];
    let Some(subcommand) = rest.first().map(String::as_str) else {
        // Naming the target without an action only asks for the nodes.
        return Ok(describe_nodes(context));
    };
    match subcommand {
        "list" => {
            no_more_args(&rest[1..], MODEL_USAGE)?;
            Ok(describe_nodes(context))
        }
        "add" => add_node(context, &rest[1..]),
        "move" => move_node(context, &rest[1..]),
        "delete" => delete_node(context, &rest[1..]),
        "tool" => node_tool(context, &rest[1..]),
        _ => Err(usage(MODEL_USAGE)),
    }
}

/// `model node add <x> <y> <z>`: creates a node and returns it.
fn add_node(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let [x, y, z] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let position = parse_position(context.units.length, [x, y, z])?;

    // The model hands out the id, and the change carries it, so a replayed addition
    // lands on the same node number.
    let node = Node::new(context.model.next_id(), position);
    let line = format!(
        "node {} added at {}",
        node.id,
        format_position(context.units.length, node.position)
    );
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::Add(node),
        label: line,
    }))
}

/// `model node move [<id> <x> <y> <z>]`: moves an existing node, or opens the dialog that
/// moves the whole selection by one offset.
///
/// The bare form is the line a context menu queues: the dialog asks for one offset and
/// sends one `model node move` line per selected node, so a menu item, a typed line and the
/// node table's own edit all end up on the same undo history.
fn move_node(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, x, y, z] = args else {
        // Naming no node asks for the dialog of the selection - and with nothing selected
        // there is nothing it could move.
        if args.is_empty() {
            if context.selection.is_empty() {
                return Err(CommandError::Unavailable(NO_SELECTION_TO_MOVE));
            }
            return Ok(CommandOutcome::text("opened the Move Nodes dialog")
                .effect(Effect::OpenMoveNodesDialog));
        }
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_node(context, id)?.clone();
    let after = before.moved(parse_position(context.units.length, [x, y, z])?);
    let line = format!(
        "node {} moved to {}",
        after.id,
        format_position(context.units.length, after.position)
    );
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::Update { before, after },
        label: line,
    }))
}

/// `model node delete <id>`: deletes an existing node.
fn delete_node(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let node = existing_node(context, id)?.clone();
    let line = format!("node {} deleted", node.id);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::Remove(node),
        label: line,
    }))
}

/// `model node tool [on|off|toggle]`: prints or arms the node tool.
///
/// The tool itself lives in the viewport: it reads the pointer, the ground plane and
/// the snapping mode, and queues the very `model node add` line a user would type, so
/// a click and a typed coordinate are one action and one history entry.
fn node_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let mut tool = context.tool;
    match args {
        [] => {}
        [action] => {
            tool.armed = match action.as_str() {
                "on" => true,
                "off" => false,
                "toggle" => !tool.armed,
                _ => return Err(usage(MODEL_USAGE)),
            };
        }
        _ => return Err(usage(MODEL_USAGE)),
    }
    let state = if tool.armed { "on" } else { "off" };
    Ok(CommandOutcome::text(format!("model node tool {state}")).effect(Effect::Tool(tool)))
}

/// The node a command names, or the `invalid value` error that lists the ids.
fn existing_node<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a Node, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "the id of an existing node",
    };
    let id = NodeId::parse(text).ok_or_else(invalid)?;
    context.model.node(id).ok_or_else(invalid)
}

/// Parses three coordinates, typed in `unit`, into a position in metres.
fn parse_position(unit: LengthUnit, [x, y, z]: [&String; 3]) -> Result<DVec3, CommandError> {
    let parse = |text: &String| {
        parse_length(unit, text).ok_or_else(|| CommandError::InvalidValue {
            value: text.clone(),
            expected: "a coordinate in the project unit",
        })
    };
    Ok(DVec3::new(parse(x)?, parse(y)?, parse(z)?))
}

/// Formats a position the way the console prints it: `(1, 2, 0)`.
fn format_position(unit: LengthUnit, position: DVec3) -> String {
    format!(
        "({}, {}, {})",
        format_length(unit, position.x),
        format_length(unit, position.y),
        format_length(unit, position.z)
    )
}

/// Prints every node of the model, in id order, as `node 1 at (1, 2, 0) #FFB300`.
fn describe_nodes(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    if context.model.is_empty() {
        return outcome.line(NO_NODES);
    }
    for node in context.model.nodes() {
        outcome = outcome.line(format!(
            "node {} at {}",
            node.id,
            format_position(context.units.length, node.position)
        ));
    }
    outcome
}

/// `quit`: closes the application.
fn quit(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, "quit")?;
    Ok(CommandOutcome::text("closing").effect(Effect::Exit))
}

/// `settings [path | save | save as [<file>] | load [<file>]]`: prints the layout,
/// writes the live file, saves a snapshot, loads one - or opens the file dialog.
///
/// The command resolves the name the user typed and refuses the read-only defaults
/// file before the store sees it; whether the disk cooperates is reported by the
/// dispatcher, next to the write itself.
fn settings(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let paths = context.settings;
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(usage(SETTINGS_USAGE));
    };
    let rest = &args[1..];
    if !paths.available() {
        return Err(CommandError::Unavailable(
            "settings are not available: this platform has no configuration folder",
        ));
    }

    match subcommand {
        "path" => {
            no_more_args(rest, SETTINGS_USAGE)?;
            let shown = |path: Option<&Path>| match path {
                Some(path) => path.display().to_string(),
                None => "(none)".to_owned(),
            };
            Ok(CommandOutcome::default()
                .line(format!("settings folder: {}", shown(paths.folder)))
                .line(format!("settings current: {}", shown(paths.current)))
                .line(format!("settings defaults: {}", shown(paths.defaults))))
        }
        "save" => match rest {
            // `save` writes the active file now.
            [] => Ok(CommandOutcome::default().effect(Effect::SaveSettings)),
            // `save as` without a file opens the save dialog.
            [command] if command == "as" => {
                Ok(CommandOutcome::default().effect(Effect::SaveSettingsAs(None)))
            }
            [command, file] if command == "as" => {
                let path = settings_target(paths, file)?;
                if paths.is_defaults(&path) {
                    return Err(CommandError::InvalidValue {
                        value: file.clone(),
                        expected: "a name other than the read-only defaults file",
                    });
                }
                Ok(CommandOutcome::default().effect(Effect::SaveSettingsAs(Some(path))))
            }
            _ => Err(usage(SETTINGS_USAGE)),
        },
        "load" => match rest {
            // `load` without a file opens the load dialog.
            [] => Ok(CommandOutcome::default().effect(Effect::LoadSettings(None))),
            [file] => {
                let path = settings_target(paths, file)?;
                Ok(CommandOutcome::default().effect(Effect::LoadSettings(Some(path))))
            }
            _ => Err(usage(SETTINGS_USAGE)),
        },
        _ => Err(usage(SETTINGS_USAGE)),
    }
}

/// Resolves the settings file a command names, or reports the empty layout.
fn settings_target(paths: SettingsPaths<'_>, text: &str) -> Result<PathBuf, CommandError> {
    if text.trim().is_empty() {
        return Err(usage(SETTINGS_USAGE));
    }
    paths.resolve(text).ok_or(CommandError::Unavailable(
        "settings are not available: this platform has no configuration folder",
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;
    use crate::app::settings::{
        ConsoleLayout, FONT_SIZE_MAX, FONT_SIZE_MIN, GIZMO_SIZE_DEFAULT, GIZMO_SIZE_MAX,
        GIZMO_SIZE_MIN, GRID_FADE_MAX, GRID_FADE_MIN, GRID_SCALE_DEFAULT, GRID_SCALE_MAX,
        GRID_SCALE_MIN, GRID_SUBDIVISION_MAX, GRID_SUBDIVISION_MIN, GridColors, MENU_OPACITY_MAX,
        MENU_OPACITY_MIN, NODE_SIZE_DEFAULT, NODE_SIZE_MAX, NODE_SIZE_MIN,
    };
    use crate::command::registry::CommandRegistry;
    use crate::model::Model;
    use crate::viewport::NodeSelection;
    use bevy_egui::egui::Color32;

    use crate::app::settings::NodeTool;

    /// The settings layout a test user has, in the shape the store builds.
    fn test_paths() -> SettingsPaths<'static> {
        SettingsPaths {
            folder: Some(Path::new("/home/ada/.config/rfea/user_settings")),
            current: Some(Path::new(
                "/home/ada/.config/rfea/user_settings/current.toml",
            )),
            defaults: Some(Path::new(
                "/home/ada/.config/rfea/user_settings/defaults.toml",
            )),
        }
    }

    /// Runs the command `name` with `args` against the default app state.
    fn run(name: &str, args: &[&str]) -> Result<CommandOutcome, CommandError> {
        run_with_settings(name, args, SettingsPaths::default())
    }

    /// Runs the command `name` with `args` against a model that already holds `nodes`.
    fn run_with_model(
        name: &str,
        args: &[&str],
        model: &Model,
    ) -> Result<CommandOutcome, CommandError> {
        run_with(name, args, SettingsPaths::default(), model)
    }

    /// Snapshot of the default app state, borrowing `registry` and `model`.
    fn context_of<'a>(registry: &'a CommandRegistry, model: &'a Model) -> CommandContext<'a> {
        CommandContext {
            colors: GuiColors::default(),
            console: ConsoleLayout::default(),
            sidebar: SidebarLayout::default(),
            node_table: NodeTableLayout::default(),
            nodes: NodeDisplay::default(),
            fonts: FontSettings::default(),
            language: Language::default(),
            navigation: NavigationStyle::default(),
            gizmo: GizmoSettings::default(),
            menu: MenuSettings::default(),
            grid: GridSettings::default(),
            snap: SnapSettings::default(),
            tool: NodeTool::default(),
            units: UnitSettings::default(),
            projection: ViewProjection::default(),
            model,
            selection: NodeSelection::default(),
            settings: SettingsPaths::default(),
            registry,
        }
    }

    /// Runs the command `name` against a snapshot that knows the settings layout.
    fn run_with_settings(
        name: &str,
        args: &[&str],
        settings: SettingsPaths<'_>,
    ) -> Result<CommandOutcome, CommandError> {
        run_with(name, args, settings, &Model::default())
    }

    /// Runs `name` against a snapshot of `settings` and `model`.
    fn run_with(
        name: &str,
        args: &[&str],
        settings: SettingsPaths<'_>,
        model: &Model,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            settings,
            ..context_of(&registry, model)
        };
        let spec = registry.find(name).expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
    }

    /// The single effect an outcome applies.
    ///
    /// `Effect` carries a path, so it is not `Copy`; taking it out of the vector
    /// here keeps the helpers below readable.
    fn only_effect(outcome: CommandOutcome) -> Effect {
        let mut effects = outcome.effects;
        assert_eq!(effects.len(), 1, "expected one effect, got {effects:?}");
        effects.remove(0)
    }

    /// The layout an outcome changes the console to.
    fn layout(outcome: CommandOutcome) -> ConsoleLayout {
        match only_effect(outcome) {
            Effect::Console(layout) => layout,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The colors an outcome applies.
    fn colors(outcome: CommandOutcome) -> GuiColors {
        match only_effect(outcome) {
            Effect::Colors(colors) => colors,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The font size an outcome applies.
    fn fonts(outcome: CommandOutcome) -> FontSettings {
        match only_effect(outcome) {
            Effect::Fonts(fonts) => fonts,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The language an outcome applies.
    fn language_of(outcome: CommandOutcome) -> Language {
        match only_effect(outcome) {
            Effect::Language(language) => language,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The navigation style an outcome applies.
    fn navigation_of(outcome: CommandOutcome) -> NavigationStyle {
        match only_effect(outcome) {
            Effect::Navigation(style) => style,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The gizmo placement an outcome applies.
    fn gizmo_of(outcome: CommandOutcome) -> GizmoSettings {
        match only_effect(outcome) {
            Effect::Gizmo(settings) => settings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The grid settings an outcome applies.
    fn grid_of(outcome: CommandOutcome) -> GridSettings {
        match only_effect(outcome) {
            Effect::Grid(settings) => settings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The node display an outcome applies.
    fn nodes_of(outcome: CommandOutcome) -> NodeDisplay {
        match only_effect(outcome) {
            Effect::Nodes(display) => display,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The tool bar layout an outcome applies.
    fn sidebar_of(outcome: CommandOutcome) -> SidebarLayout {
        match only_effect(outcome) {
            Effect::Sidebar(layout) => layout,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The unit settings an outcome applies.
    fn units_of(outcome: CommandOutcome) -> UnitSettings {
        match only_effect(outcome) {
            Effect::Units(settings) => settings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The snapping modes an outcome applies.
    fn snap_of(outcome: CommandOutcome) -> SnapSettings {
        match only_effect(outcome) {
            Effect::Snap(settings) => settings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The node table layout an outcome applies.
    fn node_table_of(outcome: CommandOutcome) -> NodeTableLayout {
        match only_effect(outcome) {
            Effect::NodeTable(layout) => layout,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    #[test]
    fn help_opens_the_command_reference_instead_of_printing_the_list() {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = context_of(&registry, &model);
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
    fn undo_and_redo_ask_the_dispatcher_to_move_through_the_history() {
        // The stacks belong to the dispatcher, so the handlers only ask for the move:
        // the outcome line ("undid …" / "nothing to undo …") is written next to the
        // change it reports.
        let undone = run("undo", &[]).unwrap();
        assert!(undone.lines.is_empty());
        assert_eq!(undone.effects, [Effect::Undo]);

        let redone = run("redo", &[]).unwrap();
        assert!(redone.lines.is_empty());
        assert_eq!(redone.effects, [Effect::Redo]);
    }

    #[test]
    fn undo_and_redo_take_no_arguments() {
        assert!(matches!(
            run("undo", &["node"]),
            Err(CommandError::Usage { usage: UNDO_USAGE })
        ));
        assert!(matches!(
            run("redo", &["node"]),
            Err(CommandError::Usage { usage: REDO_USAGE })
        ));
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
        assert_eq!(outcome.lines.len(), 8);
        assert!(outcome.lines[0].starts_with("colors set background gradient"));
        assert!(outcome.lines[1].starts_with("colors set frame"));
        assert!(outcome.lines[2].starts_with("colors set dialog"));
        assert!(outcome.lines[3].starts_with("colors set top"));
        assert!(outcome.lines[4].starts_with("colors set intermediate"));
        assert!(outcome.lines[5].starts_with("colors set highlighted"));
        assert!(outcome.lines[6].starts_with("colors set edge"));
        assert!(outcome.lines[7].starts_with("colors set console"));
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
    fn colors_set_frame_and_dialog_replace_the_chrome_surfaces() {
        let outcome = run("colors", &["set", "frame", "#182028"]).unwrap();
        // Every canonical line is printed, and the frame colour took the value.
        assert_eq!(outcome.lines[1], "colors set frame #182028");
        let palette = colors(outcome);
        assert_eq!(
            palette.background_frame,
            Color32::from_rgb(0x18, 0x20, 0x28)
        );
        // A frame change touches neither the raised surface nor the viewport.
        assert_eq!(
            palette.background_dialog,
            GuiColors::default().background_dialog
        );
        assert_eq!(palette.background, GuiColors::default().background);

        let outcome = run("colors", &["set", "dialog", "#303840"]).unwrap();
        assert_eq!(outcome.lines[2], "colors set dialog #303840");
        let palette = colors(outcome);
        assert_eq!(
            palette.background_dialog,
            Color32::from_rgb(0x30, 0x38, 0x40)
        );
        assert_eq!(
            palette.background_frame,
            GuiColors::default().background_frame
        );

        // The `#` is optional on input and the echo is canonical.
        let outcome = run("colors", &["set", "frame", "181818"]).unwrap();
        assert_eq!(outcome.lines[1], "colors set frame #181818");
        assert_eq!(
            colors(outcome).background_frame,
            Color32::from_rgb(0x18, 0x18, 0x18)
        );
    }

    #[test]
    fn colors_set_edge_replaces_the_drag_edge_colour() {
        let outcome = run("colors", &["set", "edge", "#9E9E9E"]).unwrap();
        assert_eq!(outcome.lines[6], "colors set edge #9E9E9E");
        let palette = colors(outcome);
        assert_eq!(palette.drag_edge, Color32::from_rgb(0x9E, 0x9E, 0x9E));
        // The surfaces are untouched by an edge change.
        assert_eq!(
            palette.background_frame,
            GuiColors::default().background_frame
        );
        assert_eq!(
            palette.background_dialog,
            GuiColors::default().background_dialog
        );
    }

    #[test]
    fn colors_set_top_intermediate_and_highlighted_replace_one_surface_each() {
        // The section, the well inside it and the chosen line: one line each, so the
        // log records exactly which surface changed.
        for (target, line, expected) in [
            ("top", 3, Color32::from_rgb(0x40, 0x42, 0x44)),
            ("intermediate", 4, Color32::from_rgb(0x38, 0x3A, 0x3C)),
            ("highlighted", 5, Color32::from_rgb(0x70, 0x72, 0x74)),
        ] {
            let hex = format!(
                "#{:02X}{:02X}{:02X}",
                expected.r(),
                expected.g(),
                expected.b()
            );
            let outcome = run("colors", &["set", target, &hex]).unwrap();
            assert_eq!(outcome.lines[line], format!("colors set {target} {hex}"));
            let palette = colors(outcome);
            match target {
                "top" => assert_eq!(palette.background_top, expected),
                "intermediate" => assert_eq!(palette.background_intermediate, expected),
                _ => assert_eq!(palette.background_highlighted, expected),
            }
            // One surface at a time: the other two keep their defaults.
            let defaults = GuiColors::default();
            for (surface, actual, default) in [
                ("top", palette.background_top, defaults.background_top),
                (
                    "intermediate",
                    palette.background_intermediate,
                    defaults.background_intermediate,
                ),
                (
                    "highlighted",
                    palette.background_highlighted,
                    defaults.background_highlighted,
                ),
            ] {
                if surface != target {
                    assert_eq!(actual, default, "`{target}` changed `{surface}` too");
                }
            }
        }

        // A missing or malformed colour is a usage error, not a silent no-op.
        assert!(run("colors", &["set", "top"]).is_err());
        assert!(run("colors", &["set", "intermediate", "#12345"]).is_err());
        assert!(run("colors", &["set", "highlighted", "grey"]).is_err());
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
            vec!["set", "frame"],
            vec!["set", "frame", "#12"],
            vec!["set", "frame", "#181818", "extra"],
            vec!["set", "dialog"],
            vec!["set", "dialog", "#nope"],
            vec!["set", "dialog", "#303030", "extra"],
            vec!["set", "edge"],
            vec!["set", "edge", "#12"],
            vec!["set", "edge", "#9E9E9E", "extra"],
            vec!["set", "nonsense"],
            vec!["reset", "now"],
            vec!["nonsense"],
        ] {
            assert!(run("colors", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn font_prints_the_current_sizes() {
        let both = run("font", &[]).unwrap();
        assert_eq!(both.lines, ["font menu size 13", "font console size 13"]);
        assert!(both.effects.is_empty());

        // A target on its own prints only that size.
        let menu = run("font", &["menu"]).unwrap();
        assert_eq!(menu.lines, ["font menu size 13"]);
        assert!(menu.effects.is_empty());

        let console = run("font", &["console"]).unwrap();
        assert_eq!(console.lines, ["font console size 13"]);
        assert!(console.effects.is_empty());
    }

    #[test]
    fn font_sets_clamps_and_resets_each_size_independently() {
        let set = run("font", &["menu", "size", "18"]).unwrap();
        // The whole canonical state is printed, like `colors set …`.
        assert_eq!(set.lines, ["font menu size 18", "font console size 13"]);
        assert_eq!(fonts(set).menu(), 18.0);

        let console = fonts(run("font", &["console", "size", "9"]).unwrap());
        assert_eq!(console.console(), 9.0);
        // The size that was not named keeps its value.
        assert_eq!(console.menu(), FONT_SIZE_DEFAULT);

        // Out-of-range values are pulled into the allowed range.
        assert_eq!(
            fonts(run("font", &["menu", "size", "1"]).unwrap()).menu(),
            FONT_SIZE_MIN
        );
        assert_eq!(
            fonts(run("font", &["console", "size", "999"]).unwrap()).console(),
            FONT_SIZE_MAX
        );

        // A reset only touches the size it names, and echoes the line it ran.
        let reset = run("font", &["console", "reset"]).unwrap();
        assert_eq!(reset.effects, [Effect::Fonts(FontSettings::default())]);
        assert_eq!(
            reset.lines.first().map(String::as_str),
            Some("font console reset")
        );
    }

    #[test]
    fn font_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            // The target is missing: a bare size is ambiguous now.
            vec!["size", "18"],
            vec!["menu", "18"],
            vec!["menu", "size"],
            vec!["menu", "size", "big"],
            vec!["menu", "size", "nan"],
            vec!["menu", "size", "inf"],
            vec!["menu", "size", "18", "extra"],
            vec!["menu", "reset", "now"],
            vec!["console", "nonsense"],
            vec!["nonsense", "size", "18"],
        ] {
            assert!(run("font", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn language_prints_the_current_language() {
        let outcome = run("language", &[]).unwrap();
        assert_eq!(outcome.lines, ["language en"]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn language_sets_the_interface_language() {
        assert_eq!(
            language_of(run("language", &["fr"]).unwrap()),
            Language::French
        );
        assert_eq!(
            language_of(run("language", &["English"]).unwrap()),
            Language::English
        );
        // The accepted value is echoed as the canonical English command.
        assert_eq!(run("language", &["french"]).unwrap().lines, ["language fr"]);
    }

    #[test]
    fn language_rejects_bad_arguments() {
        for args in [vec!["de"], vec!["en", "now"]] {
            assert!(run("language", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn ui_view_and_quit_publish_their_effects() {
        let outcome = run("ui", &["settings"]).unwrap();
        assert_eq!(outcome.effects, [Effect::OpenUiSettingsDialog]);

        let outcome = run("view", &["reset"]).unwrap();
        // A reset is also a projection change: the spawn pose is perspective.
        assert_eq!(
            outcome.effects,
            [
                Effect::ResetCamera,
                Effect::Projection(ViewProjection::Perspective)
            ]
        );
        assert_eq!(
            outcome.lines,
            ["camera reset", "view projection perspective"]
        );

        let outcome = run("quit", &[]).unwrap();
        assert_eq!(outcome.effects, [Effect::Exit]);
    }

    #[test]
    fn view_navigation_prints_the_current_style() {
        let outcome = run("view", &["navigation"]).unwrap();
        // The canonical English command, like `font menu` prints one size.
        assert_eq!(outcome.lines, ["view navigation viewer"]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn view_navigation_selects_a_style() {
        assert_eq!(
            navigation_of(run("view", &["navigation", "maya"]).unwrap()),
            NavigationStyle::Maya
        );

        // Parsing ignores case, and the accepted value is echoed canonically.
        let blender = run("view", &["navigation", "BLENDER"]).unwrap();
        assert_eq!(blender.lines, ["view navigation blender"]);
        assert_eq!(navigation_of(blender), NavigationStyle::Blender);

        let autocad = run("view", &["navigation", "AUTOCAD"]).unwrap();
        assert_eq!(autocad.lines, ["view navigation autocad"]);
        assert_eq!(navigation_of(autocad), NavigationStyle::AutoCad);
    }

    #[test]
    fn view_navigation_rejects_unknown_styles_and_bad_arguments() {
        for args in [
            vec!["navigation", "teapot"],
            vec!["navigation", "blender", "now"],
            vec!["reset", "now"],
            vec![],
            vec!["nonsense"],
        ] {
            assert!(run("view", &args).is_err(), "accepted {args:?}");
        }

        // An unknown style names the styles that are accepted.
        let error = run("view", &["navigation", "teapot"]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("blender, autocad, maya or viewer"),
            "{error}"
        );
    }

    #[test]
    fn sidebar_prints_the_whole_bar() {
        let outcome = run("sidebar", &[]).unwrap();
        assert_eq!(
            outcome.lines,
            [
                "sidebar show",
                "sidebar dock right",
                "sidebar tab geometry",
                "sidebar width 280",
            ]
        );
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn sidebar_shows_hides_and_toggles_the_bar() {
        let hidden = run("sidebar", &["hide"]).unwrap();
        assert_eq!(hidden.lines[0], "sidebar hide");
        let layout = sidebar_of(hidden);
        assert!(!layout.visible);
        // The rest of the bar is untouched.
        assert_eq!(layout.side, SidebarSide::Right);
        assert_eq!(layout.tab, SidebarTab::Geometry);

        assert!(sidebar_of(run("sidebar", &["show"]).unwrap()).visible);
        // `toggle` flips whatever is applied; the command sees a visible bar.
        assert!(!sidebar_of(run("sidebar", &["toggle"]).unwrap()).visible);
    }

    #[test]
    fn sidebar_docks_to_a_vertical_edge_and_shows_itself() {
        let docked = run("sidebar", &["dock", "right"]).unwrap();
        assert_eq!(docked.lines[1], "sidebar dock right");
        let layout = sidebar_of(docked);
        assert_eq!(layout.side, SidebarSide::Right);
        // Docking a hidden bar reveals it, like `console dock` does.
        assert!(layout.visible);

        // Parsing ignores case; the top and bottom edges are not sides of a column.
        assert_eq!(
            sidebar_of(run("sidebar", &["dock", "LEFT"]).unwrap()).side,
            SidebarSide::Left
        );
        let error = run("sidebar", &["dock", "bottom"]).unwrap_err();
        assert!(error.to_string().contains("left or right"), "{error}");
    }

    #[test]
    fn sidebar_selects_a_tab_and_shows_the_bar() {
        let selected = run("sidebar", &["tab", "sections"]).unwrap();
        assert_eq!(selected.lines[2], "sidebar tab sections");
        let layout = sidebar_of(selected);
        assert_eq!(layout.tab, SidebarTab::Sections);
        assert!(layout.visible);

        // Every tab is reachable by name, case-insensitively.
        for tab in SidebarTab::ALL {
            let name = tab.name().to_uppercase();
            assert_eq!(
                sidebar_of(run("sidebar", &["tab", &name]).unwrap()).tab,
                tab
            );
        }

        // An unknown tab names the accepted ones.
        let error = run("sidebar", &["tab", "mesh"]).unwrap_err();
        assert!(
            error.to_string().contains(SidebarTab::EXPECTED_NAMES),
            "{error}"
        );
    }

    #[test]
    fn sidebar_sets_a_clamped_width() {
        let wide = run("sidebar", &["width", "320"]).unwrap();
        assert_eq!(wide.lines[3], "sidebar width 320");
        assert_eq!(sidebar_of(wide).width, 320.0);

        // Out-of-range widths are pulled back into the range and echoed clamped.
        let tiny = run("sidebar", &["width", "1"]).unwrap();
        assert_eq!(tiny.lines[3], "sidebar width 160");
        assert_eq!(sidebar_of(tiny).width, 160.0);

        // A width that is not a number keeps the bar as it is.
        let error = run("sidebar", &["width", "wide"]).unwrap_err();
        assert!(error.to_string().contains("a width in points"), "{error}");
    }

    #[test]
    fn sidebar_rejects_bad_arguments() {
        for args in [
            &["nonsense"][..],
            &["dock"][..],
            &["dock", "left", "now"][..],
            &["tab"][..],
            &["tab", "loads", "now"][..],
            &["width"][..],
            &["width", "280", "now"][..],
            &["show", "now"][..],
        ] {
            assert!(run("sidebar", args).is_err(), "sidebar accepted {args:?}");
        }
    }

    #[test]
    fn unknown_subcommands_are_rejected() {
        for (name, args) in [
            ("ui", vec![]),
            ("ui", vec!["nonsense"]),
            ("ui", vec!["settings", "now"]),
            ("view", vec![]),
            ("view", vec!["orbit"]),
            ("quit", vec!["now"]),
            ("clear", vec!["all"]),
        ] {
            assert!(run(name, &args).is_err(), "{name} accepted {args:?}");
        }
    }

    #[test]
    fn settings_prints_the_whole_layout_and_asks_for_a_save() {
        let paths = test_paths();

        let printed = run_with_settings("settings", &["path"], paths).unwrap();
        assert_eq!(
            printed.lines,
            [
                format!("settings folder: {}", paths.folder.unwrap().display()),
                format!("settings current: {}", paths.current.unwrap().display()),
                format!("settings defaults: {}", paths.defaults.unwrap().display()),
            ]
        );
        assert!(printed.effects.is_empty());

        let saved = run_with_settings("settings", &["save"], paths).unwrap();
        assert_eq!(saved.effects, [Effect::SaveSettings]);
        // Whether the file was written is the dispatcher's line, not the command's.
        assert!(saved.lines.is_empty());
    }

    #[test]
    fn settings_save_as_writes_a_snapshot_and_refuses_the_defaults() {
        let paths = test_paths();
        let folder = paths.folder.unwrap();

        let saved = run_with_settings("settings", &["save", "as", "ada"], paths).unwrap();
        assert_eq!(
            saved.effects,
            [Effect::SaveSettingsAs(Some(folder.join("ada.toml")))]
        );
        assert!(saved.lines.is_empty());

        // Without a file the save dialog is opened instead.
        let dialog = run_with_settings("settings", &["save", "as"], paths).unwrap();
        assert_eq!(dialog.effects, [Effect::SaveSettingsAs(None)]);

        // The read-only defaults file is refused before the store sees it.
        for name in ["defaults", "defaults.toml"] {
            let error = run_with_settings("settings", &["save", "as", name], paths).unwrap_err();
            assert!(error.to_string().contains("read-only"), "{name}: {error}");
        }
    }

    #[test]
    fn settings_load_names_a_file_or_opens_the_dialog() {
        let paths = test_paths();
        let folder = paths.folder.unwrap();

        let loaded = run_with_settings("settings", &["load", "ada"], paths).unwrap();
        assert_eq!(
            loaded.effects,
            [Effect::LoadSettings(Some(folder.join("ada.toml")))]
        );

        let dialog = run_with_settings("settings", &["load"], paths).unwrap();
        assert_eq!(dialog.effects, [Effect::LoadSettings(None)]);

        // The defaults file may be loaded: that is the "back to the defaults" path.
        let defaults = run_with_settings("settings", &["load", "defaults"], paths).unwrap();
        assert_eq!(
            defaults.effects,
            [Effect::LoadSettings(Some(
                paths.defaults.unwrap().to_path_buf()
            ))]
        );

        // An absolute path is used as typed.
        let absolute = if cfg!(windows) {
            r"C:\profiles\ada.toml"
        } else {
            "/profiles/ada.toml"
        };
        let loaded = run_with_settings("settings", &["load", absolute], paths).unwrap();
        assert_eq!(
            loaded.effects,
            [Effect::LoadSettings(Some(PathBuf::from(absolute)))]
        );
    }

    #[test]
    fn settings_is_unavailable_without_a_configuration_folder() {
        for args in [
            &["path"][..],
            &["save"][..],
            &["save", "as"][..],
            &["save", "as", "ada"][..],
            &["load"][..],
            &["load", "ada"][..],
        ] {
            let error = run("settings", args).unwrap_err();
            assert!(
                error.to_string().contains("not available"),
                "{args:?} produced {error}"
            );
        }
    }

    #[test]
    fn settings_rejects_bad_arguments() {
        for args in [
            vec![],
            vec!["nonsense"],
            vec!["path", "now"],
            vec!["save", "now"],
            vec!["save", "as", "a", "b"],
            vec!["load", "a", "b"],
            vec!["load", "   "],
            vec!["reset"],
        ] {
            assert!(
                run_with_settings("settings", &args, test_paths()).is_err(),
                "accepted {args:?}"
            );
        }
    }

    #[test]
    fn view_axis_publishes_the_axis_to_align_to() {
        let outcome = run("view", &["axis", "z"]).unwrap();
        assert_eq!(outcome.effects, [Effect::ViewAxis(ViewAxis::PosZ)]);
        assert_eq!(outcome.lines, ["view axis z"]);

        // Case is ignored, and the applied value is echoed canonically.
        let negative = run("view", &["axis", "-Y"]).unwrap();
        assert_eq!(negative.effects, [Effect::ViewAxis(ViewAxis::NegY)]);
        assert_eq!(negative.lines, ["view axis -y"]);
    }

    #[test]
    fn view_axis_rejects_bad_arguments() {
        for args in [
            vec!["axis"],
            vec!["axis", "w"],
            vec!["axis", "x", "now"],
            vec!["axis", ""],
        ] {
            assert!(run("view", &args).is_err(), "accepted {args:?}");
        }
        // An unknown axis names the axes that are accepted.
        let error = run("view", &["axis", "w"]).unwrap_err();
        assert!(
            error.to_string().contains("x, -x, y, -y, z or -z"),
            "{error}"
        );
    }

    #[test]
    fn view_projection_prints_and_sets_the_mode() {
        let printed = run("view", &["projection"]).unwrap();
        // A piece of state, so it prints the canonical command.
        assert_eq!(printed.lines, ["view projection perspective"]);
        assert!(printed.effects.is_empty());

        let parallel = run("view", &["projection", "PARALLEL"]).unwrap();
        assert_eq!(
            parallel.effects,
            [Effect::Projection(ViewProjection::Parallel)]
        );
        assert_eq!(parallel.lines, ["view projection parallel"]);
    }

    #[test]
    fn view_projection_rejects_unknown_modes() {
        for args in [
            vec!["projection", "ortho"],
            vec!["projection", "parallel", "now"],
        ] {
            assert!(run("view", &args).is_err(), "accepted {args:?}");
        }
        let error = run("view", &["projection", "ortho"]).unwrap_err();
        assert!(
            error.to_string().contains("perspective or parallel"),
            "{error}"
        );
    }

    #[test]
    fn gizmo_prints_its_current_placement() {
        let outcome = run("gizmo", &[]).unwrap();
        assert_eq!(outcome.lines, ["gizmo corner top-right", "gizmo size 96"]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn gizmo_sets_the_corner_and_the_size() {
        let corner = gizmo_of(run("gizmo", &["corner", "bottom-left"]).unwrap());
        assert_eq!(corner.corner, GizmoCorner::BottomLeft);
        // The size is untouched, and both canonical lines are printed.
        assert_eq!(corner.size(), GIZMO_SIZE_DEFAULT);

        let sized = run("gizmo", &["size", "140"]).unwrap();
        assert_eq!(sized.lines, ["gizmo corner top-right", "gizmo size 140"]);
        assert_eq!(gizmo_of(sized).size(), 140.0);

        // Out-of-range sizes are pulled into the allowed range.
        assert_eq!(
            gizmo_of(run("gizmo", &["size", "1"]).unwrap()).size(),
            GIZMO_SIZE_MIN
        );
        assert_eq!(
            gizmo_of(run("gizmo", &["size", "9999"]).unwrap()).size(),
            GIZMO_SIZE_MAX
        );
    }

    #[test]
    fn gizmo_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["corner"],
            vec!["corner", "middle"],
            vec!["corner", "top-left", "now"],
            vec!["size"],
            vec!["size", "big"],
            vec!["size", "nan"],
            vec!["size", "140", "extra"],
        ] {
            assert!(run("gizmo", &args).is_err(), "accepted {args:?}");
        }
        // An unknown corner names the corners that are accepted.
        let error = run("gizmo", &["corner", "middle"]).unwrap_err();
        assert!(error.to_string().contains("top-right"), "{error}");
    }

    #[test]
    fn nodes_prints_and_changes_the_marker_size() {
        // Printing changes nothing and reproduces every value the group shows.
        let printed = run("nodes", &[]).unwrap();
        assert_eq!(
            printed.lines,
            [
                "nodes size 10",
                "nodes color #F2A01E",
                "nodes hover diameter 6",
                "nodes hover color #F6C16C",
                "nodes selection diameter 10",
                "nodes selection color #FFFFFF",
            ]
        );
        assert!(printed.effects.is_empty(), "printing must change nothing");

        // A size reaches the display and is echoed as the command that set it.
        let sized = run("nodes", &["size", "4.5"]).unwrap();
        assert_eq!(sized.lines, ["nodes size 4.5"]);
        assert_eq!(nodes_of(sized).size(), 4.5);

        // `0` is a legal size: it hides the markers.
        assert_eq!(nodes_of(run("nodes", &["size", "0"]).unwrap()).size(), 0.0);
        assert_eq!(
            nodes_of(run("nodes", &["size", "0"]).unwrap()).radius(),
            0.0
        );

        // Out-of-range sizes are pulled into the range, and a finer value is rounded to
        // the resolution the field offers - so the printed line reproduces it.
        assert_eq!(
            nodes_of(run("nodes", &["size", "99"]).unwrap()).size(),
            NODE_SIZE_MAX
        );
        assert_eq!(
            nodes_of(run("nodes", &["size", "-2"]).unwrap()).size(),
            NODE_SIZE_MIN
        );
        assert_eq!(
            nodes_of(run("nodes", &["size", "3.33"]).unwrap()).size(),
            3.3
        );
        assert_eq!(
            run("nodes", &["size", "3.33"]).unwrap().lines,
            ["nodes size 3.3"]
        );
    }

    #[test]
    fn nodes_shapes_the_hover_and_selection_circles() {
        // The bare form of each circle prints the pair that reproduces it.
        assert_eq!(
            run("nodes", &["hover"]).unwrap().lines,
            ["nodes hover diameter 6", "nodes hover color #F6C16C"]
        );
        assert_eq!(
            run("nodes", &["selection"]).unwrap().lines,
            [
                "nodes selection diameter 10",
                "nodes selection color #FFFFFF"
            ]
        );

        // A diameter reaches the display, in points, and is echoed as the line that set it.
        let hover = run("nodes", &["hover", "diameter", "12.34"]).unwrap();
        assert_eq!(hover.lines, ["nodes hover diameter 12.3"]);
        let display = nodes_of(hover);
        assert_eq!(display.hover_diameter(), 12.3);
        // ... and it leaves both the marker and the other circle alone.
        assert_eq!(display.size(), NODE_SIZE_DEFAULT);
        assert_eq!(display.selection_diameter(), 10.0);

        // `0` is legal: the circle sits on the marker itself. Out-of-range values are
        // pulled into the range.
        assert_eq!(
            nodes_of(run("nodes", &["selection", "diameter", "0"]).unwrap()).selection_diameter(),
            0.0
        );
        assert_eq!(
            nodes_of(run("nodes", &["selection", "diameter", "999"]).unwrap()).selection_diameter(),
            40.0
        );

        // A colour is echoed uppercase, with or without the `#` on input.
        let painted = run("nodes", &["selection", "color", "00ff80"]).unwrap();
        assert_eq!(painted.lines, ["nodes selection color #00FF80"]);
        assert_eq!(
            nodes_of(painted).selection_color(),
            Color32::from_rgb(0x00, 0xFF, 0x80)
        );
        let hovered = run("nodes", &["hover", "color", "#123456"]).unwrap();
        assert_eq!(hovered.lines, ["nodes hover color #123456"]);
        assert_eq!(
            nodes_of(hovered).hover_color(),
            Color32::from_rgb(0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn nodes_paints_every_marker_with_one_colour() {
        // The colour is global: one line repaints the whole model, and the `#` is
        // optional on input while the echo is uppercase - so the line reproduces it.
        let painted = run("nodes", &["color", "00ff00"]).unwrap();
        assert_eq!(painted.lines, ["nodes color #00FF00"]);
        let display = nodes_of(painted);
        assert_eq!(display.color(), Color32::from_rgb(0x00, 0xFF, 0x00));
        // ... and it never touches the size.
        assert_eq!(display.size(), NODE_SIZE_DEFAULT);

        // A colour picked in a project whose markers are 4.5 cm across keeps that size.
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            nodes: NodeDisplay {
                size: 4.5,
                ..NodeDisplay::default()
            },
            ..context_of(&registry, &model)
        };
        let args = ["color", "#123456"].map(str::to_owned);
        let outcome = (registry.find("nodes").expect("registered").run)(&context, &args).unwrap();
        assert_eq!(outcome.lines, ["nodes color #123456"]);
        let display = nodes_of(outcome);
        assert_eq!(display.color(), Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(display.size(), 4.5);
    }

    #[test]
    fn nodes_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["size"],
            vec!["size", "big"],
            vec!["size", "nan"],
            vec!["size", "4", "extra"],
            vec!["color"],
            vec!["color", "grey"],
            vec!["color", "#12345"],
            vec!["color", "#123456", "extra"],
            // A circle needs an attribute, and the attribute needs its value.
            vec!["hover", "nonsense"],
            vec!["hover", "diameter"],
            vec!["hover", "diameter", "big"],
            vec!["hover", "diameter", "4", "extra"],
            vec!["hover", "color", "grey"],
            vec!["selection", "nonsense"],
            vec!["selection", "color"],
            vec!["selection", "diameter", "4", "extra"],
        ] {
            assert!(run("nodes", &args).is_err(), "accepted {args:?}");
        }
        // A rejected size names what it wanted, and a rejected colour says so.
        let error = run("nodes", &["size", "big"]).unwrap_err();
        assert!(error.to_string().contains("size in centimetres"), "{error}");
        let error = run("nodes", &["color", "grey"]).unwrap_err();
        assert!(error.to_string().contains("#rrggbb"), "{error}");
        let error = run("nodes", &["selection", "diameter", "big"]).unwrap_err();
        assert!(error.to_string().contains("diameter in points"), "{error}");
    }

    #[test]
    fn grid_prints_its_current_settings() {
        let outcome = run("grid", &[]).unwrap();
        assert_eq!(
            outcome.lines,
            [
                "grid show",
                "grid scale 1",
                "grid subdivision 10",
                "grid fade 200",
                "grid color minor #646464",
                "grid color major #5A5A5A",
            ]
        );
        assert!(outcome.effects.is_empty(), "printing must change nothing");
    }

    #[test]
    fn grid_shows_hides_and_toggles_itself() {
        assert!(!grid_of(run("grid", &["hide"]).unwrap()).visible);
        assert!(grid_of(run("grid", &["show"]).unwrap()).visible);
        // The default grid is visible, so a toggle hides it.
        assert!(!grid_of(run("grid", &["toggle"]).unwrap()).visible);

        // A change prints the state it applied, so the log is the truth.
        let hidden = run("grid", &["hide"]).unwrap();
        assert_eq!(hidden.lines[0], "grid hide");
    }

    #[test]
    fn grid_sets_the_cell_size_and_the_subdivisions() {
        let scaled = run("grid", &["scale", "2.5"]).unwrap();
        assert_eq!(scaled.lines[1], "grid scale 2.5");
        assert_eq!(grid_of(scaled).scale(), 2.5);

        // Out-of-range numbers are pulled into the allowed range.
        assert_eq!(
            grid_of(run("grid", &["scale", "0"]).unwrap()).scale(),
            GRID_SCALE_MIN
        );
        assert_eq!(
            grid_of(run("grid", &["scale", "9999"]).unwrap()).scale(),
            GRID_SCALE_MAX
        );
        assert_eq!(
            grid_of(run("grid", &["subdivision", "0"]).unwrap()).subdivision(),
            GRID_SUBDIVISION_MIN
        );
        assert_eq!(
            grid_of(run("grid", &["subdivision", "1000"]).unwrap()).subdivision(),
            GRID_SUBDIVISION_MAX
        );
        // Changing one number leaves the others alone.
        let subdivisions = grid_of(run("grid", &["subdivision", "4"]).unwrap());
        assert_eq!(subdivisions.subdivision(), 4);
        assert_eq!(subdivisions.scale(), GRID_SCALE_DEFAULT);
    }

    #[test]
    fn grid_sets_the_fading_distance() {
        let faded = run("grid", &["fade", "80"]).unwrap();
        assert_eq!(faded.lines[3], "grid fade 80");
        assert_eq!(grid_of(faded).fade(), 80.0);

        // Out-of-range distances are pulled into the allowed range, and the other
        // numbers are untouched.
        let too_small = grid_of(run("grid", &["fade", "0"]).unwrap());
        assert_eq!(too_small.fade(), GRID_FADE_MIN);
        assert_eq!(too_small.scale(), GRID_SCALE_DEFAULT);
        assert_eq!(
            grid_of(run("grid", &["fade", "100000"]).unwrap()).fade(),
            GRID_FADE_MAX
        );
    }

    #[test]
    fn grid_sets_each_colour_by_name() {
        for target in GridColorTarget::ALL {
            let outcome = run("grid", &["color", target.name(), "#102030"]).unwrap();
            let applied = grid_of(outcome);
            assert_eq!(
                applied.colors.get(target),
                Color32::from_rgb(0x10, 0x20, 0x30),
                "{target:?}"
            );
            // The other grey is untouched.
            for other in GridColorTarget::ALL {
                if other != target {
                    assert_eq!(
                        applied.colors.get(other),
                        GridColors::default().get(other),
                        "{other:?} moved with {target:?}"
                    );
                }
            }
        }

        // The colour names are case-insensitive on the command line.
        let upper = grid_of(run("grid", &["color", "MINOR", "ff0000"]).unwrap());
        assert_eq!(upper.colors.minor, Color32::from_rgb(0xFF, 0x00, 0x00));
    }

    #[test]
    fn grid_refuses_to_recolour_the_axis_lines() {
        // The red `X` and green `Y` axes are the orientation cue: the command has
        // no target for them, in any spelling.
        for name in ["axis-x", "axis-y", "x", "y", "axis", "axes"] {
            let error = run("grid", &["color", name, "#00FF00"]).unwrap_err();
            assert!(
                error.to_string().contains("minor or major"),
                "`{name}` was not rejected as an axis colour: {error}"
            );
        }
    }

    #[test]
    fn grid_reset_puts_every_field_back() {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            grid: GridSettings {
                visible: false,
                scale: 4.0,
                subdivision: 3,
                fade: 30.0,
                colors: GridColors {
                    minor: Color32::from_rgb(1, 2, 3),
                    ..GridColors::default()
                },
            },
            ..context_of(&registry, &model)
        };
        let outcome = grid(&context, &["reset".to_owned()]).unwrap();

        let applied = grid_of(outcome);
        assert_eq!(applied, GridSettings::default());
        assert_eq!(applied.colors.minor, GridColors::default().minor);
    }

    #[test]
    fn grid_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["scale"],
            vec!["scale", "big"],
            vec!["scale", "nan"],
            vec!["scale", "2", "extra"],
            vec!["subdivision"],
            vec!["subdivision", "-2"],
            vec!["subdivision", "2.5"],
            vec!["fade"],
            vec!["fade", "far"],
            vec!["fade", "nan"],
            vec!["fade", "80", "extra"],
            vec!["color"],
            vec!["color", "minor"],
            vec!["color", "outline", "#102030"],
            vec!["color", "minor", "not-a-colour"],
            vec!["show", "now"],
            vec!["reset", "now"],
        ] {
            assert!(run("grid", &args).is_err(), "accepted {args:?}");
        }

        // An unknown colour names the ones that are accepted...
        let error = run("grid", &["color", "outline", "#102030"]).unwrap_err();
        assert!(error.to_string().contains("minor or major"), "{error}");
        // ... and a bad number says what it expected.
        let error = run("grid", &["scale", "big"]).unwrap_err();
        assert!(
            error.to_string().contains("a cell size in units"),
            "{error}"
        );
        let error = run("grid", &["fade", "far"]).unwrap_err();
        assert!(
            error.to_string().contains("a fading distance in units"),
            "{error}"
        );
    }

    #[test]
    fn snap_prints_the_current_modes_and_changes_nothing() {
        let outcome = run("snap", &[]).unwrap();
        assert_eq!(outcome.lines, ["snap grid off"]);
        assert!(outcome.effects.is_empty(), "printing must change nothing");

        // Naming the target without an action only asks for its state.
        let asked = run("snap", &["grid"]).unwrap();
        assert_eq!(asked.lines, ["snap grid off"]);
        assert!(asked.effects.is_empty());
    }

    #[test]
    fn snap_turns_the_grid_snapping_mode_on_and_off() {
        let on = run("snap", &["grid", "on"]).unwrap();
        assert_eq!(on.lines, ["snap grid on"]);
        assert!(snap_of(on).grid);

        let off = run("snap", &["grid", "off"]).unwrap();
        assert_eq!(off.lines, ["snap grid off"]);
        assert!(!snap_of(off).grid);

        // The mode starts switched off, so a `toggle` - the line the status bar
        // icon queues - turns it on.
        assert!(!SnapSettings::default().grid);
        assert!(snap_of(run("snap", &["grid", "toggle"]).unwrap()).grid);
    }

    #[test]
    fn snap_rejects_bad_arguments() {
        for args in [
            vec!["object"],
            vec!["grid", "sideways"],
            vec!["grid", "on", "extra"],
            vec!["on"],
        ] {
            assert!(run("snap", &args).is_err(), "accepted {args:?}");
        }
    }

    /// The contextual menu appearance an outcome applies.
    fn menu_of(outcome: CommandOutcome) -> MenuSettings {
        match only_effect(outcome) {
            Effect::Menu(settings) => settings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    #[test]
    fn menu_prints_the_current_appearance() {
        let outcome = run("menu", &[]).unwrap();
        assert_eq!(
            outcome.lines,
            [
                "menu background #1B1B1F 0.85",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn menu_sets_the_background_and_opacity() {
        let set = run("menu", &["background", "#102030", "0.5"]).unwrap();
        assert_eq!(
            set.lines,
            [
                "menu background #102030 0.5",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );
        let settings = menu_of(set);
        assert_eq!(settings.background, Color32::from_rgb(0x10, 0x20, 0x30));
        assert_eq!(settings.opacity(), 0.5);

        // Out-of-range opacities are pulled into the allowed range.
        assert_eq!(
            menu_of(run("menu", &["background", "#000000", "0"]).unwrap()).opacity(),
            MENU_OPACITY_MIN
        );
        assert_eq!(
            menu_of(run("menu", &["background", "#000000", "7"]).unwrap()).opacity(),
            MENU_OPACITY_MAX
        );
    }

    #[test]
    fn menu_sets_the_text_colour_and_size() {
        let text = run("menu", &["text", "#F0E0D0"]).unwrap();
        assert_eq!(
            text.lines,
            [
                "menu background #1B1B1F 0.85",
                "menu text #F0E0D0",
                "menu font size 13"
            ]
        );
        assert_eq!(menu_of(text).text, Color32::from_rgb(0xF0, 0xE0, 0xD0));

        let sized = run("menu", &["font", "size", "20"]).unwrap();
        assert_eq!(
            sized.lines,
            [
                "menu background #1B1B1F 0.85",
                "menu text #EBEBEB",
                "menu font size 20"
            ]
        );
        assert_eq!(menu_of(sized).font_size(), 20.0);

        // The same limits as every other text size.
        assert_eq!(
            menu_of(run("menu", &["font", "size", "1"]).unwrap()).font_size(),
            FONT_SIZE_MIN
        );
        assert_eq!(
            menu_of(run("menu", &["font", "size", "999"]).unwrap()).font_size(),
            FONT_SIZE_MAX
        );

        // `reset` restores the defaults and echoes the line it ran.
        let reset = run("menu", &["reset"]).unwrap();
        assert_eq!(reset.effects, [Effect::Menu(MenuSettings::default())]);
        assert_eq!(reset.lines[0], "menu reset");
        assert_eq!(reset.lines[1], "menu background #1B1B1F 0.85");
        assert_eq!(reset.lines[3], "menu font size 13");
    }

    #[test]
    fn menu_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["background"],
            vec!["background", "#102030"],
            vec!["background", "#102030", "half"],
            vec!["background", "#102030", "nan"],
            vec!["background", "#12", "0.5"],
            vec!["background", "#102030", "0.5", "extra"],
            vec!["text"],
            vec!["text", "#12"],
            vec!["text", "#102030", "extra"],
            vec!["font"],
            vec!["font", "size"],
            vec!["font", "size", "big"],
            vec!["font", "colour", "20"],
            vec!["font", "size", "20", "extra"],
            vec!["reset", "now"],
        ] {
            assert!(run("menu", &args).is_err(), "accepted {args:?}");
        }
        // A bad opacity says which range it expects.
        let error = run("menu", &["background", "#102030", "half"]).unwrap_err();
        assert!(error.to_string().contains("opacity"), "{error}");
    }

    #[test]
    fn units_prints_the_current_display_units() {
        let outcome = run("units", &[]).unwrap();
        assert_eq!(
            outcome.lines,
            ["units length m", "units angle rad", "units force kN"]
        );
        // The print form changes nothing.
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn units_sets_each_family_and_prints_the_result() {
        let length = units_of(run("units", &["length", "MM"]).unwrap());
        assert_eq!(length.length, LengthUnit::Millimeter);
        assert_eq!(length.angle, AngleUnit::Radian);
        assert_eq!(length.force, ForceUnit::KiloNewton);

        let angle = units_of(run("units", &["angle", "deg"]).unwrap());
        assert_eq!(angle.angle, AngleUnit::Degree);
        assert_eq!(angle.length, LengthUnit::Meter);

        let force = units_of(run("units", &["force", "daN"]).unwrap());
        assert_eq!(force.force, ForceUnit::DecaNewton);
        assert_eq!(force.angle, AngleUnit::Radian);

        // The accepted result prints all three canonical lines.
        let outcome = run("units", &["force", "N"]).unwrap();
        assert_eq!(outcome.lines.len(), 3);
        assert_eq!(outcome.lines[2], "units force N");
    }

    #[test]
    fn units_opens_the_dialog() {
        let outcome = run("units", &["dialog"]).unwrap();
        assert_eq!(only_effect(outcome), Effect::OpenUnitsDialog);
    }

    #[test]
    fn units_rejects_bad_arguments() {
        for args in [
            vec!["length"],
            vec!["length", "km"],
            vec!["length", "m", "cm"],
            vec!["angle", "grad"],
            vec!["force", "lbf"],
            vec!["dialog", "now"],
            vec!["nonsense"],
        ] {
            assert!(run("units", &args).is_err(), "accepted {args:?}");
        }
        // A bad unit names the accepted symbols.
        let error = run("units", &["length", "km"]).unwrap_err();
        assert!(error.to_string().contains("m, cm or mm"), "{error}");
    }

    /// The model change an outcome carries, with the line that names it.
    fn model_change(outcome: CommandOutcome) -> (ModelEdit, String) {
        match only_effect(outcome) {
            Effect::Model { edit, label } => (edit, label),
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// A model holding a single node at `(1, 2, 0)`, so id `1` exists.
    fn model_with_a_node() -> Model {
        let mut model = Model::default();
        model
            .apply(&ModelEdit::Add(Node::at(
                NodeId::new(1),
                DVec3::new(1.0, 2.0, 0.0),
            )))
            .unwrap();
        model
    }

    #[test]
    fn model_adds_a_node_with_the_id_the_model_hands_out() {
        let model = Model::default();
        let outcome = run_with_model("model", &["node", "add", "1.5", "2", "0"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 added at (1.5, 2, 0)"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "node 1 added at (1.5, 2, 0)");
        let ModelEdit::Add(node) = edit else {
            panic!("`add` did not add a node");
        };
        assert_eq!(node.id, NodeId::new(1));
        assert_eq!(node.position, DVec3::new(1.5, 2.0, 0.0));
    }

    #[test]
    fn model_add_takes_the_next_id() {
        let model = model_with_a_node();
        let outcome = run_with_model("model", &["node", "add", "0", "0", "3"], &model)
            .expect("three coordinates are what `add` takes");
        assert_eq!(outcome.lines, ["node 2 added at (0, 0, 3)"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::Add(node) = edit else {
            panic!("`add` did not add a node");
        };
        assert_eq!(node.id, NodeId::new(2));
        assert_eq!(node.position, DVec3::new(0.0, 0.0, 3.0));
    }

    #[test]
    fn model_moves_an_existing_node() {
        let model = model_with_a_node();

        let outcome =
            run_with_model("model", &["node", "move", "1", "4", "5", "6"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 moved to (4, 5, 6)"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::Update { before, after } = edit else {
            panic!("`move` did not update a node");
        };
        assert_eq!(before.position, DVec3::new(1.0, 2.0, 0.0));
        assert_eq!(after.position, DVec3::new(4.0, 5.0, 6.0));
        assert_eq!(after.id, before.id, "a move never renames the node");
    }

    #[test]
    fn model_move_with_no_node_opens_the_dialog_of_the_selection() {
        let model = model_with_two_nodes();

        // Nothing selected: the dialog would have nothing to move, and the line says so.
        let error = run_with_model("model", &["node", "move"], &model).unwrap_err();
        assert!(error.to_string().contains(NO_SELECTION_TO_MOVE), "{error}");

        // With a selection the bare form asks the bus for the dialog, and prints what it
        // did - the menu item queues exactly this line.
        let outcome = run_with_selection("model", &["node", "move"], &model, &[1, 2]).unwrap();
        assert_eq!(outcome.lines, ["opened the Move Nodes dialog"]);
        assert_eq!(only_effect(outcome), Effect::OpenMoveNodesDialog);
    }

    #[test]
    fn model_deletes_a_node_with_the_record_that_was_there() {
        let model = model_with_a_node();
        let outcome = run_with_model("model", &["node", "delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 deleted"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::Remove(node) = edit else {
            panic!("`delete` did not remove a node");
        };
        assert_eq!(node.id, NodeId::new(1));
        assert_eq!(node.position, DVec3::new(1.0, 2.0, 0.0));
    }

    #[test]
    fn model_lists_the_nodes_in_id_order_and_says_when_there_are_none() {
        assert_eq!(run("model", &[]).unwrap().lines, [NO_NODES]);
        assert_eq!(run("model", &["node"]).unwrap().lines, [NO_NODES]);
        assert_eq!(run("model", &["node", "list"]).unwrap().lines, [NO_NODES]);
        // Reading the model changes nothing.
        assert!(run("model", &["node", "list"]).unwrap().effects.is_empty());

        let model = model_with_a_node();
        assert_eq!(
            run_with_model("model", &["node", "list"], &model)
                .unwrap()
                .lines,
            ["node 1 at (1, 2, 0)"]
        );
    }

    #[test]
    fn model_coordinates_are_typed_in_the_project_unit() {
        // A project measured in centimetres stores metres: `100 cm` is one metre, and
        // the line it prints reads back in centimetres.
        let model = Model::default();
        let registry = CommandRegistry::default();
        let context = CommandContext {
            units: UnitSettings {
                length: LengthUnit::Centimeter,
                ..UnitSettings::default()
            },
            ..context_of(&registry, &model)
        };
        let args = ["node", "add", "100", "50", "0"].map(str::to_owned);
        let outcome = (registry.find("model").expect("registered").run)(&context, &args).unwrap();
        assert_eq!(outcome.lines, ["node 1 added at (100, 50, 0)"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::Add(node) = edit else {
            panic!("`add` did not add a node");
        };
        assert_eq!(node.position, DVec3::new(1.0, 0.5, 0.0));
    }

    #[test]
    fn model_arms_and_disarms_the_node_tool() {
        assert_eq!(
            run("model", &["node", "tool"]).unwrap().lines,
            ["model node tool off"]
        );
        let outcome = run("model", &["node", "tool", "on"]).unwrap();
        assert_eq!(outcome.lines, ["model node tool on"]);
        assert_eq!(only_effect(outcome), Effect::Tool(NodeTool { armed: true }));

        // `toggle` flips whatever mode is in use.
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            tool: NodeTool { armed: true },
            ..context_of(&registry, &model)
        };
        let args = ["node", "tool", "toggle"].map(str::to_owned);
        let outcome = (registry.find("model").expect("registered").run)(&context, &args).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::Tool(NodeTool { armed: false })
        );
    }

    #[test]
    fn model_rejects_bad_arguments_and_unknown_ids() {
        let model = model_with_a_node();
        for args in [
            vec!["member"],
            vec!["node", "nonsense"],
            vec!["node", "add"],
            vec!["node", "add", "1"],
            vec!["node", "add", "1", "2"],
            vec!["node", "add", "1", "2", "0", "#123456"],
            vec!["node", "add", "1", "two", "0"],
            vec!["node", "color", "1", "#123456"],
            vec!["node", "move", "1", "2", "3"],
            vec!["node", "delete"],
            vec!["node", "list", "now"],
            vec!["node", "tool", "maybe"],
            vec!["node", "tool", "on", "off"],
        ] {
            assert!(
                run_with_model("model", &args, &model).is_err(),
                "accepted {args:?}"
            );
        }

        // An id the model does not hold names what was expected instead of failing
        // silently.
        let error = run_with_model("model", &["node", "delete", "9"], &model).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing node"),
            "{error}"
        );
        let error =
            run_with_model("model", &["node", "move", "one", "0", "0", "0"], &model).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing node"),
            "{error}"
        );
    }

    #[test]
    fn nodetable_prints_the_lines_that_reproduce_it() {
        assert_eq!(
            run("nodetable", &[]).unwrap().lines,
            ["nodetable hide", "nodetable width 320"]
        );
    }

    #[test]
    fn nodetable_shows_hides_toggles_and_resizes_the_panel() {
        let outcome = run("nodetable", &["show"]).unwrap();
        assert_eq!(outcome.lines, ["nodetable visible"]);
        assert!(node_table_of(outcome).visible);

        // The default is hidden, so `toggle` shows it.
        let outcome = run("nodetable", &["toggle"]).unwrap();
        assert_eq!(outcome.lines, ["nodetable visible"]);
        assert!(node_table_of(outcome).visible);

        // A width is clamped into the panel's range and shows the table.
        let outcome = run("nodetable", &["width", "5000"]).unwrap();
        assert_eq!(outcome.lines, ["nodetable width 720 points"]);
        let layout = node_table_of(outcome);
        assert!(layout.visible, "a width shows the table");
        assert_eq!(layout.width(), 720.0);

        let outcome = run("nodetable", &["hide"]).unwrap();
        assert_eq!(outcome.lines, ["nodetable hidden"]);
        assert!(!node_table_of(outcome).visible);
    }

    #[test]
    fn nodetable_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["show", "now"],
            vec!["width"],
            vec!["width", "wide"],
            vec!["width", "0"],
            vec!["width", "400", "500"],
        ] {
            assert!(run("nodetable", &args).is_err(), "accepted {args:?}");
        }
    }

    /// A model holding nodes `1` and `2`.
    fn model_with_two_nodes() -> Model {
        let mut model = model_with_a_node();
        model
            .apply(&ModelEdit::Add(Node::at(
                NodeId::new(2),
                DVec3::new(-1.0, 0.0, 2.0),
            )))
            .unwrap();
        model
    }

    /// A selection of the given node ids.
    fn selected(ids: &[u64]) -> NodeSelection {
        let mut selection = NodeSelection::default();
        selection.replace(ids.iter().copied().map(NodeId::new).collect());
        selection
    }

    /// Runs `select` with `args` against `model` and `selection`.
    fn run_select(
        args: &[&str],
        model: &Model,
        selection: NodeSelection,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            selection,
            ..context_of(&registry, model)
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (registry.find("select").expect("registered").run)(&context, &args)
    }

    /// Runs `name` with `args` against `model` and a selection of `ids`.
    fn run_with_selection(
        name: &str,
        args: &[&str],
        model: &Model,
        ids: &[u64],
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            selection: selected(ids),
            ..context_of(&registry, model)
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (registry.find(name).expect("command is registered").run)(&context, &args)
    }

    /// The selection an outcome applies.
    fn selection_of(outcome: CommandOutcome) -> BTreeSet<NodeId> {
        match only_effect(outcome) {
            Effect::Selection(selected) => selected,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    #[test]
    fn select_prints_the_line_that_restores_the_selection_it_has() {
        let model = model_with_two_nodes();

        assert_eq!(
            run_select(&[], &model, NodeSelection::default())
                .unwrap()
                .lines,
            ["select clear"]
        );
        // The ids are printed in id order, whatever order they were picked in.
        let outcome = run_select(&[], &model, selected(&[2, 1])).unwrap();
        assert_eq!(outcome.lines, ["select node 1 2"]);
        // Reading the selection changes nothing.
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn select_replaces_adds_removes_toggles_and_clears() {
        let model = model_with_two_nodes();
        let ids = |outcome: CommandOutcome| selection_of(outcome).into_iter().collect::<Vec<_>>();

        // A plain click replaces the selection.
        let replace = run_select(&["node", "2"], &model, selected(&[1])).unwrap();
        assert_eq!(replace.lines, ["select node 2"]);
        assert_eq!(ids(replace), [NodeId::new(2)]);

        // `add` keeps what is already picked ...
        let add = run_select(&["node", "2", "add"], &model, selected(&[1])).unwrap();
        assert_eq!(add.lines, ["select node 1 2"]);
        assert_eq!(ids(add), [NodeId::new(1), NodeId::new(2)]);

        // ... and `toggle` is the same click on a node that is already in.
        let dropped = run_select(&["node", "1", "toggle"], &model, selected(&[1, 2])).unwrap();
        assert_eq!(dropped.lines, ["select node 2"]);
        let added = run_select(&["node", "1", "toggle"], &model, selected(&[2])).unwrap();
        assert_eq!(added.lines, ["select node 1 2"]);

        let remove = run_select(&["node", "1", "remove"], &model, selected(&[1, 2])).unwrap();
        assert_eq!(remove.lines, ["select node 2"]);
        // Removing what is not there changes nothing.
        let untouched = run_select(&["node", "1", "remove"], &model, selected(&[2])).unwrap();
        assert_eq!(untouched.lines, ["select node 2"]);

        let cleared = run_select(&["clear"], &model, selected(&[1, 2])).unwrap();
        assert_eq!(cleared.lines, ["select clear"]);
        assert!(selection_of(cleared).is_empty());
    }

    #[test]
    fn select_rejects_bad_arguments_and_unknown_ids() {
        let model = model_with_two_nodes();
        for args in [
            vec!["nonsense"],
            vec!["node"],
            vec!["node", "add"],
            vec!["node", "1", "maybe"],
            // The mode is the last word, so an id cannot follow it.
            vec!["node", "1", "2", "add", "3"],
            vec!["node", "1", "list"],
            vec!["clear", "now"],
        ] {
            assert!(
                run_select(&args, &model, NodeSelection::default()).is_err(),
                "accepted {args:?}"
            );
        }

        // An id the model does not hold names what was expected.
        let error = run_select(&["node", "9"], &model, NodeSelection::default()).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing node"),
            "{error}"
        );
    }
}
