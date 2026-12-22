//! Command table: the static list of verbs, their usage text and their handlers.

use std::path::{Path, PathBuf};

use bevy::math::DVec2;
use bevy::prelude::*;

use super::{ArcMethod, CircleMethod, CommandError, Effect, FilletMethod, MeshMethod, SectionTool};
use crate::app::persist::{is_defaults_file, user_path};
use crate::app::settings::{
    BeamDisplay, BeamTool, ConsoleLayout, CursorDisplay, FontSettings, GizmoSettings, GridSettings,
    GuiColors, InputMode, MenuSettings, NavigationStyle, NodeDisplay, NodeTool, PropertiesLayout,
    SectionDisplay, SelectionWindowDisplay, SidebarLayout, SnapSettings, UnitSettings,
};
use crate::i18n::Language;
use crate::io::material_file::LibraryEntry as MaterialEntryInfo;
use crate::io::section_file::LibraryEntry;
use crate::model::{ContourClose, MaterialId, Model, SectionId};
use crate::shortcut::ShortcutBindings;
use crate::ui::section_view::SectionSelection;
use crate::viewport::{BeamVisibility, Selection, ViewProjection};

/// A command handler: receives the app snapshot and the parsed arguments.
pub(crate) type CommandFn =
    fn(&CommandContext<'_>, &[String]) -> Result<CommandOutcome, CommandError>;

/// What a command acts on.
///
/// The history records the model and never the view (`projectbrief.md`), so a verb
/// has to say which side it is on: only a [`Self::Model`] verb may return an
/// `Effect::Model`, and `run_line` refuses one from a [`Self::View`] verb instead of
/// letting an unrecorded change slip into the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Changes what the user sees: camera, palette, panels, dialogs, settings files.
    View,
    /// Changes the model - creating, moving, editing or deleting geometry.
    Model,
}

/// One command the console knows how to run.
#[derive(Debug)]
pub(crate) struct CommandSpec {
    /// Verb that selects this command, lowercase and single-word.
    pub(crate) name: &'static str,
    /// One-line syntax, printed by `usage:` errors and by `help`.
    pub(crate) usage: &'static str,
    /// What the command does, printed by `help <command>`.
    pub(crate) summary: &'static str,
    /// Whether the command changes the model (and is therefore on the undo history).
    pub(crate) scope: Scope,
    /// The implementation.
    pub(crate) run: CommandFn,
}

/// Where the settings files live, as a command sees them.
///
/// Paths rather than the store itself: a handler never touches the disk, it only
/// resolves and validates the name the user typed. Every path is `None` when the
/// platform gave no configuration folder, which is what `settings` reports as
/// unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SettingsPaths<'a> {
    /// The folder every settings file lives in.
    pub(crate) folder: Option<&'a Path>,
    /// The live settings file every change is written to (`current.toml`).
    pub(crate) current: Option<&'a Path>,
    /// The read-only file holding the defaults of this build.
    pub(crate) defaults: Option<&'a Path>,
}

impl SettingsPaths<'_> {
    /// Whether the layout exists at all.
    pub(crate) fn available(&self) -> bool {
        self.folder.is_some()
    }

    /// The file a name typed on the command line refers to.
    pub(crate) fn resolve(&self, text: &str) -> Option<PathBuf> {
        self.folder.map(|folder| user_path(folder, text))
    }

    /// Whether `path` is the read-only defaults file.
    pub(crate) fn is_defaults(&self, path: &Path) -> bool {
        self.folder
            .is_some_and(|folder| is_defaults_file(folder, path))
    }
}

