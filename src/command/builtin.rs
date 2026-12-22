//! The built-in commands.
//!
//! Every command is a plain function over the parsed arguments and the
//! [`CommandContext`] snapshot: nothing here touches a Bevy resource, which keeps
//! the whole command set unit-testable.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use bevy::math::{DVec2, DVec3};
use bevy_egui::egui::Color32;

use super::clean;
use super::parser::{format_color, parse_color, parse_color_alpha};
use super::registry::{CommandContext, CommandOutcome, CommandSpec, Scope, SettingsPaths};
use super::{
    ArcMethod, BeamHighlight, CircleMethod, CommandError, ConstructionAction, Effect,
    ExportRequest, FilletMethod, MeshMethod, OpenSectionEditor, ProjectSaveMode,
    ProjectSaveRequest, RadiusTarget, SECTION_CONSTRUCTION_CANCEL, SECTION_RADIUS_OFF,
    SectionModifier, SectionTool,
};
use crate::app::settings::{
    AngleUnit, BackgroundMode, BackgroundTheme, BeamDisplay, ConstructionStyle, CursorDisplay,
    DockSide, FONT_SIZE_DEFAULT, FontSettings, ForceUnit, GizmoCorner, GizmoSettings,
    GradientDirection, GridColorTarget, GridSettings, GuiColors, InputMode, LengthUnit,
    MenuSettings, NavigationStyle, NodeDisplay, NodeTool, PropertiesLayout, PropertiesTab,
    SectionDisplay, SelectionWindowDisplay, SidebarLayout, SidebarSide, SidebarTab, SnapSettings,
    TilesFile, UnitSettings, clamp_beam_gizmo_size, clamp_beam_middle_size, clamp_beam_size,
    clamp_beam_snap_size, clamp_beam_width, clamp_cursor_size, clamp_cursor_text_size,
    clamp_font_size, clamp_gizmo_size, clamp_grid_fade, clamp_grid_scale, clamp_grid_subdivision,
    clamp_highlight_diameter, clamp_node_size, clamp_properties_width,
    clamp_section_construction_width, clamp_section_handle_size, clamp_section_line_width,
    clamp_section_point_size, clamp_sidebar_width, clamp_snap_radius,
};
use crate::i18n::Language;
use crate::io::material_file::{MaterialLibrary, NO_DEFAULT_MATERIALS, NO_USER_MATERIALS};
use crate::io::project::has_project_extension;
use crate::io::section_file::NO_USER_SECTIONS;
use crate::io::{CadFormat, DrawingVersion};
use crate::model::units::{
    SECTION_UNIT, format_angle, format_length, format_number, parse_angle, parse_length,
};
use crate::model::{
    ArcHandle, Beam, BeamId, ContourClose, DEFAULT_DENSITY_DISTANCE, DEFAULT_GROUP_COLOR,
    Dimensions, DraftArc, Group, GroupId, MESH_MIN_SIZE, Material, MaterialField, MaterialId,
    Model, ModelEdit, Node, NodeId, ON_BEAM_TOLERANCE, Section, SectionId, Shape,
    arc_by_center_angle, arc_by_center_end, arc_through, circumcircle, rectangle_corners,
};
use crate::shortcut::{ShortcutAction, ShortcutBindings, ShortcutChord};
use crate::viewport::{BeamPart, Focus, ViewAxis, ViewProjection};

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

/// Usage line of the `properties` command.
const PROPERTIES_USAGE: &str = "properties [show|hide|toggle | \
                                tab <nodes|beams|groups|sections|materials> | width <points>]";

/// Usage line of the `layout` command.
const LAYOUT_USAGE: &str = "layout [reset]";

/// Usage line of the `nodes` command.
const NODES_USAGE: &str = "nodes [size <centimetres> | color <color> | \
                           hover [diameter <points> | color <color>] | \
                           selection [diameter <points> | color <color>] | \
                           ghost [color <color>]]";

/// Usage line of the `beams` command.
const BEAMS_USAGE: &str = "beams [size <centimetres> | gizmo size <points> | \
                           middle size <points> | snap size <points> | \
                           hover [width <points> | color <color>] | \
                           selection [width <points> | color <color>] | \
                           ghost [color <color>]]";

/// Usage line of the `cursor` command.
const CURSOR_USAGE: &str = "cursor [size <points> | color <color> | \
                            text [size <points> | color <color>] | \
                            field [color <color>] | \
                            locked [color <color>] | reset]";

/// Usage line of the `select` command.
const SELECT_USAGE: &str = "select [node <id>...] [beam <id>...] [group <id>...] [add|remove|toggle] | \
                            select clear | \
                            select window [crossing [color <color>|fill <color>] | \
                            window [color <color>|fill <color>]]";

/// Usage line of the `delete` command.
const DELETE_USAGE: &str = "delete";

/// What `delete` says while nothing is selected.
const NO_SELECTION_TO_DELETE: &str = "nothing is selected - click an object in the 3D view first";

/// The modifiers a `select …` line may end with.
const SELECT_MODES: [&str; 3] = ["add", "remove", "toggle"];

/// Usage line of the `sections` command.
const SECTIONS_USAGE: &str = "sections [point [size <millimetres> | color <color>] | \
                              line [width <points> | color <color>] | \
                              construction [width <points> | color <color> | \
                              style <solid|dashed|dotted>] | \
                              ring [diameter <points> | color <color>] | \
                              fill [color <color>] | \
                              mesh [color <color>] | \
                              handle [size <millimetres> | color <color>]]";

/// Usage line of the `font` command.
const FONT_USAGE: &str = "font [menu|console] [size <points>|reset]";

/// Usage line of the `menu` command.
const MENU_USAGE: &str = "menu [background <color> | text <color> | \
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
                          fade <units> | color <minor|major> <color> | reset]";

/// Usage line of the `snap` command.
const SNAP_USAGE: &str =
    "snap [grid|node|middle|beam|tangent|ortho [on|off|toggle] | node radius <points>]";

/// Usage line of the `input` command.
const INPUT_USAGE: &str = "input [auto|polar|relative|absolute]";

/// Usage line of the `units` command.
const UNITS_USAGE: &str = "units [length <m|cm|mm> | angle <deg|rad> | force <N|daN|kN> | dialog]";

/// Usage line of the `shortcut` command.
const SHORTCUT_USAGE: &str = "shortcut [set <action> <chord> | reset [<action>] | dialog]";

/// What an unreadable `shortcut set` action argument should have been.
const SHORTCUT_ACTION_EXPECTED: &str = "a shortcut action id (type \"shortcut\" to list them)";

/// What an unreadable key chord should have been.
const SHORTCUT_CHORD_EXPECTED: &str = "a key chord like \"F8\" or \"Ctrl+S\"";

/// Usage line of the `model` command.
const MODEL_USAGE: &str = "model node [list | add <x> <y> <z> | \
                           move [<id> <x> <y> <z> | by <dx> <dy> <dz>] | \
                           delete <id> | tool [on|off|toggle]] | \
                           model beam [list | add <start> <end> | \
                           add <x1> <y1> <z1> <x2> <y2> <z2> | split <id> <distance> | \
                           orientation [<id> <angle>] | group <id> <group> | \
                           line <id> [on|off|toggle] | profile <id> [on|off|toggle] | \
                           delete <id> | tool [on|off|toggle]] | \
                           model group [list | add <name> [<color>] | rename <id> <name> | \
                           color <id> <color> | current [<id>] | section <id> <section|none> | \
                           material <id> <material|none> | \
                           delete <id>] | \
                           model clean";

/// Usage line of the `section` command.
const SECTION_USAGE: &str = "section [list | properties <id> | dialog | variable | library | \
                             user [list | save [<name>] | add <name> [group <id>] | delete <name> | \
                             export <id>] | \
                             custom [<name>] | line <y1> <z1> <y2> <z2> | point <y> <z> | \
                             rectangle <y1> <z1> <y2> <z2> | \
                             circle center <y> <z> <radius> | \
                             circle diameter <y1> <z1> <y2> <z2> | \
                             circle 3points <y1> <z1> <y2> <z2> <y3> <z3> | \
                             arc 3points <y1> <z1> <y2> <z2> <y3> <z3> | \
                             arc start center end <y1> <z1> <y2> <z2> <y3> <z3> | \
                             arc start center angle <y1> <z1> <y2> <z2> <angle> | \
                             fillet <line1> <line2> <radius> | \
                             chamfer <line1> <line2> <distance> | \
                             close | save [<name>] [group <id>] | edit <id> | \
                             discard | unsaved save|discard|cancel | \
                             mesh size <mm> | mesh generate | \
                             mesh density [<factor> [<distance>] | on|off|toggle] | \
                             mesh show [on|off|toggle] | \
                             mesh refine node <y> <z> [size <mm>] | \
                             mesh add node <y> <z> [size <mm>] | \
                             mesh remove node <y> <z> | \
                             tool <point|line|construction|rectangle|circle|arc|fillet|mesh|select> \
                             [<method> | on|off|toggle] | axes [on|off|toggle] | \
                             select [point <id>…] [line <id>…] [circle <id>…] \
                             [add|remove|toggle] | select clear | \
                             construction [on|off|toggle|cancel] | move [by <dy> <dz>] | \
                             rotate [<cy> <cz> <angle>] | scale [<by> <bz> <factor>] | \
                             symmetry [<y1> <z1> <y2> <z2>] | copy [by <dy> <dz>] | \
                             offset [<distance>] | \
                             erase [point <id>…] [line <id>…] [circle <id>…] | \
                             move|rotate|scale|symmetry|copy|offset|erase off | \
                             center cog | \
                             zoom all | \
                             add parametric <shape> <name> [<dimension>=<value> (mm) …] [group <id>] | \
                             rename <id> <name> | name [<name>] | delete <id> | \
                             radius circle <id> [<radius>] | radius line <id> [<radius>] | \
                             radius off | arc line <id> middle <y> <z> | \
                             arc line <id> center <y> <z>]";

/// Usage line of the `material` command.
const MATERIAL_USAGE: &str = "material [list | properties <id> | edit <id> | \
                              add <default|user> \"<name>\" | rename <id> <name> | \
                              delete <id> | custom | load <default|user> \"<name>\" | \
                              library [default|user] | default [list] | \
                              user [list | save [\"<name>\"] | delete \"<name>\" | export <id>] | \
                              save [\"<name>\"] | name \"<name>\" | standard \"<text>\" | \
                              set <field> <value> | unsaved save|discard|cancel]";

/// What the `material` verbs answer while the `Materials` tab edits nothing.
const NO_MATERIAL_OPEN: &str =
    "no material is being edited - type \"material custom\" or \"material load\" first";

/// What an unreadable `material set` field argument should have been.
const MATERIAL_FIELD_EXPECTED: &str = "a material characteristic (young, poisson, shear, density, expansion, yield, conductivity \
     or specific-heat)";

/// What an unreadable `material load`/`library` library argument should have been.
const MATERIAL_LIBRARY_EXPECTED: &str = "`default` or `user`";

/// What the section editor's local mesh edits answer while the draft holds no mesh - its contour
/// is not closed, so there is nothing to mesh.
const NO_SECTION_MESH: &str = "the section draft has no mesh - close its contour first";

/// What the local-density gesture prints while it waits for its pick (`section mesh density` with
/// nothing picked): the canvas keeps its pick mode, shows the prompt and `Enter` confirms.
const SELECT_ITEMS_DENSITY: &str = "select the points, lines or circles to densify";

/// What `section mesh density <factor>` answers while nothing is picked to densify at.
const NO_DENSITY_PICK: &str =
    "nothing is picked - pick the points, lines or circles to densify first";

/// What the section editor's verbs answer while no draft is open.
const NO_SECTION_OPEN: &str = "no custom section is open - type \"section custom\" to start one";

/// What `section add` says while it is asked for a kind this build does not implement.
const SECTION_KINDS: &str = "`parametric` (variable, library and imported sections are not \
                             implemented yet)";

/// What `section variable` answers while there is no variable section yet.
const SECTION_VARIABLE_NOT_YET: &str = "a variable section is not available yet - it will interpolate one profile between the two \
     ends of a member (see docs/sections.md)";

/// What `section library` answers while there is no catalogue yet.
const SECTION_LIBRARY_NOT_YET: &str = "the section library is not available yet - it will list the commercial profiles (see \
     docs/sections.md)";

/// Usage line of the `file` command.
const FILE_USAGE: &str = "file [new | open [<file>] | save [<file>] | save as [<file>] | \
     recent [list|clear] | unsaved save|discard|cancel | import [<file>] | \
     export [<file> [<version>] | <format> [<version>]]]";

/// The path argument of `file open` / `file save`, or the `invalid value` error that names
/// the project extension.
///
/// Like the drawing path, this never touches the disk: the extension is validated here so a
/// typed line fails before anything is queued, and the dispatcher reports what the reader or
/// the writer made of the file.
fn project_path(text: &str) -> Result<PathBuf, CommandError> {
    let path = PathBuf::from(text);
    if !has_project_extension(&path) {
        return Err(CommandError::InvalidValue {
            value: text.to_owned(),
            expected: "a .rfea project file",
        });
    }
    Ok(path)
}

/// The path argument of `file import` / `file export`, or the `invalid value` error
/// that names the two formats.
///
/// The command never touches the disk: the extension is validated here so a typed
/// line fails before anything is queued, and the dispatcher reports what the reader
/// or the writer made of the file.
fn drawing_path(text: &str) -> Result<PathBuf, CommandError> {
    let path = PathBuf::from(text);
    if CadFormat::from_path(&path).is_none() {
        return Err(CommandError::InvalidValue {
            value: text.to_owned(),
            expected: "a .dxf or .dwg file",
        });
    }
    Ok(path)
}

/// A drawing release typed on the command line, or the `invalid value` error that
/// lists them.
fn drawing_version(text: &str) -> Result<DrawingVersion, CommandError> {
    DrawingVersion::parse(text).ok_or_else(|| CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a drawing release (2018, 2013, 2010, 2007, 2004, 2000 or R14)",
    })
}

/// What `model clean` prints while the geometry already is canonical.
const GEOMETRY_CLEAN: &str = "geometry is clean";

/// What `model clean` records on the history when it fixed something.
const GEOMETRY_CLEANED: &str = "geometry cleaned";

/// What `model node move` with no node says while nothing is selected.
const NO_SELECTION_TO_MOVE: &str = "no nodes are selected - select the nodes to move first";

/// What `model beam orientation` with no beam says while no beam is selected.
const NO_SELECTION_TO_ORIENT: &str = "no beams are selected - select the beams to orient first";

/// What `model node list` prints while the model holds no node.
const NO_NODES: &str = "no nodes in the model";

/// What `model beam list` prints while the model holds no beam.
const NO_BEAMS: &str = "no beams in the model";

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
            name: "properties",
            usage: PROPERTIES_USAGE,
            summary: "Show, hide or resize the properties panel, or switch its tab.",
            scope: Scope::View,
            run: properties,
        },
        CommandSpec {
            name: "layout",
            usage: LAYOUT_USAGE,
            summary: "Print or restore the arrangement of the tiled workspace.",
            scope: Scope::View,
            run: layout,
        },
        CommandSpec {
            name: "nodes",
            usage: NODES_USAGE,
            summary: "Print or change how the node markers are drawn: their size and colour.",
            scope: Scope::View,
            run: nodes,
        },
        CommandSpec {
            name: "beams",
            usage: BEAMS_USAGE,
            summary: "Print or change how the beams are drawn: their size, colour and highlights.",
            scope: Scope::View,
            run: beams,
        },
        CommandSpec {
            name: "cursor",
            usage: CURSOR_USAGE,
            summary: "Print or change how the creation crosshair and its coordinates are drawn.",
            scope: Scope::View,
            run: cursor,
        },
        CommandSpec {
            name: "select",
            usage: SELECT_USAGE,
            summary: "Print or change the nodes and beams selected in the 3D view, or how the \
                      selection window is drawn.",
            scope: Scope::View,
            run: select,
        },
        CommandSpec {
            name: "delete",
            usage: DELETE_USAGE,
            summary: "Delete every object selected in the view in front: the 3D selection, or - in \
                      the section editor - the picked points and lines of the draft.",
            scope: Scope::Model,
            run: delete_selection,
        },
        CommandSpec {
            name: "file",
            usage: FILE_USAGE,
            summary: "Open, save or create a project document, or import and export the \
                      geometry as a DXF or DWG drawing.",
            scope: Scope::Model,
            run: file,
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
            summary: "Print or change the snapping and ortho modes of the editing tools.",
            scope: Scope::View,
            run: snap,
        },
        CommandSpec {
            name: "input",
            usage: INPUT_USAGE,
            summary: "Print or change the input mode of a move's vector fields.",
            scope: Scope::View,
            run: input,
        },
        CommandSpec {
            name: "units",
            usage: UNITS_USAGE,
            summary: "Print or change the display units of the project, or open the Units dialog.",
            scope: Scope::View,
            run: units,
        },
        CommandSpec {
            name: "shortcut",
            usage: SHORTCUT_USAGE,
            summary: "Print, change or reset the key every keyboard shortcut is bound to.",
            scope: Scope::View,
            run: shortcut,
        },
        CommandSpec {
            name: "model",
            usage: MODEL_USAGE,
            summary: "Print, create, move, orient or delete the nodes and beams of the model, \
                      clean its geometry, or arm a modelling tool.",
            scope: Scope::Model,
            run: model,
        },
        CommandSpec {
            name: "section",
            usage: SECTION_USAGE,
            summary: "Print, create, rename or delete the beam profiles of the model.",
            scope: Scope::Model,
            run: section,
        },
        CommandSpec {
            name: "sections",
            usage: SECTIONS_USAGE,
            summary: "Print or change how the section editor draws its points, its lines, the \
                      ring of an open point, the fill highlight, the tessellation and the \
                      handles of an arc edge.",
            scope: Scope::View,
            run: sections,
        },
        CommandSpec {
            name: "material",
            usage: MATERIAL_USAGE,
            summary: "Print, create, load, edit or delete the materials of the model, and read \
                      or write the material libraries.",
            scope: Scope::Model,
            run: material,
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

/// `properties [show|hide|toggle | tab <nodes|beams> | width <points>]`: prints or
/// changes the properties panel.
///
/// The panel holds the two sheets of the model as its tabs - the node table and the beam
/// table - so this is **view** state: the verb prints the commands that reproduce it, the
/// `Nodes` and `Beams` icons of the tool sidedock select a tab, arming the beam tool opens
/// the beam tab, dragging the panel's edge writes the same width, and `View ▸ Properties`
/// shows or hides the whole panel. The sheets have no switch of their own: the panel is
/// the one thing that is shown or hidden.
fn properties(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let mut layout = context.properties;
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_properties(layout));
    };
    let rest = &args[1..];

    match subcommand {
        "show" | "hide" | "toggle" => {
            no_more_args(rest, PROPERTIES_USAGE)?;
            layout.visible = match subcommand {
                "show" => true,
                "hide" => false,
                _ => !layout.visible,
            };
            let state = if layout.visible { "visible" } else { "hidden" };
            Ok(CommandOutcome::text(format!("properties {state}"))
                .effect(Effect::Properties(layout)))
        }
        "tab" => {
            let [name] = rest else {
                return Err(usage(PROPERTIES_USAGE));
            };
            layout.tab =
                PropertiesTab::from_name(name).ok_or_else(|| CommandError::InvalidValue {
                    value: name.clone(),
                    expected: PropertiesTab::EXPECTED_NAMES,
                })?;
            // A tab of a panel the user can see: the choice shows it.
            layout.visible = true;
            Ok(
                CommandOutcome::text(format!("properties tab {}", layout.tab.name()))
                    .effect(Effect::Properties(layout)),
            )
        }
        "width" => {
            let [size] = rest else {
                return Err(usage(PROPERTIES_USAGE));
            };
            layout.width = clamp_properties_width(parse_size(size)?);
            // A width only makes sense for a panel the user can see.
            layout.visible = true;
            Ok(
                CommandOutcome::text(format!("properties width {} points", layout.width()))
                    .effect(Effect::Properties(layout)),
            )
        }
        _ => Err(usage(PROPERTIES_USAGE)),
    }
}

/// Prints the properties layout as the commands that would set it again.
fn describe_properties(layout: PropertiesLayout) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::properties_commands(layout) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `layout [reset]`: prints the arrangement command, or restores the default
/// workspace.
///
/// The arrangement is changed by dragging the panes themselves; the command line
/// only offers the way back, so a workspace dragged into an unusable shape can be
/// restored without deleting the settings file.
fn layout(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    match args.first().map(String::as_str) {
        None => Ok(CommandOutcome::text("layout reset")),
        Some("reset") => {
            no_more_args(&args[1..], LAYOUT_USAGE)?;
            Ok(CommandOutcome::text("layout reset").effect(Effect::Tiles(TilesFile::default())))
        }
        _ => Err(usage(LAYOUT_USAGE)),
    }
}

/// `nodes [size <centimetres> | color <#rrggbb> | hover … | selection …]`: prints or
/// changes how the nodes and their highlight rings are drawn.
///
/// The markers are display glyphs, not geometry: the model keeps neither a size nor a
/// colour, so both are view settings stored per user in `[nodes]` of the settings file.
/// A node is never painted on its own - one colour applies to the whole model - and the
/// command is the only way it changes: the fields of the `Nodes` frame queue the very
/// lines the user could have typed.
///
/// The rings drawn around a hovered and around a selected node are preferences for the
/// same reason, and they read the same way: `nodes hover|selection` prints the pair, and
/// `… diameter <points>` / `… color <#rrggbb>` sets one of them.
///
/// `nodes ghost color` is the colour - alpha included - of the **ghost marker** the node tool
/// previews on the point the next click would use, so the node about to be created is told
/// apart from the markers that exist.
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
            display.color = parse_color_alpha(color)?;
            super::node_color_command(display.color())
        }
        "hover" | "selection" => {
            let ring = if subcommand == "hover" {
                Ring::Hover
            } else {
                Ring::Selection
            };
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the ring without an attribute only asks for its pair.
                return Ok(describe_ring(display, ring));
            };
            let [value] = value else {
                return Err(usage(NODES_USAGE));
            };
            ring.set(&mut display, attribute, value)?
        }
        "ghost" => match rest {
            // Naming the ghost without an attribute only asks for its line.
            [] => {
                return Ok(CommandOutcome::text(super::node_ghost_color_command(
                    display.ghost_color(),
                )));
            }
            [attribute, value] if attribute == "color" => {
                display.ghost_color = parse_color_alpha(value)?;
                super::node_ghost_color_command(display.ghost_color())
            }
            _ => return Err(usage(NODES_USAGE)),
        },
        _ => return Err(usage(NODES_USAGE)),
    };
    Ok(CommandOutcome::text(line).effect(Effect::Nodes(display)))
}

/// `beams [size <centimetres> | gizmo size <points> | hover … | selection …]`: prints or
/// changes how the beams and their highlight lines are drawn.
///
/// A beam is drawn as a cylinder in the colour of **its group** (`model group color`), so -
/// like a node's - neither its thickness nor its colour belongs to the model: the thickness is
/// a view setting stored per user in `[beams]`, and the fields of the `Beams` frame queue the
/// very lines the user could have typed.
///
/// `beams gizmo size` is how long one axis of the **local gizmo** of a selected beam is
/// drawn, in points of screen - a direction, not a measurement, so it is a screen size and
/// the gizmo keeps it at any zoom.
///
/// `beams middle size` is how large the **mid handle** of the middle snapping is drawn, in points
/// of screen: the triangle on the middle of the member the tool captured, which is where a node
/// placed there cuts the member in two.
///
/// `beams snap size` is the same mark for the beam snapping: the **snap handle** - an hourglass -
/// drawn on the point of the member the crosshair is locked to, in points of screen.
///
/// The line drawn over a hovered and over a selected beam reads the same way: `beams
/// hover|selection` prints the pair, and `… width <points>` / `… color <#rrggbb>` sets one
/// of them.
///
/// `beams ghost color` is the colour - alpha included - of the **ghost member** the creation
/// crosshair previews while a beam is being drawn, so the member about to be created is told
/// apart from the members that exist.
fn beams(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut display = context.beams.clamped();
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_beam_display(display));
    };
    let rest = &args[1..];

    let line = match subcommand {
        "size" => {
            let [size] = rest else {
                return Err(usage(BEAMS_USAGE));
            };
            display.size = parse_beam_size(size)?;
            super::beam_size_command(display.size())
        }
        "gizmo" => {
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the gizmo without an attribute only asks for its line.
                return Ok(CommandOutcome::text(super::beam_gizmo_size_command(
                    display.gizmo_size(),
                )));
            };
            let [value] = value else {
                return Err(usage(BEAMS_USAGE));
            };
            match attribute.as_str() {
                "size" => {
                    display.gizmo_size = parse_beam_gizmo_size(value)?;
                    super::beam_gizmo_size_command(display.gizmo_size())
                }
                _ => return Err(usage(BEAMS_USAGE)),
            }
        }
        "middle" => {
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the mark without an attribute only asks for its line.
                return Ok(CommandOutcome::text(super::beam_middle_size_command(
                    display.middle_size(),
                )));
            };
            let [value] = value else {
                return Err(usage(BEAMS_USAGE));
            };
            match attribute.as_str() {
                "size" => {
                    display.middle_size = parse_beam_middle_size(value)?;
                    super::beam_middle_size_command(display.middle_size())
                }
                _ => return Err(usage(BEAMS_USAGE)),
            }
        }
        "snap" => {
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the mark without an attribute only asks for its line.
                return Ok(CommandOutcome::text(super::beam_snap_size_command(
                    display.snap_size(),
                )));
            };
            let [value] = value else {
                return Err(usage(BEAMS_USAGE));
            };
            match attribute.as_str() {
                "size" => {
                    display.snap_size = parse_beam_snap_size(value)?;
                    super::beam_snap_size_command(display.snap_size())
                }
                _ => return Err(usage(BEAMS_USAGE)),
            }
        }
        "hover" | "selection" => {
            let highlight = if subcommand == "hover" {
                BeamHighlight::Hover
            } else {
                BeamHighlight::Selection
            };
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the line without an attribute only asks for its pair.
                return Ok(describe_beam_highlight(display, highlight));
            };
            let [value] = value else {
                return Err(usage(BEAMS_USAGE));
            };
            match attribute.as_str() {
                "width" => {
                    let width = parse_beam_width(value)?;
                    match highlight {
                        BeamHighlight::Hover => display.hover_width = width,
                        BeamHighlight::Selection => display.selection_width = width,
                    }
                    super::beam_width_command(highlight, highlight.width(display))
                }
                "color" => {
                    let color = parse_color_alpha(value)?;
                    match highlight {
                        BeamHighlight::Hover => display.hover_color = color,
                        BeamHighlight::Selection => display.selection_color = color,
                    }
                    super::beam_highlight_color_command(highlight, highlight.color(display))
                }
                _ => return Err(usage(BEAMS_USAGE)),
            }
        }
        "ghost" => match rest {
            // Naming the ghost without an attribute only asks for its line.
            [] => {
                return Ok(CommandOutcome::text(super::beam_ghost_color_command(
                    display.ghost_color(),
                )));
            }
            [attribute, value] if attribute == "color" => {
                display.ghost_color = parse_color_alpha(value)?;
                super::beam_ghost_color_command(display.ghost_color())
            }
            _ => return Err(usage(BEAMS_USAGE)),
        },
        _ => return Err(usage(BEAMS_USAGE)),
    };
    Ok(CommandOutcome::text(line).effect(Effect::Beams(display)))
}

/// Prints how the beams are drawn as the commands that would set it again.
fn describe_beam_display(display: BeamDisplay) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::beams_commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Prints one highlight line of the beams as the two commands that set it again.
fn describe_beam_highlight(display: BeamDisplay, highlight: BeamHighlight) -> CommandOutcome {
    CommandOutcome::default()
        .line(super::beam_width_command(
            highlight,
            highlight.width(display),
        ))
        .line(super::beam_highlight_color_command(
            highlight,
            highlight.color(display),
        ))
}

/// `sections [point [size <mm> | color <#rrggbb>] | … | mesh [color <#rrggbb>]
/// | handle [size <mm> | color <#rrggbb>] | construction [width <points> | color <#rrggbb>
/// | style <solid|dashed|dotted>]]`:
/// prints or changes how the section editor draws the draft.
///
/// The draft is **points and the lines between them**, so the editor has seven things of its own
/// to paint: the marker of every point (its diameter in millimetres and its colour), every line
/// (its thickness in points and its colour), a **construction** object (its thickness, colour and
/// line type), the thin ring around a point that fewer than two lines meet - the mark of an open
/// point, which disappears as the geometry is built - the highlight of a **closed** contour, the
/// material its loops enclose filled with a colour at a transparency, the tessellation of the
/// section, its edges and user nodes painted in one colour, and the **handles of an arc edge** -
/// the diamond at the middle of the arc and the cross at the centre of its circle. None of the
/// fourteen values belongs to the model: they are display preferences stored per user in the
/// `[section-editor]` table, and the fields of the `Geometry` frame queue the very lines a user
/// could type.
fn sections(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut display = context.section_display.clamped();
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_section_display(display));
    };
    let rest = &args[1..];
    let drawn = match subcommand {
        "point" => Drawn::Point,
        "line" => Drawn::Line,
        "construction" => Drawn::Construction,
        "ring" => Drawn::Ring,
        "fill" => Drawn::Fill,
        "mesh" => Drawn::Mesh,
        "handle" => Drawn::Handle,
        _ => return Err(usage(SECTIONS_USAGE)),
    };
    let Some((attribute, value)) = rest.split_first() else {
        // Naming one of the seven without an attribute only asks for what draws it.
        return Ok(describe_drawn(display, drawn));
    };
    let [value] = value else {
        return Err(usage(SECTIONS_USAGE));
    };
    let line = drawn.set(&mut display, attribute, value)?;
    Ok(CommandOutcome::text(line).effect(Effect::SectionDisplay(display)))
}

/// Which of the seven things the section editor draws a `sections …` form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// The marker of a draft point.
    Point,
    /// The line between two points.
    Line,
    /// A construction object: its thickness, colour and line type.
    Construction,
    /// The ring around a point that is still open.
    Ring,
    /// The highlight of the material a closed contour encloses.
    Fill,
    /// The tessellation of the section: its edges and the user's mesh nodes.
    Mesh,
    /// The handles of an arc edge: the middle of the arc and the centre of its circle.
    Handle,
}

impl Drawn {
    /// The canonical lines that reproduce this part.
    fn commands(self, display: SectionDisplay) -> Vec<String> {
        match self {
            Self::Point => super::section_point_commands(display).to_vec(),
            Self::Line => super::section_line_commands(display).to_vec(),
            Self::Construction => super::section_construction_commands(display).to_vec(),
            Self::Ring => super::section_ring_commands(display).to_vec(),
            Self::Fill => super::section_fill_commands(display).to_vec(),
            Self::Mesh => super::section_mesh_commands(display).to_vec(),
            Self::Handle => super::section_handle_commands(display).to_vec(),
        }
    }

    /// Sets one attribute of this part on `display`, and returns the line that reproduces the
    /// value it stored.
    fn set(
        self,
        display: &mut SectionDisplay,
        attribute: &str,
        value: &str,
    ) -> Result<String, CommandError> {
        let line = match (self, attribute) {
            (Self::Point, "size") => {
                display.point_size = parse_section_point_size(value)?;
                super::section_point_size_command(display.point_size())
            }
            (Self::Point, "color") => {
                display.point_color = parse_color_alpha(value)?;
                super::section_point_color_command(display.point_color())
            }
            (Self::Line, "width") => {
                display.line_width = parse_section_line_width(value)?;
                super::section_line_width_command(display.line_width())
            }
            (Self::Line, "color") => {
                display.line_color = parse_color_alpha(value)?;
                super::section_line_color_command(display.line_color())
            }
            (Self::Construction, "width") => {
                display.construction_width = parse_section_construction_width(value)?;
                super::section_construction_width_command(display.construction_width())
            }
            (Self::Construction, "color") => {
                display.construction_color = parse_color_alpha(value)?;
                super::section_construction_color_command(display.construction_color())
            }
            (Self::Construction, "style") => {
                display.construction_style =
                    ConstructionStyle::from_name(value).ok_or_else(|| {
                        CommandError::InvalidValue {
                            value: value.to_owned(),
                            expected: "`solid`, `dashed` or `dotted`",
                        }
                    })?;
                super::section_construction_style_command(display.construction_style())
            }
            (Self::Ring, "diameter") => {
                display.ring_diameter = parse_highlight_diameter(value)?;
                super::section_ring_diameter_command(display.ring_diameter())
            }
            (Self::Ring, "color") => {
                display.ring_color = parse_color_alpha(value)?;
                super::section_ring_color_command(display.ring_color())
            }
            (Self::Fill, "color") => {
                display.fill_color = parse_color_alpha(value)?;
                super::section_fill_color_command(display.fill_color())
            }
            (Self::Mesh, "color") => {
                display.mesh_color = parse_color_alpha(value)?;
                super::section_mesh_color_command(display.mesh_color())
            }
            (Self::Handle, "size") => {
                display.handle_size = parse_section_handle_size(value)?;
                super::section_handle_size_command(display.handle_size())
            }
            (Self::Handle, "color") => {
                display.handle_color = parse_color_alpha(value)?;
                super::section_handle_color_command(display.handle_color())
            }
            _ => return Err(usage(SECTIONS_USAGE)),
        };
        Ok(line)
    }
}

/// Prints how the section editor draws the draft as the commands that would set it again.
fn describe_section_display(display: SectionDisplay) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::sections_commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Prints one of the six things the editor draws as the commands that set it again.
fn describe_drawn(display: SectionDisplay, drawn: Drawn) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in drawn.commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Parses a beam diameter in centimetres, clamped into the allowed range.
///
/// The value is rounded to a tenth of a centimetre - the resolution the field of the
/// `Beams` frame offers - so the line the command prints reproduces exactly what it
/// stored, whatever the user typed.
fn parse_beam_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in centimetres",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_beam_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the extra width of a beam highlight line, in points, rounded to a tenth.
fn parse_beam_width(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a width in points",
    };
    match text.parse::<f32>() {
        Ok(width) if width.is_finite() => {
            let width = clamp_beam_width(width);
            Ok((width * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the length of one axis of a selected beam's local gizmo, in points, rounded to a
/// tenth.
fn parse_beam_gizmo_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_beam_gizmo_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the size of the middle-snap mid handle, in points, rounded to a tenth.
fn parse_beam_middle_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_beam_middle_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the size of the beam-snap hourglass, in points, rounded to a tenth.
fn parse_beam_snap_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_beam_snap_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// `cursor [size <points> | color <#rrggbb> | text [size … | color …] | reset]`: prints
/// or changes how the creation crosshair and the text beside it are drawn.
///
/// An armed creation tool replaces the pointer with a crosshair, names itself against it
/// (`Node`, `Beam`) and shows the point the next click would use in three coordinate
/// fields. None of that belongs to the model: the span and the colour of the crosshair,
/// and the size and the colour of the text, are display preferences stored per user in
/// `[cursor]`, and the fields of the `Crosshair` tab of the UI Settings dialog queue the
/// very lines the user could have typed.
///
/// `text` names the second pair - the tool name and its three fields - so `cursor text
/// size 18` reads like `nodes hover diameter`; naming it without an attribute prints the
/// pair. `field` plates the field being entered and `locked` a field the user has finished,
/// each at the transparency the alpha factor of its colour carries. `reset` puts all six
/// values back to the defaults and prints them.
fn cursor(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut display = context.cursor.clamped();
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_cursor(display));
    };
    let rest = &args[1..];

    let line = match subcommand {
        "size" => {
            let [size] = rest else {
                return Err(usage(CURSOR_USAGE));
            };
            display.size = parse_cursor_size(size)?;
            super::cursor_size_command(display.size())
        }
        "color" => {
            let [color] = rest else {
                return Err(usage(CURSOR_USAGE));
            };
            display.color = parse_color_alpha(color)?;
            super::cursor_color_command(display.color())
        }
        "text" => {
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the text without an attribute only asks for its pair.
                return Ok(describe_cursor_text(display));
            };
            let [value] = value else {
                return Err(usage(CURSOR_USAGE));
            };
            match attribute.as_str() {
                "size" => {
                    display.text_size = parse_cursor_text_size(value)?;
                    super::cursor_text_size_command(display.text_size())
                }
                "color" => {
                    display.text_color = parse_color_alpha(value)?;
                    super::cursor_text_color_command(display.text_color())
                }
                _ => return Err(usage(CURSOR_USAGE)),
            }
        }
        "reset" => {
            no_more_args(rest, CURSOR_USAGE)?;
            display = CursorDisplay::default();
            // Every value changed, so the whole set is printed - like `grid reset`.
            return Ok(describe_cursor(display).effect(Effect::Cursor(display)));
        }
        "field" => {
            let Some((attribute, value)) = rest.split_first() else {
                // Naming the plates without an attribute only asks for their pair.
                return Ok(describe_cursor_field(display));
            };
            let [value] = value else {
                return Err(usage(CURSOR_USAGE));
            };
            match attribute.as_str() {
                "color" => {
                    display.field_color = parse_color_alpha(value)?;
                    super::cursor_field_color_command(display.field_color())
                }
                _ => return Err(usage(CURSOR_USAGE)),
            }
        }
        "locked" => {
            let Some((attribute, value)) = rest.split_first() else {
                return Ok(describe_cursor_locked(display));
            };
            let [value] = value else {
                return Err(usage(CURSOR_USAGE));
            };
            match attribute.as_str() {
                "color" => {
                    display.locked_color = parse_color_alpha(value)?;
                    super::cursor_locked_color_command(display.locked_color())
                }
                _ => return Err(usage(CURSOR_USAGE)),
            }
        }
        _ => return Err(usage(CURSOR_USAGE)),
    };
    Ok(CommandOutcome::text(line).effect(Effect::Cursor(display)))
}

/// Prints how the creation crosshair is drawn as the commands that would set it again.
fn describe_cursor(display: CursorDisplay) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::cursor_commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// Prints the crosshair's text - its size and its colour - as the two lines that set it again.
fn describe_cursor_text(display: CursorDisplay) -> CommandOutcome {
    CommandOutcome::default()
        .line(super::cursor_text_size_command(display.text_size()))
        .line(super::cursor_text_color_command(display.text_color()))
}

/// Prints the plate of the field being entered as the line that sets it again.
fn describe_cursor_field(display: CursorDisplay) -> CommandOutcome {
    CommandOutcome::text(super::cursor_field_color_command(display.field_color()))
}

/// Prints the plate of a locked field as the line that sets it again.
fn describe_cursor_locked(display: CursorDisplay) -> CommandOutcome {
    CommandOutcome::text(super::cursor_locked_color_command(display.locked_color()))
}

/// Parses the span of the creation crosshair, in points, rounded to a tenth.
///
/// The value is clamped into [`CURSOR_SIZE_MIN`]..=[`CURSOR_SIZE_MAX`] and rounded like
/// every other field of the shell, so the line the command prints reproduces exactly what
/// it stored, whatever the user typed.
fn parse_cursor_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_cursor_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the size of the crosshair's text, in points, rounded to a tenth.
fn parse_cursor_text_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in points",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_cursor_text_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Which of the two highlight rings a `nodes hover …` / `nodes selection …` form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ring {
    /// The ring drawn around the node the pointer is on.
    Hover,
    /// The ring drawn around a selected node.
    Selection,
}

impl Ring {
    /// The pair of canonical lines that reproduce this ring.
    fn commands(self, display: NodeDisplay) -> [String; 2] {
        match self {
            Self::Hover => super::node_hover_commands(display),
            Self::Selection => super::node_selection_commands(display),
        }
    }

    /// Sets one attribute of this ring on `display`, and returns the line that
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
                let color = parse_color_alpha(value)?;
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

/// Prints the two values of `ring` as the commands that would set them again.
fn describe_ring(display: NodeDisplay, ring: Ring) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in ring.commands(display) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `select [node <id>…] [beam <id>…] [add|remove|toggle] | select clear`: prints or
/// changes the objects selected in the 3D view.
///
/// Selection is **view** state - the model says nothing about it - so nothing here is
/// undoable and nothing is written to the project. Every form prints the selection it
/// produced as one canonical line (`select node 1 3 beam 2`, or `select clear`), which a
/// replay of the log would set again. Every id has to exist: naming one the model does not
/// hold fails the whole line.
///
/// The `toggle` form is what a `Shift`+click queues, so the widget never decides whether a
/// click adds or drops an object - the selection does. `add`, `remove` and `toggle` leave
/// the objects of the *other* kind alone; a form with no mode replaces the whole
/// selection with what it names.
fn select(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let current = &context.selection;
    let Some(target) = args.first().map(String::as_str) else {
        return Ok(CommandOutcome::text(super::selection_command(current)));
    };

    if target == "clear" {
        no_more_args(&args[1..], SELECT_USAGE)?;
        let mut cleared = current.clone();
        cleared.replace(BTreeSet::new(), BTreeSet::new());
        return Ok(CommandOutcome::text(super::selection_command(&cleared))
            .effect(Effect::Selection(cleared)));
    }

    // `select window …` is about how the rubber band is drawn, not about what is selected.
    if target == "window" {
        return select_window(context, &args[1..]);
    }

    // The mode, if any, is the last word.
    let (rest, mode) = match args.split_last() {
        Some((last, rest)) if SELECT_MODES.contains(&last.as_str()) => (rest, Some(last.as_str())),
        Some(_) => (args, None),
        None => return Err(usage(SELECT_USAGE)),
    };
    let NamedSelection {
        nodes: named_nodes,
        beams: named_beams,
        focus,
    } = parse_selection_groups(context, rest)?;

    let mut nodes = current.nodes().clone();
    let mut beams = current.beams().clone();
    match mode {
        Some("add") => {
            nodes.extend(named_nodes);
            beams.extend(named_beams);
        }
        Some("remove") => {
            nodes.retain(|id| !named_nodes.contains(id));
            beams.retain(|id| !named_beams.contains(id));
        }
        Some("toggle") => {
            for id in named_nodes {
                if !nodes.remove(&id) {
                    nodes.insert(id);
                }
            }
            for id in named_beams {
                if !beams.remove(&id) {
                    beams.insert(id);
                }
            }
        }
        // `SELECT_MODES` is the only set of words that gets here, so this arm is
        // unreachable until one is added without a branch.
        Some(_) => return Err(usage(SELECT_USAGE)),
        None => {
            nodes = named_nodes.into_iter().collect();
            beams = named_beams.into_iter().collect();
        }
    }

    let mut selected = current.clone();
    selected.replace(nodes, beams);
    // The kind the line named last is what the open sheet follows.
    if let Some(focus) = focus {
        selected.set_focus(focus);
    }
    Ok(CommandOutcome::text(super::selection_command(&selected))
        .effect(Effect::Selection(selected)))
}

/// `select window [crossing [color <color>|fill <color>] | window [color <color>|fill <color>]]`:
/// prints or changes how the selection window - the rubber band a click on the empty view
/// starts - is drawn.
///
/// The two modes name the direction the pointer takes from the point the click landed on:
/// `crossing` while it moves **left** (light green, every object with any part inside the box,
/// and the lasso) and `window` while it moves **right** (light blue, only the objects wholly
/// inside). Each mode has an **outline** colour (`color`) and a **fill** colour (`fill`), each
/// carrying its own alpha factor. Like every display preference these are **view** state stored
/// per user in `[selection-window]` of the settings file - nothing here is undoable, and a form
/// with no attribute prints the canonical line(s) instead of changing anything.
fn select_window(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let mut display: SelectionWindowDisplay = context.selection_window.clamped();
    let Some(target) = args.first().map(String::as_str) else {
        // Naming the window without an attribute prints its four canonical lines.
        let mut outcome = CommandOutcome::default();
        for command in super::selection_window_commands(display) {
            outcome = outcome.line(command);
        }
        return Ok(outcome);
    };
    let rest = &args[1..];

    let crossing = target == "crossing";
    if !crossing && target != "window" {
        return Err(usage(SELECT_USAGE));
    }
    let Some((attribute, value)) = rest.split_first() else {
        // Naming one of the two modes only asks for its pair.
        let (color, fill) = if crossing {
            (display.crossing_color(), display.crossing_fill())
        } else {
            (display.window_color(), display.window_fill())
        };
        return Ok(describe_selection_mode(crossing, color, fill));
    };
    let [value] = value else {
        return Err(usage(SELECT_USAGE));
    };
    let line = match attribute.as_str() {
        "color" => {
            let color = parse_color_alpha(value)?;
            if crossing {
                display.crossing_color = color;
                super::selection_window_crossing_color_command(display.crossing_color())
            } else {
                display.window_color = color;
                super::selection_window_window_color_command(display.window_color())
            }
        }
        "fill" => {
            let fill = parse_color_alpha(value)?;
            if crossing {
                display.crossing_fill = fill;
                super::selection_window_crossing_fill_command(display.crossing_fill())
            } else {
                display.window_fill = fill;
                super::selection_window_window_fill_command(display.window_fill())
            }
        }
        _ => return Err(usage(SELECT_USAGE)),
    };
    Ok(CommandOutcome::text(line).effect(Effect::SelectionWindow(display)))
}

/// Prints the outline and the fill colour of one selection mode as the two lines that set them
/// again.
fn describe_selection_mode(crossing: bool, color: Color32, fill: Color32) -> CommandOutcome {
    if crossing {
        CommandOutcome::default()
            .line(super::selection_window_crossing_color_command(color))
            .line(super::selection_window_crossing_fill_command(fill))
    } else {
        CommandOutcome::default()
            .line(super::selection_window_window_color_command(color))
            .line(super::selection_window_window_fill_command(fill))
    }
}

/// What a `select` line names: its two id groups and the kind of its **last group**.
struct NamedSelection {
    /// The nodes the line names, in the order it names them.
    nodes: Vec<NodeId>,
    /// The beams the line names, in the order it names them.
    beams: Vec<BeamId>,
    /// The kind of the last group of the line, `None` while it named none.
    focus: Option<Focus>,
}

/// The node and beam ids a `select` line names, in the order the line names them, and the
/// kind of the **last group** it named.
///
/// The line is a run of groups - `node 1 2`, `beam 3` and `group 4` - because a selection can
/// hold both kinds at once, which is what the status bar reports as `multiple items`. A group
/// stands for its **members**: a node is not grouped, so `group <id>` expands to the beams the
/// group holds. The last group is the last thing the user picked, so it is what the open sheet
/// follows.
fn parse_selection_groups(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<NamedSelection, CommandError> {
    let mut nodes = Vec::new();
    let mut beams = Vec::new();
    let mut target: Option<&str> = None;
    let mut focus = None;
    // Whether the line named at least one object: `select group 4` on an empty group is a valid
    // line that names no object, while a line with no id at all is a usage error.
    let mut named = false;
    for arg in args {
        match arg.as_str() {
            "node" => {
                target = Some("node");
                focus = Some(Focus::Node);
                continue;
            }
            "beam" => {
                target = Some("beam");
                focus = Some(Focus::Beam);
                continue;
            }
            "group" => {
                target = Some("group");
                // A group stands for its members, but naming it is not a pick of one kind: the
                // focus is left alone, so selecting a group keeps the Groups sheet open and
                // several groups can be picked in a row from it.
                continue;
            }
            _ => {}
        }
        match target {
            Some("node") => {
                nodes.push(existing_node(context, arg)?.id);
                named = true;
            }
            Some("beam") => {
                beams.push(existing_beam(context, arg)?.id);
                named = true;
            }
            Some("group") => {
                let group = existing_group(context, arg)?.id;
                beams.extend(
                    context
                        .model
                        .beams()
                        .filter(|beam| beam.group == group)
                        .map(|beam| beam.id),
                );
                named = true;
            }
            // An id belongs to a group: the `node`, `beam` or `group` word in front of it is
            // part of the syntax, so a bare number is a usage error rather than a guess.
            _ => return Err(usage(SELECT_USAGE)),
        }
    }
    if !named {
        return Err(usage(SELECT_USAGE));
    }
    Ok(NamedSelection {
        nodes,
        beams,
        focus,
    })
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

/// Parses the extra diameter of a highlight ring, in points, rounded to a tenth and
/// clamped into the allowed range.
///
/// `0` is allowed: no ring band is drawn then, and the marker keeps its own edge.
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

/// Parses a draft point's marker diameter, in millimetres, clamped into the allowed range and
/// rounded to a tenth - the resolution the `Size:` field of the `Geometry` frame offers.
fn parse_section_point_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in millimetres",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_section_point_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses the size of an arc edge's handles, in millimetres, clamped into the allowed range and
/// rounded to a tenth - the resolution the `Size:` field of the `Style` group offers.
fn parse_section_handle_size(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a size in millimetres",
    };
    match text.parse::<f32>() {
        Ok(size) if size.is_finite() => {
            let size = clamp_section_handle_size(size);
            Ok((size * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses a drawn line's thickness, in points, clamped into the allowed range and rounded to a
/// tenth.
fn parse_section_line_width(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a width in points",
    };
    match text.parse::<f32>() {
        Ok(width) if width.is_finite() => {
            let width = clamp_section_line_width(width);
            Ok((width * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Parses a construction object's thickness, in points, clamped into the allowed range and
/// rounded to a tenth - the resolution the `Width:` field of the `Style` group offers.
fn parse_section_construction_width(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a width in points",
    };
    match text.parse::<f32>() {
        Ok(width) if width.is_finite() => {
            let width = clamp_section_construction_width(width);
            Ok((width * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// `delete`: deletes every object selected in the **view in front**.
///
/// In the **custom-section editor** (when its pane is the view in front) the pick is the draft's
/// points and lines, and the editor's own removal runs (`Effect::SectionRemove`) - a picked point
/// takes the lines through it and the circles centred on it. In the 3D view it is one object per
/// change - `undo` then steps through the selection object by object, like the context menu's
/// `Delete` - and the **beams go first**: deleting a node takes the beams attached to it, so a
/// beam deleted after its node would name a beam the model no longer holds. The beams this command
/// deletes itself are left out of a node's batch for the same reason, and the rest of a node's
/// cascade travels with it, so `undo` puts the node back with the members it carried.
///
/// The objects are named by the **selection**, which is view state: this verb changes the
/// model through the selection but records nothing about it.
fn delete_selection(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, DELETE_USAGE)?;
    if context.section.front {
        return delete_section_selection(context);
    }
    let selection = &context.selection;
    if selection.is_empty() {
        // Pressing the key with nothing in hand is not an error - it just says so.
        return Ok(CommandOutcome::text(NO_SELECTION_TO_DELETE));
    }

    let mut outcome = CommandOutcome::default();

    for id in selection.iter_beams() {
        let Some(beam) = context.model.beam(id) else {
            continue;
        };
        let label = format!("beam {} deleted", beam.id);
        outcome = outcome.line(label.clone()).effect(Effect::Model {
            edit: ModelEdit::RemoveBeam(beam.clone()),
            label,
        });
    }

    for id in selection.iter_nodes() {
        let Some(node) = context.model.node(id) else {
            continue;
        };
        // A beam this command already deletes is not part of the node's batch: the model
        // would refuse to remove a beam that is no longer there.
        let cascade: Vec<Beam> = context
            .model
            .beams_of(node.id)
            .filter(|beam| !selection.beams().contains(&beam.id))
            .cloned()
            .collect();
        let label = match cascade.len() {
            0 => format!("node {} deleted", node.id),
            1 => format!("node {} deleted with 1 beam", node.id),
            count => format!("node {} deleted with {count} beams", node.id),
        };
        let mut edits: Vec<ModelEdit> = cascade.into_iter().map(ModelEdit::RemoveBeam).collect();
        edits.push(ModelEdit::Remove(node.clone()));
        outcome = outcome.line(label.clone()).effect(Effect::Model {
            edit: ModelEdit::Batch(edits),
            label,
        });
    }

    Ok(outcome)
}

/// `delete` in the custom-section editor: removes the points, lines and circles picked in its
/// draft.
///
/// The pick is `SectionSnapshot::selection` - indices into the draft, which the draft's own
/// removal renumbers, so the editor clears the pick with the effect. A picked circle goes without
/// its centre point, like a picked line without its ends. Nothing picked is not an error: the line
/// says so, exactly like the 3D view's `delete` with an empty selection.
fn delete_section_selection(context: &CommandContext<'_>) -> Result<CommandOutcome, CommandError> {
    let selection = &context.section.selection;
    if selection.is_empty() {
        return Ok(CommandOutcome::text(NO_SECTION_SELECTED));
    }
    let points = selection.points().clone();
    let lines = selection.lines().clone();
    let circles = selection.circles().clone();
    let text = section_removal_text(points.len(), lines.len(), circles.len());
    Ok(CommandOutcome::text(text).effect(Effect::SectionRemove {
        points,
        lines,
        circles,
    }))
}

/// The console line of a removal of `points` points, `lines` lines and `circles` circles from the
/// custom-section draft: `delete` and `section erase` print the same words for the same removal.
///
/// The kinds that count for something are named in order - points, lines, circles - and joined
/// like a list: `1 point removed`, `2 points and 1 line removed`, `1 point, 1 line and 2 circles
/// removed`.
fn section_removal_text(points: usize, lines: usize, circles: usize) -> String {
    let counted = |count: usize, one: &str, many: &str| -> Option<String> {
        match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {many}")),
        }
    };
    let parts: Vec<String> = [
        counted(points, "point", "points"),
        counted(lines, "line", "lines"),
        counted(circles, "circle", "circles"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        return "nothing removed".to_owned();
    }
    let mut text = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            text.push_str(if index + 1 == parts.len() {
                " and "
            } else {
                ", "
            });
        }
        text.push_str(part);
    }
    format!("{text} removed")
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

/// `menu [background <color> | text <color> | font size <points> | reset]`: prints or changes
/// the contextual menu appearance.
///
/// The background colour carries its own alpha factor, so the transparency of the menu is part
/// of the colour `menu background` sets. The text size lives here rather than in `font` because
/// a menu is the only surface it sizes.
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
            let [color] = rest else {
                return Err(usage(MENU_USAGE));
            };
            settings.background = parse_color_alpha(color)?;
        }
        "text" => {
            let [color] = rest else {
                return Err(usage(MENU_USAGE));
            };
            settings.text = parse_color_alpha(color)?;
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
            settings.colors.set(target, parse_color_alpha(color)?);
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

/// The target of a `snap` line: which mode (and, for `node`, which part of it) it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SnapTarget {
    /// Grid snapping.
    Grid,
    /// Node snapping, and its capture radius.
    Node,
    /// Middle snapping of the creation tools.
    Middle,
    /// Beam snapping: a point along the member under the pointer.
    Beam,
    /// Tangent snapping: the tangent point of a circle or arc in the section editor.
    Tangent,
    /// The ortho lock of the beam tool.
    Ortho,
}

impl SnapTarget {
    /// The target `word` names, or `None` for anything else.
    fn of(word: &str) -> Option<Self> {
        match word.to_lowercase().as_str() {
            "grid" => Some(Self::Grid),
            "node" => Some(Self::Node),
            "middle" => Some(Self::Middle),
            "beam" => Some(Self::Beam),
            "tangent" => Some(Self::Tangent),
            "ortho" => Some(Self::Ortho),
            _ => None,
        }
    }
}

/// `snap [grid|node|middle|beam|tangent|ortho [on|off|toggle]]` / `snap node radius <points>`:
/// prints or changes the snapping modes and the ortho lock.
///
/// `grid` makes the editing tools land on the nodes of the ground grid; `node` makes the
/// **beam tool** capture the node under the pointer instead of the ground, so a member ends
/// exactly on a node, and `radius` is how close the pointer has to be to that node's marker,
/// in screen points. `middle` makes both creation tools capture the middle of a member within
/// that same radius, so a node can be placed exactly halfway along it - and a node placed
/// there cuts the member in two. `beam` makes both tools capture **any point along** a member
/// within that radius: the crosshair slides on the member and the block asks for the distance
/// from its start, which `model beam split` cuts the member at. `tangent` makes the section
/// editor's line tool capture the tangent point on a circle or an arc edge of the draft the
/// pointer is near, so the edge it draws touches that curve tangentially. `ortho` locks the far
/// end of the member being drawn on the `X`, `Y` or `Z` axis through its first end. Nothing here
/// touches the model, so it is not on the undo history; the status bar's six icons and the
/// radius popup are the GUI controls of this verb.
fn snap(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(target) = args.first() else {
        return Ok(describe_snap(context.snap));
    };
    let target = SnapTarget::of(target).ok_or_else(|| usage(SNAP_USAGE))?;
    let rest = &args[1..];
    let Some(action) = rest.first() else {
        // Naming the target without an action only asks for its state.
        return Ok(describe_snap(context.snap));
    };

    let mut settings = context.snap.clamped();
    match target {
        SnapTarget::Grid => {
            no_more_args(&rest[1..], SNAP_USAGE)?;
            settings.grid =
                flip(&action.to_lowercase(), settings.grid).ok_or_else(|| usage(SNAP_USAGE))?;
        }
        SnapTarget::Middle => {
            no_more_args(&rest[1..], SNAP_USAGE)?;
            settings.middle =
                flip(&action.to_lowercase(), settings.middle).ok_or_else(|| usage(SNAP_USAGE))?;
        }
        SnapTarget::Beam => {
            no_more_args(&rest[1..], SNAP_USAGE)?;
            settings.beam =
                flip(&action.to_lowercase(), settings.beam).ok_or_else(|| usage(SNAP_USAGE))?;
        }
        SnapTarget::Tangent => {
            no_more_args(&rest[1..], SNAP_USAGE)?;
            settings.tangent =
                flip(&action.to_lowercase(), settings.tangent).ok_or_else(|| usage(SNAP_USAGE))?;
        }
        SnapTarget::Ortho => {
            no_more_args(&rest[1..], SNAP_USAGE)?;
            settings.ortho =
                flip(&action.to_lowercase(), settings.ortho).ok_or_else(|| usage(SNAP_USAGE))?;
        }
        SnapTarget::Node => match action.as_str() {
            "radius" => {
                let [value] = &rest[1..] else {
                    return Err(usage(SNAP_USAGE));
                };
                settings.radius = parse_snap_radius(value)?;
            }
            _ => {
                no_more_args(&rest[1..], SNAP_USAGE)?;
                settings.node =
                    flip(&action.to_lowercase(), settings.node).ok_or_else(|| usage(SNAP_USAGE))?;
            }
        },
    }
    Ok(describe_snap(settings).effect(Effect::Snap(settings)))
}

/// `input [auto|polar|relative|absolute]`: prints or changes the input mode of a move's
/// vector fields.
///
/// The mode decides how the move block reads its displacement: `auto` follows the geometry
/// that aimed the move (`Dist`/`θ` on the free plane, deltas on a capture, one signed axis
/// field under `snap ortho`), `polar` reads `Dist` and `θ` from the move origin, `relative`
/// the `ΔX`/`ΔY`/`ΔZ` vector and `absolute` the new `X`/`Y`/`Z` of the move origin - the three
/// layouts `!`, `@` and `#` pick while a move is in flight. The choice is the **default of
/// every following move** in the 3D view and the section editor alike, whatever tool is
/// armed, until the user changes it again; `input auto` returns to the aim geometry. Nothing
/// here touches the model, so it is not on the undo history; the status bar's input-mode
/// group and the three keys are its GUI controls.
fn input(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(word) = args.first() else {
        return Ok(CommandOutcome::text(super::input_command(context.input)));
    };
    no_more_args(&args[1..], INPUT_USAGE)?;
    let mode = InputMode::from_token(word).ok_or_else(|| usage(INPUT_USAGE))?;
    Ok(CommandOutcome::text(super::input_command(mode)).effect(Effect::InputMode(mode)))
}

/// The mode `action` asks for: `on`, `off`, the opposite of `current` for `toggle`, or
/// `None` for a word that is not one of the three.
fn flip(action: &str, current: bool) -> Option<bool> {
    match action {
        "on" => Some(true),
        "off" => Some(false),
        "toggle" => Some(!current),
        _ => None,
    }
}

/// Parses a node-snap radius in points, clamped into the allowed range and rounded to a
/// tenth, so the line the command prints reproduces what it stored.
fn parse_snap_radius(text: &str) -> Result<f32, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a radius in points",
    };
    match text.parse::<f32>() {
        Ok(radius) if radius.is_finite() => {
            let radius = clamp_snap_radius(radius);
            Ok((radius * 10.0).round() / 10.0)
        }
        _ => Err(invalid()),
    }
}

/// Prints `settings` as the commands that would set the snapping modes again.
fn describe_snap(settings: SnapSettings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::snap_commands(settings) {
        outcome = outcome.line(command);
    }
    outcome
}

/// `shortcut [set <action> <chord> | reset [<action>] | dialog]`: prints or changes
/// the key every keyboard shortcut is bound to, or opens the dialog.
///
/// The actions themselves are code (`crate::shortcut::ShortcutAction`): each one
/// owns the command line(s) it queues, so a binding can never carry a command of its
/// own. `set` refuses a chord another action already holds, and `reset` puts one
/// action - or all of them - back on the default of this build. The GUI control is
/// `Help ▸ Keyboard Shortcuts…`, whose `OK` sends the same `set`/`reset` lines.
fn shortcut(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(form) = args.first().map(String::as_str) else {
        return Ok(describe_shortcuts(context.shortcuts));
    };
    let rest = &args[1..];

    match form {
        "set" => {
            let [action, chord] = rest else {
                return Err(usage(SHORTCUT_USAGE));
            };
            let action =
                ShortcutAction::from_id(action).ok_or_else(|| CommandError::InvalidValue {
                    value: action.clone(),
                    expected: SHORTCUT_ACTION_EXPECTED,
                })?;
            let chord = ShortcutChord::parse(chord).ok_or_else(|| CommandError::InvalidValue {
                value: chord.clone(),
                expected: SHORTCUT_CHORD_EXPECTED,
            })?;
            let bindings =
                context
                    .shortcuts
                    .with(action, chord)
                    .map_err(|owner| CommandError::Conflict {
                        chord: chord.to_text(),
                        action: owner.id(),
                    })?;
            Ok(describe_shortcuts(bindings).effect(Effect::Shortcuts(bindings)))
        }
        "reset" => {
            let bindings = match rest {
                // The whole table goes back to the defaults of this build.
                [] => ShortcutBindings::defaults(),
                [action] => {
                    let action = ShortcutAction::from_id(action).ok_or_else(|| {
                        CommandError::InvalidValue {
                            value: action.clone(),
                            expected: SHORTCUT_ACTION_EXPECTED,
                        }
                    })?;
                    context.shortcuts.reset(action)
                }
                _ => return Err(usage(SHORTCUT_USAGE)),
            };
            Ok(describe_shortcuts(bindings).effect(Effect::Shortcuts(bindings)))
        }
        "dialog" => {
            no_more_args(rest, SHORTCUT_USAGE)?;
            Ok(CommandOutcome::text("opened the Keyboard Shortcuts dialog")
                .effect(Effect::OpenShortcutsDialog))
        }
        _ => Err(usage(SHORTCUT_USAGE)),
    }
}

/// Prints the canonical line of every shortcut action.
fn describe_shortcuts(bindings: ShortcutBindings) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for command in super::shortcut_commands(bindings) {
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

/// `model node|beam …`: prints or changes the nodes and beams of the model.
///
/// Every form that changes the model returns one `Effect::Model`, carrying the change and
/// the line it printed: the dispatcher applies it and records it on the undo history, so
/// `undo` reverts exactly this change and names it the same way. A change that touches
/// several records - the nodes a beam needs, or the beams a deleted node carried - travels
/// as one `ModelEdit::Batch`, so it is still one line and one undo entry.
///
/// The reading forms (`model`, `model node`, `model node list`, `model beam`, `model beam
/// list`) change nothing.
fn model(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(target) = args.first() else {
        return Ok(describe_model(context));
    };
    let rest = &args[1..];
    if target.eq_ignore_ascii_case("node") {
        let Some(subcommand) = rest.first().map(String::as_str) else {
            // Naming the target without an action only asks for the nodes.
            return Ok(describe_nodes(context));
        };
        return match subcommand {
            "list" => {
                no_more_args(&rest[1..], MODEL_USAGE)?;
                Ok(describe_nodes(context))
            }
            "add" => add_node(context, &rest[1..]),
            "move" => move_node(context, &rest[1..]),
            "delete" => delete_node(context, &rest[1..]),
            "tool" => node_tool(context, &rest[1..]),
            _ => Err(usage(MODEL_USAGE)),
        };
    }
    if target.eq_ignore_ascii_case("beam") {
        let Some(subcommand) = rest.first().map(String::as_str) else {
            return Ok(describe_beams(context));
        };
        return match subcommand {
            "list" => {
                no_more_args(&rest[1..], MODEL_USAGE)?;
                Ok(describe_beams(context))
            }
            "add" => add_beam(context, &rest[1..]),
            "split" => split_beam(context, &rest[1..]),
            "orientation" => orient_beam(context, &rest[1..]),
            "group" => regroup_beam(context, &rest[1..]),
            "line" => beam_shown(context, BeamPart::Line, &rest[1..]),
            "profile" => beam_shown(context, BeamPart::Profile, &rest[1..]),
            "delete" => delete_beam(context, &rest[1..]),
            "tool" => beam_tool(context, &rest[1..]),
            _ => Err(usage(MODEL_USAGE)),
        };
    }
    if target.eq_ignore_ascii_case("group") {
        let Some(subcommand) = rest.first().map(String::as_str) else {
            return Ok(describe_groups(context));
        };
        return match subcommand {
            "list" => {
                no_more_args(&rest[1..], MODEL_USAGE)?;
                Ok(describe_groups(context))
            }
            "add" => add_group(context, &rest[1..]),
            "rename" => rename_group(context, &rest[1..]),
            "color" => recolor_group(context, &rest[1..]),
            "current" => current_group(context, &rest[1..]),
            "section" => group_section(context, &rest[1..]),
            "material" => group_material(context, &rest[1..]),
            "delete" => delete_group(context, &rest[1..]),
            _ => Err(usage(MODEL_USAGE)),
        };
    }
    if target.eq_ignore_ascii_case("clean") {
        no_more_args(rest, MODEL_USAGE)?;
        return clean_geometry(context);
    }
    Err(usage(MODEL_USAGE))
}

/// `section [list | properties <id> | add … | rename … | delete <id> | dialog]`: the beam
/// profiles of the model.
///
/// A section is the cross-section of the members of a group: the model keeps it beside the
/// geometry (`src/model/section`), measures its area, its two second moments, its torsion
/// constant and its shear factors from the outline, and a group names the one its members
/// are made of (`model group section`).
fn section(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_sections(context));
    };
    let rest = &args[1..];
    match subcommand {
        "list" => {
            no_more_args(rest, SECTION_USAGE)?;
            Ok(describe_sections(context))
        }
        "properties" => {
            let [id] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            Ok(CommandOutcome::text(section_line(existing_section(
                context, id,
            )?)))
        }
        "add" => add_section(context, rest),
        "rename" => rename_section(context, rest),
        "name" => name_section(context, rest),
        "delete" => delete_section(context, rest),
        "dialog" => {
            no_more_args(rest, SECTION_USAGE)?;
            Ok(CommandOutcome::text("opened the Section dialog").effect(Effect::OpenSectionDialog))
        }
        // The methods whose tool has not landed yet: the line exists, the menu queues it, and
        // the console says what it will open.
        "variable" => section_method(rest, SECTION_VARIABLE_NOT_YET),
        "library" => section_method(rest, SECTION_LIBRARY_NOT_YET),
        "user" => section_user(context, rest),
        "custom" => custom_section(context, rest),
        "line" => add_section_line(context, rest),
        "point" => add_section_point(context, rest),
        "rectangle" => add_section_rectangle(context, rest),
        "circle" => add_section_circle(context, rest),
        "radius" => section_radius(context, rest),
        "arc" => section_arc(context, rest),
        "fillet" => round_section_corner(context, rest, FilletMethod::Fillet),
        "chamfer" => round_section_corner(context, rest, FilletMethod::Chamfer),
        "close" => close_section(context, rest),
        "save" => save_section(context, rest),
        "edit" => edit_section(context, rest),
        "discard" => discard_section(context, rest),
        "unsaved" => unsaved_section(context, rest),
        "mesh" => section_mesh(context, rest),
        "tool" => section_tool(context, rest),
        "axes" => section_axes(context, rest),
        "select" => section_select(context, rest),
        "construction" => section_construction(context, rest),
        "move" => move_section(context, rest),
        "rotate" => rotate_section(context, rest),
        "scale" => scale_section(context, rest),
        "symmetry" => symmetry_section(context, rest),
        "copy" => copy_section(context, rest),
        "offset" => offset_section(context, rest),
        "erase" => erase_section(context, rest),
        "center" => center_section(context, rest),
        "zoom" => section_zoom(context, rest),
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section tool <point|line|circle|fillet|select> […]`: the drawing tool in hand.
///
/// The `Geometry` frame of the `Sections` pane queues the `toggle` form of these lines, and `Esc`
/// queues `… off` - the console records the escape like any other action. Naming a tool without an
/// action prints its state, like `model node tool`. `select` is the editor's **selection mode**:
/// `section tool select` puts the creation tool down, and the frame's cursor icon queues that line.
/// `circle` carries a **method** - `center` (centre then radius), `diameter` (two opposite points)
/// or `3points` (three points on the circle) - and `fillet` carries its **corner** - `fillet` (an
/// arc) or `chamfer` (a straight cut): a method word arms the tool with it (the icon's menu queues
/// those lines), `on`/`toggle` arm it with the method it already holds, `off` puts it down, and
/// naming it without an action prints its state. Arming one tool puts the other down: one
/// creation tool is ever in the hand, and `None` (every tool down) is the selection mode. The
/// **construction** toggle that closes the row of the frame is `section construction`.
fn section_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [name, rest @ ..] = args else {
        return Err(usage(SECTION_USAGE));
    };
    if name == "select" {
        return section_tool_select(context, rest);
    }
    let tool = SectionTool::from_name(name).ok_or_else(|| CommandError::InvalidValue {
        value: name.clone(),
        expected: "`point`, `line`, `rectangle`, `circle`, `arc`, `fillet`, `mesh` or `select`",
    })?;
    if tool == SectionTool::Circle {
        return section_circle_tool(context, rest);
    }
    if tool == SectionTool::Arc {
        return section_arc_tool(context, rest);
    }
    if tool == SectionTool::Fillet {
        return section_fillet_tool(context, rest);
    }
    if tool == SectionTool::Mesh {
        return section_mesh_tool(context, rest);
    }
    let armed = context.section.tool == Some(tool);
    let next = match rest {
        // Naming the tool without an action only asks for its state.
        [] => armed,
        [action] => match action.as_str() {
            "on" => true,
            "off" => false,
            "toggle" => !armed,
            _ => return Err(usage(SECTION_USAGE)),
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let state = next.then_some(tool);
    let line = super::section_tool_command(tool, next);
    if state == context.section.tool {
        // Nothing changes: the line still reports the state it found.
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line).effect(Effect::SectionTool(state)))
}

/// `section tool select`: puts the creation tool in hand down - the editor's selection mode.
///
/// The first icon of the `Geometry` frame (the arrow cursor) queues this line. `on` is accepted
/// and means the same thing; the mode has nothing to turn off, so no other action is a form.
/// `point` is the first creation tool (`section tool point`), never `node`: a node is the 3D
/// view's word, a point is the draft's.
fn section_tool_select(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    match args {
        [] => {}
        [action] if action == "on" => {}
        _ => return Err(usage(SECTION_USAGE)),
    }
    let line = "section tool select";
    if context.section.tool.is_none() {
        // Selection mode already: the line still reports the state it found.
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line).effect(Effect::SectionTool(None)))
}

/// `section tool circle [center|diameter|3points | on|off|toggle]`: the circle tool and its method.
///
/// A method word arms the tool with that method and never toggles it off - picking a method in the
/// `Circle` icon's menu always arms the tool. `on` and `toggle` keep the method the tool holds,
/// `off` puts it down, and the bare form prints `section tool circle <method>` (or
/// `section tool circle off` while the tool is down). The method is set through its own effect, so
/// the editor drops the points in hand when it changes.
fn section_circle_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let armed = context.section.tool == Some(SectionTool::Circle);
    let current = context.section.circle_method;
    let (method, next) = match args {
        // Naming the tool without an action only asks for its state.
        [] => (current, armed),
        [action] => match CircleMethod::from_name(action) {
            Some(method) => (method, true),
            None => match action.as_str() {
                "on" => (current, true),
                "off" => (current, false),
                "toggle" => (current, !armed),
                _ => return Err(usage(SECTION_USAGE)),
            },
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let state = next.then_some(SectionTool::Circle);
    let line = super::section_circle_tool_command(method, next);
    let mut outcome = CommandOutcome::text(line);
    if method != current {
        outcome = outcome.effect(Effect::SectionCircleMethod(method));
    }
    if state != context.section.tool {
        outcome = outcome.effect(Effect::SectionTool(state));
    }
    Ok(outcome)
}

/// `section tool arc [3points|start-center-end|start-center-angle | on|off|toggle]`: the arc
/// tool and its method.
///
/// A method word arms the tool with that method and never toggles it off - picking a method in
/// the `Arc` icon's menu always arms the tool. `on` and `toggle` keep the method the tool holds,
/// `off` puts it down, and the bare form prints `section tool arc <method>` (or
/// `section tool arc off` while the tool is down). The method is set through its own effect, so
/// the editor drops the points in hand when it changes.
fn section_arc_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let armed = context.section.tool == Some(SectionTool::Arc);
    let current = context.section.arc_method;
    let (method, next) = match args {
        // Naming the tool without an action only asks for its state.
        [] => (current, armed),
        [action] => match ArcMethod::from_name(action) {
            Some(method) => (method, true),
            None => match action.as_str() {
                "on" => (current, true),
                "off" => (current, false),
                "toggle" => (current, !armed),
                _ => return Err(usage(SECTION_USAGE)),
            },
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let state = next.then_some(SectionTool::Arc);
    let line = super::section_arc_tool_command(method, next);
    let mut outcome = CommandOutcome::text(line);
    if method != current {
        outcome = outcome.effect(Effect::SectionArcMethod(method));
    }
    if state != context.section.tool {
        outcome = outcome.effect(Effect::SectionTool(state));
    }
    Ok(outcome)
}

/// `section tool fillet [fillet|chamfer | on|off|toggle]`: the fillet tool and the corner it makes.
///
/// A corner word arms the tool with it and never toggles it off - picking `Fillet` or `Chamfer` in
/// the `Fillet` icon's menu always arms the tool. `on` and `toggle` keep the corner the tool holds,
/// `off` puts it down, and the bare form prints `section tool fillet <corner>` (or
/// `section tool fillet off` while the tool is down). The corner is set through its own effect, so
/// the editor drops the lines in hand when it changes; arming the tool with two lines of one
/// corner already selected takes them as the corner and starts at the size.
fn section_fillet_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let armed = context.section.tool == Some(SectionTool::Fillet);
    let current = context.section.fillet_method;
    let (method, next) = match args {
        // Naming the tool without an action only asks for its state.
        [] => (current, armed),
        [action] => match FilletMethod::from_name(action) {
            Some(method) => (method, true),
            None => match action.as_str() {
                "on" => (current, true),
                "off" => (current, false),
                "toggle" => (current, !armed),
                _ => return Err(usage(SECTION_USAGE)),
            },
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let state = next.then_some(SectionTool::Fillet);
    let line = super::section_fillet_tool_command(method, next);
    let mut outcome = CommandOutcome::text(line);
    if method != current {
        outcome = outcome.effect(Effect::SectionFilletMethod(method));
    }
    if state != context.section.tool {
        outcome = outcome.effect(Effect::SectionTool(state));
    }
    Ok(outcome)
}

/// `section save [<name>] [group <id>]`: saves the custom-section draft as a section of the
/// model - outline, tessellation and construction curves together.
///
/// A draft opened from a section (`section edit`) updates that section **in place**: it keeps its
/// id, so every group made of it follows the edit, and its name is made unique in the model
/// against every section but itself. A fresh draft adds a section under a new id. When the line
/// names a group (`group <id>`), that group's members are made of the section in the same
/// change: one undo entry.
fn save_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let mut name = None;
    let mut group = None;
    let mut index = 0;
    while index < args.len() {
        let token = &args[index];
        if token.eq_ignore_ascii_case("group") {
            let Some(id) = args.get(index + 1) else {
                return Err(usage(SECTION_USAGE));
            };
            group = Some(existing_group(context, id)?.clone());
            index += 2;
            continue;
        }
        if name.is_some() {
            return Err(usage(SECTION_USAGE));
        }
        name = Some(section_name(token)?);
        index += 1;
    }
    let wanted = match name {
        Some(name) => name,
        None => context
            .section
            .name
            .clone()
            .ok_or(CommandError::Unavailable(NO_SECTION_OPEN))?,
    };
    let name = context
        .model
        .unique_section_name(&wanted, context.section.source);
    let line = format!("section save \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::SaveSection {
        name,
        group,
        close: false,
    }))
}

/// `section discard`: closes the custom-section editor and drops its draft - the line the cross
/// on the editor tab queues.
///
/// A draft the project does not have (`SectionSnapshot::unsaved`) is never thrown away on the
/// spot: the **Unsaved section** prompt opens instead, and its answers are `section unsaved
/// save|discard|cancel` - the twin of the project's own `file unsaved …`. A draft that holds
/// nothing (an empty one, or one matching the section `section edit` opened) closes at once.
fn discard_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, SECTION_USAGE)?;
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if context.section.unsaved {
        return Ok(CommandOutcome::default().effect(Effect::SectionUnsavedPrompt));
    }
    Ok(CommandOutcome::default().effect(Effect::DiscardSection))
}

/// `section unsaved save|discard|cancel` - the three answers of the **Unsaved section** prompt:
/// `save` stores the draft into the project and closes the editor (a draft that cannot be saved
/// answers why and leaves it open), `discard` closes it without saving, and `cancel` leaves the
/// editor exactly as it was.
fn unsaved_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [answer] = args else {
        return Err(usage(SECTION_USAGE));
    };
    match answer.as_str() {
        "cancel" => Ok(CommandOutcome::text(
            "cancelled - the section was left as it was",
        )),
        "discard" => {
            if !context.section.open {
                return Err(CommandError::Unavailable(NO_SECTION_OPEN));
            }
            Ok(CommandOutcome::default().effect(Effect::DiscardSection))
        }
        "save" => {
            if !context.section.open {
                return Err(CommandError::Unavailable(NO_SECTION_OPEN));
            }
            let wanted = context
                .section
                .name
                .clone()
                .ok_or(CommandError::Unavailable(NO_SECTION_OPEN))?;
            let name = context
                .model
                .unique_section_name(&wanted, context.section.source);
            let line = format!("section save \"{name}\"");
            Ok(CommandOutcome::text(line).effect(Effect::SaveSection {
                name,
                group: None,
                close: true,
            }))
        }
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section user [list | save [<name>] | add <name> [group <id>] | delete <name> | export <id>]`:
/// the **user section library** - the profiles the user saved, in the `sections/` folder of the
/// settings layout, for use in any project.
///
/// The bare form opens the library dialog (the `User library` item of the `Sections` sheet's
/// method menu queues it) and `list` prints the entries; the files themselves are read and
/// written by the dispatcher, next to the console lines that report it.
fn section_user(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    match args.first().map(String::as_str) {
        None => Ok(CommandOutcome::text("opened the User library dialog")
            .effect(Effect::OpenUserSectionDialog)),
        Some("list") => {
            no_more_args(&args[1..], SECTION_USAGE)?;
            Ok(user_section_list(context))
        }
        Some("save") => user_section_save(context, &args[1..]),
        Some("add") => user_section_add(context, &args[1..]),
        Some("delete") => user_section_delete(context, &args[1..]),
        Some("export") => user_section_export(context, &args[1..]),
        Some(_) => Err(usage(SECTION_USAGE)),
    }
}

/// The entries of the user library, one `user section: <name> (<profile>)` line each.
fn user_section_list(context: &CommandContext<'_>) -> CommandOutcome {
    if context.user_sections.is_empty() {
        return CommandOutcome::text(NO_USER_SECTIONS);
    }
    let mut outcome = CommandOutcome::default();
    for entry in &context.user_sections {
        outcome = outcome.line(format!("user section: {} ({})", entry.name, entry.profile));
    }
    outcome
}

/// The name of the user library entry `text` names, or the `invalid value` error listing what
/// the library holds.
fn existing_user_section<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a str, CommandError> {
    let name = section_name(text)?;
    context
        .user_sections
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.name.as_str())
        .ok_or(CommandError::InvalidValue {
            value: text.to_owned(),
            expected: "the name of a section in the user library (type \"section user list\" to \
                       read it)",
        })
}

/// `section user save [<name>]`: saves the open custom-section draft into the user library -
/// outline, tessellation and construction curves together - replacing an entry of that name.
///
/// Not a model change: the library is user data beside the settings, so this is never an undo
/// entry and never marks the project dirty. Without a name the draft's own name is used.
fn user_section_save(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let name = match args {
        [] => context
            .section
            .name
            .clone()
            .ok_or(CommandError::Unavailable(NO_SECTION_OPEN))?,
        [name] => section_name(name)?,
        _ => return Err(usage(SECTION_USAGE)),
    };
    let line = format!("section user save \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::SaveUserSection { name }))
}

/// `section user add <name> [group <id>]`: adds a section of the user library to the project.
///
/// The entry becomes a section of the model under a fresh id and the name made unique in the
/// model, and - when the line names a group - that group's members are made of it: one change
/// and one undo entry, exactly like `section save … group <id>`.
fn user_section_add(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let Some(text) = args.first() else {
        return Err(usage(SECTION_USAGE));
    };
    let name = existing_user_section(context, text)?.to_owned();
    let group = match &args[1..] {
        [] => None,
        [word, id] if word.eq_ignore_ascii_case("group") => {
            Some(existing_group(context, id)?.clone())
        }
        _ => return Err(usage(SECTION_USAGE)),
    };
    let line = format!("section user add \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::AddUserSection { name, group }))
}

/// `section user delete <name>`: removes an entry from the user library. Not a model change.
fn user_section_delete(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [text] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let name = existing_user_section(context, text)?.to_owned();
    let line = format!("section user delete \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::DeleteUserSection { name }))
}

/// `section user export <id>`: stores a section of the model in the user library, under the
/// name it carries - a parametric profile as well as a drawn one.
fn user_section_export(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let section = existing_section(context, id)?;
    let line = format!("section user export {}", section.id);
    Ok(CommandOutcome::text(line).effect(Effect::ExportUserSection(section.id)))
}

/// `material [list | properties <id> | edit <id> | rename <id> <name> | delete <id> | custom |
/// load default|user "<name>" | library [default|user] | default [list] | user […] | save |
/// name | standard | set | unsaved]`: the materials of the model and the two libraries.
///
/// A material is what the members of a group are made of: the model keeps it beside the geometry
/// (`src/model/material.rs`) and a group names the one its members are made of (`model group
/// material`). The `Materials` tab of the tool sidedock edits one material at a time - a draft
/// that `material custom`, `material load` or `material edit` open; `material set|name|standard`
/// change it and `material save` stores it in the project.
fn material(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Ok(describe_materials(context));
    };
    let rest = &args[1..];
    match subcommand {
        "list" => {
            no_more_args(rest, MATERIAL_USAGE)?;
            Ok(describe_materials(context))
        }
        "properties" => {
            let [id] = rest else {
                return Err(usage(MATERIAL_USAGE));
            };
            Ok(CommandOutcome::text(material_line(existing_material(
                context, id,
            )?)))
        }
        "edit" => edit_material(context, rest),
        "add" => add_material(context, rest),
        "rename" => rename_material(context, rest),
        "delete" => delete_material(context, rest),
        "custom" => {
            no_more_args(rest, MATERIAL_USAGE)?;
            Ok(CommandOutcome::text("material custom").effect(Effect::MaterialCustom))
        }
        "load" => load_material(context, rest),
        "library" => {
            let library = match rest.first() {
                None => MaterialLibrary::Default,
                Some(token) => {
                    MaterialLibrary::from_name(token).ok_or_else(|| CommandError::InvalidValue {
                        value: token.clone(),
                        expected: MATERIAL_LIBRARY_EXPECTED,
                    })?
                }
            };
            if rest.len() > 1 {
                return Err(usage(MATERIAL_USAGE));
            }
            Ok(
                CommandOutcome::text(format!("material library {}", library.name()))
                    .effect(Effect::OpenMaterialLibraryDialog(library)),
            )
        }
        "default" => material_default(context, rest),
        "user" => material_user(context, rest),
        "save" => save_material_command(context, rest),
        "name" => name_material(context, rest),
        "standard" => standard_material(context, rest),
        "set" => set_material(context, rest),
        "unsaved" => material_unsaved(context, rest),
        _ => Err(usage(MATERIAL_USAGE)),
    }
}

/// Prints every material of the model, in id order.
fn describe_materials(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for material in context.model.materials() {
        outcome = outcome.line(material_line(material));
    }
    if context.model.materials().next().is_none() {
        outcome = outcome.line("no materials in the model");
    }
    outcome
}

/// One material as the console prints it: id, name, the standard it refers to and its nine
/// characteristics in the engineering units the `Materials` tab and the library files use.
///
/// The read-out groups them: the elastic constants, the mass, the expansion, the two strengths
/// (yield then tensile) and the two thermal constants.
fn material_line(material: &Material) -> String {
    let standard = match &material.standard {
        Some(standard) => format!(" ({standard})"),
        None => String::new(),
    };
    let mut line = format!("material {} {}{}", material.id, material.name, standard);
    let symbols = [
        (MaterialField::Young, "E"),
        (MaterialField::Poisson, "nu"),
        (MaterialField::Shear, "G"),
        (MaterialField::Density, "rho"),
        (MaterialField::Expansion, "alpha"),
        (MaterialField::Yield, "fy"),
        (MaterialField::Tensile, "fu"),
        (MaterialField::Conductivity, "lambda"),
        (MaterialField::SpecificHeat, "cp"),
    ];
    for (field, symbol) in symbols {
        let value = format_number(field.to_unit(material.value(field)));
        // Poisson's ratio is dimensionless: it carries no unit symbol.
        if field == MaterialField::Poisson {
            line.push_str(&format!(", {symbol} {value}"));
        } else {
            line.push_str(&format!(", {symbol} {value} {}", field.unit()));
        }
    }
    line
}

/// The material a command names, or the `invalid value` error that lists the ids.
fn existing_material<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a Material, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "the id of an existing material",
    };
    let id = MaterialId::parse(text).ok_or_else(invalid)?;
    context.model.material(id).ok_or_else(invalid)
}

/// A material name as typed, trimmed - or the `invalid value` error when it is unusable.
///
/// Like a section name it may hold spaces (`material rename 1 "A572 Gr 50"`), which is why the
/// tab quotes it on the line it queues; the double quote itself cannot be part of a name.
fn material_name(text: &str) -> Result<String, CommandError> {
    let name = text.trim();
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a material name (no double quote)",
    };
    if name.is_empty() || name.contains('"') {
        return Err(invalid());
    }
    Ok(name.to_owned())
}

/// The name of the material being edited, or the error that says none is.
fn open_material_name(context: &CommandContext<'_>) -> Result<String, CommandError> {
    if !context.material.open {
        return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
    }
    context
        .material
        .name
        .clone()
        .ok_or(CommandError::Unavailable(NO_MATERIAL_OPEN))
}

/// `material edit <id>`: opens a material of the model in the `Materials` tab.
fn edit_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let material = existing_material(context, id)?;
    let line = format!("material {} opened: {}", material.id, material.name);
    Ok(CommandOutcome::text(line).effect(Effect::MaterialEdit(material.id)))
}

/// `material rename <id> <name>`: renames a material, under the model's uniqueness rule.
fn rename_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, name] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let before = existing_material(context, id)?.clone();
    let wanted = material_name(name)?;
    let unique = context.model.unique_material_name(&wanted, Some(before.id));
    let after = before.with_name(unique);
    if before == after {
        return Ok(CommandOutcome::text(format!(
            "material {} is already named {}",
            before.id, before.name
        )));
    }
    let line = format!("material {} renamed to {}", after.id, after.name);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateMaterial { before, after },
        label: line,
    }))
}

/// `material delete <id>`: deletes a material no group uses and the tab does not edit.
fn delete_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let material = existing_material(context, id)?.clone();
    if context.model.groups_using_material(material.id) > 0 {
        return Err(CommandError::Unavailable(
            "the material is still used by a group - pick another material for that group first",
        ));
    }
    if context.material.source == Some(material.id) {
        return Err(CommandError::Unavailable(
            "the material is open in the Materials tab - leave it first",
        ));
    }
    let line = format!("material {} deleted", material.id);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::RemoveMaterial(material),
        label: line,
    }))
}

/// The `(library, name)` pair a `material load|add <default|user> "<name>"` line names.
///
/// Both the library token and the name are validated against the entries the command context
/// carries, so an unknown library or a name the library does not hold fails with the `invalid
/// value` error that says what was expected.
fn library_entry(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<(MaterialLibrary, String), CommandError> {
    let [library_token, name_token] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let library =
        MaterialLibrary::from_name(library_token).ok_or_else(|| CommandError::InvalidValue {
            value: library_token.clone(),
            expected: MATERIAL_LIBRARY_EXPECTED,
        })?;
    let name = material_name(name_token)?;
    let entries = match library {
        MaterialLibrary::Default => &context.default_materials,
        MaterialLibrary::User => &context.user_materials,
    };
    if !entries.iter().any(|entry| entry.name == name) {
        return Err(CommandError::InvalidValue {
            value: name,
            expected: "the name of a material in the library",
        });
    }
    Ok((library, name))
}

/// `material load default|user "<name>"`: loads a library entry into the `Materials` tab, as the
/// draft `material save` then stores in the project.
fn load_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let (library, name) = library_entry(context, args)?;
    let line = format!("material load {} \"{name}\"", library.name());
    Ok(CommandOutcome::text(line).effect(Effect::MaterialLoad { library, name }))
}

/// `material add <default|user> "<name>"`: adds a library entry to the project as a material of
/// its own - one `AddMaterial` under a fresh id, the name made unique in the model.
///
/// The row click of the material library dialog queues this line, so a material loaded from a
/// library is a project record at once and the groups can name it without a `material save`.
fn add_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let (library, name) = library_entry(context, args)?;
    let line = format!("material add {} \"{name}\"", library.name());
    Ok(CommandOutcome::text(line).effect(Effect::AddLibraryMaterial { library, name }))
}

/// Prints the entries of one material library, or the line that says it holds none.
fn describe_library(
    entries: &[crate::io::material_file::LibraryEntry],
    kind: &str,
    empty: &str,
) -> CommandOutcome {
    if entries.is_empty() {
        return CommandOutcome::text(empty);
    }
    let mut outcome = CommandOutcome::default();
    for entry in entries {
        let standard = match &entry.standard {
            Some(standard) => format!(" ({standard})"),
            None => String::new(),
        };
        outcome = outcome.line(format!("{kind} material: {}{standard}", entry.name));
    }
    outcome
}

/// `material default [list]`: prints the entries of the read-only default library.
fn material_default(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    match args.first().map(String::as_str) {
        None => Ok(describe_library(
            &context.default_materials,
            "default",
            NO_DEFAULT_MATERIALS,
        )),
        Some("list") => {
            no_more_args(&args[1..], MATERIAL_USAGE)?;
            Ok(describe_library(
                &context.default_materials,
                "default",
                NO_DEFAULT_MATERIALS,
            ))
        }
        _ => Err(usage(MATERIAL_USAGE)),
    }
}

/// `material user [list | save [<name>] | delete <name> | export <id>]`: the user's own library.
fn material_user(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    match args.first().map(String::as_str) {
        None => Ok(CommandOutcome::text("opened the Material library dialog")
            .effect(Effect::OpenMaterialLibraryDialog(MaterialLibrary::User))),
        Some("list") => {
            no_more_args(&args[1..], MATERIAL_USAGE)?;
            Ok(describe_library(
                &context.user_materials,
                "user",
                NO_USER_MATERIALS,
            ))
        }
        Some("save") => {
            let name = match args.get(1) {
                Some(text) => material_name(text)?,
                None => open_material_name(context)?,
            };
            if args.len() > 2 {
                return Err(usage(MATERIAL_USAGE));
            }
            if !context.material.open {
                return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
            }
            let line = format!("material user save \"{name}\"");
            Ok(CommandOutcome::text(line).effect(Effect::SaveUserMaterial { name }))
        }
        Some("delete") => {
            let [_, name] = args else {
                return Err(usage(MATERIAL_USAGE));
            };
            let name = material_name(name)?;
            if !context
                .user_materials
                .iter()
                .any(|entry| entry.name == name)
            {
                return Err(CommandError::InvalidValue {
                    value: name,
                    expected: "the name of a material in the user library",
                });
            }
            let line = format!("material user delete \"{name}\"");
            Ok(CommandOutcome::text(line).effect(Effect::DeleteUserMaterial { name }))
        }
        Some("export") => {
            let [_, id] = args else {
                return Err(usage(MATERIAL_USAGE));
            };
            let material = existing_material(context, id)?;
            let line = format!("material user export {}", material.id);
            Ok(CommandOutcome::text(line).effect(Effect::ExportUserMaterial(material.id)))
        }
        _ => Err(usage(MATERIAL_USAGE)),
    }
}

/// `material save ["<name>"]`: stores the material being edited in the project.
fn save_material_command(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let name = match args.first() {
        Some(text) => material_name(text)?,
        None => open_material_name(context)?,
    };
    if args.len() > 1 {
        return Err(usage(MATERIAL_USAGE));
    }
    if !context.material.open {
        return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
    }
    let line = format!("material save \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::SaveMaterial { name }))
}

/// `material name "<name>"`: renames the material being edited.
fn name_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [text] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let name = material_name(text)?;
    if !context.material.open {
        return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
    }
    let line = format!("material name \"{name}\"");
    Ok(CommandOutcome::text(line).effect(Effect::MaterialName(name)))
}

/// `material standard "<text>"`: gives the material being edited its standard (a blank text
/// clears it).
fn standard_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [text] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    if !context.material.open {
        return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
    }
    let trimmed = text.trim();
    let standard = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    };
    let line = format!("material standard \"{trimmed}\"");
    Ok(CommandOutcome::text(line).effect(Effect::MaterialStandard(standard)))
}

/// `material set <field> <value>`: sets one characteristic of the material being edited, in the
/// engineering unit of the field (`young` in GPa, `yield` in MPa, …).
fn set_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [field_token, value_token] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    let field =
        MaterialField::from_token(field_token).ok_or_else(|| CommandError::InvalidValue {
            value: field_token.clone(),
            expected: MATERIAL_FIELD_EXPECTED,
        })?;
    let typed: f64 = value_token
        .parse()
        .map_err(|_| CommandError::InvalidValue {
            value: value_token.clone(),
            expected: "a number",
        })?;
    let value = field.to_si(typed);
    if !value.is_finite() {
        return Err(CommandError::InvalidValue {
            value: value_token.clone(),
            expected: "a number",
        });
    }
    if !context.material.open {
        return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
    }
    let line = format!("material set {} {}", field.token(), format_number(typed));
    Ok(CommandOutcome::text(line).effect(Effect::MaterialSet { field, value }))
}

/// `material unsaved save|discard|cancel`: the answers to the "Unsaved material" prompt.
fn material_unsaved(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [answer] = args else {
        return Err(usage(MATERIAL_USAGE));
    };
    match answer.as_str() {
        "cancel" => Ok(CommandOutcome::default().effect(Effect::MaterialUnsavedCancel)),
        "discard" => {
            if !context.material.open {
                return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
            }
            Ok(CommandOutcome::default().effect(Effect::MaterialUnsavedDiscard))
        }
        "save" => {
            if !context.material.open {
                return Err(CommandError::Unavailable(NO_MATERIAL_OPEN));
            }
            Ok(CommandOutcome::default().effect(Effect::MaterialUnsavedSave))
        }
        _ => Err(usage(MATERIAL_USAGE)),
    }
}

/// `model group material <id> <material|none>`: makes a group's members of a material, or of
/// none. One `UpdateGroup` - one undo entry - and a material several groups use is shared.
fn group_material(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, target] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_group(context, id)?.clone();
    let material = if target.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(existing_material(context, target)?.id)
    };
    let after = before.with_material(material);
    let line = material_binding_line(&after);
    if before == after {
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateGroup { before, after },
        label: line,
    }))
}

/// The line that binds a group to its material, as the console prints it.
fn material_binding_line(group: &Group) -> String {
    match group.material {
        Some(material) => format!("group {} material {}", group.id, material),
        None => format!("group {} material none", group.id),
    }
}

/// `section edit <id>`: opens a section of the model in the editor, outline and mesh together.
///
/// The section keeps its id and name; the editor shows its outline as the draft and its
/// tessellation as the draft's mesh, ready for further drawing or density edits.
fn edit_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let section = existing_section(context, id)?;
    let line = format!("section {} opened: {}", section.id, section.name);
    Ok(CommandOutcome::text(line).effect(Effect::EditSection(section.id)))
}

/// `section tool mesh [refine|node | on|off|toggle]`: the mesh tool and what it does.
///
/// A method word arms the tool with it and never toggles it off - the buttons of the
/// `Tessellation` frame queue those lines. `on` and `toggle` keep the method the tool holds,
/// `off` puts it down, and the bare form prints `section tool mesh <method>` (or
/// `section tool mesh off` while the tool is down). The method is set through its own effect, so
/// the editor drops the crosshair when it changes.
fn section_mesh_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let armed = context.section.tool == Some(SectionTool::Mesh);
    let current = context.section.mesh_method;
    let (method, next) = match args {
        // Naming the tool without an action only asks for its state.
        [] => (current, armed),
        [action] => match MeshMethod::from_name(action) {
            Some(method) => (method, true),
            None => match action.as_str() {
                "on" => (current, true),
                "off" => (current, false),
                "toggle" => (current, !armed),
                _ => return Err(usage(SECTION_USAGE)),
            },
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let state = next.then_some(SectionTool::Mesh);
    let line = super::section_mesh_tool_command(method, next);
    let mut outcome = CommandOutcome::text(line);
    if method != current {
        outcome = outcome.effect(Effect::SectionMeshMethod(method));
    }
    if state != context.section.tool {
        outcome = outcome.effect(Effect::SectionTool(state));
    }
    Ok(outcome)
}

/// `section mesh size <mm> | generate | show [on|off|toggle] | refine … | add … | remove …`: the
/// quality mesh of the custom-section draft.
///
/// The target edge length, the density edits and the mesh itself belong to the **draft**, like
/// its outline: they are transient until the draft is saved as a section. The mesh is derived
/// from the draft - it is built as soon as a contour closes and rebuilt by every edit of it - so
/// these forms set its density, show or hide it and print what came of an edit
/// (`mesh: 412 nodes, 780 triangles, min angle 24.6 deg`), or why the contour could not be
/// meshed. The `Tessellation` frame of the `Sections` pane queues the size and the show line.
fn section_mesh(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let Some(action) = args.first().map(String::as_str) else {
        return Err(usage(SECTION_USAGE));
    };
    let rest = &args[1..];
    match action {
        "size" => {
            let [size] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let size =
                parse_length(SECTION_UNIT, size).ok_or_else(|| CommandError::InvalidValue {
                    value: size.clone(),
                    expected: "a target edge length in millimetres",
                })?;
            if !size.is_finite() || size < MESH_MIN_SIZE {
                return Err(CommandError::InvalidValue {
                    value: format_length(SECTION_UNIT, size),
                    expected: "a target edge length of at least 0.1 mm",
                });
            }
            let line = format!("section mesh size {}", format_length(SECTION_UNIT, size));
            Ok(CommandOutcome::text(line).effect(Effect::SectionMeshSize(size)))
        }
        "generate" => {
            no_more_args(rest, SECTION_USAGE)?;
            Ok(CommandOutcome::text("section mesh generate").effect(Effect::SectionMeshGenerate))
        }
        "show" => {
            let shown = context.section.mesh_shown;
            let next = match rest {
                // Naming the frame without an action only asks for its state.
                [] => shown,
                [action] => match action.as_str() {
                    "on" => true,
                    "off" => false,
                    "toggle" => !shown,
                    _ => return Err(usage(SECTION_USAGE)),
                },
                _ => return Err(usage(SECTION_USAGE)),
            };
            let line = super::section_mesh_show_command(next);
            if next == shown {
                // Nothing changes: the line still reports the state it found.
                return Ok(CommandOutcome::text(line));
            }
            Ok(CommandOutcome::text(line).effect(Effect::SectionMeshShow(next)))
        }
        "refine" | "add" | "remove" => section_mesh_node(context, action, rest),
        "density" => section_mesh_density(context, rest),
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section mesh density [<factor> [<distance>] | on|off|toggle]`: the **local-density** gesture
/// of the custom-section draft.
///
/// The gesture raises the density of the mesh along the objects the user picks - the points,
/// lines (straight or arc edges) and circles of the draft - by the increase `factor`, which the
/// `Factor` field beside the crosshair asks for (twice as dense by default), and then for the
/// `distance` the density reaches, in **multiples of the global target edge length** (`Distance`
/// field, six by default): the target edge length on the object becomes `size / factor` and
/// grades back to the global length over that distance. With nothing picked the line parks in
/// its *select items* step (`SELECT_ITEMS_DENSITY`), the canvas keeps its pick mode and `Enter`
/// confirms the pick before the fields are asked; with a pick in hand the line arms the factor
/// field at once. `<factor>` applies to the pick on the spot - over the default distance - and
/// refuses a factor of one or less, a factor finer than the minimum target length allows, an
/// empty pick and a draft with no mesh; `<distance>` is a positive number (it rides on the same
/// line, one draft undo entry). `off` puts the gesture down (the line `Esc` queues) and `toggle`
/// is the line the frame's icon queues.
fn section_mesh_density(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let section = &context.section;
    let picked = !section.selection.is_empty();
    let parked = || -> Result<CommandOutcome, CommandError> {
        if section.is_empty() {
            return Err(CommandError::Unavailable(NO_SECTION_GEOMETRY));
        }
        if picked {
            Ok(CommandOutcome::text("section mesh density")
                .effect(Effect::SectionMeshDensityFactor))
        } else {
            Ok(CommandOutcome::text(SELECT_ITEMS_DENSITY).effect(Effect::SectionMeshDensitySelect))
        }
    };
    let off =
        || CommandOutcome::text("section mesh density off").effect(Effect::SectionMeshDensityOff);
    match args {
        [] => parked(),
        [word] if word == "on" => parked(),
        [word] if word == "off" || word == "cancel" => Ok(off()),
        [word] if word == "toggle" => {
            if section.density_armed {
                Ok(off())
            } else {
                parked()
            }
        }
        [factor] | [factor, _] => {
            let value = factor
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite() && *value > 1.0)
                .ok_or_else(|| CommandError::InvalidValue {
                    value: factor.clone(),
                    expected: "a density factor greater than 1",
                })?;
            // The distance the density reaches, in multiples of the global target edge length.
            let distance = match args {
                [_, reach] => reach
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .ok_or_else(|| CommandError::InvalidValue {
                        value: reach.clone(),
                        expected: "a density distance greater than 0",
                    })?,
                _ => DEFAULT_DENSITY_DISTANCE,
            };
            if !section.mesh {
                return Err(CommandError::Unavailable(NO_SECTION_MESH));
            }
            if section.mesh_size / value < MESH_MIN_SIZE {
                return Err(CommandError::InvalidValue {
                    value: factor.clone(),
                    expected: "a density factor that keeps the target edge length at 0.1 mm or more",
                });
            }
            if !picked {
                return Err(CommandError::Unavailable(NO_DENSITY_PICK));
            }
            let line = super::section_mesh_density_command(value, distance);
            Ok(
                CommandOutcome::text(line).effect(Effect::SectionMeshDensity {
                    factor: value,
                    distance,
                }),
            )
        }
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section mesh refine node <y> <z> [size <mm>] | add node … | remove node <y> <z>`: the local
/// density edits of the section draft.
///
/// The point is in **millimetres**, like every point of the editor. `refine` anchors a size site
/// at the nearest mesh node and keeps it; `add` places a new node (a forced vertex with its own
/// site) inside the material; `remove` drops the edit nearest the point. The `size` word names
/// the target edge length asked for; without it the edit halves the length the density field
/// already gives there.
fn section_mesh_node(
    context: &CommandContext<'_>,
    action: &str,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let Some(kind) = args.first().map(String::as_str) else {
        return Err(usage(SECTION_USAGE));
    };
    if kind != "node" {
        return Err(usage(SECTION_USAGE));
    }
    let rest = &args[1..];
    if action == "remove" {
        let [y, z] = rest else {
            return Err(usage(SECTION_USAGE));
        };
        if !context.section.mesh {
            return Err(CommandError::Unavailable(NO_SECTION_MESH));
        }
        let at = section_plane_point(y, z)?;
        let line = format!(
            "section mesh remove node ({}, {})",
            format_length(SECTION_UNIT, at.x),
            format_length(SECTION_UNIT, at.y)
        );
        return Ok(CommandOutcome::text(line).effect(Effect::SectionMeshRemoveNode { at }));
    }
    let (at, size) = match rest {
        [y, z] => (section_plane_point(y, z)?, None),
        [y, z, keyword, size] if keyword == "size" => {
            let at = section_plane_point(y, z)?;
            let size =
                parse_length(SECTION_UNIT, size).ok_or_else(|| CommandError::InvalidValue {
                    value: size.clone(),
                    expected: "a target edge length in millimetres",
                })?;
            if !size.is_finite() || size < MESH_MIN_SIZE {
                return Err(CommandError::InvalidValue {
                    value: format_length(SECTION_UNIT, size),
                    expected: "a target edge length of at least 0.1 mm",
                });
            }
            (at, Some(size))
        }
        _ => return Err(usage(SECTION_USAGE)),
    };
    if action == "refine" && !context.section.mesh {
        return Err(CommandError::Unavailable(NO_SECTION_MESH));
    }
    let mut line = format!(
        "section mesh {action} node ({}, {})",
        format_length(SECTION_UNIT, at.x),
        format_length(SECTION_UNIT, at.y)
    );
    if let Some(size) = size {
        line.push_str(&format!(" size {}", format_length(SECTION_UNIT, size)));
    }
    let effect = if action == "refine" {
        Effect::SectionMeshRefineNode { at, size }
    } else {
        Effect::SectionMeshAddNode { at, size }
    };
    Ok(CommandOutcome::text(line).effect(effect))
}

/// `section fillet <line1> <line2> <radius>` | `section chamfer <line1> <line2> <distance>`:
/// rounds a corner of the open custom-section draft off.
///
/// The line ids are **1-based** like every id of a `section` line, and the size is in
/// **millimetres**: the radius of the fillet - an arc tangent to both lines - or the distance of
/// the chamfer, measured from the corner along both lines. The two lines have to share a point of
/// the draft (the corner), both be straight, and the size has to fit between the corner and the
/// far ends of both; the geometry's own answer - no common point, a size too large, a collinear
/// pair - is printed by the dispatcher when the draft refuses the corner. The line prints the
/// canonical command (`section fillet 1 2 10 added`). The canvas queues the same line when its
/// fillet or chamfer gesture validates.
fn round_section_corner(
    context: &CommandContext<'_>,
    args: &[String],
    method: FilletMethod,
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let [first, second, size] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let first = draft_id(first, context.section.lines, "a line id the draft holds")?;
    let second = draft_id(second, context.section.lines, "a line id the draft holds")?;
    if first == second {
        return Err(CommandError::InvalidValue {
            value: format!("{} {}", first + 1, second + 1),
            expected: "two different lines of the draft",
        });
    }
    let size = parse_length(SECTION_UNIT, size).ok_or_else(|| CommandError::InvalidValue {
        value: size.clone(),
        expected: "a radius or distance in millimetres",
    })?;
    if !size.is_finite() || size <= 0.0 {
        return Err(CommandError::InvalidValue {
            value: format_length(SECTION_UNIT, size),
            expected: "a radius or distance greater than zero",
        });
    }
    let line = format!(
        "section {} {} {} {} added",
        method.name(),
        first + 1,
        second + 1,
        format_length(SECTION_UNIT, size)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionFillet {
        method,
        first,
        second,
        size,
    }))
}

/// `section rectangle <y1> <z1> <y2> <z2>`: adds one **rectangle** to the custom-section draft
/// from two opposite corners, in millimetres.
///
/// The rectangle is **four straight edges** joining its four corners - the low corner
/// `(min y, min z)` then round it - and each corner becomes a point of the draft (reused when one
/// is already there, like any line's ends). The two corners are normalised into the low/high pair
/// whatever order they were typed in, so the effect carries the same rectangle either way; two
/// corners on one `Y` or one `Z` make no rectangle and are refused. The outcome line is
/// `section rectangle (0, 0) -> (100, 50) added`, which is what `undo` echoes; the editor resolves
/// the draft's intersections afterwards, like every outline edit.
fn add_section_rectangle(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let [y1, z1, y2, z2] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let first = section_plane_point(y1, z1)?;
    let second = section_plane_point(y2, z2)?;
    let Some(corners) = rectangle_corners(first, second) else {
        return Err(CommandError::InvalidValue {
            value: format!("{y1} {z1} {y2} {z2}"),
            expected: "two opposite corners with a different y and a different z",
        });
    };
    let (first, second) = (corners[0], corners[2]);
    let line = format!(
        "section rectangle ({}, {}) -> ({}, {}) added",
        format_length(SECTION_UNIT, first.x),
        format_length(SECTION_UNIT, first.y),
        format_length(SECTION_UNIT, second.x),
        format_length(SECTION_UNIT, second.y)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionRectangle { first, second }))
}

/// `section circle center <y> <z> <radius> | diameter <y1> <z1> <y2> <z2> |
/// 3points <y1> <z1> <y2> <z2> <y3> <z3>`: adds one circle to the custom-section draft.
///
/// The three methods the circle tool walks the user through, as lines: the centre and radius in
/// millimetres, two points that are the ends of a diameter, or three points the circle runs
/// through. Whatever the method, the draft receives the **centre point** (placed or reused like
/// any other point, so it snaps under `snap node` and moves the circle with it) and the circle as
/// an arc loop of its own. A radius that is not positive, two identical diameter ends and three
/// points on one line are refused here, so the canvas and the console fail the same way.
fn add_section_circle(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let Some(method) = args.first().map(String::as_str) else {
        return Err(usage(SECTION_USAGE));
    };
    let rest = &args[1..];
    let (center, radius) = match method {
        "center" => {
            let [y, z, radius] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let center = section_plane_point(y, z)?;
            let radius =
                parse_length(SECTION_UNIT, radius).ok_or_else(|| CommandError::InvalidValue {
                    value: radius.clone(),
                    expected: "a radius in millimetres",
                })?;
            if !radius.is_finite() || radius <= 0.0 {
                return Err(CommandError::InvalidValue {
                    value: radius.to_string(),
                    expected: "a radius greater than zero",
                });
            }
            (center, radius)
        }
        "diameter" => {
            let [y1, z1, y2, z2] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let first = section_plane_point(y1, z1)?;
            let second = section_plane_point(y2, z2)?;
            let distance = first.distance(second);
            if distance.is_nan() || distance <= 1e-12 {
                return Err(CommandError::InvalidValue {
                    value: format!("{y1} {z1} {y2} {z2}"),
                    expected: "two different points",
                });
            }
            ((first + second) * 0.5, distance * 0.5)
        }
        "3points" => {
            let [y1, z1, y2, z2, y3, z3] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let first = section_plane_point(y1, z1)?;
            let second = section_plane_point(y2, z2)?;
            let third = section_plane_point(y3, z3)?;
            let Some((center, radius)) = circumcircle(first, second, third) else {
                return Err(CommandError::InvalidValue {
                    value: format!("{y1} {z1} {y2} {z2} {y3} {z3}"),
                    expected: "three points that are not on one line",
                });
            };
            (center, radius)
        }
        _ => return Err(usage(SECTION_USAGE)),
    };
    let line = format!(
        "section circle ({}, {}) R {} added",
        format_length(SECTION_UNIT, center.x),
        format_length(SECTION_UNIT, center.y),
        format_length(SECTION_UNIT, radius)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionCircle { center, radius }))
}

/// `section axes [on|off|toggle]`: shows or hides the section axes gizmo of the custom-section
/// editor.
///
/// The gizmo stands at the centroid of the closed contour, its two arrows along the principal
/// axes of the section - the properties the `Section Properties` frame lists. It is a read-out
/// of the draft, so any edit puts it away (`section line`, `section point`, `section move by`);
/// this line arms it again. Naming it without an action prints its state, like `section tool`.
/// The `Section Properties` frame's button queues the `toggle` form.
fn section_axes(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let shown = context.section.axes;
    let next = match args {
        // Naming the gizmo without an action only asks for its state.
        [] => shown,
        [action] => match action.as_str() {
            "on" => true,
            "off" => false,
            "toggle" => !shown,
            _ => return Err(usage(SECTION_USAGE)),
        },
        _ => return Err(usage(SECTION_USAGE)),
    };
    let line = super::section_axes_command(next);
    if next == shown {
        // Nothing changes: the line still reports the state it found.
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line).effect(Effect::SectionAxes(next)))
}

/// A section method that has no tool yet: the arguments are checked like any other command's,
/// then the line answers what it will open (`CommandError::Unavailable`, printed as a log line).
fn section_method(args: &[String], message: &'static str) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, SECTION_USAGE)?;
    Err(CommandError::Unavailable(message))
}

/// `section custom [<name>]`: asks for a custom section's name, or opens the editor on it.
///
/// The bare form opens the **name dialog** - the `Custom` item of the `Sections` sheet queues
/// it - and its `OK` queues the named form. The named form makes the name unique in the model
/// (`Bar` becomes `Bar 2` while it is taken, exactly like a group name) and opens the 2D editor
/// as a tab of the 3D view, titled with it. A draft already open is replaced; the dispatcher
/// prints the name it discarded.
fn custom_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if args.is_empty() {
        return Ok(CommandOutcome::text("opened the Custom section dialog")
            .effect(Effect::OpenCustomSectionDialog));
    }
    let [name] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let wanted = section_name(name)?;
    let name = context.model.unique_section_name(&wanted, None);
    let line = format!("custom section \"{name}\" opened");
    Ok(CommandOutcome::text(line).effect(Effect::SectionEditor(OpenSectionEditor { name })))
}

/// `section line <y1> <z1> <y2> <z2>`: appends one drawn line to the custom section.
///
/// The coordinates are **millimetres**. The line is the one the section view's line tool queues,
/// so a click and a typed edge are one action. The draft is transient (like a dialog draft):
/// the line is not on the undo history - saving the draft into the model is a later phase.
fn add_section_line(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let [y1, z1, y2, z2] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let start = section_plane_point(y1, z1)?;
    let end = section_plane_point(y2, z2)?;
    if start == end {
        return Err(CommandError::InvalidValue {
            value: format!("{y1} {z1} {y2} {z2}"),
            expected: "two different points",
        });
    }
    let line = format!(
        "section line ({}, {}) -> ({}, {}) added",
        format_length(SECTION_UNIT, start.x),
        format_length(SECTION_UNIT, start.y),
        format_length(SECTION_UNIT, end.x),
        format_length(SECTION_UNIT, end.y)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionLine { start, end }))
}

/// A point of the section plane in the **millimetres** the `section …` lines print: the commands
/// parse a coordinate into SI metres (`section_plane_point`) and the canonical formatters of
/// `command::mod` take millimetres, like the canvas the lines stand for.
fn section_mm(point: DVec2) -> DVec2 {
    point * 1e3
}

/// The bare form of a modifier (`section move|rotate|scale|symmetry|copy`): refused on an
/// **empty draft**, otherwise armed - printing the modifier's own prompt when something is picked
/// and the `select the items to …` prompt when nothing is, which parks the canvas in its *select
/// items* step until `Enter` confirms the pick.
fn section_arm(
    context: &CommandContext<'_>,
    modifier: SectionModifier,
    picked: &'static str,
    items: &'static str,
    has_pick: bool,
) -> Result<CommandOutcome, CommandError> {
    if context.section.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_GEOMETRY));
    }
    let text = if has_pick { picked } else { items };
    Ok(CommandOutcome::text(text).effect(Effect::SectionArm(modifier)))
}

/// One point of the section plane, from the two millimetre coordinates of a command line.
fn section_plane_point(y: &str, z: &str) -> Result<DVec2, CommandError> {
    let text = format!("{y} {z}");
    let expected = "a point in millimetres, as <y> <z>";
    let y = parse_length(SECTION_UNIT, y).ok_or(CommandError::InvalidValue {
        value: text.clone(),
        expected,
    })?;
    let z = parse_length(SECTION_UNIT, z).ok_or(CommandError::InvalidValue {
        value: text,
        expected,
    })?;
    Ok(DVec2::new(y, z))
}

/// `section point <y> <z>`: places one **point** of the custom-section draft.
///
/// The coordinates are **millimetres**, like every other form of the editor. A point is the first
/// class citizen of the draft - every line starts and ends at one - so the node tool places one
/// point per click and this line places the same point when it is typed. A point the draft already
/// holds is reused rather than duplicated, which is what makes the line idempotent, and a point no
/// line uses yet is ringed by the canvas as open.
fn add_section_point(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let [y, z] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let at = section_plane_point(y, z)?;
    let line = format!(
        "section point {} {}",
        format_length(SECTION_UNIT, at.x),
        format_length(SECTION_UNIT, at.y)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionPoint { at }))
}

/// What `section move by` answers while nothing of the draft is picked.
const NO_SECTION_SELECTED: &str =
    "nothing is selected in the section draft - click a point, a line or a circle first";

/// What a modifier armed on an **empty** draft answers: there is nothing to act on, so nothing is
/// asked for either.
const NO_SECTION_GEOMETRY: &str = "the section draft is empty - draw a point or a line first";

/// What a modifier armed while nothing is picked asks for first: the canvas keeps its pick mode,
/// the crosshair shows `Select items`, and `Enter` confirms the pick before the gesture goes on
/// (the erase gesture removes the pick then). One line per modifier, for the console.
const SELECT_ITEMS_MOVE: &str = "select the items to move";
const SELECT_ITEMS_ROTATE: &str = "select the items to rotate";
const SELECT_ITEMS_SCALE: &str = "select the items to scale";
const SELECT_ITEMS_SYMMETRY: &str = "select the items to mirror";
const SELECT_ITEMS_COPY: &str = "select the items to copy";
const SELECT_ITEMS_OFFSET: &str = "select the items to offset";
const SELECT_ITEMS_ERASE: &str = "select the items to erase";

/// The modifiers a `section select …` line may end with.
const SECTION_SELECT_MODES: [&str; 3] = ["add", "remove", "toggle"];

/// The three kinds of object a `section select …` line names its ids under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectGroup {
    /// A draft point (`point <id>`).
    Point,
    /// A draft line (`line <id>`).
    Line,
    /// A draft circle (`circle <id>`).
    Circle,
}

/// `section select [point <id>…] [line <id>…] [circle <id>…] [add|remove|toggle] | section select
/// clear`: prints or changes what is picked **in the custom-section draft**.
///
/// The 2D twin of [`select`], and the line every click, box and lasso of the editor queues: the
/// ids are **1-based** (`point 1 … point <points>`, `line 1 … line <lines>`, `circle 1 … circle
/// <circles>`), `add`/`remove`/`toggle` act on the current pick and a form with no mode replaces
/// it. `clear` empties it. The draft is transient, so nothing here is undoable and nothing is
/// written to the project.
fn section_select(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let section = &context.section;
    let Some(target) = args.first().map(String::as_str) else {
        return Ok(CommandOutcome::text(super::section_select_command(
            section.selection.points(),
            section.selection.lines(),
            section.selection.circles(),
        )));
    };
    if target == "clear" {
        no_more_args(&args[1..], SECTION_USAGE)?;
        let (points, lines, circles) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        return Ok(
            CommandOutcome::text(super::section_select_command(&points, &lines, &circles)).effect(
                Effect::SectionSelect {
                    points,
                    lines,
                    circles,
                },
            ),
        );
    }

    // The mode, if any, is the last word - exactly like `select`.
    let (rest, mode) = match args.split_last() {
        Some((last, rest)) if SECTION_SELECT_MODES.contains(&last.as_str()) => {
            (rest, Some(last.as_str()))
        }
        Some(_) => (args, None),
        None => return Err(usage(SECTION_USAGE)),
    };
    let mut named_points = BTreeSet::new();
    let mut named_lines = BTreeSet::new();
    let mut named_circles = BTreeSet::new();
    let mut group: Option<SelectGroup> = None;
    for token in rest {
        match token.as_str() {
            "point" => group = Some(SelectGroup::Point),
            "line" => group = Some(SelectGroup::Line),
            "circle" => group = Some(SelectGroup::Circle),
            _ => match group {
                Some(SelectGroup::Point) => {
                    named_points.insert(draft_id(
                        token,
                        section.points,
                        "a point id the draft holds",
                    )?);
                }
                Some(SelectGroup::Line) => {
                    named_lines.insert(draft_id(
                        token,
                        section.lines,
                        "a line id the draft holds",
                    )?);
                }
                Some(SelectGroup::Circle) => {
                    named_circles.insert(draft_id(
                        token,
                        section.circles,
                        "a circle id the draft holds",
                    )?);
                }
                // An id with no `point`/`line`/`circle` in front of it names nothing.
                None => return Err(usage(SECTION_USAGE)),
            },
        }
    }

    let mut points = section.selection.points().clone();
    let mut lines = section.selection.lines().clone();
    let mut circles = section.selection.circles().clone();
    let edit = |picked: &mut BTreeSet<usize>, named: BTreeSet<usize>| match mode {
        Some("add") => {
            picked.extend(named);
        }
        Some("remove") => {
            picked.retain(|id| !named.contains(id));
        }
        Some("toggle") => {
            for id in named {
                if !picked.remove(&id) {
                    picked.insert(id);
                }
            }
        }
        // `SECTION_SELECT_MODES` is the only set of words that gets here, and `None` replaces.
        _ => *picked = named,
    };
    edit(&mut points, named_points);
    edit(&mut lines, named_lines);
    edit(&mut circles, named_circles);
    Ok(
        CommandOutcome::text(super::section_select_command(&points, &lines, &circles)).effect(
            Effect::SectionSelect {
                points,
                lines,
                circles,
            },
        ),
    )
}

/// `section construction [on|off|toggle|cancel]`: marks the picked lines (straight or arc) and
/// circles of the draft as **construction** objects, or turns them back into contour objects.
///
/// The construction toggle icon that closes the `Geometry` row queues `section construction
/// toggle`. The action reads the pick - `section select line 2 circle 1` first, or pick on the
/// canvas - and ignores the picked points, which have no construction state. `toggle` flips the
/// pick as a group: when every picked line and circle is a construction object they all become
/// contour objects, otherwise they all become construction objects; `on` and `off` set the state
/// outright. The line prints the state that came of it (`section construction on` /
/// `section construction off`), like `section axes`. Nothing changes and nothing is recorded when
/// the pick already holds that state.
///
/// With **nothing it acts on picked** the action parks in its *select items* step, like a
/// modifier: an empty draft is refused (`NO_SECTION_GEOMETRY`), and a draft holding geometry asks
/// for the items (`select the lines or circles to toggle` and the like) while the canvas keeps
/// its pick mode with the `Select items` prompt - `Enter` confirms the pick and queues the
/// action's own line again, with the pick in place. `cancel` puts the step down; `Esc` queues it.
fn section_construction(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let action = match args {
        [] => ConstructionAction::Toggle,
        [word] if word == "cancel" => {
            return Ok(CommandOutcome::text(SECTION_CONSTRUCTION_CANCEL)
                .effect(Effect::SectionConstructionCancel));
        }
        [word] => ConstructionAction::from_name(word).ok_or_else(|| usage(SECTION_USAGE))?,
        _ => return Err(usage(SECTION_USAGE)),
    };
    let section = &context.section;
    let lines: BTreeSet<usize> = section
        .selection
        .lines()
        .iter()
        .copied()
        .filter(|id| *id < section.lines)
        .collect();
    let circles: BTreeSet<usize> = section
        .selection
        .circles()
        .iter()
        .copied()
        .filter(|id| *id < section.circles)
        .collect();
    if lines.is_empty() && circles.is_empty() {
        // Nothing of what the action acts on is picked: it parks in its *select items* step, or
        // says how to start a draft on an empty one.
        if section.is_empty() {
            return Err(CommandError::Unavailable(NO_SECTION_GEOMETRY));
        }
        return Ok(CommandOutcome::text(select_items_construction(action))
            .effect(Effect::SectionConstructionSelect(action)));
    }
    let all_construction = lines.iter().all(|id| {
        section
            .construction_lines
            .get(*id)
            .copied()
            .unwrap_or(false)
    }) && circles.iter().all(|id| {
        section
            .construction_circles
            .get(*id)
            .copied()
            .unwrap_or(false)
    });
    let construction = match action {
        ConstructionAction::On => true,
        ConstructionAction::Off => false,
        ConstructionAction::Toggle => !all_construction,
    };
    let line = super::section_construction_command(construction);
    if construction == all_construction {
        // Nothing changes: the line still reports the state it found.
        return Ok(CommandOutcome::text(line));
    }
    Ok(
        CommandOutcome::text(line).effect(Effect::SectionConstruction {
            lines,
            circles,
            construction,
        }),
    )
}

/// What `section construction` says while the draft holds geometry and nothing it acts on is
/// picked: the canvas keeps its pick mode, shows `Select items`, and `Enter` confirms the pick
/// before the action runs. One line per action, for the console.
fn select_items_construction(action: ConstructionAction) -> &'static str {
    match action {
        ConstructionAction::On => "select the lines or circles to make construction",
        ConstructionAction::Off => "select the lines or circles to make contour",
        ConstructionAction::Toggle => "select the lines or circles to toggle",
    }
}

/// A 1-based id of the draft, as the index the draft stores; `expected` is what an unreadable
/// value is refused with.
fn draft_id(text: &str, count: usize, expected: &'static str) -> Result<usize, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected,
    };
    let id: usize = text.parse().map_err(|_| invalid())?;
    match id {
        0 => Err(invalid()),
        _ if id > count => Err(invalid()),
        _ => Ok(id - 1),
    }
}

/// `section move by <dy> <dz>`: translates the picked points of the draft by one offset.
///
/// What travels is [`SectionSelection::moved`]: the picked points **and both ends of every picked
/// line**, so a line picked on its own moves exactly as if its two points had been picked - the 2D
/// twin of `model node move by`. An **arc edge** whose one end moved is refitted through its old
/// midpoint by the draft ([`crate::model::SectionDraft::move_points`]), so it stays an arc and the
/// moved end lands exactly where the command aims it. The offset is in **millimetres**, and the
/// move is limited to the section plane by construction: there is no `X` to move along.
fn move_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    // The bare form arms the graphical move: the crosshair asks for its origin point, then the
    // move block asks for the offset and ends as one `section move by` line - or it asks for the
    // items to move first when nothing is picked.
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Move,
            SELECT_MOVE_ORIGIN,
            SELECT_ITEMS_MOVE,
            !context.section.moved.is_empty(),
        );
    }
    let Some((keyword, rest)) = args.split_first() else {
        return Err(usage(SECTION_USAGE));
    };
    if keyword != "by" {
        return Err(usage(SECTION_USAGE));
    }
    let [y, z] = rest else {
        return Err(usage(SECTION_USAGE));
    };
    let by = section_plane_point(y, z)?;
    if by == DVec2::ZERO {
        return Err(CommandError::InvalidValue {
            value: args.join(" "),
            expected: "a non-zero offset to move the selection by",
        });
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let offset = format!(
        "({}, {})",
        format_length(SECTION_UNIT, by.x),
        format_length(SECTION_UNIT, by.y)
    );
    let text = match points.as_slice() {
        [_] => format!("1 point moved by {offset}"),
        _ => format!("{} points moved by {offset}", points.len()),
    };
    Ok(CommandOutcome::text(text).effect(Effect::SectionMove { points, by }))
}

/// What `section rotate` answers when it arms the rotate gesture instead of turning anything.
const SELECT_ROTATE_CENTER: &str = "select the rotation center";

/// `section rotate [<cy> <cz> <angle> | off]`: turns the picked geometry of the open draft about
/// the centre `(cy, cz)` by `angle` degrees, or arms the rotate gesture.
///
/// The centre is in **millimetres** and the angle in **degrees**, positive counter-clockwise -
/// the turn of every angle of the editor. What turns is [`SectionSelection::moved`]: the picked
/// points and both ends of every picked line, an arc edge rigidly with both its ends and refitted
/// through its old midpoint when one turned, a circle centred on a picked point about the centre
/// with its radius kept. Without arguments the line **arms the rotate gesture**: the canvas asks
/// for the centre point (the `Y`/`Z` block with every snap) and then reads the `Angle` field from
/// the crosshair's sweep about it, ending as the canonical `section rotate …` line. `off` puts the
/// gesture in hand down, the line `Esc` queues. A zero angle, a whole turn and an empty pick are
/// refused.
fn rotate_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section rotate off")
            .effect(Effect::SectionModifierOff(SectionModifier::Rotate)));
    }
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Rotate,
            SELECT_ROTATE_CENTER,
            SELECT_ITEMS_ROTATE,
            !context.section.moved.is_empty(),
        );
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let [y, z, angle] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let about = section_plane_point(y, z)?;
    let radians =
        parse_angle(AngleUnit::Degree, angle).ok_or_else(|| CommandError::InvalidValue {
            value: angle.clone(),
            expected: "an angle in degrees",
        })?;
    let turn = radians.rem_euclid(std::f64::consts::TAU);
    if turn <= 1e-12 || std::f64::consts::TAU - turn <= 1e-12 {
        return Err(CommandError::InvalidValue {
            value: angle.clone(),
            expected: "an angle other than zero and a whole turn",
        });
    }
    let line = super::section_rotate_command(section_mm(about), radians.to_degrees());
    Ok(CommandOutcome::text(line).effect(Effect::SectionRotate {
        points,
        about,
        angle: radians,
    }))
}

/// What `section scale` answers when it arms the scale gesture instead of scaling anything.
const SELECT_SCALE_BASE: &str = "select the scale base point";

/// `section scale [<by> <bz> <factor> | off]`: scales the picked geometry of the open draft
/// about the base point `(by, bz)` by `factor`, or arms the scale gesture.
///
/// The base point is in **millimetres** and the factor is dimensionless: a uniform scaling of the
/// picked points, both ends of every picked line with them - an arc edge and a circle centred on a
/// scaled point take the factor on the radius they carry, and an arc edge on another circle that
/// shared a scaled end is refitted through its old midpoint. Without arguments the line **arms the
/// scale gesture**: the canvas asks for the base point and then reads the `Factor` field off the
/// distance of the crosshair from it, ending as the canonical `section scale …` line. `off` puts
/// the gesture down, the line `Esc` queues. A factor of zero or less, a factor of one and an
/// empty pick are refused.
fn scale_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section scale off")
            .effect(Effect::SectionModifierOff(SectionModifier::Scale)));
    }
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Scale,
            SELECT_SCALE_BASE,
            SELECT_ITEMS_SCALE,
            !context.section.moved.is_empty(),
        );
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let [y, z, factor] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let about = section_plane_point(y, z)?;
    let value = factor
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| CommandError::InvalidValue {
            value: factor.clone(),
            expected: "a scale factor greater than zero",
        })?;
    if (value - 1.0).abs() <= 1e-12 {
        return Err(CommandError::InvalidValue {
            value: factor.clone(),
            expected: "a scale factor other than 1",
        });
    }
    let line = super::section_scale_command(section_mm(about), value);
    Ok(CommandOutcome::text(line).effect(Effect::SectionScale {
        points,
        about,
        factor: value,
    }))
}

/// What `section center cog` answers while the draft encloses no area.
const NO_SECTION_AREA: &str = "the section draft encloses no area - close a contour first";

/// `section center cog`: moves the whole draft so the centroid (CoG) of its closed contour lands on
/// the origin of the section plane.
///
/// A **rigid translation**: every point - both ends of every line, every arc's centre, every
/// circle's centre - travels by the same offset `-centroid`, nothing turns, and the tessellation's
/// local density edits travel with it. The centroid is the one the `Section Properties` frame
/// prints (`CoG y`/`CoG z`), so the numbers then read `0.00 mm`. It is the line the `Center on CoG`
/// icon of the tool sidedock's `Geometry` frame and the item of the canvas' right-click menu
/// queue. The view applies the move and the dispatcher prints the offset (`centred on its centroid
/// - moved by (100, -50)`), or that the section sits on the origin already.
fn center_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [target] = args else {
        return Err(usage(SECTION_USAGE));
    };
    if target != "cog" {
        return Err(usage(SECTION_USAGE));
    }
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if context.section.centroid.is_none() {
        return Err(CommandError::Unavailable(NO_SECTION_AREA));
    }
    Ok(CommandOutcome::text("section center cog").effect(Effect::SectionCenter))
}

/// `section zoom all`: fits the section editor's view to every object the open draft draws.
///
/// The canvas is centred on the bounding box of the draft's points, edges (the arc of a fillet or
/// a circle segment included) and circles - construction objects too, they are drawn as well -
/// and zoomed so the box fits the pane with a margin on every side; the plane keeps the roll it
/// has. It is a **view** action: nothing of the draft changes and nothing is recorded on the undo
/// history. It is the `Zoom All` item of the canvas' right-click menu. The line echoes
/// `section zoom all`; the dispatcher prints the zoom it fitted to (`fitted the section view -
/// zoom 12.34 pt/mm, centred on (50, 25)`) and refuses while the section view is not the tab in
/// front, its pane having no size to fit into.
fn section_zoom(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [target] = args else {
        return Err(usage(SECTION_USAGE));
    };
    if target != "all" {
        return Err(usage(SECTION_USAGE));
    }
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if context.section.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_GEOMETRY));
    }
    Ok(CommandOutcome::text("section zoom all").effect(Effect::SectionZoomAll))
}

/// What `section symmetry` answers when it arms the symmetry gesture instead of copying anything.
const SELECT_SYMMETRY_AXIS: &str = "select the two points of the symmetry axis";

/// `section symmetry [<y1> <z1> <y2> <z2> | off]`: adds a **mirrored copy** of the picked geometry
/// across the axis through the two points, or arms the symmetry gesture.
///
/// The two points are in **millimetres** and the line through them is the mirror: the picked
/// points and the picked lines - both ends of each - are copied with their reflection across it,
/// an arc edge keeping its radius with its turn reversed, and a circle centred on a copied point
/// keeping its radius. The originals stay where they are. Without arguments the line **arms the
/// symmetry gesture**: the canvas asks for the two points of the axis (the `Y`/`Z` block with
/// every snap) with a dashed ghost axis and the ghost of the mirrored copy, ending as the
/// canonical `section symmetry …` line. `off` puts the gesture down, the line `Esc` queues. Two
/// coinciding points name no axis and are refused, as is an empty pick.
fn symmetry_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section symmetry off")
            .effect(Effect::SectionModifierOff(SectionModifier::Symmetry)));
    }
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Symmetry,
            SELECT_SYMMETRY_AXIS,
            SELECT_ITEMS_SYMMETRY,
            !context.section.moved.is_empty(),
        );
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let [y1, z1, y2, z2] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let first = section_plane_point(y1, z1)?;
    let second = section_plane_point(y2, z2)?;
    if (second - first).length() <= 1e-9 {
        return Err(CommandError::InvalidValue {
            value: format!("{y1} {z1} {y2} {z2}"),
            expected: "two different points on the axis of symmetry",
        });
    }
    let lines: Vec<usize> = context.section.selection.lines().iter().copied().collect();
    let line = super::section_symmetry_command(section_mm(first), section_mm(second));
    Ok(CommandOutcome::text(line).effect(Effect::SectionSymmetry {
        points,
        lines,
        axis: [first, second],
    }))
}

/// What `section copy` answers when it arms the copy gesture instead of copying anything.
const SELECT_COPY_ORIGIN: &str = "select the copy origin";

/// `section copy [by <dy> <dz> | off]`: adds a **translated copy** of the picked geometry at the
/// offset, or arms the copy gesture.
///
/// The offset is in **millimetres** and mirrors `section move by`: the picked points and the
/// picked lines - both ends of each - are copied with the offset, an arc edge keeping its circle
/// translated, and a circle centred on a copied point keeping its radius. The originals stay where
/// they are. Without arguments the line **arms the copy gesture**: the crosshair asks for the
/// origin point (the `Y`/`Z` block with every snap), then the move block reads `Dist`/`θ`,
/// `ΔY`/`ΔZ` or the ortho axis off the pointer with a ghost of the copy, ending as the canonical
/// `section copy by …` line. `off` puts the gesture down, the line `Esc` queues. A zero offset and
/// an empty pick are refused.
fn copy_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section copy off")
            .effect(Effect::SectionModifierOff(SectionModifier::Copy)));
    }
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Copy,
            SELECT_COPY_ORIGIN,
            SELECT_ITEMS_COPY,
            !context.section.moved.is_empty(),
        );
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let Some((keyword, rest)) = args.split_first() else {
        return Err(usage(SECTION_USAGE));
    };
    if keyword != "by" {
        return Err(usage(SECTION_USAGE));
    }
    let [y, z] = rest else {
        return Err(usage(SECTION_USAGE));
    };
    let by = section_plane_point(y, z)?;
    if by == DVec2::ZERO {
        return Err(CommandError::InvalidValue {
            value: args.join(" "),
            expected: "a non-zero offset to copy the selection by",
        });
    }
    let lines: Vec<usize> = context.section.selection.lines().iter().copied().collect();
    let line = super::section_copy_command(section_mm(by));
    Ok(CommandOutcome::text(line).effect(Effect::SectionCopy { points, lines, by }))
}

/// What `section offset` answers when it arms the offset gesture instead of copying anything.
const SELECT_OFFSET_DISTANCE: &str = "select the offset distance";

/// `section offset [<distance> | off]`: adds an **offset copy** of the picked geometry at the
/// signed distance, or arms the offset gesture.
///
/// The distance is in **millimetres** and signed: **positive is the outer side**, negative the
/// inner one - the inside of the angle two picked lines form (the inside of a closed contour), or
/// the inside of a circle. Every picked line moves perpendicular to itself and the copy sits
/// exactly `distance` away: two picked lines that share a point are joined where their offset
/// lines cross, so an L offsets to a smaller (or larger) L of the same corner shape; an arc edge
/// offsets to the concentric arc of its own sweep, a fillet staying tangent to the lines it
/// rounds; a circle centred on a picked point is copied at `radius + distance`. A chain that
/// encloses no area (a single line, a straight run) has no inner side: its positive side is the
/// left of the line's start→end direction. The originals stay where they are; the copy is one
/// undo entry and resolves intersections like every outline edit. Without arguments the line
/// **arms the offset gesture**: `Select items` first while nothing is picked (`select the items
/// to offset`), then the `Dist` field follows the crosshair - the signed distance from the
/// nearest picked line, arc or circle - with a ghost of the copy, landing as the canonical
/// `section offset <distance>` line. `off` puts the gesture down. A zero distance and an empty
/// pick are refused; the geometry itself is checked as the copy is made (lines that branch at a
/// point, an edge the distance would collapse, a corner its offset curves no longer meet - the
/// console prints the refusal).
fn offset_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section offset off")
            .effect(Effect::SectionModifierOff(SectionModifier::Offset)));
    }
    if args.is_empty() {
        return section_arm(
            context,
            SectionModifier::Offset,
            SELECT_OFFSET_DISTANCE,
            SELECT_ITEMS_OFFSET,
            !context.section.moved.is_empty(),
        );
    }
    let points = context.section.moved.clone();
    if points.is_empty() {
        return Err(CommandError::Unavailable(NO_SECTION_SELECTED));
    }
    let [distance] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let value = parse_length(SECTION_UNIT, distance)
        .filter(|value| value.abs() > 1e-12)
        .ok_or_else(|| CommandError::InvalidValue {
            value: distance.clone(),
            expected: "a non-zero offset distance in millimetres",
        })?;
    let lines: Vec<usize> = context.section.selection.lines().iter().copied().collect();
    let line = super::section_offset_command(value * 1e3);
    Ok(CommandOutcome::text(line).effect(Effect::SectionOffset {
        points,
        lines,
        distance: value,
    }))
}

/// `section erase [point <id>…] [line <id>…] | off`: removes items of the open custom-section
/// draft, or arms the erase gesture.
///
/// With something picked the bare line removes the pick at once - the very line `delete` is.
/// With nothing picked it **arms the erase gesture**: the canvas keeps its pick mode, asks
/// `Select items`, and `Enter` confirms the pick, which removes it then (the canvas queues
/// `delete`). An **empty draft** has nothing to erase and is refused. The explicit form removes
/// the named items, the ids **1-based** like every other id of a `section` line. A removed point
/// takes the lines through it and the circles centred on it. `off` puts the gesture down, the
/// line `Esc` queues.
fn erase_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    if let [action] = args
        && action == "off"
    {
        return Ok(CommandOutcome::text("section erase off")
            .effect(Effect::SectionModifierOff(SectionModifier::Erase)));
    }
    if args.is_empty() {
        if context.section.is_empty() {
            return Err(CommandError::Unavailable(NO_SECTION_GEOMETRY));
        }
        if !context.section.selection.is_empty() {
            return delete_section_selection(context);
        }
        return Ok(CommandOutcome::text(SELECT_ITEMS_ERASE)
            .effect(Effect::SectionArm(SectionModifier::Erase)));
    }
    let mut points = BTreeSet::new();
    let mut lines = BTreeSet::new();
    let mut circles = BTreeSet::new();
    let mut group: Option<SelectGroup> = None;
    for token in args {
        match token.as_str() {
            "point" => group = Some(SelectGroup::Point),
            "line" => group = Some(SelectGroup::Line),
            "circle" => group = Some(SelectGroup::Circle),
            _ => match group {
                Some(SelectGroup::Point) => {
                    points.insert(draft_id(
                        token,
                        context.section.points,
                        "a point id the draft holds",
                    )?);
                }
                Some(SelectGroup::Line) => {
                    lines.insert(draft_id(
                        token,
                        context.section.lines,
                        "a line id the draft holds",
                    )?);
                }
                Some(SelectGroup::Circle) => {
                    circles.insert(draft_id(
                        token,
                        context.section.circles,
                        "a circle id the draft holds",
                    )?);
                }
                // An id with no `point`/`line`/`circle` in front of it names nothing.
                None => return Err(usage(SECTION_USAGE)),
            },
        }
    }
    if points.is_empty() && lines.is_empty() && circles.is_empty() {
        return Err(usage(SECTION_USAGE));
    }
    let text = section_removal_text(points.len(), lines.len(), circles.len());
    Ok(CommandOutcome::text(text).effect(Effect::SectionRemove {
        points,
        lines,
        circles,
    }))
}

/// `section radius circle|line <id> [<radius>] | off`: sets the radius of one circle or arc edge
/// of the draft, or arms the radius edit of it.
///
/// The ids are **1-based** like every id of a `section` line: `circle <id>` is the n-th circle in
/// creation order, `line <id>` a line of the draft that is an arc edge - a fillet or a **circle
/// segment** cut out of a circle; a straight line has no radius and is refused. Without a radius
/// the line **arms the radius edit**: the canvas shows a `Radius` field beside the crosshair,
/// live as the distance from the curve's centre (a fillet's corner) to the crosshair, for the
/// user to type over or click - it is the line the `Radius` item of the canvas' right-click menu
/// queues for the circle or arc it was opened on. With a radius the command sets it at once: a
/// circle keeps its centre, a fillet arc is re-cut at its corner (both ends move along the two
/// lines to the new tangent points), and any other arc edge is scaled about its centre - both
/// ends move along their rays from it, so the arc keeps its start and end angles. `off` puts the
/// edit down, the line `Esc` queues. A radius of zero or less is refused, and the outcome line is
/// the canonical `section radius …` form, so `undo` echoes it.
fn section_radius(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    let Some(kind) = args.first().map(String::as_str) else {
        return Err(usage(SECTION_USAGE));
    };
    if kind == "off" {
        no_more_args(&args[1..], SECTION_USAGE)?;
        return Ok(CommandOutcome::text(SECTION_RADIUS_OFF).effect(Effect::SectionRadiusOff));
    }
    let [id, radius @ ..] = &args[1..] else {
        return Err(usage(SECTION_USAGE));
    };
    let (target, number) = match kind {
        "circle" => {
            let index = section_radius_id(id, context.section.circles)?;
            (RadiusTarget::Circle(index), index + 1)
        }
        "line" => {
            let index = section_radius_id(id, context.section.lines)?;
            if !context.section.arcs.contains(&index) {
                return Err(CommandError::InvalidValue {
                    value: id.clone(),
                    expected: "the number of an arc edge in the draft - a straight line has no radius",
                });
            }
            (RadiusTarget::Line(index), index + 1)
        }
        _ => return Err(usage(SECTION_USAGE)),
    };
    match radius {
        [] => {
            let line = format!("section radius {kind} {number}");
            Ok(CommandOutcome::text(line).effect(Effect::SectionRadiusEdit(target)))
        }
        [radius] => {
            let value =
                parse_length(SECTION_UNIT, radius).ok_or_else(|| CommandError::InvalidValue {
                    value: radius.clone(),
                    expected: "a radius in millimetres",
                })?;
            if !value.is_finite() || value <= 0.0 {
                return Err(CommandError::InvalidValue {
                    value: radius.clone(),
                    expected: "a radius greater than zero",
                });
            }
            let line = format!(
                "section radius {kind} {number} {}",
                format_length(SECTION_UNIT, value)
            );
            Ok(CommandOutcome::text(line).effect(Effect::SectionRadius {
                target,
                radius: value,
            }))
        }
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section arc …`: appends an **arc edge** to the draft, or moves one handle of an arc edge
/// already drawn.
///
/// Three forms add an arc edge, all in **millimetres** (the angle in **degrees**): `3points`
/// takes the arc from the first point to the third through the second; `start center end` takes
/// the circle of radius `|start - centre|` swept counter-clockwise from the start to the end
/// pick's ray (the end is projected onto the circle); `start center angle` sweeps the same
/// circle by the signed angle (positive counter-clockwise, negative clockwise). The two ends
/// become points of the draft; the middle point and the centre do not. The outcome line is
/// `section arc (start) -> (end) R <radius> added`, so `undo` echoes it.
///
/// `section arc line <id> middle|center <y> <z>` moves one **handle** of an arc edge of the
/// draft to a point: the handles are derived, not points of the draft - the **middle** handle is
/// the point half way along the arc, and moving it makes the edge the arc through its two ends
/// and `(y, z)` (three points on one line straighten it into its chord); the **centre** handle is
/// the centre of the circle the arc runs on, and moving it translates the whole circle - every
/// arc edge on it and every point on its circumference. `<id>` is the **1-based** id of the arc
/// edge (a straight line is refused) and the outcome line is the canonical form, the line the
/// canvas' handle drag queues.
fn section_arc(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    if !context.section.open {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    }
    match args.first().map(String::as_str) {
        Some("3points") => add_section_arc_through(&args[1..]),
        Some("start") => add_section_arc_by_center(&args[1..]),
        _ => section_arc_handle(context, args),
    }
}

/// `section arc 3points <y1> <z1> <y2> <z2> <y3> <z3>`: appends the arc edge from the first
/// point to the third **through** the second, in millimetres.
///
/// The middle point is a point *on* the arc, never a point of the draft: the edge has only its
/// two ends. Three points on one line (or two coinciding) make no arc and are refused.
fn add_section_arc_through(args: &[String]) -> Result<CommandOutcome, CommandError> {
    let [y1, z1, y2, z2, y3, z3] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let start = section_plane_point(y1, z1)?;
    let middle = section_plane_point(y2, z2)?;
    let end = section_plane_point(y3, z3)?;
    let Some(arc) = arc_through(start, middle, end) else {
        return Err(CommandError::InvalidValue {
            value: format!("{y1} {z1} {y2} {z2} {y3} {z3}"),
            expected: "three points that are not on one line",
        });
    };
    Ok(arc_added(start, end, arc))
}

/// `section arc start center end … | section arc start center angle …`: appends an arc edge by
/// its **start**, the **centre** of its circle and either an **end** pick or a swept **angle**.
///
/// The radius is `|start - centre|` in both forms. The end pick is projected onto the circle
/// along its ray from the centre and the arc sweeps counter-clockwise from the start to it; the
/// angle is in **degrees**, positive counter-clockwise and negative clockwise, from the start
/// point to the end point it computes.
fn add_section_arc_by_center(args: &[String]) -> Result<CommandOutcome, CommandError> {
    let [center_word, kind, rest @ ..] = args else {
        return Err(usage(SECTION_USAGE));
    };
    if center_word != "center" {
        return Err(usage(SECTION_USAGE));
    }
    match kind.as_str() {
        "end" => {
            let [y1, z1, y2, z2, y3, z3] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let start = section_plane_point(y1, z1)?;
            let center = section_plane_point(y2, z2)?;
            let pick = section_plane_point(y3, z3)?;
            let Some((end, arc)) = arc_by_center_end(start, center, pick) else {
                return Err(CommandError::InvalidValue {
                    value: format!("{y1} {z1} {y2} {z2} {y3} {z3}"),
                    expected: "a start and an end away from the centre, with the end off the \
                               start's ray",
                });
            };
            Ok(arc_added(start, end, arc))
        }
        "angle" => {
            let [y1, z1, y2, z2, angle] = rest else {
                return Err(usage(SECTION_USAGE));
            };
            let start = section_plane_point(y1, z1)?;
            let center = section_plane_point(y2, z2)?;
            let radians = parse_angle(AngleUnit::Degree, angle).ok_or_else(|| {
                CommandError::InvalidValue {
                    value: angle.clone(),
                    expected: "an angle in degrees",
                }
            })?;
            let Some((end, arc)) = arc_by_center_angle(start, center, radians) else {
                return Err(CommandError::InvalidValue {
                    value: format!("{y1} {z1} {y2} {z2} {angle}"),
                    expected: "a start away from the centre and a sweep greater than zero and \
                               less than a full turn",
                });
            };
            Ok(arc_added(start, end, arc))
        }
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// The outcome of one added arc edge: the readable line the console prints and the effect that
/// appends the edge to the draft.
fn arc_added(start: DVec2, end: DVec2, arc: DraftArc) -> CommandOutcome {
    let line = format!(
        "section arc ({}, {}) -> ({}, {}) R {} added",
        format_length(SECTION_UNIT, start.x),
        format_length(SECTION_UNIT, start.y),
        format_length(SECTION_UNIT, end.x),
        format_length(SECTION_UNIT, end.y),
        format_length(SECTION_UNIT, arc.radius)
    );
    CommandOutcome::text(line).effect(Effect::SectionArcAdd { start, end, arc })
}

/// `section arc line <id> middle|center <y> <z>`: moves one **handle** of an arc edge of the
/// draft to a point - the form the canvas' handle drag queues.
fn section_arc_handle(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [keyword, id, handle, y, z] = args else {
        return Err(usage(SECTION_USAGE));
    };
    if keyword != "line" {
        return Err(usage(SECTION_USAGE));
    }
    let index = section_radius_id(id, context.section.lines)?;
    if !context.section.arcs.contains(&index) {
        return Err(CommandError::InvalidValue {
            value: id.clone(),
            expected: "the number of an arc edge in the draft - a straight line has no middle or \
                       centre",
        });
    }
    let handle = match handle.as_str() {
        "middle" => ArcHandle::Middle,
        "center" => ArcHandle::Center,
        _ => return Err(usage(SECTION_USAGE)),
    };
    let at = section_plane_point(y, z)?;
    let line = format!(
        "section arc line {} {} {} {}",
        index + 1,
        handle.name(),
        format_length(SECTION_UNIT, at.x),
        format_length(SECTION_UNIT, at.y)
    );
    Ok(CommandOutcome::text(line).effect(Effect::SectionArcHandle {
        line: index,
        handle,
        at,
    }))
}

/// A 1-based id of a `section radius` line as the 0-based index it names, refused when the draft
/// holds fewer objects than that.
fn section_radius_id(text: &str, count: usize) -> Result<usize, CommandError> {
    text.parse::<usize>()
        .ok()
        .filter(|id| (1..=count).contains(id))
        .map(|id| id - 1)
        .ok_or_else(|| CommandError::InvalidValue {
            value: text.to_owned(),
            expected: "the number of an object the draft holds, from 1",
        })
}

/// `section close`: adds the edge that closes the drawn contour.
///
/// The editor computes the edge - from the last point drawn back to the open start of its chain,
/// the walk going back while a point meets two edges - and this line queues it. A contour that is
/// closed already, or one with nothing to close, answers so and adds nothing. The edge is part of
/// the transient draft, like every other one, so it is not an undo entry.
fn close_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, SECTION_USAGE)?;
    let Some(close) = context.section_close else {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    };
    match close {
        ContourClose::Line { start, end } => {
            let text = format!(
                "section line ({}, {}) -> ({}, {}) added",
                format_length(SECTION_UNIT, start.x),
                format_length(SECTION_UNIT, start.y),
                format_length(SECTION_UNIT, end.x),
                format_length(SECTION_UNIT, end.y)
            );
            Ok(CommandOutcome::text(text).effect(Effect::SectionClose { start, end }))
        }
        ContourClose::AlreadyClosed => Ok(CommandOutcome::text("the contour is already closed")),
        ContourClose::Nothing => Ok(CommandOutcome::text("nothing to close")),
    }
}

/// `section add parametric <shape> <name> [<dimension>=<value>…] [group <id>]`: builds a
/// profile and, when the line names a group, makes that group's members of it.
///
/// The dimensions are the ones the family takes ([`Shape::dimensions`]), typed in
/// **millimetres** whatever the project length unit is (a profile is described in mm), and
/// printed back in mm so the line reproduces the profile. The profile is measured as it is
/// built, so the line prints the
/// area, the two second moments, the torsion constant and the shear factors the solver will
/// read. The name is made unique in the model, exactly like a group name.
fn add_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let Some(kind) = args.first().map(String::as_str) else {
        return Err(usage(SECTION_USAGE));
    };
    if kind != "parametric" {
        return Err(CommandError::InvalidValue {
            value: kind.to_owned(),
            expected: SECTION_KINDS,
        });
    }
    let Some(shape_token) = args.get(1) else {
        return Err(usage(SECTION_USAGE));
    };
    let shape = Shape::from_token(shape_token).ok_or_else(|| CommandError::InvalidValue {
        value: shape_token.clone(),
        expected: "a profile: `round`, `pipe` or `rect`",
    })?;
    let Some(name) = args.get(2) else {
        return Err(usage(SECTION_USAGE));
    };

    let mut pairs = Vec::new();
    let mut group = None;
    let mut index = 3;
    while index < args.len() {
        let token = &args[index];
        if token.eq_ignore_ascii_case("group") {
            let Some(id) = args.get(index + 1) else {
                return Err(usage(SECTION_USAGE));
            };
            group = Some(existing_group(context, id)?.clone());
            index += 2;
            continue;
        }
        let Some((key, value)) = token.split_once('=') else {
            return Err(usage(SECTION_USAGE));
        };
        let dimension = shape
            .dimension(key)
            .ok_or_else(|| CommandError::InvalidValue {
                value: key.to_owned(),
                expected: "a dimension of the profile (type \"section\" to read the list)",
            })?;
        let metres =
            parse_length(SECTION_UNIT, value).ok_or_else(|| CommandError::InvalidValue {
                value: token.clone(),
                expected: "a length in millimetres, written as <dimension>=<value>",
            })?;
        pairs.push((dimension.name, metres));
        index += 1;
    }

    let dimensions = Dimensions::of(shape, pairs)
        .map_err(|error| CommandError::Parse(format!("section: {error}")))?;
    let wanted = section_name(name)?;
    let name = context.model.unique_section_name(&wanted, None);
    let profile = Section::new(context.model.next_section_id(), name, shape, dimensions)
        .map_err(|error| CommandError::Parse(format!("section: {error}")))?;
    let line = format!(
        "section {} added: {} ({})",
        profile.id,
        profile.name,
        profile.properties.text()
    );
    let edit = match group {
        Some(before) => {
            let id = profile.id;
            ModelEdit::Batch(vec![
                ModelEdit::AddSection(profile),
                ModelEdit::UpdateGroup {
                    before: before.clone(),
                    after: before.with_section(Some(id)),
                },
            ])
        }
        None => ModelEdit::AddSection(profile),
    };
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model { edit, label: line }))
}

/// `section rename <id> <name>`: gives a section another name.
///
/// The same uniqueness rule as a group: a name another section holds gets a number appended,
/// so a rename can never collide, and renaming to the name it already has changes nothing.
fn rename_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, name] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let before = existing_section(context, id)?.clone();
    let wanted = section_name(name)?;
    let name = context.model.unique_section_name(&wanted, Some(before.id));
    if before.name == name {
        return Ok(CommandOutcome::text(format!(
            "section {} is already named {}",
            before.id, before.name
        )));
    }
    let after = before.with_name(name);
    let line = format!("section {} renamed to {}", after.id, after.name);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateSection { before, after },
        label: line,
    }))
}

/// `section name [<name>]`: the name of the open custom-section draft - what the editor tab
/// shows and what `section save` stores the section under.
///
/// Without a word it prints the name the draft carries, as the canonical line the console could
/// take (`section name "Bar"`). With one it renames the draft: the name is made unique in the
/// model exactly like every other section name (`Bar` becomes `Bar 2` while the project holds a
/// `Bar`, `Bar 3` while that is taken too, and so on), so the draft can never be saved under a
/// name the project already has; the tab shows the name it took. It is the line the `Rename` item
/// of the editor tab's menu queues. Renaming is no draft edit - it changes no geometry - so it is
/// not an undo entry. Without a draft open the line answers how to start one.
fn name_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let Some(current) = context.section.name.clone() else {
        return Err(CommandError::Unavailable(NO_SECTION_OPEN));
    };
    match args {
        [] => Ok(CommandOutcome::text(format!("section name \"{current}\""))),
        [name] => {
            let wanted = section_name(name)?;
            let name = context.model.unique_section_name(&wanted, None);
            let line = format!("section name \"{name}\"");
            Ok(CommandOutcome::text(line).effect(Effect::SectionDraftName(name)))
        }
        _ => Err(usage(SECTION_USAGE)),
    }
}

/// `section delete <id>`: deletes a section no group is made of.
///
/// A group is made of the section it names, so the model refuses to remove one still in use -
/// pick another section for that group first (`model group section <group> <section|none>`).
fn delete_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(SECTION_USAGE));
    };
    let section = existing_section(context, id)?.clone();
    if context.model.groups_using(section.id) > 0 {
        return Err(CommandError::InvalidValue {
            value: id.clone(),
            expected: "the id of a section no group uses (pick another section for that group first)",
        });
    }
    let line = format!("section {} deleted", section.id);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::RemoveSection(section),
        label: line,
    }))
}

/// Prints every section of the model, in id order, with its computed properties.
fn describe_sections(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for section in context.model.sections() {
        outcome = outcome.line(section_line(section));
    }
    if context.model.sections().next().is_none() {
        outcome = outcome.line("no sections in the model");
    }
    outcome
}

/// One section as the console prints it: id, name, the profile that built it and the values
/// measured from its outline.
fn section_line(section: &Section) -> String {
    let mut line = format!(
        "section {} {} ({}) {}",
        section.id,
        section.name,
        section.profile_text(),
        section.properties.text()
    );
    if let Some(mesh) = &section.tessellation {
        line.push_str(&format!(", {}", mesh.summary().text()));
    }
    line
}

/// The section a command names, or the `invalid value` error that lists the ids.
fn existing_section<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a Section, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "the id of an existing section",
    };
    let id = SectionId::parse(text).ok_or_else(invalid)?;
    context.model.section(id).ok_or_else(invalid)
}

/// A section name as typed, trimmed - or the `invalid value` error when it is unusable.
///
/// Like a group name it may hold spaces (`section add parametric round "Bar 2" d=20`), which
/// is why the sheets quote it on the line they queue; the double quote itself therefore
/// cannot be part of a name.
fn section_name(text: &str) -> Result<String, CommandError> {
    let name = text.trim();
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a section name (no double quote)",
    };
    if name.is_empty() || name.contains('"') {
        return Err(invalid());
    }
    Ok(name.to_owned())
}

/// `model group section <id> <section|none>`: makes a group's members of a section, or of none.
///
/// The section is part of the group record, so this is one `UpdateGroup` - one undo entry -
/// and every member of the group takes its profile at once. A section another group already
/// uses can be shared: profiles are records of their own, not copies.
fn group_section(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, target] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_group(context, id)?.clone();
    let section = if target.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(existing_section(context, target)?.id)
    };
    let after = before.with_section(section);
    let line = section_binding_line(&after);
    if before == after {
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateGroup { before, after },
        label: line,
    }))
}

/// The line that binds a group to its section, as the console prints it.
fn section_binding_line(group: &Group) -> String {
    match group.section {
        Some(section) => format!("group {} section {}", group.id, section),
        None => format!("group {} section none", group.id),
    }
}
///
/// The same cleaner every change runs (`super::clean`): it merges coincident nodes, deletes a member
/// that duplicates another one, inserts a node that lies on a member into it, and gives two members
/// that cross the node where they meet. Every change already leaves the model canonical, so this is
/// the way to run it by hand - after loading a project, say, or to read what a model still holds.
fn clean_geometry(context: &CommandContext<'_>) -> Result<CommandOutcome, CommandError> {
    let cleanup = clean::clean(context.model, context.units.length);
    let mut outcome = CommandOutcome::default();
    for line in cleanup.lines {
        outcome = outcome.line(line);
    }
    if cleanup.edits.is_empty() {
        return Ok(outcome.line(GEOMETRY_CLEAN));
    }
    let label = GEOMETRY_CLEANED.to_owned();
    Ok(outcome.line(label.clone()).effect(Effect::Model {
        edit: ModelEdit::Batch(cleanup.edits),
        label,
    }))
}

/// `model node add <x> <y> <z>`: creates a node, and cuts the member it lands inside.
fn add_node(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let [x, y, z] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let position = parse_position(context.units.length, [x, y, z])?;

    // A node landing where a node already stands is **merged** into it instead of stacking a
    // second marker on the same point: the model holds one node per position, so the existing one
    // simply is the node the user asked for. Nothing changes, and the line says which node it is.
    if let Some(existing) = context.model.node_at(position) {
        return Ok(CommandOutcome::text(format!(
            "node {} is already at {}",
            existing.id,
            format_position(context.units.length, existing.position)
        )));
    }

    // The model hands out the id, and the change carries it, so a replayed addition
    // lands on the same node number.
    let node = Node::new(context.model.next_id(), position);
    let line = format!(
        "node {} added at {}",
        node.id,
        format_position(context.units.length, node.position)
    );
    // A node that lands inside a member - the middle snapping aims exactly at a midpoint - is
    // inserted **into** it: the member is removed and its two halves take its place. All of it
    // is one batch, so it is one undo entry.
    let mut next_beam = context.model.next_beam_id().get();
    let (splits, split_lines) = split_edits(context.model, &node, &mut next_beam);
    let mut outcome = CommandOutcome::text(line.clone());
    for split in split_lines {
        outcome = outcome.line(split);
    }
    let edit = if splits.is_empty() {
        ModelEdit::Add(node)
    } else {
        let mut edits = vec![ModelEdit::Add(node)];
        edits.extend(splits);
        ModelEdit::Batch(edits)
    };
    Ok(outcome.effect(Effect::Model { edit, label: line }))
}

/// The edits that insert the freshly created `node` into every member it lands **inside**, with
/// the line that announces each cut.
///
/// A node created on a member - `snap middle` aims exactly at its midpoint, `snap beam` at the
/// point the crosshair slides along - is inserted *into* the member instead of standing beside it:
/// the member is removed and two members, its start to the new node and the new node to its end,
/// take its place in the same orientation. The member stays one continuous line, and the two
/// halves are what a solver can hang a support or a load on. The new ids come out of `next_beam`,
/// which the caller moves on; the edits follow the node's own addition in the same batch, because
/// a member may not name a node the model does not hold yet.
fn split_edits(model: &Model, node: &Node, next_beam: &mut u64) -> (Vec<ModelEdit>, Vec<String>) {
    let mut edits = Vec::new();
    let mut lines = Vec::new();
    for beam in model.beams() {
        let Some((start, end)) = model.beam_ends(beam) else {
            continue;
        };
        if !Beam::is_on_segment(start, end, node.position) {
            continue;
        }
        let (split, line) = split_member(beam, node, next_beam);
        edits.extend(split);
        lines.push(line);
    }
    (edits, lines)
}

/// The edits that cut `beam` at `node`, with the line that announces the cut.
///
/// One implementation for both ways a member is cut: a node landing inside it (`model node add`,
/// a free end of `model beam add`, the middle snapping) and a distance typed along it
/// (`model beam split`). The middle snapping is the special case of the same cut: it is the
/// distance that puts the node halfway along the member.
pub(super) fn split_member(
    beam: &Beam,
    node: &Node,
    next_beam: &mut u64,
) -> (Vec<ModelEdit>, String) {
    let first = Beam::new(
        BeamId::new(*next_beam),
        beam.start,
        node.id,
        beam.orientation,
        beam.group,
    );
    *next_beam += 1;
    // Both halves belong to the group of the member they were cut out of: a cut never
    // recolours a member.
    let second = Beam::new(
        BeamId::new(*next_beam),
        node.id,
        beam.end,
        beam.orientation,
        beam.group,
    );
    *next_beam += 1;
    let line = format!(
        "beam {} split into beams {} and {}",
        beam.id, first.id, second.id
    );
    (
        vec![
            ModelEdit::RemoveBeam(beam.clone()),
            ModelEdit::AddBeam(first),
            ModelEdit::AddBeam(second),
        ],
        line,
    )
}

/// What the bare `model node move` and `section move` answer: the origin pick the graphical move
/// starts with.
const SELECT_MOVE_ORIGIN: &str = "select the move origin";

/// `model node move [<id> <x> <y> <z> | by <dx> <dy> <dz>]`: moves an existing node, translates
/// the whole selection by a vector, or arms the graphical move of the selection (its origin pick).
///
/// The bare form is the line a context menu queues: the crosshair asks for the move's origin
/// point, then the move block asks for the displacement, and validating it sends one
/// `model node move by` line - so a menu item, a typed line and the graphical move of the 3D view
/// all end up on the same undo history entry.
///
/// **A node that lands on another node is merged with it**: both stand on one point, so the one
/// with the higher id goes, its beams are re-hung on the node that keeps the point (a beam that
/// would join that node to itself goes away), and a node that lands **inside** a member is
/// inserted into it. All of it travels in the same batch, so one `undo` takes the whole move
/// back - merges and cuts included.
fn move_node(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    // `by` is the vector form: the selection moves, no node is named.
    if args.first().is_some_and(|arg| arg == "by") {
        return move_selection(context, &args[1..]);
    }
    let [id, x, y, z] = args else {
        // Naming no node arms the graphical move of the selection - and with nothing selected
        // there is nothing it could move.
        if args.is_empty() {
            if context.selection.is_empty() {
                return Err(CommandError::Unavailable(NO_SELECTION_TO_MOVE));
            }
            return Ok(CommandOutcome::text(SELECT_MOVE_ORIGIN).effect(Effect::ArmMoveOrigin));
        }
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_node(context, id)?.clone();
    let position = parse_position(context.units.length, [x, y, z])?;
    let mut next_beam = context.model.next_beam_id().get();
    let translation = translate_edits(
        context.model,
        &[before.id],
        position - before.position,
        &mut next_beam,
    );
    // The node was already there: nothing to change, and saying so is the whole answer.
    if translation.edits.is_empty() {
        return Ok(CommandOutcome::text(format!(
            "node {} is already at {}",
            before.id,
            format_position(context.units.length, before.position)
        )));
    }
    let merged = translation.merged_into(before.id);
    let label = match merged {
        Some(kept) => format!("node {} merged into node {kept}", before.id),
        None => format!(
            "node {} moved to {}",
            before.id,
            format_position(context.units.length, position)
        ),
    };
    // A merged node is announced by the merge line itself, which the planner already printed.
    let mut outcome = CommandOutcome::default();
    if merged.is_none() {
        outcome = outcome.line(label.clone());
    }
    for line in translation.lines {
        outcome = outcome.line(line);
    }
    Ok(outcome.effect(Effect::Model {
        edit: as_change(translation.edits),
        label,
    }))
}

/// `model node move by <dx> <dy> <dz>`: translates everything the selection moves by one vector.
///
/// The one command every mode of the graphical move ends with: the 3D view only decides *what*
/// vector the pointer means, and the whole gesture becomes this line - one batch, so one log line
/// group and one undo entry for the whole selection.
///
/// What travels is `Selection::moved_nodes`: the selected nodes **and both ends of every selected
/// beam**, so a member picked on its own moves exactly as if its two nodes had been picked, and a
/// member grabbed by its middle moves as a whole.
fn move_selection(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [x, y, z] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let delta = parse_position(context.units.length, [x, y, z])?;
    if delta == DVec3::ZERO {
        return Err(CommandError::InvalidValue {
            value: args.join(" "),
            expected: "a non-zero offset to move the selection by",
        });
    }
    let nodes: Vec<NodeId> = context
        .selection
        .moved_nodes(context.model)
        .into_iter()
        .collect();
    if nodes.is_empty() {
        return Err(CommandError::Unavailable(NO_SELECTION_TO_MOVE));
    }
    let mut next_beam = context.model.next_beam_id().get();
    let translation = translate_edits(context.model, &nodes, delta, &mut next_beam);
    if translation.edits.is_empty() {
        return Ok(CommandOutcome::text("nothing moved"));
    }
    let label = match nodes.as_slice() {
        [id] => format!(
            "node {} moved by {}",
            id,
            format_position(context.units.length, delta)
        ),
        _ => format!(
            "{} nodes moved by {}",
            nodes.len(),
            format_position(context.units.length, delta)
        ),
    };
    let mut outcome = CommandOutcome::text(label.clone());
    for line in translation.lines {
        outcome = outcome.line(line);
    }
    Ok(outcome.effect(Effect::Model {
        edit: as_change(translation.edits),
        label,
    }))
}

/// What translating a set of nodes by one vector changes, as one batch.
struct Translation {
    /// The edits, in the order the model applies them: the translations, then the cuts of the
    /// members a node landed inside, then the merges - each merge's beam edits before its removal.
    edits: Vec<ModelEdit>,
    /// The lines the cuts and the merges print, in the order they happened.
    lines: Vec<String>,
    /// The `(gone, kept)` pairs of the nodes that ended up on top of another one.
    merged: Vec<(NodeId, NodeId)>,
}

impl Translation {
    /// The node `id` was merged into, or `None` while it kept its own point.
    fn merged_into(&self, id: NodeId) -> Option<NodeId> {
        self.merged
            .iter()
            .find(|(gone, _)| *gone == id)
            .map(|(_, kept)| *kept)
    }
}

/// The edits that translate `nodes` by `delta`, cut the members they land inside, and merge the
/// nodes that end up on one point - with the lines the cuts and the merges print.
///
/// The plan is built on a **scratch copy** of the model, so every step sees the result of the one
/// before it: two selected nodes that trade places do not merge, a node landing on the member a
/// previous step just cut splits the half it really lies in, and a node landing on another one is
/// merged - the whole gesture is one `ModelEdit::Batch`, so one `undo` takes all of it back.
///
/// `next_beam` is the id the next member created by a cut takes; the caller seeds it from the
/// model, and it moves on as the plan cuts members - only cuts allocate ids here.
fn translate_edits(
    model: &Model,
    nodes: &[NodeId],
    delta: DVec3,
    next_beam: &mut u64,
) -> Translation {
    let mut scratch = model.clone();
    let mut translation = Translation {
        edits: Vec::new(),
        lines: Vec::new(),
        merged: Vec::new(),
    };
    // 1. Every node of the selection takes the same vector.
    for id in nodes {
        let Some(before) = scratch.node(*id).cloned() else {
            continue;
        };
        let after = before.moved(before.position + delta);
        // A node the vector leaves where it stands is not a change - the absolute form of `move`
        // can name the position a node already has.
        if after == before {
            continue;
        }
        let edit = ModelEdit::Update { before, after };
        if scratch.apply(&edit).is_ok() {
            translation.edits.push(edit);
        }
    }
    // 2. A node that landed **inside** a member is inserted into it: the same cut `model node add`
    //    makes, in the same batch, so a node aimed at a member's middle really joins the member.
    for id in nodes {
        let Some(node) = scratch.node(*id).cloned() else {
            continue;
        };
        let (splits, lines) = split_edits(&scratch, &node, next_beam);
        for edit in splits {
            if scratch.apply(&edit).is_ok() {
                translation.edits.push(edit);
            }
        }
        translation.lines.extend(lines);
    }
    // 3. Two nodes on one point are one node: the lower id keeps the point, the other one's beams
    //    are re-hung on it (a beam that would join it to itself goes away), and the node is deleted.
    //    The cleaner's own rule, so a move and the automatic pass can never disagree about a merge.
    let mut cleanup = clean::Cleanup::default();
    clean::merge_coincident(&mut scratch, &mut cleanup, &mut translation.merged);
    translation.edits.append(&mut cleanup.edits);
    translation.lines.append(&mut cleanup.lines);
    translation
}

/// The change one translation is: the edits as one batch, or the single edit it holds when there is
/// only one - so a plain `move` stays the `Update` it has always been.
fn as_change(mut edits: Vec<ModelEdit>) -> ModelEdit {
    if edits.len() == 1 {
        return edits.remove(0);
    }
    ModelEdit::Batch(edits)
}

/// `model node delete <id>`: deletes an existing node, and the beams attached to it.
///
/// A beam always keeps one node at each end, so a node cannot go without its members: the
/// command sends one batch - the beams first, the node last - which is one log line and one
/// undo entry, and `undo` puts the node back with every beam it carried.
fn delete_node(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let node = existing_node(context, id)?.clone();
    let attached: Vec<Beam> = context.model.beams_of(node.id).cloned().collect();
    let line = match attached.len() {
        0 => format!("node {} deleted", node.id),
        1 => format!("node {} deleted with 1 beam", node.id),
        count => format!("node {} deleted with {count} beams", node.id),
    };

    let mut edits: Vec<ModelEdit> = attached.into_iter().map(ModelEdit::RemoveBeam).collect();
    edits.push(ModelEdit::Remove(node));
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::Batch(edits),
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
    // The armed flag is the whole command: the point the pointer aims at is a transient of
    // the viewport, so it never travels through a command line - and arming or putting the
    // tool down starts from a clean one.
    let mut tool = NodeTool {
        cursor: None,
        middle: None,
        beam_snap: None,
        ..context.tool
    };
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

/// `model beam add …`: creates a beam between two nodes, or between two points.
///
/// The two forms mean the same thing - one member from one end to the other - and both
/// keep the model's invariant: **a beam always has one node at each end**. The id form
/// connects two nodes that exist; the coordinate form takes a point for each end and
/// resolves it to the node already there, or creates one, so a beam drawn in the 3D view
/// whose end lands on nothing is still attached at both ends. An end that creates a node
/// **inside** another member cuts that member in two at the node.
///
/// The nodes a beam needs, the members it cuts and the beam itself travel as one batch: one
/// line group, one undo entry, and `undo` takes the member and the nodes it created back
/// together.
fn add_beam(context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let mut edits: Vec<ModelEdit> = Vec::new();
    let mut split_lines: Vec<String> = Vec::new();
    // The ids are handed out in the order the batch uses them, so a member cut by an end takes
    // the next numbers before the member itself does.
    let mut next_beam = context.model.next_beam_id().get();
    let (start, end) = match args.len() {
        2 => (
            existing_node(context, &args[0])?.id,
            existing_node(context, &args[1])?.id,
        ),
        6 => {
            let from = parse_position(context.units.length, [&args[0], &args[1], &args[2]])?;
            let to = parse_position(context.units.length, [&args[3], &args[4], &args[5]])?;
            let mut next_node = context.model.next_id().get();
            (
                resolve_end(
                    context.model,
                    from,
                    &mut edits,
                    &mut split_lines,
                    &mut next_node,
                    &mut next_beam,
                ),
                resolve_end(
                    context.model,
                    to,
                    &mut edits,
                    &mut split_lines,
                    &mut next_node,
                    &mut next_beam,
                ),
            )
        }
        _ => return Err(usage(MODEL_USAGE)),
    };
    if start == end {
        return Err(CommandError::InvalidValue {
            value: args.join(" "),
            expected: "two different ends for the beam",
        });
    }

    let group = context.model.current_group();
    let beam = Beam::new(BeamId::new(next_beam), start, end, 0.0, group);
    // The nodes the beam needed are announced first, so the log says what was created.
    let mut outcome = CommandOutcome::default();
    for edit in &edits {
        if let ModelEdit::Add(node) = edit {
            outcome = outcome.line(format!(
                "node {} added at {}",
                node.id,
                format_position(context.units.length, node.position)
            ));
        }
    }
    for split in split_lines {
        outcome = outcome.line(split);
    }
    let line = format!(
        "beam {} added between node {} and node {} in group {}",
        beam.id, start, end, beam.group
    );
    edits.push(ModelEdit::AddBeam(beam));
    Ok(outcome.line(line.clone()).effect(Effect::Model {
        edit: ModelEdit::Batch(edits),
        label: line,
    }))
}

/// The node at `position`: the one the model holds there, one this same batch created, or
/// a new one - which is what keeps a beam's ends attached.
///
/// A node this creates **inside** another member cuts that member in two, in the same batch
/// (see [`split_edits`]): the member a member was hung from stays one continuous line.
fn resolve_end(
    model: &Model,
    position: DVec3,
    edits: &mut Vec<ModelEdit>,
    lines: &mut Vec<String>,
    next_node: &mut u64,
    next_beam: &mut u64,
) -> NodeId {
    if let Some(node) = model.node_at(position) {
        return node.id;
    }
    // A node this batch already created sits here as well: two ends at one point are one
    // node - and the beam between them is refused, since it would have no length.
    if let Some(id) = edits.iter().find_map(|edit| match edit {
        ModelEdit::Add(node) if node.position == position => Some(node.id),
        _ => None,
    }) {
        return id;
    }
    let id = NodeId::new(*next_node);
    *next_node += 1;
    let node = Node::new(id, position);
    let (splits, split_lines) = split_edits(model, &node, next_beam);
    edits.push(ModelEdit::Add(node));
    edits.extend(splits);
    lines.extend(split_lines);
    id
}

/// `model beam orientation [<id> <angle>]`: turns a beam, or opens the dialog for the
/// selection.
///
/// The angle is typed in the project's angle unit and stored in radians. The bare form is
/// the line the context menu's `Orientation…` queues: the dialog asks for one angle and
/// sends one `model beam orientation` line per selected beam, so a menu item and a typed
/// line are the same action.
fn orient_beam(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, angle] = args else {
        if args.is_empty() {
            if context.selection.beams().is_empty() {
                return Err(CommandError::Unavailable(NO_SELECTION_TO_ORIENT));
            }
            return Ok(CommandOutcome::text("opened the Beam orientation dialog")
                .effect(Effect::OpenBeamOrientationDialog));
        }
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_beam(context, id)?.clone();
    let radians =
        parse_angle(context.units.angle, angle).ok_or_else(|| CommandError::InvalidValue {
            value: angle.clone(),
            expected: "an angle in the project angle unit",
        })?;
    let after = before.with_orientation(radians);
    let line = format!(
        "beam {} turned to {} {}",
        after.id,
        format_angle(context.units.angle, after.orientation),
        context.units.angle.name()
    );
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateBeam { before, after },
        label: line,
    }))
}

/// `model beam delete <id>`: deletes an existing beam.
///
/// The nodes it connected stay: a beam never owns them, and another member may be attached
/// to either of them.
fn delete_beam(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let beam = existing_beam(context, id)?.clone();
    let line = format!("beam {} deleted", beam.id);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::RemoveBeam(beam),
        label: line,
    }))
}

/// `model beam group <id> <group>`: moves a member into another group.
///
/// The group is what paints the member, so this is how the 3D view is recoloured one member
/// at a time; the group table's `+` row and `model group color` paint a whole group at once.
fn regroup_beam(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, group] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_beam(context, id)?.clone();
    let group = existing_group(context, group)?;
    if before.group == group.id {
        return Ok(CommandOutcome::text(format!(
            "beam {} is already in group {} ({})",
            before.id, group.id, group.name
        )));
    }
    let after = before.with_group(group.id);
    let line = format!(
        "beam {} moved to group {} ({})",
        after.id, group.id, group.name
    );
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateBeam { before, after },
        label: line,
    }))
}

/// `model beam split <id> <distance>`: creates a node `distance` from the beam's start, and cuts
/// the beam there.
///
/// The line the beam snapping (`snap beam`) queues when the user validates the distance in the
/// crosshair's `From start` field - and a command a user can type. The distance is typed in the
/// project length unit and measured from the member's **start**.
///
/// A distance outside the member - negative, or past its far end - is refused and nothing is
/// created: that is the warning the entry mode shows while it keeps the field open. A distance
/// that lands exactly on an end (within the model's on-beam tolerance) creates nothing either:
/// the node is already there, and the line names it, so the next operation can use it. Anything
/// else is one batch with the node, so one `undo` puts the single member back.
fn split_beam(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, distance] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let beam = existing_beam(context, id)?.clone();
    let Some((start, end)) = context.model.beam_ends(&beam) else {
        // The model keeps both ends attached, so this only guards a state it never creates.
        return Err(CommandError::InvalidValue {
            value: id.clone(),
            expected: "the id of a beam whose two ends exist",
        });
    };
    let Some(metres) = parse_length(context.units.length, distance) else {
        return Err(CommandError::InvalidValue {
            value: distance.clone(),
            expected: "a distance in the project length unit",
        });
    };
    let length = (end - start).length();
    if !metres.is_finite() || metres < -ON_BEAM_TOLERANCE || metres > length + ON_BEAM_TOLERANCE {
        return Err(CommandError::InvalidValue {
            value: distance.clone(),
            expected: "a distance between 0 and the length of the beam",
        });
    }
    // A distance on an end is the node that is already there: nothing is created, and the line
    // names it so the next operation can use it.
    if metres <= ON_BEAM_TOLERANCE {
        return Ok(CommandOutcome::text(format!(
            "beam {} starts on node {}",
            beam.id, beam.start
        )));
    }
    if metres >= length - ON_BEAM_TOLERANCE {
        return Ok(CommandOutcome::text(format!(
            "beam {} ends on node {}",
            beam.id, beam.end
        )));
    }
    let Some(position) = Beam::point_at(start, end, metres) else {
        return Err(CommandError::InvalidValue {
            value: distance.clone(),
            expected: "a distance between 0 and the length of the beam",
        });
    };

    let node = Node::new(context.model.next_id(), position);
    let line = format!(
        "node {} added at {}",
        node.id,
        format_position(context.units.length, node.position)
    );
    let mut next_beam = context.model.next_beam_id().get();
    let (splits, split_lines) = split_edits(context.model, &node, &mut next_beam);
    let mut outcome = CommandOutcome::text(line.clone());
    for split in split_lines {
        outcome = outcome.line(split);
    }
    let mut edits = vec![ModelEdit::Add(node)];
    edits.extend(splits);
    Ok(outcome.effect(Effect::Model {
        edit: ModelEdit::Batch(edits),
        label: line,
    }))
}

/// `model beam tool [on|off|toggle]`: prints or arms the beam tool.
///
/// Arming it puts the node tool down (one tool is ever in hand) and brings the beam table
/// up, which is what the user is about to fill. The tool itself lives in the viewport: it
/// publishes the point the next end would use, and the creation crosshair queues the
/// `model beam add` line the user could have typed.
fn beam_tool(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let mut tool = context.beam_tool;
    match args {
        [] => {}
        [action] => {
            tool.armed = match action.as_str() {
                "on" => true,
                "off" => false,
                "toggle" => !tool.armed,
                _ => return Err(usage(MODEL_USAGE)),
            };
            // The point the tool aims at belongs to the tool: arming it or putting it down
            // starts a fresh member.
            tool.cursor = None;
            tool.snap = None;
            tool.middle = None;
            tool.beam_snap = None;
        }
        _ => return Err(usage(MODEL_USAGE)),
    }
    let state = if tool.armed { "on" } else { "off" };
    let mut outcome =
        CommandOutcome::text(format!("model beam tool {state}")).effect(Effect::BeamTool(tool));
    if tool.armed {
        // Creating beams is what the beam table is for: its tab of the properties panel.
        let mut panel = context.properties;
        panel.tab = PropertiesTab::Beams;
        panel.visible = true;
        outcome = outcome.effect(Effect::Properties(panel));
    }
    Ok(outcome)
}

/// `model beam line <id> [on|off|toggle]` / `model beam profile <id> [on|off|toggle]`: shows or
/// hides one drawing of one beam.
///
/// A beam is drawn in two parts - its **line**, the thin cylinder standing for the member, and its
/// **profile**, the section of its group extruded along it - and the two eyes of the `Beams` sheet
/// queue these very `toggle` lines. The bare form prints the line that reproduces the state as it
/// stands.
///
/// It is **view** state, like the selection: the command returns a view effect, never a model
/// change, so `undo` cannot touch it and the project document never carries it. `profile … on` on
/// a beam whose group names no section is accepted - the flag is held until the group names one.
fn beam_shown(
    context: &CommandContext<'_>,
    part: BeamPart,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let (id, action) = match args {
        [id] => (id.as_str(), None),
        [id, action] => (id.as_str(), Some(action.as_str())),
        _ => return Err(usage(MODEL_USAGE)),
    };
    let beam = existing_beam(context, id)?.id;
    let current = context.beam_visibility.shown(part, beam);
    let shown = match action {
        None => current,
        Some("on") => true,
        Some("off") => false,
        Some("toggle") => !current,
        Some(_) => return Err(usage(MODEL_USAGE)),
    };
    let line = super::beam_shown_command(beam, part, Some(shown));
    let outcome = CommandOutcome::text(line);
    // The bare form only reads the state: it queues nothing for the view to apply.
    Ok(match action {
        Some(_) => outcome.effect(Effect::BeamShown { beam, part, shown }),
        None => outcome,
    })
}

/// `model group add <name> [<#rrggbb>]`: creates a group.
///
/// The name is user-defined and **unique**: a name another group already holds gets a number
/// appended (`Walls`, then `Walls 2`, `Walls 3`, …) instead of being refused, and the line
/// prints the name that was actually used. The colour is optional and defaults to
/// [`DEFAULT_GROUP_COLOR`], the near-white every group starts with.
fn add_group(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let (name, color) = match args {
        [name] => (name, DEFAULT_GROUP_COLOR),
        [name, color] => (name, rgba(parse_color_alpha(color)?)),
        _ => return Err(usage(MODEL_USAGE)),
    };
    let wanted = group_name(name)?;
    let name = context.model.unique_group_name(&wanted, None);
    let group = Group::new(context.model.next_group_id(), name, color);
    let line = format!(
        "group {} added: {} {}",
        group.id,
        group.name,
        group_color_text(group.color)
    );
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::AddGroup(group),
        label: line,
    }))
}

/// `model group rename <id> <name>`: gives a group another name.
///
/// The same uniqueness rule as [`add_group`]: a name another group holds gets a number
/// appended, so a rename can never collide. Renaming a group to the name it already has
/// changes nothing and queues no command.
fn rename_group(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, name] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_group(context, id)?.clone();
    let wanted = group_name(name)?;
    let name = context.model.unique_group_name(&wanted, Some(before.id));
    if before.name == name {
        return Ok(CommandOutcome::text(format!(
            "group {} is already named {}",
            before.id, before.name
        )));
    }
    let after = before.with_name(name);
    let line = format!("group {} renamed to {}", after.id, after.name);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateGroup { before, after },
        label: line,
    }))
}

/// `model group color <id> <#rrggbb>`: paints every member of a group in that colour.
///
/// The colour belongs to the group, so this is the one edit that recolours a run of members:
/// every beam of the group is drawn in it, and the change is one undo entry.
fn recolor_group(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id, color] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let before = existing_group(context, id)?.clone();
    let color = rgba(parse_color_alpha(color)?);
    if before.color == color {
        return Ok(CommandOutcome::text(format!(
            "group {} is already painted {}",
            before.id,
            group_color_text(color)
        )));
    }
    let after = before.with_color(color);
    let line = format!("group {} recoloured {}", after.id, group_color_text(color));
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::UpdateGroup { before, after },
        label: line,
    }))
}

/// `model group current [<id>]`: makes a group the one new members join, or prints it.
///
/// The group a member created now joins is what the status bar names (`Current Group`), the row
/// the group table marks as chosen, and the colour the ghost of the member being drawn promises.
/// It is **project** state - `io/` saves it with the document - but not a change to the geometry,
/// so the history does not record it and `undo` never moves it.
fn current_group(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    // The bare form prints the line that reproduces the setting, like every other mode.
    if args.is_empty() {
        return Ok(CommandOutcome::text(super::group_current_command(
            context.model.current_group(),
        )));
    }
    let [id] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let group = existing_group(context, id)?;
    let line = super::group_current_command(group.id);
    if context.model.current_group() == group.id {
        return Ok(CommandOutcome::text(line));
    }
    Ok(CommandOutcome::text(line).effect(Effect::CurrentGroup(group.id)))
}

/// `model group delete <id>`: deletes a group that holds no member.
///
/// A member always takes its colour from a group, so the model refuses to remove the last
/// group and one that still holds members - move or delete those members first (`delete`, or
/// `model beam group <id> <group>`).
fn delete_group(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    let [id] = args else {
        return Err(usage(MODEL_USAGE));
    };
    let group = existing_group(context, id)?.clone();
    if context.model.groups().count() <= 1 {
        return Err(CommandError::Unavailable(
            "the last group cannot be deleted - a beam needs a group",
        ));
    }
    if context.model.beams_in(group.id) > 0 {
        return Err(CommandError::InvalidValue {
            value: id.clone(),
            expected: "the id of an empty group (move or delete its beams first)",
        });
    }
    let line = format!("group {} deleted", group.id);
    Ok(CommandOutcome::text(line.clone()).effect(Effect::Model {
        edit: ModelEdit::RemoveGroup(group),
        label: line,
    }))
}

/// The group a command names, or the `invalid value` error that lists the ids.
fn existing_group<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a Group, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "the id of an existing group",
    };
    let id = GroupId::parse(text).ok_or_else(invalid)?;
    context.model.group(id).ok_or_else(invalid)
}

/// A group name as typed, trimmed - or the `invalid value` error when it is unusable.
///
/// A name may hold spaces (`model group add "Level 2"`), which is why the group table quotes
/// it on the line it queues; the double quote itself therefore cannot be part of a name.
fn group_name(text: &str) -> Result<String, CommandError> {
    let name = text.trim();
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "a group name (no double quote)",
    };
    if name.is_empty() || name.contains('"') {
        return Err(invalid());
    }
    Ok(name.to_owned())
}

/// The four bytes of a parsed colour, unmultiplied, the way the model stores a group's colour.
fn rgba(color: Color32) -> [u8; 4] {
    color.to_srgba_unmultiplied()
}

/// A group colour as the `#RRGGBB` - or `#RRGGBBAA` while translucent - the console prints and
/// the `model group` lines accept.
fn group_color_text(color: [u8; 4]) -> String {
    format_color(Color32::from_rgba_unmultiplied(
        color[0], color[1], color[2], color[3],
    ))
}

/// Prints every group of the model, in id order, as `group 1 Default #FAFAFA, 3 beams`.
fn describe_groups(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    for group in context.model.groups() {
        outcome = outcome.line(group_line(context, group));
    }
    outcome
}

/// One group as the console prints it.
fn group_line(context: &CommandContext<'_>, group: &Group) -> String {
    let members = context.model.beams_in(group.id);
    let noun = if members == 1 { "beam" } else { "beams" };
    let profile = match group.section {
        Some(id) => context
            .model
            .section(id)
            .map(|section| format!("section {} ({})", id, section.name))
            .unwrap_or_else(|| format!("section {id}")),
        None => "no section".to_owned(),
    };
    let material = match group.material {
        Some(id) => context
            .model
            .material(id)
            .map(|material| format!("material {} ({})", id, material.name))
            .unwrap_or_else(|| format!("material {id}")),
        None => "no material".to_owned(),
    };
    format!(
        "group {} {} {}, {} {}, {}, {}",
        group.id,
        group.name,
        group_color_text(group.color),
        members,
        noun,
        profile,
        material
    )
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

/// The beam a command names, or the `invalid value` error that lists the ids.
fn existing_beam<'a>(
    context: &'a CommandContext<'_>,
    text: &str,
) -> Result<&'a Beam, CommandError> {
    let invalid = || CommandError::InvalidValue {
        value: text.to_owned(),
        expected: "the id of an existing beam",
    };
    let id = BeamId::parse(text).ok_or_else(invalid)?;
    context.model.beam(id).ok_or_else(invalid)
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
pub(super) fn format_position(unit: LengthUnit, position: DVec3) -> String {
    format!(
        "({}, {}, {})",
        format_length(unit, position.x),
        format_length(unit, position.y),
        format_length(unit, position.z)
    )
}

/// Prints every node of the model, in id order, as `node 1 at (1, 2, 0)`.
fn describe_nodes(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    if context.model.nodes().next().is_none() {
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

/// Prints every beam of the model, in id order, as
/// `beam 1 node 2 -> node 3, orientation 0 deg`.
fn describe_beams(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = CommandOutcome::default();
    if context.model.beams().next().is_none() {
        return outcome.line(NO_BEAMS);
    }
    for beam in context.model.beams() {
        outcome = outcome.line(beam_line(context, beam));
    }
    outcome
}

/// One beam as the console prints it.
fn beam_line(context: &CommandContext<'_>, beam: &Beam) -> String {
    format!(
        "beam {} node {} -> node {}, orientation {} {}, group {} ({})",
        beam.id,
        beam.start,
        beam.end,
        format_angle(context.units.angle, beam.orientation),
        context.units.angle.name(),
        beam.group,
        context
            .model
            .group(beam.group)
            .map_or("?", |group| group.name.as_str())
    )
}

/// Prints the whole model: the groups, the nodes and then the beams.
fn describe_model(context: &CommandContext<'_>) -> CommandOutcome {
    let mut outcome = describe_groups(context);
    for line in describe_nodes(context).lines {
        outcome = outcome.line(line);
    }
    if context.model.beams().next().is_none() {
        return outcome.line(NO_BEAMS);
    }
    for beam in context.model.beams() {
        outcome = outcome.line(beam_line(context, beam));
    }
    outcome
}

/// `quit`: closes the application.
/// `file [new | open|save|save as|recent|unsaved … | import … | export …]`: the project
/// document and the drawing exchange.
///
/// `new` starts an empty project, `open` and `save` read and write the `.rfea` project file -
/// the model, the project units, the grid's project-level fields and the reserved sections of
/// the future features; `recent` lists (or forgets) the last seven files this user opened or
/// saved, and `unsaved` answers the dialog that warns about work that is not on disk. `import`
/// and `export` exchange the geometry with DXF/DWG drawings. The bare forms open their OS
/// dialog; picking a file there queues the same line a typed path sends, so the two doors are
/// one action. What the reader or writer made of the file is reported by the dispatcher.
fn file(_context: &CommandContext<'_>, args: &[String]) -> Result<CommandOutcome, CommandError> {
    let Some(subcommand) = args.first().map(String::as_str) else {
        return Err(usage(FILE_USAGE));
    };
    match subcommand {
        "new" => new_project(&args[1..]),
        "open" => open_project(&args[1..]),
        "save" => save_project(&args[1..]),
        "recent" => recent_projects(_context, &args[1..]),
        "unsaved" => unsaved_answer(&args[1..]),
        "import" => import_drawing(&args[1..]),
        "export" => export_drawing(&args[1..]),
        _ => Err(usage(FILE_USAGE)),
    }
}

/// `file new`: starts an empty project with the default project values.
///
/// The model, the project units, the grid's project-level fields and the current group go
/// back to their defaults and the session detaches from its file. When the document has
/// unsaved work the dispatcher holds the request and opens the "Unsaved changes" dialog
/// instead, whose answers are [`recent_projects`]'s neighbours `file unsaved …`.
fn new_project(args: &[String]) -> Result<CommandOutcome, CommandError> {
    no_more_args(args, FILE_USAGE)?;
    Ok(CommandOutcome::default().effect(Effect::NewProject))
}

/// `file unsaved save|discard|cancel`: the answer to the "Unsaved changes" dialog.
///
/// The dialog's three buttons queue these lines, so a click and a typed answer are one
/// action. `save` writes the current document - asking for a file name when the session has
/// never been saved - and then performs the open/new that was waiting; `discard` performs it
/// without saving; `cancel` leaves the project as it was.
fn unsaved_answer(args: &[String]) -> Result<CommandOutcome, CommandError> {
    let effect = match args {
        [answer] if answer == "save" => Effect::SaveUnsaved,
        [answer] if answer == "discard" => Effect::DiscardUnsaved,
        [answer] if answer == "cancel" => Effect::CancelUnsaved,
        _ => return Err(usage(FILE_USAGE)),
    };
    Ok(CommandOutcome::default().effect(effect))
}

/// `file recent [list | clear]`: the last project documents this user opened or saved.
///
/// The list itself lives in the settings file (`current.toml`) and is capped at seven
/// entries, most recent first; `clear` forgets it through [`Effect::ClearRecent`], so the
/// dispatcher stays the only writer.
fn recent_projects(
    context: &CommandContext<'_>,
    args: &[String],
) -> Result<CommandOutcome, CommandError> {
    match args {
        [] => Ok(recent_list(context)),
        [command] if command == "list" => Ok(recent_list(context)),
        [command] if command == "clear" => {
            Ok(CommandOutcome::text("recent projects cleared").effect(Effect::ClearRecent))
        }
        _ => Err(usage(FILE_USAGE)),
    }
}

/// The recent project files, one `recent project: <path>` line each.
fn recent_list(context: &CommandContext<'_>) -> CommandOutcome {
    if context.recent.is_empty() {
        return CommandOutcome::text("no recent project");
    }
    let mut outcome = CommandOutcome::default();
    for path in &context.recent {
        outcome = outcome.line(format!("recent project: {}", path.display()));
    }
    outcome
}

/// `file open [<file>]`: reads a project document and replaces the model with it.
///
/// The read itself happens in the dispatcher, next to the history reset an open performs.
/// Without a file the OS open dialog is opened and queues the same line with the path the
/// user chose.
fn open_project(args: &[String]) -> Result<CommandOutcome, CommandError> {
    match args {
        [] => Ok(CommandOutcome::text("opened the Open dialog").effect(Effect::OpenProject(None))),
        [path] => {
            Ok(CommandOutcome::default().effect(Effect::OpenProject(Some(project_path(path)?))))
        }
        _ => Err(usage(FILE_USAGE)),
    }
}

/// `file save [<file>] | file save as [<file>]`: writes the project document.
///
/// `save` writes the file the session is attached to; with no file and no current document
/// the OS save dialog asks for one. `save as` always asks, unless a path is typed - the same
/// line the dialog queues, so a typed name and a picked one are one action.
fn save_project(args: &[String]) -> Result<CommandOutcome, CommandError> {
    let request = match args {
        [] => ProjectSaveRequest {
            path: None,
            mode: ProjectSaveMode::Save,
        },
        [command] if command == "as" => ProjectSaveRequest {
            path: None,
            mode: ProjectSaveMode::SaveAs,
        },
        [command, path] if command == "as" => ProjectSaveRequest {
            path: Some(project_path(path)?),
            mode: ProjectSaveMode::SaveAs,
        },
        [path] => ProjectSaveRequest {
            path: Some(project_path(path)?),
            mode: ProjectSaveMode::Save,
        },
        _ => return Err(usage(FILE_USAGE)),
    };
    Ok(CommandOutcome::default().effect(Effect::SaveProject(request)))
}

/// `file import [<file>]`: imports every line, polyline and point of a drawing.
fn import_drawing(args: &[String]) -> Result<CommandOutcome, CommandError> {
    match args {
        [] => Ok(
            CommandOutcome::text("opened the Import dialog").effect(Effect::ImportDrawing(None))
        ),
        [path] => {
            Ok(CommandOutcome::default().effect(Effect::ImportDrawing(Some(drawing_path(path)?))))
        }
        _ => Err(usage(FILE_USAGE)),
    }
}

/// `file export [<file> [<version>] | <format> [<version>]]`: writes the beams of the
/// model as a drawing, or opens the OS save dialog for one.
///
/// Without a path the dispatcher opens the save dialog - both filters when no format
/// was named, one filter (with the release in its name) when the menu chose one - and
/// the path it returns is queued as the line a typed path sends. The release defaults
/// to 2018; `R14` writes a Release 14 file.
fn export_drawing(args: &[String]) -> Result<CommandOutcome, CommandError> {
    let request = match args {
        [] => ExportRequest {
            path: None,
            format: None,
            version: DrawingVersion::default(),
        },
        [first] => {
            if let Some(format) = CadFormat::parse(first) {
                ExportRequest {
                    path: None,
                    format: Some(format),
                    version: DrawingVersion::default(),
                }
            } else if let Some(version) = DrawingVersion::parse(first) {
                ExportRequest {
                    path: None,
                    format: None,
                    version,
                }
            } else {
                ExportRequest {
                    path: Some(drawing_path(first)?),
                    format: None,
                    version: DrawingVersion::default(),
                }
            }
        }
        [first, second] => {
            let version = drawing_version(second)?;
            if let Some(format) = CadFormat::parse(first) {
                ExportRequest {
                    path: None,
                    format: Some(format),
                    version,
                }
            } else {
                ExportRequest {
                    path: Some(drawing_path(first)?),
                    format: None,
                    version,
                }
            }
        }
        _ => return Err(usage(FILE_USAGE)),
    };
    Ok(CommandOutcome::default().effect(Effect::ExportDrawing(request)))
}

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
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::app::settings::{
        BeamTool, ConsoleLayout, FONT_SIZE_MAX, FONT_SIZE_MIN, GIZMO_SIZE_DEFAULT, GIZMO_SIZE_MAX,
        GIZMO_SIZE_MIN, GRID_FADE_MAX, GRID_FADE_MIN, GRID_SCALE_DEFAULT, GRID_SCALE_MAX,
        GRID_SCALE_MIN, GRID_SUBDIVISION_MAX, GRID_SUBDIVISION_MIN, GridColors, NODE_SIZE_DEFAULT,
        NODE_SIZE_MAX, NODE_SIZE_MIN,
    };
    use crate::app::settings::{
        HIGHLIGHT_DIAMETER_MAX, SECTION_CONSTRUCTION_WIDTH_MAX, SECTION_CONSTRUCTION_WIDTH_MIN,
        SECTION_HANDLE_SIZE_MAX, SECTION_HANDLE_SIZE_MIN, SECTION_LINE_WIDTH_MAX,
        SECTION_POINT_SIZE_MAX, SECTION_POINT_SIZE_MIN,
    };
    use crate::app::settings::{SNAP_RADIUS_MAX, SNAP_RADIUS_MIN};
    use crate::command::registry::{CommandRegistry, MaterialSnapshot, SectionSnapshot};
    use crate::io::section_file::LibraryEntry;
    use crate::model::Model;
    use crate::ui::section_view::SectionSelection;
    use crate::viewport::{BeamVisibility, Selection};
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
            properties: PropertiesLayout::default(),
            nodes: NodeDisplay::default(),
            section_display: SectionDisplay::default(),
            fonts: FontSettings::default(),
            language: Language::default(),
            navigation: NavigationStyle::default(),
            gizmo: GizmoSettings::default(),
            menu: MenuSettings::default(),
            grid: GridSettings::default(),
            snap: SnapSettings::default(),
            input: InputMode::default(),
            tool: NodeTool::default(),
            beam_tool: BeamTool::default(),
            beams: BeamDisplay::default(),
            cursor: CursorDisplay::default(),
            selection_window: SelectionWindowDisplay::default(),
            shortcuts: ShortcutBindings::defaults(),
            units: UnitSettings::default(),
            projection: ViewProjection::default(),
            model,
            selection: Selection::default(),
            beam_visibility: BeamVisibility::default(),
            section: SectionSnapshot::default(),
            section_close: None,
            settings: SettingsPaths::default(),
            recent: Vec::new(),
            user_sections: Vec::new(),
            material: MaterialSnapshot::default(),
            default_materials: Vec::new(),
            user_materials: Vec::new(),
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

    /// Runs `name` against a snapshot whose keyboard shortcuts are `shortcuts`.
    fn run_with_shortcuts(
        name: &str,
        args: &[&str],
        shortcuts: ShortcutBindings,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            shortcuts,
            ..context_of(&registry, &model)
        };
        let spec = registry.find(name).expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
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

    #[test]
    fn file_opens_the_drawing_dialogs_and_reads_paths_and_releases() {
        // The bare forms open their dialogs; `file export` offers both formats at the
        // newest release.
        assert_eq!(
            only_effect(run("file", &["import"]).unwrap()),
            Effect::ImportDrawing(None)
        );
        assert_eq!(
            only_effect(run("file", &["export"]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: None,
                format: None,
                version: DrawingVersion::R2018,
            })
        );

        // A format and release open the save dialog on that one filter ...
        assert_eq!(
            only_effect(run("file", &["export", "dxf", "2013"]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: None,
                format: Some(CadFormat::Dxf),
                version: DrawingVersion::R2013,
            })
        );
        assert_eq!(
            only_effect(run("file", &["export", "DWG"]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: None,
                format: Some(CadFormat::Dwg),
                version: DrawingVersion::R2018,
            })
        );
        // ... while a release on its own keeps both filters.
        assert_eq!(
            only_effect(run("file", &["export", "r14"]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: None,
                format: None,
                version: DrawingVersion::R14,
            })
        );

        // A path is carried as typed, whatever the case of its extension, and the
        // release follows it.
        let path = r"C:\jobs\Frame.DWG";
        assert_eq!(
            only_effect(run("file", &["export", path, "2007"]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: Some(PathBuf::from(path)),
                format: None,
                version: DrawingVersion::R2007,
            })
        );
        assert_eq!(
            only_effect(run("file", &["export", path]).unwrap()),
            Effect::ExportDrawing(ExportRequest {
                path: Some(PathBuf::from(path)),
                format: None,
                version: DrawingVersion::R2018,
            })
        );
        match only_effect(run("file", &["import", path]).unwrap()) {
            Effect::ImportDrawing(Some(target)) => assert_eq!(target, PathBuf::from(path)),
            other => panic!("unexpected effect {other:?}"),
        }

        // An extension the engine cannot read is refused before anything is queued ...
        for name in ["frame.txt", "frame"] {
            let error = run("file", &["import", name]).unwrap_err();
            assert!(
                error.to_string().contains(".dxf or .dwg"),
                "{name}: {error}"
            );
        }
        // ... and so is a release that does not exist.
        let error = run("file", &["export", "frame.dwg", "2015"]).unwrap_err();
        assert!(error.to_string().contains("drawing release"), "{error}");

        // The verb needs a sub-command, and the sub-command its arguments.
        assert!(matches!(run("file", &[]), Err(CommandError::Usage { .. })));
        assert!(matches!(
            run("file", &["print"]),
            Err(CommandError::Usage { .. })
        ));
        assert!(matches!(
            run("file", &["import", "a.dxf", "b.dxf"]),
            Err(CommandError::Usage { .. })
        ));
        assert!(matches!(
            run("file", &["export", "a.dxf", "2018", "extra"]),
            Err(CommandError::Usage { .. })
        ));
    }

    #[test]
    fn file_opens_and_saves_the_project_document() {
        // The bare forms ask for the OS dialog; the dialog queues the same line a typed
        // path sends.
        assert_eq!(
            only_effect(run("file", &["open"]).unwrap()),
            Effect::OpenProject(None)
        );
        assert_eq!(
            only_effect(run("file", &["save"]).unwrap()),
            Effect::SaveProject(ProjectSaveRequest {
                path: None,
                mode: ProjectSaveMode::Save,
            })
        );
        assert_eq!(
            only_effect(run("file", &["save", "as"]).unwrap()),
            Effect::SaveProject(ProjectSaveRequest {
                path: None,
                mode: ProjectSaveMode::SaveAs,
            })
        );

        // A typed path is carried as typed, whatever the case of its extension.
        let path = r"C:\jobs\Frame.RFEA";
        assert_eq!(
            only_effect(run("file", &["open", path]).unwrap()),
            Effect::OpenProject(Some(PathBuf::from(path)))
        );
        assert_eq!(
            only_effect(run("file", &["save", path]).unwrap()),
            Effect::SaveProject(ProjectSaveRequest {
                path: Some(PathBuf::from(path)),
                mode: ProjectSaveMode::Save,
            })
        );
        assert_eq!(
            only_effect(run("file", &["save", "as", path]).unwrap()),
            Effect::SaveProject(ProjectSaveRequest {
                path: Some(PathBuf::from(path)),
                mode: ProjectSaveMode::SaveAs,
            })
        );

        // A file that is not a project is refused before anything is queued.
        for name in ["frame.toml", "frame"] {
            let error = run("file", &["open", name]).unwrap_err();
            assert!(error.to_string().contains(".rfea"), "{name}: {error}");
            let error = run("file", &["save", name]).unwrap_err();
            assert!(error.to_string().contains(".rfea"), "{name}: {error}");
        }

        // The save form takes a file or `as`, and open takes one file.
        assert!(matches!(
            run("file", &["open", "a.rfea", "b.rfea"]),
            Err(CommandError::Usage { .. })
        ));
        assert!(matches!(
            run("file", &["save", "a.rfea", "b.rfea"]),
            Err(CommandError::Usage { .. })
        ));
        assert!(matches!(
            run("file", &["save", "as", "a.rfea", "b.rfea"]),
            Err(CommandError::Usage { .. })
        ));
    }

    #[test]
    fn file_recent_lists_and_clears_the_recent_projects() {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let paths = vec![
            PathBuf::from(r"C:\jobs\frame.rfea"),
            PathBuf::from(r"C:\jobs\hall.rfea"),
        ];
        let context = CommandContext {
            recent: paths.clone(),
            ..context_of(&registry, &model)
        };
        let spec = registry.find("file").expect("the verb is registered");
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            (spec.run)(&context, &args)
        };

        // `recent` and `recent list` print one line per file, most recent first.
        for listed in [run(&["recent"]).unwrap(), run(&["recent", "list"]).unwrap()] {
            assert_eq!(
                listed.lines,
                [
                    format!("recent project: {}", paths[0].display()),
                    format!("recent project: {}", paths[1].display()),
                ]
            );
            assert!(listed.effects.is_empty());
        }

        // `recent clear` forgets them through the dispatcher.
        let cleared = run(&["recent", "clear"]).unwrap();
        assert_eq!(cleared.effects, [Effect::ClearRecent]);
        assert!(cleared.lines.iter().any(|line| line.contains("cleared")));

        // A session with nothing remembered says so.
        let empty = run_with(
            "file",
            &["recent"],
            SettingsPaths::default(),
            &Model::default(),
        )
        .unwrap();
        assert_eq!(empty.lines, ["no recent project"]);

        // The form takes no other argument.
        assert!(matches!(
            run(&["recent", "junk"]),
            Err(CommandError::Usage { .. })
        ));
        assert!(matches!(
            run(&["recent", "clear", "frame.rfea"]),
            Err(CommandError::Usage { .. })
        ));
    }

    #[test]
    fn file_new_and_the_unsaved_answers_queue_their_effects() {
        // `file new` starts an empty project; the dispatcher decides whether it must ask
        // about unsaved work first.
        assert_eq!(
            only_effect(run("file", &["new"]).unwrap()),
            Effect::NewProject
        );

        // The three answers of the "Unsaved changes" dialog.
        assert_eq!(
            only_effect(run("file", &["unsaved", "save"]).unwrap()),
            Effect::SaveUnsaved
        );
        assert_eq!(
            only_effect(run("file", &["unsaved", "discard"]).unwrap()),
            Effect::DiscardUnsaved
        );
        assert_eq!(
            only_effect(run("file", &["unsaved", "cancel"]).unwrap()),
            Effect::CancelUnsaved
        );

        // The forms take no other argument.
        for args in [
            &["new", "extra"][..],
            &["unsaved"][..],
            &["unsaved", "maybe"][..],
            &["unsaved", "save", "extra"][..],
        ] {
            assert!(
                matches!(run("file", args), Err(CommandError::Usage { .. })),
                "{args:?} was accepted"
            );
        }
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

    /// The section editor display an outcome applies.
    fn sections_of(outcome: CommandOutcome) -> SectionDisplay {
        match only_effect(outcome) {
            Effect::SectionDisplay(display) => display,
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

    /// The properties layout an outcome applies.
    fn properties_of(outcome: CommandOutcome) -> PropertiesLayout {
        match only_effect(outcome) {
            Effect::Properties(layout) => layout,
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
        assert_eq!(outcome.lines, ["view navigation blender"]);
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
    fn sections_print_and_change_how_the_editor_draws() {
        // Printing changes nothing and reproduces every value the `Geometry` frame shows - the
        // red 2 mm point marker, the near-white line the editor has always drawn, the red ring
        // of an open point.
        let printed = run("sections", &[]).unwrap();
        assert_eq!(
            printed.lines,
            [
                "sections point size 2",
                "sections point color #E15555",
                "sections line width 1.6",
                "sections line color #FAFAFA",
                "sections ring diameter 8",
                "sections ring color #E15555",
                "sections fill color #4BF05066",
                "sections mesh color #4CF050",
                "sections handle size 2.5",
                "sections handle color #F0B040",
                "sections construction width 1",
                "sections construction color #9AA0A6",
                "sections construction style dashed",
            ]
        );
        assert!(printed.effects.is_empty(), "printing must change nothing");

        // Naming one of the seven only asks for what draws it.
        assert_eq!(
            run("sections", &["point"]).unwrap().lines,
            ["sections point size 2", "sections point color #E15555"]
        );
        assert_eq!(
            run("sections", &["line"]).unwrap().lines,
            ["sections line width 1.6", "sections line color #FAFAFA"]
        );
        assert_eq!(
            run("sections", &["construction"]).unwrap().lines,
            [
                "sections construction width 1",
                "sections construction color #9AA0A6",
                "sections construction style dashed",
            ]
        );
        assert_eq!(
            run("sections", &["ring"]).unwrap().lines,
            ["sections ring diameter 8", "sections ring color #E15555"]
        );
        assert_eq!(
            run("sections", &["fill"]).unwrap().lines,
            ["sections fill color #4BF05066"]
        );
        assert_eq!(
            run("sections", &["mesh"]).unwrap().lines,
            ["sections mesh color #4CF050"]
        );
        assert_eq!(
            run("sections", &["handle"]).unwrap().lines,
            ["sections handle size 2.5", "sections handle color #F0B040"]
        );

        // A value reaches the display and is echoed as the command that set it.
        let sized = run("sections", &["point", "size", "3.5"]).unwrap();
        assert_eq!(sized.lines, ["sections point size 3.5"]);
        assert_eq!(sections_of(sized).point_size(), 3.5);

        // Out-of-range values are pulled into the range, and a finer one is rounded to the
        // resolution the fields offer - so the printed line reproduces it.
        assert_eq!(
            sections_of(run("sections", &["point", "size", "99"]).unwrap()).point_size(),
            SECTION_POINT_SIZE_MAX
        );
        assert_eq!(
            sections_of(run("sections", &["point", "size", "-2"]).unwrap()).point_size(),
            SECTION_POINT_SIZE_MIN
        );
        assert_eq!(
            sections_of(run("sections", &["line", "width", "99"]).unwrap()).line_width(),
            SECTION_LINE_WIDTH_MAX
        );
        assert_eq!(
            sections_of(run("sections", &["line", "width", "2.26"]).unwrap()).line_width(),
            2.3
        );
        assert_eq!(
            sections_of(run("sections", &["ring", "diameter", "99"]).unwrap()).ring_diameter(),
            HIGHLIGHT_DIAMETER_MAX
        );

        // The three colours go through the same `#rrggbb` parser as every other colour.
        let painted = run("sections", &["point", "color", "#00FF00"]).unwrap();
        assert_eq!(painted.lines, ["sections point color #00FF00"]);
        assert_eq!(
            sections_of(painted).point_color(),
            Color32::from_rgb(0x00, 0xFF, 0x00)
        );
        assert_eq!(
            run("sections", &["line", "color", "#ff0000"])
                .unwrap()
                .lines,
            ["sections line color #FF0000"]
        );
        assert_eq!(
            sections_of(run("sections", &["ring", "color", "#010203"]).unwrap()).ring_color(),
            Color32::from_rgb(0x01, 0x02, 0x03)
        );
        // The fill highlight's colour carries its transparency: an eight-digit colour is echoed
        // back as it was given, and a six-digit one stays opaque.
        let filled = run("sections", &["fill", "color", "#AABBCC"]).unwrap();
        assert_eq!(filled.lines, ["sections fill color #AABBCC"]);
        assert_eq!(
            sections_of(filled).fill_color(),
            Color32::from_rgb(0xAA, 0xBB, 0xCC)
        );
        let faded = run("sections", &["fill", "color", "#10203080"]).unwrap();
        assert_eq!(faded.lines, ["sections fill color #10203080"]);
        let faded = sections_of(faded);
        assert_eq!(
            faded.fill_color(),
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(faded.fill_color().a(), 0x80);
        // The tessellation's colour takes the same parser.
        let meshed = run("sections", &["mesh", "color", "#00FF00"]).unwrap();
        assert_eq!(meshed.lines, ["sections mesh color #00FF00"]);
        assert_eq!(
            sections_of(meshed).mesh_color(),
            Color32::from_rgb(0x00, 0xFF, 0x00)
        );
        // The handles of an arc edge: their size in millimetres and their colour.
        let handled = run("sections", &["handle", "size", "4.25"]).unwrap();
        assert_eq!(handled.lines, ["sections handle size 4.3"]);
        assert_eq!(sections_of(handled).handle_size(), 4.3);
        assert_eq!(
            sections_of(run("sections", &["handle", "size", "99"]).unwrap()).handle_size(),
            SECTION_HANDLE_SIZE_MAX
        );
        assert_eq!(
            sections_of(run("sections", &["handle", "size", "-1"]).unwrap()).handle_size(),
            SECTION_HANDLE_SIZE_MIN
        );
        let tinted = run("sections", &["handle", "color", "#123456"]).unwrap();
        assert_eq!(tinted.lines, ["sections handle color #123456"]);
        assert_eq!(
            sections_of(tinted).handle_color(),
            Color32::from_rgb(0x12, 0x34, 0x56)
        );
        // A construction object: its thickness in points, its colour and its line type.
        let built = run("sections", &["construction", "width", "99"]).unwrap();
        assert_eq!(
            sections_of(built).construction_width(),
            SECTION_CONSTRUCTION_WIDTH_MAX
        );
        let built = run("sections", &["construction", "width", "-1"]).unwrap();
        assert_eq!(
            sections_of(built).construction_width(),
            SECTION_CONSTRUCTION_WIDTH_MIN
        );
        let built = run("sections", &["construction", "width", "1.26"]).unwrap();
        assert_eq!(built.lines, ["sections construction width 1.3"]);
        let built = run("sections", &["construction", "color", "#123456"]).unwrap();
        assert_eq!(built.lines, ["sections construction color #123456"]);
        assert_eq!(
            sections_of(built).construction_color(),
            Color32::from_rgb(0x12, 0x34, 0x56)
        );
        for style in ConstructionStyle::ALL {
            let built = run("sections", &["construction", "style", style.name()]).unwrap();
            assert_eq!(
                built.lines,
                [format!("sections construction style {}", style.name())]
            );
            assert_eq!(sections_of(built).construction_style(), style);
        }
        let error = run("sections", &["construction", "style", "wavy"]).unwrap_err();
        assert!(error.to_string().contains("dashed"), "{error}");

        // A missing, malformed or foreign attribute, an unknown part and a trailing argument are
        // all the usage line - the reference stays the single answer.
        for args in [
            vec!["point", "size"],
            vec!["point", "size", "big"],
            vec!["point", "width", "2"],
            vec!["line", "size", "2"],
            vec!["ring", "width", "2"],
            vec!["ring", "diameter", "8", "extra"],
            vec!["fill", "size", "2"],
            vec!["fill", "opacity", "0.5"],
            vec!["fill", "color", "blue"],
            vec!["fill", "color"],
            vec!["handle", "width", "2"],
            vec!["handle", "size", "big"],
            vec!["nope"],
        ] {
            assert!(run("sections", &args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn nodes_prints_and_changes_the_marker_size() {
        // Printing changes nothing and reproduces every value the group shows.
        let printed = run("nodes", &[]).unwrap();
        assert_eq!(
            printed.lines,
            [
                "nodes size 2.5",
                "nodes color #E15555",
                "nodes hover diameter 4",
                "nodes hover color #FAC882",
                "nodes selection diameter 6",
                "nodes selection color #FAFAFA",
                "nodes ghost color #DF545440",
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
    fn nodes_shapes_the_hover_and_selection_rings() {
        // The bare form of each ring prints the pair that reproduces it.
        assert_eq!(
            run("nodes", &["hover"]).unwrap().lines,
            ["nodes hover diameter 4", "nodes hover color #FAC882"]
        );
        assert_eq!(
            run("nodes", &["selection"]).unwrap().lines,
            [
                "nodes selection diameter 6",
                "nodes selection color #FAFAFA"
            ]
        );

        // A diameter reaches the display, in points, and is echoed as the line that set it.
        let hover = run("nodes", &["hover", "diameter", "12.34"]).unwrap();
        assert_eq!(hover.lines, ["nodes hover diameter 12.3"]);
        let display = nodes_of(hover);
        assert_eq!(display.hover_diameter(), 12.3);
        // ... and it leaves both the marker and the other ring alone.
        assert_eq!(display.size(), NODE_SIZE_DEFAULT);
        assert_eq!(display.selection_diameter(), 6.0);

        // `0` is legal: no ring band is drawn. Out-of-range values are pulled into the
        // range.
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
    fn nodes_shape_the_ghost_marker() {
        // The ghost marker the node tool previews: its one line prints on its own, in the
        // translucent red it is drawn with...
        assert_eq!(
            run("nodes", &["ghost"]).unwrap().lines,
            ["nodes ghost color #DF545440"]
        );

        // ... and a colour - alpha included - reaches the display, echoed as it was given.
        let ghost = run("nodes", &["ghost", "color", "#10203080"]).unwrap();
        assert_eq!(ghost.lines, ["nodes ghost color #10203080"]);
        let ghost = nodes_of(ghost);
        assert_eq!(
            ghost.ghost_color(),
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(ghost.ghost_color().a(), 0x80);
        assert!(matches!(
            only_effect(run("nodes", &["ghost", "color", "#10203080"]).unwrap()),
            Effect::Nodes(_)
        ));

        // The legacy opacity form is gone: the alpha is part of the colour now.
        assert!(run("nodes", &["ghost", "opacity", "0.3"]).is_err());
        // A malformed colour is refused, not silently dropped.
        let error = run("nodes", &["ghost", "color", "ghostly"]).unwrap_err();
        assert!(error.to_string().contains("#rrggbbaa"), "{error}");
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
            // A ring needs an attribute, and the attribute needs its value.
            vec!["hover", "nonsense"],
            vec!["hover", "diameter"],
            vec!["hover", "diameter", "big"],
            vec!["hover", "diameter", "4", "extra"],
            vec!["hover", "color", "grey"],
            vec!["selection", "nonsense"],
            vec!["selection", "color"],
            vec!["selection", "diameter", "4", "extra"],
            // The ghost has one attribute, and it needs its value.
            vec!["ghost", "size", "1"],
            vec!["ghost", "opacity", "0.5"],
            vec!["ghost", "color"],
            vec!["ghost", "color", "ghostly"],
            vec!["ghost", "color", "#10203080", "extra"],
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
                "grid color minor #64646459",
                "grid color major #5A5A5A99",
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
        assert_eq!(
            outcome.lines,
            [
                "snap grid off",
                "snap node off",
                "snap node radius 12",
                "snap middle off",
                "snap beam off",
                "snap tangent off",
                "snap ortho off"
            ]
        );
        assert!(outcome.effects.is_empty(), "printing must change nothing");

        // Naming a target without an action only asks for its state - the whole state, so
        // one line of the read-out is never taken for the whole of it.
        for target in ["grid", "node", "middle", "beam", "tangent", "ortho"] {
            let asked = run("snap", &[target]).unwrap();
            assert_eq!(asked.lines.len(), 7, "{target}");
            assert!(asked.effects.is_empty(), "{target}");
        }
    }

    #[test]
    fn snap_turns_the_grid_snapping_mode_on_and_off() {
        let on = run("snap", &["grid", "on"]).unwrap();
        assert_eq!(
            on.lines,
            [
                "snap grid on",
                "snap node off",
                "snap node radius 12",
                "snap middle off",
                "snap beam off",
                "snap tangent off",
                "snap ortho off"
            ]
        );
        assert!(snap_of(on).grid);

        let off = run("snap", &["grid", "off"]).unwrap();
        assert!(!snap_of(off).grid);

        // The mode starts switched off, so a `toggle` - the line the status bar
        // icon queues - turns it on.
        assert!(!SnapSettings::default().grid);
        assert!(snap_of(run("snap", &["grid", "toggle"]).unwrap()).grid);
    }

    #[test]
    fn snap_turns_the_node_snapping_mode_on_and_off() {
        // The second status bar icon queues `snap node toggle`.
        assert!(!SnapSettings::default().node);
        let toggled = snap_of(run("snap", &["node", "toggle"]).unwrap());
        assert!(toggled.node);
        // ... and it leaves the grid mode alone.
        assert!(!toggled.grid);

        assert!(snap_of(run("snap", &["node", "on"]).unwrap()).node);
        assert!(!snap_of(run("snap", &["node", "off"]).unwrap()).node);
    }

    #[test]
    fn snap_turns_the_middle_snapping_mode_on_and_off() {
        // The second icon from the left queues `snap middle toggle`.
        assert!(!SnapSettings::default().middle);
        let toggled = snap_of(run("snap", &["middle", "toggle"]).unwrap());
        assert!(toggled.middle);
        // ... and it leaves the other modes alone.
        assert!(!toggled.grid);
        assert!(!toggled.node);
        assert!(!toggled.beam);
        assert!(!toggled.tangent);
        assert!(!toggled.ortho);

        let on = run("snap", &["middle", "on"]).unwrap();
        assert_eq!(on.lines[3], "snap middle on");
        assert!(snap_of(on).middle);
        let off = run("snap", &["middle", "off"]).unwrap();
        assert_eq!(off.lines[3], "snap middle off");
        assert!(!snap_of(off).middle);
    }

    #[test]
    fn snap_turns_the_beam_snapping_mode_on_and_off() {
        // The third icon from the left queues `snap beam toggle`.
        assert!(!SnapSettings::default().beam);
        let toggled = snap_of(run("snap", &["beam", "toggle"]).unwrap());
        assert!(toggled.beam);
        // ... and it leaves the other modes alone.
        assert!(!toggled.grid);
        assert!(!toggled.node);
        assert!(!toggled.middle);
        assert!(!toggled.tangent);
        assert!(!toggled.ortho);

        let on = run("snap", &["beam", "on"]).unwrap();
        assert_eq!(on.lines[4], "snap beam on");
        assert!(snap_of(on).beam);
        let off = run("snap", &["beam", "off"]).unwrap();
        assert_eq!(off.lines[4], "snap beam off");
        assert!(!snap_of(off).beam);
    }

    #[test]
    fn snap_turns_the_tangent_snapping_mode_on_and_off() {
        // The icon right of the beam-snap one queues `snap tangent toggle`.
        assert!(!SnapSettings::default().tangent);
        let toggled = snap_of(run("snap", &["tangent", "toggle"]).unwrap());
        assert!(toggled.tangent);
        // ... and it leaves the other modes alone.
        assert!(!toggled.grid);
        assert!(!toggled.node);
        assert!(!toggled.middle);
        assert!(!toggled.beam);
        assert!(!toggled.ortho);

        let on = run("snap", &["tangent", "on"]).unwrap();
        assert_eq!(on.lines[5], "snap tangent on");
        assert!(snap_of(on).tangent);
        let off = run("snap", &["tangent", "off"]).unwrap();
        assert_eq!(off.lines[5], "snap tangent off");
        assert!(!snap_of(off).tangent);
    }

    #[test]
    fn snap_turns_the_ortho_lock_on_and_off() {
        // The outermost icon of the group queues `snap ortho toggle`.
        assert!(!SnapSettings::default().ortho);
        let toggled = snap_of(run("snap", &["ortho", "toggle"]).unwrap());
        assert!(toggled.ortho);
        // ... and it leaves the snapping modes alone.
        assert!(!toggled.grid);
        assert!(!toggled.node);
        assert!(!toggled.middle);
        assert!(!toggled.beam);
        assert!(!toggled.tangent);

        let on = run("snap", &["ortho", "on"]).unwrap();
        assert_eq!(on.lines[6], "snap ortho on");
        assert!(snap_of(on).ortho);
        let off = run("snap", &["ortho", "off"]).unwrap();
        assert_eq!(off.lines[6], "snap ortho off");
        assert!(!snap_of(off).ortho);
    }

    #[test]
    fn snap_sets_the_node_capture_radius_in_points() {
        let set = snap_of(run("snap", &["node", "radius", "24"]).unwrap());
        assert!((set.radius - 24.0).abs() < f32::EPSILON);
        // Setting the radius does not switch the mode.
        assert!(!set.node);

        // Out of range values are clamped into the allowed band, and the line echoes what
        // was stored, so it reproduces the same state.
        let small = run("snap", &["node", "radius", "0.1"]).unwrap();
        assert!((snap_of(small).radius - SNAP_RADIUS_MIN).abs() < f32::EPSILON);
        let big = run("snap", &["node", "radius", "999"]).unwrap();
        assert_eq!(big.lines[2], "snap node radius 60");
        assert!((snap_of(big).radius - SNAP_RADIUS_MAX).abs() < f32::EPSILON);

        // A fraction keeps a tenth, which is the precision the reference documents.
        let rounded = run("snap", &["node", "radius", "12.34"]).unwrap();
        assert_eq!(rounded.lines[2], "snap node radius 12.3");
    }

    #[test]
    fn snap_rejects_bad_arguments() {
        for args in [
            vec!["object"],
            vec!["grid", "sideways"],
            vec!["grid", "on", "extra"],
            vec!["grid", "radius", "12"],
            vec!["on"],
            // The node mode has a `radius` sub-command, and nothing else.
            vec!["node", "radius"],
            vec!["node", "radius", "12", "extra"],
            vec!["node", "radius", "wide"],
            vec!["node", "sideways"],
            // The middle snapping is a mode and nothing else: no radius, no extra argument.
            vec!["middle", "radius", "12"],
            vec!["middle", "on", "extra"],
            vec!["middle", "sideways"],
            // The tangent snapping is a mode and nothing else either.
            vec!["tangent", "radius", "12"],
            vec!["tangent", "on", "extra"],
            vec!["tangent", "sideways"],
            // The ortho lock is a mode and nothing else: no radius, no extra argument.
            vec!["ortho", "radius", "12"],
            vec!["ortho", "on", "extra"],
            vec!["ortho", "sideways"],
        ] {
            assert!(run("snap", &args).is_err(), "accepted {args:?}");
        }
        // A radius that is not a number names what was expected.
        let error = run("snap", &["node", "radius", "wide"]).unwrap_err();
        assert!(error.to_string().contains("a radius in points"), "{error}");
    }

    /// The input mode an outcome applies.
    fn input_of(outcome: CommandOutcome) -> InputMode {
        match only_effect(outcome) {
            Effect::InputMode(mode) => mode,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// Runs `input` against a snapshot in `mode`, so its bare form can print it.
    fn run_input(mode: InputMode, args: &[&str]) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            input: mode,
            ..context_of(&registry, &model)
        };
        let spec = registry.find("input").expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
    }

    #[test]
    fn input_prints_its_mode_and_sets_it() {
        // The bare form prints the line that reproduces the mode the session is in.
        for mode in InputMode::ALL {
            let printed = run_input(mode, &[]).unwrap();
            assert_eq!(printed.lines, [format!("input {}", mode.token())]);
            assert!(printed.effects.is_empty(), "printing must change nothing");
        }
        // Every mode has its line, and the line carries the mode it sets.
        for (word, mode, line) in [
            ("auto", InputMode::Auto, "input auto"),
            ("polar", InputMode::Polar, "input polar"),
            ("relative", InputMode::Relative, "input relative"),
            ("absolute", InputMode::Absolute, "input absolute"),
        ] {
            let outcome = run("input", &[word]).unwrap();
            assert_eq!(outcome.lines, [line]);
            assert_eq!(input_of(outcome), mode);
        }
        // The word is read the way every other command reads it: ignoring case.
        assert_eq!(
            input_of(run("input", &["POLAR"]).unwrap()),
            InputMode::Polar
        );
        // The default mode is Auto, which follows the geometry that aimed the move.
        assert_eq!(InputMode::default(), InputMode::Auto);
        // The keys of a move name the same three manual modes.
        for (character, mode) in [
            ('!', InputMode::Polar),
            ('@', InputMode::Relative),
            ('#', InputMode::Absolute),
        ] {
            assert_eq!(InputMode::from_key(character), Some(mode));
        }
        assert_eq!(InputMode::from_key('a'), None);
    }

    #[test]
    fn input_rejects_bad_arguments() {
        for args in [vec!["cartesian"], vec!["polar", "extra"], vec!["!"]] {
            assert!(run("input", &args).is_err(), "accepted {args:?}");
        }
        let error = run("input", &["cartesian"]).unwrap_err();
        assert!(error.to_string().contains(INPUT_USAGE), "{error}");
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
                "menu background #1B1B1FD9",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn menu_sets_the_background_colour_with_its_alpha() {
        let set = run("menu", &["background", "#10203080"]).unwrap();
        assert_eq!(
            set.lines,
            [
                "menu background #10203080",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );
        let settings = menu_of(set);
        assert_eq!(
            settings.background,
            Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80)
        );
        assert_eq!(settings.background.a(), 0x80);

        // A six-digit colour is an opaque menu; the legacy opacity argument is gone.
        let opaque = run("menu", &["background", "#102030"]).unwrap();
        assert_eq!(opaque.lines[0], "menu background #102030");
        assert!(menu_of(opaque).background.is_opaque());
        assert!(run("menu", &["background", "#102030", "0.5"]).is_err());
    }

    #[test]
    fn menu_sets_the_text_colour_and_size() {
        let text = run("menu", &["text", "#F0E0D0"]).unwrap();
        assert_eq!(
            text.lines,
            [
                "menu background #1B1B1FD9",
                "menu text #F0E0D0",
                "menu font size 13"
            ]
        );
        assert_eq!(menu_of(text).text, Color32::from_rgb(0xF0, 0xE0, 0xD0));
        // The text colour carries its own alpha factor as well.
        let faded = run("menu", &["text", "#10203080"]).unwrap();
        assert_eq!(faded.lines[1], "menu text #10203080");
        assert_eq!(menu_of(faded).text.a(), 0x80);

        let sized = run("menu", &["font", "size", "20"]).unwrap();
        assert_eq!(
            sized.lines,
            [
                "menu background #1B1B1FD9",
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
        assert_eq!(reset.lines[1], "menu background #1B1B1FD9");
        assert_eq!(reset.lines[3], "menu font size 13");
    }

    #[test]
    fn menu_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["background"],
            vec!["background", "grey"],
            vec!["background", "#102030", "0.5"],
            vec!["background", "#102030", "0.5", "extra"],
            vec!["background", "#12"],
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
        // A bad colour names the syntax it accepts.
        let error = run("menu", &["background", "grey"]).unwrap_err();
        assert!(error.to_string().contains("#rrggbb"), "{error}");
    }

    #[test]
    fn units_prints_the_current_display_units() {
        let outcome = run("units", &[]).unwrap();
        assert_eq!(
            outcome.lines,
            ["units length m", "units angle deg", "units force kN"]
        );
        // The print form changes nothing.
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn units_sets_each_family_and_prints_the_result() {
        let length = units_of(run("units", &["length", "MM"]).unwrap());
        assert_eq!(length.length, LengthUnit::Millimeter);
        assert_eq!(length.angle, AngleUnit::Degree);
        assert_eq!(length.force, ForceUnit::KiloNewton);

        let angle = units_of(run("units", &["angle", "deg"]).unwrap());
        assert_eq!(angle.angle, AngleUnit::Degree);
        assert_eq!(angle.length, LengthUnit::Meter);

        let force = units_of(run("units", &["force", "daN"]).unwrap());
        assert_eq!(force.force, ForceUnit::DecaNewton);
        assert_eq!(force.angle, AngleUnit::Degree);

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

    /// The shortcuts an outcome applies.
    fn shortcuts_of(outcome: CommandOutcome) -> ShortcutBindings {
        match only_effect(outcome) {
            Effect::Shortcuts(bindings) => bindings,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The canonical lines of the default shortcut mapping, in table order.
    fn default_mapping() -> Vec<String> {
        ShortcutAction::ALL
            .into_iter()
            .map(|action| {
                format!(
                    "shortcut set {} {}",
                    action.id(),
                    action.default_chord().to_text()
                )
            })
            .collect()
    }

    #[test]
    fn shortcut_prints_the_mapping_as_canonical_lines() {
        let outcome = run("shortcut", &[]).unwrap();

        // The lines the console prints are the ones that reproduce the mapping.
        assert_eq!(outcome.lines, default_mapping());
        assert_eq!(outcome.lines.len(), ShortcutAction::COUNT);
        assert!(outcome.effects.is_empty(), "printing changes nothing");
    }

    #[test]
    fn shortcut_sets_a_key_and_prints_the_new_mapping() {
        let outcome = run("shortcut", &["set", "toggle-ortho", "ctrl+f9"]).unwrap();

        // The chord is printed in its one canonical spelling, in the whole mapping ...
        let lines = outcome.lines.clone();
        let bindings = shortcuts_of(outcome);
        assert_eq!(
            bindings.chord(ShortcutAction::ToggleOrtho),
            ShortcutChord::parse("Ctrl+F9").unwrap()
        );
        // ... and the effect carries the new table.
        assert_eq!(lines, crate::command::shortcut_commands(bindings));
        assert!(
            lines.contains(&"shortcut set toggle-ortho Ctrl+F9".to_owned()),
            "{lines:?}"
        );
    }

    #[test]
    fn shortcut_reset_puts_one_action_or_all_of_them_back() {
        let rebound = ShortcutBindings::defaults()
            .with(
                ShortcutAction::ToggleOrtho,
                ShortcutChord::parse("Ctrl+F9").unwrap(),
            )
            .expect("the chord is free");

        let one = run_with_shortcuts("shortcut", &["reset", "toggle-ortho"], rebound).unwrap();
        assert_eq!(one.lines, default_mapping());
        assert_eq!(shortcuts_of(one), ShortcutBindings::defaults());

        let all = run_with_shortcuts("shortcut", &["reset"], rebound).unwrap();
        assert_eq!(shortcuts_of(all), ShortcutBindings::defaults());
    }

    #[test]
    fn shortcut_opens_the_dialog() {
        let outcome = run("shortcut", &["dialog"]).unwrap();
        assert_eq!(only_effect(outcome), Effect::OpenShortcutsDialog);
    }

    #[test]
    fn shortcut_rejects_bad_arguments() {
        for args in [
            vec!["set"],
            vec!["set", "toggle-ortho"],
            vec!["set", "make-coffee", "F9"],
            vec!["set", "toggle-ortho", "Hyper+F9"],
            vec!["set", "toggle-ortho", "F9", "extra"],
            vec!["reset", "a", "b"],
            vec!["dialog", "now"],
            vec!["nonsense"],
        ] {
            assert!(run("shortcut", &args).is_err(), "accepted {args:?}");
        }
        // A bad action names what to type ...
        let error = run("shortcut", &["set", "make-coffee", "F9"]).unwrap_err();
        assert!(error.to_string().contains("shortcut action id"), "{error}");
        // ... and a bad chord says what one looks like.
        let error = run("shortcut", &["set", "toggle-ortho", "Hyper+F9"]).unwrap_err();
        assert!(error.to_string().contains("Ctrl+S"), "{error}");
    }

    /// A selection of the given node and beam ids.
    fn selected_objects(nodes: &[u64], beams: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            nodes.iter().copied().map(NodeId::new).collect(),
            beams.iter().copied().map(BeamId::new).collect(),
        );
        selection
    }

    /// Runs `delete` against `model`, with `nodes` and `beams` selected.
    fn run_delete(
        model: &Model,
        nodes: &[u64],
        beams: &[u64],
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            selection: selected_objects(nodes, beams),
            ..context_of(&registry, model)
        };
        (registry.find("delete").expect("registered").run)(&context, &[])
    }

    /// The model change the `index`th effect of `outcome` carries.
    fn model_edit(outcome: &CommandOutcome, index: usize) -> &ModelEdit {
        match &outcome.effects[index] {
            Effect::Model { edit, .. } => edit,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    #[test]
    fn delete_removes_every_selected_object_one_change_at_a_time() {
        let model = model_with_a_beam();
        // Node 1 is an end of beam 1, and both are selected: the beam goes first, so the
        // node's own change never names a beam that is already gone.
        let outcome = run_delete(&model, &[1], &[1]).unwrap();

        assert_eq!(outcome.lines, ["beam 1 deleted", "node 1 deleted"]);
        assert_eq!(outcome.effects.len(), 2, "one change per object");
        assert!(matches!(model_edit(&outcome, 0), ModelEdit::RemoveBeam(_)));

        let ModelEdit::Batch(edits) = model_edit(&outcome, 1) else {
            panic!("the node did not travel as a batch");
        };
        // The only beam that node carried was deleted by the first change.
        assert_eq!(edits.len(), 1);
        assert!(matches!(edits.first(), Some(ModelEdit::Remove(_))));
    }

    #[test]
    fn delete_takes_the_members_of_a_node_that_are_not_selected_with_it() {
        let model = model_with_a_beam();
        let outcome = run_delete(&model, &[2], &[]).unwrap();

        assert_eq!(outcome.lines, ["node 2 deleted with 1 beam"]);
        let ModelEdit::Batch(edits) = model_edit(&outcome, 0) else {
            panic!("the node did not travel as a batch");
        };
        // The beam comes with the node, so one `undo` puts both back.
        assert!(matches!(edits.first(), Some(ModelEdit::RemoveBeam(_))));
        assert!(matches!(edits.last(), Some(ModelEdit::Remove(_))));
    }

    #[test]
    fn delete_says_so_while_nothing_is_selected() {
        let outcome = run_delete(&Model::default(), &[], &[]).unwrap();

        assert_eq!(outcome.lines, [NO_SELECTION_TO_DELETE]);
        assert!(outcome.effects.is_empty(), "nothing is deleted");
    }

    #[test]
    fn delete_rejects_arguments() {
        assert!(run("delete", &["now"]).is_err());
        // A bare line with nothing selected is not an error - it says so and changes nothing.
        assert!(run("delete", &[]).unwrap().effects.is_empty());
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

        // With a selection the bare form arms the graphical move's origin pick - the menu item
        // queues exactly this line.
        let outcome = run_with_selection("model", &["node", "move"], &model, &[1, 2]).unwrap();
        assert_eq!(outcome.lines, [SELECT_MOVE_ORIGIN]);
        assert_eq!(only_effect(outcome), Effect::ArmMoveOrigin);
    }

    /// A model holding nodes 1 and 2 and the beam that joins them.
    fn model_with_a_beam() -> Model {
        let mut model = model_with_two_nodes();
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(1),
                NodeId::new(1),
                NodeId::new(2),
            )))
            .expect("both ends exist");
        model
    }

    /// Runs `model` with `args` against `model` and a beam visibility of `visibility`.
    fn run_with_visibility(
        args: &[&str],
        model: &Model,
        visibility: BeamVisibility,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            beam_visibility: visibility,
            ..context_of(&registry, model)
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (registry.find("model").expect("command is registered").run)(&context, &args)
    }

    #[test]
    fn model_beam_line_and_profile_show_or_hide_one_drawing_of_a_member() {
        let model = model_with_a_beam();

        // Hiding one drawing prints the canonical line and queues the view effect.
        let outcome = run_with_visibility(
            &["beam", "line", "1", "off"],
            &model,
            BeamVisibility::default(),
        )
        .unwrap();
        assert_eq!(outcome.lines, ["model beam line 1 off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::BeamShown {
                beam: BeamId::new(1),
                part: BeamPart::Line,
                shown: false,
            }
        );

        // The bare form reads the state as it stands and queues nothing - a beam whose group
        // names no section still answers for its profile: the flag is simply held.
        let outcome =
            run_with_visibility(&["beam", "profile", "1"], &model, BeamVisibility::default())
                .unwrap();
        assert_eq!(outcome.lines, ["model beam profile 1 on"]);
        assert!(outcome.effects.is_empty());

        // `toggle` flips the state the view holds, of that part only.
        let mut hidden = BeamVisibility::default();
        hidden.set(BeamPart::Profile, BeamId::new(1), false);
        let outcome =
            run_with_visibility(&["beam", "profile", "1", "toggle"], &model, hidden.clone())
                .unwrap();
        assert_eq!(outcome.lines, ["model beam profile 1 on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::BeamShown {
                beam: BeamId::new(1),
                part: BeamPart::Profile,
                shown: true,
            }
        );
        // The line was never hidden, so its own toggle hides it.
        let outcome =
            run_with_visibility(&["beam", "line", "1", "toggle"], &model, hidden).unwrap();
        assert_eq!(outcome.lines, ["model beam line 1 off"]);
    }

    #[test]
    fn model_beam_line_and_profile_refuse_what_they_cannot_name() {
        let model = model_with_a_beam();
        let error = run_with_visibility(
            &["beam", "line", "9", "off"],
            &model,
            BeamVisibility::default(),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing beam"),
            "{error}"
        );
        for args in [
            vec!["beam", "line"],
            vec!["beam", "line", "1", "maybe"],
            vec!["beam", "line", "1", "on", "extra"],
            vec!["beam", "profile"],
            vec!["beam", "profile", "1", "maybe"],
        ] {
            assert!(
                run_with_visibility(&args, &model, BeamVisibility::default()).is_err(),
                "accepted {args:?}"
            );
        }
    }

    #[test]
    fn model_beam_add_connects_two_existing_nodes() {
        let model = model_with_two_nodes();
        let outcome = run_with_model("model", &["beam", "add", "1", "2"], &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["beam 1 added between node 1 and node 2 in group 1"]
        );
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "beam 1 added between node 1 and node 2 in group 1");
        let ModelEdit::Batch(edits) = edit else {
            panic!("`add` did not send a batch");
        };
        let [ModelEdit::AddBeam(beam)] = edits.as_slice() else {
            panic!("`add` did not add a beam: {edits:?}");
        };
        assert_eq!(beam.start, NodeId::new(1));
        assert_eq!(beam.end, NodeId::new(2));
        assert_eq!(beam.orientation, 0.0);
    }

    #[test]
    fn model_add_cuts_the_member_a_node_lands_inside() {
        // A member between nodes 1 `(1, 2, 0)` and 2 `(-1, 0, 2)`, turned a little.
        let mut model = model_with_a_beam();
        let before = model
            .beam(BeamId::new(1))
            .expect("the fixture holds it")
            .clone();
        model
            .apply(&ModelEdit::UpdateBeam {
                before: before.clone(),
                after: before.with_orientation(0.5),
            })
            .unwrap();

        // Its middle is `(0, 1, 1)`: a node created there is inserted into the member.
        let outcome = run_with_model("model", &["node", "add", "0", "1", "1"], &model)
            .expect("three numbers");
        assert_eq!(
            outcome.lines,
            [
                "node 3 added at (0, 1, 1)",
                "beam 1 split into beams 2 and 3"
            ]
        );
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "node 3 added at (0, 1, 1)");

        let ModelEdit::Batch(edits) = &edit else {
            panic!("the node and the two halves travel together: {edit:?}");
        };
        let [
            ModelEdit::Add(node),
            ModelEdit::RemoveBeam(old),
            ModelEdit::AddBeam(first),
            ModelEdit::AddBeam(second),
        ] = edits.as_slice()
        else {
            panic!("unexpected batch {edits:?}");
        };
        assert_eq!(node.id, NodeId::new(3));
        assert_eq!(old.id, BeamId::new(1));
        // The two halves are the member: start -> the new node -> end, same orientation.
        assert_eq!(first.id, BeamId::new(2));
        assert_eq!((first.start, first.end), (NodeId::new(1), NodeId::new(3)));
        assert_eq!(second.id, BeamId::new(3));
        assert_eq!((second.start, second.end), (NodeId::new(3), NodeId::new(2)));
        assert_eq!(first.orientation, 0.5);
        assert_eq!(second.orientation, 0.5);

        // The batch applies as one change, and its inverse puts the member back exactly.
        model.apply(&edit).expect("the ids are free");
        assert_eq!(model.beam(BeamId::new(1)), None);
        assert_eq!(model.nodes().count(), 3);
        assert_eq!(model.beams().count(), 2);
        model.apply(&edit.inverted()).expect("the inverse applies");
        let restored = model.beam(BeamId::new(1)).expect("the member is back");
        assert_eq!(
            (restored.start, restored.end),
            (NodeId::new(1), NodeId::new(2))
        );
        assert_eq!(model.beams().count(), 1);
        assert_eq!(model.node(NodeId::new(3)), None);
    }

    #[test]
    fn model_add_leaves_a_member_alone_when_the_node_is_off_it() {
        let model = model_with_a_beam();
        // Off the line, and on line but past an end: neither is a cut.
        for point in [["0", "2", "1"], ["3", "5", "0"], ["2", "3", "-1"]] {
            let outcome = run_with_model(
                "model",
                &["node", "add", point[0], point[1], point[2]],
                &model,
            )
            .expect("three numbers");
            assert_eq!(outcome.lines.len(), 1, "{point:?}: {:?}", outcome.lines);
            let (edit, _) = model_change(outcome);
            assert!(
                matches!(edit, ModelEdit::Add(_)),
                "{point:?} cut a member: {edit:?}"
            );
        }
    }

    #[test]
    fn model_beam_add_cuts_the_member_an_end_lands_inside() {
        let model = model_with_a_beam();
        // A member drawn from the middle of beam 1 to a free point: the end inside beam 1 gets
        // the node it needs *and* cuts the member in two, in the same batch.
        let outcome = run_with_model(
            "model",
            &["beam", "add", "0", "1", "1", "5", "5", "0"],
            &model,
        )
        .expect("six numbers");
        assert_eq!(
            outcome.lines,
            [
                "node 3 added at (0, 1, 1)",
                "node 4 added at (5, 5, 0)",
                "beam 1 split into beams 2 and 3",
                "beam 4 added between node 3 and node 4 in group 1"
            ]
        );
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "beam 4 added between node 3 and node 4 in group 1");

        // The batch applies in order: the cut member and the new one are all there.
        let mut model = model;
        model.apply(&edit).expect("the batch applies");
        assert_eq!(model.beams().count(), 3);
        assert_eq!(model.beam(BeamId::new(1)), None);
        let drawn = model.beam(BeamId::new(4)).expect("the new member");
        assert_eq!((drawn.start, drawn.end), (NodeId::new(3), NodeId::new(4)));
        let half = model.beam(BeamId::new(2)).expect("the first half");
        assert_eq!((half.start, half.end), (NodeId::new(1), NodeId::new(3)));
    }

    #[test]
    fn model_beam_split_cuts_the_member_a_distance_from_its_start() {
        let model = model_with_a_beam();
        let start = model.node(NodeId::new(1)).expect("the start").position;
        let end = model.node(NodeId::new(2)).expect("the end").position;
        let axis = (end - start) / (end - start).length();

        let outcome = run_with_model("model", &["beam", "split", "1", "1"], &model).unwrap();
        // The node the cut creates is announced first, then the cut itself.
        assert_eq!(outcome.lines.len(), 2, "{:?}", outcome.lines);
        assert_eq!(outcome.lines[1], "beam 1 split into beams 2 and 3");
        let lines = outcome.lines.clone();
        let (edit, label) = model_change(outcome);
        assert_eq!(label, lines[0], "the label is the line of the node");
        assert_eq!(
            label,
            format!(
                "node 3 added at {}",
                format_position(LengthUnit::Meter, start + axis)
            )
        );

        // The node comes first, then the removed member and its two halves - one batch, one undo.
        let ModelEdit::Batch(edits) = &edit else {
            panic!("`split` did not send a batch: {edit:?}");
        };
        assert_eq!(edits.len(), 4, "{edits:?}");
        let ModelEdit::Add(node) = &edits[0] else {
            panic!("the node does not come first: {edits:?}");
        };
        assert_eq!(node.id, NodeId::new(3));
        assert!(
            (node.position - (start + axis)).length() < 1e-9,
            "{:?}",
            node.position
        );

        // The batch applies, and puts a member of each half where the single one was.
        let mut model = model;
        model.apply(&edit).expect("the ids are free");
        assert_eq!(model.beam(BeamId::new(1)), None);
        assert_eq!(model.beams().count(), 2);
        let first = model.beam(BeamId::new(2)).expect("the first half");
        assert_eq!((first.start, first.end), (NodeId::new(1), NodeId::new(3)));
        let second = model.beam(BeamId::new(3)).expect("the second half");
        assert_eq!((second.start, second.end), (NodeId::new(3), NodeId::new(2)));
        // ... and its inverse puts the single member back.
        model.apply(&edit.inverted()).expect("the inverse applies");
        assert!(model.beam(BeamId::new(1)).is_some());
        assert_eq!(model.beams().count(), 1);
    }

    #[test]
    fn model_beam_split_refuses_a_distance_outside_the_member() {
        let model = model_with_a_beam();
        // The member is about 3.46 m long: behind its start or past its end is no place to cut.
        for distance in ["-1", "4", "99"] {
            let error =
                run_with_model("model", &["beam", "split", "1", distance], &model).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("a distance between 0 and the length of the beam"),
                "{distance}: {error}"
            );
        }
        for distance in ["far", ""] {
            let error =
                run_with_model("model", &["beam", "split", "1", distance], &model).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("a distance in the project length unit"),
                "{distance}: {error}"
            );
        }
        // A beam the model does not hold, and a form that names no distance at all.
        let error = run_with_model("model", &["beam", "split", "9", "1"], &model).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing beam"),
            "{error}"
        );
        assert!(run_with_model("model", &["beam", "split", "1"], &model).is_err());
    }

    #[test]
    fn model_beam_split_on_an_end_is_the_node_that_is_already_there() {
        let model = model_with_a_beam();
        // The start and the end of the member are nodes: nothing is created, and the line names
        // the node the next operation can use.
        let start = run_with_model("model", &["beam", "split", "1", "0"], &model).unwrap();
        assert_eq!(start.lines, ["beam 1 starts on node 1"]);
        assert!(start.effects.is_empty(), "an end creates nothing");
        let end = run_with_model("model", &["beam", "split", "1", "3.4641016"], &model).unwrap();
        assert_eq!(end.lines, ["beam 1 ends on node 2"]);
        assert!(end.effects.is_empty(), "an end cuts nothing");
    }

    #[test]
    fn model_beam_add_gives_a_free_end_the_node_it_needs() {
        let model = model_with_a_node();
        // One end lands on node 1, the other on nothing: the command creates that node, so
        // the beam is attached at both ends.
        let outcome = run_with_model(
            "model",
            &["beam", "add", "1", "2", "0", "4", "2", "0"],
            &model,
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            [
                "node 2 added at (4, 2, 0)",
                "beam 1 added between node 1 and node 2 in group 1"
            ]
        );
        let (edit, _) = model_change(outcome);
        let ModelEdit::Batch(edits) = edit else {
            panic!("the nodes and the beam travel together");
        };
        // The nodes come first, so applying the batch in order attaches the beam to them.
        assert!(matches!(edits.first(), Some(ModelEdit::Add(_))));
        assert!(matches!(edits.last(), Some(ModelEdit::AddBeam(_))));
    }

    #[test]
    fn model_beam_add_refuses_a_missing_node_and_a_loop() {
        let model = model_with_a_node();
        let error = run_with_model("model", &["beam", "add", "1", "7"], &model).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing node"),
            "{error}"
        );
        let error = run_with_model("model", &["beam", "add", "1", "1"], &model).unwrap_err();
        assert!(error.to_string().contains("two different ends"), "{error}");
    }

    #[test]
    fn model_beam_orientation_turns_a_beam_or_opens_the_dialog() {
        let model = model_with_a_beam();
        let outcome =
            run_with_model("model", &["beam", "orientation", "1", "0.5"], &model).unwrap();
        assert_eq!(outcome.lines, ["beam 1 turned to 0.5 deg"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateBeam { before, after } = edit else {
            panic!("`orientation` did not update a beam");
        };
        // The angle is typed in the project angle unit (`deg` by default) and the model
        // keeps radians, so `0.5` is stored as half a degree.
        assert_eq!(before.orientation, 0.0);
        assert!((after.orientation - 0.5_f64.to_radians()).abs() < 1e-12);

        // The bare form needs a beam selection; with one it opens the dialog.
        let error = run_with_model("model", &["beam", "orientation"], &model).unwrap_err();
        assert!(
            error.to_string().contains(NO_SELECTION_TO_ORIENT),
            "{error}"
        );
    }

    #[test]
    fn model_beam_delete_leaves_its_nodes_and_lists_the_beams() {
        let model = model_with_a_beam();
        assert_eq!(
            run_with_model("model", &["beam", "list"], &model)
                .unwrap()
                .lines,
            ["beam 1 node 1 -> node 2, orientation 0 deg, group 1 (Default)"]
        );
        let outcome = run_with_model("model", &["beam", "delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["beam 1 deleted"]);
        let (edit, _) = model_change(outcome);
        assert!(matches!(edit, ModelEdit::RemoveBeam(_)));
    }

    #[test]
    fn model_group_list_prints_the_groups_and_their_members() {
        // A fresh model holds the one default group and no member.
        assert_eq!(
            run("model", &["group"]).unwrap().lines,
            ["group 1 Default #FAFAFA, 0 beams, no section, no material"]
        );
        assert_eq!(
            run("model", &["group", "list"]).unwrap().lines,
            ["group 1 Default #FAFAFA, 0 beams, no section, no material"]
        );
        // A model with a member counts it, and a second group lists beside the first.
        let mut model = model_with_a_beam();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        assert_eq!(
            run_with_model("model", &["group", "list"], &model)
                .unwrap()
                .lines,
            [
                "group 1 Default #FAFAFA, 1 beam, no section, no material",
                "group 2 Walls #102030, 0 beams, no section, no material"
            ]
        );
        // Reading the groups changes nothing.
        assert!(
            run_with_model("model", &["group", "list"], &model)
                .unwrap()
                .effects
                .is_empty()
        );
    }

    #[test]
    fn model_group_add_makes_the_name_unique_and_takes_a_colour() {
        let model = Model::default();
        let outcome = run_with_model("model", &["group", "add", "Walls"], &model).unwrap();
        assert_eq!(outcome.lines, ["group 2 added: Walls #FAFAFA"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "group 2 added: Walls #FAFAFA");
        let ModelEdit::AddGroup(group) = edit else {
            panic!("`add` did not add a group: {edit:?}");
        };
        assert_eq!(group.id, GroupId::new(2));
        assert_eq!(group.name, "Walls");
        assert_eq!(group.color, DEFAULT_GROUP_COLOR);
        assert_eq!(group.color, [250, 250, 250, 255]);

        // A name another group already holds gets a number appended instead of being refused - the
        // check the `+` row of the group table relies on.
        let mut taken = model.clone();
        taken
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                DEFAULT_GROUP_COLOR,
            )))
            .expect("the id is free");
        assert_eq!(
            run_with_model("model", &["group", "add", "Walls"], &taken)
                .unwrap()
                .lines,
            ["group 3 added: Walls 2 #FAFAFA"]
        );
        assert_eq!(
            run_with_model("model", &["group", "add", "Default"], &taken)
                .unwrap()
                .lines,
            ["group 3 added: Default 2 #FAFAFA"]
        );

        // The colour is optional and parsed like every other colour.
        let outcome =
            run_with_model("model", &["group", "add", "Roof", "#102030"], &model).unwrap();
        assert_eq!(outcome.lines, ["group 2 added: Roof #102030"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::AddGroup(group) = edit else {
            panic!("`add` did not add a group: {edit:?}");
        };
        assert_eq!(group.color, [0x10, 0x20, 0x30, 255]);
    }

    #[test]
    fn model_group_rename_recolours_and_deletes() {
        // A rename is one change.
        let outcome = run("model", &["group", "rename", "1", "Ground"]).unwrap();
        assert_eq!(outcome.lines, ["group 1 renamed to Ground"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "group 1 renamed to Ground");
        let ModelEdit::UpdateGroup { before, after } = edit else {
            panic!("`rename` did not update a group: {edit:?}");
        };
        assert_eq!(before.name, "Default");
        assert_eq!(after.name, "Ground");
        assert_eq!(after.color, before.color, "a rename never recolours");

        // Renaming to the name the group already holds is not a command.
        let outcome = run("model", &["group", "rename", "1", "Default"]).unwrap();
        assert_eq!(outcome.lines, ["group 1 is already named Default"]);
        assert!(outcome.effects.is_empty());

        // A recolour paints every member of the group at once.
        let outcome = run("model", &["group", "color", "1", "#102030"]).unwrap();
        assert_eq!(outcome.lines, ["group 1 recoloured #102030"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateGroup { before, after } = edit else {
            panic!("`color` did not update a group: {edit:?}");
        };
        assert_eq!(after.color, [0x10, 0x20, 0x30, 255]);
        assert_eq!(before.name, after.name, "a recolour never renames");

        // The colour a group already holds is not a command either.
        let mut painted = Model::default();
        painted
            .apply(&ModelEdit::UpdateGroup {
                before: Group::new(GroupId::new(1), "Default".to_owned(), DEFAULT_GROUP_COLOR),
                after: Group::new(
                    GroupId::new(1),
                    "Default".to_owned(),
                    [0x10, 0x20, 0x30, 255],
                ),
            })
            .expect("the group exists");
        let outcome =
            run_with_model("model", &["group", "color", "1", "#102030"], &painted).unwrap();
        assert_eq!(outcome.lines, ["group 1 is already painted #102030"]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn model_group_delete_keeps_the_last_group_and_one_in_use() {
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        // An empty group goes.
        let outcome = run_with_model("model", &["group", "delete", "2"], &model).unwrap();
        assert_eq!(outcome.lines, ["group 2 deleted"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "group 2 deleted");
        assert!(matches!(edit, ModelEdit::RemoveGroup(_)));
        // The last one stays: a member needs a group to take its colour from.
        let error = run("model", &["group", "delete", "1"]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("the last group cannot be deleted"),
            "{error}"
        );
        // ... and one that holds a member keeps it (the model needs another group first, or the
        // last-group rule answers instead).
        let mut in_use = model_with_a_beam();
        in_use
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                DEFAULT_GROUP_COLOR,
            )))
            .expect("the id is free");
        let error = run_with_model("model", &["group", "delete", "1"], &in_use).unwrap_err();
        assert!(error.to_string().contains("an empty group"), "{error}");
    }

    #[test]
    fn model_beam_group_moves_one_member() {
        let mut model = model_with_a_beam();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        let outcome = run_with_model("model", &["beam", "group", "1", "2"], &model).unwrap();
        assert_eq!(outcome.lines, ["beam 1 moved to group 2 (Walls)"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "beam 1 moved to group 2 (Walls)");
        let ModelEdit::UpdateBeam { before, after } = edit else {
            panic!("`group` did not update a beam: {edit:?}");
        };
        assert_eq!(before.group, GroupId::new(1));
        assert_eq!(after.group, GroupId::new(2));
        assert_eq!(after.start, before.start, "moving a member keeps its ends");

        // A member already in the group is not a command.
        let outcome = run_with_model("model", &["beam", "group", "1", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["beam 1 is already in group 1 (Default)"]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn model_group_refuses_an_empty_name_an_unknown_id_and_a_bad_sub_command() {
        let model = model_with_a_beam();
        // An empty name, a name with a quote and an unreadable colour are refused.
        assert!(run_with_model("model", &["group", "add"], &model).is_err());
        assert!(run_with_model("model", &["group", "add", "  "], &model).is_err());
        assert!(run_with_model("model", &["group", "add", "a\"b"], &model).is_err());
        assert!(run_with_model("model", &["group", "add", "Roof", "green"], &model).is_err());
        assert!(
            run_with_model("model", &["group", "add", "Roof", "#102030", "now"], &model).is_err()
        );
        // Unknown ids and sub-commands.
        for args in [
            vec!["group", "list", "now"],
            vec!["group", "bogus"],
            vec!["group", "rename", "9", "Ground"],
            vec!["group", "color", "9", "#102030"],
            vec!["group", "delete", "9"],
            vec!["beam", "group", "9", "1"],
            vec!["beam", "group", "1", "9"],
            vec!["beam", "group", "1"],
        ] {
            assert!(
                run_with_model("model", &args, &model).is_err(),
                "accepted {args:?}"
            );
        }
        // An unknown group is reported as a value error, not a panic.
        let error =
            run_with_model("model", &["group", "color", "9", "#102030"], &model).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing group"),
            "{error}"
        );
    }

    #[test]
    fn model_group_current_prints_and_sets_the_group_new_members_join() {
        // The bare form prints the line that reproduces the setting.
        assert_eq!(
            run("model", &["group", "current"]).unwrap().lines,
            ["model group current 1"]
        );
        assert!(
            run("model", &["group", "current"])
                .unwrap()
                .effects
                .is_empty(),
            "reading the current group changes nothing"
        );

        // Setting it is one effect and no model change - the history never sees it.
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        let outcome = run_with_model("model", &["group", "current", "2"], &model).unwrap();
        assert_eq!(outcome.lines, ["model group current 2"]);
        let Effect::CurrentGroup(group) = only_effect(outcome) else {
            panic!("setting the current group did not produce its effect");
        };
        assert_eq!(group, GroupId::new(2));

        // Picking the group that already is current queues nothing.
        let mut painted = Model::default();
        assert!(painted.set_current_group(GroupId::new(1)));
        let outcome = run_with_model("model", &["group", "current", "1"], &painted).unwrap();
        assert_eq!(outcome.lines, ["model group current 1"]);
        assert!(outcome.effects.is_empty());

        // An id the model does not hold is a value error, and so is a trailing argument.
        assert!(run_with_model("model", &["group", "current", "9"], &model).is_err());
        assert!(run_with_model("model", &["group", "current", "1", "now"], &model).is_err());
    }

    #[test]
    fn model_beam_add_joins_the_current_group() {
        let mut model = model_with_two_nodes();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        assert!(model.set_current_group(GroupId::new(2)));
        let outcome = run_with_model("model", &["beam", "add", "1", "2"], &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["beam 1 added between node 1 and node 2 in group 2"]
        );
        let (edit, _) = model_change(outcome);
        let ModelEdit::Batch(edits) = edit else {
            panic!("`add` did not send a batch");
        };
        let Some(ModelEdit::AddBeam(beam)) = edits.last() else {
            panic!("`add` did not add a beam: {edits:?}");
        };
        assert_eq!(beam.group, GroupId::new(2), "the member left the pick");
    }

    #[test]
    fn the_effect_of_the_pick_is_what_makes_an_added_member_join_it() {
        // End to end over the two lines the GUI queues: the status bar's pick, applied the way the
        // dispatcher applies it, and then the member the crosshair creates.
        let mut model = model_with_two_nodes();
        model
            .apply(&ModelEdit::AddGroup(Group::new(
                GroupId::new(2),
                "Walls".to_owned(),
                [0x10, 0x20, 0x30, 255],
            )))
            .expect("the id is free");
        let pick = run_with_model("model", &["group", "current", "2"], &model).unwrap();
        let Effect::CurrentGroup(group) = only_effect(pick) else {
            panic!("the pick does not carry its effect");
        };
        assert!(model.set_current_group(group), "the picked group exists");

        let outcome = run_with_model("model", &["beam", "add", "1", "2"], &model).unwrap();
        let (edit, _) = model_change(outcome);
        model.apply(&edit).expect("the batch applies");
        assert_eq!(
            model.beam(BeamId::new(1)).expect("the member exists").group,
            GroupId::new(2),
            "the member did not land in the group the pick made current"
        );
    }

    #[test]
    fn model_beam_tool_arms_the_tool_and_opens_its_tab() {
        let outcome = run("model", &["beam", "tool", "on"]).unwrap();
        assert_eq!(outcome.lines, ["model beam tool on"]);
        // One tool in hand, and the tab of the properties panel the user is about to fill.
        assert!(matches!(outcome.effects[0], Effect::BeamTool(_)));
        assert!(matches!(
            outcome.effects[1],
            Effect::Properties(PropertiesLayout {
                tab: PropertiesTab::Beams,
                visible: true,
                ..
            })
        ));
        // Putting it down only moves the tool.
        let outcome = run("model", &["beam", "tool", "off"]).unwrap();
        assert_eq!(outcome.lines, ["model beam tool off"]);
        assert_eq!(outcome.effects.len(), 1);
    }

    #[test]
    fn model_node_delete_reports_the_beams_it_takes() {
        let model = model_with_a_beam();
        let outcome = run_with_model("model", &["node", "delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 deleted with 1 beam"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::Batch(edits) = edit else {
            panic!("the node and its beam travel together");
        };
        assert!(matches!(edits.first(), Some(ModelEdit::RemoveBeam(_))));
        assert_eq!(edits.len(), 2);
    }

    #[test]
    fn model_deletes_a_node_with_the_record_that_was_there() {
        let model = model_with_a_node();
        let outcome = run_with_model("model", &["node", "delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 deleted"]);
        let (edit, _) = model_change(outcome);
        // One batch, because a node cannot go without the beams attached to it - this node
        // carries none.
        let ModelEdit::Batch(edits) = edit else {
            panic!("`delete` did not send a batch");
        };
        let [ModelEdit::Remove(node)] = edits.as_slice() else {
            panic!("`delete` did not remove a node: {edits:?}");
        };
        assert_eq!(node.id, NodeId::new(1));
        assert_eq!(node.position, DVec3::new(1.0, 2.0, 0.0));
    }

    #[test]
    fn model_lists_the_nodes_in_id_order_and_says_when_there_are_none() {
        // The whole model lists its groups, then its nodes, then its beams.
        assert_eq!(
            run("model", &[]).unwrap().lines,
            [
                "group 1 Default #FAFAFA, 0 beams, no section, no material",
                NO_NODES,
                NO_BEAMS
            ]
        );
        assert_eq!(run("model", &["node"]).unwrap().lines, [NO_NODES]);
        assert_eq!(run("model", &["node", "list"]).unwrap().lines, [NO_NODES]);
        assert_eq!(run("model", &["beam"]).unwrap().lines, [NO_BEAMS]);
        assert_eq!(run("model", &["beam", "list"]).unwrap().lines, [NO_BEAMS]);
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
        assert_eq!(
            only_effect(outcome),
            Effect::Tool(NodeTool {
                armed: true,
                ..NodeTool::default()
            })
        );

        // `toggle` flips whatever mode is in use.
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            tool: NodeTool {
                armed: true,
                ..NodeTool::default()
            },
            ..context_of(&registry, &model)
        };
        let args = ["node", "tool", "toggle"].map(str::to_owned);
        let outcome = (registry.find("model").expect("registered").run)(&context, &args).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::Tool(NodeTool {
                armed: false,
                ..NodeTool::default()
            })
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
    fn properties_prints_the_lines_that_reproduce_it() {
        assert_eq!(
            run("properties", &[]).unwrap().lines,
            [
                "properties show",
                "properties tab nodes",
                "properties width 320"
            ]
        );
    }

    #[test]
    fn properties_shows_hides_switches_its_tab_and_resizes() {
        // The panel starts shown: `hide` puts it down, `show` brings it back and `toggle`
        // flips the default (the test harness runs every line against the default state).
        let outcome = run("properties", &["hide"]).unwrap();
        assert_eq!(outcome.lines, ["properties hidden"]);
        assert!(!properties_of(outcome).visible);
        let outcome = run("properties", &["toggle"]).unwrap();
        assert_eq!(outcome.lines, ["properties hidden"]);
        assert!(!properties_of(outcome).visible);
        let outcome = run("properties", &["show"]).unwrap();
        assert_eq!(outcome.lines, ["properties visible"]);
        assert!(properties_of(outcome).visible);

        // A tab picks the sheet that is listed - the node table, the beam table or the group
        // table - and a panel the user can see comes with it.
        let outcome = run("properties", &["tab", "beams"]).unwrap();
        assert_eq!(outcome.lines, ["properties tab beams"]);
        let layout = properties_of(outcome);
        assert_eq!(layout.tab, PropertiesTab::Beams);
        assert!(layout.visible, "a tab shows the panel");
        let outcome = run("properties", &["tab", "groups"]).unwrap();
        assert_eq!(outcome.lines, ["properties tab groups"]);
        assert_eq!(properties_of(outcome).tab, PropertiesTab::Groups);
        let outcome = run("properties", &["tab", "nodes"]).unwrap();
        assert_eq!(properties_of(outcome).tab, PropertiesTab::Nodes);

        // A width is clamped into the panel's range and shows the panel.
        let outcome = run("properties", &["width", "5000"]).unwrap();
        assert_eq!(outcome.lines, ["properties width 720 points"]);
        let layout = properties_of(outcome);
        assert!(layout.visible, "a width shows the panel");
        assert_eq!(layout.width(), 720.0);
        let outcome = run("properties", &["width", "10"]).unwrap();
        assert_eq!(properties_of(outcome).width, 200.0);
    }

    #[test]
    fn properties_rejects_bad_arguments() {
        for args in [
            vec!["nonsense"],
            vec!["show", "now"],
            vec!["tab"],
            vec!["tab", "everything"],
            vec!["width"],
            vec!["width", "wide"],
            vec!["width", "0"],
            vec!["width", "400", "500"],
        ] {
            assert!(run("properties", &args).is_err(), "accepted {args:?}");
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
    fn selected(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            ids.iter().copied().map(NodeId::new).collect(),
            Default::default(),
        );
        selection
    }

    /// Runs `name` with `args` against `model` and `selection`.
    fn run_any(
        name: &str,
        args: &[&str],
        model: &Model,
        selection: Selection,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            selection,
            ..context_of(&registry, model)
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (registry.find(name).expect("command is registered").run)(&context, &args)
    }

    /// Runs `select` with `args` against `model` and `selection`.
    fn run_select(
        args: &[&str],
        model: &Model,
        selection: Selection,
    ) -> Result<CommandOutcome, CommandError> {
        run_any("select", args, model, selection)
    }

    /// Runs `name` with `args` against `model` and a selection of `ids`.
    fn run_with_selection(
        name: &str,
        args: &[&str],
        model: &Model,
        ids: &[u64],
    ) -> Result<CommandOutcome, CommandError> {
        run_any(name, args, model, selected(ids))
    }

    /// The selection an outcome applies.
    fn selection_of(outcome: CommandOutcome) -> Selection {
        match only_effect(outcome) {
            Effect::Selection(selected) => selected,
            other => panic!("unexpected effect {other:?}"),
        }
    }

    /// The node ids an outcome selects, in id order.
    fn selected_nodes(outcome: CommandOutcome) -> Vec<NodeId> {
        selection_of(outcome).iter_nodes().collect()
    }

    #[test]
    fn select_prints_the_line_that_restores_the_selection_it_has() {
        let model = model_with_two_nodes();

        assert_eq!(
            run_select(&[], &model, Selection::default()).unwrap().lines,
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
        let ids = selected_nodes;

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
                run_select(&args, &model, Selection::default()).is_err(),
                "accepted {args:?}"
            );
        }

        // An id the model does not hold names what was expected.
        let error = run_select(&["node", "9"], &model, Selection::default()).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing node"),
            "{error}"
        );
    }

    /// A selection of the given beam ids.
    fn selected_beams(ids: &[u64]) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            Default::default(),
            ids.iter().copied().map(BeamId::new).collect(),
        );
        selection
    }

    /// Runs `select` with `args` against `model` and a given `selection`.
    fn run_select_beams(
        args: &[&str],
        model: &Model,
        selection: Selection,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            selection,
            ..context_of(&registry, model)
        };
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (registry.find("select").expect("registered").run)(&context, &args)
    }

    #[test]
    fn select_names_beams_and_nodes_together() {
        let model = model_with_a_beam();
        // One canonical line holds both groups, so replaying it restores the selection.
        let mut selection = selected(&[1, 2]);
        selection.replace(
            [NodeId::new(1), NodeId::new(2)].into_iter().collect(),
            [BeamId::new(1)].into_iter().collect(),
        );
        let mixed = run_select_beams(&[], &model, selection).unwrap();
        assert_eq!(mixed.lines, ["select node 1 2 beam 1"]);

        // Naming a beam selects it, and replacing drops the other kind.
        let beams = run_select_beams(&["beam", "1"], &model, selected(&[1, 2])).unwrap();
        assert_eq!(beams.lines, ["select beam 1"]);
        let effect = selection_of(beams);
        assert_eq!(effect.node_count(), 0);
        assert_eq!(effect.iter_beams().collect::<Vec<_>>(), [BeamId::new(1)]);

        // `add` keeps the group it does not name, `toggle` flips one.
        let added = run_select_beams(&["beam", "1", "add"], &model, selected(&[2])).unwrap();
        assert_eq!(added.lines, ["select node 2 beam 1"]);
        let toggled =
            run_select_beams(&["beam", "1", "toggle"], &model, selected_beams(&[1])).unwrap();
        assert_eq!(toggled.lines, ["select clear"]);

        // A bare id has no group, and an id the model does not hold names what was expected.
        let error = run_select_beams(&["1"], &model, Selection::default()).unwrap_err();
        assert!(error.to_string().contains("usage:"), "{error}");
        let error = run_select_beams(&["beam", "9"], &model, Selection::default()).unwrap_err();
        assert!(
            error.to_string().contains("the id of an existing beam"),
            "{error}"
        );
    }

    #[test]
    fn select_records_the_kind_it_named_last() {
        let model = model_with_a_beam();

        // The last group of a line is the last thing the user picked, so it is what the open
        // sheet follows.
        let beams = run_select_beams(&["beam", "1"], &model, Selection::default()).unwrap();
        assert_eq!(selection_of(beams).focus(), Focus::Beam);
        let nodes = run_select_beams(&["node", "1"], &model, selected_beams(&[1])).unwrap();
        assert_eq!(selection_of(nodes).focus(), Focus::Node);

        // Both kinds in one line: the group named last wins, whichever order they come in.
        let nodes_then_beams =
            run_select_beams(&["node", "1", "beam", "1"], &model, Selection::default()).unwrap();
        assert_eq!(selection_of(nodes_then_beams).focus(), Focus::Beam);
        let beams_then_nodes =
            run_select_beams(&["beam", "1", "node", "2"], &model, Selection::default()).unwrap();
        assert_eq!(selection_of(beams_then_nodes).focus(), Focus::Node);

        // Reading the selection prints it and changes nothing; clearing it keeps the kind.
        // Only a pick moves it, so a cleared selection cannot pull a sheet back open.
        let mut reading = Selection::default();
        reading.set_focus(Focus::Beam);
        assert_eq!(
            run_select_beams(&[], &model, reading.clone())
                .unwrap()
                .lines,
            ["select clear"]
        );
        assert_eq!(
            selection_of(run_select_beams(&["clear"], &model, reading).unwrap()).focus(),
            Focus::Beam
        );
    }

    /// A model with a beam in the default group, one in `Walls` (group `2`) and an empty group
    /// `3`, all on the same two nodes.
    fn model_with_grouped_beams() -> Model {
        let mut model = model_with_a_beam();
        for (id, name) in [(2, "Walls"), (3, "Empty")] {
            model
                .apply(&ModelEdit::AddGroup(Group::new(
                    GroupId::new(id),
                    name.to_owned(),
                    [0x10, 0x20, 0x30, 255],
                )))
                .expect("the id is free");
        }
        model
            .apply(&ModelEdit::AddBeam(
                Beam::between(BeamId::new(2), NodeId::new(1), NodeId::new(2))
                    .with_group(GroupId::new(2)),
            ))
            .expect("both ends exist");
        model
    }

    #[test]
    fn select_group_names_every_member_of_the_group() {
        let model = model_with_grouped_beams();

        // `group <id>` stands for the beams the group holds, and prints the canonical line.
        let walls = run_select(&["group", "2"], &model, Selection::default()).unwrap();
        assert_eq!(walls.lines, ["select beam 2"]);
        // Naming a group leaves the sheet focus alone: the Groups sheet stays open, so several
        // groups can be picked in a row from it.
        let mut previous = selected_beams(&[1]);
        previous.set_focus(Focus::Node);
        let walls = run_select(&["group", "2"], &model, previous).unwrap();
        assert_eq!(selection_of(walls).focus(), Focus::Node);
        assert_eq!(
            run_select(&["group", "1"], &model, Selection::default())
                .unwrap()
                .lines,
            ["select beam 1"]
        );

        // The modes work on the expansion like on any named object.
        assert_eq!(
            run_select(&["group", "2", "add"], &model, selected_beams(&[1]))
                .unwrap()
                .lines,
            ["select beam 1 2"]
        );
        assert_eq!(
            run_select(&["group", "2", "toggle"], &model, selected_beams(&[1, 2]))
                .unwrap()
                .lines,
            ["select beam 1"]
        );

        // An empty group names no object: it replaces with an empty selection ...
        let empty = run_select(&["group", "3"], &model, selected_beams(&[1])).unwrap();
        assert_eq!(empty.lines, ["select clear"]);
        assert!(selection_of(empty).is_empty());

        // ... while an unknown group and a group word without an id are refused.
        let unknown = run_select(&["group", "9"], &model, Selection::default()).unwrap_err();
        assert!(
            unknown.to_string().contains("the id of an existing group"),
            "{unknown}"
        );
        assert!(run_select(&["group"], &model, Selection::default()).is_err());
    }

    #[test]
    fn select_window_prints_and_sets_its_two_modes() {
        // The bare form prints the four canonical lines.
        assert_eq!(
            run("select", &["window"]).unwrap().lines,
            [
                "select window crossing color #90EE90",
                "select window crossing fill #91F09133",
                "select window window color #ADD8E6",
                "select window window fill #AFD7E633",
            ]
        );
        // Naming one mode alone only asks for its pair.
        assert_eq!(
            run("select", &["window", "crossing"]).unwrap().lines,
            [
                "select window crossing color #90EE90",
                "select window crossing fill #91F09133",
            ]
        );
        assert_eq!(
            run("select", &["window", "window"]).unwrap().lines,
            [
                "select window window color #ADD8E6",
                "select window window fill #AFD7E633",
            ]
        );

        // Every setting form prints the line it stored, and returns one display effect.
        let crossing = run("select", &["window", "crossing", "color", "00FF00"]).unwrap();
        assert_eq!(crossing.lines, ["select window crossing color #00FF00"]);
        let Effect::SelectionWindow(display) = only_effect(crossing) else {
            panic!("a window form must send a selection window effect");
        };
        assert_eq!(
            display.crossing_color(),
            Color32::from_rgb(0x00, 0xFF, 0x00)
        );

        let enclosing = run("select", &["window", "window", "color", "#102030"]).unwrap();
        assert_eq!(enclosing.lines, ["select window window color #102030"]);
        let Effect::SelectionWindow(display) = only_effect(enclosing) else {
            panic!("a window form must send a selection window effect");
        };
        assert_eq!(display.window_color(), Color32::from_rgb(0x10, 0x20, 0x30));

        // The fill colours carry their own alpha factor now.
        let fill = run("select", &["window", "crossing", "fill", "#10203080"]).unwrap();
        assert_eq!(fill.lines, ["select window crossing fill #10203080"]);
        let Effect::SelectionWindow(display) = only_effect(fill) else {
            panic!("a window form must send a selection window effect");
        };
        assert_eq!(display.crossing_fill().a(), 0x80);
        let fill = run("select", &["window", "window", "fill", "#20302020"]).unwrap();
        assert_eq!(fill.lines, ["select window window fill #20302020"]);
        let Effect::SelectionWindow(display) = only_effect(fill) else {
            panic!("a window form must send a selection window effect");
        };
        assert_eq!(display.window_fill().a(), 0x20);
    }

    #[test]
    fn select_window_rejects_bad_arguments() {
        for args in [
            vec!["window", "crossing", "color"],
            vec!["window", "crossing", "colour", "00FF00"],
            vec!["window", "crossing", "color", "00FF00", "extra"],
            vec!["window", "window", "color", "grey"],
            vec!["window", "fill", "colour", "00FF00"],
            vec!["window", "fill", "opacity", "0.5"],
            vec!["window", "fill", "opacity", "0.5", "extra"],
            vec!["window", "nonsense"],
        ] {
            assert!(run("select", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn cursor_prints_and_sets_the_creation_crosshair() {
        // The bare form prints the six canonical lines, the crosshair first.
        assert_eq!(
            run("cursor", &[]).unwrap().lines,
            [
                "cursor size 24",
                "cursor color #FFFFFF",
                "cursor text size 13",
                "cursor text color #FFFFFF",
                "cursor field color #00FF00BF",
                "cursor locked color #FF0000BF",
            ]
        );
        // Every form prints the line it stored, and returns one effect.
        for (args, line) in [
            (vec!["size", "40.5"], "cursor size 40.5"),
            (vec!["color", "#102030"], "cursor color #102030"),
            (vec!["text", "size", "18"], "cursor text size 18"),
            (
                vec!["text", "color", "#405060"],
                "cursor text color #405060",
            ),
            (
                vec!["field", "color", "#708090"],
                "cursor field color #708090",
            ),
            (
                vec!["locked", "color", "#A0B0C0"],
                "cursor locked color #A0B0C0",
            ),
        ] {
            let outcome = run("cursor", &args).unwrap();
            assert_eq!(outcome.lines, [line], "{args:?}");
            assert!(
                matches!(only_effect(outcome), Effect::Cursor(_)),
                "{args:?}"
            );
        }
        // Naming the text or the plates alone prints their pair.
        assert_eq!(
            run("cursor", &["text"]).unwrap().lines,
            ["cursor text size 13", "cursor text color #FFFFFF"]
        );
        assert_eq!(
            run("cursor", &["field"]).unwrap().lines,
            ["cursor field color #00FF00BF"]
        );
        assert_eq!(
            run("cursor", &["locked"]).unwrap().lines,
            ["cursor locked color #FF0000BF"]
        );
        // `reset` puts every value back to the default and says so.
        assert_eq!(
            run("cursor", &["reset"]).unwrap().lines,
            [
                "cursor size 24",
                "cursor color #FFFFFF",
                "cursor text size 13",
                "cursor text color #FFFFFF",
                "cursor field color #00FF00BF",
                "cursor locked color #FF0000BF",
            ]
        );
        // Out-of-range values are clamped, and junk is refused.
        assert_eq!(
            run("cursor", &["size", "999"]).unwrap().lines,
            ["cursor size 120"]
        );
        assert_eq!(
            run("cursor", &["text", "size", "1"]).unwrap().lines,
            ["cursor text size 8"]
        );
        for args in [
            vec!["size"],
            vec!["size", "big"],
            vec!["color", "green"],
            vec!["text", "diameter", "3"],
            vec!["text", "size"],
            vec!["field", "size", "3"],
            vec!["field", "opacity", "opaque"],
            vec!["locked", "opacity", "0.5"],
            vec!["locked", "color"],
            vec!["width", "3"],
            vec!["reset", "now"],
        ] {
            assert!(run("cursor", &args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn beams_prints_and_sets_the_display() {
        // The bare form prints the nine canonical lines, size first. The member's colour is its
        // group's (`model group color`), so there is no `beams color` among them.
        assert_eq!(
            run("beams", &[]).unwrap().lines,
            [
                "beams size 0.8",
                "beams gizmo size 34",
                "beams middle size 16",
                "beams snap size 16",
                "beams hover width 2",
                "beams hover color #FAC882",
                "beams selection width 2",
                "beams selection color #FAFAFA",
                "beams ghost color #FBFBFB40",
            ]
        );
        // Every form prints the line it stored, and returns one effect.
        for (args, line) in [
            (vec!["size", "12.5"], "beams size 12.5"),
            (vec!["gizmo", "size", "60"], "beams gizmo size 60"),
            (vec!["middle", "size", "14"], "beams middle size 14"),
            (vec!["snap", "size", "18"], "beams snap size 18"),
            (vec!["hover", "width", "3"], "beams hover width 3"),
            (
                vec!["hover", "color", "#204060"],
                "beams hover color #204060",
            ),
            (vec!["selection", "width", "4"], "beams selection width 4"),
            (
                vec!["selection", "color", "#405060"],
                "beams selection color #405060",
            ),
            (
                vec!["ghost", "color", "#20406080"],
                "beams ghost color #20406080",
            ),
        ] {
            let outcome = run("beams", &args).unwrap();
            assert_eq!(outcome.lines, [line], "{args:?}");
            assert!(matches!(only_effect(outcome), Effect::Beams(_)), "{args:?}");
        }
        // The local gizmo alone prints its line, and so do the middle marker, one highlight
        // line's pair and the ghost.
        assert_eq!(
            run("beams", &["gizmo"]).unwrap().lines,
            ["beams gizmo size 34"]
        );
        assert_eq!(
            run("beams", &["middle"]).unwrap().lines,
            ["beams middle size 16"]
        );
        assert_eq!(
            run("beams", &["snap"]).unwrap().lines,
            ["beams snap size 16"]
        );
        assert_eq!(
            run("beams", &["hover"]).unwrap().lines,
            ["beams hover width 2", "beams hover color #FAC882"]
        );
        assert_eq!(
            run("beams", &["ghost"]).unwrap().lines,
            ["beams ghost color #FBFBFB40"]
        );
        // The ghost's colour - alpha included - reaches the display, echoed as it was given.
        let ghost = run("beams", &["ghost", "color", "#10203080"]).unwrap();
        assert_eq!(ghost.lines, ["beams ghost color #10203080"]);
        let Effect::Beams(display) = only_effect(ghost) else {
            panic!("`beams ghost color` does not change the beam display");
        };
        assert_eq!(display.ghost_color().a(), 0x80);
        // The legacy opacity form is gone.
        assert!(run("beams", &["ghost", "opacity", "0.3"]).is_err());
        // Out-of-range values are clamped, and junk is refused.
        assert_eq!(
            run("beams", &["size", "999"]).unwrap().lines,
            ["beams size 50"]
        );
        assert_eq!(
            run("beams", &["gizmo", "size", "999"]).unwrap().lines,
            ["beams gizmo size 120"]
        );
        assert_eq!(
            run("beams", &["middle", "size", "999"]).unwrap().lines,
            ["beams middle size 40"]
        );
        assert_eq!(
            run("beams", &["middle", "size", "-4"]).unwrap().lines,
            ["beams middle size 0"]
        );
        assert_eq!(
            run("beams", &["snap", "size", "999"]).unwrap().lines,
            ["beams snap size 40"]
        );
        assert_eq!(
            run("beams", &["snap", "size", "-4"]).unwrap().lines,
            ["beams snap size 0"]
        );
        for args in [
            vec!["size"],
            vec!["size", "big"],
            vec!["color", "green"],
            vec!["gizmo", "width", "3"],
            vec!["gizmo", "size"],
            vec!["gizmo", "size", "big"],
            vec!["middle", "width", "3"],
            vec!["middle", "size"],
            vec!["middle", "size", "big"],
            vec!["hover", "diameter", "3"],
            vec!["width", "3"],
            vec!["hover", "width"],
            vec!["ghost", "width", "0.5"],
            vec!["ghost", "opacity"],
            vec!["ghost", "opacity", "opaque"],
            vec!["ghost", "opacity", "0.5", "extra"],
        ] {
            assert!(run("beams", &args).is_err(), "accepted {args:?}");
        }
    }

    /// A model holding nodes `1` at `(0, 0, 0)`, `2` at `(2, 0, 0)` and `3` at `(2, 2, 0)`, with
    /// the two members `1 -> 2` (beam `1`) and `2 -> 3` (beam `2`).
    fn model_with_a_chain() -> Model {
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(2.0, 0.0, 0.0)),
            (3, DVec3::new(2.0, 2.0, 0.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .unwrap();
        }
        for (id, start, end) in [(1, 1, 2), (2, 2, 3)] {
            model
                .apply(&ModelEdit::AddBeam(Beam::between(
                    BeamId::new(id),
                    NodeId::new(start),
                    NodeId::new(end),
                )))
                .unwrap();
        }
        model
    }

    #[test]
    fn move_by_translates_the_selection_in_one_batch() {
        let model = model_with_two_nodes();
        let outcome = run_with_selection(
            "model",
            &["node", "move", "by", "1", "0", "0"],
            &model,
            &[1, 2],
        )
        .unwrap();

        assert_eq!(outcome.lines, ["2 nodes moved by (1, 0, 0)"]);
        let (edit, label) = model_change(outcome);
        assert_eq!(label, "2 nodes moved by (1, 0, 0)");
        assert!(
            matches!(edit, ModelEdit::Batch(_)),
            "the whole selection is one change"
        );
        let mut moved = model.clone();
        moved.apply(&edit).unwrap();
        assert_eq!(
            moved.node(NodeId::new(1)).unwrap().position,
            DVec3::new(2.0, 2.0, 0.0)
        );
        assert_eq!(
            moved.node(NodeId::new(2)).unwrap().position,
            DVec3::new(0.0, 0.0, 2.0)
        );
        // The inverse is one step for the whole selection.
        moved.apply(&edit.inverted()).unwrap();
        assert_eq!(
            moved.node(NodeId::new(1)).unwrap().position,
            DVec3::new(1.0, 2.0, 0.0)
        );
        assert_eq!(
            moved.node(NodeId::new(2)).unwrap().position,
            DVec3::new(-1.0, 0.0, 2.0)
        );
    }

    #[test]
    fn move_by_carries_a_selected_member_with_its_two_nodes() {
        let model = model_with_a_chain();
        // Only beam `1` is picked: its two ends travel, exactly as if they had been picked, and the
        // one node the member does not touch stays where it is.
        let mut selection = Selection::default();
        selection.replace(Default::default(), [BeamId::new(1)].into_iter().collect());
        let outcome = run_any(
            "model",
            &["node", "move", "by", "0", "0", "1"],
            &model,
            selection,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["2 nodes moved by (0, 0, 1)"]);
        let (edit, _) = model_change(outcome);
        assert!(
            matches!(edit, ModelEdit::Batch(_)),
            "the member and its ends are one change"
        );
        let mut moved = model.clone();
        moved.apply(&edit).unwrap();
        assert_eq!(
            moved.node(NodeId::new(1)).unwrap().position,
            DVec3::new(0.0, 0.0, 1.0)
        );
        assert_eq!(
            moved.node(NodeId::new(2)).unwrap().position,
            DVec3::new(2.0, 0.0, 1.0)
        );
        assert_eq!(
            moved.node(NodeId::new(3)).unwrap().position,
            DVec3::new(2.0, 2.0, 0.0)
        );
        assert_eq!(moved.beams().count(), 2, "both members survive the move");
        // One undo puts the whole member back.
        moved.apply(&edit.inverted()).unwrap();
        assert_eq!(moved.node(NodeId::new(1)).unwrap().position, DVec3::ZERO);
        assert_eq!(
            moved.node(NodeId::new(2)).unwrap().position,
            DVec3::new(2.0, 0.0, 0.0)
        );
    }

    #[test]
    fn model_clean_reports_a_model_that_is_already_canonical() {
        let model = model_with_a_chain();
        let outcome = run_any("model", &["clean"], &model, Selection::default()).unwrap();
        assert_eq!(outcome.lines, [GEOMETRY_CLEAN]);
        assert!(outcome.effects.is_empty(), "a clean model is not a change");
        // The verb takes no argument.
        assert!(run_any("model", &["clean", "now"], &model, Selection::default()).is_err());
    }

    #[test]
    fn model_clean_fixes_a_model_that_is_not_canonical() {
        // A member on the nodes another one already joins, written straight into the model: no
        // command leaves it this way, which is what makes this the run for a loaded project.
        let mut model = model_with_a_chain();
        model
            .apply(&ModelEdit::AddBeam(Beam::between(
                BeamId::new(3),
                NodeId::new(2),
                NodeId::new(1),
            )))
            .unwrap();

        let outcome = run_any("model", &["clean"], &model, Selection::default()).unwrap();
        assert_eq!(
            outcome.lines,
            ["beam 3 deleted: it duplicates beam 1", GEOMETRY_CLEANED]
        );
        let (edit, label) = model_change(outcome);
        assert_eq!(label, GEOMETRY_CLEANED);
        let mut fixed = model.clone();
        fixed.apply(&edit).unwrap();
        assert!(fixed.beam(BeamId::new(3)).is_none());
        assert_eq!(fixed.beams().count(), 2);
    }

    #[test]
    fn move_by_needs_a_selection_and_a_non_zero_offset() {
        let model = model_with_two_nodes();
        // Nothing selected: the same refusal the bare `move` gives.
        let error =
            run_with_model("model", &["node", "move", "by", "1", "0", "0"], &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SELECTION_TO_MOVE));
        // A zero vector is nothing to move.
        let error = run_with_selection(
            "model",
            &["node", "move", "by", "0", "0", "0"],
            &model,
            &[1],
        )
        .unwrap_err();
        assert!(
            matches!(error, CommandError::InvalidValue { .. }),
            "{error}"
        );
        // The three coordinates are required, and each has to be a length.
        for args in [
            vec!["node", "move", "by"],
            vec!["node", "move", "by", "1"],
            vec!["node", "move", "by", "1", "2"],
            vec!["node", "move", "by", "1", "2", "3", "4"],
            vec!["node", "move", "by", "1", "x", "0"],
        ] {
            assert!(
                run_with_selection("model", &args, &model, &[1]).is_err(),
                "accepted {args:?}"
            );
        }
    }

    #[test]
    fn a_node_moved_onto_another_one_is_merged_into_it() {
        let model = model_with_a_chain();
        // Node 2 onto node 1: the lower id keeps the point.
        let outcome = run_with_selection(
            "model",
            &["node", "move", "by", "-2", "0", "0"],
            &model,
            &[2],
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            ["node 2 moved by (-2, 0, 0)", "node 2 merged into node 1"]
        );
        let (edit, _) = model_change(outcome);

        let mut merged = model.clone();
        merged.apply(&edit).unwrap();
        assert!(merged.node(NodeId::new(2)).is_none(), "the higher id goes");
        assert_eq!(
            merged.node(NodeId::new(1)).unwrap().position,
            DVec3::new(0.0, 0.0, 0.0)
        );
        // The member between the two is gone - it would join node 1 to itself ...
        assert!(merged.beam(BeamId::new(1)).is_none());
        // ... and the member that hung from node 2 now hangs from node 1.
        let beam = merged.beam(BeamId::new(2)).expect("the member survives");
        assert_eq!((beam.start, beam.end), (NodeId::new(1), NodeId::new(3)));

        // One undo puts the node and both members back exactly as they were.
        merged.apply(&edit.inverted()).unwrap();
        assert_eq!(
            merged.node(NodeId::new(2)).unwrap().position,
            DVec3::new(2.0, 0.0, 0.0)
        );
        let beam = merged.beam(BeamId::new(2)).expect("the member is back");
        assert_eq!((beam.start, beam.end), (NodeId::new(2), NodeId::new(3)));
        assert!(merged.beam(BeamId::new(1)).is_some());
    }

    #[test]
    fn a_node_moved_inside_a_member_is_inserted_into_it() {
        let model = model_with_a_chain();
        // Node 3 onto the middle of the member running from `(0, 0, 0)` to `(2, 0, 0)`.
        let outcome = run_with_selection(
            "model",
            &["node", "move", "by", "-1", "-2", "0"],
            &model,
            &[3],
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            [
                "node 3 moved by (-1, -2, 0)",
                "beam 1 split into beams 3 and 4"
            ]
        );
        let (edit, _) = model_change(outcome);

        let mut cut = model.clone();
        cut.apply(&edit).unwrap();
        assert_eq!(
            cut.node(NodeId::new(3)).unwrap().position,
            DVec3::new(1.0, 0.0, 0.0)
        );
        assert!(cut.beam(BeamId::new(1)).is_none(), "the member was cut");
        let first = cut.beam(BeamId::new(3)).expect("the first half");
        assert_eq!((first.start, first.end), (NodeId::new(1), NodeId::new(3)));
        let second = cut.beam(BeamId::new(4)).expect("the second half");
        assert_eq!((second.start, second.end), (NodeId::new(3), NodeId::new(2)));

        // One undo puts the single member back and takes the halves away.
        cut.apply(&edit.inverted()).unwrap();
        assert!(cut.beam(BeamId::new(1)).is_some());
        assert!(cut.beam(BeamId::new(3)).is_none());
        assert_eq!(
            cut.node(NodeId::new(3)).unwrap().position,
            DVec3::new(2.0, 2.0, 0.0)
        );
    }

    #[test]
    fn two_nodes_that_trade_places_do_not_merge() {
        // Node 1 lands where node 2 stood, but node 2 leaves that point in the same gesture: the
        // plan follows the result of every step, so nothing merges.
        let mut model = Model::default();
        for (id, position) in [
            (1, DVec3::new(0.0, 0.0, 0.0)),
            (2, DVec3::new(1.0, 0.0, 0.0)),
        ] {
            model
                .apply(&ModelEdit::Add(Node::at(NodeId::new(id), position)))
                .unwrap();
        }
        let outcome = run_with_selection(
            "model",
            &["node", "move", "by", "1", "0", "0"],
            &model,
            &[1, 2],
        )
        .unwrap();
        assert_eq!(outcome.lines, ["2 nodes moved by (1, 0, 0)"]);
        let (edit, _) = model_change(outcome);
        let mut moved = model.clone();
        moved.apply(&edit).unwrap();
        assert_eq!(
            moved.node(NodeId::new(1)).unwrap().position,
            DVec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            moved.node(NodeId::new(2)).unwrap().position,
            DVec3::new(2.0, 0.0, 0.0)
        );
    }

    #[test]
    fn moving_a_node_where_it_already_is_changes_nothing() {
        let model = model_with_a_chain();
        let outcome =
            run_with_model("model", &["node", "move", "1", "0", "0", "0"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 is already at (0, 0, 0)"]);
        assert!(outcome.effects.is_empty(), "nothing changed");
    }

    #[test]
    fn adding_a_node_where_one_stands_reuses_it() {
        let model = model_with_a_node();
        let outcome = run_with_model("model", &["node", "add", "1", "2", "0"], &model).unwrap();
        assert_eq!(outcome.lines, ["node 1 is already at (1, 2, 0)"]);
        assert!(outcome.effects.is_empty(), "nothing changed");
    }

    #[test]
    fn the_graphical_move_queues_the_line_a_user_could_type() {
        assert_eq!(
            crate::command::node_move_by_command(DVec3::new(1.0, -0.5, 0.25), LengthUnit::Meter),
            "model node move by 1 -0.5 0.25"
        );
        // The same displacement reads in the project unit, so a script and the viewport agree.
        assert_eq!(
            crate::command::node_move_by_command(DVec3::new(1.0, 0.0, 0.0), LengthUnit::Centimeter),
            "model node move by 100 0 0"
        );
    }

    /// A model holding the one `Bar` section (a round bar, 2 cm across) and no geometry.
    fn model_with_a_section() -> Model {
        let mut model = Model::default();
        let section = Section::new(
            model.next_section_id(),
            "Bar".to_owned(),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.02)]).expect("the dimensions fit"),
        )
        .expect("a round bar is a section");
        model
            .apply(&ModelEdit::AddSection(section))
            .expect("the id is free");
        model
    }

    #[test]
    fn section_add_builds_a_profile_and_prints_its_values() {
        let model = Model::default();
        let outcome = run_with_model(
            "section",
            &["add", "parametric", "round", "Bar", "d=20"],
            &model,
        )
        .unwrap();
        let line = outcome.lines[0].clone();
        assert!(
            line.starts_with("section 1 added: Bar (A 3.142 cm2"),
            "{line}"
        );
        let (edit, label) = model_change(outcome);
        assert_eq!(label, line);
        let ModelEdit::AddSection(section) = edit else {
            panic!("`add` did not add a section: {edit:?}");
        };
        assert_eq!(section.id, SectionId::new(1));
        assert_eq!(section.name, "Bar");
        assert_eq!(section.shape, Shape::Round);
        // The dimensions are millimetres: 20 mm is the 2 cm the area above measures.
        assert_eq!(section.dimensions.get("d"), 0.02);
    }

    #[test]
    fn section_add_reads_the_dimensions_in_millimetres_whatever_the_project_unit() {
        // The same `d=20` in a centimetre project is still 20 mm - a profile is described in
        // millimetres, never in the project's length unit.
        let model = Model::default();
        let registry = CommandRegistry::default();
        let metric = CommandContext {
            units: UnitSettings {
                length: LengthUnit::Centimeter,
                ..UnitSettings::default()
            },
            ..context_of(&registry, &model)
        };
        let spec = registry.find("section").expect("registered");
        let args = ["add", "parametric", "round", "Bar", "d=20"]
            .map(str::to_owned)
            .to_vec();
        let outcome = (spec.run)(&metric, &args).expect("20 mm is 2 cm");
        assert!(
            outcome.lines[0].starts_with("section 1 added: Bar (A 3.142 cm2"),
            "{:?}",
            outcome.lines
        );
    }

    #[test]
    fn section_add_assigns_the_group_in_the_same_change() {
        let model = Model::default();
        let outcome = run_with_model(
            "section",
            &["add", "parametric", "round", "Bar", "d=20", "group", "1"],
            &model,
        )
        .unwrap();
        let (edit, _) = model_change(outcome);
        let ModelEdit::Batch(edits) = edit else {
            panic!("`add … group` did not send a batch: {edit:?}");
        };
        let [
            ModelEdit::AddSection(section),
            ModelEdit::UpdateGroup { after, .. },
        ] = edits.as_slice()
        else {
            panic!("unexpected batch: {edits:?}");
        };
        assert_eq!(after.section, Some(section.id));
    }

    #[test]
    fn section_add_makes_the_name_unique_and_refuses_unusable_profiles() {
        // A name another section holds gets a number appended.
        let model = model_with_a_section();
        let outcome = run_with_model(
            "section",
            &["add", "parametric", "round", "Bar", "d=20"],
            &model,
        )
        .unwrap();
        assert!(
            outcome.lines[0].starts_with("section 2 added: Bar 2 "),
            "{:?}",
            outcome.lines
        );

        // An unknown family, a missing dimension, an unknown one and a bad value.
        let model = Model::default();
        let error = run_with_model(
            "section",
            &["add", "parametric", "hex", "H", "d=20"],
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("hex"), "{error}");
        let error = run_with_model(
            "section",
            &["add", "parametric", "pipe", "P", "d=20"],
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains('t'), "{error}");
        let error = run_with_model(
            "section",
            &["add", "parametric", "round", "R", "d=20", "b=1"],
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains('b'), "{error}");
        let error = run_with_model(
            "section",
            &["add", "parametric", "round", "R", "d=x"],
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("d=x"), "{error}");
        let error = run_with_model(
            "section",
            &["add", "parametric", "round", "R", "d=0"],
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("positive"), "{error}");
        // A kind this build does not implement is refused by name.
        let error = run_with_model("section", &["add", "library", "IPE 200"], &model).unwrap_err();
        assert!(error.to_string().contains("parametric"), "{error}");
    }

    #[test]
    fn section_list_rename_delete_and_the_dialog() {
        let model = model_with_a_section();
        let lines = run_with_model("section", &["list"], &model).unwrap().lines;
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("section 1 Bar (round d=20) A 3.142 cm2"),
            "{lines:?}"
        );
        assert_eq!(
            run_with_model("section", &["properties", "1"], &model)
                .unwrap()
                .lines,
            lines
        );

        // A rename is one change; the same name changes nothing.
        let outcome = run_with_model("section", &["rename", "1", "Beam"], &model).unwrap();
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateSection { before, after } = edit else {
            panic!("`rename` did not update a section");
        };
        assert_eq!(before.name, "Bar");
        assert_eq!(after.name, "Beam");
        let outcome = run_with_model("section", &["rename", "1", "Bar"], &model).unwrap();
        assert!(outcome.effects.is_empty(), "the name did not change");
        assert_eq!(outcome.lines, ["section 1 is already named Bar"]);

        // Deleting a section no group uses removes it.
        let outcome = run_with_model("section", &["delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["section 1 deleted"]);
        assert!(matches!(
            model_change(outcome).0,
            ModelEdit::RemoveSection(_)
        ));

        // The dialog is a view effect, and an empty model says it holds no section.
        let empty = Model::default();
        assert_eq!(
            run_with_model("section", &[], &empty).unwrap().lines,
            ["no sections in the model"]
        );
        let outcome = run_with_model("section", &["dialog"], &empty).unwrap();
        assert_eq!(outcome.lines, ["opened the Section dialog"]);
        assert_eq!(only_effect(outcome), Effect::OpenSectionDialog);
        // Unreadable arguments fail with the usage line.
        assert!(run_with_model("section", &["properties"], &empty).is_err());
        assert!(run_with_model("section", &["nope"], &empty).is_err());
    }

    /// Runs `name` against a snapshot whose input is aimed at an open custom section.
    fn run_in_custom_section(
        name: &str,
        args: &[&str],
        model: &Model,
    ) -> Result<CommandOutcome, CommandError> {
        run_in_section(
            name,
            args,
            SectionSnapshot {
                open: true,
                ..SectionSnapshot::default()
            },
            model,
        )
    }

    /// Runs `name` against a snapshot whose section editor holds `section`.
    fn run_in_section(
        name: &str,
        args: &[&str],
        section: SectionSnapshot,
        model: &Model,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            section,
            ..context_of(&registry, model)
        };
        let spec = registry.find(name).expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
    }

    #[test]
    fn every_section_method_has_a_line_and_the_unbuilt_ones_say_so() {
        let model = Model::default();
        // Parametric is the dialog.
        let outcome = run_with_model("section", &["dialog"], &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::OpenSectionDialog);
        // Two methods are still lines that answer what they will open, with the reference ...
        for (method, needle) in [
            ("variable", "variable section"),
            ("library", "section library"),
        ] {
            let error = run_with_model("section", &[method], &model).unwrap_err();
            assert!(error.to_string().contains(needle), "{method}: {error}");
            assert!(
                error.to_string().contains("docs/sections.md"),
                "{method}: {error}"
            );
        }
        // ... and the user library has its tool: the bare form opens the library dialog.
        let outcome = run_with_model("section", &["user"], &model).unwrap();
        assert_eq!(outcome.lines, ["opened the User library dialog"]);
        assert_eq!(only_effect(outcome), Effect::OpenUserSectionDialog);
        // `Custom` has its tool: the bare form asks for the name.
        let outcome = run_with_model("section", &["custom"], &model).unwrap();
        assert_eq!(outcome.lines, ["opened the Custom section dialog"]);
        assert_eq!(only_effect(outcome), Effect::OpenCustomSectionDialog);
        // A method takes at most the one name; the usage line is the answer.
        assert!(run_with_model("section", &["library", "IPE"], &model).is_err());
        assert!(
            run_with_model("section", &["custom", "A", "B"], &model).is_err(),
            "a custom section has one name"
        );
    }

    #[test]
    fn the_user_library_lines_list_save_add_delete_and_export() {
        let registry = CommandRegistry::default();
        let model = model_with_a_section();
        let entries = vec![
            LibraryEntry {
                name: "IPE 200".to_owned(),
                profile: "custom".to_owned(),
            },
            LibraryEntry {
                name: "Bar".to_owned(),
                profile: "round d=20".to_owned(),
            },
        ];
        let context = CommandContext {
            user_sections: entries.clone(),
            ..context_of(&registry, &model)
        };
        let spec = registry.find("section").expect("the verb is registered");
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            (spec.run)(&context, &args)
        };

        // `section user list` prints one line per entry, in the order the library holds them.
        let listed = run(&["user", "list"]).unwrap();
        assert_eq!(
            listed.lines,
            [
                "user section: IPE 200 (custom)",
                "user section: Bar (round d=20)",
            ]
        );
        assert!(listed.effects.is_empty());

        // An empty library says so.
        let empty = CommandContext {
            user_sections: Vec::new(),
            ..context_of(&registry, &model)
        };
        let args = vec!["user".to_owned(), "list".to_owned()];
        assert_eq!((spec.run)(&empty, &args).unwrap().lines, [NO_USER_SECTIONS]);

        // `section user add <name>` asks the dispatcher for the entry, with or without a group.
        let outcome = run(&["user", "add", "IPE 200"]).unwrap();
        assert_eq!(outcome.lines, ["section user add \"IPE 200\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::AddUserSection {
                name: "IPE 200".to_owned(),
                group: None,
            }
        );
        let outcome = run(&["user", "add", "IPE 200", "group", "1"]).unwrap();
        let Effect::AddUserSection { name, group } = only_effect(outcome) else {
            panic!("an add is one effect");
        };
        assert_eq!(name, "IPE 200");
        assert_eq!(group.map(|group| group.id), Some(GroupId::new(1)));
        // A name the library does not hold, a missing group id and a stray word are refused.
        assert!(run(&["user", "add", "Nope"]).is_err());
        assert!(run(&["user", "add", "Bar", "group", "9"]).is_err());
        assert!(run(&["user", "add", "Bar", "extra"]).is_err());
        assert!(run(&["user", "add"]).is_err());

        // `section user save [<name>]` needs an open draft and takes its name, or the one named.
        assert!(run(&["user", "save"]).is_err());
        let context = CommandContext {
            user_sections: entries.clone(),
            section: SectionSnapshot {
                open: true,
                name: Some("Bar".to_owned()),
                ..SectionSnapshot::default()
            },
            ..context_of(&registry, &model)
        };
        let outcome = (spec.run)(&context, &["user".to_owned(), "save".to_owned()]).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveUserSection {
                name: "Bar".to_owned(),
            }
        );
        let outcome = (spec.run)(
            &context,
            &["user".to_owned(), "save".to_owned(), "Bridge".to_owned()],
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveUserSection {
                name: "Bridge".to_owned(),
            }
        );
        assert!(
            (spec.run)(
                &context,
                &[
                    "user".to_owned(),
                    "save".to_owned(),
                    "A".to_owned(),
                    "B".to_owned()
                ]
            )
            .is_err()
        );

        // `section user delete <name>` names an entry of the library.
        let outcome = run(&["user", "delete", "Bar"]).unwrap();
        assert_eq!(outcome.lines, ["section user delete \"Bar\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::DeleteUserSection {
                name: "Bar".to_owned(),
            }
        );
        assert!(run(&["user", "delete", "Nope"]).is_err());
        assert!(run(&["user", "delete"]).is_err());

        // `section user export <id>` stores a section of the model, parametric or drawn.
        let outcome = run(&["user", "export", "1"]).unwrap();
        assert_eq!(outcome.lines, ["section user export 1"]);
        assert_eq!(
            only_effect(outcome),
            Effect::ExportUserSection(SectionId::new(1))
        );
        assert!(run(&["user", "export", "9"]).is_err());
        assert!(run(&["user", "bogus"]).is_err());
        assert!(run(&["user", "list", "extra"]).is_err());
    }

    #[test]
    fn the_discard_and_unsaved_lines_close_the_editor_or_ask_first() {
        let model = Model::default();

        // No draft: there is nothing to close.
        assert!(run_with_model("section", &["discard"], &model).is_err());
        assert!(run_with_model("section", &["unsaved", "discard"], &model).is_err());
        assert!(run_with_model("section", &["unsaved", "save"], &model).is_err());

        // A draft the project holds (`unsaved: false`) closes at once.
        let clean = SectionSnapshot {
            open: true,
            name: Some("Bar".to_owned()),
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["discard"], clean.clone(), &model).unwrap();
        assert!(outcome.lines.is_empty());
        assert_eq!(only_effect(outcome), Effect::DiscardSection);
        assert!(run_in_section("section", &["discard", "now"], clean.clone(), &model).is_err());

        // A draft with work the project does not have opens the prompt instead.
        let unsaved = SectionSnapshot {
            unsaved: true,
            ..clean.clone()
        };
        let outcome = run_in_section("section", &["discard"], unsaved.clone(), &model).unwrap();
        assert!(outcome.lines.is_empty());
        assert_eq!(only_effect(outcome), Effect::SectionUnsavedPrompt);

        // The three answers: Save stores into the project and closes, Discard closes, Cancel
        // leaves the draft as it was.
        let outcome =
            run_in_section("section", &["unsaved", "save"], unsaved.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section save \"Bar\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::SaveSection {
                name: "Bar".to_owned(),
                group: None,
                close: true,
            }
        );
        let outcome =
            run_in_section("section", &["unsaved", "discard"], unsaved.clone(), &model).unwrap();
        assert!(outcome.lines.is_empty());
        assert_eq!(only_effect(outcome), Effect::DiscardSection);
        let outcome =
            run_in_section("section", &["unsaved", "cancel"], unsaved.clone(), &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["cancelled - the section was left as it was"]
        );
        assert!(outcome.effects.is_empty());
        // A word that is no answer is refused by the usage line.
        assert!(run_in_section("section", &["unsaved", "later"], unsaved, &model).is_err());
        assert!(run_in_section("section", &["unsaved"], clean, &model).is_err());
    }

    #[test]
    fn section_construction_toggles_the_picked_lines_and_circles() {
        let model = Model::default();
        let mut selection = SectionSelection::default();
        selection.replace(BTreeSet::new(), BTreeSet::from([0, 2]), BTreeSet::from([1]));
        let open = SectionSnapshot {
            open: true,
            lines: 3,
            circles: 2,
            selection: selection.clone(),
            ..SectionSnapshot::default()
        };

        // Nothing picked: the action parks in its *select items* step, like the modifiers - the
        // canvas keeps its pick mode, shows `Select items`, and `Enter` confirms the pick before
        // the action's own line runs. Every action has its own ask.
        let idle = SectionSnapshot {
            open: true,
            lines: 3,
            circles: 2,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["construction"], idle.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["select the lines or circles to toggle"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstructionSelect(ConstructionAction::Toggle)
        );
        let outcome =
            run_in_section("section", &["construction", "on"], idle.clone(), &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["select the lines or circles to make construction"]
        );
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstructionSelect(ConstructionAction::On)
        );
        let outcome =
            run_in_section("section", &["construction", "off"], idle.clone(), &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["select the lines or circles to make contour"]
        );
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstructionSelect(ConstructionAction::Off)
        );
        // A pick of points alone is no pick either: only lines and circles carry a construction
        // state, so the step is armed just the same.
        let mut points = SectionSelection::default();
        points.replace(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::new());
        let outcome = run_in_section(
            "section",
            &["construction", "on"],
            SectionSnapshot {
                selection: points,
                ..idle.clone()
            },
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstructionSelect(ConstructionAction::On)
        );
        // An empty draft holds nothing to pick: refused, like the modifiers.
        let error = run_in_section(
            "section",
            &["construction"],
            SectionSnapshot {
                open: true,
                ..SectionSnapshot::default()
            },
            &model,
        )
        .unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        // `cancel` puts the select items step down - the line `Esc` queues.
        let outcome = run_in_section("section", &["construction", "cancel"], idle, &model).unwrap();
        assert_eq!(outcome.lines, ["section construction cancel"]);
        assert_eq!(only_effect(outcome), Effect::SectionConstructionCancel);

        // With something picked the bare line toggles the pick as a group: nothing is
        // construction yet, so all of it becomes construction.
        let outcome = run_in_section("section", &["construction"], open.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section construction on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstruction {
                lines: BTreeSet::from([0, 2]),
                circles: BTreeSet::from([1]),
                construction: true,
            }
        );
        // A pick that is construction already holds the state `on` asks for: it reports it and
        // changes nothing.
        let built = SectionSnapshot {
            construction_lines: vec![true, false, true],
            construction_circles: vec![false, true],
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["construction", "on"], built.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section construction on"]);
        assert!(outcome.effects.is_empty());

        // That same pick toggles back to contour objects.
        let outcome = run_in_section(
            "section",
            &["construction", "toggle"],
            built.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section construction off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstruction {
                lines: BTreeSet::from([0, 2]),
                circles: BTreeSet::from([1]),
                construction: false,
            }
        );
        // A partly construction pick toggles to construction: only an all-construction pick
        // turns off.
        let mixed = SectionSnapshot {
            construction_lines: vec![true, false, false],
            construction_circles: vec![false, true],
            ..open.clone()
        };
        let outcome = run_in_section("section", &["construction"], mixed, &model).unwrap();
        assert_eq!(outcome.lines, ["section construction on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionConstruction {
                lines: BTreeSet::from([0, 2]),
                circles: BTreeSet::from([1]),
                construction: true,
            }
        );
        // `off` on contour objects is a no-op.
        let outcome =
            run_in_section("section", &["construction", "off"], open.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section construction off"]);
        assert!(outcome.effects.is_empty());

        // A bad action and a closed editor are refused.
        assert!(
            run_in_section("section", &["construction", "flip"], open.clone(), &model).is_err()
        );
        assert!(run_in_section("section", &["construction", "on", "now"], open, &model).is_err());
        let error = run_in_section(
            "section",
            &["construction", "on"],
            SectionSnapshot {
                open: false,
                ..SectionSnapshot::default()
            },
            &model,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn every_section_tool_arms_and_the_unbuilt_ones_say_so() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let line_armed = SectionSnapshot {
            tool: Some(SectionTool::Line),
            ..open.clone()
        };
        let point_armed = SectionSnapshot {
            tool: Some(SectionTool::Point),
            ..open.clone()
        };

        // Naming a tool without an action prints its state, like `model node tool`.
        let outcome = run_in_section("section", &["tool", "line"], line_armed, &model).unwrap();
        assert!(outcome.effects.is_empty(), "naming a tool changes nothing");
        assert_eq!(outcome.lines, ["section tool line on"]);
        assert_eq!(
            run_in_section("section", &["tool", "point"], open.clone(), &model)
                .unwrap()
                .lines,
            ["section tool point off"]
        );

        // `on` arms the tool - the effect carries one tool at a time, so arming one puts the
        // other down (`SectionView::set_tool` does it).
        let outcome =
            run_in_section("section", &["tool", "point", "on"], open.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section tool point on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Point))
        );

        // `off` is what `Esc` queues: every tool down is the editor's selection mode.
        let outcome = run_in_section(
            "section",
            &["tool", "point", "off"],
            point_armed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool point off"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));

        // `toggle` flips the tool it names.
        let outcome = run_in_section(
            "section",
            &["tool", "point", "toggle"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Point))
        );
        let outcome = run_in_section(
            "section",
            &["tool", "point", "toggle"],
            point_armed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));

        // `construction` is not a tool in hand: `section tool construction` names no tool - the
        // construction toggle is the action `section construction`.
        for args in [
            vec!["tool", "construction"],
            vec!["tool", "construction", "on"],
        ] {
            let error = run_in_section("section", &args, open.clone(), &model).unwrap_err();
            assert!(
                error.to_string().contains("`rectangle`"),
                "construction: {error}"
            );
        }

        // `select` is the editor's selection mode: it puts the tool in hand down, and from
        // selection mode it changes nothing.
        let outcome = run_in_section("section", &["tool", "select"], point_armed, &model).unwrap();
        assert_eq!(outcome.lines, ["section tool select"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));
        let outcome = run_in_section("section", &["tool", "select"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty(), "selection mode already");
        assert_eq!(outcome.lines, ["section tool select"]);
        assert!(
            run_in_section("section", &["tool", "select", "off"], open.clone(), &model).is_err()
        );

        // `circle` carries a method: naming one arms it, `toggle`/`off` put it down and the bare
        // form prints the method it holds.
        let outcome = run_in_section(
            "section",
            &["tool", "circle", "diameter"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool circle diameter"]);
        assert_eq!(
            outcome.effects,
            [
                Effect::SectionCircleMethod(CircleMethod::Diameter),
                Effect::SectionTool(Some(SectionTool::Circle)),
            ]
        );
        let circle_armed = SectionSnapshot {
            tool: Some(SectionTool::Circle),
            circle_method: CircleMethod::Diameter,
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["tool", "circle"], circle_armed.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool circle diameter"]);
        let outcome = run_in_section("section", &["tool", "circle"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool circle off"]);
        let outcome = run_in_section(
            "section",
            &["tool", "circle", "3points"],
            circle_armed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool circle 3points"]);
        assert_eq!(
            outcome.effects,
            [Effect::SectionCircleMethod(CircleMethod::ThreePoints)]
        );
        let outcome =
            run_in_section("section", &["tool", "circle", "off"], circle_armed, &model).unwrap();
        assert_eq!(outcome.lines, ["section tool circle off"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));
        let outcome = run_in_section(
            "section",
            &["tool", "circle", "toggle"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool circle center"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Circle))
        );
        assert!(
            run_in_section(
                "section",
                &["tool", "circle", "diameter", "on"],
                open.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section("section", &["tool", "circle", "arc"], open.clone(), &model).is_err()
        );

        // `arc` carries its method the way the circle does: naming one arms the tool with it,
        // `toggle`/`off` put it down and the bare form prints the method it holds.
        let outcome = run_in_section(
            "section",
            &["tool", "arc", "start-center-angle"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool arc start-center-angle"]);
        assert_eq!(
            outcome.effects,
            [
                Effect::SectionArcMethod(ArcMethod::StartCenterAngle),
                Effect::SectionTool(Some(SectionTool::Arc)),
            ]
        );
        let arc_armed = SectionSnapshot {
            tool: Some(SectionTool::Arc),
            arc_method: ArcMethod::StartCenterAngle,
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["tool", "arc"], arc_armed.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool arc start-center-angle"]);
        let outcome = run_in_section("section", &["tool", "arc"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool arc off"]);
        let outcome = run_in_section(
            "section",
            &["tool", "arc", "3points"],
            arc_armed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool arc 3points"]);
        assert_eq!(
            outcome.effects,
            [Effect::SectionArcMethod(ArcMethod::ThreePoints)]
        );
        let outcome =
            run_in_section("section", &["tool", "arc", "off"], arc_armed, &model).unwrap();
        assert_eq!(outcome.lines, ["section tool arc off"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));
        let outcome =
            run_in_section("section", &["tool", "arc", "toggle"], open.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section tool arc 3points"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Arc))
        );
        assert!(
            run_in_section(
                "section",
                &["tool", "arc", "start-center-end", "on"],
                open.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section("section", &["tool", "arc", "spline"], open.clone(), &model).is_err()
        );

        // `fillet` carries its corner the same way: `fillet` or `chamfer` arms it, `toggle`/`off`
        // put it down and the bare form prints the corner it holds.
        let outcome = run_in_section(
            "section",
            &["tool", "fillet", "chamfer"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool fillet chamfer"]);
        assert_eq!(
            outcome.effects,
            [
                Effect::SectionFilletMethod(FilletMethod::Chamfer),
                Effect::SectionTool(Some(SectionTool::Fillet)),
            ]
        );
        let fillet_armed = SectionSnapshot {
            tool: Some(SectionTool::Fillet),
            fillet_method: FilletMethod::Chamfer,
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["tool", "fillet"], fillet_armed.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool fillet chamfer"]);
        let outcome = run_in_section("section", &["tool", "fillet"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool fillet off"]);
        let outcome = run_in_section(
            "section",
            &["tool", "fillet", "fillet"],
            fillet_armed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool fillet fillet"]);
        assert_eq!(
            outcome.effects,
            [Effect::SectionFilletMethod(FilletMethod::Fillet)]
        );
        let outcome =
            run_in_section("section", &["tool", "fillet", "off"], fillet_armed, &model).unwrap();
        assert_eq!(outcome.lines, ["section tool fillet off"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));
        let outcome = run_in_section(
            "section",
            &["tool", "fillet", "toggle"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool fillet fillet"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Fillet))
        );
        assert!(
            run_in_section(
                "section",
                &["tool", "fillet", "chamfer", "on"],
                open.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["tool", "fillet", "bevel"],
                open.clone(),
                &model
            )
            .is_err()
        );

        // A tool is named, not described: a missing or unknown name, an unknown action and a
        // trailing argument are the usage line.
        assert!(run_with_model("section", &["tool"], &model).is_err());
        assert!(run_in_section("section", &["tool", "bolt"], open.clone(), &model).is_err());
        assert!(run_in_section("section", &["tool", "line", "up"], open.clone(), &model).is_err());
        assert!(run_in_section("section", &["tool", "line", "on", "x"], open, &model).is_err());

        // Every icon of the `Geometry` frame is one of these tools, in the order it draws them -
        // the rectangle sits directly left of the circle, and the construction toggle closes the
        // row after the fillet.
        assert_eq!(
            SectionTool::ALL.map(SectionTool::name),
            ["point", "line", "rectangle", "circle", "arc", "fillet"]
        );
        for tool in SectionTool::ALL {
            let name = tool.name();
            assert_eq!(SectionTool::from_name(name), Some(tool));
            assert_eq!(tool.toggle_command(), format!("section tool {name} toggle"));
            assert_eq!(tool.off_command(), format!("section tool {name} off"));
        }
        // Every circle method has a menu line and a name that parses back.
        assert_eq!(
            CircleMethod::ALL.map(CircleMethod::name),
            ["center", "diameter", "3points"]
        );
        for method in CircleMethod::ALL {
            assert_eq!(CircleMethod::from_name(method.name()), Some(method));
            assert_eq!(
                method.command(),
                format!("section tool circle {}", method.name())
            );
        }
        // ... and so does every method of the arc tool.
        assert_eq!(
            ArcMethod::ALL.map(ArcMethod::name),
            ["3points", "start-center-end", "start-center-angle"]
        );
        for method in ArcMethod::ALL {
            assert_eq!(ArcMethod::from_name(method.name()), Some(method));
            assert_eq!(
                method.command(),
                format!("section tool arc {}", method.name())
            );
        }
        // ... and every corner of the fillet tool does too.
        assert_eq!(
            FilletMethod::ALL.map(FilletMethod::name),
            ["fillet", "chamfer"]
        );
        for method in FilletMethod::ALL {
            assert_eq!(FilletMethod::from_name(method.name()), Some(method));
            assert_eq!(
                method.command(),
                format!("section tool fillet {}", method.name())
            );
        }
    }

    #[test]
    fn section_fillet_and_chamfer_take_two_lines_and_a_size() {
        let model = Model::default();
        let edges = SectionSnapshot {
            open: true,
            lines: 3,
            ..SectionSnapshot::default()
        };
        // A fillet is the radius in millimetres; the effect carries the metres the draft stores.
        let outcome = run_in_section(
            "section",
            &["fillet", "1", "2", "10"],
            edges.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section fillet 1 2 10 added"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionFillet {
                method: FilletMethod::Fillet,
                first: 0,
                second: 1,
                size: 0.01,
            }
        );
        // A chamfer is the distance from the corner; its line names its own verb.
        let outcome = run_in_section(
            "section",
            &["chamfer", "2", "3", "7.5"],
            edges.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section chamfer 2 3 7.5 added"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionFillet {
                method: FilletMethod::Chamfer,
                first: 1,
                second: 2,
                size: 0.0075,
            }
        );
        // The two lines are ids the draft holds and have to be two different ones; the size is a
        // positive length in millimetres; without a draft the two lines answer how to open one.
        assert!(run_in_section("section", &["fillet", "1", "2"], edges.clone(), &model).is_err());
        assert!(run_in_section("section", &["fillet"], edges.clone(), &model).is_err());
        assert!(
            run_in_section(
                "section",
                &["fillet", "0", "2", "10"],
                edges.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["fillet", "1", "4", "10"],
                edges.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["fillet", "1", "2", "ten"],
                edges.clone(),
                &model
            )
            .is_err()
        );
        assert!(
            run_in_section("section", &["fillet", "1", "2", "0"], edges.clone(), &model).is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["chamfer", "1", "1", "5"],
                edges.clone(),
                &model
            )
            .is_err()
        );
        let closed = run_in_section(
            "section",
            &["fillet", "1", "2", "10"],
            SectionSnapshot::default(),
            &model,
        )
        .unwrap_err();
        assert!(closed.to_string().contains("section custom"), "{closed}");
    }

    #[test]
    fn section_circle_builds_the_three_methods() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        // Centre and radius: the point and the radius in millimetres.
        let outcome = run_in_section(
            "section",
            &["circle", "center", "10", "20", "5"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section circle (10, 20) R 5 added"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionCircle {
                center: DVec2::new(0.01, 0.02),
                radius: 0.005,
            }
        );
        // Diameter: the centre is the midpoint, the radius half the distance.
        let outcome = run_in_section(
            "section",
            &["circle", "diameter", "0", "0", "100", "0"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section circle (50, 0) R 50 added"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionCircle {
                center: DVec2::new(0.05, 0.0),
                radius: 0.05,
            }
        );
        // Three points: the circumcircle of a right triangle has its centre on the hypotenuse.
        let outcome = run_in_section(
            "section",
            &["circle", "3points", "0", "0", "100", "0", "0", "100"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section circle (50, 50) R 70.710678 added"]);
        match only_effect(outcome) {
            Effect::SectionCircle { center, radius } => {
                assert!((center - DVec2::new(0.05, 0.05)).abs().max_element() < 1e-12);
                assert!((radius - 0.05 * 2.0_f64.sqrt()).abs() < 1e-12);
            }
            other => panic!("unexpected effect {other:?}"),
        }

        // Degenerate geometry is refused: no radius, no diameter and no circle through collinear
        // points.
        for args in [
            vec!["circle", "center", "0", "0", "0"],
            vec!["circle", "center", "0", "0", "-5"],
            vec!["circle", "diameter", "0", "0", "0", "0"],
            vec!["circle", "3points", "0", "0", "50", "0", "100", "0"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Missing, extra and non-numeric arguments are errors too.
        for args in [
            vec!["circle"],
            vec!["circle", "center", "0", "0"],
            vec!["circle", "center", "0", "0", "5", "x"],
            vec!["circle", "center", "a", "0", "5"],
            vec!["circle", "diameter", "0", "0", "1", "1", "x"],
            vec!["circle", "3points", "0", "0", "1", "0", "0", "1", "x"],
            vec!["circle", "arc", "0", "0", "5"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Without a draft the line answers with the way to start one.
        let error =
            run_with_model("section", &["circle", "center", "0", "0", "5"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn section_arc_builds_the_three_methods() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        // Three points: the arc from (100, 0) to (-100, 0) through (0, 100) - the upper half of
        // the circle of radius 100 about the origin.
        let outcome = run_in_section(
            "section",
            &["arc", "3points", "100", "0", "0", "100", "-100", "0"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            ["section arc (100, 0) -> (-100, 0) R 100 added"]
        );
        match only_effect(outcome) {
            Effect::SectionArcAdd { start, end, arc } => {
                assert!((start - DVec2::new(0.1, 0.0)).abs().max_element() < 1e-12);
                assert!((end - DVec2::new(-0.1, 0.0)).abs().max_element() < 1e-12);
                assert!(arc.center.length() < 1e-12, "{:?}", arc.center);
                assert!((arc.radius - 0.1).abs() < 1e-12);
                assert!(arc.ccw);
            }
            other => panic!("unexpected effect {other:?}"),
        }
        // Start, centre, end: the radius is |start - centre|, the end pick is projected onto the
        // circle along its ray and the arc sweeps counter-clockwise from the start to it.
        let outcome = run_in_section(
            "section",
            &[
                "arc", "start", "center", "end", "100", "0", "0", "0", "0", "250",
            ],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            ["section arc (100, 0) -> (0, 100) R 100 added"]
        );
        match only_effect(outcome) {
            Effect::SectionArcAdd { start, end, arc } => {
                assert!((start - DVec2::new(0.1, 0.0)).abs().max_element() < 1e-12);
                assert!(
                    (end - DVec2::new(0.0, 0.1)).abs().max_element() < 1e-9,
                    "{end:?}"
                );
                assert!(arc.ccw);
                assert!((arc.radius - 0.1).abs() < 1e-12);
            }
            other => panic!("unexpected effect {other:?}"),
        }
        // Start, centre, angle: the signed sweep in degrees, positive counter-clockwise.
        let outcome = run_in_section(
            "section",
            &[
                "arc", "start", "center", "angle", "100", "0", "0", "0", "-90",
            ],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            ["section arc (100, 0) -> (0, -100) R 100 added"]
        );
        match only_effect(outcome) {
            Effect::SectionArcAdd { start, end, arc } => {
                assert!((start - DVec2::new(0.1, 0.0)).abs().max_element() < 1e-12);
                assert!(
                    (end - DVec2::new(0.0, -0.1)).abs().max_element() < 1e-9,
                    "{end:?}"
                );
                assert!(!arc.ccw, "a negative sweep turns clockwise");
                assert!((arc.radius - 0.1).abs() < 1e-12);
            }
            other => panic!("unexpected effect {other:?}"),
        }
        // Degenerate geometry is refused: collinear points, a start or an end on the centre, a
        // zero sweep and a whole turn either way.
        for args in [
            vec!["arc", "3points", "0", "0", "50", "0", "100", "0"],
            vec!["arc", "3points", "100", "0", "100", "0", "0", "100"],
            vec![
                "arc", "start", "center", "end", "100", "0", "0", "0", "0", "0",
            ],
            vec![
                "arc", "start", "center", "end", "100", "0", "0", "0", "250", "0",
            ],
            vec![
                "arc", "start", "center", "end", "0", "0", "0", "0", "0", "250",
            ],
            vec!["arc", "start", "center", "angle", "100", "0", "0", "0", "0"],
            vec![
                "arc", "start", "center", "angle", "100", "0", "0", "0", "360",
            ],
            vec![
                "arc", "start", "center", "angle", "100", "0", "0", "0", "-360",
            ],
            vec!["arc", "start", "center", "angle", "100", "0", "0", "0", "x"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Missing, extra and unknown arguments are errors too.
        for args in [
            vec!["arc"],
            vec!["arc", "3points", "0", "0", "50", "0"],
            vec!["arc", "start", "center", "angle", "100", "0", "0", "0"],
            vec![
                "arc", "start", "center", "angle", "100", "0", "0", "0", "90", "x",
            ],
            vec![
                "arc", "start", "mid", "end", "100", "0", "0", "0", "0", "250",
            ],
            vec![
                "arc", "start", "center", "radius", "100", "0", "0", "0", "90",
            ],
            vec!["arc", "spline", "100", "0", "0", "100", "-100", "0"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Without a draft the line answers with the way to start one.
        let error = run_with_model(
            "section",
            &["arc", "3points", "100", "0", "0", "100", "-100", "0"],
            &model,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn section_rectangle_adds_its_four_edges_from_two_opposite_corners() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        // The two opposite corners in any order: the effect carries the low and the high corner
        // and the line prints the rectangle (0, 0) -> (100, 50) whichever way they were typed.
        for args in [
            vec!["rectangle", "0", "0", "100", "50"],
            vec!["rectangle", "100", "50", "0", "0"],
            vec!["rectangle", "100", "0", "0", "50"],
            vec!["rectangle", "0", "50", "100", "0"],
        ] {
            let outcome = run_in_section("section", &args, open.clone(), &model).unwrap();
            assert_eq!(
                outcome.lines,
                ["section rectangle (0, 0) -> (100, 50) added"],
                "{args:?}"
            );
            assert_eq!(
                only_effect(outcome),
                Effect::SectionRectangle {
                    first: DVec2::ZERO,
                    second: DVec2::new(0.1, 0.05),
                },
                "{args:?}"
            );
        }
        // Two corners on one Y or one Z make no rectangle.
        for args in [
            vec!["rectangle", "0", "0", "0", "50"],
            vec!["rectangle", "0", "0", "100", "0"],
            vec!["rectangle", "0", "0", "0", "0"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Missing, extra and non-numeric arguments are errors too.
        for args in [
            vec!["rectangle"],
            vec!["rectangle", "0", "0", "100"],
            vec!["rectangle", "0", "0", "100", "50", "x"],
            vec!["rectangle", "a", "0", "100", "50"],
        ] {
            assert!(
                run_in_section("section", &args, open.clone(), &model).is_err(),
                "{args:?} was accepted"
            );
        }
        // Without a draft the line answers with the way to start one.
        let error =
            run_with_model("section", &["rectangle", "0", "0", "100", "50"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );

        // The tool arms, puts down and toggles like the point and line tools: it has no method
        // menu, so the plain toggle path handles it.
        let outcome = run_in_section(
            "section",
            &["tool", "rectangle", "on"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool rectangle on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Rectangle))
        );
        let armed = SectionSnapshot {
            tool: Some(SectionTool::Rectangle),
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["tool", "rectangle", "off"], armed, &model).unwrap();
        assert_eq!(outcome.lines, ["section tool rectangle off"]);
        assert_eq!(only_effect(outcome), Effect::SectionTool(None));
        let outcome = run_in_section(
            "section",
            &["tool", "rectangle", "toggle"],
            open.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section tool rectangle on"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Rectangle))
        );
        let outcome = run_in_section("section", &["tool", "rectangle"], open, &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section tool rectangle off"]);
    }

    #[test]
    fn delete_in_the_section_editor_removes_the_picked_objects() {
        let model = Model::default();
        let mut selection = SectionSelection::default();
        selection.replace(BTreeSet::from([0, 2]), BTreeSet::from([1]), BTreeSet::new());
        let front = SectionSnapshot {
            open: true,
            front: true,
            ..SectionSnapshot::default()
        };
        let picked = SectionSnapshot {
            selection,
            ..front.clone()
        };

        // With the section editor in front, `delete` removes the draft's pick and says what went.
        let outcome = run_in_section("delete", &[], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["2 points and 1 line removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::from([0, 2]),
                lines: BTreeSet::from([1]),
                circles: BTreeSet::new(),
            }
        );
        // One kind alone is named alone.
        let mut only_line = SectionSelection::default();
        only_line.replace(BTreeSet::new(), BTreeSet::from([1]), BTreeSet::new());
        let outcome = run_in_section(
            "delete",
            &[],
            SectionSnapshot {
                selection: only_line,
                ..front.clone()
            },
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["1 line removed"]);
        let mut only_points = SectionSelection::default();
        only_points.replace(BTreeSet::from([0, 1, 2]), BTreeSet::new(), BTreeSet::new());
        let outcome = run_in_section(
            "delete",
            &[],
            SectionSnapshot {
                selection: only_points,
                ..front.clone()
            },
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["3 points removed"]);

        // Nothing picked in the section editor is not an error: the line says so and changes
        // nothing.
        let outcome = run_in_section("delete", &[], front, &model).unwrap();
        assert_eq!(outcome.lines, [NO_SECTION_SELECTED]);
        assert!(outcome.effects.is_empty());

        // With the 3D view in front the same line leaves the draft pick alone and deletes the 3D
        // selection instead - which is empty here.
        let behind = SectionSnapshot {
            front: false,
            ..picked
        };
        let outcome = run_in_section("delete", &[], behind, &model).unwrap();
        assert_eq!(outcome.lines, [NO_SELECTION_TO_DELETE]);
        assert!(outcome.effects.is_empty());
    }

    #[test]
    fn section_axes_shows_and_hides_the_section_gizmo() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let on = SectionSnapshot {
            axes: true,
            ..open.clone()
        };

        // Naming the gizmo prints its state and changes nothing.
        let outcome = run_in_section("section", &["axes"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section axes off"]);
        let outcome = run_in_section("section", &["axes"], on.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section axes on"]);

        // `on`, `off` and `toggle` flip it; a state it already holds changes nothing.
        let outcome = run_in_section("section", &["axes", "on"], open.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section axes on"]);
        assert_eq!(only_effect(outcome), Effect::SectionAxes(true));
        let outcome = run_in_section("section", &["axes", "on"], on.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section axes on"]);
        let outcome = run_in_section("section", &["axes", "off"], on.clone(), &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionAxes(false));
        let outcome = run_in_section("section", &["axes", "off"], open.clone(), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section axes off"]);
        let outcome = run_in_section("section", &["axes", "toggle"], open.clone(), &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionAxes(true));
        let outcome = run_in_section("section", &["axes", "toggle"], on, &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionAxes(false));

        // Without a draft there is nothing to draw axes on; an unknown action and a trailing
        // argument are the usage line.
        let error = run_with_model("section", &["axes"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
        assert!(run_with_model("section", &["axes", "on"], &model).is_err());
        assert!(run_in_section("section", &["axes", "up"], open.clone(), &model).is_err());
        assert!(run_in_section("section", &["axes", "on", "x"], open, &model).is_err());
    }

    #[test]
    fn section_center_cog_queues_the_view_effect() {
        let model = Model::default();
        // A closed contour with a centroid off the origin: the line echoes itself and asks the
        // view to centre the whole draft on that centroid.
        let centred = SectionSnapshot {
            open: true,
            points: 4,
            lines: 4,
            centroid: Some(DVec2::new(0.1, 0.05)),
            ..SectionSnapshot::default()
        };
        let outcome =
            run_in_section("section", &["center", "cog"], centred.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section center cog"]);
        assert_eq!(only_effect(outcome), Effect::SectionCenter);

        // No closed contour encloses an area: there is no centroid to move onto the origin.
        let no_area = SectionSnapshot {
            centroid: None,
            ..centred.clone()
        };
        let error = run_in_section("section", &["center", "cog"], no_area, &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_AREA));

        // No draft open at all.
        let error = run_with_model("section", &["center", "cog"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );

        // The sub-command takes the one word, and it is `cog`.
        for args in [
            vec!["center"],
            vec!["center", "origin"],
            vec!["center", "cog", "x"],
        ] {
            assert!(
                run_in_section("section", &args, centred.clone(), &model).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn section_zoom_all_queues_the_view_effect() {
        let model = Model::default();
        // A draft holding something to fit: the line echoes itself and asks the view to fit.
        let drawn = SectionSnapshot {
            open: true,
            points: 2,
            lines: 1,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["zoom", "all"], drawn.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section zoom all"]);
        assert_eq!(only_effect(outcome), Effect::SectionZoomAll);

        // An empty draft has nothing to fit the view to.
        let empty = SectionSnapshot {
            points: 0,
            lines: 0,
            ..drawn.clone()
        };
        let error = run_in_section("section", &["zoom", "all"], empty, &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));

        // No draft open at all.
        let error = run_with_model("section", &["zoom", "all"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );

        // The sub-command takes the one word, and it is `all`.
        for args in [vec!["zoom"], vec!["zoom", "here"], vec!["zoom", "all", "x"]] {
            assert!(
                run_in_section("section", &args, drawn.clone(), &model).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn section_arc_moves_the_middle_and_centre_handles_of_an_arc_edge() {
        let model = Model::default();
        // Two lines, the second an arc edge: line 2 (id 2) is the arc.
        let draft = SectionSnapshot {
            open: true,
            lines: 3,
            arcs: vec![1],
            ..SectionSnapshot::default()
        };
        // `section arc line <id> middle|center <y> <z>`: the effect carries the 0-based line, the
        // handle and the coordinates in SI metres; the outcome line is the canonical form.
        let outcome = run_in_section(
            "section",
            &["arc", "line", "2", "middle", "50", "90"],
            draft.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section arc line 2 middle 50 90"]);
        let Effect::SectionArcHandle { line, handle, at } = only_effect(outcome) else {
            panic!("`section arc` did not move a handle");
        };
        assert_eq!(line, 1);
        assert_eq!(handle, ArcHandle::Middle);
        assert!((at - DVec2::new(0.05, 0.09)).length() < 1e-12);

        let outcome = run_in_section(
            "section",
            &["arc", "line", "2", "center", "60", "50"],
            draft.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section arc line 2 center 60 50"]);
        let Effect::SectionArcHandle { handle, .. } = only_effect(outcome) else {
            panic!("`section arc` did not move a handle");
        };
        assert_eq!(handle, ArcHandle::Center);

        // A straight line has no handle, an id the draft does not hold is refused, an unknown
        // handle or a bad coordinate is the usage line, and without a draft the line says how to
        // start one.
        let error = run_in_section(
            "section",
            &["arc", "line", "1", "middle", "10", "10"],
            draft.clone(),
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("an arc edge"), "{error}");
        let error = run_in_section(
            "section",
            &["arc", "line", "9", "middle", "10", "10"],
            draft.clone(),
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("from 1"), "{error}");
        for args in [
            vec!["arc", "line", "2"],
            vec!["arc", "line", "2", "middle"],
            vec!["arc", "line", "2", "end", "10", "10"],
            vec!["arc", "line", "2", "middle", "x", "10"],
            vec!["arc", "curve", "2", "middle", "10", "10"],
        ] {
            assert!(
                run_in_section("section", &args, draft.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        let error = run_with_model(
            "section",
            &["arc", "line", "2", "middle", "10", "10"],
            &model,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn the_section_editor_takes_points_selection_and_moves() {
        let model = Model::default();
        let open = || SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };

        // A point is one effect, in SI metres; a typed coordinate and a click mean the same.
        let outcome = run_in_section("section", &["point", "10", "5"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section point 10 5"]);
        let Effect::SectionPoint { at } = only_effect(outcome) else {
            panic!("`section point` did not place a point");
        };
        assert!((at - DVec2::new(0.01, 0.005)).length() < 1e-12);
        // Without a draft the line says how to start one; a missing or unreadable coordinate is
        // refused.
        let error = run_with_model("section", &["point", "10", "5"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
        assert!(run_in_section("section", &["point", "10"], open(), &model).is_err());
        assert!(run_in_section("section", &["point", "x", "5"], open(), &model).is_err());

        // `section select` names ids 1-based and replaces, adds, removes and toggles - the line a
        // click, a box and a lasso all queue.
        let draft = SectionSnapshot {
            open: true,
            points: 3,
            lines: 2,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section(
            "section",
            &["select", "point", "1", "3", "line", "2"],
            draft.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section select point 1 3 line 2"]);
        let Effect::SectionSelect { points, lines, .. } = only_effect(outcome) else {
            panic!("`section select` did not pick");
        };
        assert_eq!(points, BTreeSet::from([0, 2]));
        assert_eq!(lines, BTreeSet::from([1]));

        let mut selection = SectionSelection::default();
        selection.replace(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
        let picked = SectionSnapshot {
            selection,
            ..draft.clone()
        };
        // A bare form prints what is picked.
        assert_eq!(
            run_in_section("section", &["select"], picked.clone(), &model)
                .unwrap()
                .lines,
            ["section select point 1 line 2"]
        );
        for (args, expected) in [
            (
                vec!["select", "point", "2", "add"],
                "section select point 1 2 line 2",
            ),
            (
                vec!["select", "point", "1", "remove"],
                "section select line 2",
            ),
            (
                vec!["select", "point", "1", "toggle"],
                "section select line 2",
            ),
            (
                vec!["select", "line", "2", "toggle"],
                "section select point 1",
            ),
        ] {
            assert_eq!(
                run_in_section("section", &args, picked.clone(), &model)
                    .unwrap()
                    .lines,
                [expected],
                "{args:?}"
            );
        }
        // `clear` empties it.
        let outcome = run_in_section("section", &["select", "clear"], picked, &model).unwrap();
        assert_eq!(outcome.lines, ["section select clear"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionSelect {
                points: BTreeSet::new(),
                lines: BTreeSet::new(),
                circles: BTreeSet::new(),
            }
        );
        // An id the draft does not hold, `0`, an id with no kind in front of it and an unknown
        // mode are refused; so is any of them without a draft.
        for args in [
            vec!["select", "point", "4"],
            vec!["select", "point", "0"],
            vec!["select", "1"],
            vec!["select", "point", "1", "drop"],
        ] {
            assert!(
                run_in_section("section", &args, draft.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        assert!(run_with_model("section", &["select", "point", "1"], &model).is_err());

        // `section move by` translates the moved set - the picked points and both ends of the
        // picked lines - as one effect, in SI metres.
        let moving = SectionSnapshot {
            open: true,
            points: 3,
            lines: 1,
            moved: vec![0, 1, 2],
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section(
            "section",
            &["move", "by", "10", "-5"],
            moving.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["3 points moved by (10, -5)"]);
        let Effect::SectionMove { points, by } = only_effect(outcome) else {
            panic!("`section move by` did not move");
        };
        assert_eq!(points, [0, 1, 2]);
        assert!((by - DVec2::new(0.01, -0.005)).length() < 1e-12);
        // Nothing picked, a zero offset, a missing `by` and no draft are refused.
        let error =
            run_in_section("section", &["move", "by", "10", "0"], open(), &model).unwrap_err();
        assert!(error.to_string().contains("nothing is selected"), "{error}");
        assert!(
            run_in_section("section", &["move", "by", "0", "0"], moving.clone(), &model).is_err()
        );
        // The bare form arms the graphical move: on an empty draft there is nothing to move,
        // with a pick it asks for its origin, and with nothing picked it asks for the items
        // first - the canvas' select items step.
        let error = run_in_section("section", &["move"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        let drawn = SectionSnapshot {
            open: true,
            points: 4,
            lines: 3,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["move"], drawn, &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_MOVE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Move)
        );
        let outcome = run_in_section("section", &["move"], moving.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_MOVE_ORIGIN]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Move)
        );
        assert!(run_in_section("section", &["move", "10", "0"], moving, &model).is_err());
        assert!(run_with_model("section", &["move", "by", "10", "0"], &model).is_err());
    }

    #[test]
    fn the_section_rotate_and_scale_modifiers_arm_and_edit_the_pick() {
        let model = Model::default();
        let open = || SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let picked = {
            let mut selection = SectionSelection::default();
            selection.replace(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
            SectionSnapshot {
                open: true,
                points: 3,
                lines: 2,
                selection,
                moved: vec![0, 1, 2],
                ..SectionSnapshot::default()
            }
        };

        // `section rotate`: the bare form arms the gesture; the valued form turns the moved set
        // about the centre in millimetres by an angle in degrees, positive counter-clockwise.
        let outcome = run_in_section("section", &["rotate"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ROTATE_CENTER]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Rotate)
        );
        // With nothing picked the bare form parks in the select items step instead.
        let drawn = || SectionSnapshot {
            open: true,
            points: 3,
            lines: 2,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["rotate"], drawn(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_ROTATE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Rotate)
        );
        // The valued form still needs something picked.
        let error =
            run_in_section("section", &["rotate", "0", "0", "90"], drawn(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_SELECTED));
        let outcome = run_in_section(
            "section",
            &["rotate", "10", "-5", "90"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section rotate 10 -5 90"]);
        let Effect::SectionRotate {
            points,
            about,
            angle,
        } = only_effect(outcome)
        else {
            panic!("`section rotate` did not turn");
        };
        assert_eq!(points, [0, 1, 2]);
        assert!((about - DVec2::new(0.01, -0.005)).length() < 1e-12);
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        // `off` puts the gesture down and needs no pick.
        let outcome = run_in_section("section", &["rotate", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section rotate off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Rotate)
        );
        // A zero sweep, a whole turn, an unreadable angle, the wrong number of arguments and an
        // empty pick are refused; without a draft the line says how to start one.
        for args in [
            vec!["rotate", "0", "0", "0"],
            vec!["rotate", "0", "0", "360"],
            vec!["rotate", "0", "0", "-180", "1"],
            vec!["rotate", "0", "0", "x"],
            vec!["rotate", "0", "0"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        let error = run_in_section("section", &["rotate"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        assert!(run_with_model("section", &["rotate", "0", "0", "90"], &model).is_err());

        // `section scale`: the bare form arms the gesture; the valued form scales the moved set
        // about the base point by a positive factor other than one.
        let outcome = run_in_section("section", &["scale"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_SCALE_BASE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Scale)
        );
        let outcome = run_in_section("section", &["scale"], drawn(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_SCALE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Scale)
        );
        let error =
            run_in_section("section", &["scale", "0", "0", "2"], drawn(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_SELECTED));
        let outcome =
            run_in_section("section", &["scale", "0", "0", "2"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section scale 0 0 2"]);
        let Effect::SectionScale {
            points,
            about,
            factor,
        } = only_effect(outcome)
        else {
            panic!("`section scale` did not scale");
        };
        assert_eq!(points, [0, 1, 2]);
        assert!((about - DVec2::ZERO).length() < 1e-12);
        assert!((factor - 2.0).abs() < 1e-12);
        let outcome = run_in_section("section", &["scale", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section scale off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Scale)
        );
        for args in [
            vec!["scale", "0", "0", "0"],
            vec!["scale", "0", "0", "-2"],
            vec!["scale", "0", "0", "1"],
            vec!["scale", "0", "0", "x"],
            vec!["scale", "0", "0"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        let error = run_in_section("section", &["scale"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        assert!(run_with_model("section", &["scale", "0", "0", "2"], &model).is_err());
    }

    #[test]
    fn the_section_symmetry_and_copy_modifiers_arm_and_edit_the_pick() {
        let model = Model::default();
        let open = || SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let picked = {
            let mut selection = SectionSelection::default();
            selection.replace(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
            SectionSnapshot {
                open: true,
                points: 3,
                lines: 2,
                selection,
                moved: vec![0, 1, 2],
                ..SectionSnapshot::default()
            }
        };

        // `section symmetry`: the bare form arms the two-point axis pick; the valued form mirrors
        // a copy of the picked points and lines across the axis and keeps the originals.
        let drawn = || SectionSnapshot {
            open: true,
            points: 3,
            lines: 2,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["symmetry"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_SYMMETRY_AXIS]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Symmetry)
        );
        // With nothing picked the bare form parks in the select items step instead.
        let outcome = run_in_section("section", &["symmetry"], drawn(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_SYMMETRY]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Symmetry)
        );
        let error = run_in_section(
            "section",
            &["symmetry", "0", "0", "0", "100"],
            drawn(),
            &model,
        )
        .unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_SELECTED));
        let outcome = run_in_section(
            "section",
            &["symmetry", "0", "0", "0", "100"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section symmetry 0 0 0 100"]);
        let Effect::SectionSymmetry {
            points,
            lines,
            axis,
        } = only_effect(outcome)
        else {
            panic!("`section symmetry` did not mirror");
        };
        assert_eq!(points, [0, 1, 2]);
        assert_eq!(lines, [1]);
        assert!((axis[0] - DVec2::ZERO).length() < 1e-12);
        assert!((axis[1] - DVec2::new(0.0, 0.1)).length() < 1e-12);
        let outcome = run_in_section("section", &["symmetry", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section symmetry off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Symmetry)
        );
        for args in [
            vec!["symmetry", "0", "0", "0", "0"],
            vec!["symmetry", "0", "0", "0", "x"],
            vec!["symmetry", "0", "0", "0"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        let error = run_in_section("section", &["symmetry"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        assert!(run_with_model("section", &["symmetry", "0", "0", "0", "100"], &model).is_err());

        // `section copy`: the bare form arms the origin pick; `by` copies the picked geometry at
        // the offset, the twin of `section move by`.
        let outcome = run_in_section("section", &["copy"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_COPY_ORIGIN]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Copy)
        );
        let outcome = run_in_section("section", &["copy"], drawn(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_COPY]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Copy)
        );
        let error =
            run_in_section("section", &["copy", "by", "10", "0"], drawn(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_SELECTED));
        let outcome = run_in_section(
            "section",
            &["copy", "by", "10", "0"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section copy by 10 0"]);
        let Effect::SectionCopy { points, lines, by } = only_effect(outcome) else {
            panic!("`section copy by` did not copy");
        };
        assert_eq!(points, [0, 1, 2]);
        assert_eq!(lines, [1]);
        assert!((by - DVec2::new(0.01, 0.0)).length() < 1e-12);
        let outcome = run_in_section("section", &["copy", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section copy off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Copy)
        );
        for args in [
            vec!["copy", "by", "0", "0"],
            vec!["copy", "by", "10"],
            vec!["copy", "10", "0"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        let error = run_in_section("section", &["copy"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        assert!(run_with_model("section", &["copy", "by", "10", "0"], &model).is_err());
    }

    #[test]
    fn the_section_offset_modifier_arms_and_offsets_the_pick() {
        let model = Model::default();
        let open = || SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let drawn = SectionSnapshot {
            open: true,
            points: 3,
            lines: 2,
            ..SectionSnapshot::default()
        };
        let picked = {
            let mut selection = SectionSelection::default();
            selection.replace(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
            SectionSnapshot {
                open: true,
                points: 3,
                lines: 2,
                selection,
                moved: vec![0, 1, 2],
                ..SectionSnapshot::default()
            }
        };
        // The bare form arms the offset gesture: with a pick it asks for the distance, with
        // nothing picked it parks in the select items step first.
        let outcome = run_in_section("section", &["offset"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_OFFSET_DISTANCE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Offset)
        );
        let outcome = run_in_section("section", &["offset"], drawn.clone(), &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_OFFSET]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Offset)
        );
        // `off` puts the gesture down.
        let outcome = run_in_section("section", &["offset", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section offset off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Offset)
        );
        // The valued form offsets the pick by the signed distance, positive on the outer side.
        let outcome = run_in_section("section", &["offset", "5"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section offset 5"]);
        let Effect::SectionOffset {
            points,
            lines,
            distance,
        } = only_effect(outcome)
        else {
            panic!("`section offset 5` did not offset");
        };
        assert_eq!(points, [0, 1, 2]);
        assert_eq!(lines, [1]);
        assert!((distance - 0.005).abs() < 1e-12, "{distance}");
        // A negative value is the inner side, at the same size.
        let outcome =
            run_in_section("section", &["offset", "-2.5"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section offset -2.5"]);
        let Effect::SectionOffset { distance, .. } = only_effect(outcome) else {
            panic!("`section offset -2.5` did not offset");
        };
        assert!((distance + 0.0025).abs() < 1e-12, "{distance}");
        // A zero distance, a value that is not a number and a form with two values are refused.
        for args in [
            vec!["offset", "0"],
            vec!["offset", "x"],
            vec!["offset", "5", "5"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        // Without a pick the valued form has nothing to offset.
        let error = run_in_section("section", &["offset", "5"], drawn, &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_SELECTED));
        // An empty draft has nothing to arm, and without a draft the verb answers how to start.
        let error = run_in_section("section", &["offset"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        assert!(run_with_model("section", &["offset", "5"], &model).is_err());
    }

    #[test]
    fn the_section_draft_selects_and_deletes_circles() {
        let model = Model::default();
        let draft = SectionSnapshot {
            open: true,
            points: 2,
            circles: 2,
            ..SectionSnapshot::default()
        };
        // `circle <id>` is a group of `section select`, the ids 1-based like every other id.
        let outcome =
            run_in_section("section", &["select", "circle", "2"], draft.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section select circle 2"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionSelect {
                points: BTreeSet::new(),
                lines: BTreeSet::new(),
                circles: BTreeSet::from([1]),
            }
        );
        // A pick of circles prints in points, lines, circles order; `add`, `remove` and `toggle`
        // act on it like on any other kind.
        let mut selection = SectionSelection::default();
        selection.replace(BTreeSet::from([0]), BTreeSet::new(), BTreeSet::from([0]));
        let picked = SectionSnapshot {
            selection,
            ..draft.clone()
        };
        assert_eq!(
            run_in_section("section", &["select"], picked.clone(), &model)
                .unwrap()
                .lines,
            ["section select point 1 circle 1"]
        );
        for (args, expected) in [
            (
                vec!["select", "circle", "2", "add"],
                "section select point 1 circle 1 2",
            ),
            (
                vec!["select", "circle", "1", "toggle"],
                "section select point 1",
            ),
            (
                vec!["select", "point", "1", "remove"],
                "section select circle 1",
            ),
        ] {
            assert_eq!(
                run_in_section("section", &args, picked.clone(), &model)
                    .unwrap()
                    .lines,
                [expected],
                "{args:?}"
            );
        }
        // A circle id the draft does not hold is refused.
        assert!(
            run_in_section("section", &["select", "circle", "3"], draft.clone(), &model).is_err()
        );

        // `delete` with a circle picked removes the circle and says so.
        let mut circles = SectionSelection::default();
        circles.replace(BTreeSet::new(), BTreeSet::new(), BTreeSet::from([1]));
        let picked_circle = SectionSnapshot {
            selection: circles,
            front: true,
            ..draft.clone()
        };
        let outcome = run_in_section("delete", &[], picked_circle, &model).unwrap();
        assert_eq!(outcome.lines, ["1 circle removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::new(),
                lines: BTreeSet::new(),
                circles: BTreeSet::from([1]),
            }
        );
        // The explicit form of `section erase` names circles too.
        let outcome =
            run_in_section("section", &["erase", "circle", "1"], draft.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["1 circle removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::new(),
                lines: BTreeSet::new(),
                circles: BTreeSet::from([0]),
            }
        );
        // The console words add up across kinds.
        let mut mixed = SectionSelection::default();
        mixed.replace(
            BTreeSet::from([0]),
            BTreeSet::from([0]),
            BTreeSet::from([0, 1]),
        );
        let outcome = run_in_section(
            "delete",
            &[],
            SectionSnapshot {
                selection: mixed,
                front: true,
                ..draft
            },
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["1 point, 1 line and 2 circles removed"]);
    }

    #[test]
    fn the_section_erase_modifier_removes_the_pick_or_asks_for_the_items() {
        let model = Model::default();
        let open = || SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let drawn = SectionSnapshot {
            open: true,
            points: 3,
            lines: 2,
            ..SectionSnapshot::default()
        };
        let picked = {
            let mut selection = SectionSelection::default();
            selection.replace(BTreeSet::from([0]), BTreeSet::from([1]), BTreeSet::new());
            SectionSnapshot {
                open: true,
                points: 3,
                lines: 2,
                selection,
                moved: vec![0, 1, 2],
                ..SectionSnapshot::default()
            }
        };
        // With nothing picked the bare form parks in the select items step - the canvas keeps its
        // pick mode and `Enter` confirms the pick, which removes it then ...
        let outcome = run_in_section("section", &["erase"], drawn, &model).unwrap();
        assert_eq!(outcome.lines, [SELECT_ITEMS_ERASE]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionArm(SectionModifier::Erase)
        );
        // ... and an empty draft has nothing to erase.
        let error = run_in_section("section", &["erase"], open(), &model).unwrap_err();
        assert_eq!(error, CommandError::Unavailable(NO_SECTION_GEOMETRY));
        // With a pick the bare line removes it at once - the very line `delete` is.
        let outcome = run_in_section("section", &["erase"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["1 point and 1 line removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::from([0]),
                lines: BTreeSet::from([1]),
                circles: BTreeSet::new(),
            }
        );
        // The explicit form names the ids, 1-based, like every other id of a `section` line: it is
        // the scripted form of the same removal.
        let outcome = run_in_section(
            "section",
            &["erase", "point", "1", "line", "2"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["1 point and 1 line removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::from([0]),
                lines: BTreeSet::from([1]),
                circles: BTreeSet::new(),
            }
        );
        let outcome =
            run_in_section("section", &["erase", "line", "2"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["1 line removed"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionRemove {
                points: BTreeSet::new(),
                lines: BTreeSet::from([1]),
                circles: BTreeSet::new(),
            }
        );
        let outcome = run_in_section("section", &["erase", "off"], open(), &model).unwrap();
        assert_eq!(outcome.lines, ["section erase off"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionModifierOff(SectionModifier::Erase)
        );
        // An id with no kind and an id the draft does not hold are refused, and so is any form
        // without a draft open.
        for args in [
            vec!["erase", "1"],
            vec!["erase", "point", "9"],
            vec!["erase", "point"],
        ] {
            assert!(
                run_in_section("section", &args, picked.clone(), &model).is_err(),
                "{args:?}"
            );
        }
        assert!(run_with_model("section", &["erase"], &model).is_err());
    }

    #[test]
    fn a_custom_section_is_named_uniquely_and_drawn_edge_by_edge() {
        let model = model_with_a_section();
        // The name a user types is made unique in the model, exactly like a group's.
        let outcome = run_with_model("section", &["custom", "Bar"], &model).unwrap();
        assert_eq!(outcome.lines, ["custom section \"Bar 2\" opened"]);
        let Effect::SectionEditor(open) = only_effect(outcome) else {
            panic!("`section custom <name>` did not open the editor");
        };
        assert_eq!(open.name, "Bar 2");
        // A blank name is refused like any other record's.
        assert!(run_with_model("section", &["custom", "\"\""], &model).is_err());

        // `section line` needs an open draft: without one it says how to start.
        let error = run_with_model("section", &["line", "0", "0", "100", "0"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );

        // With one open, an edge typed in millimetres is one effect in SI metres.
        let outcome =
            run_in_custom_section("section", &["line", "0", "0", "100", "0"], &model).unwrap();
        assert_eq!(outcome.lines, ["section line (0, 0) -> (100, 0) added"]);
        let Effect::SectionLine { start, end } = only_effect(outcome) else {
            panic!("`section line` did not append an edge");
        };
        assert_eq!(start, DVec2::ZERO);
        assert!((end - DVec2::new(0.1, 0.0)).length() < 1e-12);

        // An edge of no length and an unreadable coordinate are refused, not drawn.
        assert!(
            run_in_custom_section("section", &["line", "0", "0", "0", "0"], &model).is_err(),
            "two different points make an edge"
        );
        assert!(
            run_in_custom_section("section", &["line", "0", "0", "x", "0"], &model).is_err(),
            "a coordinate is a number"
        );
        assert!(run_in_custom_section("section", &["line", "0", "0"], &model).is_err());
    }

    #[test]
    fn a_custom_section_is_closed_on_the_open_end_its_chain_started_from() {
        // No draft: the line answers how to start one.
        let error = run_with_model("section", &["close"], &Model::default()).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );

        // The line the editor computed is queued as the line a user could have typed.
        let close = ContourClose::Line {
            start: DVec2::new(0.1, 0.0),
            end: DVec2::ZERO,
        };
        let outcome = run_closing(close).unwrap();
        assert_eq!(outcome.lines, ["section line (100, 0) -> (0, 0) added"]);
        let effect = only_effect(outcome);
        assert_eq!(
            effect,
            Effect::SectionClose {
                start: DVec2::new(0.1, 0.0),
                end: DVec2::ZERO
            }
        );

        // A closed contour adds nothing, and says so.
        let outcome = run_closing(ContourClose::AlreadyClosed).unwrap();
        assert_eq!(outcome.lines, ["the contour is already closed"]);
        assert!(outcome.effects.is_empty());
        let outcome = run_closing(ContourClose::Nothing).unwrap();
        assert_eq!(outcome.lines, ["nothing to close"]);
        assert!(outcome.effects.is_empty());

        // `finish` is gone: the line is no command any more.
        assert!(run_with_model("section", &["finish"], &Model::default()).is_err());
        assert!(run_in_custom_section("section", &["finish"], &Model::default()).is_err());
        assert!(run_with_model("section", &["close", "now"], &Model::default()).is_err());
    }

    /// Runs `section close` against a snapshot that knows what closing would add.
    fn run_closing(close: ContourClose) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let model = Model::default();
        let context = CommandContext {
            section: SectionSnapshot {
                open: true,
                ..SectionSnapshot::default()
            },
            section_close: Some(close),
            ..context_of(&registry, &model)
        };
        let spec = registry.find("section").expect("command is registered");
        (spec.run)(&context, &["close".to_owned()])
    }

    #[test]
    fn a_group_is_bound_to_a_section_and_a_section_in_use_cannot_go() {
        let model = model_with_a_section();
        let outcome = run_with_model("model", &["group", "section", "1", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["group 1 section 1"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateGroup { before, after } = edit else {
            panic!("`model group section` did not update the group: {edit:?}");
        };
        assert_eq!(before.section, None);
        assert_eq!(after.section, Some(SectionId::new(1)));

        // A group made of the section is not a change; `none` clears it.
        let mut bound = model.clone();
        let before = bound
            .group(GroupId::new(1))
            .expect("the default group")
            .clone();
        bound
            .apply(&ModelEdit::UpdateGroup {
                before: before.clone(),
                after: before.with_section(Some(SectionId::new(1))),
            })
            .expect("the section exists");
        let outcome = run_with_model("model", &["group", "section", "1", "1"], &bound).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["group 1 section 1"]);
        let outcome = run_with_model("model", &["group", "section", "1", "none"], &bound).unwrap();
        assert_eq!(outcome.lines, ["group 1 section none"]);

        // A section a group is made of cannot go, and an unknown one is refused.
        let error = run_with_model("section", &["delete", "1"], &bound).unwrap_err();
        assert!(error.to_string().contains("no group uses"), "{error}");
        let error = run_with_model("model", &["group", "section", "1", "9"], &model).unwrap_err();
        assert!(error.to_string().contains("section"), "{error}");
    }

    /// The mesh sub-commands of `section`: the draft's density, mesh and local edits, plus the
    /// mesh tool and the save/edit lines - each one a command with its effect.
    #[test]
    fn the_section_mesh_commands_queue_their_effects() {
        let model = Model::default();
        // `size` is millimetres, like the rest of the editor, and refuses a target below 0.1 mm.
        let outcome = run_in_custom_section("section", &["mesh", "size", "5"], &model).unwrap();
        assert_eq!(outcome.lines, ["section mesh size 5"]);
        assert_eq!(only_effect(outcome), Effect::SectionMeshSize(0.005));
        assert!(run_in_custom_section("section", &["mesh", "size", "0.05"], &model).is_err());
        assert!(run_in_custom_section("section", &["mesh", "size", "wide"], &model).is_err());

        let outcome = run_in_custom_section("section", &["mesh", "generate"], &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionMeshGenerate);
        assert!(run_in_custom_section("section", &["mesh", "generate", "now"], &model).is_err());
        // The mesh is derived from the draft: there is no verb that drops it.
        assert!(run_in_custom_section("section", &["mesh", "clear"], &model).is_err());

        // `show` toggles from the state the snapshot holds; a toggle that changes nothing queues
        // no effect and still prints the state.
        let shown = |mesh_shown| SectionSnapshot {
            open: true,
            mesh_shown,
            ..SectionSnapshot::default()
        };
        let outcome =
            run_in_section("section", &["mesh", "show", "toggle"], shown(false), &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionMeshShow(true));
        let outcome =
            run_in_section("section", &["mesh", "show", "toggle"], shown(true), &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionMeshShow(false));
        let outcome = run_in_section("section", &["mesh", "show"], shown(true), &model).unwrap();
        assert!(outcome.effects.is_empty());
        assert_eq!(outcome.lines, ["section mesh show on"]);

        // The local edits: millimetre coordinates, an optional `size` word, and a mesh to edit.
        let meshed = SectionSnapshot {
            open: true,
            mesh: true,
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section(
            "section",
            &["mesh", "refine", "node", "10", "20"],
            meshed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshRefineNode {
                at: DVec2::new(0.01, 0.02),
                size: None,
            }
        );
        let outcome = run_in_section(
            "section",
            &["mesh", "refine", "node", "10", "20", "size", "2"],
            meshed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshRefineNode {
                at: DVec2::new(0.01, 0.02),
                size: Some(0.002),
            }
        );
        let outcome = run_in_section(
            "section",
            &["mesh", "add", "node", "30", "40"],
            meshed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshAddNode {
                at: DVec2::new(0.03, 0.04),
                size: None,
            }
        );
        let outcome = run_in_section(
            "section",
            &["mesh", "remove", "node", "30", "40"],
            meshed.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshRemoveNode {
                at: DVec2::new(0.03, 0.04),
            }
        );
        // `refine` and `remove` need a mesh - a closed contour; `add` checks the material in the
        // editor instead of the snapshot.
        let unmeshed = SectionSnapshot {
            open: true,
            ..SectionSnapshot::default()
        };
        let error = run_in_section(
            "section",
            &["mesh", "refine", "node", "0", "0"],
            unmeshed.clone(),
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("no mesh"), "{error}");
        assert!(
            run_in_section(
                "section",
                &["mesh", "remove", "node", "0", "0"],
                unmeshed.clone(),
                &model,
            )
            .is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["mesh", "add", "node", "10", "20"],
                unmeshed,
                &model
            )
            .is_ok()
        );
        assert!(
            run_in_section(
                "section",
                &["mesh", "add", "point", "10", "20"],
                meshed,
                &model,
            )
            .is_err()
        );
        // The draft's mesh commands need an open draft.
        let error = run_with_model("section", &["mesh", "generate"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn the_section_mesh_density_gesture_parks_asks_and_applies() {
        let model = Model::default();
        let open = SectionSnapshot {
            open: true,
            points: 2,
            lines: 3,
            circles: 1,
            mesh: true,
            mesh_size: 0.005,
            ..SectionSnapshot::default()
        };
        // Nothing picked: the gesture parks in its *select items* step.
        let outcome =
            run_in_section("section", &["mesh", "density"], open.clone(), &model).unwrap();
        assert_eq!(
            outcome.lines,
            ["select the points, lines or circles to densify"]
        );
        assert_eq!(only_effect(outcome), Effect::SectionMeshDensitySelect);
        // An empty draft holds nothing to densify.
        let error = run_in_section(
            "section",
            &["mesh", "density"],
            SectionSnapshot {
                open: true,
                ..SectionSnapshot::default()
            },
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("empty"), "{error}");
        // A pick in hand opens the `Factor` field at once.
        let mut pick = SectionSelection::default();
        pick.replace(BTreeSet::new(), BTreeSet::from([0]), BTreeSet::new());
        let picked = SectionSnapshot {
            selection: pick,
            ..open.clone()
        };
        let outcome =
            run_in_section("section", &["mesh", "density"], picked.clone(), &model).unwrap();
        assert_eq!(outcome.lines, ["section mesh density"]);
        assert_eq!(only_effect(outcome), Effect::SectionMeshDensityFactor);
        // `off` - the line `Esc` queues - puts the gesture down, and `toggle` flips it from the
        // state the snapshot holds.
        let outcome = run_in_section(
            "section",
            &["mesh", "density", "off"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section mesh density off"]);
        assert_eq!(only_effect(outcome), Effect::SectionMeshDensityOff);
        let armed = SectionSnapshot {
            density_armed: true,
            ..picked.clone()
        };
        let outcome =
            run_in_section("section", &["mesh", "density", "toggle"], armed, &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionMeshDensityOff);
        let outcome = run_in_section(
            "section",
            &["mesh", "density", "toggle"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(only_effect(outcome), Effect::SectionMeshDensityFactor);
        // The apply line: a factor greater than one, fine enough to keep the target length at the
        // 0.1 mm minimum, and the draft needs a mesh and a pick.
        let outcome = run_in_section(
            "section",
            &["mesh", "density", "2.5"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section mesh density 2.5"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshDensity {
                factor: 2.5,
                distance: DEFAULT_DENSITY_DISTANCE,
            }
        );
        // The distance the density reaches rides on the same line, in multiples of the mesh
        // size: the default six is left out of the echo, any other value is printed.
        let outcome = run_in_section(
            "section",
            &["mesh", "density", "2.5", "10"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["section mesh density 2.5 10"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshDensity {
                factor: 2.5,
                distance: 10.0,
            }
        );
        let outcome = run_in_section(
            "section",
            &["mesh", "density", "2.5", "6"],
            picked.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(
            outcome.lines,
            ["section mesh density 2.5"],
            "the default distance is not echoed"
        );
        // A distance of zero or less reaches nowhere, and a word is no number.
        for reach in ["0", "-2", "wide"] {
            let error = run_in_section(
                "section",
                &["mesh", "density", "2", reach],
                picked.clone(),
                &model,
            )
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("density distance greater than 0"),
                "{reach}: {error}"
            );
        }
        assert!(
            run_in_section("section", &["mesh", "density", "1"], picked.clone(), &model).is_err()
        );
        assert!(
            run_in_section(
                "section",
                &["mesh", "density", "wide"],
                picked.clone(),
                &model
            )
            .is_err()
        );
        // A 5 mm target length allows 50 times as dense: 0.1 mm edges and no finer.
        assert!(
            run_in_section(
                "section",
                &["mesh", "density", "50"],
                picked.clone(),
                &model
            )
            .is_ok()
        );
        let error = run_in_section(
            "section",
            &["mesh", "density", "51"],
            picked.clone(),
            &model,
        )
        .unwrap_err();
        assert!(error.to_string().contains("0.1 mm"), "{error}");
        // No mesh: close the contour first. No pick: nothing to densify at.
        let unmeshed = SectionSnapshot {
            mesh: false,
            ..picked.clone()
        };
        let error =
            run_in_section("section", &["mesh", "density", "2"], unmeshed, &model).unwrap_err();
        assert!(error.to_string().contains("no mesh"), "{error}");
        let error =
            run_in_section("section", &["mesh", "density", "2"], open.clone(), &model).unwrap_err();
        assert!(error.to_string().contains("nothing is picked"), "{error}");
        // The gesture belongs to the draft.
        let error = run_with_model("section", &["mesh", "density"], &model).unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    #[test]
    fn the_mesh_tool_and_the_section_save_and_edit_lines() {
        let model = model_with_a_section();
        // The mesh tool arms with its method and prints the state it found.
        let outcome =
            run_in_custom_section("section", &["tool", "mesh", "refine"], &model).unwrap();
        assert_eq!(outcome.lines, ["section tool mesh refine"]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionTool(Some(SectionTool::Mesh))
        );
        let armed = SectionSnapshot {
            open: true,
            tool: Some(SectionTool::Mesh),
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["tool", "mesh", "node"], armed, &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionMeshMethod(MeshMethod::Node)
        );
        // `Esc` queues the line that puts the tool down.
        assert_eq!(SectionTool::Mesh.off_command(), "section tool mesh off");

        // `section save` takes the draft's name, made unique in the model, or the one it names.
        let opened = |name: &str| SectionSnapshot {
            open: true,
            name: Some(name.to_owned()),
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["save"], opened("Bar"), &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveSection {
                name: "Bar 2".to_owned(),
                group: None,
                close: false,
            }
        );
        let outcome = run_in_section("section", &["save", "Drawn"], opened("Bar"), &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveSection {
                name: "Drawn".to_owned(),
                group: None,
                close: false,
            }
        );
        // A draft opened from section 1 of the model (`section edit`) updates it in place: the
        // name it already carries is kept, and the group named on the line is made of it.
        let editing = model_with_a_section();
        let source = SectionSnapshot {
            open: true,
            name: Some("Bar".to_owned()),
            source: Some(SectionId::new(1)),
            ..SectionSnapshot::default()
        };
        let outcome = run_in_section("section", &["save"], source.clone(), &editing).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveSection {
                name: "Bar".to_owned(),
                group: None,
                close: false,
            }
        );
        let outcome = run_in_section("section", &["save", "group", "1"], source, &editing).unwrap();
        let Effect::SaveSection { name, group, .. } = only_effect(outcome) else {
            panic!("a save is one effect");
        };
        assert_eq!(name, "Bar");
        assert_eq!(group.map(|group| group.id), Some(GroupId::new(1)));
        // A missing group id and a second name are refused by the usage line.
        assert!(run_in_section("section", &["save", "group", "9"], opened("Bar"), &model).is_err());
        assert!(run_in_section("section", &["save", "A", "B"], opened("Bar"), &model).is_err());
        assert!(run_in_section("section", &["save"], SectionSnapshot::default(), &model).is_err());

        // `section edit` opens an existing section by its id.
        let outcome = run_with_model("section", &["edit", "1"], &model).unwrap();
        assert_eq!(only_effect(outcome), Effect::EditSection(SectionId::new(1)));
        assert!(run_with_model("section", &["edit", "9"], &model).is_err());
    }

    #[test]
    fn the_section_name_line_renames_the_draft_and_keeps_it_unique_in_the_project() {
        // The model holds `Bar`, `Bar 2` and `Bar 3`: a name it already has takes the next free
        // number, and that candidate is checked too.
        let mut model = model_with_a_section();
        for name in ["Bar 2", "Bar 3"] {
            let section = Section::new(
                model.next_section_id(),
                name.to_owned(),
                Shape::Round,
                Dimensions::of(Shape::Round, [("d", 0.02)]).expect("the dimensions fit"),
            )
            .expect("a round bar is a section");
            model
                .apply(&ModelEdit::AddSection(section))
                .expect("the id is free");
        }
        let opened = |name: &str| SectionSnapshot {
            open: true,
            name: Some(name.to_owned()),
            ..SectionSnapshot::default()
        };
        // Without a word the line prints the name the draft carries, and changes nothing.
        let outcome = run_in_section("section", &["name"], opened("Drafted"), &model).unwrap();
        assert_eq!(outcome.lines, ["section name \"Drafted\""]);
        assert!(outcome.effects.is_empty());
        // A name no section holds is taken as typed.
        let outcome =
            run_in_section("section", &["name", "Drafted 2"], opened("Bar"), &model).unwrap();
        assert_eq!(outcome.lines, ["section name \"Drafted 2\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionDraftName("Drafted 2".to_owned())
        );
        // A name the project already holds gets a number - and `Bar 4` is not checked into the
        // model first, so the free one it picks is `Bar 4` whatever the draft was called.
        let outcome =
            run_in_section("section", &["name", "Bar"], opened("Drafted"), &model).unwrap();
        assert_eq!(outcome.lines, ["section name \"Bar 4\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::SectionDraftName("Bar 4".to_owned())
        );
        // `Bar 2` is taken as a whole: the number goes after the name as typed.
        let outcome =
            run_in_section("section", &["name", "Bar 2"], opened("Drafted"), &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionDraftName("Bar 2 2".to_owned())
        );
        // Spaces are trimmed, like every section name.
        let outcome =
            run_in_section("section", &["name", " Drafted "], opened("Bar"), &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SectionDraftName("Drafted".to_owned())
        );
        // A blank name, a double quote and a word too many are refused, and there has to be a
        // draft to name.
        for name in [" ", "a\"b"] {
            assert!(run_in_section("section", &["name", name], opened("Bar"), &model).is_err());
        }
        assert!(run_in_section("section", &["name", "x", "y"], opened("Bar"), &model).is_err());
        let error = run_in_section(
            "section",
            &["name", "Bar"],
            SectionSnapshot::default(),
            &model,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("no custom section is open"),
            "{error}"
        );
    }

    /// A steel-like material for the `material` command tests.
    fn steel_material(id: u64, name: &str) -> Material {
        Material::new(MaterialId::new(id), name.to_owned())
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

    /// A model holding one material, `S235` under id 1.
    fn model_with_a_material() -> Model {
        let mut model = Model::default();
        model
            .apply(&ModelEdit::AddMaterial(steel_material(1, "S235")))
            .expect("the model takes the material");
        model
    }

    /// The material snapshot of a tab that is editing `name`.
    fn editing(name: &str) -> MaterialSnapshot {
        MaterialSnapshot {
            open: true,
            name: Some(name.to_owned()),
            source: None,
            unsaved: false,
        }
    }

    /// The entries of the default library the tests list.
    fn library_entries() -> Vec<crate::io::material_file::LibraryEntry> {
        vec![crate::io::material_file::LibraryEntry {
            name: "S235".to_owned(),
            standard: Some("EN 10025-2".to_owned()),
        }]
    }

    /// Runs `name` against a snapshot whose `Materials` tab holds `material` and whose libraries
    /// list `default_materials` and `user_materials`.
    fn run_in_material(
        name: &str,
        args: &[&str],
        material: MaterialSnapshot,
        default_materials: Vec<crate::io::material_file::LibraryEntry>,
        user_materials: Vec<crate::io::material_file::LibraryEntry>,
        model: &Model,
    ) -> Result<CommandOutcome, CommandError> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            material,
            default_materials,
            user_materials,
            ..context_of(&registry, model)
        };
        let spec = registry.find(name).expect("command is registered");
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (spec.run)(&context, &args)
    }

    #[test]
    fn material_lists_and_describes_the_materials_of_the_model() {
        let empty = Model::default();
        assert_eq!(
            run_with_model("material", &[], &empty).unwrap().lines,
            ["no materials in the model"]
        );

        let model = model_with_a_material();
        let outcome = run_with_model("material", &["list"], &model).unwrap();
        assert_eq!(
            outcome.lines,
            [
                "material 1 S235 (EN 10025-2), E 210 GPa, nu 0.3, G 81 GPa, rho 7850 kg/m3, \
              alpha 12 1e-6/K, fy 235 MPa, fu 360 MPa, lambda 50 W/(m.K), cp 450 J/(kg.K)"
            ]
        );
        assert!(outcome.effects.is_empty());
        assert_eq!(
            run_with_model("material", &["properties", "1"], &model)
                .unwrap()
                .lines,
            outcome.lines
        );
        let error = run_with_model("material", &["properties", "9"], &model).unwrap_err();
        assert!(error.to_string().contains("existing material"), "{error}");
        assert!(run_with_model("material", &["list", "extra"], &model).is_err());
    }

    #[test]
    fn material_edit_rename_and_delete_reach_the_model_and_the_tab() {
        let model = model_with_a_material();
        // `material edit 1` opens the record in the `Materials` tab.
        let outcome = run_with_model("material", &["edit", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["material 1 opened: S235"]);
        assert_eq!(
            only_effect(outcome),
            Effect::MaterialEdit(MaterialId::new(1))
        );

        // A rename is one `UpdateMaterial` under the model's uniqueness rule.
        let outcome = run_with_model("material", &["rename", "1", "My Steel"], &model).unwrap();
        assert_eq!(outcome.lines, ["material 1 renamed to My Steel"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateMaterial { before, after } = edit else {
            panic!("a rename is one UpdateMaterial");
        };
        assert_eq!(before.name, "S235");
        assert_eq!(after.name, "My Steel");
        assert_eq!(
            run_with_model("material", &["rename", "1", "S235"], &model)
                .unwrap()
                .lines,
            ["material 1 is already named S235"]
        );

        // Deleting a material no group uses is one `RemoveMaterial` ...
        let outcome = run_with_model("material", &["delete", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["material 1 deleted"]);
        let (edit, _) = model_change(outcome);
        assert!(matches!(edit, ModelEdit::RemoveMaterial(_)));
        // ... a material a group uses is refused ...
        let mut bound = model.clone();
        let group = bound.group(GroupId::new(1)).unwrap().clone();
        bound
            .apply(&ModelEdit::UpdateGroup {
                before: group.clone(),
                after: group.with_material(Some(MaterialId::new(1))),
            })
            .unwrap();
        let error = run_with_model("material", &["delete", "1"], &bound).unwrap_err();
        assert!(
            error.to_string().contains("still used by a group"),
            "{error}"
        );
        // ... and so is the one the tab is editing.
        let snapshot = MaterialSnapshot {
            open: true,
            name: Some("S235".to_owned()),
            source: Some(MaterialId::new(1)),
            unsaved: false,
        };
        let error = run_in_material(
            "material",
            &["delete", "1"],
            snapshot,
            Vec::new(),
            Vec::new(),
            &model,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("open in the Materials tab"),
            "{error}"
        );
    }

    #[test]
    fn material_custom_load_and_the_libraries_emit_their_effects() {
        let model = model_with_a_material();
        // `material custom` starts a blank draft.
        let outcome = run_with_model("material", &["custom"], &model).unwrap();
        assert_eq!(outcome.lines, ["material custom"]);
        assert_eq!(only_effect(outcome), Effect::MaterialCustom);

        // The library dialog opens on the default library, or on the user one.
        let outcome = run_with_model("material", &["library"], &model).unwrap();
        assert_eq!(outcome.lines, ["material library default"]);
        assert_eq!(
            only_effect(outcome),
            Effect::OpenMaterialLibraryDialog(MaterialLibrary::Default)
        );
        let outcome = run_with_model("material", &["library", "user"], &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::OpenMaterialLibraryDialog(MaterialLibrary::User)
        );
        assert!(run_with_model("material", &["library", "mine"], &model).is_err());

        // `material default list` prints the read-only default library.
        let default = library_entries();
        let outcome = run_in_material(
            "material",
            &["default", "list"],
            MaterialSnapshot::default(),
            default.clone(),
            Vec::new(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["default material: S235 (EN 10025-2)"]);
        assert_eq!(
            run_in_material(
                "material",
                &["default"],
                MaterialSnapshot::default(),
                default.clone(),
                Vec::new(),
                &model,
            )
            .unwrap()
            .lines,
            outcome.lines
        );
        assert_eq!(
            run_in_material(
                "material",
                &["default"],
                MaterialSnapshot::default(),
                Vec::new(),
                Vec::new(),
                &model,
            )
            .unwrap()
            .lines,
            [NO_DEFAULT_MATERIALS]
        );

        // `material load default "S235"` loads the entry; an unknown name is refused.
        let outcome = run_in_material(
            "material",
            &["load", "default", "S235"],
            MaterialSnapshot::default(),
            default.clone(),
            Vec::new(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["material load default \"S235\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::MaterialLoad {
                library: MaterialLibrary::Default,
                name: "S235".to_owned(),
            }
        );
        assert!(
            run_in_material(
                "material",
                &["load", "default", "Missing"],
                MaterialSnapshot::default(),
                default,
                Vec::new(),
                &model,
            )
            .is_err()
        );

        // The user library: list, delete and the bare `user` dialog.
        let user = library_entries();
        assert_eq!(
            run_in_material(
                "material",
                &["user", "list"],
                MaterialSnapshot::default(),
                Vec::new(),
                Vec::new(),
                &model,
            )
            .unwrap()
            .lines,
            [NO_USER_MATERIALS]
        );
        let outcome = run_in_material(
            "material",
            &["user", "delete", "S235"],
            MaterialSnapshot::default(),
            Vec::new(),
            user.clone(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["material user delete \"S235\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::DeleteUserMaterial {
                name: "S235".to_owned()
            }
        );
        assert!(
            run_in_material(
                "material",
                &["user", "delete", "Missing"],
                MaterialSnapshot::default(),
                Vec::new(),
                user,
                &model,
            )
            .is_err()
        );
        let outcome = run_with_model("material", &["user"], &model).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::OpenMaterialLibraryDialog(MaterialLibrary::User)
        );
    }

    #[test]
    fn material_add_takes_a_library_entry_into_the_project() {
        let model = Model::default();
        let default = library_entries();
        // The row click of the material library dialog queues this line.
        let outcome = run_in_material(
            "material",
            &["add", "default", "S235"],
            MaterialSnapshot::default(),
            default.clone(),
            Vec::new(),
            &model,
        )
        .unwrap();
        assert_eq!(outcome.lines, ["material add default \"S235\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::AddLibraryMaterial {
                library: MaterialLibrary::Default,
                name: "S235".to_owned(),
            }
        );

        // An unknown library, an unknown name and a missing name are refused.
        assert!(
            run_in_material(
                "material",
                &["add", "mine", "S235"],
                MaterialSnapshot::default(),
                default.clone(),
                Vec::new(),
                &model,
            )
            .is_err()
        );
        assert!(
            run_in_material(
                "material",
                &["add", "default", "Missing"],
                MaterialSnapshot::default(),
                default,
                Vec::new(),
                &model,
            )
            .is_err()
        );
        assert!(
            run_in_material(
                "material",
                &["add", "default"],
                MaterialSnapshot::default(),
                Vec::new(),
                Vec::new(),
                &model,
            )
            .is_err()
        );
    }

    #[test]
    fn material_editing_needs_a_draft_and_reads_the_engineering_units() {
        let model = model_with_a_material();
        let run_editing = |args: &[&str]| {
            run_in_material(
                "material",
                args,
                editing("New Material"),
                Vec::new(),
                Vec::new(),
                &model,
            )
        };

        // Every editing verb needs a material in the `Materials` tab.
        for args in [
            &["set", "young", "210"][..],
            &["name", "Bar"],
            &["standard", "EN 10025-2"],
            &["save"],
            &["user", "save"],
        ] {
            let error = run_with_model("material", args, &model).unwrap_err();
            assert!(
                error.to_string().contains("no material is being edited"),
                "{args:?}: {error}"
            );
        }

        // The value is typed in the engineering unit of the field and taken in SI.
        let outcome = run_editing(&["set", "young", "210"]).unwrap();
        assert_eq!(outcome.lines, ["material set young 210"]);
        assert_eq!(
            only_effect(outcome),
            Effect::MaterialSet {
                field: MaterialField::Young,
                value: 210e9,
            }
        );
        for (field, typed, si) in [
            (MaterialField::Poisson, "0.3", 0.3),
            (MaterialField::Shear, "81", 81e9),
            (MaterialField::Density, "7850", 7850.0),
            (MaterialField::Expansion, "12", 12e-6),
            (MaterialField::Yield, "235", 235e6),
            (MaterialField::Tensile, "360", 360e6),
            (MaterialField::Conductivity, "50", 50.0),
            (MaterialField::SpecificHeat, "450", 450.0),
        ] {
            let outcome = run_editing(&["set", field.token(), typed]).unwrap();
            assert_eq!(
                only_effect(outcome),
                Effect::MaterialSet { field, value: si },
                "{field}"
            );
        }
        // An unknown field and a value that is not a number are refused.
        assert!(run_editing(&["set", "youngs", "210"]).is_err());
        assert!(run_editing(&["set", "young", "steel"]).is_err());

        // The name and the standard are view effects too.
        let outcome = run_editing(&["name", "My Steel"]).unwrap();
        assert_eq!(outcome.lines, ["material name \"My Steel\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::MaterialName("My Steel".to_owned())
        );
        let outcome = run_editing(&["standard", "EN 10025-2"]).unwrap();
        assert_eq!(outcome.lines, ["material standard \"EN 10025-2\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::MaterialStandard(Some("EN 10025-2".to_owned()))
        );
        // A blank standard clears it.
        let outcome = run_editing(&["standard", ""]).unwrap();
        assert_eq!(outcome.lines, ["material standard \"\""]);
        assert_eq!(only_effect(outcome), Effect::MaterialStandard(None));

        // `material save` names the draft's name unless the line names one.
        let outcome = run_editing(&["save"]).unwrap();
        assert_eq!(outcome.lines, ["material save \"New Material\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::SaveMaterial {
                name: "New Material".to_owned()
            }
        );
        let outcome = run_editing(&["save", "S235"]).unwrap();
        assert_eq!(
            only_effect(outcome),
            Effect::SaveMaterial {
                name: "S235".to_owned()
            }
        );
        let outcome = run_editing(&["user", "save"]).unwrap();
        assert_eq!(outcome.lines, ["material user save \"New Material\""]);
        assert_eq!(
            only_effect(outcome),
            Effect::SaveUserMaterial {
                name: "New Material".to_owned()
            }
        );

        // The three answers to the unsaved prompt.
        for (answer, effect) in [
            ("save", Effect::MaterialUnsavedSave),
            ("discard", Effect::MaterialUnsavedDiscard),
            ("cancel", Effect::MaterialUnsavedCancel),
        ] {
            let outcome = run_editing(&["unsaved", answer]).unwrap();
            assert_eq!(only_effect(outcome), effect, "{answer}");
        }
        assert!(run_editing(&["unsaved", "later"]).is_err());
    }

    #[test]
    fn model_group_material_binds_a_group_to_a_material() {
        let model = model_with_a_material();
        let outcome = run_with_model("model", &["group", "material", "1", "1"], &model).unwrap();
        assert_eq!(outcome.lines, ["group 1 material 1"]);
        let (edit, _) = model_change(outcome);
        let ModelEdit::UpdateGroup { after, .. } = edit else {
            panic!("a binding is one UpdateGroup");
        };
        assert_eq!(after.material, Some(MaterialId::new(1)));

        // Binding the same material again changes nothing.
        let mut bound = model.clone();
        let group = bound.group(GroupId::new(1)).unwrap().clone();
        bound
            .apply(&ModelEdit::UpdateGroup {
                before: group.clone(),
                after: group.with_material(Some(MaterialId::new(1))),
            })
            .unwrap();
        let outcome = run_with_model("model", &["group", "material", "1", "1"], &bound).unwrap();
        assert_eq!(outcome.lines, ["group 1 material 1"]);
        assert!(outcome.effects.is_empty());
        assert_eq!(
            run_with_model("model", &["group", "list"], &bound)
                .unwrap()
                .lines,
            ["group 1 Default #FAFAFA, 0 beams, no section, material 1 (S235)"]
        );

        // `none` clears it, and an unknown id is refused.
        assert_eq!(
            run_with_model("model", &["group", "material", "1", "none"], &model)
                .unwrap()
                .lines,
            ["group 1 material none"]
        );
        assert!(run_with_model("model", &["group", "material", "1", "9"], &model).is_err());
        assert!(run_with_model("model", &["group", "material", "1"], &model).is_err());
    }
}
