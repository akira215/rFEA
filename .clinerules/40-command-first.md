# Command-First Application Logic (STRICT)

Every application action is a **command first**, and the GUI control is **wired to the command**
afterwards. A widget never implements behaviour of its own.

## The rule

- **Command first, GUI second.** An action is implemented as a command in
  `src/command/builtin.rs` (registered in `CommandRegistry`) before any widget exists. The GUI
  control is then *bound*: it writes a `CommandRequest` (`MessageWriter<CommandRequest>`,
  `CommandRequest::new("console toggle")`) and nothing else.
- **No back doors.** Systems and widgets never write command-owned state (`GuiColors`,
  `ConsoleLayout`, domain model, solver state, …) directly. `dispatch_commands` in
  `src/command/mod.rs` is the single writer, through `Effect` values.
- **Model changes are `Effect::Model`.** A verb that changes the structure is declared
  `Scope::Model` in its `CommandSpec` and returns `Effect::Model { edit, label }` - the reversible
  `ModelEdit` plus the line it printed, which `undo` echoes. `dispatch_commands` applies it through
  `Model::apply` and records it on the undo history in the same step, and `run_line` refuses a model
  effect from a `Scope::View` verb, so no change can escape the history.
- **Section-draft edits are recorded too.** The custom-section editor's draft is transient (not in
  the model until `section save`), yet every edit of it - a line, point, circle, fillet/chamfer,
  close, move, rotate, scale, symmetry, copy, offset, `section construction`, `delete`,
  `section center cog`, and the mesh size/generate/clear/density edits -
  goes on the same undo history through `record_draft_change` in `dispatch_commands`: the draft's
  state before and after the edit (`DraftState`) and the line the command printed. `undo`/`redo`
  restore the draft through `SectionView::restore_draft`; a command that changed nothing records
  nothing, opening another draft forgets its edits (`History::forget_draft`), and a view effect
  (selection, tool in hand, `section axes`, `section mesh show`) is never recorded.
- **Every command is typeable.** Verb, arguments and defaults must be usable from the console
  prompt. If a feature cannot be expressed as a command line, the design is wrong - fix the
  design, never add a GUI-only path.
- **Pure handlers.** A handler is a plain
  `fn(&CommandContext<'_>, &[String]) -> Result<CommandOutcome, CommandError>`: no `Res`/`ResMut`,
  no ECS queries, no I/O, no egui. Changes are described as `Effect`, failures as `CommandError`
  (rendered as console lines with the `! ` prefix, never as panics).
- **One owner per effect.** A new `Effect` variant is handled in `dispatch_commands` and, when the
  state belongs to another subsystem, that subsystem consumes the request (resource or `Message`)
  instead of `src/command` reaching into its internals.

## Definition of done for one action

1. `CommandSpec` entry (`name`, `usage`, `summary`, handler) in `src/command/builtin.rs`.
2. Handler with argument validation, returning printed lines and/or `Effect`s.
3. Dispatcher support for every new `Effect`.
4. Unit tests: happy path, wrong arguments, unknown sub-command, effect payload.
5. **`docs/commands.md` updated in the same change** (usage, arguments, examples, GUI binding).
   `cargo test` fails until the reference and `CommandRegistry` agree.
6. Only then bind the GUI (menu item, button, checkbox, dialog `OK`) to the command string.
7. Record the GUI binding in `docs/commands.md` so the mapping stays auditable.

## Allowed direct writes (transient UI state only)

- Widget-owned transients: dialog `draft`/preview, console prompt buffer + history + focus,
  scroll offsets, hover/highlight flags.
- Direct-manipulation gestures: the console resize drag writes `ConsoleLayout.size` while the
  pointer moves (one command per frame would flood the log). It stays consistent because
  `console size` writes the same field.
- Anything that mutates *application* state (model, solver, view/theme colors, inspectable layout)
  goes through a command, even when a widget initiates it.

## Reference

- `docs/commands.md` is the authoritative user-facing list of every command, its arguments and its
  GUI binding. It is part of the deliverable: a change that adds, renames or removes a command is
  incomplete without it.
- The console `help` output and `docs/commands.md` must describe the same verb set, in the same
  order; a unit test in `src/command/registry.rs` enforces this at `cargo test` time.
