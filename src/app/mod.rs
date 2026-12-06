//! Application shell: window configuration, scheduling mode and global settings.
//!
//! Only windowing + rendering plugins are composed here (no audio, physics or
//! other game-oriented plugins), and the scheduler is put into the event-driven
//! low-power mode so the process idles at ~0% CPU/GPU.

use std::time::Duration;

use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy::winit::{UpdateMode, WinitSettings};

use crate::viewport::ViewportPlugin;

/// Background color used to clear the viewport.
const BACKGROUND: Color = Color::srgb(0.06, 0.07, 0.09);

/// How long an idle application may sleep before being woken for bookkeeping.
///
/// Event-driven apps are woken immediately by input, so this only controls the
/// "nothing has happened for a long time" tick.
const IDLE_SLEEP: Duration = Duration::from_secs(60);

/// Initial window size in physical pixels.
const WINDOW_SIZE: (u32, u32) = (1280, 720);

/// Composes the desktop shell: window, idle scheduling and the 3D viewport.
pub struct AppShellPlugin;

impl Plugin for AppShellPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(BACKGROUND))
            // Reactive low power for both focus states: the app sleeps until an
            // event arrives, and mutating systems emit `RequestRedraw` when the
            // screen actually needs to be redrawn.
            .insert_resource(WinitSettings {
                focused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
                unfocused_mode: UpdateMode::reactive_low_power(IDLE_SLEEP),
            })
            .add_plugins(DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "rFEA".to_string(),
                    resolution: WindowResolution::new(WINDOW_SIZE.0, WINDOW_SIZE.1),
                    ..default()
                }),
                ..default()
            }))
            .add_plugins(ViewportPlugin);
    }
}
