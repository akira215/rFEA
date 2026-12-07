//! Command table: the static list of verbs, their usage text and their handlers.

use std::path::Path;

use bevy::prelude::*;

use super::{CommandError, Effect};
use crate::app::settings::{
    ConsoleLayout, FontSettings, GizmoSettings, GridSettings, GuiColors, MenuSettings,
    NavigationStyle,
};
use crate::i18n::Language;
use crate::viewport::ViewProjection;

/// A command handler: receives the app snapshot and the parsed arguments.
pub(crate) type CommandFn =
    fn(&CommandContext<'_>, &[String]) -> Result<CommandOutcome, CommandError>;

/// One command the console knows how to run.
#[derive(Debug)]
pub(crate) struct CommandSpec {
    /// Verb that selects this command, lowercase and single-word.
    pub(crate) name: &'static str,
    /// One-line syntax, printed by `usage:` errors and by `help`.
    pub(crate) usage: &'static str,
    /// What the command does, printed by `help <command>`.
    pub(crate) summary: &'static str,
    /// The implementation.
    pub(crate) run: CommandFn,
}

/// Read-only view of the application state a command may inspect while it runs.
///
/// Commands never receive `Res`/`ResMut`; they get a copy of what they need and
/// describe their changes as [`Effect`]s instead.
#[derive(Clone, Copy)]
pub(crate) struct CommandContext<'a> {
    /// Colors currently applied.
    pub(crate) colors: GuiColors,
    /// Where the console currently sits.
    pub(crate) console: ConsoleLayout,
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
    /// Projection of the 3D view currently applied.
    pub(crate) projection: ViewProjection,
    /// Where the settings file lives, `None` when nothing can be persisted.
    pub(crate) config_path: Option<&'a Path>,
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