/// The custom-section editor as one command sees it.
///
/// The draft is **not a model**: it is transient, and the commands that edit it describe their
/// change as view effects (`Effect::SectionPoint`, `SectionSelect`, …). What they must know to
/// validate and phrase a line is copied here: whether a draft is open, how large it is (the
/// command line names its points and lines **1-based**), what the user picked, which points a move
/// would translate, and which creation tool is in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SectionSnapshot {
    /// Whether a custom-section draft is open.
    pub(crate) open: bool,
    /// The name the open draft was started with, `None` while no draft is open.
    pub(crate) name: Option<String>,
    /// The section of the model the draft was opened from (`section edit`), `None` for a draft
    /// started with `section custom`: `section save` updates it in place, so the name is made
    /// unique against every section but that one.
    pub(crate) source: Option<SectionId>,
    /// Whether the draft holds work the project does not have: `section discard` asks before
    /// closing the editor while it does (`section unsaved save|discard|cancel`).
    pub(crate) unsaved: bool,
    /// How many points the draft holds.
    pub(crate) points: usize,
    /// How many lines the draft holds.
    pub(crate) lines: usize,
    /// How many circles the draft holds (`section radius circle <id>`).
    pub(crate) circles: usize,
    /// The lines that are arc edges (fillets and circle segments), as indices into the draft's
    /// lines (`section radius line <id>`).
    pub(crate) arcs: Vec<usize>,
    /// The picked points and lines, as indices into the draft.
    pub(crate) selection: SectionSelection,
    /// The points a move of that selection translates: the picked points and both ends of every
    /// picked line.
    pub(crate) moved: Vec<usize>,
    /// Whether the section editor is the view in front - the pane the canvas owns, whose pick
    /// `delete` removes.
    pub(crate) front: bool,
    /// The creation tool in hand, `None` in selection mode.
    pub(crate) tool: Option<SectionTool>,
    /// The construction method the circle tool holds.
    pub(crate) circle_method: CircleMethod,
    /// The construction method the arc tool holds.
    pub(crate) arc_method: ArcMethod,
    /// The corner the fillet tool holds.
    pub(crate) fillet_method: FilletMethod,
    /// Whether the section axes gizmo is shown (`section axes on`).
    pub(crate) axes: bool,
    /// Whether each line of the draft is a construction object, in draft order
    /// (`section construction`).
    pub(crate) construction_lines: Vec<bool>,
    /// Whether each circle of the draft is a construction object, in draft order.
    pub(crate) construction_circles: Vec<bool>,
    /// Whether the draft holds a tessellation - its contour is closed, so the mesh exists.
    pub(crate) mesh: bool,
    /// Whether the tessellation is painted on the canvas (`section mesh show on`).
    pub(crate) mesh_shown: bool,
    /// The construction method the mesh tool holds (`section tool mesh refine|node`).
    pub(crate) mesh_method: MeshMethod,
    /// The global target edge length of the tessellation, in metres (`section mesh density`
    /// checks its factor against it).
    pub(crate) mesh_size: f64,
    /// Whether the local-density gesture is in hand - its *select items* step or its `Factor`
    /// field (`section mesh density`).
    pub(crate) density_armed: bool,
    /// The centroid of the closed contour of the draft, in the section plane (SI metres), `None`
    /// while no closed loop encloses an area - what `section center cog` moves onto the origin.
    pub(crate) centroid: Option<DVec2>,
}

impl SectionSnapshot {
    /// Whether the open draft holds nothing at all - no point, line or circle. A modifier armed
    /// on an empty draft has nothing to act on and nothing to ask for.
    pub(crate) fn is_empty(&self) -> bool {
        self.points == 0 && self.lines == 0 && self.circles == 0
    }
}

/// The material the `Materials` tab is editing, as a command sees it.
///
/// The draft is not a model record until `material save`: what a command must know is whether
/// one is open, the name it carries, the project material it was opened from, and whether it
/// holds work the record it came from does not (`material unsaved …` asks before leaving it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MaterialSnapshot {
    /// Whether a material is being edited.
    pub(crate) open: bool,
    /// The name the draft carries, `None` while no draft is open.
    pub(crate) name: Option<String>,
    /// The project material the draft was opened from (`material edit`), `None` for a library
    /// entry or a custom material.
    pub(crate) source: Option<MaterialId>,
    /// Whether the draft holds an edit the record it came from does not.
    pub(crate) unsaved: bool,
}

