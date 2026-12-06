//! Application icon: window/taskbar icon and platform hand-off.
//!
//! Bevy 0.20 no longer exposes `Window::icon`, so the icon is pushed straight
//! to the underlying `winit` window through the [`WINIT_WINDOWS`] thread-local.
//! The PNG is embedded in the binary with `include_bytes!` and decoded once at
//! startup, so the window gets its icon even if the resource folder is missing
//! or the process is started from another working directory.
//!
//! Per-platform behaviour:
//!
//! - **Windows**: winit sets `ICON_SMALL` (title bar and taskbar button). The
//!   large icons (Explorer, Alt+Tab) come from the `RT_GROUP_ICON` resource that
//!   `build.rs` embeds from `res/icons/app/rfea.ico`.
//! - **Linux/X11**: winit sets `_NET_WM_ICON`, which the window manager reads
//!   for the taskbar and window switcher.
//! - **Linux/Wayland**: runtime icons are unsupported by `winit`; the desktop
//!   shell resolves the icon from `res/packaging/linux/rfea.desktop` through the
//!   window's `app_id` (set from `Window::name`, see `app::AppShellPlugin`).
//! - **macOS**: runtime icons are unsupported by `winit`; the Finder/Dock icon
//!   comes from the `.app` bundle (`res/icons/app/rfea.icns`).

use anyhow::{Result, anyhow};
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::NonSendMarker;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;
use winit::window::Icon;

/// PNG embedded in the executable and used for the window/taskbar icon.
///
/// Generated from `res/icons/app/png/` (see `cargo run --bin gen_app_icons`);
/// 256 px scales down cleanly for every window-manager icon size.
const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../res/icons/app/png/rfea_256.png");

/// Icon decoded from [`WINDOW_ICON_PNG`], plus whether it reached the window.
#[derive(Resource, Default)]
struct AppIcon {
    icon: Option<Icon>,
    applied: bool,
}

/// Composes the app-icon handling for the primary window.
pub struct AppIconPlugin;

impl Plugin for AppIconPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppIcon>()
            .add_systems(Startup, decode_app_icon)
            .add_systems(Update, apply_app_icon);
    }
}

/// Decodes the embedded PNG once, while no window has been created yet.
fn decode_app_icon(mut app_icon: ResMut<AppIcon>) {
    match decode_png(WINDOW_ICON_PNG) {
        Ok(icon) => app_icon.icon = Some(icon),
        // A missing icon is cosmetic: report it and keep running.
        Err(error) => error!("window icon disabled: {error:#}"),
    }
}

/// Hands the icon to the `winit` window as soon as it exists.
///
/// Bevy 0.20 keeps the `!Send` `winit` windows in the [`WINIT_WINDOWS`]
/// thread-local instead of a non-send resource, and only the main thread may
/// touch them. `NonSendMarker` both pins this system to the main thread and
/// makes the scheduler skip it when it is not running there.
fn apply_app_icon(
    mut app_icon: ResMut<AppIcon>,
    primary: Query<Entity, With<PrimaryWindow>>,
    _main_thread: NonSendMarker,
) {
    if app_icon.applied {
        return;
    }
    let Some(icon) = app_icon.icon.clone() else {
        return;
    };
    let Some(entity) = primary.iter().next() else {
        return;
    };

    // The window may not exist yet during the first frames, so `applied` stays
    // false and the system retries on the next pass.
    app_icon.applied = WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.get_window(entity) else {
            return false;
        };
        window.set_window_icon(Some(icon));
        true
    });
}

/// Decodes PNG bytes into a 32-bit RGBA `winit` window icon.
///
/// # Errors
///
/// Fails if the PNG cannot be decoded, decodes to a format other than RGBA8, or
/// has inconsistent dimensions.
fn decode_png(bytes: &[u8]) -> Result<Icon> {
    let image = Image::from_buffer(
        bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::Default,
        RenderAssetUsages::MAIN_WORLD,
    )?;

    let rgba = image
        .convert(TextureFormat::Rgba8UnormSrgb)
        .ok_or_else(|| {
            anyhow!(
                "unsupported pixel format {:?}",
                image.texture_descriptor.format
            )
        })?;
    let (width, height) = (rgba.width(), rgba.height());
    let data = rgba
        .data
        .ok_or_else(|| anyhow!("decoded image has no CPU-side pixel data"))?;

    Ok(Icon::from_rgba(data, width, height)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_window_icon_decodes_to_rgba() {
        decode_png(WINDOW_ICON_PNG).expect("embedded app icon must be a valid PNG");
    }
}
