//! Command bus: the single channel through which the running application changes.
//!
//! Both the console prompt and the GUI widgets send a [`CommandRequest`] instead
//! of mutating state directly, so every action has a textual form the user can
//! type, read back in the log, and repeat:
//!
//! ```text
//! console prompt ─┐
//!                 ├─> CommandRequest ─> dispatch_commands ─> Effect ─> resources
//! GUI widget   ───┘                                      └─> CommandLog
//! ```
//!
//! A command never touches a resource itself: it returns a [`CommandOutcome`]
//! with lines to print and [`Effect`]s to apply, and [`dispatch_commands`] is the
//! only place that writes them. Commands therefore stay pure and testable, and
//! the log stays honest - what the console shows is what actually happened.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

use bevy::ecs::system::SystemParam;
use bevy::math::{DVec2, DVec3};
use bevy::prelude::*;
use bevy::window::RequestRedraw;

use crate::app::persist::{ApplyWindow, ConfigStore, LoadedSettings};
use crate::app::settings::{
    AngleUnit, BackgroundMode, BeamDisplay, BeamTool, ConsoleLayout, CursorDisplay, FontSettings,
    GizmoSettings, GridColorTarget, GridSettings, GuiColors, InputMode, LengthUnit, MenuSettings,
    NavigationStyle, NodeDisplay, NodeTool, PropertiesLayout, PropertiesTab, SectionDisplay,
    SelectionWindowDisplay, SidebarLayout, SidebarTab, SnapSettings, TilesFile, UnitSettings,
};
use crate::i18n::Language;
use crate::io::material_file::{DefaultMaterials, MaterialEntry, MaterialLibrary, UserMaterials};
use crate::io::project::{PendingProjectAction, ProjectFile, ProjectState};
use crate::io::section_file::{SectionFile, UserSections};
use crate::io::{CadFormat, DrawingVersion};
use crate::model::units::{SECTION_UNIT, format_length, format_number};
use crate::model::{
    ArcHandle, BeamId, DraftArc, Group, GroupId, Material, MaterialField, MaterialId, Model,
    ModelEdit, Section, SectionId, Split, SplitKind,
};
use crate::shortcut::{ShortcutBindings, ShortcutStore};
use crate::ui::beam_orientation_dialog::BeamOrientationDialog;
use crate::ui::console::ConsolePanel;
use crate::ui::help::HelpDialog;
use crate::ui::material_library_dialog::MaterialLibraryDialog;
use crate::ui::material_unsaved_dialog::MaterialUnsavedDialog;
use crate::ui::material_view::MaterialView;
use crate::ui::properties::PropertiesPanel;
use crate::ui::section_name_dialog::SectionNameDialog;
use crate::ui::section_unsaved_dialog::SectionUnsavedDialog;
use crate::ui::section_user_dialog::SectionUserDialog;
use crate::ui::section_view::{DraftState, SectionView, ZoomAll};
use crate::ui::shortcuts_dialog::ShortcutsDialog;
use crate::ui::sidebar::SidebarPanel;
use crate::ui::tiles::{LayoutRequest, Pane, TileSide, TilesState};
use crate::ui::ui_settings::UiSettingsDialog;
use crate::ui::units_dialog::UnitsDialog;
use crate::ui::unsaved_dialog::UnsavedDialog;
use crate::viewport::{
    BeamPart, BeamVisibility, Focus, MoveTool, Selection, ViewAxis, ViewProjection,
};

mod builtin;
mod clean;
mod history;
mod parser;
mod registry;

use history::{History, HistoryEntry, NOTHING_TO_REDO, NOTHING_TO_UNDO, RecordedChange};
use parser::format_color;
use registry::{
    CommandContext, CommandRegistry, MaterialSnapshot, Scope, SectionSnapshot, SettingsPaths,
};

/// How many lines the console keeps; older lines are dropped.
///
/// The log is laid out in full on every redraw (egui has no virtualized scroll
/// area), so the cap also bounds the cost of drawing the console.
const LOG_CAPACITY: usize = 500;

/// The authoritative command reference, embedded at build time.
///
/// `help` shows it in the Command Reference dialog and the doc-sync test in
/// `registry` compares it with the registered verbs, so the page a user reads
/// and the commands the application understands are the same document.
pub(crate) const COMMAND_REFERENCE: &str = include_str!("../../docs/commands.md");

/// A line to run, queued by the console prompt or by a GUI widget.
#[derive(Message, Debug, Clone)]
pub(crate) struct CommandRequest {
    /// The raw command line, e.g. `console dock left`.
    pub(crate) line: String,
}

impl CommandRequest {
    /// Queues `line` for the next dispatch.
    pub(crate) fn new(line: impl Into<String>) -> Self {
        Self { line: line.into() }
    }
}

/// Request the command bus publishes for the viewport.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct ResetCamera;

/// Ask the viewport to glide the camera onto an axis.
///
/// A message rather than an effect write: the flight belongs to the camera, which
/// owns its own animation state, and `view axis` must also work while one is
/// already running.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct AlignCamera(pub(crate) ViewAxis);

/// Which door an `OpenDrawingDialog` opens.
///
/// The bare `file import` / `file export` forms are one command line each; the OS
/// dialog the user sees is this mode's, and the line it queues (with the chosen
/// path) is the same one a typed path sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DrawingDialogMode {
    /// Pick a drawing to read into the model.
    Import,
    /// Pick a file name to write the beams to.
    Export,
}

/// What an `Effect::ExportDrawing` asks for.
///
/// `path` is the file to write; while it is `None` the dispatcher opens the OS save
/// dialog instead. `format` is the one the menu chose (`None` offers both filters) and
/// `version` is the drawing release the file is written as.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExportRequest {
    /// The file to write, or `None` for the OS dialog.
    pub(crate) path: Option<PathBuf>,
    /// The format the dialog offers, or `None` for both (the extension then decides).
    pub(crate) format: Option<CadFormat>,
    /// The drawing release to write.
    pub(crate) version: DrawingVersion,
}

/// Ask the UI to open the OS file dialog of `mode`.
///
/// Published by the dispatcher for the bare `file import` / `file export` forms and
/// consumed by `ui::native_file_dialog`, which runs the native dialog and queues the
/// line the user could have typed. A command request keeps the bus the only writer:
/// the dialog picks a path, it never reads or writes the drawing.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct OpenDrawingDialog {
    /// Which door to open.
    pub(crate) mode: DrawingDialogMode,
    /// The format the export dialog offers, or `None` for both (the extension decides).
    pub(crate) format: Option<CadFormat>,
    /// The release the export dialog's name and filter name.
    pub(crate) version: DrawingVersion,
}

/// Which settings file door an `OpenSettingsDialog` opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsDialogMode {
    /// Pick a settings file to read and make active.
    Load,
    /// Pick a file name to write a snapshot of the settings to.
    Save,
}

impl SettingsDialogMode {
    /// The sub-command of the line the dialog queues, e.g. `load` / `save as`.
    pub(crate) fn verb(self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Save => "save as",
        }
    }
}

/// Ask the UI to open the OS settings-file dialog of `mode`.
///
/// Published by the dispatcher for the bare `settings load` / `settings save as`
/// forms and consumed by `ui::native_file_dialog`, which starts in the settings
/// folder and queues the line a typed path sends.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct OpenSettingsDialog(pub(crate) SettingsDialogMode);

/// Which door an `OpenProjectDialog` opens.
///
/// The bare `file open` and the save forms that have no file to write publish one; the
/// path the dialog returns is queued as the line a typed path sends (`file open "…"` /
/// `file save as "…"`), so the dialog never touches the document itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectDialogMode {
    /// Pick a project document to open.
    Open,
    /// Pick the file name to save the project to.
    Save,
    /// Pick the name a save the unsaved-changes prompt started writes to; dismissing this
    /// dialog answers the prompt with `file unsaved cancel`.
    SavePending,
}

/// Ask the UI to open the OS project dialog of `mode`.
///
/// Published by the dispatcher for the forms that need a path and consumed by
/// `ui::native_file_dialog`, which starts on the `*.rfea` filter and queues the line the
/// user could have typed.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct OpenProjectDialog(pub(crate) ProjectDialogMode);

/// Which save form a `file save` line used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectSaveMode {
    /// `file save`: writes the current project file when the session has one.
    Save,
    /// `file save as`: always asks for a file name.
    SaveAs,
}

/// What an `Effect::SaveProject` asks for.
///
/// `path` is the file to write; while it is `None` a [`ProjectSaveMode::Save`] writes the
/// project the session is attached to and anything else opens the OS save dialog.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProjectSaveRequest {
    /// The file to write, or `None` for the current one (or the dialog).
    pub(crate) path: Option<PathBuf>,
    /// The form the line used.
    pub(crate) mode: ProjectSaveMode,
}

/// What an `Effect::SectionEditor` asks for: a fresh custom-section draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenSectionEditor {
    /// The name the draft - and the editor tab - carry, already unique in the model.
    pub(crate) name: String,
}

/// How a line of the console log is drawn and prefixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogKind {
    /// A command the user (or a widget) sent.
    Input,
    /// Ordinary command output.
    Output,
    /// A failed command.
    Error,
    /// A message from the application itself, e.g. the banner.
    Info,
}

impl LogKind {
    /// Prefix printed in front of a line of this kind.
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Self::Input => "> ",
            Self::Output => "",
            Self::Error => "! ",
            Self::Info => "",
        }
    }
}

/// One line of the console log.
#[derive(Debug, Clone)]
pub(crate) struct LogLine {
    /// Text without the [`LogKind::prefix`].
    pub(crate) text: String,
    /// How the line is drawn.
    pub(crate) kind: LogKind,
}

impl LogLine {
    /// Creates a line of `kind` from `text`.
    pub(crate) fn new(kind: LogKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }
}

/// Output record of the command bus, drawn by the console.
#[derive(Resource, Debug)]
pub(crate) struct CommandLog {
    lines: VecDeque<LogLine>,
}

impl Default for CommandLog {
    fn default() -> Self {
        Self {
            lines: VecDeque::with_capacity(LOG_CAPACITY),
        }
    }
}

impl CommandLog {
    /// Appends a line, dropping the oldest one once the cap is reached.
    pub(crate) fn push(&mut self, line: LogLine) {
        self.lines.push_back(line);
        while self.lines.len() > LOG_CAPACITY {
            self.lines.pop_front();
        }
    }

    /// Appends every line of `lines`.
    pub(crate) fn extend(&mut self, lines: impl IntoIterator<Item = LogLine>) {
        for line in lines {
            self.push(line);
        }
    }

    /// Drops everything.
    pub(crate) fn clear(&mut self) {
        self.lines.clear();
    }

    /// Every line, oldest first.
    pub(crate) fn lines(&self) -> impl ExactSizeIterator<Item = &LogLine> {
        self.lines.iter()
    }

    /// Prints the greeting every console session starts with.
    pub(crate) fn welcome(&mut self) {
        self.push(LogLine::new(
            LogKind::Info,
            format!(
                "rFEA {} - type \"help\" for the command reference",
                env!("CARGO_PKG_VERSION")
            ),
        ));
    }
}

/// Everything a command line can change outside the log.
///
/// Effects are applied by [`dispatch_commands`], so a command can describe a
// One effect is produced per command and consumed in the same frame; it is never stored in
// bulk, so the command's whole edit travels inline rather than behind a box.
#[allow(clippy::large_enum_variant)]
/// change without knowing which subsystem owns it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Effect {
    /// Replace the GUI colors.
    Colors(GuiColors),
    /// Replace the menu and command-line font sizes.
    Fonts(FontSettings),
    /// Replace the interface language.
    Language(Language),
    /// Replace the mouse bindings of the 3D view.
    Navigation(NavigationStyle),
    /// Replace the corner and size of the orientation gizmo.
    Gizmo(GizmoSettings),
    /// Replace how large the node markers are drawn.
    Nodes(NodeDisplay),
    /// Replace the background colour and opacity of the contextual menus.
    Menu(MenuSettings),
    /// Replace the ground grid: visibility, cell size, subdivisions, colours.
    Grid(GridSettings),
    /// Replace the snapping modes of the editing tools.
    Snap(SnapSettings),
    /// Replace the input mode of the move's vector fields (`auto`, `polar`, `relative`,
    /// `absolute`).
    InputMode(InputMode),
    /// Replace the display units of the project (length, angle, force).
    Units(UnitSettings),
    /// Arm or disarm a modelling tool of the 3D view.
    Tool(NodeTool),
    /// Arm or disarm the beam tool.
    BeamTool(BeamTool),
    /// Replace the nodes and beams selected in the 3D view.
    Selection(Selection),
    /// Make `group` the group a newly created member joins (`model group current`).
    ///
    /// Not a [`Effect::Model`]: the history records changes to the geometry, and picking the
    /// group new members join is a project setting.
    CurrentGroup(GroupId),
    /// Replace how the beams are drawn and highlighted.
    Beams(BeamDisplay),
    /// Show or hide one drawing of one beam (`model beam line|profile <id> on|off|toggle`).
    ///
    /// **View** state, like the selection: it is never a model change, so `undo` cannot touch it
    /// and the project document never carries it.
    BeamShown {
        /// The beam whose drawing changes.
        beam: BeamId,
        /// Which of its two drawings the change is about - its line or its profile.
        part: BeamPart,
        /// Whether that drawing is shown.
        shown: bool,
    },
    /// Replace how the custom-section editor draws the draft: its points, its lines and the ring
    /// around a point that is still open.
    SectionDisplay(SectionDisplay),
    /// Replace how the crosshair of an armed creation tool is drawn.
    Cursor(CursorDisplay),
    /// Replace how the selection window - the rubber band of the 3D view - is drawn.
    SelectionWindow(SelectionWindowDisplay),
    /// Replace the chord every keyboard shortcut is bound to.
    Shortcuts(ShortcutBindings),
    /// Change the model; the change is recorded on the undo history under `label`.
    Model {
        /// The reversible change to apply.
        edit: ModelEdit,
        /// The line the command printed, which `undo` echoes as `undid …`.
        label: String,
    },
    /// Revert the last change made to the model.
    Undo,
    /// Re-apply the change the last `undo` reverted.
    Redo,
    /// Replace the projection of the 3D view.
    Projection(ViewProjection),
    /// Glide the camera onto an axis.
    ViewAxis(ViewAxis),
    /// Show, hide, dock or resize the console.
    Console(ConsoleLayout),
    /// Show, hide, dock, resize or switch the tab of the tool bar.
    Sidebar(SidebarLayout),
    /// Show, hide, resize or switch the tab of the properties panel.
    Properties(PropertiesLayout),
    /// Rebuild the tiled workspace from a saved arrangement (`layout reset`).
    Tiles(TilesFile),
    /// Open the `UI Settings…` dialog.
    OpenUiSettingsDialog,
    /// Open the `Units` dialog.
    OpenUnitsDialog,
    /// Open the `Keyboard Shortcuts` dialog.
    OpenShortcutsDialog,
    /// Arm the graphical move of the 3D selection: the crosshair asks for its origin point.
    ArmMoveOrigin,
    /// Open the dialog that turns the selected beams to a typed orientation.
    OpenBeamOrientationDialog,
    /// Open the dialog that builds a parametric section.
    OpenSectionDialog,
    /// Open the dialog that asks for the name of a custom section.
    OpenCustomSectionDialog,
    /// Start the custom-section editor on a fresh draft with that name.
    SectionEditor(OpenSectionEditor),
    /// Append one drawn edge to the custom-section draft.
    SectionLine {
        /// Where the edge starts, in the section plane (SI metres).
        start: DVec2,
        /// Where the edge ends, in the section plane.
        end: DVec2,
    },
    /// Append the edge that closes the drawn contour, ending the chain it was drawn with.
    SectionClose {
        /// Where the closing edge starts, in the section plane (SI metres).
        start: DVec2,
        /// The open start it closes onto.
        end: DVec2,
    },
    /// Place one **point** of the custom-section draft (`section point`).
    SectionPoint {
        /// Where the point is, in the section plane (SI metres).
        at: DVec2,
    },
    /// Replace the points, lines and circles of the draft the user picked (`section select`).
    SectionSelect {
        /// The picked points, as indices into the draft.
        points: BTreeSet<usize>,
        /// The picked lines, as indices into the draft's lines.
        lines: BTreeSet<usize>,
        /// The picked circles, as indices into the draft's circles.
        circles: BTreeSet<usize>,
    },
    /// Mark the picked lines and circles as construction objects, or as contour objects
    /// (`section construction [on|off|toggle]`).
    SectionConstruction {
        /// The picked lines, as indices into the draft's lines.
        lines: BTreeSet<usize>,
        /// The picked circles, as indices into the draft's circles.
        circles: BTreeSet<usize>,
        /// Whether the picked objects become construction objects (`true`) or contour objects
        /// (`false`).
        construction: bool,
    },
    /// Park the construction toggle in its *select items* step (`section construction <action>`
    /// with nothing picked): the canvas keeps its pick mode, shows `Select items`, and `Enter`
    /// confirms the pick before the action runs.
    SectionConstructionSelect(ConstructionAction),
    /// Put the construction toggle's *select items* step down (`section construction cancel`).
    SectionConstructionCancel,
    /// Translate the picked points of the draft (`section move by`).
    SectionMove {
        /// The points that travel - the picked ones and both ends of every picked line.
        points: Vec<usize>,
        /// The offset, in the section plane (SI metres).
        by: DVec2,
    },
    /// Move one handle of an arc edge to a point (`section arc line <id> middle|center <y> <z>`).
    SectionArcHandle {
        /// The arc edge, as an index into the draft's lines.
        line: usize,
        /// Which handle of the arc edge.
        handle: ArcHandle,
        /// Where the handle lands, in the section plane (SI metres).
        at: DVec2,
    },
    /// Append one **arc edge** to the custom-section draft (`section arc …`).
    SectionArcAdd {
        /// Where the arc starts, in the section plane (SI metres).
        start: DVec2,
        /// Where the arc ends, in the section plane (SI metres).
        end: DVec2,
        /// The circle the arc runs on.
        arc: DraftArc,
    },
    /// Append the **rectangle** two opposite corners span to the custom-section draft
    /// (`section rectangle <y1> <z1> <y2> <z2>`).
    SectionRectangle {
        /// The low corner `(min y, min z)`, in the section plane (SI metres).
        first: DVec2,
        /// The high corner `(max y, max z)`, in the section plane (SI metres).
        second: DVec2,
    },
    /// Arm a modifier gesture of the section draft - the crosshair asks for the point it starts
    /// from (`section move`, `section rotate`, `section scale`, `section symmetry`,
    /// `section copy`) or the canvas becomes the pick-to-erase tool (`section erase` with nothing
    /// picked).
    SectionArm(SectionModifier),
    /// Put a modifier gesture down (`section rotate|scale|symmetry|copy|erase off`).
    SectionModifierOff(SectionModifier),
    /// Turn the picked geometry of the draft about a point (`section rotate <cy> <cz> <angle>`).
    SectionRotate {
        /// The points that travel - the picked ones and both ends of every picked line.
        points: Vec<usize>,
        /// The centre of the turn, in the section plane (SI metres).
        about: DVec2,
        /// The angle, in radians, positive counter-clockwise.
        angle: f64,
    },
    /// Scale the picked geometry of the draft about a base point (`section scale <by> <bz>
    /// <factor>`).
    SectionScale {
        /// The points that travel - the picked ones and both ends of every picked line.
        points: Vec<usize>,
        /// The base point the scale is measured from, in SI metres.
        about: DVec2,
        /// The scale factor: a positive number other than 1.
        factor: f64,
    },
    /// Add a **mirrored copy** of the picked geometry (`section symmetry <y1> <z1> <y2> <z2>`).
    SectionSymmetry {
        /// The copied picked points, as indices into the draft.
        points: Vec<usize>,
        /// The copied picked lines, as indices into the draft's lines.
        lines: Vec<usize>,
        /// The two points of the symmetry axis, in SI metres.
        axis: [DVec2; 2],
    },
    /// Add a **translated copy** of the picked geometry (`section copy by <dy> <dz>`).
    SectionCopy {
        /// The copied picked points, as indices into the draft.
        points: Vec<usize>,
        /// The copied picked lines, as indices into the draft's lines.
        lines: Vec<usize>,
        /// The offset of the copy, in SI metres.
        by: DVec2,
    },
    /// Add an **offset copy** of the picked geometry (`section offset <distance>`).
    SectionOffset {
        /// The picked points, as indices into the draft.
        points: Vec<usize>,
        /// The picked lines, as indices into the draft's lines.
        lines: Vec<usize>,
        /// The signed distance of the copy, in SI metres: positive on the outer side, negative
        /// on the inner one.
        distance: f64,
    },
    /// Translate the whole draft so the centroid of its closed contour lands on the origin
    /// (`section center cog`).
    SectionCenter,
    /// Remove the picked points, lines and circles from the draft (`delete` in the section
    /// editor).
    SectionRemove {
        /// The picked points, as indices into the draft.
        points: BTreeSet<usize>,
        /// The picked lines, as indices into the draft's lines.
        lines: BTreeSet<usize>,
        /// The picked circles, as indices into the draft's circles.
        circles: BTreeSet<usize>,
    },
    /// Arm one creation tool of the section editor, or put it down (`None` = selection mode).
    SectionTool(Option<SectionTool>),
    /// Choose the construction method of the section editor's circle tool (`section tool circle …`).
    SectionCircleMethod(CircleMethod),
    /// Choose the construction method of the section editor's arc tool (`section tool arc …`).
    SectionArcMethod(ArcMethod),
    /// Choose the corner the section editor's fillet tool makes (`section tool fillet …`).
    SectionFilletMethod(FilletMethod),
    /// Append one **circle** to the custom-section draft (`section circle …`).
    SectionCircle {
        /// The centre of the circle, in the section plane (SI metres).
        center: DVec2,
        /// The radius of the circle, in metres.
        radius: f64,
    },
    /// Arm the radius edit of one circle or fillet arc (`section radius circle|line <id>`): the
    /// crosshair reads the distance from the curve's centre and the `Radius` field shows it.
    SectionRadiusEdit(RadiusTarget),
    /// Set the radius of one circle or fillet arc (`section radius circle|line <id> <radius>`).
    SectionRadius {
        /// The curve whose radius changes.
        target: RadiusTarget,
        /// The new radius, in the section plane (SI metres).
        radius: f64,
    },
    /// Put the radius edit down (`section radius off`).
    SectionRadiusOff,
    /// Round one corner of the custom-section draft (`section fillet` / `section chamfer`).
    SectionFillet {
        /// Which corner the gesture makes - an arc (a fillet) or a straight cut (a chamfer).
        method: FilletMethod,
        /// The first line of the corner, as an index into the draft's lines.
        first: usize,
        /// The second line of the corner, as an index into the draft's lines.
        second: usize,
        /// The radius (fillet) or the distance (chamfer), in the section plane (SI metres).
        size: f64,
    },
    /// Show or hide the section axes gizmo of the custom-section editor (`section axes`).
    SectionAxes(bool),
    /// Fit the custom-section editor's view to everything its draft draws (`section zoom all`).
    SectionZoomAll,
    /// Set the global target edge length of the tessellation (`section mesh size`), in metres.
    SectionMeshSize(f64),
    /// Build or rebuild the tessellation of the open section draft (`section mesh generate`).
    SectionMeshGenerate,
    /// Show or hide the tessellation on the canvas (`section mesh show`).
    SectionMeshShow(bool),
    /// Increase the density at the nearest mesh node (`section mesh refine node`), in metres.
    SectionMeshRefineNode {
        /// Where the node is, in the section plane (SI metres).
        at: DVec2,
        /// The target edge length asked for, or `None` for half of the local one.
        size: Option<f64>,
    },
    /// Add a mesh node and a density site at a point of the material (`section mesh add node`).
    SectionMeshAddNode {
        /// Where the node is, in the section plane (SI metres).
        at: DVec2,
        /// The target edge length asked for, or `None` for half of the local one.
        size: Option<f64>,
    },
    /// Drop the density edit nearest a point (`section mesh remove node`), in metres.
    SectionMeshRemoveNode {
        /// Where the node is, in the section plane (SI metres).
        at: DVec2,
    },
    /// Choose the construction method of the section editor's mesh tool (`section tool mesh …`).
    SectionMeshMethod(MeshMethod),
    /// Park the local-density gesture in its *select items* step: nothing is picked yet
    /// (`section mesh density` with no object picked).
    SectionMeshDensitySelect,
    /// Ask for the density factor of the local-density gesture on the pick in hand
    /// (`section mesh density`, the pick already made).
    SectionMeshDensityFactor,
    /// Put the local-density gesture down (`section mesh density off`).
    SectionMeshDensityOff,
    /// Increase the local density at the picked objects by `factor`, reaching `distance` global
    /// target edge lengths away (`section mesh density <factor> [<distance>]`).
    SectionMeshDensity {
        /// The density increase: the target edge length becomes `size / factor`.
        factor: f64,
        /// How far the density reaches from the picked objects, in multiples of the global target
        /// edge length.
        distance: f64,
    },
    /// Save the open section draft as a section of the model (`section save`), with its mesh.
    ///
    /// A draft opened from a section (`section edit`) updates that section in place - its id and
    /// its groups are kept; a fresh draft adds a section under a new id. When the line names a
    /// group, that group's members are made of the section in the same change. `close` closes the
    /// editor once the save went in - the Save answer of the unsaved-section prompt
    /// (`section unsaved save`); a failed save leaves the editor open.
    SaveSection {
        /// The unique name the section takes.
        name: String,
        /// The group whose members are made of the section, as it is before the change.
        group: Option<Group>,
        /// Whether the editor closes once the save succeeded (`section unsaved save`).
        close: bool,
    },
    /// Close the custom-section editor and drop its draft (`section discard`, and the `discard`
    /// answer of the unsaved-section prompt).
    DiscardSection,
    /// Open the **Unsaved section** prompt: `section discard` arrived while the draft holds work
    /// the project does not have (`section unsaved save|discard|cancel`).
    SectionUnsavedPrompt,
    /// Save the open section draft into the user section library (`section user save`).
    ///
    /// Not a model change: the library is user data beside the settings, so this is never an
    /// undo entry and never marks the project dirty. An entry of the same name is replaced.
    SaveUserSection {
        /// The name the library entry takes.
        name: String,
    },
    /// Add a section of the user library to the model (`section user add`), under a new id and
    /// the name made unique in the model.
    AddUserSection {
        /// The library entry to add.
        name: String,
        /// The group whose members are made of it, as it is before the change.
        group: Option<Group>,
    },
    /// Remove a section from the user library (`section user delete`).
    DeleteUserSection {
        /// The library entry to remove.
        name: String,
    },
    /// Store a section of the model in the user library (`section user export <id>`).
    ExportUserSection(SectionId),
    /// Open the user section library dialog (`section user`).
    OpenUserSectionDialog,
    /// Give the open custom-section draft another name (`section name <name>`): the editor tab
    /// shows it, and `section save` stores the section under it.
    SectionDraftName(String),
    /// Open a section of the model in the editor (`section edit`), with its mesh.
    EditSection(SectionId),
    /// Open a blank custom material in the `Materials` tab (`material custom`).
    MaterialCustom,
    /// Load a library entry into the `Materials` tab (`material load default|user "<name>"`).
    MaterialLoad {
        /// The library the line names.
        library: MaterialLibrary,
        /// The entry to load.
        name: String,
    },
    /// Add a library entry to the project as a material of its own (`material add
    /// default|user "<name>"`).
    ///
    /// One `AddMaterial` under the next id, the name made unique in the model: one undo entry,
    /// the project dirty, and the material is selectable by a group at once. The row click of the
    /// material library dialog is this line.
    AddLibraryMaterial {
        /// The library the line names.
        library: MaterialLibrary,
        /// The entry to add.
        name: String,
    },
    /// Open a project material in the `Materials` tab (`material edit <id>`), bringing the tool
    /// sidedock's `Materials` tab to the front.
    MaterialEdit(MaterialId),
    /// Rename the material being edited (`material name "<name>"`).
    MaterialName(String),
    /// Give the material being edited another standard (`material standard "<text>"`; an empty
    /// text clears it).
    MaterialStandard(Option<String>),
    /// Set one characteristic of the material being edited (`material set <field> <value>`), in
    /// SI.
    MaterialSet {
        /// The characteristic the line names.
        field: MaterialField,
        /// The value, in SI.
        value: f64,
    },
    /// Save the material being edited as a record of the project (`material save [<name>]`).
    ///
    /// One model change - `AddMaterial` under a fresh id, or `UpdateMaterial` when the draft was
    /// opened from a project material (`material edit`) - so one undo entry, and the project is
    /// unsaved work from here.
    SaveMaterial {
        /// The name the record takes, made unique in the model.
        name: String,
    },
    /// Save the material being edited into the user material library (`material user save
    /// [<name>]`): user data beside the settings, never an undo entry, never dirty.
    SaveUserMaterial {
        /// The name the library entry takes.
        name: String,
    },
    /// Remove an entry from the user material library (`material user delete <name>`).
    DeleteUserMaterial {
        /// The library entry to remove.
        name: String,
    },
    /// Store a material of the project in the user material library (`material user export <id>`).
    ExportUserMaterial(MaterialId),
    /// Open the material library dialog on one of the two libraries (`material library
    /// [default|user]`).
    OpenMaterialLibraryDialog(MaterialLibrary),
    /// Answer the unsaved-material prompt with Save: store the draft in the project and perform
    /// the held-back action.
    MaterialUnsavedSave,
    /// Answer the unsaved-material prompt with Discard: drop the draft and perform the held-back
    /// action.
    MaterialUnsavedDiscard,
    /// Answer the unsaved-material prompt with Cancel: leave the material as it was.
    MaterialUnsavedCancel,
    /// Open the `Command Reference` dialog.
    OpenHelpDialog,
    /// Move keyboard focus to the console prompt.
    FocusConsole,
    /// Empty the log.
    ClearLog,
    /// Put the orbit camera back to its spawn pose.
    ResetCamera,
    /// Write the active user settings file now.
    SaveSettings,
    /// Write the settings to `path` and make it the active file; `None` opens the
    /// save dialog, so the user can pick the file.
    SaveSettingsAs(Option<PathBuf>),
    /// Read `path` and make it the active file; `None` opens the load dialog.
    LoadSettings(Option<PathBuf>),
    /// Read `path` as a DXF/DWG drawing and add its lines, polylines and points to
    /// the model; `None` opens the import picker.
    ///
    /// The read and the planning happen in the dispatcher, next to the history entry
    /// the plan becomes, like a settings load - the command itself never touches the
    /// disk.
    ImportDrawing(Option<PathBuf>),
    /// Write the beams of the model to a DXF/DWG drawing, or open the OS save dialog
    /// for one when the request carries no path.
    ExportDrawing(ExportRequest),
    /// Read a project document and replace the model with it; `None` opens the OS open
    /// dialog.
    ///
    /// The read happens in the dispatcher, which also clears the undo history and the
    /// selection: a project replaces the model as a whole, so no change of the previous
    /// document could be undone against the new one.
    OpenProject(Option<PathBuf>),
    /// Write the project document, either the one the session is attached to or the one
    /// the request names.
    SaveProject(ProjectSaveRequest),
    /// Forget the recent project files (`file recent clear`).
    ClearRecent,
    /// Start an empty project: the model, the project units, the grid's project-level fields
    /// and the current group go back to their defaults, and the session is detached from its
    /// file.
    ///
    /// When the document has unsaved work the request is held back and the "Unsaved changes"
    /// dialog asks first; `SaveUnsaved` / `DiscardUnsaved` / `CancelUnsaved` are its answers.
    NewProject,
    /// Answer the unsaved-changes prompt with Save: write the document (asking for a file name
    /// when the session has none) and then perform the held-back action.
    SaveUnsaved,
    /// Answer the unsaved-changes prompt with Discard: perform the held-back action without
    /// saving.
    DiscardUnsaved,
    /// Answer the unsaved-changes prompt with Cancel: perform nothing.
    CancelUnsaved,
    /// Quit the application.
    Exit,
}