/// Read-only view of the application state a command may inspect while it runs.
///
/// Commands never receive `Res`/`ResMut`; they get a copy of what they need and
/// describe their changes as [`Effect`]s instead. The selection is the one member taken
/// by value rather than borrowed - it is a handful of ids, and the `toggle` form
/// computes its answer from it.
#[derive(Clone)]
pub(crate) struct CommandContext<'a> {
    /// Colors currently applied.
    pub(crate) colors: GuiColors,
    /// Where the console currently sits.
    pub(crate) console: ConsoleLayout,
    /// Where the tool bar currently sits, which tab it shows and how wide it is.
    pub(crate) sidebar: SidebarLayout,
    /// Whether the properties panel is shown, which sheet it lists and how wide it is.
    pub(crate) properties: PropertiesLayout,
    /// How large the node markers are drawn, in centimetres.
    pub(crate) nodes: NodeDisplay,
    /// How the custom-section editor draws its points, its lines and the ring of an open point.
    pub(crate) section_display: SectionDisplay,
    /// Menu and console font sizes currently applied.
    pub(crate) fonts: FontSettings,
    /// Interface language currently applied (commands themselves stay English).
    pub(crate) language: Language,
    /// Mouse bindings of the 3D view currently applied.
    pub(crate) navigation: NavigationStyle,
    /// Corner and size of the orientation gizmo currently applied.
    pub(crate) gizmo: GizmoSettings,
    /// Background colour and opacity of the contextual menus.
    pub(crate) menu: MenuSettings,
    /// Ground grid: visibility, cell size, subdivisions and colours.
    pub(crate) grid: GridSettings,
    /// Whether the editing tools snap to the ground grid.
    pub(crate) snap: SnapSettings,
    /// The input mode of a move's vector fields (`auto`, `polar`, `relative`, `absolute`).
    pub(crate) input: InputMode,
    /// Which modelling tool is armed in the 3D view.
    pub(crate) tool: NodeTool,
    /// The beam tool: whether it is armed, and the point a beam is being drawn from.
    pub(crate) beam_tool: BeamTool,
    /// How the beams are drawn and highlighted.
    pub(crate) beams: BeamDisplay,
    /// How the crosshair of an armed creation tool is drawn: its span and colour, and
    /// the size and colour of the tool name and its coordinate fields.
    pub(crate) cursor: CursorDisplay,
    /// How the selection window is drawn: both mode colours and the fill transparency.
    pub(crate) selection_window: SelectionWindowDisplay,
    /// Which key each keyboard shortcut is bound to.
    pub(crate) shortcuts: ShortcutBindings,
    /// Display units of the project (length, angle, force).
    pub(crate) units: UnitSettings,
    /// Projection of the 3D view currently applied.
    pub(crate) projection: ViewProjection,
    /// The model as it stands, read-only: a command validates against it and
    /// describes its change as an `Effect::Model`.
    pub(crate) model: &'a Model,
    /// The nodes selected in the 3D view, as they stand.
    ///
    /// Taken by value, unlike the model: a selection is a handful of ids, and the
    /// `toggle` form has to compute its answer from it.
    pub(crate) selection: Selection,
    /// The beams whose line or profile the user hid, as they stand: what `model beam line|profile`
    /// prints and what its `toggle` form answers from.
    pub(crate) beam_visibility: BeamVisibility,
    /// The custom-section draft as it stands: whether one is open, how large it is, what the user
    /// picked in it and which tool is in hand.
    pub(crate) section: SectionSnapshot,
    /// What `section close` would add to that draft, or why there is none.
    pub(crate) section_close: Option<ContourClose>,
    /// Where the user settings files live.
    pub(crate) settings: SettingsPaths<'a>,
    /// The recent project files, most recent first.
    ///
    /// Taken by value like the selection: a handful of paths, and the `recent` form lists
    /// them on the console.
    pub(crate) recent: Vec<PathBuf>,
    /// The sections of the user library, by name: what `section user list` prints and
    /// `section user add|delete` look a name up in. The dispatcher reads the files.
    pub(crate) user_sections: Vec<LibraryEntry>,
    /// The material the `Materials` tab is editing: whether one is open, its name, the project
    /// material it was opened from and whether it holds unsaved work.
    pub(crate) material: MaterialSnapshot,
    /// The entries of the default material library: what `material default list` prints and
    /// `material load default` looks a name up in.
    pub(crate) default_materials: Vec<MaterialEntryInfo>,
    /// The entries of the user material library: what `material user list` prints and
    /// `material load user|delete` looks a name up in.
    pub(crate) user_materials: Vec<MaterialEntryInfo>,
    /// Every registered command, so `help` can list them.
    pub(crate) registry: &'a CommandRegistry,
}

