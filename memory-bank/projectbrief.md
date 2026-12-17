# rFEA

## Project rules (STRICT)

- Open source project that should use only open source resources and library
- Base language should be RUST
- Project aims to be multi platform: windows, linux, macOS
- UI should be minimalist. 
- a command line interface (separated windows that could be moved and hidden) should display the user inputs
- **Command-first (STRICT):** every application action is implemented as a command *before* any
  GUI control exists; the control is then bound to that command and never implements behaviour of
  its own (see `.clinerules/40-command-first.md`).
- **`docs/commands.md` is authoritative:** it lists every command, its arguments and its GUI
  binding, and must be updated in the same change as the code. A unit test fails when the file and
  `CommandRegistry` disagree.
- **Undo/redo covers changes, never the view (STRICT):** every action that changes the geometry -
  the model (creating or editing nodes, members, groups, sections, …) **or the transient
  custom-section draft being edited** (lines, points, circles, fillets, moves, deletions,
  `Center on CoG`, the draft's mesh edits) - is recorded on the undo stack (`Edit ▸ Undo` = `undo`,
  `Edit ▸ Redo` = `redo`); a view-only action (camera, projection, grid display, panel layout,
  colours, fonts, language, dialogs, and in the section editor the selection, the tool in hand,
  `section axes`, `section mesh show`) never is. See `memory-bank/systemPatterns.md` ->
  *Undo/redo is for changes (the model and the section draft), never for the view*.
- **The project document is versioned (STRICT):** `file open|save|save as` read and write one
  `.rfea` TOML file holding the model, the current group, the project units, the grid's
  project-level fields and the reserved sections of the features still to come (`sections`,
  `materials`, `supports`, `loads`, `load-combos`, `joints`, `results`). `version` is the first
  key, a file from a newer rFEA is refused, and an open replaces the model and clears the undo
  history. See `docs/project-file.md`.
- **Localization (STRICT):** the interface chrome is translated (English, French) from compile-time
  `res/i18n/*.toml`; **commands, arguments, usage lines and all console output stay English** in every
  language (see `.clinerules/50-localization.md`).
- **No explanatory text in the GUI (STRICT):** a control shows its own name/value and nothing else -
  no helper sentences, no description lines, no placeholder prose. Explanations live in `docs/`, the
  console log and `CommandError`; interface prose is added only on explicit request (see
  `.clinerules/20-bevy.md` → *UI Copy*).
- **Two chrome colours (STRICT):** `background frame color` (`#181818`) is what every bar, strip, dialog
  frame and inactive tab is drawn on; `background dialog color` (`#303030`) is the surface of the open tab
  and the content it opens, so an open tab runs into its content like a real tab. Both are user settings
  (`colors set frame|dialog`), never hard-coded (see `.clinerules/20-bevy.md` → *Colour scheme*).
- **One drag edge colour (STRICT):** `drag edge color` (`#CCCCCC`, `colors set edge`) is the highlight of
  **every** edge the user can drag (tile separators, the console panel fallback, the tool sidedock); a
  new draggable edge reuses it.
- **Tiled workspace (STRICT):** the menu strip and the status bar stay fixed; the room between them is
  an `egui_tiles` tree of five panes - the 3D view, the console, the tool sidedock and the two model
  sheets. A pane is dragged by its tab and sized by the separators; the arrangement and the shares are
  view state persisted in `[tiles]`, and `layout reset` restores the default workspace.
- Project architecture should be divided by subsystem with separated folder to be able to isolate the subsystem during the development to get focus on the current items
- Plugin interface to run scripts (python), and develop at a later stage modules. Interface shall be documented with example and boilerplate so that the community could developp their own modules

## Project description

rFEA is an application to do quick structure design and simple finite element analysis. it should behave easy to manipulate for quick design and should then propose tools to go deeper in the analysis if required.

As a very base, it should behave like RDM7 software but with a more user friendly GUI and workflows.

It should also propose a plugin interface, and as all the actions shall be done by commands, with a command line interface, script should be proposed to help the user



## Scope

**In scope (v0.x)**

- Quick structural design: 2D/3D frames, members, supports, loads.
- Simple linear FEA with results visualization (deflections, reactions, diagrams).
- Scriptable command line interface: every GUI action has an equivalent CLI command.
- Plugin interface for Python scripts, later native modules, with docs + boilerplate.

**Out of scope (for now)**

- Certification-grade nonlinear / contact / dynamic analysis.
- Cloud services, licensing servers, closed-source dependencies.
- Audio, and physics/game logic inside the desktop shell.

## Tech baseline

Rust (edition 2024) + Bevy 0.20 (rendering and windowing only) + bevy_egui 0.43
(egui 0.36), GPL-3.0. Exact versions, feature list and commands live in `techContext.md`.

## Architecture in one line

One folder per subsystem under `src/`; `main.rs` only composes Bevy plugins; every user
action flows through a shared command bus used by both the GUI and the CLI.

## Memory Bank

`progress.md` - what works, what is left, known issues. `systemPatterns.md` - architecture, technical decisions, component map, critical
paths. `techContext.md` - stack, setup, commands, constraints. `productContext.md` - why the
product exists. `activeContext.md` - current focus, decisions, next steps.