/// Errors a command line can fail with; the text is what the console prints.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum CommandError {
    /// No command with that name is registered.
    #[error("unknown command \"{name}\" - type \"help\" for the command reference")]
    Unknown { name: String },
    /// The arguments did not match the command's usage line.
    #[error("usage: {usage}")]
    Usage { usage: &'static str },
    /// An argument had the right shape but an unusable value.
    #[error("invalid value \"{value}\" - expected {expected}")]
    InvalidValue {
        value: String,
        expected: &'static str,
    },
    /// The argument had the right shape but was already taken.
    #[error("\"{chord}\" is already the shortcut of {action}")]
    Conflict {
        /// The chord that is already bound.
        chord: String,
        /// The id of the action that holds it.
        action: &'static str,
    },
    /// The line itself could not be read, e.g. an unterminated quote.
    #[error("{0}")]
    Parse(String),
    /// Something the command needs does not exist in this session.
    #[error("{0}")]
    Unavailable(&'static str),
}

/// Composes the command bus: the request queue, the registry and the log.
pub struct CommandPlugin;

impl Plugin for CommandPlugin {
    fn build(&self, app: &mut App) {
        let mut log = CommandLog::default();
        log.welcome();

        app.add_message::<CommandRequest>()
            .add_message::<ResetCamera>()
            .add_message::<AlignCamera>()
            .add_message::<OpenDrawingDialog>()
            .add_message::<OpenSettingsDialog>()
            .add_message::<OpenProjectDialog>()
            .insert_resource(log)
            .init_resource::<CommandRegistry>()
            // The model history: the stacks every model change is recorded on. Only
            // `dispatch_commands` writes them.
            .init_resource::<History>()
            .add_systems(Update, dispatch_commands);
    }
}

/// The commands that would restore `colors`, viewport background first.
///
/// The console prints them, and the color dialog sends them on `OK`, so the log
/// always contains the exact lines that reproduce the current colors - including
/// the five chrome surfaces (`colors set frame`, `set dialog`, `set top`,
/// `set intermediate`, `set highlighted`) that the bars, the tabs, the dialog bodies,
/// their sections and the chosen lines are drawn from, and the drag edge colour.
pub(crate) fn color_commands(colors: GuiColors) -> [String; 8] {
    let background = &colors.background;
    let background = match background.mode {
        BackgroundMode::Solid => format!(
            "colors set background solid {}",
            format_color(background.color)
        ),
        BackgroundMode::Gradient => format!(
            "colors set background gradient {} {} {}",
            format_color(background.color),
            format_color(background.gradient.end_color),
            background.gradient.direction.name(),
        ),
    };
    [
        background,
        format!("colors set frame {}", format_color(colors.background_frame)),
        format!(
            "colors set dialog {}",
            format_color(colors.background_dialog)
        ),
        format!("colors set top {}", format_color(colors.background_top)),
        format!(
            "colors set intermediate {}",
            format_color(colors.background_intermediate)
        ),
        format!(
            "colors set highlighted {}",
            format_color(colors.background_highlighted)
        ),
        format!("colors set edge {}", format_color(colors.drag_edge)),
        format!(
            "colors set console {} {}",
            format_color(colors.console.background),
            format_color(colors.console.text)
        ),
    ]
}

/// The commands that would restore `fonts`, menu first.
///
/// Like [`color_commands`], these are the lines the console prints and the lines
/// the UI settings dialog sends on `OK`, so the log always contains the exact
/// commands that reproduce the current text sizes.
pub(crate) fn font_commands(fonts: FontSettings) -> [String; 2] {
    [
        format!("font menu size {}", fonts.menu()),
        format!("font console size {}", fonts.console()),
    ]
}

/// The commands that would restore the contextual menu appearance.
///
/// Like [`font_commands`], these are the lines the console prints and the lines the
/// `Context menu` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the background, the text colour and the text size.
pub(crate) fn menu_commands(menu: MenuSettings) -> [String; 3] {
    let menu = menu.clamped();
    [
        format!(
            "menu background {}",
            crate::app::settings::format_hex(menu.background)
        ),
        format!("menu text {}", crate::app::settings::format_hex(menu.text)),
        format!("menu font size {}", menu.font_size()),
    ]
}

/// The command that selects `language`.
///
/// Like [`font_commands`], this is the line the console prints and the line the
/// `Language` tab sends on `OK`, so the log always contains the exact command that
/// reproduces the current language. The verb and its argument stay English.
pub(crate) fn language_command(language: Language) -> String {
    format!("language {}", language.code())
}

/// The command that selects the 3D navigation `style`.
///
/// Like [`language_command`], this is the line the console prints and the line the
/// `View control` tab sends on `OK`, so the log always contains the exact command
/// that reproduces the current mouse bindings.
pub(crate) fn navigation_command(style: NavigationStyle) -> String {
    format!("view navigation {}", style.name())
}

/// The commands that would restore `gizmo`, corner first.
///
/// Like [`font_commands`], these are the lines the console prints and the lines
/// the `Gizmo` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the gizmo placement.
pub(crate) fn gizmo_commands(gizmo: GizmoSettings) -> [String; 2] {
    let gizmo = gizmo.clamped();
    [
        format!("gizmo corner {}", gizmo.corner.name()),
        format!("gizmo size {}", gizmo.size),
    ]
}

/// The command that sets the diameter of a node marker, in centimetres.
///
/// Rounded to a tenth of a centimetre - the precision the field of the `Nodes` frame
/// offers - so a dragged value and a typed one produce the same line, and the console
/// log and `docs/commands.md` show the same number.
pub(crate) fn node_size_command(size: f32) -> String {
    format!("nodes size {}", tenths(size))
}

/// The command that paints every node marker with `color`.
///
/// The colour is global: one line repaints the whole model, and the swatch of the
/// `Nodes` frame queues exactly this line once the picker's gesture ends.
pub(crate) fn node_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("nodes color {}", crate::app::settings::format_hex(color))
}

/// The command that sets how much larger than the marker the hover ring is drawn, in
/// points.
///
/// Rounded to a tenth of a point, like the marker size, so the field, the log and the
/// settings file agree on the same number.
pub(crate) fn node_hover_diameter_command(diameter: f32) -> String {
    format!("nodes hover diameter {}", tenths(diameter))
}

/// The command that paints the hover ring with `color`.
pub(crate) fn node_hover_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "nodes hover color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that sets how much larger than the marker the selection ring is drawn,
/// in points.
pub(crate) fn node_selection_diameter_command(diameter: f32) -> String {
    format!("nodes selection diameter {}", tenths(diameter))
}

/// The command that paints the selection ring - and the id of a selected node - with
/// `color`.
pub(crate) fn node_selection_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "nodes selection color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that paints the ghost marker the node tool previews with `color`.
pub(crate) fn node_ghost_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("nodes ghost color {}", format_color(color))
}

/// `value` rounded to a tenth, the resolution the `Nodes` frame's fields offer.
fn tenths(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

/// The commands that would restore the hover ring: its extra diameter, then its colour.
pub(crate) fn node_hover_commands(display: NodeDisplay) -> [String; 2] {
    [
        node_hover_diameter_command(display.hover_diameter()),
        node_hover_color_command(display.hover_color()),
    ]
}

/// The commands that would restore the selection ring: its extra diameter, then its
/// colour (which the id of a selected node is lettered with too).
pub(crate) fn node_selection_commands(display: NodeDisplay) -> [String; 2] {
    [
        node_selection_diameter_command(display.selection_diameter()),
        node_selection_color_command(display.selection_color()),
    ]
}

/// The commands that would restore `display`: the marker, its two highlight rings, then the
/// ghost marker the node tool previews.
///
/// Like [`gizmo_commands`], these are the lines the console prints, so the log always
/// contains the exact commands that reproduce what the viewport draws.
pub(crate) fn nodes_commands(display: NodeDisplay) -> [String; 7] {
    let [hover_diameter, hover_color] = node_hover_commands(display);
    let [selection_diameter, selection_color] = node_selection_commands(display);
    [
        node_size_command(display.size()),
        node_color_command(display.color()),
        hover_diameter,
        hover_color,
        selection_diameter,
        selection_color,
        node_ghost_color_command(display.ghost_color()),
    ]
}

/// The command that sets the diameter of a draft point's marker, in millimetres.
///
/// Rounded to a tenth - the resolution the `Size:` field of the `Geometry` frame offers - so a
/// dragged value and a typed one produce the same line.
pub(crate) fn section_point_size_command(size: f32) -> String {
    format!("sections point size {}", tenths(size))
}

/// The command that paints every draft point's marker with `color`.
pub(crate) fn section_point_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections point color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that sets the thickness a drawn line is painted with, in points.
pub(crate) fn section_line_width_command(width: f32) -> String {
    format!("sections line width {}", tenths(width))
}

/// The command that sets the thickness a construction object is painted with, in points.
pub(crate) fn section_construction_width_command(width: f32) -> String {
    format!("sections construction width {}", tenths(width))
}

/// The command that paints every construction object with `color`.
pub(crate) fn section_construction_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections construction color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that sets the line type a construction object is painted with.
pub(crate) fn section_construction_style_command(
    style: crate::app::settings::ConstructionStyle,
) -> String {
    format!("sections construction style {}", style.name())
}

/// The command that paints every drawn line with `color`.
pub(crate) fn section_line_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections line color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that sets how far **beyond** a point's marker the ring of an open point is drawn,
/// in points.
pub(crate) fn section_ring_diameter_command(diameter: f32) -> String {
    format!("sections ring diameter {}", tenths(diameter))
}

/// The command that paints the ring of an open point with `color`.
pub(crate) fn section_ring_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections ring color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that paints the highlight of a closed contour with `color`.
pub(crate) fn section_fill_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections fill color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that paints the tessellation of a section with `color`.
pub(crate) fn section_mesh_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections mesh color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that sets the size the handles of an arc edge are drawn with, in millimetres.
pub(crate) fn section_handle_size_command(size: f32) -> String {
    format!("sections handle size {}", tenths(size))
}

/// The command that paints the handles of an arc edge with `color`.
pub(crate) fn section_handle_color_command(color: bevy_egui::egui::Color32) -> String {
    format!(
        "sections handle color {}",
        crate::app::settings::format_hex(color)
    )
}

/// The command that would restore the tessellation's colour.
pub(crate) fn section_mesh_commands(display: SectionDisplay) -> [String; 1] {
    [section_mesh_color_command(display.mesh_color())]
}

/// The commands that would restore the handles of an arc edge: their size, then their colour.
pub(crate) fn section_handle_commands(display: SectionDisplay) -> [String; 2] {
    [
        section_handle_size_command(display.handle_size()),
        section_handle_color_command(display.handle_color()),
    ]
}

/// The commands that would restore the point marker of the section editor: its size, then its
/// colour.
pub(crate) fn section_point_commands(display: SectionDisplay) -> [String; 2] {
    [
        section_point_size_command(display.point_size()),
        section_point_color_command(display.point_color()),
    ]
}

/// The commands that would restore the drawn line of the section editor: its thickness, then its
/// colour.
pub(crate) fn section_line_commands(display: SectionDisplay) -> [String; 2] {
    [
        section_line_width_command(display.line_width()),
        section_line_color_command(display.line_color()),
    ]
}

/// The commands that would restore the ring of an open point: its extra diameter, then its
/// colour.
pub(crate) fn section_ring_commands(display: SectionDisplay) -> [String; 2] {
    [
        section_ring_diameter_command(display.ring_diameter()),
        section_ring_color_command(display.ring_color()),
    ]
}

/// The command that would restore the highlight of a closed contour: its colour - whose alpha
/// factor is the transparency of the fill.
pub(crate) fn section_fill_commands(display: SectionDisplay) -> [String; 1] {
    [section_fill_color_command(display.fill_color())]
}

/// The commands that would restore a construction object of the section editor: its thickness,
/// its colour, then its line type.
pub(crate) fn section_construction_commands(display: SectionDisplay) -> [String; 3] {
    [
        section_construction_width_command(display.construction_width()),
        section_construction_color_command(display.construction_color()),
        section_construction_style_command(display.construction_style()),
    ]
}

/// The commands that would restore `display`: the point marker, the line, the ring of an open
/// point, the highlight of a closed contour, the tessellation's colour, the arc handles, then the
/// construction object.
///
/// Like [`nodes_commands`], these are the lines the console prints, so the log always contains the
/// exact commands that reproduce what the section editor draws.
pub(crate) fn sections_commands(display: SectionDisplay) -> [String; 13] {
    let [point_size, point_color] = section_point_commands(display);
    let [line_width, line_color] = section_line_commands(display);
    let [ring_diameter, ring_color] = section_ring_commands(display);
    let [fill_color] = section_fill_commands(display);
    let [mesh_color] = section_mesh_commands(display);
    let [handle_size, handle_color] = section_handle_commands(display);
    let [construction_width, construction_color, construction_style] =
        section_construction_commands(display);
    [
        point_size,
        point_color,
        line_width,
        line_color,
        ring_diameter,
        ring_color,
        fill_color,
        mesh_color,
        handle_size,
        handle_color,
        construction_width,
        construction_color,
        construction_style,
    ]
}

/// The command that creates a node at `position`, in the project unit.
///
/// Built from metres, so the 3D view's click, the typed coordinates of the creation
/// crosshair and the `+` row of the node table write the same line for the same point:
/// the console log then holds the exact command that recreates the node, and the
/// history holds one entry per creation.
pub(crate) fn node_add_command(position: DVec3, unit: LengthUnit) -> String {
    format!(
        "model node add {} {} {}",
        format_length(unit, position.x),
        format_length(unit, position.y),
        format_length(unit, position.z)
    )
}

/// The command that translates every selected node by `delta`, in the project unit.
///
/// Built from metres, so every mode of the graphical move writes the same line for the same
/// displacement: the console log then holds the exact command that reproduces the move, and the
/// history holds one entry for the whole selection.
pub(crate) fn node_move_by_command(delta: DVec3, unit: LengthUnit) -> String {
    format!(
        "model node move by {} {} {}",
        format_length(unit, delta.x),
        format_length(unit, delta.y),
        format_length(unit, delta.z)
    )
}

/// The command that restores `selection`, the objects selected in the 3D view.
///
/// The line a click queues is the shortest form (`select node 3`), while this one is the
/// canonical description of the whole selection: replaying it selects exactly these
/// objects again, and `select clear` is what an empty selection prints.
pub(crate) fn selection_command(selection: &Selection) -> String {
    if selection.is_empty() {
        return "select clear".to_owned();
    }
    let mut line = String::from("select");
    if !selection.nodes().is_empty() {
        let ids: Vec<String> = selection.iter_nodes().map(|id| id.to_string()).collect();
        line.push_str(&format!(" node {}", ids.join(" ")));
    }
    if !selection.beams().is_empty() {
        let ids: Vec<String> = selection.iter_beams().map(|id| id.to_string()).collect();
        line.push_str(&format!(" beam {}", ids.join(" ")));
    }
    line
}

/// The commands that restore how the selection window is drawn: the crossing outline and fill,
/// then the enclosing-window outline and fill.
///
/// Like every other canonical line, these are the very commands the console accepts and the
/// lines the log records, so a replayed log reproduces the box.
pub(crate) fn selection_window_commands(display: SelectionWindowDisplay) -> [String; 4] {
    let display = display.clamped();
    [
        selection_window_crossing_color_command(display.crossing_color()),
        selection_window_crossing_fill_command(display.crossing_fill()),
        selection_window_window_color_command(display.window_color()),
        selection_window_window_fill_command(display.window_fill()),
    ]
}

/// The command that paints the **crossing** selection window's outline - the pointer moving
/// left, and the lasso's - with `color`.
pub(crate) fn selection_window_crossing_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("select window crossing color {}", format_color(color))
}

/// The command that fills the **crossing** selection window - the pointer moving left, and the
/// lasso - with `color`.
pub(crate) fn selection_window_crossing_fill_command(color: bevy_egui::egui::Color32) -> String {
    format!("select window crossing fill {}", format_color(color))
}

/// The command that paints the **enclosing** selection window's outline - the pointer moving
/// right - with `color`.
pub(crate) fn selection_window_window_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("select window window color {}", format_color(color))
}

/// The command that fills the **enclosing** selection window - the pointer moving right - with
/// `color`.
pub(crate) fn selection_window_window_fill_command(color: bevy_egui::egui::Color32) -> String {
    format!("select window window fill {}", format_color(color))
}

/// The command that sets the thickness the beams are drawn with, in centimetres.
pub(crate) fn beam_size_command(size: f32) -> String {
    format!("beams size {}", tenths(size))
}

/// The command that sets how long one axis of a selected beam's local gizmo is drawn, in
/// points.
pub(crate) fn beam_gizmo_size_command(size: f32) -> String {
    format!("beams gizmo size {}", tenths(size))
}

/// The command that sets how large the triangle of the middle snapping is drawn, in points.
pub(crate) fn beam_middle_size_command(size: f32) -> String {
    format!("beams middle size {}", tenths(size))
}

/// The command that sets how large the hourglass of the beam snapping is drawn, in points.
pub(crate) fn beam_snap_size_command(size: f32) -> String {
    format!("beams snap size {}", tenths(size))
}

/// The command that splits beam `id` `distance` metres from its start, in the project unit.
///
/// Built from the captured member and the distance the crosshair read, so the line the console
/// records is the very command a user could type - and the one that reproduces the cut.
pub(crate) fn beam_split_command(id: BeamId, distance: f64, unit: LengthUnit) -> String {
    format!("model beam split {} {}", id, format_length(unit, distance))
}

/// The command that creates a group named `name` and painted `color`.
///
/// The name is quoted, so a name with spaces reaches the command as one argument; the colour is
/// the swatch of the `+` row of the group table, so what the field shows is what the line says.
pub(crate) fn group_add_command(name: &str, color: bevy_egui::egui::Color32) -> String {
    format!("model group add \"{name}\" {}", format_color(color))
}

/// The command that renames group `id` to `name`, quoted like [`group_add_command`].
pub(crate) fn group_rename_command(id: GroupId, name: &str) -> String {
    format!("model group rename {} \"{name}\"", id)
}

/// The command that paints every member of group `id` with `color`.
pub(crate) fn group_color_command(id: GroupId, color: bevy_egui::egui::Color32) -> String {
    format!("model group color {} {}", id, format_color(color))
}

/// The command that deletes group `id`.
pub(crate) fn group_delete_command(id: GroupId) -> String {
    format!("model group delete {}", id)
}

/// The command that makes `group` the group a newly created member joins.
pub(crate) fn group_current_command(group: GroupId) -> String {
    format!("model group current {group}")
}

/// The command that selects every member of `group` in the 3D view.
///
/// A group holds members - the beams the group's colour paints - so the line is `select group
/// <id>`: the verb is what expands the group to those members, exactly as a typed line would.
pub(crate) fn group_select_command(group: GroupId) -> String {
    format!("select group {group}")
}

/// The command that makes the members of `group` be made of `section`, or of none.
pub(crate) fn group_section_command(group: GroupId, section: Option<SectionId>) -> String {
    match section {
        Some(section) => format!("model group section {} {}", group, section),
        None => format!("model group section {} none", group),
    }
}

/// The command that makes the members of `group` be made of `material`, or of none.
pub(crate) fn group_material_command(group: GroupId, material: Option<MaterialId>) -> String {
    match material {
        Some(material) => format!("model group material {} {}", group, material),
        None => format!("model group material {} none", group),
    }
}

/// The command that renames section `id` to `name`, quoted like [`group_rename_command`].
pub(crate) fn section_rename_command(id: SectionId, name: &str) -> String {
    format!("section rename {} \"{name}\"", id)
}

/// The command that deletes section `id`.
pub(crate) fn section_delete_command(id: SectionId) -> String {
    format!("section delete {}", id)
}

/// The command that opens section `id` in the custom-section editor.
///
/// It is the `Edit Section` item of the section sheet's row menu and the row's double click:
/// the verb loads the section's outline, mesh and construction objects into the draft and brings
/// the editor tab to the front, exactly as a typed line does.
pub(crate) fn section_edit_command(id: SectionId) -> String {
    format!("section edit {}", id)
}

/// The line the user library dialog queues: add the library entry `name` to the project.
pub(crate) fn section_user_add_command(name: &str) -> String {
    format!("section user add \"{name}\"")
}

/// The line the user library dialog queues: remove the entry `name` from the library.
pub(crate) fn section_user_delete_command(name: &str) -> String {
    format!("section user delete \"{name}\"")
}

/// The line the Custom section's name dialog queues: open the editor on `name`.
pub(crate) fn section_custom_command(name: &str) -> String {
    format!("section custom \"{name}\"")
}

/// The line the editor tab's inline rename queues: give the draft the name `name`.
///
/// The name is quoted, so a name holding spaces reaches the command as one argument; a double
/// quote cannot be part of a section name (`section_name` refuses one), so it is dropped from the
/// line rather than breaking its quoting.
pub(crate) fn section_name_command(name: &str) -> String {
    format!("section name \"{}\"", name.replace('"', ""))
}

/// The line the material library dialog queues: add the entry `name` of `library` to the project
/// as a material of its own.
pub(crate) fn material_add_command(library: MaterialLibrary, name: &str) -> String {
    format!("material add {} \"{name}\"", library.name())
}

/// The line the material library dialog queues: remove the entry `name` from the user library.
pub(crate) fn material_user_delete_command(name: &str) -> String {
    format!("material user delete \"{name}\"")
}

/// The command that opens material `id` in the `Materials` tab.
///
/// It is what a row of the `Materials` sheet of the properties panel queues on a click: the verb
/// loads the record into the tab and brings the tool sidedock's `Materials` tab to the front,
/// exactly as a typed line does.
pub(crate) fn material_edit_command(id: MaterialId) -> String {
    format!("material edit {}", id)
}

/// The command that deletes material `id` - the `×` of its row in the `Materials` sheet.
pub(crate) fn material_delete_command(id: MaterialId) -> String {
    format!("material delete {}", id)
}

/// One drawn edge of the custom section - the line the section view's tool queues.
///
/// The coordinates are in the **millimetres** the section view works in, so a click and a
/// typed coordinate mean the same thing.
pub(crate) fn section_line_command(start: DVec2, end: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section line {} {} {} {}",
        mm(start.x),
        mm(start.y),
        mm(end.x),
        mm(end.y)
    )
}

/// One **point** of the custom section - the line the section view's node tool queues.
///
/// The coordinates are in the **millimetres** the section view works in, so a click and a typed
/// coordinate mean the same thing.
pub(crate) fn section_point_command(at: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section point {} {}", mm(at.x), mm(at.y))
}

/// The canonical `section select …` line for `points`, `lines` and `circles`.
///
/// The ids are **1-based** on the command line, like every other id of the application: the draft
/// stores indices, and `section select` is the one place the two meet. The points come first, then
/// the lines, then the circles, each group's ids ascending, so the line is the one `section
/// select` prints back.
pub(crate) fn section_select_command(
    points: &BTreeSet<usize>,
    lines: &BTreeSet<usize>,
    circles: &BTreeSet<usize>,
) -> String {
    if points.is_empty() && lines.is_empty() && circles.is_empty() {
        return "section select clear".to_owned();
    }
    let mut line = String::from("section select");
    if !points.is_empty() {
        line.push_str(" point");
        for id in points {
            line.push_str(&format!(" {}", id + 1));
        }
    }
    if !lines.is_empty() {
        line.push_str(" line");
        for id in lines {
            line.push_str(&format!(" {}", id + 1));
        }
    }
    if !circles.is_empty() {
        line.push_str(" circle");
        for id in circles {
            line.push_str(&format!(" {}", id + 1));
        }
    }
    line
}

/// The command that translates the section draft's picked points by `by`, in millimetres.
pub(crate) fn section_move_command(by: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section move by {} {}", mm(by.x), mm(by.y))
}

/// The command that adds a translated copy of the section draft's picked geometry at `by`, in
/// millimetres: the line the canvas' copy gesture queues.
pub(crate) fn section_copy_command(by: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section copy by {} {}", mm(by.x), mm(by.y))
}

/// The command that adds an offset copy of the section draft's picked geometry at `distance`, in
/// millimetres (positive on the outer side, negative on the inner one): the line the canvas'
/// offset gesture queues.
pub(crate) fn section_offset_command(distance: f64) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section offset {}", mm(distance))
}

/// The command that turns the section draft's picked geometry about `about`, in millimetres, by
/// `degrees` (positive counter-clockwise): the line the canvas' rotate gesture queues.
pub(crate) fn section_rotate_command(about: DVec2, degrees: f64) -> String {
    /// `value` millimetres (or degrees), with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section rotate {} {} {}",
        mm(about.x),
        mm(about.y),
        mm(degrees)
    )
}

/// The command that scales the section draft's picked geometry about `base`, in millimetres, by
/// `factor`: the line the canvas' scale gesture queues.
pub(crate) fn section_scale_command(base: DVec2, factor: f64) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section scale {} {} {}",
        mm(base.x),
        mm(base.y),
        format_number((factor * 1e3).round() / 1e3)
    )
}

/// The command that adds a mirrored copy of the section draft's picked geometry across the axis
/// through `first` and `second`, in millimetres: the line the canvas' symmetry gesture queues.
pub(crate) fn section_symmetry_command(first: DVec2, second: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section symmetry {} {} {} {}",
        mm(first.x),
        mm(first.y),
        mm(second.x),
        mm(second.y)
    )
}

/// The command that moves one handle of the section draft's arc edge `line` (0-based) to `at`,
/// in millimetres: the line the canvas' handle drag queues.
pub(crate) fn section_arc_handle_command(line: usize, handle: ArcHandle, at: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section arc line {} {} {} {}",
        line + 1,
        handle.name(),
        mm(at.x),
        mm(at.y)
    )
}

/// The `section arc 3points <y1> <z1> <y2> <z2> <y3> <z3>` line of one arc edge, in millimetres:
/// its start, a point on the arc and its end.
pub(crate) fn section_arc_points_command(points: [DVec2; 3]) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section arc 3points {} {} {} {} {} {}",
        mm(points[0].x),
        mm(points[0].y),
        mm(points[1].x),
        mm(points[1].y),
        mm(points[2].x),
        mm(points[2].y)
    )
}

/// The `section arc start center end <y1> <z1> <y2> <z2> <y3> <z3>` line of one arc edge, in
/// millimetres: its start, the centre of its circle and the picked end (projected onto the
/// circle when the command runs).
pub(crate) fn section_arc_center_end_command(start: DVec2, center: DVec2, end: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section arc start center end {} {} {} {} {} {}",
        mm(start.x),
        mm(start.y),
        mm(center.x),
        mm(center.y),
        mm(end.x),
        mm(end.y)
    )
}

/// The `section arc start center angle <y1> <z1> <y2> <z2> <angle>` line of one arc edge, in
/// millimetres and **degrees**: its start, the centre of its circle and the signed sweep
/// (positive counter-clockwise, negative clockwise).
pub(crate) fn section_arc_center_angle_command(
    start: DVec2,
    center: DVec2,
    degrees: f64,
) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section arc start center angle {} {} {} {} {}",
        mm(start.x),
        mm(start.y),
        mm(center.x),
        mm(center.y),
        format_number(degrees)
    )
}

/// The `section rectangle <y1> <z1> <y2> <z2>` line of one rectangle, in millimetres: its two
/// opposite corners, normalised to the low corner `(min Y, min Z)` then the high one
/// `(max Y, max Z)` - the line the canvas' rectangle tool queues and the command prints back.
pub(crate) fn section_rectangle_command(first: DVec2, second: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    let (y0, y1) = if first.x <= second.x {
        (first.x, second.x)
    } else {
        (second.x, first.x)
    };
    let (z0, z1) = if first.y <= second.y {
        (first.y, second.y)
    } else {
        (second.y, first.y)
    };
    format!(
        "section rectangle {} {} {} {}",
        mm(y0),
        mm(z0),
        mm(y1),
        mm(z1)
    )
}

/// The line that arms or puts down `tool`; `armed` is the state it prints.
pub(crate) fn section_tool_command(tool: SectionTool, armed: bool) -> String {
    let state = if armed { "on" } else { "off" };
    format!("section tool {} {state}", tool.name())
}

/// The line that shows or hides the section axes gizmo; `shown` is the state it prints.
pub(crate) fn section_axes_command(shown: bool) -> String {
    let state = if shown { "on" } else { "off" };
    format!("section axes {state}")
}

/// The line that marks the picked geometry as construction objects (or contour objects);
/// `construction` is the state it prints.
pub(crate) fn section_construction_command(construction: bool) -> String {
    let state = if construction { "on" } else { "off" };
    format!("section construction {state}")
}

/// The five ways a section can be described - the menu the `Sections` sheet's `+` row opens.
///
/// Every method is a command line (`section dialog`, `section variable`, …), so the menu and the
/// console mean the same thing: a click queues the line the user could have typed.
/// [`Self::Parametric`] opens the dialog and [`Self::Custom`] the 2D editor; the other three
/// answer with what they would open (`CommandError::Unavailable`, which the console prints)
/// until their phase lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionMethod {
    /// A shape and its dimensions - the Section dialog.
    Parametric,
    /// One profile interpolated between the two ends of a member.
    Variable,
    /// The commercial profile catalogue.
    Library,
    /// The profiles the user saved.
    User,
    /// A 2D-edit outline.
    Custom,
}

impl SectionMethod {
    /// Every method, in the order the menu lists them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Parametric,
        Self::Variable,
        Self::Library,
        Self::User,
        Self::Custom,
    ];

    /// The `section` sub-command that asks for this method.
    pub(crate) fn sub_command(self) -> &'static str {
        match self {
            Self::Parametric => "dialog",
            Self::Variable => "variable",
            Self::Library => "library",
            Self::User => "user",
            Self::Custom => "custom",
        }
    }

    /// The line the menu queues.
    pub(crate) fn command(self) -> String {
        format!("section {}", self.sub_command())
    }
}

/// What a radius edit of the section draft changes: a circle of the draft or a fillet arc edge.
///
/// Both are named by their **0-based index** in the draft - the 1-based id of a `section radius`
/// line, like every id of a `section` line (`section select line 1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RadiusTarget {
    /// The circle at this index in the draft's circles (`section radius circle <id>`).
    Circle(usize),
    /// The arc edge at this index in the draft's lines (`section radius line <id>`).
    Line(usize),
}

/// The six drawing tools of the section editor - the icons of the `Geometry` frame.
///
/// Every tool is a command line (`section tool <name>`), so the `Geometry` frame and the console
/// mean the same thing: a click queues the line the user could have typed. `point`, `line`,
/// `rectangle`, `circle`, `arc` and `fillet` are the tools the canvas draws with; the
/// **construction** toggle that closes the row is an action on the pick (`section construction`),
/// not a tool in hand.
///
/// The first tool is **`point`**, never `node`: a node belongs to the 3D view's model, while the
/// section editor places **points** of its draft (`section point <y> <z>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionTool {
    /// Places a point of the draft (`section point`).
    Point,
    /// Draws an edge of the outline.
    Line,
    /// Draws a rectangle from two opposite corners (`section rectangle`).
    Rectangle,
    /// Draws a circular edge.
    Circle,
    /// Draws an arc edge - a part of a circle.
    Arc,
    /// Rounds a corner of the outline off - an arc (fillet) or a straight cut (chamfer).
    Fillet,
    /// Refines a node of the tessellation or adds one (`section tool mesh refine|node`).
    Mesh,
}

impl SectionTool {
    /// Every tool, in the order the `Geometry` frame draws them.
    ///
    /// The mesh tool is not one of them: its two methods fill the `Tessellation` frame instead.
    /// The construction toggle closes the row after them: it marks the picked geometry, it is not
    /// a tool in hand.
    pub(crate) const ALL: [Self; 6] = [
        Self::Point,
        Self::Line,
        Self::Rectangle,
        Self::Circle,
        Self::Arc,
        Self::Fillet,
    ];

    /// The `section tool` argument that names this tool.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Line => "line",
            Self::Rectangle => "rectangle",
            Self::Circle => "circle",
            Self::Arc => "arc",
            Self::Fillet => "fillet",
            Self::Mesh => "mesh",
        }
    }

    /// The tool `text` names, or `None` when it names no tool.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        if text == "mesh" {
            return Some(Self::Mesh);
        }
        Self::ALL.into_iter().find(|tool| tool.name() == text)
    }

    /// The line that arms this tool - the `toggle` form of its icon.
    pub(crate) fn toggle_command(self) -> String {
        format!("section tool {} toggle", self.name())
    }

    /// The line that puts this tool down, leaving the editor in selection mode.
    ///
    /// A `… off` line is what `Esc` queues, so the console records the escape like any other
    /// action (`.clinerules/20-bevy.md`, *editing tools*).
    pub(crate) fn off_command(self) -> String {
        format!("section tool {} off", self.name())
    }
}

/// The **modifiers** of the section editor: the gestures that work on the picked geometry of the
/// draft rather than drawing new geometry - the icon row under the drawing tools of the
/// `Geometry` frame and the `section` lines behind it.
///
/// Every modifier is a command line (`section move`, `section rotate`, `section scale`,
/// `section symmetry`, `section copy`, `section erase`), so a click on its icon, the canvas
/// gesture and a typed line mean the same thing: the bare form arms the gesture and the canvas
/// ends it as the command with its point, angle, factor or offset. `off` puts the gesture in hand
/// down - the lines `Esc` queues, so the console records the escape like any other action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SectionModifier {
    /// Translates the picked geometry (`section move` / `section move by <dy> <dz>`).
    Move,
    /// Turns the picked geometry about a centre (`section rotate` / `section rotate <cy> <cz>
    /// <angle>`).
    Rotate,
    /// Scales the picked geometry about a base point (`section scale` / `section scale <by> <bz>
    /// <factor>`).
    Scale,
    /// Adds a mirrored copy of the picked geometry (`section symmetry` / `section symmetry <y1>
    /// <z1> <y2> <z2>`).
    Symmetry,
    /// Adds a translated copy of the picked geometry (`section copy` / `section copy by <dy>
    /// <dz>`).
    Copy,
    /// Adds an offset copy of the picked geometry (`section offset` / `section offset
    /// <distance>`): the copy sits `distance` from the original, negative on the inner side.
    Offset,
    /// Erases the items clicked on the canvas (`section erase` / `section erase point|line <id>`).
    Erase,
}