/// What a successful command produced.
#[derive(Debug, Default)]
pub(crate) struct CommandOutcome {
    /// Lines to print in the console.
    pub(crate) lines: Vec<String>,
    /// Changes to apply once the command returned.
    pub(crate) effects: Vec<Effect>,
}

impl CommandOutcome {
    /// An outcome that only prints `text`.
    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self {
            lines: vec![text.into()],
            effects: Vec::new(),
        }
    }

    /// Adds a printed line.
    pub(crate) fn line(mut self, text: impl Into<String>) -> Self {
        self.lines.push(text.into());
        self
    }

    /// Adds an effect applied after the command returns.
    pub(crate) fn effect(mut self, effect: Effect) -> Self {
        self.effects.push(effect);
        self
    }
}

/// The registered commands, sorted by name.
#[derive(Resource, Debug)]
pub(crate) struct CommandRegistry {
    specs: Vec<CommandSpec>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self {
            specs: super::builtin::specs(),
        }
    }
}

impl CommandRegistry {
    /// Looks up a verb; the parser already lowercased it.
    pub(crate) fn find(&self, name: &str) -> Option<&CommandSpec> {
        self.specs.iter().find(|spec| spec.name == name)
    }

    /// Every command, in the order `help` lists them.
    pub(crate) fn specs(&self) -> &[CommandSpec] {
        &self.specs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_verb_is_registered_once() {
        let registry = CommandRegistry::default();
        for spec in registry.specs() {
            let duplicates = registry
                .specs()
                .iter()
                .filter(|other| other.name == spec.name)
                .count();
            assert_eq!(duplicates, 1, "verb {} is registered twice", spec.name);
        }
    }

    #[test]
    fn verbs_are_lowercase_single_words() {
        let registry = CommandRegistry::default();
        for spec in registry.specs() {
            assert_eq!(spec.name, spec.name.to_lowercase(), "{}", spec.name);
            assert!(!spec.name.contains(' '), "{}", spec.name);
            assert!(spec.usage.starts_with(spec.name), "{}", spec.usage);
        }
    }

    #[test]
    fn lookup_matches_the_whole_verb_only() {
        let registry = CommandRegistry::default();
        assert!(registry.find("console").is_some());
        assert!(registry.find("conso").is_none());
        assert!(registry.find("CONSOLE").is_none());
    }

    /// Verbs documented in `docs/commands.md`, in the order the file lists them.
    fn documented_verbs(reference: &str) -> Vec<&str> {
        reference
            .lines()
            .filter_map(|line| line.strip_prefix("### `"))
            .filter_map(|line| line.split('`').next())
            .collect()
    }

    #[test]
    fn only_the_verbs_that_change_the_model_are_declared_as_such() {
        let registry = CommandRegistry::default();
        let model_scoped: Vec<&str> = registry
            .specs()
            .iter()
            .filter(|spec| spec.scope == Scope::Model)
            .map(|spec| spec.name)
            .collect();
        // `model` edits the structure, `section` and `material` add and edit the profiles and the
        // materials the groups are made of, `delete` removes what the selection names and `file`
        // imports geometry: all five can change the model, so all five are recorded on the undo
        // history.
        assert_eq!(
            model_scoped,
            ["delete", "file", "model", "section", "material"]
        );

        // The history verbs act on the history, never on the model: reverting a
        // change must not record itself as a change.
        for verb in ["undo", "redo"] {
            let spec = registry.find(verb).expect("the verb is registered");
            assert_eq!(spec.scope, Scope::View, "{verb}");
        }
        // `select` is view state too: it names objects, it never edits them.
        assert_eq!(
            registry.find("select").expect("registered").scope,
            Scope::View
        );
    }

    #[test]
    fn the_command_reference_matches_the_registry() {
        let reference = crate::command::COMMAND_REFERENCE;
        let registry = CommandRegistry::default();
        let documented = documented_verbs(reference);
        let registered: Vec<&str> = registry.specs().iter().map(|spec| spec.name).collect();

        // Same verbs, same order: `help`, the console and `docs/commands.md`
        // must describe one and the same command set.
        assert_eq!(
            documented, registered,
            "docs/commands.md is out of date with CommandRegistry"
        );
    }
}
