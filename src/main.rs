//! rFEA - quick structural design and simple finite element analysis.
//!
//! The binary is a thin entrypoint: it builds the [`App`] and composes the
//! subsystem plugins. All behaviour lives in the subsystem modules.

mod app;
mod ui;
mod viewport;

use bevy::prelude::*;

fn main() -> AppExit {
    App::new().add_plugins(app::AppShellPlugin).run()
}