impl SectionModifier {
    /// Every modifier, in the order the `Geometry` frame draws its icons.
    #[cfg(test)]
    pub(crate) const ALL: [Self; 7] = [
        Self::Move,
        Self::Rotate,
        Self::Scale,
        Self::Symmetry,
        Self::Copy,
        Self::Offset,
        Self::Erase,
    ];

    /// The word a `section …` line names this modifier with.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Rotate => "rotate",
            Self::Scale => "scale",
            Self::Symmetry => "symmetry",
            Self::Copy => "copy",
            Self::Offset => "offset",
            Self::Erase => "erase",
        }
    }

    /// The line that puts the gesture in hand down: `section <modifier> off`.
    pub(crate) fn off_command(self) -> String {
        format!("section {} off", self.name())
    }
}

/// What `section construction` asks of the picked lines and circles - the word its line carries
/// (`on`, `off` or `toggle`).
///
/// The action is also what the construction toggle remembers while it waits for its *select items*
/// step (`Effect::SectionConstructionSelect`): `Enter` confirms the pick by queueing the very line
/// again ([`Self::command`]), and `Esc` puts the step down with `section construction cancel`
/// ([`SECTION_CONSTRUCTION_CANCEL`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConstructionAction {
    /// Make the picked objects construction objects (`section construction on`).
    On,
    /// Make the picked objects contour objects again (`section construction off`).
    Off,
    /// Flip the pick as a group (`section construction toggle`, the icon's line).
    Toggle,
}

impl ConstructionAction {
    /// The word a `section construction …` line spells this action with.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
            Self::Toggle => "toggle",
        }
    }

    /// The action `text` names, or `None` when it names none of the three.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        [Self::On, Self::Off, Self::Toggle]
            .into_iter()
            .find(|action| action.name() == text)
    }

    /// The `section construction …` line that runs this action again - what the canvas queues
    /// when `Enter` confirms the pick of its *select items* step.
    pub(crate) fn command(self) -> String {
        format!("section construction {}", self.name())
    }
}

/// The three ways the circle tool builds a circle - the menu the `Circle` icon opens.
///
/// Every method is a command line (`section tool circle center`, `… diameter`, `… 3points`), so
/// the menu and the console mean the same thing: a click queues the line the user could have
/// typed. Whichever method is armed, the canvas walks the user through the points it needs and
/// the finished circle leaves as one `section circle …` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum CircleMethod {
    /// The centre, then the radius - typed in the `Radius` field or clicked on the view.
    #[default]
    CenterRadius,
    /// Two points the circle runs through, opposite each other: they are its diameter.
    Diameter,
    /// Three points the circle runs through.
    ThreePoints,
}

impl CircleMethod {
    /// Every method, in the order the `Circle` icon's menu lists them.
    pub(crate) const ALL: [Self; 3] = [Self::CenterRadius, Self::Diameter, Self::ThreePoints];

    /// The `section tool circle` argument that names this method.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::CenterRadius => "center",
            Self::Diameter => "diameter",
            Self::ThreePoints => "3points",
        }
    }

    /// The method `text` names, or `None` when it names no method.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.name() == text)
    }

    /// The line that arms the circle tool with this method - the `Circle` icon's menu items.
    pub(crate) fn command(self) -> String {
        format!("section tool circle {}", self.name())
    }
}

/// The line that arms the circle tool with `method`, or puts it down when `armed` is false.
pub(crate) fn section_circle_tool_command(method: CircleMethod, armed: bool) -> String {
    if armed {
        format!("section tool circle {}", method.name())
    } else {
        "section tool circle off".to_owned()
    }
}

/// The three ways the arc tool builds an arc - the menu the `Arc` icon opens.
///
/// Every method is a command line (`section tool arc 3points`, `… start-center-end`,
/// `… start-center-angle`), so the menu and the console mean the same thing: a click queues the
/// line the user could have typed. Whichever method is armed, the canvas walks the user through
/// the points (or the angle) it needs and the finished arc leaves as one `section arc …` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ArcMethod {
    /// Three points the arc runs through: its start, a point on the arc, its end.
    #[default]
    ThreePoints,
    /// The start point, the centre of the circle, and a point on the end's ray from the centre
    /// (the arc sweeps counter-clockwise from the start to the end's ray).
    StartCenterEnd,
    /// The start point, the centre of the circle, and the included angle - degrees, positive
    /// counter-clockwise and negative clockwise.
    StartCenterAngle,
}

impl ArcMethod {
    /// Every method, in the order the `Arc` icon's menu lists them.
    pub(crate) const ALL: [Self; 3] = [
        Self::ThreePoints,
        Self::StartCenterEnd,
        Self::StartCenterAngle,
    ];

    /// The `section tool arc` argument that names this method.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::ThreePoints => "3points",
            Self::StartCenterEnd => "start-center-end",
            Self::StartCenterAngle => "start-center-angle",
        }
    }

    /// The method `text` names, or `None` when it names no method.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.name() == text)
    }

    /// The line that arms the arc tool with this method - the `Arc` icon's menu items.
    pub(crate) fn command(self) -> String {
        format!("section tool arc {}", self.name())
    }
}

/// The line that arms the arc tool with `method`, or puts it down when `armed` is false.
pub(crate) fn section_arc_tool_command(method: ArcMethod, armed: bool) -> String {
    if armed {
        format!("section tool arc {}", method.name())
    } else {
        "section tool arc off".to_owned()
    }
}

/// The two corners the fillet tool rounds off - the menu the `Fillet` icon opens.
///
/// Every corner is a command line (`section tool fillet fillet`, `section tool fillet chamfer`),
/// so the menu and the console mean the same thing: a click queues the line the user could have
/// typed. Whichever corner is armed, the canvas walks the user through the two lines and the size,
/// and the finished corner leaves as one `section fillet …` or `section chamfer …` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FilletMethod {
    /// An arc tangent to both lines (`section fillet <l1> <l2> <radius>`).
    #[default]
    Fillet,
    /// A straight cut between two points the same distance from the corner
    /// (`section chamfer <l1> <l2> <distance>`).
    Chamfer,
}

impl FilletMethod {
    /// Every corner, in the order the `Fillet` icon's menu lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Fillet, Self::Chamfer];

    /// The `section tool fillet` argument that names this corner - and the verb of the corner's
    /// own command line (`section fillet …`, `section chamfer …`).
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fillet => "fillet",
            Self::Chamfer => "chamfer",
        }
    }

    /// The corner `text` names, or `None` when it names no corner.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.name() == text)
    }

    /// The line that arms the fillet tool with this corner - the `Fillet` icon's menu items.
    pub(crate) fn command(self) -> String {
        format!("section tool fillet {}", self.name())
    }
}

/// The line that arms the fillet tool with `method`, or puts it down when `armed` is false.
pub(crate) fn section_fillet_tool_command(method: FilletMethod, armed: bool) -> String {
    if armed {
        format!("section tool fillet {}", method.name())
    } else {
        "section tool fillet off".to_owned()
    }
}

/// The two things the mesh tool does on the section canvas: refine the density at a node of the
/// tessellation, or add a node (a forced vertex with its own density site) inside the material.
///
/// Every method is a command line (`section tool mesh refine`, `section tool mesh node`), armed
/// from the console: the mesh tool is no button of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum MeshMethod {
    /// Increase the density at a mesh node (`section mesh refine node <y> <z>`).
    #[default]
    Refine,
    /// Add a mesh node at a point of the material (`section mesh add node <y> <z>`).
    Node,
}

impl MeshMethod {
    /// Every method, in the order `section tool mesh` lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Refine, Self::Node];

    /// The `section tool mesh` argument that names this method.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Refine => "refine",
            Self::Node => "node",
        }
    }

    /// The method `text` names, or `None` when it names no method.
    pub(crate) fn from_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|method| method.name() == text)
    }
}

/// The line that arms the mesh tool with `method`, or puts it down when `armed` is false.
pub(crate) fn section_mesh_tool_command(method: MeshMethod, armed: bool) -> String {
    if armed {
        format!("section tool mesh {}", method.name())
    } else {
        "section tool mesh off".to_owned()
    }
}

/// The line that shows or hides the tessellation on the canvas; `shown` is the state it prints.
pub(crate) fn section_mesh_show_command(shown: bool) -> String {
    let state = if shown { "on" } else { "off" };
    format!("section mesh show {state}")
}

/// The command that refines the mesh node nearest `at`, in the millimetres the canvas works in.
pub(crate) fn section_mesh_refine_command(at: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section mesh refine node {} {}", mm(at.x), mm(at.y))
}

/// The command that adds a mesh node at `at`, in the millimetres the canvas works in.
pub(crate) fn section_mesh_add_command(at: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!("section mesh add node {} {}", mm(at.x), mm(at.y))
}

/// The command that sets the global target edge length of the tessellation, in millimetres.
pub(crate) fn section_mesh_size_command(size: f32) -> String {
    format!(
        "section mesh size {}",
        format_number((f64::from(size) * 1e3).round() / 1e3)
    )
}

/// The `section mesh density <factor> <distance>` line that densifies the mesh at the picked
/// objects by `factor`, reaching `distance` global target edge lengths away: numbers with a
/// thousandth at most and no trailing zeros. A distance that is the default
/// ([`crate::model::DEFAULT_DENSITY_DISTANCE`], six) is left out, so the line reads
/// `section mesh density <factor>` when the zone is the default one.
pub(crate) fn section_mesh_density_command(factor: f64, distance: f64) -> String {
    /// `value` with a thousandth at most and no trailing zeros.
    fn trimmed(value: f64) -> f64 {
        (value * 1e3).round() / 1e3
    }
    let factor = format_number(trimmed(factor));
    let distance = trimmed(distance);
    if (distance - crate::model::DEFAULT_DENSITY_DISTANCE).abs() < 1e-9 {
        format!("section mesh density {factor}")
    } else {
        format!("section mesh density {factor} {}", format_number(distance))
    }
}

/// The `section fillet <line1> <line2> <radius>` or `section chamfer <line1> <line2> <distance>`
/// line of one corner, in the millimetres the section view works in.
///
/// The line ids are **1-based**, like every id of a `section` line (`section select line 1`), and
/// the size is the radius (fillet) or the distance (chamfer) from the corner.
pub(crate) fn section_fillet_command(
    method: FilletMethod,
    first: usize,
    second: usize,
    size: f64,
) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section {} {} {} {}",
        method.name(),
        first + 1,
        second + 1,
        mm(size)
    )
}

/// The `section circle center <y> <z> <radius>` line of one circle, in the millimetres the
/// section view works in.
pub(crate) fn section_circle_center_command(center: DVec2, radius: f64) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section circle center {} {} {}",
        mm(center.x),
        mm(center.y),
        mm(radius)
    )
}

/// The `section radius off` line: what `Esc` queues to put down the radius edit in hand.
pub(crate) const SECTION_RADIUS_OFF: &str = "section radius off";

/// The `section construction cancel` line: what `Esc` queues to put down the construction
/// toggle's *select items* step (`section construction on|off|toggle` armed with nothing picked).
pub(crate) const SECTION_CONSTRUCTION_CANCEL: &str = "section construction cancel";

/// The line that arms the radius edit of one curve of the draft - `section radius circle <id>` or
/// `section radius line <id>`, the id 1-based - which the `Radius` item of the canvas' right-click
/// menu queues.
pub(crate) fn section_radius_edit_command(target: RadiusTarget) -> String {
    let (kind, id) = radius_target_parts(target);
    format!("section radius {kind} {id}")
}

/// The line that sets the radius of one curve of the draft - `section radius circle <id>
/// <radius>` or `section radius line <id> <radius>`, in the millimetres the section view works in.
pub(crate) fn section_radius_command(target: RadiusTarget, radius: f64) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    let (kind, id) = radius_target_parts(target);
    format!("section radius {kind} {id} {}", mm(radius))
}

/// The sub-verb name and 1-based id a radius edit is spelled with.
fn radius_target_parts(target: RadiusTarget) -> (&'static str, usize) {
    match target {
        RadiusTarget::Circle(id) => ("circle", id + 1),
        RadiusTarget::Line(id) => ("line", id + 1),
    }
}

/// The `section circle diameter <y1> <z1> <y2> <z2>` line of one circle, in millimetres.
pub(crate) fn section_circle_diameter_command(first: DVec2, second: DVec2) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section circle diameter {} {} {} {}",
        mm(first.x),
        mm(first.y),
        mm(second.x),
        mm(second.y)
    )
}

/// The `section circle 3points <y1> <z1> <y2> <z2> <y3> <z3>` line of one circle, in millimetres.
pub(crate) fn section_circle_points_command(points: [DVec2; 3]) -> String {
    /// `value` millimetres, with a thousandth at most and no trailing zeros.
    fn mm(value: f64) -> String {
        format_number((value * 1e3).round() / 1e3)
    }
    format!(
        "section circle 3points {} {} {} {} {} {}",
        mm(points[0].x),
        mm(points[0].y),
        mm(points[1].x),
        mm(points[1].y),
        mm(points[2].x),
        mm(points[2].y)
    )
}

/// The command that puts beam `id` in group `group`.
pub(crate) fn beam_group_command(id: BeamId, group: GroupId) -> String {
    format!("model beam group {} {}", id, group)
}

/// The word a part of a beam's drawing is named by on the command line.
pub(crate) fn beam_part_token(part: BeamPart) -> &'static str {
    match part {
        BeamPart::Line => "line",
        BeamPart::Profile => "profile",
    }
}

/// The command that shows or hides one drawing of beam `id`, or flips it when `shown` is `None`.
///
/// The two eyes of the `Beams` sheet queue this very line: `… toggle` for the row they sit in,
/// and `… on` / `… off` per beam when the click fills a multiple selection.
pub(crate) fn beam_shown_command(beam: BeamId, part: BeamPart, shown: Option<bool>) -> String {
    let state = match shown {
        Some(true) => "on",
        Some(false) => "off",
        None => "toggle",
    };
    format!("model beam {} {beam} {state}", beam_part_token(part))
}

/// Which of the two highlight lines a `beams` command is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BeamHighlight {
    /// The line drawn over the beam under the pointer.
    Hover,
    /// The line drawn over a selected beam.
    Selection,
}

impl BeamHighlight {
    /// The word the command line uses.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hover => "hover",
            Self::Selection => "selection",
        }
    }

    /// The extra width this line is drawn with, from `display`.
    pub(crate) fn width(self, display: BeamDisplay) -> f32 {
        match self {
            Self::Hover => display.hover_width(),
            Self::Selection => display.selection_width(),
        }
    }

    /// The colour of this line, from `display`.
    pub(crate) fn color(self, display: BeamDisplay) -> bevy_egui::egui::Color32 {
        match self {
            Self::Hover => display.hover_color(),
            Self::Selection => display.selection_color(),
        }
    }
}

/// The command that sets how much wider than the beam the `highlight` line is drawn.
pub(crate) fn beam_width_command(highlight: BeamHighlight, width: f32) -> String {
    format!("beams {} width {}", highlight.name(), tenths(width))
}

/// The command that colours the `highlight` line.
pub(crate) fn beam_highlight_color_command(
    highlight: BeamHighlight,
    color: bevy_egui::egui::Color32,
) -> String {
    format!("beams {} color {}", highlight.name(), format_color(color))
}

/// The command that colours the ghost member the creation crosshair previews.
pub(crate) fn beam_ghost_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("beams ghost color {}", format_color(color))
}

/// The commands that would restore how the beams are drawn, size first.
///
/// Like [`nodes_commands`], these are the lines the console prints and the lines the
/// fields of the `Beams` frame stand for, so the log always contains the exact commands
/// that reproduce the display.
pub(crate) fn beams_commands(display: BeamDisplay) -> [String; 9] {
    let display = display.clamped();
    [
        beam_size_command(display.size()),
        beam_gizmo_size_command(display.gizmo_size()),
        beam_middle_size_command(display.middle_size()),
        beam_snap_size_command(display.snap_size()),
        beam_width_command(BeamHighlight::Hover, display.hover_width()),
        beam_highlight_color_command(BeamHighlight::Hover, display.hover_color()),
        beam_width_command(BeamHighlight::Selection, display.selection_width()),
        beam_highlight_color_command(BeamHighlight::Selection, display.selection_color()),
        beam_ghost_color_command(display.ghost_color()),
    ]
}

/// The commands that would restore `display`, crosshair first, then its text and its plates.
///
/// Like [`beams_commands`], these are the lines the console prints and the lines the fields of the
/// `Crosshair` tab of the UI Settings dialog stand for, so the log always contains the exact
/// commands that reproduce what the creation tools draw.
pub(crate) fn cursor_commands(display: CursorDisplay) -> [String; 6] {
    let display = display.clamped();
    [
        cursor_size_command(display.size()),
        cursor_color_command(display.color()),
        cursor_text_size_command(display.text_size()),
        cursor_text_color_command(display.text_color()),
        cursor_field_color_command(display.field_color()),
        cursor_locked_color_command(display.locked_color()),
    ]
}

/// The command that sets the span of the creation crosshair, in points.
pub(crate) fn cursor_size_command(size: f32) -> String {
    format!("cursor size {}", tenths(size))
}

/// The command that paints the creation crosshair with `color`.
pub(crate) fn cursor_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("cursor color {}", format_color(color))
}

/// The command that sets the size of the tool name and of its coordinate fields, in
/// points.
pub(crate) fn cursor_text_size_command(size: f32) -> String {
    format!("cursor text size {}", tenths(size))
}

/// The command that colours the tool name and its coordinate fields.
pub(crate) fn cursor_text_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("cursor text color {}", format_color(color))
}

/// The command that plates the field the user is entering with `color`.
pub(crate) fn cursor_field_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("cursor field color {}", format_color(color))
}

/// The command that plates a locked field with `color`.
pub(crate) fn cursor_locked_color_command(color: bevy_egui::egui::Color32) -> String {
    format!("cursor locked color {}", format_color(color))
}

/// The commands that would restore the properties panel, visibility first.
///
/// Like [`sidebar_commands`], these are the lines the console prints, so the log
/// always contains the exact commands that reproduce the panel - including which of its
/// two sheets (the node table, the beam table) is the open tab.
pub(crate) fn properties_commands(layout: PropertiesLayout) -> [String; 3] {
    let layout = layout.clamped();
    [
        format!(
            "properties {}",
            if layout.visible { "show" } else { "hide" }
        ),
        format!("properties tab {}", layout.tab.name()),
        format!("properties width {}", layout.width()),
    ]
}

/// The command that creates a beam between `from` and `to`, in the project unit.
///
/// Like [`node_add_command`], this is the line two clicks and two typed ends both
/// produce, so a click pair and a typed pair are one action and one history entry - and
/// an end that lands on a node is resolved to it by the command itself.
pub(crate) fn beam_add_command(from: DVec3, to: DVec3, unit: LengthUnit) -> String {
    format!(
        "model beam add {} {} {} {} {} {}",
        format_length(unit, from.x),
        format_length(unit, from.y),
        format_length(unit, from.z),
        format_length(unit, to.x),
        format_length(unit, to.y),
        format_length(unit, to.z)
    )
}

/// The command that sets the orientation of beam `id`, in the project angle unit.
pub(crate) fn beam_orientation_command(id: BeamId, radians: f64, unit: AngleUnit) -> String {
    format!(
        "model beam orientation {} {}",
        id,
        crate::model::units::format_angle(unit, radians)
    )
}

/// The command that selects `mode`, the projection of the 3D view.
pub(crate) fn projection_command(mode: ViewProjection) -> String {
    format!("view projection {}", mode.name())
}

/// The commands that would restore `layout`, visibility first.
///
/// Like [`grid_commands`], these are the lines the console prints and the lines
/// the tool bar's icons stand for, so the log always contains the exact commands
/// that reproduce the bar: whether it is shown, the edge it is docked to, the tab
/// it shows and how wide it is.
pub(crate) fn sidebar_commands(layout: SidebarLayout) -> [String; 4] {
    let layout = layout.clamped();
    [
        format!("sidebar {}", if layout.visible { "show" } else { "hide" }),
        format!("sidebar dock {}", layout.side.name()),
        sidebar_tab_command(layout.tab),
        format!("sidebar width {}", layout.width),
    ]
}

/// The command that selects `tab` in the tool bar.
///
/// Also what an icon of the strip queues, so clicking a tab and typing the line
/// are the same action and the log records both the same way.
pub(crate) fn sidebar_tab_command(tab: SidebarTab) -> String {
    format!("sidebar tab {}", tab.name())
}

/// The commands that would restore the ground grid, visibility first.
///
/// Like [`gizmo_commands`], these are the lines the console prints and the lines
/// the `Grid` tab sends on `OK`, so the log always contains the exact commands
/// that reproduce the grid: whether it is drawn, the size of one cell, how many
/// cells a major line spans, how far it reaches and the two greys it is painted
/// with. The axis lines are not configurable, so they have no line.
pub(crate) fn grid_commands(grid: GridSettings) -> [String; 6] {
    let grid = grid.clamped();
    let colors = grid.colors;
    [
        format!("grid {}", if grid.visible { "show" } else { "hide" }),
        format!("grid scale {}", grid.scale),
        format!("grid subdivision {}", grid.subdivision),
        format!("grid fade {}", grid.fade),
        format!(
            "grid color {} {}",
            GridColorTarget::Minor.name(),
            format_color(colors.minor)
        ),
        format!(
            "grid color {} {}",
            GridColorTarget::Major.name(),
            format_color(colors.major)
        ),
    ]
}

/// The command that sets the node-snap radius, in points.
///
/// The radius field of the status bar and the `snap` command build the same line, so a
/// gesture and a typed value are one action.
pub(crate) fn snap_node_radius_command(radius: f32) -> String {
    format!("snap node radius {}", tenths(radius))
}

/// The commands that would restore the snapping modes and the ortho lock, grid first.
///
/// Like [`grid_commands`], these are the lines the console prints and the commands the
/// status bar's icons and the radius popup queue, so the log always contains the exact
/// lines that reproduce the modes.
pub(crate) fn snap_commands(snap: SnapSettings) -> [String; 7] {
    let snap = snap.clamped();
    [
        format!("snap grid {}", if snap.grid { "on" } else { "off" }),
        format!("snap node {}", if snap.node { "on" } else { "off" }),
        snap_node_radius_command(snap.node_radius()),
        format!("snap middle {}", if snap.middle { "on" } else { "off" }),
        format!("snap beam {}", if snap.beam { "on" } else { "off" }),
        format!("snap tangent {}", if snap.tangent { "on" } else { "off" }),
        format!("snap ortho {}", if snap.ortho { "on" } else { "off" }),
    ]
}

/// The line that puts the input mode of the move's vector fields back to `mode`.
///
/// The status bar's input-mode group, the `!`/`@`/`#` keys of a move and the `input` command
/// all speak this one line, so a click, a key and a typed command are the same action.
pub(crate) fn input_command(mode: InputMode) -> String {
    format!("input {}", mode.token())
}

/// The commands that would restore the project's display `units`, length first.
///
/// Like [`grid_commands`], these are the lines the console prints and the lines
/// the `Units` dialog sends on `OK`, so the log always contains the exact commands
/// that reproduce the units. Units are project state, so these lines change the
/// session only - nothing is written to the user settings file.
pub(crate) fn unit_commands(units: UnitSettings) -> [String; 3] {
    [
        format!("units length {}", units.length.name()),
        format!("units angle {}", units.angle.name()),
        format!("units force {}", units.force.name()),
    ]
}

/// The commands that would restore the keyboard shortcuts, one line per action.
///
/// Like [`snap_commands`], these are the lines the console prints and the lines the
/// `Keyboard Shortcuts` dialog queues on `OK`, so the log always contains the exact
/// commands that reproduce the mapping.
pub(crate) fn shortcut_commands(bindings: ShortcutBindings) -> Vec<String> {
    bindings
        .entries()
        .map(|(action, chord)| format!("shortcut set {} {}", action.id(), chord.to_text()))
        .collect()
}

/// Every resource a command effect can replace.
///
/// Bundled into one [`SystemParam`] because a system only has so many parameters
/// and this dispatcher already takes the log, the widgets and the effect queues;
/// it also keeps the list of written resources in one auditable place.
#[derive(SystemParam)]
pub(crate) struct CommandTargets<'w> {
    /// GUI and console colors.
    colors: ResMut<'w, GuiColors>,
    /// Menu and command-line font sizes.
    fonts: ResMut<'w, FontSettings>,
    /// Interface language.
    language: ResMut<'w, Language>,
    /// Mouse bindings of the 3D view.
    navigation: ResMut<'w, NavigationStyle>,
    /// Corner and size of the orientation gizmo.
    gizmo: ResMut<'w, GizmoSettings>,
    /// Background colour and opacity of the contextual menus.
    menu: ResMut<'w, MenuSettings>,
    /// Ground grid: visibility, cell size, subdivisions and colours.
    grid: ResMut<'w, GridSettings>,
    /// Snapping modes of the editing tools.
    snap: ResMut<'w, SnapSettings>,
    /// The input mode of the move's vector fields (`auto`, `polar`, `relative`, `absolute`).
    input: ResMut<'w, InputMode>,
    /// Which modelling tool is armed in the 3D view.
    tool: ResMut<'w, NodeTool>,
    /// The beam tool: armed flag and the point a beam is being drawn from.
    beam_tool: ResMut<'w, BeamTool>,
    /// How the beams are drawn and highlighted.
    beams: ResMut<'w, BeamDisplay>,
    /// How the crosshair of an armed creation tool is drawn.
    cursor: ResMut<'w, CursorDisplay>,
    /// How the selection window is drawn: both mode colours and the fill transparency.
    selection_window: ResMut<'w, SelectionWindowDisplay>,
    /// Which key runs which action.
    shortcuts: ResMut<'w, ShortcutBindings>,
    /// The file that records the shortcuts, written with the change.
    shortcut_store: ResMut<'w, ShortcutStore>,
    /// Whether the properties panel is shown, which sheet it lists and how wide it is.
    properties: ResMut<'w, PropertiesLayout>,
    /// Display units of the project (length, angle, force).
    units: ResMut<'w, UnitSettings>,
    /// The structure being edited; every change to it is recorded on the history.
    model: ResMut<'w, Model>,
    /// The nodes selected in the 3D view.
    selection: ResMut<'w, Selection>,
    /// The beams whose line or profile the user hid (`model beam line|profile`).
    beam_visibility: ResMut<'w, BeamVisibility>,
    /// The graphical move of the 3D selection: what `model node move` arms and the block ends.
    move_tool: ResMut<'w, MoveTool>,
    /// The custom-section draft the editor draws into.
    section_view: ResMut<'w, SectionView>,
    /// The material the `Materials` tab is editing, and the action a dirty draft holds back.
    material_view: ResMut<'w, MaterialView>,
    /// The default material library shipped with the software (read-only).
    default_materials: ResMut<'w, DefaultMaterials>,
    /// The user material library beside the settings, re-read after every write.
    user_materials: ResMut<'w, UserMaterials>,
    /// The undo and redo stacks of the model.
    history: ResMut<'w, History>,
    /// Projection of the 3D view.
    projection: ResMut<'w, ViewProjection>,
    /// Where the console sits and how thick it is.
    layout: ResMut<'w, ConsoleLayout>,
    /// Where the tool bar sits, which tab it shows and how wide it is.
    sidebar: ResMut<'w, SidebarLayout>,
    /// How large the node markers are drawn, in centimetres.
    nodes: ResMut<'w, NodeDisplay>,
    /// How the custom-section editor draws its points, its lines and the ring of an open point.
    section_display: ResMut<'w, SectionDisplay>,
    /// The per-user settings file.
    store: ResMut<'w, ConfigStore>,
    /// The sections the user saved in the library (`section user`), re-read after every write.
    user_sections: ResMut<'w, UserSections>,
    /// The project document the session is editing: where `file save` writes and the
    /// reserved sections an open carried.
    project: ResMut<'w, ProjectState>,
    /// The tiled workspace: where every pane sits and how large it is.
    tiles: ResMut<'w, TilesState>,
    /// The console log.
    log: ResMut<'w, CommandLog>,
}

/// The widgets a command effect can open, resize, focus or fill.
///
/// Grouped into one [`SystemParam`] for the same reason [`CommandTargets`] is: the
/// dispatcher already takes the log, the snapshot, the targets and five message
/// writers, and a system holds only so many parameters.
#[derive(SystemParam)]
pub(crate) struct CommandPanels<'w> {
    /// The docked console.
    console: ResMut<'w, ConsolePanel>,
    /// The docked tool bar.
    tool_bar: ResMut<'w, SidebarPanel>,
    /// The properties panel.
    properties: ResMut<'w, PropertiesPanel>,
    /// The `UI Settings…` dialog.
    ui_settings: ResMut<'w, UiSettingsDialog>,
    /// The command reference dialog.
    help: ResMut<'w, HelpDialog>,
    /// The `Units` dialog.
    units: ResMut<'w, UnitsDialog>,
    /// The `Keyboard Shortcuts` dialog.
    shortcuts: ResMut<'w, ShortcutsDialog>,
    /// The `Beam orientation` dialog.
    orientation: ResMut<'w, BeamOrientationDialog>,
    /// The dialog that builds a parametric section.
    section_dialog: ResMut<'w, crate::ui::section_dialog::SectionDialog>,
    /// The dialog that asks for a custom section's name.
    section_name: ResMut<'w, SectionNameDialog>,
    /// The user section library dialog (`section user`).
    section_user: ResMut<'w, SectionUserDialog>,
    /// The "Unsaved section" prompt (`section discard` with an unsaved draft).
    section_unsaved: ResMut<'w, SectionUnsavedDialog>,
    /// The material library dialog (`material library`).
    material_library: ResMut<'w, MaterialLibraryDialog>,
    /// The "Unsaved material" prompt (leaving an edited material).
    material_unsaved: ResMut<'w, MaterialUnsavedDialog>,
    /// The "Unsaved changes" dialog.
    unsaved: ResMut<'w, UnsavedDialog>,
}

