//! rFEA - quick structural design and simple finite element analysis.
//!
//! The binary is a thin entrypoint: it builds the [`App`] and composes the
//! subsystem plugins. All behaviour lives in the subsystem modules.

mod app;
mod command;
mod i18n;
mod io;
mod model;
mod shortcut;
mod ui;
mod viewport;

// Dynamic linking is a development-only setting: it needs `bevy_dylib.dll` - and
// the toolchain's dynamic `std-<hash>.dll`, which `build.rs` copies beside it -
// next to the executable, so a release build must opt out of it explicitly.
#[cfg(all(feature = "dev-dynamic-linking", not(debug_assertions)))]
compile_error!(
    "`dev-dynamic-linking` is development-only (it needs bevy_dylib.dll next to the \
     executable). Build release without it: cargo build --release --no-default-features"
);

use bevy::prelude::*;

fn main() -> AppExit {
    App::new().add_plugins(app::AppShellPlugin).run()
}