/// Runs every queued line and applies the effects it produced.
///
/// The parameter list is the system's data flow, and this is deliberately the one
/// place that writes command-owned resources; grouping the queues further would
/// only hide that.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_commands(
    mut requests: MessageReader<CommandRequest>,
    registry: Res<CommandRegistry>,
    mut targets: CommandTargets,
    mut panels: CommandPanels,
    mut redraw: MessageWriter<RequestRedraw>,
    mut resets: MessageWriter<ResetCamera>,
    mut aligns: MessageWriter<AlignCamera>,
    mut openers: MessageWriter<OpenDrawingDialog>,
    mut settings_openers: MessageWriter<OpenSettingsDialog>,
    mut project_openers: MessageWriter<OpenProjectDialog>,
    mut windows: MessageWriter<ApplyWindow>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut busy = false;

    for request in requests.read() {
        busy = true;
        // The paths are copied out of the store before the snapshot is built: the
        // context borrows them while the effects below write the store itself.
        let folder = targets.store.folder().map(Path::to_path_buf);
        let current = targets.store.current_path().map(Path::to_path_buf);
        let defaults = targets.store.defaults_path();
        // The snapshot is rebuilt per line, so `console dock left` followed by
        // `console size 400` sees the layout the first line produced.
        let context = CommandContext {
            colors: *targets.colors,
            console: *targets.layout,
            sidebar: *targets.sidebar,
            properties: *targets.properties,
            nodes: *targets.nodes,
            section_display: *targets.section_display,
            fonts: *targets.fonts,
            language: *targets.language,
            navigation: *targets.navigation,
            gizmo: *targets.gizmo,
            menu: *targets.menu,
            grid: *targets.grid,
            snap: *targets.snap,
            input: *targets.input,
            tool: *targets.tool,
            beam_tool: *targets.beam_tool,
            beams: *targets.beams,
            cursor: *targets.cursor,
            selection_window: *targets.selection_window,
            shortcuts: *targets.shortcuts,
            units: *targets.units,
            projection: *targets.projection,
            model: &targets.model,
            selection: targets.selection.clone(),
            beam_visibility: targets.beam_visibility.clone(),
            section: SectionSnapshot {
                open: targets.section_view.has_draft(),
                name: targets.section_view.title().map(str::to_owned),
                source: targets.section_view.source(),
                unsaved: targets.section_view.unsaved(),
                points: targets.section_view.point_count(),
                lines: targets.section_view.line_count(),
                circles: targets.section_view.circle_count(),
                arcs: targets.section_view.arc_lines(),
                selection: targets.section_view.selection().clone(),
                moved: targets.section_view.moved_points(),
                front: targets.section_view.is_front(),
                tool: targets.section_view.armed(),
                circle_method: targets.section_view.circle_method(),
                arc_method: targets.section_view.arc_method(),
                fillet_method: targets.section_view.fillet_method(),
                axes: targets.section_view.axes_shown(),
                construction_lines: targets.section_view.construction_lines(),
                construction_circles: targets.section_view.construction_circles(),
                mesh: targets.section_view.tessellation().is_some(),
                mesh_shown: targets.section_view.mesh_shown(),
                mesh_method: targets.section_view.mesh_method(),
                mesh_size: targets.section_view.mesh_size(),
                density_armed: targets.section_view.densifying(),
                centroid: targets
                    .section_view
                    .report()
                    .and_then(|report| report.measurements)
                    .map(|measurements| measurements.centroid()),
            },
            section_close: targets.section_view.closing_line(),
            settings: SettingsPaths {
                folder: folder.as_deref(),
                current: current.as_deref(),
                defaults: defaults.as_deref(),
            },
            recent: targets.store.recent().paths().to_vec(),
            user_sections: targets.user_sections.entries(),
            material: MaterialSnapshot {
                open: targets.material_view.has_draft(),
                name: targets
                    .material_view
                    .draft()
                    .map(|material| material.name.clone()),
                source: targets.material_view.source(),
                unsaved: targets.material_view.unsaved(),
            },
            default_materials: targets.default_materials.entries(),
            user_materials: targets.user_materials.entries(),
            registry: &registry,
        };
        let (mut lines, effects) = run_line(&registry, &request.line, &context);
        // The line the command printed, which an undo or redo of a draft edit echoes as its
        // label. Read before the effects below add their own read-outs to the log.
        let label = printed_label(&lines, &request.line);

        // A queue rather than a list: an answer to a prompt (`material unsaved save|discard`)
        // puts the action it held back back into the effects, so the answer and the action it
        // releases are applied in one pass.
        let mut effects: VecDeque<Effect> = effects.into();
        while let Some(effect) = effects.pop_front() {
            match effect {
                Effect::Colors(next) => *targets.colors = next,
                Effect::Fonts(next) => *targets.fonts = next,
                Effect::Language(next) => *targets.language = next,
                Effect::Navigation(next) => *targets.navigation = next,
                Effect::Gizmo(next) => *targets.gizmo = next.clamped(),
                Effect::Nodes(next) => *targets.nodes = next.clamped(),
                Effect::SectionDisplay(next) => *targets.section_display = next.clamped(),
                Effect::Menu(next) => *targets.menu = next.clamped(),
                Effect::Grid(next) => {
                    let next = next.clamped();
                    let before = *targets.grid;
                    // Only the grid's project-level fields live in the document: fading the
                    // grid or recolouring it is a user setting, not unsaved work.
                    if (before.visible, before.scale(), before.subdivision())
                        != (next.visible, next.scale(), next.subdivision())
                    {
                        targets.project.mark_dirty();
                    }
                    *targets.grid = next;
                }
                Effect::Snap(next) => *targets.snap = next.clamped(),
                Effect::InputMode(next) => *targets.input = next,
                Effect::Tool(next) => {
                    // One tool is ever in the user's hand.
                    if next.armed {
                        targets.beam_tool.armed = false;
                        targets.beam_tool.cursor = None;
                        targets.beam_tool.snap = None;
                        targets.beam_tool.middle = None;
                        targets.beam_tool.beam_snap = None;
                    }
                    *targets.tool = next;
                }
                Effect::BeamTool(next) => {
                    if next.armed {
                        targets.tool.armed = false;
                        targets.tool.middle = None;
                        targets.tool.beam_snap = None;
                    }
                    *targets.beam_tool = next;
                }
                Effect::Beams(next) => *targets.beams = next.clamped(),
                Effect::BeamShown { beam, part, shown } => {
                    // Only a real change takes a new value: a redundant write would mark the
                    // visibility changed and rebuild the beam scene for nothing.
                    if targets.beam_visibility.shown(part, beam) != shown {
                        targets.beam_visibility.set(part, beam, shown);
                    }
                }
                Effect::Cursor(next) => *targets.cursor = next.clamped(),
                Effect::SelectionWindow(next) => *targets.selection_window = next.clamped(),
                Effect::Shortcuts(next) => {
                    *targets.shortcuts = next;
                    // The user file is the record of the mapping, so it is written with
                    // the change - and a failure to write it is the one line this says.
                    if let Err(error) = targets.shortcut_store.save(next) {
                        lines.push(LogLine::new(
                            LogKind::Error,
                            format!("keyboard shortcuts not saved: {error:#}"),
                        ));
                    }
                }
                Effect::Units(next) => {
                    // The display units are saved with the project document.
                    if next != *targets.units {
                        *targets.units = next;
                        targets.project.mark_dirty();
                    }
                }
                Effect::Selection(next) => {
                    // The open tab follows the last thing picked - a beam brings the beam
                    // table's tab to the front, a node the node table's - and only while
                    // that sheet is shown: a click never pops a panel the user closed.
                    let tab =
                        sheet_for(targets.selection.focus(), &next, targets.properties.visible);
                    *targets.selection = next;
                    if let Some(tab) = tab {
                        // The panel is up, so the pick only brings its tab to the front -
                        // it never shows a panel the user put down.
                        targets.properties.tab = tab;
                        targets.tiles.request(LayoutRequest::Focus {
                            pane: Pane::Properties,
                        });
                    }
                }
                Effect::CurrentGroup(group) => {
                    // Project state the history does not record: picking the group a new member
                    // joins is not a change to the model. The model refuses an id it does not
                    // hold, which the command has already validated.
                    let changed = targets.model.current_group() != group;
                    if targets.model.set_current_group(group) {
                        if changed {
                            // The pick is saved with the project document.
                            targets.project.mark_dirty();
                        }
                    } else {
                        lines.push(LogLine::new(
                            LogKind::Error,
                            format!("group {group} is not in the model"),
                        ));
                    }
                }
                Effect::Model { edit, label } => {
                    let unit = targets.units.length;
                    if apply_model_edit(
                        &mut targets.model,
                        &mut targets.history,
                        edit,
                        label,
                        &mut lines,
                        unit,
                    ) {
                        // The geometry is now ahead of the file: an open or a new project
                        // must ask before throwing it away.
                        targets.project.mark_dirty();
                    }
                    prune_view_state(
                        &targets.model,
                        &mut targets.selection,
                        &mut targets.beam_visibility,
                    );
                }
                Effect::Undo => {
                    match apply_undo(
                        &mut targets.model,
                        &mut targets.section_view,
                        &mut targets.history,
                        &mut lines,
                    ) {
                        Undone::Model => {
                            targets.project.mark_dirty();
                            prune_view_state(
                                &targets.model,
                                &mut targets.selection,
                                &mut targets.beam_visibility,
                            );
                        }
                        // A draft edit is not part of the project document: nothing to mark
                        // dirty, only the canvas to repaint.
                        Undone::Draft => {
                            redraw.write(RequestRedraw);
                        }
                        Undone::Nothing => {}
                    }
                }
                Effect::Redo => {
                    match apply_redo(
                        &mut targets.model,
                        &mut targets.section_view,
                        &mut targets.history,
                        &mut lines,
                    ) {
                        Undone::Model => {
                            targets.project.mark_dirty();
                            prune_view_state(
                                &targets.model,
                                &mut targets.selection,
                                &mut targets.beam_visibility,
                            );
                        }
                        Undone::Draft => {
                            redraw.write(RequestRedraw);
                        }
                        Undone::Nothing => {}
                    }
                }
                Effect::Projection(next) => *targets.projection = next,
                Effect::ViewAxis(axis) => {
                    aligns.write(AlignCamera(axis));
                }
                Effect::Console(next) => {
                    if (next.size - targets.layout.size).abs() > f32::EPSILON {
                        // The panel is the only place that knows how thick it
                        // really is, so a size change travels through it.
                        panels.console.request_size(next.size);
                        targets.tiles.request(LayoutRequest::Extent {
                            pane: Pane::Console,
                            points: next.size,
                        });
                    }
                    if next.dock != targets.layout.dock && next.visible {
                        // `console dock` moves the pane to that edge of the workspace;
                        // the tree keeps the arrangement from then on.
                        targets.tiles.request(LayoutRequest::Dock {
                            pane: Pane::Console,
                            side: TileSide::of_console(next.dock),
                            points: next.size,
                        });
                    }
                    *targets.layout = next;
                }
                Effect::Sidebar(next) => {
                    // Leaving the `Materials` tab - another tab, or the bar hidden - waits for
                    // the unsaved-material prompt while the draft holds work nothing saved.
                    if leaves_material(next)
                        && targets.material_view.has_draft()
                        && targets.material_view.unsaved()
                    {
                        targets.material_view.hold(Effect::Sidebar(next));
                        panels.material_unsaved.open();
                        continue;
                    }
                    let next = next.clamped();
                    if (next.width - targets.sidebar.width()).abs() > f32::EPSILON {
                        // Like the console: only the panel knows how wide the bar
                        // really is, so a width change travels through it.
                        panels.tool_bar.request_width(next.width);
                        targets.tiles.request(LayoutRequest::Extent {
                            pane: Pane::ToolSidedock,
                            points: next.width,
                        });
                    }
                    if next.side != targets.sidebar.side && next.visible {
                        targets.tiles.request(LayoutRequest::Dock {
                            pane: Pane::ToolSidedock,
                            side: TileSide::of_sidebar(next.side),
                            points: next.width,
                        });
                    }
                    *targets.sidebar = next;
                }
                Effect::Properties(next) => {
                    let next = next.clamped();
                    if (next.width() - targets.properties.width()).abs() > f32::EPSILON {
                        // Same again: the panel owns the real width of its edge. A width
                        // acts **across** the workspace, because the panel is stacked in a
                        // column rather than split side by side.
                        panels.properties.request_width(next.width());
                        targets.tiles.request(LayoutRequest::Width {
                            pane: Pane::Properties,
                            points: next.width(),
                        });
                    }
                    // Showing the panel - or picking one of its tabs - opens it, and a
                    // panel that is already up comes back to the front.
                    if next.visible {
                        targets.tiles.request(LayoutRequest::Focus {
                            pane: Pane::Properties,
                        });
                    }
                    *targets.properties = next;
                }
                Effect::Tiles(next) => {
                    targets.tiles.rebuild_from(
                        &next,
                        *targets.layout,
                        *targets.sidebar,
                        *targets.properties,
                    );
                }
                Effect::OpenUiSettingsDialog => panels.ui_settings.open(
                    *targets.colors,
                    *targets.fonts,
                    *targets.language,
                    *targets.navigation,
                    *targets.gizmo,
                    *targets.menu,
                    *targets.grid,
                    *targets.cursor,
                    *targets.section_display,
                ),
                Effect::OpenHelpDialog => panels.help.open(),
                Effect::OpenUnitsDialog => panels.units.open(*targets.units),
                Effect::OpenShortcutsDialog => panels.shortcuts.open(*targets.shortcuts),
                Effect::ArmMoveOrigin => {
                    // The move reads the pointer, so a creation tool in hand goes down: one
                    // gesture owns the viewport.
                    if targets.tool.armed {
                        let mut tool = *targets.tool;
                        tool.armed = false;
                        tool.cursor = None;
                        tool.middle = None;
                        tool.beam_snap = None;
                        *targets.tool = tool;
                    }
                    if targets.beam_tool.armed {
                        let mut beam_tool = *targets.beam_tool;
                        beam_tool.armed = false;
                        beam_tool.cursor = None;
                        beam_tool.snap = None;
                        beam_tool.middle = None;
                        beam_tool.beam_snap = None;
                        beam_tool.ghost = None;
                        *targets.beam_tool = beam_tool;
                    }
                    targets.move_tool.arm_origin();
                    redraw.write(RequestRedraw);
                }
                Effect::OpenBeamOrientationDialog => {
                    panels
                        .orientation
                        .open(&targets.selection, &targets.model, *targets.units)
                }
                Effect::OpenSectionDialog => {
                    panels.section_dialog.open(targets.model.current_group())
                }
                Effect::OpenCustomSectionDialog => panels.section_name.open(),
                Effect::SectionEditor(open) => {
                    targets.section_view.visible = true;
                    if let Some(discarded) = targets.section_view.open(open.name) {
                        lines.push(LogLine::new(
                            LogKind::Output,
                            format!("the custom section \"{discarded}\" was discarded"),
                        ));
                    }
                    // The edits of the draft that went with it leave the history: they describe
                    // geometry the editor no longer holds.
                    targets.history.forget_draft();
                    // The editor is a tab of the 3D view's group: the command brings it to the
                    // front, so the name the dialog took is the tab the user sees.
                    targets.tiles.request(LayoutRequest::Focus {
                        pane: Pane::SectionEditor,
                    });
                }
                Effect::SectionLine { start, end } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.push_line(start, end),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionClose { start, end } => {
                    // The contour is closed: the chain the user was drawing ends here, so the
                    // next click starts a new one instead of chording the closed outline.
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.close_contour(start, end),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionPoint { at } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.push_point(at),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionSelect {
                    points,
                    lines,
                    circles,
                } => {
                    targets.section_view.set_selection(points, lines, circles);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionConstruction {
                    lines: picked_lines,
                    circles: picked_circles,
                    construction,
                } => {
                    record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.set_construction(&picked_lines, &picked_circles, construction),
                    );
                    redraw.write(RequestRedraw);
                }
                Effect::SectionConstructionSelect(action) => {
                    targets.section_view.arm_construction(action);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionConstructionCancel => {
                    targets.section_view.cancel_construction();
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMove { points, by } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.move_points(&points, by),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionArcHandle { line, handle, at } => {
                    match record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.set_arc_handle(line, handle, at),
                    ) {
                        Ok(splits) => lines.extend(split_lines(&splits)),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionArcAdd { start, end, arc } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.push_arc(start, end, arc),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRectangle { first, second } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.push_rectangle(first, second),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionArm(modifier) => {
                    targets.section_view.arm_modifier(modifier);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionModifierOff(modifier) => {
                    targets.section_view.cancel_modifier(modifier);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRotate {
                    points,
                    about,
                    angle,
                } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.rotate_points(&points, about, angle),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionScale {
                    points,
                    about,
                    factor,
                } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.scale_points(&points, about, factor),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionSymmetry {
                    points,
                    lines: picked,
                    axis,
                } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.mirror_points(&points, &picked, axis),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionCopy {
                    points,
                    lines: picked,
                    by,
                } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.copy_points(&points, &picked, by),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionOffset {
                    points,
                    lines: picked,
                    distance,
                } => {
                    match record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.offset_points(&points, &picked, distance),
                    ) {
                        Ok(splits) => lines.extend(split_lines(&splits)),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionCenter => {
                    // The draft's geometry is its own call: the view translates every point and
                    // answers the offset it applied, or `None` while the centroid is on the
                    // origin already - the console says which came of it.
                    let moved = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.center_on_centroid(),
                    );
                    match moved {
                        Some(by) => lines.push(LogLine::new(
                            LogKind::Output,
                            format!(
                                "centred on its centroid - moved by ({}, {})",
                                format_length(SECTION_UNIT, by.x),
                                format_length(SECTION_UNIT, by.y)
                            ),
                        )),
                        None => lines.push(LogLine::new(
                            LogKind::Output,
                            "the section is already centred on its centroid".to_owned(),
                        )),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRemove {
                    points,
                    lines,
                    circles,
                } => {
                    record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.remove(&points, &lines, &circles),
                    );
                    redraw.write(RequestRedraw);
                }
                Effect::SectionTool(tool) => {
                    targets.section_view.set_tool(tool);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionCircleMethod(method) => {
                    targets.section_view.set_circle_method(method);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionArcMethod(method) => {
                    targets.section_view.set_arc_method(method);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionFilletMethod(method) => {
                    targets.section_view.set_fillet_method(method);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionCircle { center, radius } => {
                    let splits = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.push_circle(center, radius),
                    );
                    lines.extend(split_lines(&splits));
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRadiusEdit(target) => {
                    // Only a circle or a fillet between two straight lines has a radius to edit;
                    // the console says so when the target has none.
                    if let Err(error) = targets.section_view.arm_radius(target) {
                        lines.push(LogLine::new(LogKind::Error, error.to_string()));
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRadiusOff => {
                    targets.section_view.clear_radius();
                    redraw.write(RequestRedraw);
                }
                Effect::SectionRadius { target, radius } => {
                    // The geometry is the draft's call, like a fillet corner: a radius a circle
                    // cannot take or one too large for the fillet's two lines is refused here,
                    // and the console says why.
                    let changed = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.set_radius(target, radius),
                    );
                    match changed {
                        Ok(splits) => lines.extend(split_lines(&splits)),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionFillet {
                    method,
                    first,
                    second,
                    size,
                } => {
                    // The geometry is the draft's call: a corner it cannot take (no common point,
                    // a radius too large, a collinear pair) is refused here, and the console says
                    // why - the same reason the canvas shows on the status bar.
                    let rounded = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.round_corner(first, second, size, method),
                    );
                    match rounded {
                        Ok(splits) => lines.extend(split_lines(&splits)),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionAxes(on) => {
                    targets.section_view.set_axes(on);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionZoomAll => {
                    // The camera is the section view's own: the dispatcher prints the zoom it was
                    // fitted to (or why there was nothing to fit), the view is not on the history.
                    report_zoom_all(targets.section_view.zoom_all(), &mut lines);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshSize(size) => {
                    // The density is the draft's: the tessellation is rebuilt with it, and the
                    // console prints what came of it.
                    let meshed = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.set_mesh_size(size),
                    );
                    match meshed {
                        Ok(Some(summary)) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Ok(None) => {}
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshGenerate => {
                    // The editor reads its draft and meshes its material; the console says how
                    // many nodes and triangles came out, or why the contour cannot be meshed.
                    // The mesh is derived from the draft, so the rebuild is no draft change: it
                    // only shows the mesh again.
                    match targets.section_view.generate_mesh() {
                        Ok(summary) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshShow(on) => {
                    targets.section_view.set_mesh_shown(on);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshRefineNode { at, size } => {
                    let refined = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.refine_mesh_node(at, size),
                    );
                    match refined {
                        Ok(summary) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshAddNode { at, size } => {
                    let added = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.add_mesh_node(at, size),
                    );
                    match added {
                        Ok(summary) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshRemoveNode { at } => {
                    let removed = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.remove_mesh_node(at),
                    );
                    match removed {
                        Ok(summary) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshMethod(method) => {
                    targets.section_view.set_mesh_method(method);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshDensitySelect => {
                    targets.section_view.arm_density_selection();
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshDensityFactor => {
                    targets.section_view.arm_density_factor();
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshDensityOff => {
                    targets.section_view.cancel_density();
                    redraw.write(RequestRedraw);
                }
                Effect::SectionMeshDensity { factor, distance } => {
                    // One draft change: the density curves and sites the gesture adds, and the
                    // mesh rebuilt around them. The console prints what came out of it.
                    let densified = record_draft_change(
                        &mut targets.section_view,
                        &mut targets.history,
                        &label,
                        |view| view.densify_selection(factor, distance),
                    );
                    match densified {
                        Ok(summary) => {
                            lines.push(LogLine::new(LogKind::Output, summary.text()));
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SaveSection { name, group, close } => {
                    // The record the draft describes - outline and tessellation together - is one
                    // model change: one undo entry, and the project is unsaved work from here. A
                    // draft opened from a section (`section edit`) updates that section in place,
                    // so the groups bound to its id follow the edit; a fresh draft adds one.
                    let source = targets
                        .section_view
                        .source()
                        .and_then(|id| targets.model.section(id).cloned());
                    let id = match &source {
                        Some(before) => before.id,
                        None => targets.model.next_section_id(),
                    };
                    match targets.section_view.save_section(id, name) {
                        Ok(section) => {
                            let mut edits = Vec::new();
                            match &source {
                                Some(before) if *before != section => {
                                    edits.push(ModelEdit::UpdateSection {
                                        before: before.clone(),
                                        after: section.clone(),
                                    });
                                }
                                Some(_) => {}
                                None => edits.push(ModelEdit::AddSection(section.clone())),
                            }
                            if let Some(before) = group
                                && before.section != Some(id)
                            {
                                edits.push(ModelEdit::UpdateGroup {
                                    before: before.clone(),
                                    after: before.with_section(Some(id)),
                                });
                            }
                            let saved = if edits.is_empty() {
                                lines.push(LogLine::new(
                                    LogKind::Output,
                                    format!("section {} is unchanged: {}", id, section.name),
                                ));
                                true
                            } else {
                                let label = match &source {
                                    Some(_) => format!("section {} updated: {}", id, section.name),
                                    None => format!("section {} added: {}", id, section.name),
                                };
                                let edit = combine_edits(edits);
                                let applied = apply_model_edit(
                                    &mut targets.model,
                                    &mut targets.history,
                                    edit,
                                    label,
                                    &mut lines,
                                    targets.units.length,
                                );
                                if applied {
                                    targets.project.mark_dirty();
                                }
                                applied
                            };
                            if saved {
                                // The project holds the draft now, so closing the editor is no
                                // longer throwing unsaved work away - and a save the unsaved
                                // prompt asked for closes it here.
                                targets.section_view.mark_saved();
                                if close {
                                    close_section_editor(&mut targets, &mut lines);
                                }
                            }
                        }
                        Err(error) => {
                            lines.push(LogLine::new(LogKind::Error, error.to_string()));
                        }
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::SaveUserSection { name } => {
                    // The same payload `section save` stores, written into the user's library
                    // instead of the model: no undo entry, and the project stays as it was.
                    let saved = targets
                        .section_view
                        .draft_profile()
                        .and_then(|profile| {
                            Section::new_custom(
                                SectionId::new(1),
                                name.clone(),
                                profile.geometry,
                                profile.tessellation,
                                profile.construction,
                            )
                        })
                        .map(|section| SectionFile::of(&section));
                    match saved {
                        Ok(file) => report_section_saved(&mut targets, &name, &file, &mut lines),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::AddUserSection { name, group } => {
                    // A library entry becomes a section of the model: a fresh id, the name made
                    // unique in the model, and - when the line named one - the group made of it,
                    // all in one undo entry.
                    match targets.user_sections.read(&name) {
                        Ok(file) => {
                            let id = targets.model.next_section_id();
                            let unique = targets.model.unique_section_name(&name, None);
                            match file.restore_section(id, unique) {
                                Ok(section) => {
                                    let label = format!("section {} added: {}", id, section.name);
                                    let mut edits = vec![ModelEdit::AddSection(section)];
                                    if let Some(before) = group
                                        && before.section != Some(id)
                                    {
                                        edits.push(ModelEdit::UpdateGroup {
                                            before: before.clone(),
                                            after: before.with_section(Some(id)),
                                        });
                                    }
                                    if apply_model_edit(
                                        &mut targets.model,
                                        &mut targets.history,
                                        combine_edits(edits),
                                        label,
                                        &mut lines,
                                        targets.units.length,
                                    ) {
                                        targets.project.mark_dirty();
                                    }
                                }
                                Err(error) => lines.push(LogLine::new(
                                    LogKind::Error,
                                    format!("section \"{name}\" not added: {error}"),
                                )),
                            }
                        }
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::DeleteUserSection { name } => {
                    match targets.user_sections.delete(&name) {
                        Ok(()) => lines.push(LogLine::new(
                            LogKind::Output,
                            format!("user section \"{name}\" deleted"),
                        )),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::ExportUserSection(id) => {
                    match targets.model.section(id).cloned() {
                        Some(section) => {
                            let name = section.name.clone();
                            let file = SectionFile::of(&section);
                            report_section_saved(&mut targets, &name, &file, &mut lines);
                        }
                        None => lines.push(LogLine::new(
                            LogKind::Error,
                            format!("section {id} does not exist"),
                        )),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::OpenUserSectionDialog => {
                    // The folder is read again: a section saved or deleted elsewhere shows up
                    // now, and a file that no longer reads is reported.
                    let notes = targets.user_sections.refresh();
                    lines.extend(notes);
                    panels.section_user.open();
                }
                Effect::SectionDraftName(name) => {
                    // The draft's name is its own - the tab shows it and `section save` stores the
                    // section under it - so the tab is repainted and nothing of the model moves.
                    targets.section_view.rename_draft(name);
                    redraw.write(RequestRedraw);
                }
                Effect::EditSection(id) => {
                    // The outline and the mesh the section carries become the draft; the editor
                    // is brought to the front in its own tab beside the 3D view.
                    if let Some(section) = targets.model.section(id).cloned() {
                        targets.section_view.visible = true;
                        if let Some(discarded) = targets.section_view.open_section(&section) {
                            lines.push(LogLine::new(
                                LogKind::Output,
                                format!("the custom section \"{discarded}\" was discarded"),
                            ));
                        }
                        // The draft that was replaced takes its edits with it: they describe
                        // geometry the editor no longer holds.
                        targets.history.forget_draft();
                        targets.tiles.request(LayoutRequest::Focus {
                            pane: Pane::SectionEditor,
                        });
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::DiscardSection => {
                    // The draft is not the model's: closing the editor drops whatever it held,
                    // and the console names it so the log says what went.
                    close_section_editor(&mut targets, &mut lines);
                    redraw.write(RequestRedraw);
                }
                Effect::SectionUnsavedPrompt => panels.section_unsaved.open(),
                Effect::MaterialCustom => {
                    if targets.material_view.unsaved() {
                        targets.material_view.hold(Effect::MaterialCustom);
                        panels.material_unsaved.open();
                    } else {
                        targets.material_view.open_new();
                        show_material_tab(&mut targets);
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialLoad { library, name } => {
                    if targets.material_view.unsaved() {
                        targets
                            .material_view
                            .hold(Effect::MaterialLoad { library, name });
                        panels.material_unsaved.open();
                    } else {
                        load_material_library(&mut targets, library, &name, &mut lines);
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::AddLibraryMaterial { library, name } => {
                    // Adding hands the tab the new record, so a dirty draft is asked about
                    // first, like any other command that would leave it.
                    if targets.material_view.unsaved() {
                        targets
                            .material_view
                            .hold(Effect::AddLibraryMaterial { library, name });
                        panels.material_unsaved.open();
                    } else {
                        add_library_material(&mut targets, library, &name, &mut lines);
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialEdit(id) => {
                    if targets.material_view.unsaved() {
                        targets.material_view.hold(Effect::MaterialEdit(id));
                        panels.material_unsaved.open();
                    } else {
                        open_material_record(&mut targets, id);
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialName(name) => {
                    targets.material_view.set_name(name);
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialStandard(standard) => {
                    targets.material_view.set_standard(standard);
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialSet { field, value } => {
                    targets.material_view.set_field(field, value);
                    redraw.write(RequestRedraw);
                }
                Effect::SaveMaterial { name } => {
                    save_material(&mut targets, &name, &mut lines);
                    redraw.write(RequestRedraw);
                }
                Effect::SaveUserMaterial { name } => {
                    save_user_material(&mut targets, &name, &mut lines);
                    redraw.write(RequestRedraw);
                }
                Effect::DeleteUserMaterial { name } => {
                    match targets.user_materials.delete(&name) {
                        Ok(()) => lines.push(LogLine::new(
                            LogKind::Output,
                            format!("user material \"{name}\" deleted"),
                        )),
                        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::ExportUserMaterial(id) => match targets.model.material(id).cloned() {
                    Some(material) => {
                        report_material_saved(
                            &mut targets,
                            &material.name,
                            &MaterialEntry::of(&material),
                            &mut lines,
                        );
                    }
                    None => lines.push(LogLine::new(
                        LogKind::Error,
                        format!("material {id} does not exist"),
                    )),
                },
                Effect::OpenMaterialLibraryDialog(library) => {
                    // The file is read again: an entry added or edited elsewhere shows up now,
                    // and a file that no longer reads is reported.
                    let notes = match library {
                        MaterialLibrary::Default => targets.default_materials.refresh(),
                        MaterialLibrary::User => targets.user_materials.refresh(),
                    };
                    lines.extend(notes);
                    panels.material_library.open(library);
                }
                Effect::MaterialUnsavedSave => {
                    panels.material_unsaved.close();
                    let name = targets
                        .material_view
                        .draft()
                        .map(|material| material.name.clone())
                        .unwrap_or_default();
                    if save_material(&mut targets, &name, &mut lines) {
                        if let Some(pending) = targets.material_view.take_pending() {
                            effects.push_back(pending);
                        }
                    } else {
                        // The save was refused: the question has been answered, so the
                        // held-back action is dropped rather than left to fire later.
                        targets.material_view.drop_pending();
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialUnsavedDiscard => {
                    panels.material_unsaved.close();
                    if let Some(draft) = targets.material_view.draft() {
                        lines.push(LogLine::new(
                            LogKind::Output,
                            format!("the material \"{}\" was discarded", draft.name),
                        ));
                    }
                    targets.material_view.drop_draft();
                    if let Some(pending) = targets.material_view.take_pending() {
                        effects.push_back(pending);
                    }
                    redraw.write(RequestRedraw);
                }
                Effect::MaterialUnsavedCancel => {
                    panels.material_unsaved.close();
                    targets.material_view.drop_pending();
                    lines.push(LogLine::new(
                        LogKind::Output,
                        "cancelled - the material was left as it was",
                    ));
                }
                Effect::FocusConsole => panels.console.request_focus(),
                Effect::ClearLog => targets.log.clear(),
                Effect::ResetCamera => {
                    resets.write(ResetCamera);
                }
                // The command cannot know whether the disk cooperates, so the
                // line reporting the result is written here, next to the write.
                Effect::SaveSettings => match targets.store.save_now(Instant::now()) {
                    Ok(path) => lines.push(LogLine::new(
                        LogKind::Output,
                        format!("settings saved to {}", path.display()),
                    )),
                    Err(error) => lines.push(LogLine::new(
                        LogKind::Error,
                        format!("settings not saved: {error:#}"),
                    )),
                },
                Effect::SaveSettingsAs(path) => match path {
                    Some(path) => match targets.store.save_as(path) {
                        Ok(path) => lines.push(LogLine::new(
                            LogKind::Output,
                            format!("settings saved to {}", path.display()),
                        )),
                        Err(error) => lines.push(LogLine::new(
                            LogKind::Error,
                            format!("settings not saved: {error:#}"),
                        )),
                    },
                    None => {
                        settings_openers.write(OpenSettingsDialog(SettingsDialogMode::Save));
                    }
                },
                Effect::LoadSettings(path) => match path {
                    Some(path) => match targets.store.load_from(path, Instant::now()) {
                        Ok(loaded) => {
                            apply_loaded_settings(&mut targets, &mut panels, &mut windows);
                            lines.push(loaded_line(&loaded, targets.store.current_path()));
                        }
                        Err(error) => lines.push(LogLine::new(
                            LogKind::Error,
                            format!("settings not loaded: {error:#}"),
                        )),
                    },
                    None => {
                        settings_openers.write(OpenSettingsDialog(SettingsDialogMode::Load));
                    }
                },
                Effect::ImportDrawing(path) => match path {
                    Some(path) => {
                        match crate::io::plan_file(&targets.model, &path, targets.units.length) {
                            Ok(plan) => {
                                lines.extend(
                                    plan.lines
                                        .into_iter()
                                        .map(|text| LogLine::new(LogKind::Output, text)),
                                );
                                // The whole import is one batch: `apply_model_edit` folds
                                // the cleaner over it and records it as one history entry,
                                // so one `undo` takes the members and the groups back.
                                if apply_model_edit(
                                    &mut targets.model,
                                    &mut targets.history,
                                    plan.edit,
                                    plan.label,
                                    &mut lines,
                                    targets.units.length,
                                ) {
                                    // Imported geometry is unsaved work like any other.
                                    targets.project.mark_dirty();
                                }
                                prune_view_state(
                                    &targets.model,
                                    &mut targets.selection,
                                    &mut targets.beam_visibility,
                                );
                            }
                            Err(error) => lines.push(LogLine::new(
                                LogKind::Error,
                                format!("nothing imported: {error}"),
                            )),
                        }
                    }
                    None => {
                        openers.write(OpenDrawingDialog {
                            mode: DrawingDialogMode::Import,
                            format: None,
                            version: DrawingVersion::default(),
                        });
                    }
                },
                Effect::ExportDrawing(request) => match request.path {
                    Some(path) => {
                        match crate::io::write(
                            &targets.model,
                            &path,
                            targets.units.length,
                            request.version,
                        ) {
                            Ok(summary) => {
                                // The release in the log is the one the file says, so a
                                // down-saved drawing is named as such.
                                let drawing = CadFormat::from_path(&path)
                                    .map(|format| {
                                        format!("{} {}", format.name(), request.version.name())
                                    })
                                    .unwrap_or_else(|| request.version.name().to_owned());
                                lines.push(LogLine::new(
                                    LogKind::Output,
                                    format!(
                                        "exported {} and {} to {} ({drawing})",
                                        plural(summary.beams, "beam"),
                                        plural(summary.layers, "layer"),
                                        path.display()
                                    ),
                                ));
                            }
                            Err(error) => lines.push(LogLine::new(
                                LogKind::Error,
                                format!("nothing exported: {error}"),
                            )),
                        }
                    }
                    None => {
                        openers.write(OpenDrawingDialog {
                            mode: DrawingDialogMode::Export,
                            format: request.format,
                            version: request.version,
                        });
                    }
                },
                Effect::OpenProject(path) => match path {
                    // Unsaved work always gets a say before the model it belongs to is
                    // replaced: the request waits in `ProjectState` until the dialog answers.
                    Some(path) if targets.project.dirty() => {
                        targets
                            .project
                            .set_pending(PendingProjectAction::Open(path));
                        panels.unsaved.open();
                    }
                    Some(path) => open_project_document(&mut targets, &path, &mut lines),
                    None => {
                        project_openers.write(OpenProjectDialog(ProjectDialogMode::Open));
                    }
                },
                Effect::NewProject => {
                    if targets.project.dirty() {
                        targets.project.set_pending(PendingProjectAction::New);
                        panels.unsaved.open();
                    } else {
                        start_new_project(&mut targets, &mut lines);
                    }
                }
                Effect::SaveProject(request) => {
                    // `file save` writes the file the session is attached to; every other
                    // form without a path asks the user for one.
                    let target = match request.path {
                        Some(path) => Some(path),
                        None if request.mode == ProjectSaveMode::Save => {
                            targets.project.path().map(Path::to_path_buf)
                        }
                        None => None,
                    };
                    match target {
                        Some(path) => {
                            if save_project_document(&mut targets, &path, &mut lines) {
                                // A save the unsaved-changes prompt started follows through
                                // with the open/new the user asked for.
                                if let Some(pending) = targets.project.take_pending() {
                                    perform_pending(&mut targets, pending, &mut lines);
                                }
                            }
                        }
                        None => {
                            project_openers.write(OpenProjectDialog(ProjectDialogMode::Save));
                        }
                    }
                }
                Effect::SaveUnsaved => {
                    panels.unsaved.close();
                    match targets.project.path().map(Path::to_path_buf) {
                        Some(path) => {
                            if save_project_document(&mut targets, &path, &mut lines) {
                                if let Some(pending) = targets.project.take_pending() {
                                    perform_pending(&mut targets, pending, &mut lines);
                                }
                            } else {
                                // The save failed: the question has been answered, so the
                                // held-back action is dropped rather than left to fire later.
                                targets.project.clear_pending();
                            }
                        }
                        // A session that was never saved needs a name first. The dialog it
                        // opens queues `file save as`, which follows through on success, and
                        // `file unsaved cancel` when it is dismissed.
                        None => {
                            project_openers
                                .write(OpenProjectDialog(ProjectDialogMode::SavePending));
                        }
                    }
                }
                Effect::DiscardUnsaved => {
                    panels.unsaved.close();
                    match targets.project.take_pending() {
                        Some(pending) => {
                            lines.push(LogLine::new(LogKind::Output, "discarded unsaved changes"));
                            perform_pending(&mut targets, pending, &mut lines);
                        }
                        None => lines.push(LogLine::new(LogKind::Output, "nothing to discard")),
                    }
                }
                Effect::CancelUnsaved => {
                    panels.unsaved.close();
                    targets.project.clear_pending();
                    lines.push(LogLine::new(
                        LogKind::Output,
                        "cancelled - the project was left as it was",
                    ));
                }
                Effect::ClearRecent => {
                    let mut recent = targets.store.recent().clone();
                    recent.clear();
                    targets.store.set_recent(recent);
                }
                Effect::Exit => {
                    exit.write(AppExit::Success);
                }
            }
        }

        targets.log.extend(lines);
    }

    if busy {
        redraw.write(RequestRedraw);
    }
}

/// Records `path` as the most recent project of this user.
///
/// The list lives in the settings file (`current.toml`), never in the project document:
/// which files a user worked on is user state, like the window geometry. It is written with
/// the next save of the settings; `RecentProjects` keeps it at seven entries, newest first.
fn remember_project(store: &mut ConfigStore, path: &Path) {
    let mut recent = store.recent().clone();
    recent.remember(path);
    store.set_recent(recent);
}

/// Reads `path` and makes it the project of the session.
///
/// The document replaces the model, the project units and the grid's project-level fields;
/// the selection and the undo history start empty, because no change of the previous
/// document could be undone against the new one. A custom-section draft open over the previous
/// project closes with it: its `source` id names a section of the old model, so a `section save`
/// from it could otherwise overwrite a section of the newly opened project. The recent projects
/// remember the file.
fn open_project_document(targets: &mut CommandTargets<'_>, path: &Path, lines: &mut Vec<LogLine>) {
    match crate::io::project::read(path) {
        Ok(loaded) => {
            let groups = loaded.model.groups().count();
            let nodes = loaded.model.nodes().count();
            let beams = loaded.model.beams().count();
            if let Some(units) = loaded.units {
                *targets.units = units;
            }
            // Only the project-level fields of the grid are the document's; the fading
            // distance and the greys stay the user's.
            if let Some(grid) = loaded.grid {
                *targets.grid = GridSettings {
                    visible: grid.visible,
                    scale: grid.cell,
                    subdivision: grid.subdivision,
                    ..*targets.grid
                }
                .clamped();
            }
            *targets.model = loaded.model;
            *targets.selection = Selection::default();
            *targets.beam_visibility = BeamVisibility::default();
            // A document replaces the model as a whole, so no change of the previous one
            // could be undone against it: the stacks start empty.
            targets.history.clear();
            // A draft open over the previous project is not the opened one's: the editor closes
            // with it, so `section save` cannot reach a section of the new project by a stale
            // `source` id. The material being edited closes with it as well.
            close_section_editor(targets, lines);
            targets.material_view.close();
            targets
                .project
                .set_loaded(path.to_path_buf(), loaded.reserved);
            remember_project(&mut targets.store, path);
            lines.push(LogLine::new(
                LogKind::Output,
                format!(
                    "opened {}: {}, {}, {}",
                    path.display(),
                    plural(groups, "group"),
                    plural(nodes, "node"),
                    plural(beams, "beam")
                ),
            ));
        }
        Err(error) => lines.push(LogLine::new(
            LogKind::Error,
            format!("nothing opened: {error}"),
        )),
    }
}

/// Writes the project to `path` and attaches the session to it.
///
/// Returns whether the file was written; the failure line is printed here, next to the write.
fn save_project_document(
    targets: &mut CommandTargets<'_>,
    path: &Path,
    lines: &mut Vec<LogLine>,
) -> bool {
    let file = ProjectFile::from_model(
        &targets.model,
        *targets.units,
        *targets.grid,
        targets.project.reserved().clone(),
    );
    match crate::io::project::write(path, &file) {
        Ok(()) => {
            targets.project.set_path(path.to_path_buf());
            // A save is a session this user worked on, so it is a recent project too.
            remember_project(&mut targets.store, path);
            lines.push(LogLine::new(
                LogKind::Output,
                format!("saved {}", path.display()),
            ));
            true
        }
        Err(error) => {
            lines.push(LogLine::new(
                LogKind::Error,
                format!("project not saved: {error}"),
            ));
            false
        }
    }
}

/// Starts an empty project: the model, the project units, the grid's project-level fields and
/// the current group go back to their defaults, and the session is detached from its file.
///
/// The **custom-section editor closes with its draft**: a draft is not part of any project, so
/// the new drawing starts with no editor tab and no draft in hand (the console names the draft
/// it dropped, like `section discard`).
///
/// The user's own settings (the grid's fade and greys, colours, panels) stay as they are: the
/// `file new` command resets the *project*, not the application.
fn start_new_project(targets: &mut CommandTargets<'_>, lines: &mut Vec<LogLine>) {
    *targets.model = Model::default();
    *targets.selection = Selection::default();
    *targets.beam_visibility = BeamVisibility::default();
    targets.history.clear();
    *targets.units = UnitSettings::default();
    let defaults = GridSettings::default();
    *targets.grid = GridSettings {
        visible: defaults.visible,
        scale: defaults.scale(),
        subdivision: defaults.subdivision(),
        ..*targets.grid
    }
    .clamped();
    // The editor goes with the old drawing: the draft is not the new project's, and the pane
    // hides as the editor's `visible` goes down. The material being edited goes with it too -
    // its id named a material of the previous project.
    close_section_editor(targets, lines);
    targets.material_view.close();
    // No file, no reserved sections, nothing unsaved: `file save` asks for a name again.
    targets.project.reset();
    lines.push(LogLine::new(LogKind::Output, "started a new project"));
}

/// Performs the `file new` / `file open` the unsaved-changes prompt was holding back.
fn perform_pending(
    targets: &mut CommandTargets<'_>,
    pending: PendingProjectAction,
    lines: &mut Vec<LogLine>,
) {
    match pending {
        PendingProjectAction::Open(path) => open_project_document(targets, &path, lines),
        PendingProjectAction::New => start_new_project(targets, lines),
    }
}

/// Applies a model change and records it on the undo history.
///
/// The two halves belong together: a change that is not recorded could not be taken
/// back, so they happen in one place and only here.
///
/// The **geometry cleaner** runs here too (`clean::fold`): the change and the fixes it makes
/// necessary travel as one `Batch`, so one `undo` takes the action and its repairs back together and
/// the history never holds a geometry the cleaner has not finished with. `undo` and `redo` replay the
/// recorded batch as it is, so the cleaner never runs on a replay - the state a replay lands on was
/// canonical when it was recorded.
/// One edit for one action: the single edit itself, or a `Batch` of them in the order given.
///
/// The history records the whole batch as one entry, so a section saved together with the group
/// made of it is one step to take back - the shape `section add parametric … group <id>` builds.
fn combine_edits(mut edits: Vec<ModelEdit>) -> ModelEdit {
    if edits.len() == 1 {
        edits.remove(0)
    } else {
        ModelEdit::Batch(edits)
    }
}

/// Closes the custom-section editor and drops its draft: the draft is gone, its undo entries go
/// with it (they describe geometry the editor no longer holds), and the console names the draft
/// it dropped.
fn close_section_editor(targets: &mut CommandTargets<'_>, lines: &mut Vec<LogLine>) {
    if let Some(name) = targets.section_view.close() {
        lines.push(LogLine::new(
            LogKind::Output,
            format!("the custom section \"{name}\" was discarded"),
        ));
    }
    targets.history.forget_draft();
}

/// Writes `file` into the user section library under `name` and reports it on the console.
///
/// Shared by `section user save` (from the open draft) and `section user export <id>` (from the
/// model): one line saying whether the entry was written or replaced, or why it was not.
fn report_section_saved(
    targets: &mut CommandTargets<'_>,
    name: &str,
    file: &SectionFile,
    lines: &mut Vec<LogLine>,
) {
    match targets.user_sections.save(name, file) {
        Ok((path, replaced)) => {
            let verb = if replaced { "replaced" } else { "saved" };
            lines.push(LogLine::new(
                LogKind::Output,
                format!("user section \"{name}\" {verb}: {}", path.display()),
            ));
        }
        Err(error) => lines.push(LogLine::new(
            LogKind::Error,
            format!("user section \"{name}\" not saved: {error}"),
        )),
    }
}

/// Whether `next` takes the tool sidedock away from the `Materials` tab: another tab, or the bar
/// hidden.
fn leaves_material(next: SidebarLayout) -> bool {
    next.tab != SidebarTab::Materials || !next.visible
}

/// Loads the library entry `name` of `library` into the `Materials` tab.
///
/// Both libraries are read from memory; the branch that opened them refreshed the file, and a
/// file that no longer reads is reported there. The loaded material is brought into view: the
/// tool sidedock shows its `Materials` tab, where the pane opens the `Material Characteristics`
/// frame with the entry's fields.
fn load_material_library(
    targets: &mut CommandTargets<'_>,
    library: MaterialLibrary,
    name: &str,
    lines: &mut Vec<LogLine>,
) {
    let entry = match library {
        MaterialLibrary::Default => targets.default_materials.read(name),
        MaterialLibrary::User => targets.user_materials.read(name),
    };
    match entry {
        Ok(entry) => match entry.to_material(MaterialId::new(0)) {
            Ok(material) => {
                targets.material_view.load(&material);
                show_material_tab(targets);
            }
            Err(error) => lines.push(LogLine::new(
                LogKind::Error,
                format!("material \"{name}\": {error}"),
            )),
        },
        Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
    }
}

/// Adds the library entry `name` of `library` to the project (`material add`).
///
/// The entry becomes a **project record of its own** under the next id, the name made unique in
/// the model: one `AddMaterial` through the history - one undo entry - the project dirty, and the
/// material is selectable by a group at once. A library file is never written here. The added
/// record is then what the `Materials` tab shows - a clean draft bound to it - so its
/// characteristics are in view and `material save` edits that very record.
fn add_library_material(
    targets: &mut CommandTargets<'_>,
    library: MaterialLibrary,
    name: &str,
    lines: &mut Vec<LogLine>,
) {
    let entry = match library {
        MaterialLibrary::Default => targets.default_materials.read(name),
        MaterialLibrary::User => targets.user_materials.read(name),
    };
    let entry = match entry {
        Ok(entry) => entry,
        Err(error) => {
            lines.push(LogLine::new(LogKind::Error, error.to_string()));
            return;
        }
    };
    let id = targets.model.next_material_id();
    let material = match entry.to_material(id) {
        Ok(material) => material,
        Err(error) => {
            lines.push(LogLine::new(
                LogKind::Error,
                format!("material \"{name}\": {error}"),
            ));
            return;
        }
    };
    let unique = targets.model.unique_material_name(&material.name, None);
    let material = material.with_name(unique);
    let label = format!("material {} added: {}", material.id, material.name);
    let record = material.clone();
    if apply_model_edit(
        &mut targets.model,
        &mut targets.history,
        ModelEdit::AddMaterial(material),
        label.clone(),
        lines,
        targets.units.length,
    ) {
        lines.push(LogLine::new(LogKind::Output, label));
        targets.project.mark_dirty();
        targets.material_view.open_existing(&record);
        show_material_tab(targets);
    }
}

/// Shows the tool sidedock on its `Materials` tab and brings it to the front (`tile focus`
/// included), so a material the tab has just been given is on screen.
fn show_material_tab(targets: &mut CommandTargets<'_>) {
    targets.sidebar.tab = SidebarTab::Materials;
    targets.sidebar.visible = true;
    targets.tiles.request(LayoutRequest::Focus {
        pane: Pane::ToolSidedock,
    });
}

/// Opens the project material `id` in the `Materials` tab and brings the tool sidedock's
/// `Materials` tab to the front.
fn open_material_record(targets: &mut CommandTargets<'_>, id: MaterialId) {
    let Some(material) = targets.model.material(id).cloned() else {
        return;
    };
    targets.material_view.open_existing(&material);
    show_material_tab(targets);
}

/// Saves the draft of the `Materials` tab as a record of the project (`material save`).
///
/// One model change: `AddMaterial` under the next id, or `UpdateMaterial` when the draft was
/// opened from a project material (`material edit`); the name is made unique in the model. The
/// record the model now holds becomes the draft's baseline. Answers whether the save went in.
fn save_material(targets: &mut CommandTargets<'_>, name: &str, lines: &mut Vec<LogLine>) -> bool {
    let Some(draft) = targets.material_view.draft().cloned() else {
        lines.push(LogLine::new(
            LogKind::Error,
            "no material is being edited - type \"material custom\" or \"material load\" first",
        ));
        return false;
    };
    if let Err(error) = draft.validated() {
        lines.push(LogLine::new(
            LogKind::Error,
            format!("material \"{}\" not saved: {error}", draft.name),
        ));
        return false;
    }
    let source = targets.material_view.source();
    let wanted = if name.trim().is_empty() {
        draft.name.trim().to_owned()
    } else {
        name.trim().to_owned()
    };
    let unique = targets.model.unique_material_name(&wanted, source);
    let (edit, after) = match source.and_then(|id| targets.model.material(id).cloned()) {
        Some(before) => {
            let after = Material {
                id: before.id,
                name: unique,
                ..draft
            };
            (
                ModelEdit::UpdateMaterial {
                    before,
                    after: after.clone(),
                },
                after,
            )
        }
        None => {
            let id = targets.model.next_material_id();
            let after = Material {
                id,
                name: unique,
                ..draft
            };
            (ModelEdit::AddMaterial(after.clone()), after)
        }
    };
    if let ModelEdit::UpdateMaterial { before, after } = &edit
        && before == after
    {
        lines.push(LogLine::new(
            LogKind::Output,
            format!("material {} is unchanged: {}", after.id, after.name),
        ));
        targets.material_view.mark_saved(after);
        return true;
    }
    let label = if matches!(edit, ModelEdit::AddMaterial(_)) {
        format!("material {} added: {}", after.id, after.name)
    } else {
        format!("material {} updated: {}", after.id, after.name)
    };
    if !apply_model_edit(
        &mut targets.model,
        &mut targets.history,
        edit,
        label.clone(),
        lines,
        targets.units.length,
    ) {
        return false;
    }
    lines.push(LogLine::new(LogKind::Output, label));
    targets.project.mark_dirty();
    targets.material_view.mark_saved(&after);
    true
}

/// Writes the draft of the `Materials` tab into the user material library (`material user
/// save`): user data beside the settings, never an undo entry, never dirty.
fn save_user_material(targets: &mut CommandTargets<'_>, name: &str, lines: &mut Vec<LogLine>) {
    let Some(draft) = targets.material_view.draft().cloned() else {
        lines.push(LogLine::new(
            LogKind::Error,
            "no material is being edited - type \"material custom\" or \"material load\" first",
        ));
        return;
    };
    if let Err(error) = draft.validated() {
        lines.push(LogLine::new(
            LogKind::Error,
            format!("material \"{}\" not saved: {error}", draft.name),
        ));
        return;
    }
    report_material_saved(targets, name, &MaterialEntry::of(&draft), lines);
}

/// Writes `entry` into the user material library under `name` and reports it on the console.
///
/// Shared by `material user save` (from the open draft) and `material user export <id>` (from
/// the model): one line saying whether the entry was written or replaced, or why it was not.
fn report_material_saved(
    targets: &mut CommandTargets<'_>,
    name: &str,
    entry: &MaterialEntry,
    lines: &mut Vec<LogLine>,
) {
    match targets.user_materials.save(name, entry) {
        Ok((path, replaced)) => {
            let verb = if replaced { "replaced" } else { "saved" };
            lines.push(LogLine::new(
                LogKind::Output,
                format!("user material \"{name}\" {verb}: {}", path.display()),
            ));
        }
        Err(error) => lines.push(LogLine::new(
            LogKind::Error,
            format!("user material \"{name}\" not saved: {error}"),
        )),
    }
}

fn apply_model_edit(
    model: &mut Model,
    history: &mut History,
    edit: ModelEdit,
    label: String,
    lines: &mut Vec<LogLine>,
    unit: LengthUnit,
) -> bool {
    let (edit, cleanup_lines) = clean::fold(model, edit, unit);
    lines.extend(
        cleanup_lines
            .into_iter()
            .map(|line| LogLine::new(LogKind::Output, line)),
    );
    match model.apply(&edit) {
        Ok(()) => {
            history.record(HistoryEntry::new(label, edit));
            true
        }
        // A command validates against its own snapshot, so this is the safety net -
        // and it must not pretend the change happened.
        Err(error) => {
            lines.push(LogLine::new(
                LogKind::Error,
                format!("the model did not change: {error}"),
            ));
            false
        }
    }
}

/// `n` and its noun, singular or plural, as the export line prints it.
fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// The line a command printed, which an undo or redo of its draft edit echoes: the last output
/// line the handler wrote, or the echo of the input while it wrote none.
fn printed_label(lines: &[LogLine], echo: &str) -> String {
    lines
        .iter()
        .rev()
        .find(|line| line.kind == LogKind::Output)
        .map(|line| line.text.clone())
        .unwrap_or_else(|| echo.trim().to_owned())
}

/// Records a section-draft edit on the undo history: `before` and `after` are the draft's state
/// around the effect and `label` is the line the command printed.
///
/// A command that changed nothing - a zero-length line, a point the draft already held, a corner
/// the draft refused, a mesh already built - leaves the two states equal and records nothing.
fn record_draft_edit(
    history: &mut History,
    label: &str,
    before: Option<DraftState>,
    after: Option<DraftState>,
) {
    if let (Some(before), Some(after)) = (before, after)
        && before != after
    {
        history.record(HistoryEntry::draft(label, before, after));
    }
}

/// Records what `section zoom all` did to the section view: the zoom the camera was fitted to
/// and the point it is centred on, in the section's millimetres, or why the view could not be
/// fitted (an empty draft, or a pane that is hidden behind the 3D view).
fn report_zoom_all(result: ZoomAll, lines: &mut Vec<LogLine>) {
    match result {
        ZoomAll::Fitted { focus, zoom } => lines.push(LogLine::new(
            LogKind::Output,
            format!(
                "fitted the section view - zoom {zoom:.2} pt/mm, centred on ({}, {})",
                // The camera measures in millimetres; `format_length` reads metres.
                format_length(SECTION_UNIT, focus.x / 1000.0),
                format_length(SECTION_UNIT, focus.y / 1000.0)
            ),
        )),
        ZoomAll::Empty => lines.push(LogLine::new(
            LogKind::Error,
            "the section draft is empty - draw a point or a line first".to_owned(),
        )),
        ZoomAll::NoPane => lines.push(LogLine::new(
            LogKind::Error,
            "the section view is not shown - bring its tab to the front".to_owned(),
        )),
    }
}

/// Runs one edit of the section draft and records it on the undo history when it changed the
/// draft: `edit` is the edit itself and `label` the line the command printed.
fn record_draft_change<T>(
    section_view: &mut SectionView,
    history: &mut History,
    label: &str,
    edit: impl FnOnce(&mut SectionView) -> T,
) -> T {
    let before = section_view.draft_state();
    let answer = edit(section_view);
    record_draft_edit(history, label, before, section_view.draft_state());
    answer
}

/// The console lines for the splits resolving the section draft's intersections made, in the
/// order they were made: a line or arc cut at a point the draft held, two lines or arcs cut at a
/// new point where they cross, a line or arc cut at a circle's circumference, or two circles cut
/// into arcs where they cross. Coordinates read in the section's millimetres, like every form of
/// the editor.
fn split_lines(splits: &[Split]) -> Vec<LogLine> {
    let at_text = |at: DVec2| {
        format!(
            "({}, {})",
            format_length(SECTION_UNIT, at.x),
            format_length(SECTION_UNIT, at.y)
        )
    };
    splits
        .iter()
        .map(|split| {
            let at = at_text(split.at);
            let text = match split.kind {
                SplitKind::Point => format!("line split at {at}"),
                SplitKind::Crossing => {
                    format!("lines cross at {at}: point added, both lines split")
                }
                SplitKind::Circle => {
                    format!("circle crossed at {at}: point added, line split")
                }
                SplitKind::Circles(other) => format!(
                    "circles cross at {at} and {}: points added, both circles cut into arcs",
                    at_text(other)
                ),
                SplitKind::CircleCut(count) => format!("circle cut into {count} arcs"),
            };
            LogLine::new(LogKind::Output, text)
        })
        .collect()
}

/// What one `undo` or `redo` changed: a model change (the document is unsaved work from there),
/// a step of the section draft (not part of the document, only the canvas to repaint), or
/// nothing at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Undone {
    /// The history was empty on the side asked for.
    Nothing,
    /// A model change was applied.
    Model,
    /// A section-draft edit was applied.
    Draft,
}

/// Reverts the last change - a model change or a step of the section draft - and files it for
/// `redo`.
///
/// A model change applies its exact inverse to the [`Model`]; a draft step puts the draft back on
/// the state it recorded before the edit ([`SectionView::restore_draft`]). What was taken back is
/// what tells the dispatcher whether the document now differs from its file and whether the
/// canvas has to repaint.
fn apply_undo(
    model: &mut Model,
    section_view: &mut SectionView,
    history: &mut History,
    lines: &mut Vec<LogLine>,
) -> Undone {
    let Some(entry) = history.take_undo() else {
        lines.push(LogLine::new(LogKind::Output, NOTHING_TO_UNDO));
        return Undone::Nothing;
    };
    let undone = match &entry.change {
        RecordedChange::Model(edit) => match model.apply(&edit.inverted()) {
            Ok(()) => Undone::Model,
            Err(error) => {
                lines.push(LogLine::new(
                    LogKind::Error,
                    format!("{} was not undone: {error}", entry.label),
                ));
                return Undone::Nothing;
            }
        },
        RecordedChange::Draft { before, .. } => {
            if !section_view.restore_draft(before) {
                lines.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "{} was not undone: no custom-section draft is open",
                        entry.label
                    ),
                ));
                return Undone::Nothing;
            }
            Undone::Draft
        }
    };
    lines.push(LogLine::new(
        LogKind::Output,
        format!("undid {}", entry.label),
    ));
    history.undone(entry);
    undone
}

/// Re-applies the change the last `undo` reverted and files it for `undo` again.
fn apply_redo(
    model: &mut Model,
    section_view: &mut SectionView,
    history: &mut History,
    lines: &mut Vec<LogLine>,
) -> Undone {
    let Some(entry) = history.take_redo() else {
        lines.push(LogLine::new(LogKind::Output, NOTHING_TO_REDO));
        return Undone::Nothing;
    };
    let redone = match &entry.change {
        RecordedChange::Model(edit) => match model.apply(edit) {
            Ok(()) => Undone::Model,
            Err(error) => {
                lines.push(LogLine::new(
                    LogKind::Error,
                    format!("{} was not redone: {error}", entry.label),
                ));
                return Undone::Nothing;
            }
        },
        RecordedChange::Draft { after, .. } => {
            if !section_view.restore_draft(after) {
                lines.push(LogLine::new(
                    LogKind::Error,
                    format!(
                        "{} was not redone: no custom-section draft is open",
                        entry.label
                    ),
                ));
                return Undone::Nothing;
            }
            Undone::Draft
        }
    };
    lines.push(LogLine::new(
        LogKind::Output,
        format!("redid {}", entry.label),
    ));
    history.redone(entry);
    redone
}

/// Keeps the selection and the beams' eyes to the objects the model still holds.
///
/// Called after every change to the model - a command, an undo, a redo - because the
/// selection is what the overlays draw: an id the model no longer holds would be a ring
/// around nothing, or a `select node 9` line that fails when it is replayed. A hidden beam's
/// id is dropped the same way, so a member created again under a fresh id comes back drawn.
fn prune_view_state(model: &Model, selection: &mut Selection, visibility: &mut BeamVisibility) {
    selection.retain_existing(model);
    visibility.retain_existing(model);
}

/// The pane whose tab the new selection opens, or `None` when the sheets stay as they are.
///
/// The node table and the beam table are two tabs of one pane, so the open tab follows the
/// last kind picked - a beam brings the beam table to the front, a node brings the node table
/// back. It only switches when the kind changed, something is selected, and the sheet of that
/// kind is **already shown**: a click never pops a panel the user closed.
/// The tab the new selection opens, or `None` when the panel stays as it is.
///
/// The properties panel holds the two sheets of the model as its **tabs**, so the open tab
/// follows the last kind picked - a beam brings the beam table to the front, a node brings
/// the node table back. It only switches when the kind changed, something is selected and
/// the panel is **shown**: a click never pops a panel the user put down.
fn sheet_for(current: Focus, next: &Selection, properties: bool) -> Option<PropertiesTab> {
    if next.is_empty() || next.focus() == current || !properties {
        return None;
    }
    Some(match next.focus() {
        Focus::Node => PropertiesTab::Nodes,
        Focus::Beam => PropertiesTab::Beams,
    })
}

/// Writes every loaded setting into the resource that owns it.
///
/// A load replaces all of them at once, so it happens here: the dispatcher stays
/// the only writer, and the store is not allowed to reach into the subsystems.
fn apply_loaded_settings(
    targets: &mut CommandTargets<'_>,
    panels: &mut CommandPanels<'_>,
    windows: &mut MessageWriter<ApplyWindow>,
) {
    let file = targets.store.settings().clone();

    *targets.colors = file.colors();
    *targets.fonts = file.fonts();
    *targets.language = file.language();
    *targets.navigation = file.navigation();
    *targets.gizmo = file.gizmo();
    *targets.nodes = file.nodes();
    *targets.beams = file.beams();
    *targets.section_display = file.section_editor();
    *targets.menu = file.menu();
    // Only the fading distance and the two greys are user settings: the grid's
    // visibility, cell size and subdivision count describe the project.
    let look = file.grid();
    *targets.grid = GridSettings {
        fade: look.fade(),
        colors: look.colors,
        ..*targets.grid
    };

    let console = file.console();
    if (console.size - targets.layout.size).abs() > f32::EPSILON {
        panels.console.request_size(console.size);
    }
    *targets.layout = console;

    // The tool bar is restored the same way: side, tab and width are settings, so
    // a loaded snapshot puts the bar where the file says.
    let sidebar = file.sidebar();
    if (sidebar.width() - targets.sidebar.width()).abs() > f32::EPSILON {
        panels.tool_bar.request_width(sidebar.width());
    }
    *targets.sidebar = sidebar;

    // The properties panel comes from the file the same way: shown or not, the sheet its
    // tab strip lists, and its width.
    let properties = file.properties();
    if (properties.width() - targets.properties.width()).abs() > f32::EPSILON {
        panels.properties.request_width(properties.width());
    }
    *targets.properties = properties;

    // The workspace arrangement is restored last, from the file when it holds one
    // and from the panel layouts above while it does not.
    targets.tiles.rebuild_from(
        file.tiles(),
        *targets.layout,
        *targets.sidebar,
        *targets.properties,
    );

    // The window belongs to the shell, which applies the geometry in `Last`.
    windows.write(ApplyWindow(file.window()));
}

/// Parses and runs one line, collecting the log lines to print and the effects.
///
/// Failures are ordinary log lines: a command that rejects its arguments is not
/// an exceptional condition, it just prints its usage.
fn run_line(
    registry: &CommandRegistry,
    line: &str,
    context: &CommandContext<'_>,
) -> (Vec<LogLine>, Vec<Effect>) {
    let echo = line.trim();
    if echo.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut lines = vec![LogLine::new(LogKind::Input, echo)];
    let invocation = match parser::parse_line(echo) {
        Ok(Some(invocation)) => invocation,
        Ok(None) => return (lines, Vec::new()),
        Err(error) => {
            lines.push(LogLine::new(LogKind::Error, error.to_string()));
            return (lines, Vec::new());
        }
    };

    let Some(spec) = registry.find(invocation.verb()) else {
        let error = CommandError::Unknown {
            name: invocation.verb().to_owned(),
        };
        lines.push(LogLine::new(LogKind::Error, error.to_string()));
        return (lines, Vec::new());
    };

    match (spec.run)(context, invocation.args()) {
        Ok(outcome) => {
            // A view verb may not change the model: an unrecorded model change could
            // never be undone, so it is refused here instead of reaching the
            // dispatcher (`.clinerules/40-command-first.md`).
            if spec.scope == Scope::View
                && outcome
                    .effects
                    .iter()
                    .any(|effect| matches!(effect, Effect::Model { .. }))
            {
                lines.push(LogLine::new(
                    LogKind::Error,
                    format!("\"{}\" is not a model command", spec.name),
                ));
                return (lines, Vec::new());
            }
            lines.extend(
                outcome
                    .lines
                    .into_iter()
                    .map(|text| LogLine::new(LogKind::Output, text)),
            );
            (lines, outcome.effects)
        }
        Err(error) => {
            lines.push(LogLine::new(LogKind::Error, error.to_string()));
            (lines, Vec::new())
        }
    }
}

/// The line a successful load prints, naming where the live file is now.
fn loaded_line(loaded: &LoadedSettings, current: Option<&Path>) -> LogLine {
    let shown = current.map_or_else(|| "?".to_owned(), |path| path.display().to_string());
    let line = if loaded.defaults {
        format!(
            "settings reset to the defaults of {} - changes are saved to {shown}",
            loaded.source.display()
        )
    } else {
        format!(
            "settings loaded from {} - changes are saved to {shown}",
            loaded.source.display()
        )
    };
    LogLine::new(LogKind::Output, line)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::app::settings::SidebarSide;
    use crate::model::NodeId;

    /// An empty model for the snapshots below.
    ///
    /// A `CommandContext` borrows the model, and these helpers hand a context back to
    /// their caller, so the model cannot be a local of the helper. The tests only read
    /// it - which is what makes leaking one per test acceptable here.
    fn empty_model() -> &'static Model {
        Box::leak(Box::new(Model::default()))
    }

    /// Snapshot a command sees while the tests run.
    fn context(registry: &CommandRegistry) -> CommandContext<'_> {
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
            model: empty_model(),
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

    /// A snapshot that knows the settings layout of a test user.
    fn context_with_settings<'a>(registry: &'a CommandRegistry) -> CommandContext<'a> {
        CommandContext {
            settings: SettingsPaths {
                folder: Some(Path::new("app/user_settings")),
                current: Some(Path::new("app/user_settings/current.toml")),
                defaults: Some(Path::new("app/user_settings/defaults.toml")),
            },
            ..context(registry)
        }
    }

    #[test]
    fn settings_save_asks_the_dispatcher_to_write_the_file() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(
            &registry,
            "settings save",
            &context_with_settings(&registry),
        );

        // The outcome line is written by the dispatcher, after the write.
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(effects, [Effect::SaveSettings]);
    }

    #[test]
    fn the_settings_file_forms_reach_the_dispatcher_with_their_paths() {
        let registry = CommandRegistry::default();
        let context = context_with_settings(&registry);

        let (_, effects) = run_line(&registry, "settings save as ada", &context);
        assert_eq!(
            effects,
            [Effect::SaveSettingsAs(Some(PathBuf::from(
                "app/user_settings/ada.toml"
            )))]
        );

        let (_, effects) = run_line(&registry, "settings load ada", &context);
        assert_eq!(
            effects,
            [Effect::LoadSettings(Some(PathBuf::from(
                "app/user_settings/ada.toml"
            )))]
        );

        // Without a file both forms ask for the dialog instead.
        let (_, effects) = run_line(&registry, "settings save as", &context);
        assert_eq!(effects, [Effect::SaveSettingsAs(None)]);
        let (_, effects) = run_line(&registry, "settings load", &context);
        assert_eq!(effects, [Effect::LoadSettings(None)]);
    }

    #[test]
    fn a_load_line_says_where_the_changes_go_now() {
        let current = Path::new("app/user_settings/current.toml");

        // Loading a snapshot: the values come from it, the live file keeps changing.
        let snapshot = LoadedSettings {
            source: PathBuf::from("app/user_settings/ada.toml"),
            defaults: false,
        };
        let line = loaded_line(&snapshot, Some(current));
        assert!(
            line.text.starts_with("settings loaded from "),
            "{}",
            line.text
        );
        assert!(
            line.text
                .ends_with("changes are saved to app/user_settings/current.toml"),
            "{}",
            line.text
        );

        // Loading the defaults is a reset of the same live file.
        let reset = LoadedSettings {
            source: PathBuf::from("app/user_settings/defaults.toml"),
            defaults: true,
        };
        let line = loaded_line(&reset, Some(current));
        assert!(
            line.text.starts_with("settings reset to the defaults of "),
            "{}",
            line.text
        );
        assert!(
            line.text
                .ends_with("changes are saved to app/user_settings/current.toml"),
            "{}",
            line.text
        );
    }

    #[test]
    fn a_successful_line_echoes_its_input_and_prints_the_output() {
        let registry = CommandRegistry::default();
        let (lines, _) = run_line(&registry, "echo hi", &context(&registry));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[0].text, "echo hi");
        assert_eq!(lines[1].kind, LogKind::Output);
        assert_eq!(lines[1].text, "hi");
    }

    #[test]
    fn an_unknown_command_prints_one_error_line() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "nope", &context(&registry));
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(lines[1].text.contains("unknown command"));
        assert!(effects.is_empty());
    }

    #[test]
    fn a_blank_line_does_nothing() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "   ", &context(&registry));
        assert!(lines.is_empty());
        assert!(effects.is_empty());
    }

    #[test]
    fn failing_commands_apply_no_effects() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "console dock sideways", &context(&registry));
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(effects.is_empty());
    }

    #[test]
    fn a_line_the_tokenizer_rejects_prints_a_parse_error() {
        let registry = CommandRegistry::default();
        let (lines, effects) = run_line(&registry, "echo \"open", &context(&registry));
        assert_eq!(lines[1].kind, LogKind::Error);
        assert!(lines[1].text.contains("unterminated"));
        assert!(effects.is_empty());
    }

    #[test]
    fn changing_the_size_reaches_the_console_panel() {
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(&registry, "console size 300", &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Console(layout)] if layout.size == 300.0
        ));
    }

    #[test]
    fn the_log_drops_the_oldest_lines_beyond_its_capacity() {
        let mut log = CommandLog::default();
        for index in 0..LOG_CAPACITY + 10 {
            log.push(LogLine::new(LogKind::Output, index.to_string()));
        }
        assert_eq!(log.lines().len(), LOG_CAPACITY);
        assert_eq!(log.lines().next().unwrap().text, "10");
    }

    #[test]
    fn the_log_can_be_cleared_and_greeted() {
        let mut log = CommandLog::default();
        log.welcome();
        assert_eq!(log.lines().len(), 1);
        assert_eq!(log.lines().next().unwrap().kind, LogKind::Info);

        log.clear();
        assert_eq!(log.lines().len(), 0);
    }

    #[test]
    fn prefixes_mark_input_and_errors() {
        assert_eq!(LogKind::Input.prefix(), "> ");
        assert_eq!(LogKind::Error.prefix(), "! ");
        assert_eq!(LogKind::Output.prefix(), "");
        assert_eq!(LogKind::Info.prefix(), "");
    }

    #[test]
    fn color_commands_reproduce_the_current_colors() {
        let [
            background,
            frame,
            dialog,
            top,
            intermediate,
            highlighted,
            edge,
            console,
        ] = color_commands(GuiColors::default());
        assert_eq!(
            background,
            "colors set background gradient #5B9EE8 #999B9F vertical"
        );
        assert_eq!(frame, "colors set frame #181818");
        assert_eq!(dialog, "colors set dialog #303030");
        assert_eq!(top, "colors set top #242424");
        assert_eq!(intermediate, "colors set intermediate #363636");
        assert_eq!(highlighted, "colors set highlighted #656565");
        assert_eq!(edge, "colors set edge #CCCCCC");
        assert_eq!(console, "colors set console #121214 #7FEB80");

        // ... and running them again reproduces the same colors.
        let registry = CommandRegistry::default();
        for line in color_commands(GuiColors::default()) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Colors(_)]),
                "`{line}` did not set a color"
            );
        }
    }

    #[test]
    fn font_commands_reproduce_the_current_sizes() {
        assert_eq!(
            font_commands(FontSettings::default()),
            ["font menu size 13", "font console size 13"]
        );

        // ... and running them again applies the same sizes.
        let registry = CommandRegistry::default();
        let fonts = FontSettings {
            menu: 18.0,
            console: 9.0,
        };
        let [menu, console] = font_commands(fonts);
        let (_, effects) = run_line(&registry, &menu, &context(&registry));
        assert!(matches!(effects.as_slice(), [Effect::Fonts(applied)] if applied.menu() == 18.0));
        let (_, effects) = run_line(&registry, &console, &context(&registry));
        assert!(matches!(effects.as_slice(), [Effect::Fonts(applied)] if applied.console() == 9.0));
    }

    #[test]
    fn menu_commands_reproduce_the_current_appearance() {
        assert_eq!(
            menu_commands(MenuSettings::default()),
            [
                "menu background #1B1B1FD9",
                "menu text #EBEBEB",
                "menu font size 13"
            ]
        );

        // Out-of-range values are echoed clamped, like `font` does; the colour carries its own
        // alpha factor.
        let clamped = MenuSettings {
            background: bevy_egui::egui::Color32::from_rgb(0x10, 0x20, 0x30),
            text: bevy_egui::egui::Color32::from_rgb(0xF0, 0xE0, 0xD0),
            font_size: 99.0,
        };
        assert_eq!(
            menu_commands(clamped),
            [
                "menu background #102030",
                "menu text #F0E0D0",
                "menu font size 32"
            ]
        );

        // ... and running the lines again applies the same appearance.
        let registry = CommandRegistry::default();
        for line in menu_commands(MenuSettings {
            background: bevy_egui::egui::Color32::from_rgba_unmultiplied(1, 2, 3, 0x80),
            text: bevy_egui::egui::Color32::from_rgb(4, 5, 6),
            font_size: 18.0,
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Menu(_)]),
                "`{line}` did not set the menu appearance"
            );
        }
    }

    #[test]
    fn language_command_reproduces_the_current_language() {
        assert_eq!(language_command(Language::English), "language en");
        assert_eq!(language_command(Language::French), "language fr");

        // ... and running it again applies the same language.
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &language_command(Language::French),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Language(Language::French)]
        ));
    }

    #[test]
    fn navigation_command_reproduces_the_current_style() {
        assert_eq!(
            navigation_command(NavigationStyle::Viewer),
            "view navigation viewer"
        );
        assert_eq!(
            navigation_command(NavigationStyle::Blender),
            "view navigation blender"
        );

        // ... and running it again applies the same style.
        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &navigation_command(NavigationStyle::Maya),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Navigation(NavigationStyle::Maya)]
        ));
    }

    #[test]
    fn gizmo_commands_reproduce_the_current_placement() {
        assert_eq!(
            gizmo_commands(GizmoSettings::default()),
            ["gizmo corner top-right", "gizmo size 96"]
        );

        // Out-of-range sizes are echoed clamped, like `font` does.
        assert_eq!(
            gizmo_commands(GizmoSettings {
                corner: crate::app::settings::GizmoCorner::BottomLeft,
                size: 1000.0,
            }),
            ["gizmo corner bottom-left", "gizmo size 240"]
        );

        // ... and running them again applies the same placement.
        let registry = CommandRegistry::default();
        let [corner, size] = gizmo_commands(GizmoSettings {
            corner: crate::app::settings::GizmoCorner::TopLeft,
            size: 120.0,
        });
        let (_, effects) = run_line(&registry, &corner, &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Gizmo(settings)] if settings.corner == crate::app::settings::GizmoCorner::TopLeft
        ));
        let (_, effects) = run_line(&registry, &size, &context(&registry));
        assert!(matches!(
            effects.as_slice(),
            [Effect::Gizmo(settings)] if settings.size() == 120.0
        ));
    }

    #[test]
    fn nodes_commands_reproduce_the_markers_and_both_rings() {
        assert_eq!(
            nodes_commands(NodeDisplay::default()),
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

        // A size finer than the field offers is echoed at the resolution it stores, and
        // an out-of-range one is echoed clamped - the line always reproduces the value.
        let display = |size: f32, color: bevy_egui::egui::Color32| NodeDisplay {
            size,
            color,
            ..NodeDisplay::default()
        };
        let fine = nodes_commands(display(
            3.333,
            bevy_egui::egui::Color32::from_rgb(0x12, 0xAB, 0xEF),
        ));
        assert_eq!(&fine[..2], ["nodes size 3.3", "nodes color #12ABEF"]);
        let clamped = nodes_commands(display(
            40.0,
            bevy_egui::egui::Color32::from_rgb(0, 0xFF, 0),
        ));
        assert_eq!(&clamped[..2], ["nodes size 10", "nodes color #00FF00"]);

        // ... and replaying the seven lines rebuilds the same display from the defaults.
        let registry = CommandRegistry::default();
        let expected = display(2.5, bevy_egui::egui::Color32::from_rgb(0x11, 0x22, 0x33));
        let mut replay = NodeDisplay::default();
        for line in nodes_commands(expected) {
            let context = CommandContext {
                nodes: replay,
                ..context(&registry)
            };
            let (_, effects) = run_line(&registry, &line, &context);
            let [Effect::Nodes(next)] = effects.as_slice() else {
                panic!("`{line}` does not restore the node display");
            };
            replay = *next;
        }
        assert_eq!(replay, expected);
    }

    #[test]
    fn cursor_commands_reproduce_the_crosshair_its_text_and_its_plates() {
        assert_eq!(
            cursor_commands(CursorDisplay::default()),
            [
                "cursor size 24",
                "cursor color #FFFFFF",
                "cursor text size 13",
                "cursor text color #FFFFFF",
                "cursor field color #00FF00BF",
                "cursor locked color #FF0000BF",
            ]
        );

        // A size finer than the field offers is echoed at the resolution it stores, and an
        // out-of-range one is echoed clamped - the line always reproduces the value.
        let display = |size: f32, text_size: f32| CursorDisplay {
            size,
            text_size,
            ..CursorDisplay::default()
        };
        assert_eq!(
            &cursor_commands(display(3.333, 1.0))[..2],
            ["cursor size 6", "cursor color #FFFFFF"]
        );
        assert_eq!(
            &cursor_commands(display(999.0, 30.25))[2..4],
            ["cursor text size 30.3", "cursor text color #FFFFFF"]
        );
        // Each plate colour carries its own alpha factor.
        let translucent = CursorDisplay {
            field_color: bevy_egui::egui::Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x80),
            ..CursorDisplay::default()
        };
        assert_eq!(
            cursor_commands(translucent)[4],
            "cursor field color #10203080",
            "the plate colour is not the one the field shows"
        );

        // ... and replaying the six lines rebuilds the same crosshair from the defaults.
        let registry = CommandRegistry::default();
        let expected = CursorDisplay {
            size: 40.0,
            color: bevy_egui::egui::Color32::from_rgb(0x11, 0x22, 0x33),
            text_size: 18.0,
            text_color: bevy_egui::egui::Color32::from_rgb(0x44, 0x55, 0x66),
            field_color: bevy_egui::egui::Color32::from_rgb(0x77, 0x88, 0x99),
            locked_color: bevy_egui::egui::Color32::from_rgb(0xAA, 0xBB, 0xCC),
        };
        let mut replay = CursorDisplay::default();
        for line in cursor_commands(expected) {
            let context = CommandContext {
                cursor: replay,
                ..context(&registry)
            };
            let (_, effects) = run_line(&registry, &line, &context);
            let [Effect::Cursor(next)] = effects.as_slice() else {
                panic!("`{line}` does not restore the creation crosshair");
            };
            replay = *next;
        }
        assert_eq!(replay, expected);
    }

    #[test]
    fn selection_window_commands_reproduce_its_two_modes() {
        assert_eq!(
            selection_window_commands(SelectionWindowDisplay::default()),
            [
                "select window crossing color #90EE90",
                "select window crossing fill #91F09133",
                "select window window color #ADD8E6",
                "select window window fill #AFD7E633",
            ]
        );

        // Replaying the four lines rebuilds the same box from the defaults.
        let registry = CommandRegistry::default();
        let expected = SelectionWindowDisplay {
            crossing_color: bevy_egui::egui::Color32::from_rgb(0x00, 0xFF, 0x00),
            crossing_fill: bevy_egui::egui::Color32::from_rgba_unmultiplied(0x00, 0xFF, 0x00, 0x40),
            window_color: bevy_egui::egui::Color32::from_rgb(0x10, 0x20, 0x30),
            window_fill: bevy_egui::egui::Color32::from_rgba_unmultiplied(0x10, 0x20, 0x30, 0x20),
        };
        let mut replay = SelectionWindowDisplay::default();
        for line in selection_window_commands(expected) {
            let context = CommandContext {
                selection_window: replay,
                ..context(&registry)
            };
            let (_, effects) = run_line(&registry, &line, &context);
            let [Effect::SelectionWindow(next)] = effects.as_slice() else {
                panic!("`{line}` does not restore the selection window");
            };
            replay = *next;
        }
        assert_eq!(replay, expected);
    }

    #[test]
    fn grid_commands_reproduce_the_current_settings() {
        assert_eq!(
            grid_commands(GridSettings::default()),
            [
                "grid show",
                "grid scale 1",
                "grid subdivision 10",
                "grid fade 200",
                "grid color minor #64646459",
                "grid color major #5A5A5A99",
            ]
        );

        // The axis lines are fixed red/green: no command can recolour them.
        for line in grid_commands(GridSettings::default()) {
            assert!(
                !line.contains("axis"),
                "`{line}` offers an axis colour, which must stay fixed"
            );
        }

        // A hidden grid is echoed as `grid hide`, and out-of-range numbers are
        // clamped, like `font` and `gizmo` do.
        let hidden = GridSettings {
            visible: false,
            scale: 0.0,
            subdivision: 1000,
            fade: 0.0,
            ..GridSettings::default()
        };
        let lines = grid_commands(hidden);
        assert_eq!(lines[0], "grid hide");
        assert_eq!(lines[1], "grid scale 0.001");
        assert_eq!(lines[2], "grid subdivision 100");
        assert_eq!(lines[3], "grid fade 5");

        // ... and running every line again applies the same grid.
        let registry = CommandRegistry::default();
        for line in grid_commands(GridSettings {
            visible: true,
            scale: 2.5,
            subdivision: 4,
            fade: 60.0,
            colors: crate::app::settings::GridColors {
                minor: bevy_egui::egui::Color32::from_rgb(1, 2, 3),
                ..crate::app::settings::GridColors::default()
            },
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Grid(_)]),
                "`{line}` did not set the grid"
            );
        }
    }

    #[test]
    fn snap_commands_reproduce_the_current_modes() {
        // Every mode is switched off to start with, and the radius is the default one.
        assert_eq!(
            snap_commands(SnapSettings::default()),
            [
                "snap grid off",
                "snap node off",
                "snap node radius 12",
                "snap middle off",
                "snap beam off",
                "snap tangent off",
                "snap ortho off"
            ],
            "the snapping modes and the ortho lock start switched off"
        );
        let moved = SnapSettings {
            grid: true,
            node: true,
            middle: true,
            beam: true,
            tangent: true,
            ortho: true,
            radius: 24.0,
        };
        assert_eq!(
            snap_commands(moved),
            [
                "snap grid on",
                "snap node on",
                "snap node radius 24",
                "snap middle on",
                "snap beam on",
                "snap tangent on",
                "snap ortho on"
            ]
        );
        // An out-of-range radius is echoed clamped, like every other number.
        let skewed = SnapSettings {
            radius: 999.0,
            ..SnapSettings::default()
        };
        assert_eq!(snap_commands(skewed)[2], "snap node radius 60");

        // ... and running every line again applies the same modes.
        let registry = CommandRegistry::default();
        for line in snap_commands(moved) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Snap(_)]),
                "`{line}` did not set the snapping mode"
            );
        }
    }

    /// A selection holding `nodes` nodes and `beams` beams, focused on `focus`.
    fn selection_of(nodes: usize, beams: usize, focus: Focus) -> Selection {
        let mut selection = Selection::default();
        selection.replace(
            (1..=nodes as u64).map(NodeId::new).collect(),
            (1..=beams as u64).map(BeamId::new).collect(),
        );
        selection.set_focus(focus);
        selection
    }

    #[test]
    fn the_open_tab_follows_the_last_kind_picked() {
        let nodes_only = selection_of(1, 0, Focus::Node);
        let beams_only = selection_of(0, 1, Focus::Beam);

        // The properties panel holds the two sheets as its tabs, so a pick opens the tab of
        // the kind it names ...
        assert_eq!(
            sheet_for(Focus::Node, &beams_only, true),
            Some(PropertiesTab::Beams)
        );
        assert_eq!(
            sheet_for(Focus::Beam, &nodes_only, true),
            Some(PropertiesTab::Nodes)
        );

        // ... and a panel the user put down is never popped open by a click.
        assert_eq!(sheet_for(Focus::Node, &beams_only, false), None);
        assert_eq!(sheet_for(Focus::Beam, &nodes_only, false), None);

        // Picking the same kind again leaves the open tab where it is ...
        assert_eq!(sheet_for(Focus::Node, &nodes_only, true), None);
        // ... and so does an empty selection.
        assert_eq!(sheet_for(Focus::Node, &Selection::default(), true), None);
    }

    #[test]
    fn sidebar_commands_reproduce_the_current_bar() {
        assert_eq!(
            sidebar_commands(SidebarLayout::default()),
            [
                "sidebar show",
                "sidebar dock right",
                "sidebar tab geometry",
                "sidebar width 280",
            ]
        );

        // A hidden bar on the other edge, showing another tab, with an
        // out-of-range width: echoed clamped, like `grid` does.
        assert_eq!(
            sidebar_commands(SidebarLayout {
                visible: false,
                side: SidebarSide::Right,
                tab: SidebarTab::Loads,
                width: 5000.0,
            }),
            [
                "sidebar hide",
                "sidebar dock right",
                "sidebar tab loads",
                "sidebar width 640",
            ]
        );

        // ... and running every line again applies the same bar.
        let registry = CommandRegistry::default();
        for line in sidebar_commands(SidebarLayout {
            visible: true,
            side: SidebarSide::Right,
            tab: SidebarTab::Supports,
            width: 320.0,
        }) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Sidebar(_)]),
                "`{line}` did not set the tool bar"
            );
        }
    }

    #[test]
    fn a_tab_icon_queues_the_line_the_user_could_type() {
        for tab in SidebarTab::ALL {
            let line = sidebar_tab_command(tab);
            assert_eq!(line, format!("sidebar tab {}", tab.name()));
            // The line really selects that tab through the registry.
            let registry = CommandRegistry::default();
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(
                    effects.as_slice(),
                    [Effect::Sidebar(layout)] if layout.tab == tab && layout.visible
                ),
                "`{line}` did not select {tab:?}"
            );
        }
    }

    #[test]
    fn unit_commands_reproduce_the_current_units() {
        assert_eq!(
            unit_commands(UnitSettings::default()),
            ["units length m", "units angle deg", "units force kN",]
        );

        // ... and running every line again applies the same units.
        let registry = CommandRegistry::default();
        let units = UnitSettings {
            length: crate::app::settings::LengthUnit::Millimeter,
            angle: crate::app::settings::AngleUnit::Degree,
            force: crate::app::settings::ForceUnit::DecaNewton,
        };
        for line in unit_commands(units) {
            let (_, effects) = run_line(&registry, &line, &context(&registry));
            assert!(
                matches!(effects.as_slice(), [Effect::Units(_)]),
                "`{line}` did not set the units"
            );
        }
    }

    #[test]
    fn projection_command_reproduces_the_current_mode() {
        assert_eq!(
            projection_command(ViewProjection::Perspective),
            "view projection perspective"
        );
        assert_eq!(
            projection_command(ViewProjection::Parallel),
            "view projection parallel"
        );

        let registry = CommandRegistry::default();
        let (_, effects) = run_line(
            &registry,
            &projection_command(ViewProjection::Parallel),
            &context(&registry),
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::Projection(ViewProjection::Parallel)]
        ));
    }

    /// Applies the model effect of `line` the way the dispatcher does.
    ///
    /// Returns the model, the history and the lines the dispatcher would have
    /// printed, so a test can check the log without building the whole app.
    fn dispatch_model(line: &str, model: &mut Model, history: &mut History) -> Vec<LogLine> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            model,
            ..context(&registry)
        };
        let (_, effects) = run_line(&registry, line, &context);
        let mut lines = Vec::new();
        for effect in effects {
            match effect {
                Effect::Model { edit, label } => {
                    apply_model_edit(
                        model,
                        history,
                        edit,
                        label,
                        &mut lines,
                        UnitSettings::default().length,
                    );
                }
                other => panic!("`{line}` produced {other:?}"),
            }
        }
        lines
    }

    #[test]
    fn a_model_line_changes_the_model_and_is_recorded_once() {
        let mut model = Model::default();
        let mut history = History::default();

        dispatch_model("model node add 1 2 0", &mut model, &mut history);
        assert_eq!(model.nodes().count(), 1);
        let node = model.node(crate::model::NodeId::new(1)).expect("node 1");
        assert_eq!(node.position, bevy::math::DVec3::new(1.0, 2.0, 0.0));

        // The recorded change is the one `undo` reverts - and it reverts exactly one.
        let entry = history.take_undo().expect("the change was not recorded");
        assert_eq!(entry.label, "node 1 added at (1, 2, 0)");
        assert_eq!(history.take_undo(), None);
    }

    #[test]
    fn undo_and_redo_step_back_and_forth_through_the_model() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        let mut history = History::default();
        dispatch_model("model node add 1 2 0", &mut model, &mut history);
        dispatch_model("model node add 3 0 0", &mut model, &mut history);
        assert_eq!(model.nodes().count(), 2);

        // undo: the second node goes away and the log says what was reverted.
        let mut lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(model.nodes().count(), 1);
        assert_eq!(lines[0].text, "undid node 2 added at (3, 0, 0)");
        assert_eq!(lines[0].kind, LogKind::Output);

        // undo again: back to the empty model.
        let mut lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut lines);
        assert!(model.is_empty());
        assert_eq!(lines[0].text, "undid node 1 added at (1, 2, 0)");

        // Nothing left to revert: the documented line, no change.
        let mut lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut lines);
        assert!(model.is_empty());
        assert_eq!(lines[0].text, NOTHING_TO_UNDO);

        // redo replays the two additions in order.
        let mut lines = Vec::new();
        apply_redo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(model.nodes().count(), 1);
        assert_eq!(lines[0].text, "redid node 1 added at (1, 2, 0)");
        let mut lines = Vec::new();
        apply_redo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(model.nodes().count(), 2);
        assert_eq!(lines[0].text, "redid node 2 added at (3, 0, 0)");

        let mut lines = Vec::new();
        apply_redo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(lines[0].text, NOTHING_TO_REDO);
    }

    #[test]
    fn a_deletion_is_undone_with_exactly_the_node_that_was_removed() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        let mut history = History::default();
        dispatch_model("model node add 1 2 0", &mut model, &mut history);
        let before = model.node(crate::model::NodeId::new(1)).cloned();

        dispatch_model("model node delete 1", &mut model, &mut history);
        assert!(model.is_empty());

        let mut lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(model.node(crate::model::NodeId::new(1)).cloned(), before);
    }

    /// Applies the model effect of `line` against `selection`, the way the dispatcher does.
    ///
    /// The lines are returned verbatim - the echoed input, what the handler printed and what the
    /// dispatcher added - so a failing test reads what the command said.
    fn dispatch_model_with_selection(
        line: &str,
        model: &mut Model,
        history: &mut History,
        selection: Selection,
    ) -> Vec<LogLine> {
        let registry = CommandRegistry::default();
        let context = CommandContext {
            model,
            selection,
            ..context(&registry)
        };
        let (mut lines, effects) = run_line(&registry, line, &context);
        for effect in effects {
            match effect {
                Effect::Model { edit, label } => {
                    apply_model_edit(
                        model,
                        history,
                        edit,
                        label,
                        &mut lines,
                        UnitSettings::default().length,
                    );
                }
                other => panic!("`{line}` produced {other:?}"),
            }
        }
        lines
    }

    #[test]
    fn the_graphical_move_is_one_change_the_history_takes_back() {
        let mut model = Model::default();
        let mut history = History::default();
        dispatch_model("model node add 0 0 0", &mut model, &mut history);
        dispatch_model("model node add 2 0 0", &mut model, &mut history);
        dispatch_model("model beam add 1 2", &mut model, &mut history);

        // The very line the move block queues: node 2 onto node 1, which merges the two and takes
        // the member between them with it.
        let mut selection = Selection::default();
        selection.replace(
            [crate::model::NodeId::new(2)].into_iter().collect(),
            Default::default(),
        );
        let lines = dispatch_model_with_selection(
            "model node move by -2 0 0",
            &mut model,
            &mut history,
            selection,
        );
        let printed: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert!(
            printed.contains(&"node 2 moved by (-2, 0, 0)"),
            "{printed:?}"
        );
        assert!(
            model.node(crate::model::NodeId::new(2)).is_none(),
            "the move landed on node 1 and merged them"
        );

        // One undo takes the whole gesture back - the move, the merge and the member with it - and
        // one redo replays it, so a move is exactly one entry on both stacks.
        let mut view = SectionView::default();
        let mut lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(lines[0].text, "undid node 2 moved by (-2, 0, 0)");
        assert_eq!(
            model
                .node(crate::model::NodeId::new(2))
                .expect("node 2 is back")
                .position,
            bevy::math::DVec3::new(2.0, 0.0, 0.0)
        );
        assert_eq!(model.nodes().count(), 2, "the merged node is back");
        assert!(
            model.beam(crate::model::BeamId::new(1)).is_some(),
            "the member is back"
        );

        let mut lines = Vec::new();
        apply_redo(&mut model, &mut view, &mut history, &mut lines);
        assert_eq!(lines[0].text, "redid node 2 moved by (-2, 0, 0)");
        assert!(model.node(crate::model::NodeId::new(2)).is_none());
    }

    #[test]
    fn a_member_that_makes_two_members_cross_is_cleaned_in_the_same_change() {
        let mut model = Model::default();
        let mut history = History::default();
        // Two members that cross at the origin - the second one created by a command, which is
        // exactly when the cleaner has to act.
        for line in [
            "model node add 0 -1 0",
            "model node add 0 1 0",
            "model beam add 1 2",
            "model node add -1 0 0",
            "model node add 1 0 0",
        ] {
            dispatch_model(line, &mut model, &mut history);
        }

        let lines = dispatch_model("model beam add 3 4", &mut model, &mut history);
        let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert!(
            texts.contains(&"beams 1 and 2 cross: node 5 added at (0, 0, 0)"),
            "{texts:?}"
        );
        // The crossing was repaired by the very change that created the member: both members are
        // cut at the new node, so neither of the two originals is left.
        assert!(model.beam(crate::model::BeamId::new(1)).is_none());
        assert!(model.beam(crate::model::BeamId::new(2)).is_none());
        assert!(model.node(crate::model::NodeId::new(5)).is_some());
        assert_eq!(model.beams().count(), 4);

        // One undo takes the member, the crossing's node and the four halves back together.
        let mut view = SectionView::default();
        let mut undo_lines = Vec::new();
        apply_undo(&mut model, &mut view, &mut history, &mut undo_lines);
        assert_eq!(
            undo_lines[0].text,
            "undid beam 2 added between node 3 and node 4 in group 1"
        );
        assert!(model.beam(crate::model::BeamId::new(1)).is_some());
        assert!(model.beam(crate::model::BeamId::new(2)).is_none());
        assert!(model.node(crate::model::NodeId::new(5)).is_none());
        assert_eq!(model.beams().count(), 1);
    }

    #[test]
    fn a_view_command_changes_nothing_on_the_history() {
        let mut model = Model::default();
        let mut history = History::default();
        let registry = CommandRegistry::default();
        let context = CommandContext {
            model: &model,
            ..context(&registry)
        };
        let (_, effects) = run_line(&registry, "console hide", &context);
        assert!(matches!(effects.as_slice(), [Effect::Console(_)]));

        // None of the effects the dispatcher saw was a model change, so the history
        // is still empty.
        for effect in effects {
            if let Effect::Model { edit, label } = effect {
                apply_model_edit(
                    &mut model,
                    &mut history,
                    edit,
                    label,
                    &mut Vec::new(),
                    UnitSettings::default().length,
                );
            }
        }
        assert_eq!(history.take_undo(), None);
        assert!(model.is_empty());
    }

    #[test]
    fn every_section_method_is_one_command_line() {
        let commands: Vec<String> = SectionMethod::ALL
            .iter()
            .map(|method| method.command())
            .collect();
        assert_eq!(
            commands,
            [
                "section dialog",
                "section variable",
                "section library",
                "section user",
                "section custom"
            ]
        );
        // No two methods queue the same line.
        for command in &commands {
            assert_eq!(
                commands.iter().filter(|other| *other == command).count(),
                1,
                "{command}"
            );
        }
    }

    /// The command context a section-editor command sees, read from `view` the way the
    /// dispatcher reads its `SectionSnapshot`.
    fn draft_context<'a>(
        registry: &'a CommandRegistry,
        model: &'a Model,
        view: &SectionView,
        front: bool,
    ) -> CommandContext<'a> {
        CommandContext {
            model,
            section: SectionSnapshot {
                open: view.has_draft(),
                name: view.title().map(str::to_owned),
                source: view.source(),
                unsaved: view.unsaved(),
                points: view.point_count(),
                lines: view.line_count(),
                circles: view.circle_count(),
                arcs: view.arc_lines(),
                selection: view.selection().clone(),
                moved: view.moved_points(),
                front,
                tool: view.armed(),
                circle_method: view.circle_method(),
                arc_method: view.arc_method(),
                fillet_method: view.fillet_method(),
                axes: view.axes_shown(),
                construction_lines: view.construction_lines(),
                construction_circles: view.construction_circles(),
                mesh: view.tessellation().is_some(),
                mesh_shown: view.mesh_shown(),
                mesh_method: view.mesh_method(),
                mesh_size: view.mesh_size(),
                density_armed: view.densifying(),
                centroid: view
                    .report()
                    .and_then(|report| report.measurements)
                    .map(|measurements| measurements.centroid()),
            },
            section_close: view.closing_line(),
            ..context(registry)
        }
    }

    /// Runs `line` the way the dispatcher does for the section draft: the effects that edit the
    /// draft go through `record_draft_change` with the printed line as the history label.
    /// Answers the lines the command printed.
    fn dispatch_section(
        line: &str,
        view: &mut SectionView,
        history: &mut History,
        model: &Model,
        front: bool,
    ) -> Vec<LogLine> {
        let registry = CommandRegistry::default();
        let context = draft_context(&registry, model, view, front);
        let (mut lines, effects) = run_line(&registry, line, &context);
        let label = printed_label(&lines, line);
        for effect in effects {
            apply_section_effect(effect, view, history, &label, &mut lines);
        }
        lines
    }

    #[test]
    fn section_zoom_all_fits_the_view_and_prints_the_zoom() {
        let model = Model::default();
        let mut view = SectionView::default();
        let mut history = History::default();
        view.open("Bar".to_owned());
        view.pane = crate::ui::tiles::PaneSlot::At(bevy_egui::egui::Rect::from_center_size(
            bevy_egui::egui::pos2(300.0, 200.0),
            bevy_egui::egui::vec2(400.0, 300.0),
        ));
        // A 100 x 50 mm rectangle from the origin.
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 50",
            "section line 100 50 0 50",
            "section line 0 50 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        // It is a view action: a history of its own stays empty and the draft is untouched.
        let mut zoom_history = History::default();
        let lines = dispatch_section(
            "section zoom all",
            &mut view,
            &mut zoom_history,
            &model,
            true,
        );
        let output: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        // 400 * (1 - 2 * 0.08) points for 100 mm, centred on the box's middle.
        assert!(
            output
                .iter()
                .any(|text| text.starts_with("fitted the section view - zoom 3.36 pt/mm")),
            "{output:?}"
        );
        assert!(
            output
                .iter()
                .any(|text| text.ends_with("centred on (50, 25)")),
            "{output:?}"
        );
        assert_eq!(zoom_history.take_undo(), None);
        assert_eq!(view.line_count(), 4);

        // A pane hidden behind the 3D view has no size to fit into.
        view.pane = crate::ui::tiles::PaneSlot::Hidden;
        let lines = dispatch_section("section zoom all", &mut view, &mut history, &model, true);
        assert!(
            lines
                .iter()
                .any(|line| line.text.contains("the section view is not shown")),
            "{:?}",
            lines.iter().map(|line| &line.text).collect::<Vec<_>>()
        );
    }

    /// Applies one effect of the section editor the way `dispatch_commands` does: a draft edit
    /// is recorded on the undo history, a read-out is printed, and a view effect only changes
    /// the editor.
    fn apply_section_effect(
        effect: Effect,
        view: &mut SectionView,
        history: &mut History,
        label: &str,
        lines: &mut Vec<LogLine>,
    ) {
        match effect {
            Effect::SectionLine { start, end } => {
                let splits =
                    record_draft_change(view, history, label, |view| view.push_line(start, end));
                lines.extend(split_lines(&splits));
            }
            Effect::SectionClose { start, end } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.close_contour(start, end)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionPoint { at } => {
                let splits = record_draft_change(view, history, label, |view| view.push_point(at));
                lines.extend(split_lines(&splits));
            }
            Effect::SectionCircle { center, radius } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.push_circle(center, radius)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionRadiusEdit(target) => {
                if let Err(error) = view.arm_radius(target) {
                    lines.push(LogLine::new(LogKind::Error, error.to_string()));
                }
            }
            Effect::SectionRadiusOff => {
                view.clear_radius();
            }
            Effect::SectionRadius { target, radius } => {
                match record_draft_change(view, history, label, |view| {
                    view.set_radius(target, radius)
                }) {
                    Ok(splits) => lines.extend(split_lines(&splits)),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionSelect {
                points,
                lines: picked,
                circles,
            } => {
                view.set_selection(points, picked, circles);
            }
            Effect::SectionConstruction {
                lines: picked_lines,
                circles: picked_circles,
                construction,
            } => {
                record_draft_change(view, history, label, |view| {
                    view.set_construction(&picked_lines, &picked_circles, construction)
                });
            }
            Effect::SectionConstructionSelect(action) => view.arm_construction(action),
            Effect::SectionConstructionCancel => {
                view.cancel_construction();
            }
            Effect::SectionMove { points, by } => {
                let splits =
                    record_draft_change(view, history, label, |view| view.move_points(&points, by));
                lines.extend(split_lines(&splits));
            }
            Effect::SectionArm(modifier) => view.arm_modifier(modifier),
            Effect::SectionModifierOff(modifier) => {
                view.cancel_modifier(modifier);
            }
            Effect::SectionRotate {
                points,
                about,
                angle,
            } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.rotate_points(&points, about, angle)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionScale {
                points,
                about,
                factor,
            } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.scale_points(&points, about, factor)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionSymmetry {
                points,
                lines: picked,
                axis,
            } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.mirror_points(&points, &picked, axis)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionCopy {
                points,
                lines: picked,
                by,
            } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.copy_points(&points, &picked, by)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionOffset {
                points,
                lines: picked,
                distance,
            } => match record_draft_change(view, history, label, |view| {
                view.offset_points(&points, &picked, distance)
            }) {
                Ok(splits) => lines.extend(split_lines(&splits)),
                Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
            },
            Effect::SectionArcHandle { line, handle, at } => {
                match record_draft_change(view, history, label, |view| {
                    view.set_arc_handle(line, handle, at)
                }) {
                    Ok(splits) => lines.extend(split_lines(&splits)),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionArcAdd { start, end, arc } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.push_arc(start, end, arc)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionRectangle { first, second } => {
                let splits = record_draft_change(view, history, label, |view| {
                    view.push_rectangle(first, second)
                });
                lines.extend(split_lines(&splits));
            }
            Effect::SectionCenter => {
                let moved =
                    record_draft_change(view, history, label, |view| view.center_on_centroid());
                match moved {
                    Some(by) => lines.push(LogLine::new(
                        LogKind::Output,
                        format!(
                            "centred on its centroid - moved by ({}, {})",
                            format_length(SECTION_UNIT, by.x),
                            format_length(SECTION_UNIT, by.y)
                        ),
                    )),
                    None => lines.push(LogLine::new(
                        LogKind::Output,
                        "the section is already centred on its centroid".to_owned(),
                    )),
                }
            }
            Effect::SectionRemove {
                points,
                lines: removed,
                circles,
            } => {
                record_draft_change(view, history, label, |view| {
                    view.remove(&points, &removed, &circles)
                });
            }
            Effect::SectionFillet {
                method,
                first,
                second,
                size,
            } => {
                let rounded = record_draft_change(view, history, label, |view| {
                    view.round_corner(first, second, size, method)
                });
                match rounded {
                    Ok(splits) => lines.extend(split_lines(&splits)),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionTool(tool) => view.set_tool(tool),
            Effect::SectionCircleMethod(method) => view.set_circle_method(method),
            Effect::SectionArcMethod(method) => view.set_arc_method(method),
            Effect::SectionFilletMethod(method) => view.set_fillet_method(method),
            Effect::SectionAxes(on) => view.set_axes(on),
            Effect::SectionZoomAll => report_zoom_all(view.zoom_all(), lines),
            Effect::SectionMeshSize(size) => {
                let meshed =
                    record_draft_change(view, history, label, |view| view.set_mesh_size(size));
                match meshed {
                    Ok(Some(summary)) => {
                        lines.push(LogLine::new(LogKind::Output, summary.text()));
                    }
                    Ok(None) => {}
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionMeshGenerate => match view.generate_mesh() {
                Ok(summary) => lines.push(LogLine::new(LogKind::Output, summary.text())),
                Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
            },
            Effect::SectionMeshShow(on) => view.set_mesh_shown(on),
            Effect::SectionMeshRefineNode { at, size } => {
                let refined = record_draft_change(view, history, label, |view| {
                    view.refine_mesh_node(at, size)
                });
                match refined {
                    Ok(summary) => lines.push(LogLine::new(LogKind::Output, summary.text())),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionMeshAddNode { at, size } => {
                let added =
                    record_draft_change(view, history, label, |view| view.add_mesh_node(at, size));
                match added {
                    Ok(summary) => lines.push(LogLine::new(LogKind::Output, summary.text())),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionMeshRemoveNode { at } => {
                let removed =
                    record_draft_change(view, history, label, |view| view.remove_mesh_node(at));
                match removed {
                    Ok(summary) => lines.push(LogLine::new(LogKind::Output, summary.text())),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionMeshDensitySelect => view.arm_density_selection(),
            Effect::SectionMeshDensityFactor => view.arm_density_factor(),
            Effect::SectionMeshDensityOff => {
                view.cancel_density();
            }
            Effect::SectionMeshDensity { factor, distance } => {
                let densified = record_draft_change(view, history, label, |view| {
                    view.densify_selection(factor, distance)
                });
                match densified {
                    Ok(summary) => lines.push(LogLine::new(LogKind::Output, summary.text())),
                    Err(error) => lines.push(LogLine::new(LogKind::Error, error.to_string())),
                }
            }
            Effect::SectionDraftName(name) => {
                view.rename_draft(name);
            }
            other => panic!("`{label}` produced {other:?}"),
        }
    }

    #[test]
    fn drawing_in_the_section_view_is_undone_and_redone_line_by_line() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();

        // A 100 mm square drawn as one chain: each line is one command and one undo entry.
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        assert_eq!(view.line_count(), 4);
        let closed = |view: &SectionView| {
            view.report()
                .and_then(|report| report.measurements)
                .is_some()
        };
        assert!(closed(&view), "the square is closed");

        // Undo steps back one line at a time, newest first, echoing the line the command
        // printed; the contour opens with the first line taken back.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section line (0, 100) -> (0, 0) added");
        assert_eq!(view.line_count(), 3);
        assert!(!closed(&view), "an open chain encloses nothing");
        for _ in 0..3 {
            let mut lines = Vec::new();
            assert_eq!(
                apply_undo(&mut model, &mut view, &mut history, &mut lines),
                Undone::Draft
            );
            assert_eq!(lines[0].kind, LogKind::Output);
        }
        assert_eq!(view.line_count(), 0);
        assert_eq!(view.point_count(), 0, "the corners went with the lines");

        // Nothing left to undo in the draft.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Nothing
        );
        assert_eq!(lines[0].text, NOTHING_TO_UNDO);

        // Redo replays the lines in their order.
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "redid section line (0, 0) -> (100, 0) added");
        assert_eq!(view.line_count(), 1);
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(
            lines[0].text,
            "redid section line (100, 0) -> (100, 100) added"
        );
        assert_eq!(view.line_count(), 2);
    }

    #[test]
    fn toggling_construction_is_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }

        // Pick the bottom edge and mark it construction: one entry, the flag is set and the
        // contour is open at its two ends - the picked line is no longer part of it.
        dispatch_section(
            "section select line 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section construction toggle",
            &mut view,
            &mut history,
            &model,
            true,
        );
        // The first line is the command echoed, the second the state it printed.
        assert_eq!(lines[0].text, "section construction toggle");
        assert_eq!(lines[1].text, "section construction on");
        assert_eq!(view.construction_lines(), [true, false, false, false]);
        assert!(view.report().expect("a report").open, "the contour is open");

        // Undoing the toggle puts the edge back into the contour.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(undone[0].text, "undid section construction on");
        assert_eq!(view.construction_lines(), [false, false, false, false]);
        assert!(!view.report().expect("a report").open);
    }

    #[test]
    fn section_construction_parks_in_its_select_items_step_until_enter_confirms() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }

        // Nothing picked: the toggle parks in its select items step - the step is armed, nothing
        // is recorded on the history and the line asks for the items.
        let lines = dispatch_section(
            "section construction toggle",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, "select the lines or circles to toggle");
        assert!(view.selecting_construction());
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            "undid section line (0, 100) -> (0, 0) added"
        );

        // `Esc` queues `section construction cancel`, which puts the step down.
        let lines = dispatch_section(
            "section construction cancel",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, "section construction cancel");
        assert!(!view.selecting_construction());

        // The pick confirmed - `Enter` queues the action's own line again - toggles the edge.
        dispatch_section(
            "section select line 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section construction toggle",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, "section construction on");
        assert_eq!(view.construction_lines(), [true, false, false]);
    }

    #[test]
    fn every_section_draft_edit_is_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }

        // A point of the draft: one entry, and `undo` takes the point back.
        dispatch_section("section point 50 25", &mut view, &mut history, &model, true);
        assert_eq!(view.point_count(), 5);
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section point 50 25");
        assert_eq!(view.point_count(), 4);

        // A move of the pick: the line the canvas drag queues.
        dispatch_section(
            "section select point 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section move by 10 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(
            view.draft().expect("a draft").points()[0],
            DVec2::new(0.01, 0.0)
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid 1 point moved by (10, 0)");
        assert_eq!(view.draft().expect("a draft").points()[0], DVec2::ZERO);

        // `Center on CoG`: the draft slides onto its centroid and `undo` slides it back.
        dispatch_section("section center cog", &mut view, &mut history, &model, true);
        let centered = view
            .report()
            .and_then(|report| report.measurements)
            .expect("the square encloses an area");
        assert!(centered.centroid().length() < 1e-12);
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section center cog");
        assert_eq!(view.draft().expect("a draft").points()[0], DVec2::ZERO);

        // A circle.
        dispatch_section(
            "section circle center 50 50 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.draft().expect("a draft").circles().len(), 1);
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section circle (50, 50) R 10 added");
        assert!(view.draft().expect("a draft").circles().is_empty());

        // A corner of the square rounded off by a fillet.
        dispatch_section(
            "section fillet 1 2 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.line_count(), 5);
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section fillet 1 2 10 added");
        assert_eq!(view.line_count(), 4);

        // `delete` while the editor is in front: the picked line leaves, and `undo` puts it back.
        dispatch_section(
            "section select line 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section("delete", &mut view, &mut history, &model, true);
        assert_eq!(view.line_count(), 3);
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid 1 line removed");
        assert_eq!(view.line_count(), 4);
    }

    #[test]
    fn a_section_move_by_refits_an_arc_end_and_undo_puts_the_circle_back() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        // A circle cut into two arcs by a line through it.
        dispatch_section(
            "section circle center 50 50 30",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section line 0 50 100 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let arcs = |view: &SectionView| -> Vec<usize> {
            view.draft()
                .expect("a draft")
                .lines()
                .iter()
                .enumerate()
                .filter(|(_, line)| line.arc.is_some())
                .map(|(index, _)| index)
                .collect()
        };
        assert_eq!(
            arcs(&view).len(),
            2,
            "the line cut the circle into two arcs"
        );
        let crossing = DVec2::new(0.02, 0.05);
        let id = view
            .draft()
            .expect("a draft")
            .point_id(crossing)
            .expect("the crossing is a point");

        // The move the canvas' gesture queues when the crossing node is dragged: the node lands
        // where it was moved and both arcs are refitted - none becomes a straight line.
        dispatch_section(
            &format!("section select point {}", id + 1),
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section move by -10 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let draft = view.draft().expect("a draft");
        assert!(
            (draft.points()[id] - DVec2::new(0.01, 0.07)).length() < 1e-12,
            "the node landed where it was moved"
        );
        for index in arcs(&view) {
            let line = draft.lines()[index];
            let arc = line.arc.expect("still an arc");
            let (from, to) = draft.line_points(line);
            for end in [from, to] {
                assert!(
                    (end.distance(arc.center) - arc.radius).abs() < 1e-6,
                    "arc {index} ends on its own circle"
                );
            }
        }
        // One undo takes the whole move back: the circle and the line are as they were.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid 1 point moved by (-10, 20)");
        let draft = view.draft().expect("a draft");
        assert!((draft.points()[id] - crossing).length() < 1e-12);
        for index in arcs(&view) {
            let arc = draft.lines()[index].arc.expect("an arc");
            assert!((arc.center - DVec2::new(0.05, 0.05)).abs().max_element() < 1e-9);
            assert!((arc.radius - 0.03).abs() < 1e-9);
        }
    }

    #[test]
    fn the_section_rotate_and_scale_edits_are_undone_and_redone() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        // A vertical edge 100 mm long, its top end picked.
        dispatch_section(
            "section line 0 0 0 100",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section select point 2",
            &mut view,
            &mut history,
            &model,
            true,
        );
        // `section rotate 0 0 -90` turns the picked end a quarter turn clockwise about the origin:
        // it lands on `+Y` and the edge lies flat.
        dispatch_section(
            "section rotate 0 0 -90",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let turned = view.draft().expect("a draft").points()[1];
        assert!(
            (turned - DVec2::new(0.1, 0.0)).length() < 1e-12,
            "{turned:?}"
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section rotate 0 0 -90");
        assert!(
            (view.draft().expect("a draft").points()[1] - DVec2::new(0.0, 0.1)).length() < 1e-12
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "redid section rotate 0 0 -90");

        // `section scale 0 0 2` doubles the edge about the origin; undo brings it back.
        dispatch_section("section scale 0 0 2", &mut view, &mut history, &model, true);
        let scaled = view.draft().expect("a draft").points()[1];
        assert!(
            (scaled - DVec2::new(0.2, 0.0)).length() < 1e-12,
            "{scaled:?}"
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section scale 0 0 2");
        assert!(
            (view.draft().expect("a draft").points()[1] - DVec2::new(0.1, 0.0)).length() < 1e-12
        );
    }

    #[test]
    fn the_section_copy_and_symmetry_edits_are_one_undo_entry_each() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        dispatch_section(
            "section line 0 0 0 100",
            &mut view,
            &mut history,
            &model,
            true,
        );
        // `section copy by 50 0` copies the picked top end 50 mm along `+Y` as a loose point.
        dispatch_section(
            "section select point 2",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section copy by 50 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.point_count(), 3);
        assert_eq!(view.line_count(), 1, "the copy adds a point, not an edge");
        assert!(
            view.draft()
                .expect("a draft")
                .points()
                .iter()
                .any(|point| (*point - DVec2::new(0.05, 0.1)).length() < 1e-12)
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section copy by 50 0");
        assert_eq!(view.point_count(), 2);

        // `section symmetry 50 0 50 100` adds the mirrored copy of the picked edge across the
        // vertical line 50 mm along `+Y`: the edge at `+Y = 0` has its twin at `+Y = 100`.
        dispatch_section(
            "section select clear",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section select line 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section symmetry 50 0 50 100",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.point_count(), 4);
        assert_eq!(view.line_count(), 2);
        let draft = view.draft().expect("a draft");
        for corner in [DVec2::new(0.1, 0.0), DVec2::new(0.1, 0.1)] {
            assert!(
                draft
                    .points()
                    .iter()
                    .any(|point| (*point - corner).length() < 1e-12),
                "the mirrored corner {corner:?} is missing: {:?}",
                draft.points()
            );
        }
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section symmetry 50 0 50 100");
        assert_eq!(view.point_count(), 2);
        assert_eq!(view.line_count(), 1);
    }

    #[test]
    fn the_section_offset_edit_copies_the_pick_and_is_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in ["section line 0 0 0 100", "section line 0 100 50 100"] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        dispatch_section(
            "section select line 1 2",
            &mut view,
            &mut history,
            &model,
            true,
        );
        // `section offset -10` copies the L 10 mm inside its angle: the originals stay and the
        // copy is the smaller L from (10, 0) to (10, 90) and across to (50, 90).
        let lines = dispatch_section("section offset -10", &mut view, &mut history, &model, true);
        assert_eq!(lines[0].text, "section offset -10");
        assert_eq!(view.point_count(), 6);
        assert_eq!(view.line_count(), 4);
        let draft = view.draft().expect("a draft");
        for corner in [
            DVec2::new(0.01, 0.0),
            DVec2::new(0.01, 0.09),
            DVec2::new(0.05, 0.09),
        ] {
            assert!(
                draft
                    .points()
                    .iter()
                    .any(|point| (*point - corner).length() < 1e-12),
                "the offset corner {corner:?} is missing: {:?}",
                draft.points()
            );
        }
        // The offset is one undo entry and redo puts it back.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(undone[0].text, "undid section offset -10");
        assert_eq!(view.point_count(), 3);
        assert_eq!(view.line_count(), 2);
        let mut redone = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut redone),
            Undone::Draft
        );
        assert_eq!(redone[0].text, "redid section offset -10");
        assert_eq!(view.line_count(), 4);
        // An offset the geometry cannot take is refused with a console error and changes nothing:
        // 200 mm inside a 100 mm L turns both lines inside out.
        let lines = dispatch_section("section offset -200", &mut view, &mut history, &model, true);
        let refusal = lines
            .iter()
            .find(|line| line.kind == LogKind::Error)
            .unwrap_or_else(|| panic!("no refusal was printed: {lines:?}"));
        assert_eq!(
            refusal.text,
            "the offset is too large for the picked geometry - it would collapse an edge"
        );
        assert_eq!(view.point_count(), 6);
        assert_eq!(view.line_count(), 4);
    }

    #[test]
    fn a_picked_circle_takes_every_modifier() {
        let model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        dispatch_section(
            "section circle center 0 0 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section select circle 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.selection().circles(), &BTreeSet::from([0]));
        let circle = |view: &SectionView| {
            let draft = view.draft().expect("a draft");
            let circle = draft.circles()[0];
            (draft.circle_center(circle), circle.radius)
        };
        // Move: the centre travels and the radius is kept.
        dispatch_section(
            "section move by 10 5",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let (center, radius) = circle(&view);
        assert!(
            (center - DVec2::new(0.01, 0.005)).length() < 1e-12,
            "{center:?}"
        );
        assert!((radius - 0.02).abs() < 1e-12, "{radius}");
        // Scale about the origin by 2: the centre and the radius double.
        dispatch_section("section scale 0 0 2", &mut view, &mut history, &model, true);
        let (center, radius) = circle(&view);
        assert!(
            (center - DVec2::new(0.02, 0.01)).length() < 1e-12,
            "{center:?}"
        );
        assert!((radius - 0.04).abs() < 1e-12, "{radius}");
        // Rotate a quarter turn about the origin: the centre turns, the radius is kept.
        dispatch_section(
            "section rotate 0 0 90",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let (center, radius) = circle(&view);
        assert!(
            (center - DVec2::new(-0.01, 0.02)).length() < 1e-12,
            "{center:?}"
        );
        assert!((radius - 0.04).abs() < 1e-12, "{radius}");
        // Symmetry mirrors a copy at the same radius, copy translates one - both apart from the
        // original, so nothing is cut into arcs.
        dispatch_section(
            "section symmetry 100 0 100 100",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section copy by 0 100",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let draft = view.draft().expect("a draft");
        assert_eq!(draft.circles().len(), 3);
        let mirrored = draft.circles()[1];
        assert!(
            (mirrored.radius - 0.04).abs() < 1e-12,
            "{}",
            mirrored.radius
        );
        assert!(
            (draft.circle_center(mirrored) - DVec2::new(0.21, 0.02)).length() < 1e-9,
            "{:?}",
            draft.circle_center(mirrored)
        );
        let (center, radius) = circle(&view);
        assert!(
            (center - DVec2::new(-0.01, 0.02)).length() < 1e-9,
            "the original stays where it was: {center:?}"
        );
        assert!((radius - 0.04).abs() < 1e-12, "{radius}");
        let copy = draft.circles()[2];
        assert!((draft.circle_center(copy) - DVec2::new(-0.01, 0.12)).length() < 1e-9);
        assert!((copy.radius - 0.04).abs() < 1e-12);
        // Offset by 5 mm: concentric, the radius grown by the distance.
        dispatch_section("section offset 5", &mut view, &mut history, &model, true);
        let draft = view.draft().expect("a draft");
        assert_eq!(draft.circles().len(), 4);
        let offset = draft.circles()[3];
        assert!((offset.radius - 0.045).abs() < 1e-12, "{}", offset.radius);
        assert!((draft.circle_center(offset) - DVec2::new(-0.01, 0.02)).length() < 1e-9);
        // `delete` removes the picked circle alone - its centre point stays in the draft.
        let outcome = dispatch_section("delete", &mut view, &mut history, &model, true);
        assert!(
            outcome.iter().any(|line| line.text == "1 circle removed"),
            "{:?}",
            outcome.iter().map(|line| &line.text).collect::<Vec<_>>()
        );
        assert_eq!(view.draft().expect("a draft").circles().len(), 3);
        assert_eq!(
            view.point_count(),
            3,
            "the centre point of the circle stays"
        );
        assert!(view.selection().is_empty(), "the removal clears the pick");
    }

    #[test]
    fn section_mesh_edits_are_undone_with_the_mesh() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }

        // Closing the contour meshed it: the tessellation is derived from the draft, never built
        // by an edit of its own.
        assert!(view.tessellation().is_some(), "the closed square is meshed");

        // The global size is the draft's setting, so it is one undo entry, and the tessellation
        // is rebuilt with it.
        dispatch_section(
            "section mesh size 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.mesh_size(), 0.02);
        // `generate` only rebuilds and shows a mesh that is already there: the draft does not
        // change, so it is no undo entry.
        dispatch_section(
            "section mesh generate",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert!(view.tessellation().is_some());
        // The density edit is another entry.
        dispatch_section(
            "section mesh add node 50 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.draft().expect("a draft").tessellation().fixed.len(), 1);

        // The density edit: the site and the forced node go, and the mesh comes back as it was -
        // rebuilt from the state before the edit, never stored in the history.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section mesh add node (50, 50)");
        let draft = view.draft().expect("a draft");
        assert!(draft.tessellation().sites.is_empty());
        assert!(draft.tessellation().fixed.is_empty());
        assert!(view.tessellation().is_some(), "the mesh is back as it was");

        // Stepping past the size puts the global length back at its default; the tessellation
        // follows it, and a `redo` builds the finer mesh again.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section mesh size 20");
        assert_eq!(view.mesh_size(), crate::model::DEFAULT_MESH_SIZE);
        assert!(
            view.tessellation().is_some(),
            "the mesh follows the size back"
        );
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "redid section mesh size 20");
        assert_eq!(view.mesh_size(), 0.02);
    }

    #[test]
    fn a_density_edit_is_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        let before = view.tessellation().cloned().expect("the square is meshed");
        // Pick the bottom edge and densify three times against it: one entry, and the console
        // prints the summary of the rebuilt mesh.
        dispatch_section(
            "section select line 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section mesh density 3",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert!(
            lines.iter().any(|line| line.text.starts_with("mesh: ")),
            "{lines:?}"
        );
        assert_eq!(
            view.draft().expect("a draft").tessellation().curves.len(),
            1
        );
        assert_ne!(view.tessellation(), Some(&before), "the curve densified it");

        // One undo takes the density edit back - the curve goes and the mesh is as it was.
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "undid section mesh density 3");
        assert!(
            view.draft()
                .expect("a draft")
                .tessellation()
                .curves
                .is_empty()
        );
        assert_eq!(view.tessellation(), Some(&before), "the mesh is back");

        // Redo puts the density back.
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(lines[0].text, "redid section mesh density 3");
        assert_eq!(
            view.draft().expect("a draft").tessellation().curves.len(),
            1
        );
    }

    #[test]
    fn section_view_actions_are_not_on_the_undo_history() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        // The view state of the editor: picking, the tool in hand, the axes gizmo and the mesh's
        // `Show` flag. None of them is a change to the section; all leave the history alone.
        for line in [
            "section select point 1",
            "section tool point on",
            "section tool select",
            "section axes on",
            "section mesh show off",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        assert!(view.axes_shown(), "the axes gizmo was armed");
        assert!(!view.mesh_shown(), "the mesh was hidden");
        assert!(view.armed().is_none(), "the select tool is in hand");
        assert_eq!(view.line_count(), 4);

        // Four edits and nothing else are on the stack: take them all back and nothing is left.
        for _ in 0..4 {
            let mut lines = Vec::new();
            assert_eq!(
                apply_undo(&mut model, &mut view, &mut history, &mut lines),
                Undone::Draft
            );
        }
        assert_eq!(view.line_count(), 0);
        assert_eq!(history.take_undo(), None);
    }

    #[test]
    fn opening_another_draft_forgets_its_edits_but_keeps_the_model_history() {
        let mut model = Model::default();
        let mut history = History::default();
        let mut view = SectionView::default();

        // A model change, then two lines in a draft.
        dispatch_model("model node add 1 2 0", &mut model, &mut history);
        view.open("Bar".to_owned());
        dispatch_section(
            "section line 0 0 100 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section line 100 0 100 100",
            &mut view,
            &mut history,
            &model,
            true,
        );

        // Opening another draft discards this one, so the dispatcher drops its edits from the
        // history: the node change is still there to undo, the two lines are not.
        view.open("Other".to_owned());
        history.forget_draft();
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Model
        );
        assert_eq!(lines[0].text, "undid node 1 added at (1, 2, 0)");
        assert!(model.is_empty());
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Nothing
        );
        assert_eq!(lines[0].text, NOTHING_TO_UNDO);
    }

    #[test]
    fn a_point_on_a_line_and_a_crossing_line_split_the_draft_in_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        dispatch_section(
            "section line 0 0 100 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.line_count(), 1);

        // A second line crossing the first: a point at the crossing, both lines split, and the
        // console says so after the line the command printed.
        let lines = dispatch_section(
            "section line 50 -50 50 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(
            lines
                .iter()
                .map(|line| (line.kind, line.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (LogKind::Input, "section line 50 -50 50 50"),
                (LogKind::Output, "section line (50, -50) -> (50, 50) added"),
                (
                    LogKind::Output,
                    "lines cross at (50, 0): point added, both lines split"
                ),
            ]
        );
        assert_eq!(view.line_count(), 4);
        assert_eq!(view.point_count(), 5);

        // One undo takes the line and the splits back together...
        let mut lines = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(
            lines[0].text,
            "undid section line (50, -50) -> (50, 50) added"
        );
        assert_eq!(view.line_count(), 1);
        assert_eq!(view.point_count(), 2);
        // ... and redo puts them back.
        let mut lines = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut lines),
            Undone::Draft
        );
        assert_eq!(view.line_count(), 4);
        assert_eq!(view.point_count(), 5);

        // A point placed on a line splits it in two, and the console says where.
        let lines = dispatch_section("section point 25 0", &mut view, &mut history, &model, true);
        assert_eq!(
            lines
                .iter()
                .map(|line| (line.kind, line.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (LogKind::Input, "section point 25 0"),
                (LogKind::Output, "section point 25 0"),
                (LogKind::Output, "line split at (25, 0)"),
            ]
        );
        assert_eq!(view.line_count(), 5);
        assert_eq!(view.point_count(), 6);
    }

    #[test]
    fn a_circle_splits_the_line_it_crosses_on_the_console() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        dispatch_section(
            "section line 0 50 100 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section circle center 50 50 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(
            lines
                .iter()
                .map(|line| (line.kind, line.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (LogKind::Input, "section circle center 50 50 20"),
                (LogKind::Output, "section circle (50, 50) R 20 added"),
                (
                    LogKind::Output,
                    "circle crossed at (30, 50): point added, line split"
                ),
                (
                    LogKind::Output,
                    "circle crossed at (70, 50): point added, line split"
                ),
                (LogKind::Output, "circle cut into 2 arcs"),
            ]
        );
        assert_eq!(view.line_count(), 5, "three line pieces and two arcs");
        assert!(view.draft().expect("a draft").circles().is_empty());
        // One undo takes the circle and the two cuts back together.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(undone[0].text, "undid section circle (50, 50) R 20 added");
        assert_eq!(view.line_count(), 1);
    }

    #[test]
    fn a_radius_command_sets_a_circle_or_refillets_an_arc_on_the_console() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        dispatch_section(
            "section circle center 50 50 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        // The circle's radius is set from its 1-based id; the outcome is the canonical line and
        // the edit is one undo entry.
        let lines = dispatch_section(
            "section radius circle 1 30",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(
            lines
                .iter()
                .map(|line| (line.kind, line.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (LogKind::Input, "section radius circle 1 30"),
                (LogKind::Output, "section radius circle 1 30"),
            ]
        );
        assert_eq!(view.draft().expect("a draft").circles()[0].radius, 0.03);
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(undone[0].text, "undid section radius circle 1 30");
        assert_eq!(view.draft().expect("a draft").circles()[0].radius, 0.02);

        // The arming form queues no edit: the radius edit is in hand, and `off` puts it down.
        dispatch_section(
            "section radius circle 1",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert!(view.editing_radius());
        dispatch_section("section radius off", &mut view, &mut history, &model, true);
        assert!(!view.editing_radius());

        // A radius that is no length and a circle the draft does not hold are errors.
        let refused = dispatch_section(
            "section radius circle 1 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
        let refused = dispatch_section(
            "section radius circle 2 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));

        // A radius that reaches the line of the draft cuts it at the circumference, and the
        // console reports the crossings after the command's own line.
        dispatch_section(
            "section line 0 0 100 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section radius circle 1 60",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, "section radius circle 1 60");
        assert_eq!(
            lines.len(),
            5,
            "two crossings and the cut are reported: {lines:?}"
        );
        assert!(
            lines[2..4]
                .iter()
                .all(|line| line.kind == LogKind::Output
                    && line.text.starts_with("circle crossed at")),
            "{lines:?}"
        );
        assert_eq!(lines[4].text, "circle cut into 2 arcs");
        assert_eq!(
            view.line_count(),
            5,
            "the line in three pieces and the circle in two arcs"
        );
        assert!(view.draft().expect("a draft").circles().is_empty());

        // A fillet arc between two straight lines is re-filleted by its 1-based line id; a
        // straight line and a radius too large for the lines are refused.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        for line in [
            "section line 0 0 100 0",
            "section line 100 0 100 100",
            "section line 100 100 0 100",
            "section line 0 100 0 0",
        ] {
            dispatch_section(line, &mut view, &mut history, &model, true);
        }
        dispatch_section(
            "section fillet 4 1 20",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let lines = dispatch_section(
            "section radius line 5 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, "section radius line 5 10");
        assert_eq!(
            view.draft().expect("a draft").lines()[4]
                .arc
                .expect("an arc")
                .radius,
            0.01
        );
        let refused = dispatch_section(
            "section radius line 1 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
        assert!(
            refused
                .last()
                .is_some_and(|line| line.text.contains("arc edge")),
            "{refused:?}"
        );
        let refused = dispatch_section(
            "section radius line 5 500",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
        assert!(
            refused
                .last()
                .is_some_and(|line| line.text.contains("too large")),
            "{refused:?}"
        );
    }

    #[test]
    fn a_circle_segment_is_selected_deleted_and_radius_edited_with_its_angles() {
        let mut model = Model::default();
        let mut history = History::default();
        // Two crossing circles cut each other into arcs on their own centres.
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        dispatch_section(
            "section circle center 50 0 30",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section circle center 70 0 30",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let draft = view.draft().expect("a draft is open");
        assert!(draft.circles().is_empty(), "the circles cut each other");
        assert_eq!(view.line_count(), 4, "two arcs per circle");
        // An arc of the first circle, as a 1-based line id.
        let segment = draft
            .lines()
            .iter()
            .position(|line| {
                line.arc
                    .is_some_and(|arc| arc.center.distance(DVec2::new(0.05, 0.0)) <= 1e-9)
            })
            .expect("an arc of the first circle");
        let edge = draft.lines()[segment];
        let arc = edge.arc.expect("the segment is an arc");
        // Select the segment and delete it: the segment leaves, the other arc of the circle
        // stays, and its endpoints stay as the draft's points.
        let points_before = view.point_count();
        dispatch_section(
            &format!("section select line {}", segment + 1),
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section("delete", &mut view, &mut history, &model, true);
        assert_eq!(view.line_count(), 3, "one arc removed");
        assert_eq!(view.point_count(), points_before, "the ends stay");
        assert!(view.selection().is_empty(), "the removal clears the pick");
        // The remaining arc of the first circle is a circle segment; its radius is set by its
        // 1-based line id after the renumbering, and it keeps its start and end angles.
        let draft = view.draft().expect("a draft is open");
        let remaining = draft
            .lines()
            .iter()
            .position(|line| {
                line.arc
                    .is_some_and(|arc| arc.center.distance(DVec2::new(0.05, 0.0)) <= 1e-9)
            })
            .expect("the other arc of the first circle");
        let edge = draft.lines()[remaining];
        let (from, to) = draft.line_points(edge);
        let angle = |point: DVec2| (point.y - arc.center.y).atan2(point.x - arc.center.x);
        let (from_angle, to_angle) = (angle(from), angle(to));
        // Delete the arcs of the second circle too, so the radius edit has a lone segment to
        // scale without cutting anything.
        let others: BTreeSet<usize> = draft
            .lines()
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                line.arc
                    .is_some_and(|arc| arc.center.distance(DVec2::new(0.07, 0.0)) <= 1e-9)
            })
            .map(|(index, _)| index + 1)
            .collect();
        let ids: String = others.iter().map(|id| format!(" {id}")).collect::<String>();
        dispatch_section(
            &format!("section select line{ids}"),
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section("delete", &mut view, &mut history, &model, true);
        assert_eq!(view.line_count(), 1, "only the circle segment is left");
        let segment = view
            .draft()
            .expect("a draft is open")
            .lines()
            .iter()
            .position(|line| line.arc.is_some())
            .expect("the segment");
        let lines = dispatch_section(
            &format!("section radius line {} 50", segment + 1),
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(
            lines[1].text,
            format!("section radius line {} 50", segment + 1)
        );
        let draft = view.draft().expect("a draft is open");
        let edge = draft.lines()[segment];
        let scaled = edge.arc.expect("still an arc");
        assert!((scaled.radius - 0.05).abs() < 1e-12);
        assert_eq!(scaled.center, DVec2::new(0.05, 0.0));
        let (from, to) = draft.line_points(edge);
        assert!((angle(from) - from_angle).abs() < 1e-12);
        assert!((angle(to) - to_angle).abs() < 1e-12);
        // The edit is one undo entry, and `undo` puts the segment's radius back.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            format!("undid section radius line {} 50", segment + 1)
        );
        assert!(
            (view.draft().expect("a draft").lines()[segment]
                .arc
                .expect("an arc")
                .radius
                - 0.03)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn a_section_arc_handle_command_moves_the_middle_or_the_centre_of_an_arc() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        // A circle cut into two arcs by a line through it.
        dispatch_section(
            "section circle center 50 50 30",
            &mut view,
            &mut history,
            &model,
            true,
        );
        dispatch_section(
            "section line 0 50 100 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        let arcs = |view: &SectionView| -> Vec<usize> {
            view.draft()
                .expect("a draft")
                .lines()
                .iter()
                .enumerate()
                .filter(|(_, line)| line.arc.is_some())
                .map(|(index, _)| index)
                .collect()
        };
        assert_eq!(
            arcs(&view).len(),
            2,
            "the line cut the circle into two arcs"
        );
        let upper = {
            let draft = view.draft().expect("a draft");
            arcs(&view)
                .into_iter()
                .find(|id| draft.line_middle(draft.lines()[*id]).y > 0.05)
                .expect("the upper arc")
        };
        let id = upper + 1;

        // The middle handle: the edge becomes the circle through its two ends and the point, and
        // the command prints its canonical line as one undo entry.
        let (from, to) = {
            let draft = view.draft().expect("a draft");
            let edge = draft.lines()[upper];
            draft.line_points(edge)
        };
        let lines = dispatch_section(
            &format!("section arc line {id} middle 50 90"),
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[1].kind, LogKind::Output);
        assert_eq!(lines[1].text, format!("section arc line {id} middle 50 90"));
        let target = DVec2::new(0.05, 0.09);
        {
            let draft = view.draft().expect("a draft");
            let edge = draft.lines()[upper];
            let arc = edge.arc.expect("the edge stays an arc");
            assert!(
                (arc.center.distance(target) - arc.radius).abs() < 1e-6,
                "the new middle lies on the arc's circle"
            );
            assert_eq!(
                draft.line_points(edge),
                (from, to),
                "the ends stay where they were"
            );
        }
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            format!("undid section arc line {id} middle 50 90")
        );
        {
            let arc = view.draft().expect("a draft").lines()[upper]
                .arc
                .expect("an arc");
            assert!((arc.center - DVec2::new(0.05, 0.05)).abs().max_element() < 1e-9);
            assert!((arc.radius - 0.03).abs() < 1e-9);
        }

        // The centre handle of either arc translates the whole circle: both arcs keep their
        // radius and both crossings move with it, and the line that ended there follows.
        let lines = dispatch_section(
            &format!("section arc line {id} center 60 50"),
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[1].text, format!("section arc line {id} center 60 50"));
        {
            let draft = view.draft().expect("a draft");
            assert!(
                draft
                    .point_id(DVec2::new(0.03, 0.05))
                    .is_some_and(|crossing| {
                        (draft.points()[crossing] - DVec2::new(0.03, 0.05)).length() < 1e-9
                    }),
                "the crossing moved with the circle"
            );
            for arc_id in arcs(&view) {
                let arc = draft.lines()[arc_id].arc.expect("still an arc");
                assert!((arc.center - DVec2::new(0.06, 0.05)).abs().max_element() < 1e-9);
                assert!((arc.radius - 0.03).abs() < 1e-9);
            }
        }
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            format!("undid section arc line {id} center 60 50")
        );

        // A straight line has no handle; an id the draft does not hold and a bad coordinate are
        // errors too.
        let straight = (0..view.line_count())
            .find(|line| view.draft().expect("a draft").lines()[*line].arc.is_none())
            .expect("a straight line");
        let refused = dispatch_section(
            &format!("section arc line {} middle 10 10", straight + 1),
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
        let refused = dispatch_section(
            "section arc line 9 middle 10 10",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
        let refused = dispatch_section(
            &format!("section arc line {id} middle x 10"),
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(refused.last().map(|line| line.kind), Some(LogKind::Error));
    }

    #[test]
    fn a_section_arc_command_adds_one_arc_edge_and_is_undone_and_redone() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        // Three points: the upper half of the circle of radius 50 about (50, 50) - its two ends
        // become points of the draft, the middle point does not.
        let lines = dispatch_section(
            "section arc 3points 100 50 50 100 0 50",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[1].kind, LogKind::Output);
        assert_eq!(lines[1].text, "section arc (100, 50) -> (0, 50) R 50 added");
        {
            let draft = view.draft().expect("a draft");
            assert_eq!(draft.lines().len(), 1);
            assert_eq!(draft.points().len(), 2, "the ends are the draft's points");
            let arc = draft.lines()[0].arc.expect("an arc edge");
            assert!((arc.center - DVec2::new(0.05, 0.05)).abs().max_element() < 1e-9);
            assert!((arc.radius - 0.05).abs() < 1e-9);
            assert!(arc.ccw, "the middle point is on the upper arc");
        }
        // One undo entry takes the whole edge back and the redo brings it back.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            "undid section arc (100, 50) -> (0, 50) R 50 added"
        );
        assert_eq!(view.line_count(), 0);
        assert_eq!(view.point_count(), 0);
        let mut redone = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut redone),
            Undone::Draft
        );
        assert_eq!(
            redone[0].text,
            "redid section arc (100, 50) -> (0, 50) R 50 added"
        );
        assert_eq!(view.line_count(), 1);

        // Start, centre, angle: a second arc sweeping the other half of the same circle from the
        // top - its ends land on the first arc (at the top, and at the first arc's own end), so
        // the resolution cuts both arcs at the points that lie on them.
        dispatch_section(
            "section arc start center angle 50 100 50 50 180",
            &mut view,
            &mut history,
            &model,
            true,
        );
        {
            let draft = view.draft().expect("a draft");
            assert_eq!(draft.points().len(), 4);
            assert_eq!(
                draft.lines().len(),
                4,
                "both arcs were cut at the shared points"
            );
            assert!(draft.lines().iter().all(|line| line.arc.is_some()));
            assert!(draft.point_id(DVec2::new(0.05, 0.1)).is_some());
            assert!(draft.point_id(DVec2::new(0.05, 0.0)).is_some());
        }

        // The arc tool and its method arm through the same two effects the console prints.
        dispatch_section(
            "section tool arc start-center-end",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(view.armed(), Some(SectionTool::Arc));
        assert_eq!(view.arc_method(), ArcMethod::StartCenterEnd);
    }

    #[test]
    fn a_section_rectangle_command_adds_four_edges_as_one_undo_entry() {
        let mut model = Model::default();
        let mut view = SectionView::default();
        view.open("Bar".to_owned());
        let mut history = History::default();
        // Two opposite corners in millimetres, given high corner first: four lines, four points,
        // one undo entry, and the canonical line the tool would have queued.
        let lines = dispatch_section(
            "section rectangle 100 50 0 0",
            &mut view,
            &mut history,
            &model,
            true,
        );
        assert_eq!(lines[0].kind, LogKind::Input);
        assert_eq!(lines[1].kind, LogKind::Output);
        assert_eq!(lines[1].text, "section rectangle (0, 0) -> (100, 50) added");
        {
            let draft = view.draft().expect("a draft");
            assert_eq!(draft.lines().len(), 4);
            assert_eq!(draft.points().len(), 4);
            assert!(draft.lines().iter().all(|line| line.arc.is_none()));
            for corner in [
                DVec2::ZERO,
                DVec2::new(0.1, 0.0),
                DVec2::new(0.1, 0.05),
                DVec2::new(0.0, 0.05),
            ] {
                assert!(draft.point_id(corner).is_some(), "{corner:?} is a point");
            }
            assert!(
                view.report()
                    .and_then(|report| report.measurements)
                    .is_some(),
                "a closed rectangle encloses material"
            );
        }
        // One undo entry takes the whole rectangle back, and the redo brings it back.
        let mut undone = Vec::new();
        assert_eq!(
            apply_undo(&mut model, &mut view, &mut history, &mut undone),
            Undone::Draft
        );
        assert_eq!(
            undone[0].text,
            "undid section rectangle (0, 0) -> (100, 50) added"
        );
        assert_eq!(view.line_count(), 0);
        assert_eq!(view.point_count(), 0);
        let mut redone = Vec::new();
        assert_eq!(
            apply_redo(&mut model, &mut view, &mut history, &mut redone),
            Undone::Draft
        );
        assert_eq!(
            redone[0].text,
            "redid section rectangle (0, 0) -> (100, 50) added"
        );
        assert_eq!(view.line_count(), 4);

        // A rectangle drawn across an existing line is one edit: the line is cut at the two
        // crossings, the rectangle's two sides are cut there too, and the crossings become
        // points of the draft (3 pieces of the line + 4 sides, 2 of them in two = 9 lines).
        let mut fresh = SectionView::default();
        fresh.open("Cross".to_owned());
        let mut fresh_history = History::default();
        dispatch_section(
            "section line -50 25 150 25",
            &mut fresh,
            &mut fresh_history,
            &model,
            true,
        );
        assert_eq!(fresh.line_count(), 1);
        dispatch_section(
            "section rectangle 0 0 100 50",
            &mut fresh,
            &mut fresh_history,
            &model,
            true,
        );
        {
            let draft = fresh.draft().expect("a draft");
            assert_eq!(draft.lines().len(), 9, "both sides and the line were split");
            assert_eq!(draft.points().len(), 8, "the two crossings became points");
            for crossing in [DVec2::new(0.0, 0.025), DVec2::new(0.1, 0.025)] {
                assert!(
                    draft.point_id(crossing).is_some(),
                    "{crossing:?} is a point"
                );
            }
        }
    }

    /// The world of the resources [`CommandTargets`] reads, so the project document can be
    /// driven the way `dispatch_commands` drives it: saved from the model and opened back.
    fn targets_world() -> World {
        let mut world = World::new();
        world.init_resource::<GuiColors>();
        world.init_resource::<FontSettings>();
        world.init_resource::<Language>();
        world.init_resource::<NavigationStyle>();
        world.init_resource::<GizmoSettings>();
        world.init_resource::<MenuSettings>();
        world.init_resource::<GridSettings>();
        world.init_resource::<SnapSettings>();
        world.init_resource::<InputMode>();
        world.init_resource::<NodeTool>();
        world.init_resource::<BeamTool>();
        world.init_resource::<BeamDisplay>();
        world.init_resource::<CursorDisplay>();
        world.init_resource::<SelectionWindowDisplay>();
        world.init_resource::<ShortcutBindings>();
        world.init_resource::<PropertiesLayout>();
        world.init_resource::<UnitSettings>();
        world.init_resource::<Model>();
        world.init_resource::<Selection>();
        world.init_resource::<BeamVisibility>();
        world.init_resource::<MoveTool>();
        world.init_resource::<SectionView>();
        world.init_resource::<History>();
        world.init_resource::<ViewProjection>();
        world.init_resource::<ConsoleLayout>();
        world.init_resource::<SidebarLayout>();
        world.init_resource::<NodeDisplay>();
        world.init_resource::<SectionDisplay>();
        world.init_resource::<UserSections>();
        world.init_resource::<DefaultMaterials>();
        world.init_resource::<UserMaterials>();
        world.init_resource::<MaterialView>();
        world.init_resource::<MaterialLibraryDialog>();
        world.init_resource::<MaterialUnsavedDialog>();
        world.init_resource::<ProjectState>();
        world.init_resource::<TilesState>();
        world.init_resource::<CommandLog>();
        world.insert_resource(ConfigStore::in_memory());
        world.insert_resource(ShortcutStore::load(None));
        world
    }

    /// An `App` that runs `dispatch_commands` over the resources it writes, so a line goes
    /// through the dispatcher exactly like the console's.
    fn dispatcher() -> App {
        let mut app = App::new();
        app.add_message::<CommandRequest>()
            .add_message::<RequestRedraw>()
            .add_message::<ResetCamera>()
            .add_message::<AlignCamera>()
            .add_message::<OpenDrawingDialog>()
            .add_message::<OpenSettingsDialog>()
            .add_message::<OpenProjectDialog>()
            .add_message::<ApplyWindow>()
            .add_message::<AppExit>()
            .init_resource::<CommandRegistry>()
            .init_resource::<GuiColors>()
            .init_resource::<FontSettings>()
            .init_resource::<Language>()
            .init_resource::<NavigationStyle>()
            .init_resource::<GizmoSettings>()
            .init_resource::<MenuSettings>()
            .init_resource::<GridSettings>()
            .init_resource::<SnapSettings>()
            .init_resource::<InputMode>()
            .init_resource::<NodeTool>()
            .init_resource::<BeamTool>()
            .init_resource::<BeamDisplay>()
            .init_resource::<CursorDisplay>()
            .init_resource::<SelectionWindowDisplay>()
            .init_resource::<ShortcutBindings>()
            .init_resource::<PropertiesLayout>()
            .init_resource::<UnitSettings>()
            .init_resource::<Model>()
            .init_resource::<Selection>()
            .init_resource::<BeamVisibility>()
            .init_resource::<MoveTool>()
            .init_resource::<SectionView>()
            .init_resource::<MaterialView>()
            .init_resource::<History>()
            .init_resource::<ViewProjection>()
            .init_resource::<ConsoleLayout>()
            .init_resource::<SidebarLayout>()
            .init_resource::<NodeDisplay>()
            .init_resource::<SectionDisplay>()
            .init_resource::<UserSections>()
            .init_resource::<UserMaterials>()
            .init_resource::<ProjectState>()
            .init_resource::<TilesState>()
            .init_resource::<CommandLog>()
            .init_resource::<ConsolePanel>()
            .init_resource::<SidebarPanel>()
            .init_resource::<PropertiesPanel>()
            .init_resource::<UiSettingsDialog>()
            .init_resource::<HelpDialog>()
            .init_resource::<UnitsDialog>()
            .init_resource::<ShortcutsDialog>()
            .init_resource::<BeamOrientationDialog>()
            .init_resource::<crate::ui::section_dialog::SectionDialog>()
            .init_resource::<SectionNameDialog>()
            .init_resource::<SectionUserDialog>()
            .init_resource::<SectionUnsavedDialog>()
            .init_resource::<MaterialLibraryDialog>()
            .init_resource::<MaterialUnsavedDialog>()
            .init_resource::<UnsavedDialog>()
            .insert_resource(ConfigStore::in_memory())
            .insert_resource(ShortcutStore::load(None))
            .insert_resource(DefaultMaterials::load(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("res").as_path(),
            ))
            .add_systems(Update, dispatch_commands);
        app
    }

    /// Runs `line` through the dispatcher and answers the lines it logged.
    fn dispatch(app: &mut App, line: &str) -> Vec<String> {
        let before = app.world().resource::<CommandLog>().lines().len();
        app.world_mut()
            .resource_mut::<Messages<CommandRequest>>()
            .write(CommandRequest::new(line));
        app.update();
        app.world()
            .resource::<CommandLog>()
            .lines()
            .skip(before)
            .map(|line| line.text.clone())
            .collect()
    }

    #[test]
    fn the_dispatcher_saves_the_edited_material_as_one_undo_entry() {
        let mut app = dispatcher();
        dispatch(&mut app, "sidebar tab materials");
        // Load `S235` from the shipped library: the draft is the entry, not unsaved.
        dispatch(&mut app, "material load default \"S235\"");
        assert!(app.world().resource::<MaterialView>().has_draft());
        assert!(!app.world().resource::<MaterialView>().unsaved());
        assert_eq!(app.world().resource::<Model>().materials().count(), 0);

        // A field edit makes the draft unsaved; the model is untouched until `material save`.
        dispatch(&mut app, "material set young 220");
        assert!(app.world().resource::<MaterialView>().unsaved());
        assert_eq!(app.world().resource::<Model>().materials().count(), 0);

        // `material save` stores one record: one undo entry, the project dirty.
        let lines = dispatch(&mut app, "material save");
        assert!(
            lines.iter().any(|line| line == "material 1 added: S235"),
            "{lines:?}"
        );
        let model = app.world().resource::<Model>();
        let saved = model
            .material(MaterialId::new(1))
            .expect("the material is stored");
        assert_eq!(saved.name, "S235");
        assert_eq!(saved.young, 220e9);
        assert_eq!(saved.standard.as_deref(), Some("EN 10025-2"));
        assert!(app.world().resource::<ProjectState>().dirty());
        // The draft is saved under the record it became.
        let view = app.world().resource::<MaterialView>();
        assert!(!view.unsaved());
        assert_eq!(view.source(), Some(MaterialId::new(1)));
        // And the save sits on the undo history as the one entry.
        let undo = app.world_mut().resource_mut::<History>().take_undo();
        assert!(undo.is_some(), "the save is on the undo stack");
        assert!(
            app.world_mut()
                .resource_mut::<History>()
                .take_undo()
                .is_none()
        );
    }

    #[test]
    fn a_library_material_added_to_the_project_is_ready_for_a_group() {
        let mut app = dispatcher();
        // `material add default "S235"` puts a record of the project beside the geometry: one
        // undo entry, the project dirty, no `material save` in between.
        let lines = dispatch(&mut app, "material add default \"S235\"");
        assert!(
            lines.iter().any(|line| line == "material 1 added: S235"),
            "{lines:?}"
        );
        let model = app.world().resource::<Model>();
        let added = model
            .material(MaterialId::new(1))
            .expect("the material is in the project");
        assert_eq!(added.name, "S235");
        assert_eq!(added.standard.as_deref(), Some("EN 10025-2"));
        assert_eq!(added.young, 210e9);
        assert_eq!(added.yield_strength, 235e6);
        // The tensile strength of the shipped grade comes with it.
        assert_eq!(added.tensile_strength, 360e6);
        assert!(app.world().resource::<ProjectState>().dirty());
        // The added record is what the `Materials` tab shows now: a clean draft bound to it,
        // with the tool sidedock on its `Materials` tab - where the pane opens the
        // `Material Characteristics` frame for it.
        {
            let view = app.world().resource::<MaterialView>();
            assert!(view.has_draft(), "the added material is not in the tab");
            assert!(!view.unsaved());
            assert_eq!(view.source(), Some(MaterialId::new(1)));
            assert_eq!(
                view.draft().map(|material| material.name.as_str()),
                Some("S235")
            );
            assert_eq!(view.opened(), 1);
        }
        let sidebar = app.world().resource::<SidebarLayout>();
        assert_eq!(sidebar.tab, SidebarTab::Materials);
        assert!(sidebar.visible);

        // The material is selectable by a group at once.
        dispatch(&mut app, "model group material 1 1");
        let bound = app
            .world()
            .resource::<Model>()
            .group(GroupId::new(1))
            .and_then(|group| group.material);
        assert_eq!(bound, Some(MaterialId::new(1)));

        // Adding the same entry again makes the name unique instead of colliding.
        dispatch(&mut app, "material add default \"S235\"");
        let names: Vec<String> = app
            .world()
            .resource::<Model>()
            .materials()
            .map(|material| material.name.clone())
            .collect();
        assert_eq!(names, ["S235", "S235 2"]);
        // The undo stack holds the three model changes: the two adds and the binding.
        let mut history = app.world_mut().resource_mut::<History>();
        assert!(history.take_undo().is_some());
        assert!(history.take_undo().is_some());
        assert!(history.take_undo().is_some());
        assert!(history.take_undo().is_none());
    }

    #[test]
    fn adding_a_library_material_over_an_unsaved_one_asks_first() {
        let mut app = dispatcher();
        dispatch(&mut app, "material load default \"S235\"");
        dispatch(&mut app, "material set young 220");
        assert!(app.world().resource::<MaterialView>().unsaved());

        // `material add` hands the tab another material, so it is held back: the prompt opens
        // and nothing has been added yet.
        dispatch(&mut app, "material add default \"S275\"");
        assert!(app.world().resource::<MaterialUnsavedDialog>().is_open());
        assert_eq!(app.world().resource::<Model>().materials().count(), 0);

        // Cancel: nothing was added, the dirty draft is still the one being edited.
        dispatch(&mut app, "material unsaved cancel");
        assert_eq!(app.world().resource::<Model>().materials().count(), 0);
        assert!(app.world().resource::<MaterialView>().unsaved());

        // Discard: the add goes in and the added record becomes the material of the tab.
        dispatch(&mut app, "material add default \"S275\"");
        dispatch(&mut app, "material unsaved discard");
        let model = app.world().resource::<Model>();
        let names: Vec<&str> = model
            .materials()
            .map(|material| material.name.as_str())
            .collect();
        assert_eq!(names, ["S275"]);
        let view = app.world().resource::<MaterialView>();
        assert_eq!(
            view.draft().map(|material| material.name.as_str()),
            Some("S275")
        );
        assert!(!view.unsaved());
        assert_eq!(view.source(), Some(MaterialId::new(1)));
    }

    #[test]
    fn leaving_a_dirty_material_asks_first_and_the_three_answers_act() {
        let mut app = dispatcher();
        dispatch(&mut app, "sidebar tab materials");
        dispatch(&mut app, "material load default \"S235\"");
        dispatch(&mut app, "material set young 220");
        assert_eq!(
            app.world().resource::<SidebarLayout>().tab,
            SidebarTab::Materials
        );

        // `sidebar tab geometry` is held back while the draft holds unsaved work: the prompt
        // opens and the bar stays where it was.
        dispatch(&mut app, "sidebar tab geometry");
        assert!(app.world().resource::<MaterialUnsavedDialog>().is_open());
        assert_eq!(
            app.world().resource::<SidebarLayout>().tab,
            SidebarTab::Materials
        );
        assert!(app.world().resource::<MaterialView>().unsaved());

        // Cancel leaves everything as it was: the prompt closes, the draft stays dirty.
        dispatch(&mut app, "material unsaved cancel");
        assert!(!app.world().resource::<MaterialUnsavedDialog>().is_open());
        assert!(app.world().resource::<MaterialView>().unsaved());
        assert_eq!(
            app.world().resource::<SidebarLayout>().tab,
            SidebarTab::Materials
        );

        // Discard drops the draft and performs the held-back action: the bar switches tab.
        dispatch(&mut app, "sidebar tab geometry");
        assert!(app.world().resource::<MaterialUnsavedDialog>().is_open());
        dispatch(&mut app, "material unsaved discard");
        assert!(!app.world().resource::<MaterialUnsavedDialog>().is_open());
        assert!(!app.world().resource::<MaterialView>().has_draft());
        assert_eq!(
            app.world().resource::<SidebarLayout>().tab,
            SidebarTab::Geometry
        );
        assert_eq!(app.world().resource::<Model>().materials().count(), 0);

        // Save stores the draft and then performs the held-back action.
        dispatch(&mut app, "sidebar tab materials");
        dispatch(&mut app, "material load default \"S275\"");
        dispatch(&mut app, "material set yield 300");
        dispatch(&mut app, "sidebar tab geometry");
        assert!(app.world().resource::<MaterialUnsavedDialog>().is_open());
        dispatch(&mut app, "material unsaved save");
        assert!(!app.world().resource::<MaterialUnsavedDialog>().is_open());
        let model = app.world().resource::<Model>();
        let saved = model
            .materials()
            .find(|material| material.name == "S275")
            .expect("a material was stored");
        assert_eq!(saved.yield_strength, 300e6);
        assert_eq!(
            app.world().resource::<SidebarLayout>().tab,
            SidebarTab::Geometry
        );
    }

    #[test]
    fn every_section_in_the_list_is_saved_in_the_project_and_comes_back_editable() {
        use bevy::ecs::system::SystemState;

        use crate::model::{
            Contours, Dimensions, Edge, Loop, Shape, Tessellation, TessellationSettings,
        };

        // The 100 x 100 mm square as the closed loop a custom section stores.
        let square = || {
            let corners = [
                DVec2::new(0.0, 0.0),
                DVec2::new(0.1, 0.0),
                DVec2::new(0.1, 0.1),
                DVec2::new(0.0, 0.1),
            ];
            let edges = (0..4)
                .map(|index| Edge::line(corners[index], corners[(index + 1) % 4]))
                .collect();
            Contours::of(vec![Loop { edges }])
        };

        // One section of each source the `Sections` sheet lists: a parametric profile, a
        // section drawn in the editor (with its mesh and a construction curve) and a copy of a
        // user library entry.
        let parametric = Section::new(
            SectionId::new(1),
            "Round 20".to_owned(),
            Shape::Round,
            Dimensions::of(Shape::Round, [("d", 0.02)]).expect("the round dimensions fit"),
        )
        .expect("a round bar is a section");
        let contours = square();
        let mesh = Tessellation::from_contours(&contours, &TessellationSettings::new(0.02))
            .expect("the square meshes");
        let drawn = Section::new_custom(
            SectionId::new(2),
            "Drawn".to_owned(),
            contours,
            Some(mesh),
            vec![Edge::line(DVec2::new(0.0, 0.05), DVec2::new(0.1, 0.05))],
        )
        .expect("a drawn square is a section");
        let library = SectionFile::of(&drawn)
            .restore_section(SectionId::new(3), "From library".to_owned())
            .expect("the library copy is a section");
        let sections = [parametric, drawn, library];

        let mut world = targets_world();
        let path = std::env::temp_dir().join("rfea-project-sections-test.rfea");
        let _ = std::fs::remove_file(&path);
        let mut state = SystemState::<CommandTargets>::new(&mut world);
        let registry = CommandRegistry::default();
        let mut lines = Vec::new();

        // `file save` writes the document of the model: every section is in `[[sections]]`.
        {
            let mut targets = state.get_mut(&mut world).expect("the targets exist");
            for section in &sections {
                targets
                    .model
                    .apply(&ModelEdit::AddSection(section.clone()))
                    .expect("the model takes the section");
            }
            targets.project.mark_dirty();
            assert!(save_project_document(&mut targets, &path, &mut lines));
        }
        let text = std::fs::read_to_string(&path).expect("the project was written");
        assert_eq!(
            text.matches("[[sections]]").count(),
            sections.len(),
            "every section is in the file"
        );

        // `file new` then `file open`: every section is back, unchanged.
        lines.clear();
        {
            let mut targets = state.get_mut(&mut world).expect("the targets exist");
            start_new_project(&mut targets, &mut lines);
            assert_eq!(targets.model.sections().count(), 0);
        }
        lines.clear();
        {
            let mut targets = state.get_mut(&mut world).expect("the targets exist");
            open_project_document(&mut targets, &path, &mut lines);
            for section in &sections {
                assert_eq!(
                    targets.model.section(section.id),
                    Some(section),
                    "section {} {} is back as it was saved",
                    section.id,
                    section.name
                );
            }
            // Each one is editable: `section edit <id>` (the `Edit Section` item of the sheet's
            // row menu and the row's double click) names that section, and the editor loads it
            // into its draft and saves it again with what the section carries.
            for section in &sections {
                let loaded = targets
                    .model
                    .section(section.id)
                    .cloned()
                    .expect("the section is back");
                let line = format!("section edit {}", section.id);
                let view = SectionView::default();
                let context = draft_context(&registry, &targets.model, &view, true);
                let (_, effects) = run_line(&registry, &line, &context);
                assert_eq!(effects, [Effect::EditSection(section.id)], "{line}");
                assert_eq!(targets.section_view.open_section(&loaded), None);
                assert!(targets.section_view.has_draft());
                assert_eq!(targets.section_view.title(), Some(section.name.as_str()));
                let resaved = targets
                    .section_view
                    .save_section(section.id, section.name.clone())
                    .expect("the reopened section saves again");
                assert!(
                    (resaved.properties.area - section.properties.area).abs() < 1e-12,
                    "{} keeps its area: {} against {}",
                    section.name,
                    resaved.properties.area,
                    section.properties.area
                );
                assert_eq!(
                    resaved.geometry.loops.len(),
                    section.geometry.loops.len(),
                    "{} keeps its outline",
                    section.name
                );
                targets.section_view.close();
            }
        }
        let _ = std::fs::remove_file(&path);
    }
}
