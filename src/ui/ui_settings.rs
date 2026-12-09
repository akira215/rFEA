//! `Settings ▸ UI Settings…`: a modal with `Colors`, `Fonts`, `Language`,
//! `View control`, `Gizmo`, `Context menu` and `Grid` tabs.
//!
//! Edits are previewed live: the drafts are copied into [`GuiColors`],
//! [`FontSettings`], [`Language`], [`NavigationStyle`], [`GizmoSettings`],
//! [`MenuSettings`] and [`GridSettings`] on every change, so the viewport
//! background, the frame clear color, the console, the size of the menu text, the
//! language, the mouse bindings of the 3D view, the corner and size of the
//! orientation gizmo, the appearance of the contextual menus and the ground grid
//! follow the controls while the dialog is open. Cancel - or `Esc`, or a click on
//! the backdrop - puts back the values that were applied when the dialog opened.
//!
//! `OK` does not write anything itself: it sends the accepted colors, font sizes,
//! language, navigation style, gizmo placement, context menu appearance and grid
//! settings to the command bus, so the console log contains the exact lines that
//! reproduce them.
//!
//! The dialog is a modal, so egui centres it. The user can move it out of the way
//! by dragging its title bar: that drag writes [`UiSettingsDialog::offset`], a
//! widget-owned transient (it is neither a setting nor persisted), and the dialog
//! opens centred again the next time.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::egui::widgets::color_picker::{Alpha, color_edit_button_srgba};
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::{
    BackgroundMode, FONT_SIZE_MAX, FONT_SIZE_MIN, FontSettings, GIZMO_SIZE_MAX, GIZMO_SIZE_MIN,
    GRID_FADE_MAX, GRID_FADE_MIN, GRID_SCALE_MAX, GRID_SCALE_MIN, GRID_SUBDIVISION_MAX,
    GRID_SUBDIVISION_MIN, GizmoCorner, GizmoSettings, GradientDirection, GridColorTarget,
    GridSettings, GuiColors, MENU_OPACITY_MAX, MENU_OPACITY_MIN, MenuSettings, NavigationStyle,
};
use crate::command::{
    CommandRequest, color_commands, font_commands, gizmo_commands, grid_commands, language_command,
    menu_commands, navigation_command,
};
use crate::i18n::{Language, Translations};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents in egui points.
///
/// Wide enough for the four-column navigation table of the `View control` tab and
/// for the seven tab labels on one row.
const DIALOG_WIDTH: f32 = 560.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_ui_settings_modal";

/// Id of the gradient direction combo box.
const DIRECTION_COMBO_ID: &str = "rfea_gradient_direction";

/// Id of the 3D navigation style listbox.
const NAVIGATION_COMBO_ID: &str = "rfea_navigation_style";

/// Id of the table explaining the navigation styles.
const NAVIGATION_TABLE_ID: &str = "rfea_navigation_table";

/// Id of the 2x2 gizmo corner picker.
const CORNER_GRID_ID: &str = "rfea_gizmo_corner_grid";

/// Id of the ground-grid colour table.
const GRID_COLORS_ID: &str = "rfea_grid_colors";

/// Tab selected in the dialog.
///
/// This is widget-owned transient state: it survives closing and reopening the
/// dialog, but it is not a setting and is never persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsTab {
    /// Background and console colors.
    #[default]
    Colors,
    /// Size of the UI text.
    Fonts,
    /// Interface language.
    Language,
    /// Mouse bindings of the 3D view.
    ViewControl,
    /// Corner and size of the orientation gizmo.
    Gizmo,
    /// Background colour and opacity of the contextual menus.
    ContextMenu,
    /// Visibility, cell size, subdivisions and colours of the ground grid.
    Grid,
}

impl SettingsTab {
    /// Every tab, in the order the tab row lists them.
    const ALL: [Self; 7] = [
        Self::Colors,
        Self::Fonts,
        Self::Language,
        Self::ViewControl,
        Self::Gizmo,
        Self::ContextMenu,
        Self::Grid,
    ];

    /// Translated label of the tab.
    fn label(self, t: &Translations) -> &'static str {
        match self {
            Self::Colors => t.tab_colors,
            Self::Fonts => t.tab_fonts,
            Self::Language => t.tab_language,
            Self::ViewControl => t.tab_view_control,
            Self::Gizmo => t.tab_gizmo,
            Self::ContextMenu => t.tab_context_menu,
            Self::Grid => t.tab_grid,
        }
    }
}

/// Open state plus the pending edit of the UI settings dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct UiSettingsDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    ///
    /// This is widget-owned transient state: the title-bar drag writes it (it is
    /// how egui's centred modal is moved) and [`Self::open`] puts it back to
    /// `ZERO`, so the dialog always opens centred. It is never persisted - where a
    /// dialog was left is not a setting.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre
    /// of the dialog; `None` unless a drag is running.
    ///
    /// The drag is *not* an accumulated per-frame delta: keeping the grab point
    /// lets the dialog be placed from the pointer before it is laid out, so it is
    /// drawn where the pointer is in the same frame - like a desktop window -
    /// instead of trailing it by a frame.
    grab: Option<egui::Vec2>,
    /// Tab shown by the last layout pass.
    tab: SettingsTab,
    /// Colors being edited, previewed live into [`GuiColors`].
    draft: GuiColors,
    /// Colors as applied when the dialog opened, restored when it is cancelled.
    applied: GuiColors,
    /// Font settings being edited, previewed live into [`FontSettings`].
    draft_fonts: FontSettings,
    /// Font settings as applied when the dialog opened, restored on cancel.
    applied_fonts: FontSettings,
    /// Language being edited, previewed live into [`Language`].
    draft_language: Language,
    /// Language as applied when the dialog opened, restored on cancel.
    applied_language: Language,
    /// Navigation style being edited, previewed live into [`NavigationStyle`].
    draft_navigation: NavigationStyle,
    /// Navigation style as applied when the dialog opened, restored on cancel.
    applied_navigation: NavigationStyle,
    /// Gizmo placement being edited, previewed live into [`GizmoSettings`].
    draft_gizmo: GizmoSettings,
    /// Gizmo placement as applied when the dialog opened, restored on cancel.
    applied_gizmo: GizmoSettings,
    /// Contextual menu appearance being edited, previewed into [`MenuSettings`].
    draft_menu: MenuSettings,
    /// Contextual menu appearance as applied when the dialog opened, restored on
    /// cancel.
    applied_menu: MenuSettings,
    /// Ground grid being edited, previewed live into [`GridSettings`].
    draft_grid: GridSettings,
    /// Ground grid as applied when the dialog opened, restored on cancel.
    applied_grid: GridSettings,
}

impl UiSettingsDialog {
    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the dialog on a copy of the currently applied settings.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open(
        &mut self,
        colors: GuiColors,
        fonts: FontSettings,
        language: Language,
        navigation: NavigationStyle,
        gizmo: GizmoSettings,
        menu: MenuSettings,
        grid: GridSettings,
    ) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.draft = colors;
        self.applied = colors;
        self.draft_fonts = fonts;
        self.applied_fonts = fonts;
        self.draft_language = language;
        self.applied_language = language;
        self.draft_navigation = navigation;
        self.applied_navigation = navigation;
        self.draft_gizmo = gizmo;
        self.applied_gizmo = gizmo;
        self.draft_menu = menu;
        self.applied_menu = menu;
        self.draft_grid = grid;
        self.applied_grid = grid;
    }

    /// Closes the dialog and keeps the edited values.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Puts the draft of the visible tab back to the defaults.
    ///
    /// Only the visible tab is touched, so a reset cannot silently discard an edit
    /// the user is still working on in another tab. Nothing is applied here: the
    /// dialog only edits drafts, and `OK` sends the canonical commands that make the
    /// values take effect.
    fn reset_draft(&mut self) {
        match self.tab {
            SettingsTab::Colors => self.draft = GuiColors::default(),
            SettingsTab::Fonts => self.draft_fonts = FontSettings::default(),
            SettingsTab::Language => self.draft_language = Language::default(),
            SettingsTab::ViewControl => self.draft_navigation = NavigationStyle::default(),
            SettingsTab::Gizmo => self.draft_gizmo = GizmoSettings::default(),
            SettingsTab::ContextMenu => self.draft_menu = MenuSettings::default(),
            SettingsTab::Grid => self.draft_grid = GridSettings::default(),
        }
    }

    /// Closes the dialog and puts the values back to what they were on open.
    #[allow(clippy::too_many_arguments)]
    fn cancel(
        &mut self,
        colors: &mut GuiColors,
        fonts: &mut FontSettings,
        language: &mut Language,
        navigation: &mut NavigationStyle,
        gizmo: &mut GizmoSettings,
        menu: &mut MenuSettings,
        grid: &mut GridSettings,
    ) {
        *colors = self.applied;
        *fonts = self.applied_fonts;
        *language = self.applied_language;
        *navigation = self.applied_navigation;
        *gizmo = self.applied_gizmo;
        *menu = self.applied_menu;
        *grid = self.applied_grid;
        self.open = false;
    }

    /// The offset that places the dialog in this frame, as a displacement from the
    /// centre of the view.
    ///
    /// While the title bar is held the position is derived from the pointer, not
    /// from a delta accumulated over frames: the button grabbed the handle at
    /// `grab` (pointer minus the dialog centre), so wherever the pointer is now is
    /// where the dialog belongs - and this is computed *before* the modal is laid
    /// out, so the dialog is drawn there in this very frame. That is what makes the
    /// move keep up with the pointer like a desktop window instead of trailing it.
    fn placement(&self, pointer: Option<egui::Pos2>, view_centre: egui::Pos2) -> egui::Vec2 {
        modal_drag::placement(self.offset, self.grab, pointer, view_centre)
    }

    /// Records where the frame actually put the dialog, and re-anchors a running
    /// drag on it.
    ///
    /// `centre` is the rect the area reached, which egui clamps to the window: the
    /// stored offset follows it, so the dialog opens where it was left and cannot be
    /// left outside the window; and because the grab is re-anchored on the position
    /// the clamp allowed, pushing the title bar past the edge leaves no dead zone to
    /// drag back through.
    fn follow(&mut self, centre: egui::Pos2, view_centre: egui::Pos2, pointer: Option<egui::Pos2>) {
        modal_drag::follow(
            &mut self.offset,
            &mut self.grab,
            centre,
            view_centre,
            pointer,
        );
    }
}

/// The area of the settings modal, moved by `offset` from the centred position.
///
/// A modal is centred by egui, so the title-bar drag is expressed as this
/// displacement: `ZERO` is the centre of the view, which is where the dialog
/// opens. Egui still constrains the area to the window, so the dialog cannot be
/// dragged out of sight.
fn dialog_area(offset: egui::Vec2) -> egui::Area {
    modal_drag::modal_area(egui::Id::new(MODAL_ID), offset)
}

/// Id of the title-bar move handle of the dialog.
///
/// The id is fixed instead of being the id egui gives the title row, because the
/// running drag is read back *before* the modal is laid out - that is what lets
/// the dialog be placed from the pointer in the same frame it moves.
fn drag_handle_id() -> egui::Id {
    modal_drag::drag_handle_id(egui::Id::new(MODAL_ID))
}

/// Draws the title row of the dialog and makes it the move handle.
///
/// The whole row - not just the text - is the handle, and it only senses *drags*,
/// so the controls below keep their own gestures. The cursor turns into a grab
/// hand while the pointer is over it, so the handle is discoverable.
fn drag_title(ui: &mut egui::Ui, title: &str) {
    modal_drag::drag_title(ui, drag_handle_id(), title);
}

/// Draws the UI settings dialog and previews the drafts while the user edits them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ui_settings_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<UiSettingsDialog>,
    mut colors: ResMut<GuiColors>,
    mut fonts: ResMut<FontSettings>,
    mut language: ResMut<Language>,
    mut navigation: ResMut<NavigationStyle>,
    mut gizmo: ResMut<GizmoSettings>,
    mut menu: ResMut<MenuSettings>,
    mut grid: ResMut<GridSettings>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    // The dialog draws itself in the language being previewed.
    let t = (*language).translations();

    // Button presses are collected instead of acted on inside the closure, so the
    // resources are only mutated once the egui pass is over.
    let mut reset = false;
    let mut accept = false;
    let mut cancel = false;

    // The title bar is the move handle. A running drag is read here, *before* the
    // modal is laid out, and the placement comes from the pointer: that is what
    // makes the dialog follow the pointer in the frame it moves - a desktop window
    // does not trail the cursor.
    let handle_id = drag_handle_id();
    let dragging = ctx.is_being_dragged(handle_id);
    // The gesture started or ended this frame: the cursor and the paint must be
    // refreshed once even when the dialog does not move. A running drag is what
    // `grab` remembers between frames, so it is also how the previous frame is read.
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        // The gesture is over (or has not started): it no longer owns the position.
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = dialog.placement(pointer, view_centre);
    let before = dialog.offset;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(dialog_area(placement))
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            // The title and the tab row sit on the chrome frame surface ...
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            drag_title(ui, t.ui_settings_title);
            ui.separator();

            // ... and the open tab is joined to the body below it, which is the one
            // raised surface: no gap between the two, so the tab looks like the tab
            // of that body.
            let spacing = ui.spacing().item_spacing;
            ui.spacing_mut().item_spacing.y = 0.0;
            tab_row(ui, &mut dialog.tab, *colors, t);

            // Read once, so the panes never borrow the field the tab row mutated.
            let tab = dialog.tab;
            chrome::body(ui, *colors, |ui| {
                match tab {
                    SettingsTab::Colors => colors_tab(ui, &mut dialog.draft, t),
                    SettingsTab::Fonts => fonts_tab(ui, &mut dialog.draft_fonts, t),
                    SettingsTab::Language => language_tab(ui, &mut dialog.draft_language, t),
                    SettingsTab::ViewControl => {
                        view_control_tab(ui, &mut dialog.draft_navigation, t);
                    }
                    SettingsTab::Gizmo => gizmo_tab(ui, &mut dialog.draft_gizmo, t),
                    SettingsTab::ContextMenu => context_menu_tab(ui, &mut dialog.draft_menu, t),
                    SettingsTab::Grid => grid_tab(ui, &mut dialog.draft_grid, t),
                }

                ui.separator();

                ui.horizontal(|ui| {
                    reset = ui.button(t.button_reset).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        accept = ui.button(t.button_ok).clicked();
                        cancel = ui.button(t.button_cancel).clicked();
                    });
                });
            });
            ui.spacing_mut().item_spacing.y = spacing.y;
        });

    if reset {
        // Reset only what the visible tab edits, so a font reset cannot silently
        // discard a color edit the user is still working on.
        dialog.reset_draft();
    }
    // `Esc` and a click on the backdrop both close the modal.
    if modal.should_close() {
        cancel = true;
    }

    // Settle the frame. While the title bar is held, the dialog remembers where it
    // ended up and where the pointer grabbed it (re-anchored on the position egui's
    // constrain allowed, so an overshoot at the window edge leaves nothing to drag
    // back through); on release the grab is forgotten, so the stored offset is what
    // the next move starts from.
    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    // Only a move - or the start/end of the gesture - needs a repaint: a reactive
    // app must not spin while the title bar is merely held.
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if dialog.draft != *colors {
        *colors = dialog.draft;
        redraw.write(RequestRedraw);
    }
    if dialog.draft_fonts != *fonts {
        *fonts = dialog.draft_fonts;
        redraw.write(RequestRedraw);
    }
    if dialog.draft_language != *language {
        // A language change repaints the whole dialog, so it previews itself.
        *language = dialog.draft_language;
        redraw.write(RequestRedraw);
    }
    if dialog.draft_navigation != *navigation {
        // The camera reads the resource, so the new chords can be tried with the
        // dialog still open; `Cancel` puts the previous style back.
        *navigation = dialog.draft_navigation;
        redraw.write(RequestRedraw);
    }
    if dialog.draft_gizmo != *gizmo {
        // The overlay draws itself from the resource, so the new corner and size
        // are previewed live; `Cancel` puts the previous placement back.
        *gizmo = dialog.draft_gizmo.clamped();
        redraw.write(RequestRedraw);
    }
    if dialog.draft_menu != *menu {
        // The next contextual menu the user opens uses the new appearance, so the
        // preview in this dialog is the truth; `Cancel` puts the old one back.
        *menu = dialog.draft_menu.clamped();
        redraw.write(RequestRedraw);
    }
    if dialog.draft_grid != *grid {
        // The grid is drawn from the resource, so every control of the tab
        // previews itself in the 3D view; `Cancel` puts the previous grid back.
        *grid = dialog.draft_grid.clamped();
        redraw.write(RequestRedraw);
    }

    if accept {
        // The accepted values are recorded as commands, so the log always holds
        // the exact lines that reproduce the current UI settings.
        for command in color_commands(dialog.draft) {
            requests.write(CommandRequest::new(command));
        }
        for command in font_commands(dialog.draft_fonts) {
            requests.write(CommandRequest::new(command));
        }
        requests.write(CommandRequest::new(language_command(dialog.draft_language)));
        requests.write(CommandRequest::new(navigation_command(
            dialog.draft_navigation,
        )));
        for command in gizmo_commands(dialog.draft_gizmo) {
            requests.write(CommandRequest::new(command));
        }
        for command in menu_commands(dialog.draft_menu) {
            requests.write(CommandRequest::new(command));
        }
        for command in grid_commands(dialog.draft_grid) {
            requests.write(CommandRequest::new(command));
        }
        dialog.accept();
    } else if cancel {
        dialog.cancel(
            &mut colors,
            &mut fonts,
            &mut language,
            &mut navigation,
            &mut gizmo,
            &mut menu,
            &mut grid,
        );
        redraw.write(RequestRedraw);
    }
}

/// Corner radius of a dialog tab, in egui points.
const TAB_ROUNDING: u8 = 3;

/// Draws the tab row of the dialog.
///
/// The open tab is filled with the dialog surface and its bottom corners are square,
/// so it runs into the body below it; the other tabs stay flat on the dialog frame
/// and only take the raised fill under the pointer. The row needs no separator: the
/// open tab is what separates itself from the chrome.
fn tab_row(ui: &mut egui::Ui, tab: &mut SettingsTab, colors: GuiColors, t: &Translations) {
    let on_frame = chrome::foregrounds(colors.background_frame);
    let on_tab = chrome::foregrounds(colors.background_dialog);

    ui.scope(|ui| {
        // The row is painted from the scheme, not from the theme: an inactive tab is
        // the frame it sits on, and a hovered one is the raised surface. The dialog's
        // frame foreground (set for the title) would flatten every label, so the row
        // drops it and colours each state itself.
        ui.visuals_mut().override_text_color = None;
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = colors.background_frame;
        widgets.inactive.bg_stroke = egui::Stroke::NONE;
        widgets.inactive.fg_stroke.color = on_frame.idle;
        widgets.hovered.weak_bg_fill = colors.background_dialog;
        widgets.hovered.bg_stroke = egui::Stroke::NONE;
        widgets.hovered.fg_stroke.color = on_frame.hovered;
        widgets.active.weak_bg_fill = colors.background_dialog;
        widgets.active.bg_stroke = egui::Stroke::NONE;
        widgets.active.fg_stroke.color = on_frame.hovered;

        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            for choice in SettingsTab::ALL {
                let selected = *tab == choice;
                let label = if selected {
                    // The open tab reads on the raised surface, at every state.
                    egui::RichText::new(choice.label(t)).color(on_tab.strong)
                } else {
                    egui::RichText::new(choice.label(t))
                };
                let mut button = egui::Button::new(label)
                    .corner_radius(chrome::tab_rounding(selected, TAB_ROUNDING));
                if selected {
                    button = button
                        .fill(colors.background_dialog)
                        .stroke(egui::Stroke::NONE);
                }
                let response = ui.add(button);
                if response.clicked() {
                    *tab = choice;
                }
            }
        });
    });
}

/// Draws the `Colors` tab, editing `colors` in place.
fn colors_tab(ui: &mut egui::Ui, colors: &mut GuiColors, t: &Translations) {
    let background = &mut colors.background;

    ui.horizontal(|ui| {
        ui.label(t.label_background);
        ui.radio_value(
            &mut background.mode,
            BackgroundMode::Solid,
            t.background_solid,
        );
        ui.radio_value(
            &mut background.mode,
            BackgroundMode::Gradient,
            t.background_gradient,
        );
    });

    ui.horizontal(|ui| {
        ui.label(match background.mode {
            BackgroundMode::Solid => t.label_color,
            BackgroundMode::Gradient => t.label_start_color,
        });
        color_edit_button_srgba(ui, &mut background.color, Alpha::Opaque);
    });

    if background.mode == BackgroundMode::Gradient {
        ui.horizontal(|ui| {
            ui.label(t.label_end_color);
            color_edit_button_srgba(ui, &mut background.gradient.end_color, Alpha::Opaque);
        });
        ui.horizontal(|ui| {
            ui.label(t.label_direction);
            egui::ComboBox::from_id_salt(DIRECTION_COMBO_ID)
                .selected_text(t.gradient_direction(background.gradient.direction))
                .show_ui(ui, |ui| {
                    for direction in GradientDirection::ALL {
                        ui.selectable_value(
                            &mut background.gradient.direction,
                            direction,
                            t.gradient_direction(direction),
                        );
                    }
                });
        });
    }

    ui.separator();

    // The two chrome surfaces: every bar and dialog frame is drawn on the first,
    // the open tab and the content area beside it on the second.
    ui.horizontal(|ui| {
        ui.label(t.label_background_frame);
        color_edit_button_srgba(ui, &mut colors.background_frame, Alpha::Opaque);
        ui.label(t.label_background_dialog);
        color_edit_button_srgba(ui, &mut colors.background_dialog, Alpha::Opaque);
    });
    // Every edge the user can drag (the console panel, the tool sidedock) lights up
    // with this colour while it is hovered or dragged.
    ui.horizontal(|ui| {
        ui.label(t.label_drag_edge);
        color_edit_button_srgba(ui, &mut colors.drag_edge, Alpha::Opaque);
    });

    ui.separator();

    ui.label(t.label_command_line);
    ui.horizontal(|ui| {
        ui.label(t.label_background);
        color_edit_button_srgba(ui, &mut colors.console.background, Alpha::Opaque);
        ui.label(t.label_text);
        color_edit_button_srgba(ui, &mut colors.console.text, Alpha::Opaque);
    });
}

/// Draws the `Fonts` tab, editing `fonts` in place.
///
/// The two sizes are edited by two sliders over the same range; they are
/// independent settings, so each one previews only its own part of the interface.
/// The contextual menu's text size belongs to the `Context menu` tab.
fn fonts_tab(ui: &mut egui::Ui, fonts: &mut FontSettings, t: &Translations) {
    ui.label(t.fonts_description);
    ui.horizontal(|ui| {
        ui.label(t.label_menu_font_size);
        ui.add(
            egui::Slider::new(&mut fonts.menu, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label(t.label_console_font_size);
        ui.add(
            egui::Slider::new(&mut fonts.console, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });

    ui.separator();

    // The sample is drawn in the console font, so it follows the slider in the
    // same frame the value changes; the menu size previews itself on this very
    // dialog, whose labels are menu text.
    ui.label(t.label_preview);
    ui.label(egui::RichText::new(t.preview_sample).font(egui::FontId::monospace(fonts.console())));
}

/// Draws the `Language` tab, selecting the interface language in place.
///
/// Each language is listed in its own tongue, so a user can find their language
/// even while the interface is in another one. The note under the choices spells
/// out that commands are never translated.
fn language_tab(ui: &mut egui::Ui, language: &mut Language, t: &Translations) {
    ui.label(t.language_description);
    ui.add_space(4.0);
    for choice in Language::ALL {
        ui.radio_value(language, choice, choice.label());
    }
    ui.separator();
    ui.label(t.commands_english_note);
}

/// Draws the `View control` tab: the 3D navigation listbox and the table that
/// explains what each style does with the mouse.
///
/// The table lists every style, not just the selected one, so the user can compare
/// the chord sets before choosing. The row of the style in use is emphasised:
/// its name *and* its `Orbit`/`Pan`/`Zoom` chords are drawn in bold, and the row is
/// framed by two light rules that make it easy to follow across the columns. Its
/// cells are the translated description of `viewport::orbit::drag_gesture`, which is
/// the code the camera actually runs.
fn view_control_tab(ui: &mut egui::Ui, style: &mut NavigationStyle, t: &Translations) {
    ui.label(t.view_control_description);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(t.label_navigation_style);
        // A listbox: the popup lists every style, the closed control shows the one
        // in effect.
        egui::ComboBox::from_id_salt(NAVIGATION_COMBO_ID)
            .selected_text(t.navigation_style(*style))
            .show_ui(ui, |ui| {
                for choice in NavigationStyle::ALL {
                    ui.selectable_value(style, choice, t.navigation_style(choice));
                }
            });
    });

    ui.separator();

    // The bounds of the table and of the chosen row are collected while the grid is
    // laid out: the two framing rules need the final width, which is only known once
    // every column has been measured.
    let mut table: Option<egui::Rect> = None;
    let mut selected_row: Option<egui::Rect> = None;

    egui::Grid::new(NAVIGATION_TABLE_ID)
        .num_columns(4)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            let mut header = None;
            for heading in [t.table_style, t.table_orbit, t.table_pan, t.table_zoom] {
                grow(
                    &mut header,
                    &ui.label(egui::RichText::new(heading).strong()),
                );
            }
            ui.end_row();
            table = header;

            for choice in NavigationStyle::ALL {
                let selected = choice == *style;
                let mut bounds = None;

                let name = t.navigation_style(choice);
                grow(&mut bounds, &ui.label(emphasised(name, selected)));
                for chord in t.navigation_gestures(choice) {
                    // For the style in use these are the chords that actually apply,
                    // so they are highlighted with the style name.
                    grow(&mut bounds, &ui.label(emphasised(chord, selected)));
                }
                ui.end_row();

                // Every cell produced a label, so `bounds` always holds the row.
                if let Some(bounds) = bounds {
                    table = Some(table.map_or(bounds, |table| table.union(bounds)));
                    if selected {
                        selected_row = Some(bounds);
                    }
                }
            }
        });

    if let (Some(row), Some(table)) = (selected_row, table) {
        // Two light rules around the chosen row, one spacing step away from its text.
        let stroke = egui::Stroke::new(1.0, ui.visuals().weak_text_color());
        ui.painter().hline(table.x_range(), row.top() - 1.0, stroke);
        ui.painter()
            .hline(table.x_range(), row.bottom() + 1.0, stroke);
    }
}

/// Draws the `Gizmo` tab: a live preview, the corner picker and the size slider.
///
/// The preview is a miniature of the 3D view with the gizmo disc where it will be
/// drawn, so both settings can be judged before the dialog is accepted.
fn gizmo_tab(ui: &mut egui::Ui, gizmo: &mut GizmoSettings, t: &Translations) {
    ui.label(t.gizmo_description);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(t.label_preview);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 120.0), egui::Sense::hover());
        paint_gizmo_preview(ui, rect, *gizmo);
    });
    ui.add_space(4.0);

    ui.label(t.label_gizmo_corner);
    egui::Grid::new(CORNER_GRID_ID)
        .num_columns(2)
        .spacing([8.0, 2.0])
        .show(ui, |ui| {
            // Laid out like the view itself, so the buttons sit where the gizmo
            // would appear.
            for top in [true, false] {
                for left in [true, false] {
                    let corner = corner_at(left, top);
                    let selected = gizmo.corner == corner;
                    if ui
                        .selectable_label(selected, t.gizmo_corner(corner))
                        .clicked()
                    {
                        gizmo.corner = corner;
                    }
                }
                ui.end_row();
            }
        });

    ui.horizontal(|ui| {
        ui.label(t.label_gizmo_size);
        ui.add(
            egui::Slider::new(&mut gizmo.size, GIZMO_SIZE_MIN..=GIZMO_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });
}

/// The corner of the 2x2 picker at `left`/`top`.
fn corner_at(left: bool, top: bool) -> GizmoCorner {
    GizmoCorner::ALL
        .into_iter()
        .find(|corner| corner.is_left() == left && corner.is_top() == top)
        .expect("every combination of edges exists")
}

/// Paints a miniature of the 3D view with the gizmo disc where it will sit.
fn paint_gizmo_preview(ui: &egui::Ui, rect: egui::Rect, gizmo: GizmoSettings) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, visuals.weak_text_color()),
        egui::StrokeKind::Inside,
    );

    let margin = 6.0;
    let radius = (gizmo.size() * 0.12).clamp(6.0, rect.height() * 0.35);
    let x = if gizmo.corner.is_left() {
        rect.min.x + margin + radius
    } else {
        rect.max.x - margin - radius
    };
    let y = if gizmo.corner.is_top() {
        rect.min.y + margin + radius
    } else {
        rect.max.y - margin - radius
    };
    let center = egui::pos2(x, y);

    painter.circle_filled(
        center,
        radius,
        visuals.selection.bg_fill.gamma_multiply(0.6),
    );
    painter.circle_stroke(
        center,
        radius,
        egui::Stroke::new(1.0, visuals.weak_text_color()),
    );
}

/// Draws the `Context menu` tab: the background picker, the opacity slider and a
/// live preview of a menu item over a checkerboard.
fn context_menu_tab(ui: &mut egui::Ui, menu: &mut MenuSettings, t: &Translations) {
    ui.label(t.context_menu_description);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(t.label_background);
        color_edit_button_srgba(ui, &mut menu.background, Alpha::Opaque);
    });
    ui.horizontal(|ui| {
        ui.label(t.label_menu_opacity);
        ui.add(
            egui::Slider::new(&mut menu.opacity, MENU_OPACITY_MIN..=MENU_OPACITY_MAX)
                .step_by(0.05)
                .fixed_decimals(2),
        );
    });

    ui.separator();

    ui.horizontal(|ui| {
        ui.label(t.label_text);
        color_edit_button_srgba(ui, &mut menu.text, Alpha::Opaque);
    });
    ui.horizontal(|ui| {
        ui.label(t.label_context_font_size);
        ui.add(
            egui::Slider::new(&mut menu.font_size, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .suffix(" pt")
                .step_by(1.0),
        );
    });

    ui.separator();

    ui.label(t.label_preview);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 56.0), egui::Sense::hover());
    paint_context_menu_preview(ui, rect, *menu, t.projection_parallel);
}

/// Paints a sample menu item over a checkerboard, so the transparency is visible.
fn paint_context_menu_preview(ui: &egui::Ui, rect: egui::Rect, menu: MenuSettings, sample: &str) {
    let painter = ui.painter();
    let cell = 8.0;

    // The checkerboard comes first: an opaque preview would hide the very setting
    // the slider edits.
    let columns = (rect.width() / cell).ceil() as usize;
    let rows = (rect.height() / cell).ceil() as usize;
    for row in 0..rows {
        for column in 0..columns {
            let min = rect.min + egui::vec2(column as f32 * cell, row as f32 * cell);
            let max = egui::pos2(
                (min.x + cell).min(rect.max.x),
                (min.y + cell).min(rect.max.y),
            );
            let shade = if (row + column) % 2 == 0 { 96 } else { 64 };
            painter.rect_filled(
                egui::Rect::from_min_max(min, max),
                0.0,
                egui::Color32::from_gray(shade),
            );
        }
    }

    painter.rect_filled(rect, 4.0, menu.fill());
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    // The sample uses the menu's own colour and size, so the preview is the truth
    // about both settings.
    painter.text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        sample,
        egui::FontId::proportional(menu.font_size()),
        menu.text,
    );
}

/// Draws the `Grid` tab: the visibility switch, the cell size, the subdivision
/// count and the two greys of the ground grid.
///
/// The axis lines are not part of the tab: they keep the fixed red/green that makes
/// the ground plane readable. The tab is its own preview: every control edits the
/// draft that is copied into the resource the viewport draws from, so the grid
/// behind the dialog follows while the values are being set.
fn grid_tab(ui: &mut egui::Ui, grid: &mut GridSettings, t: &Translations) {
    ui.label(t.grid_description);
    ui.add_space(4.0);

    ui.checkbox(&mut grid.visible, t.label_grid_visible);
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(t.label_grid_scale);
        ui.add(
            egui::Slider::new(&mut grid.scale, GRID_SCALE_MIN..=GRID_SCALE_MAX)
                .logarithmic(true)
                .fixed_decimals(3),
        );
    });
    ui.horizontal(|ui| {
        ui.label(t.label_grid_subdivision);
        ui.add(egui::Slider::new(
            &mut grid.subdivision,
            GRID_SUBDIVISION_MIN..=GRID_SUBDIVISION_MAX,
        ));
    });
    ui.horizontal(|ui| {
        ui.label(t.label_grid_fade);
        ui.add(
            egui::Slider::new(&mut grid.fade, GRID_FADE_MIN..=GRID_FADE_MAX)
                .logarithmic(true)
                .fixed_decimals(0),
        );
    });

    ui.separator();

    egui::Grid::new(GRID_COLORS_ID)
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            // Only the two greys are editable: the axis lines keep their fixed
            // red/green, which is what makes the orientation readable.
            for (target, label) in [
                (GridColorTarget::Minor, t.label_grid_minor),
                (GridColorTarget::Major, t.label_grid_major),
            ] {
                ui.label(label);
                let mut color = grid.colors.get(target);
                if color_edit_button_srgba(ui, &mut color, Alpha::Opaque).changed() {
                    grid.colors.set(target, color);
                }
                ui.end_row();
            }
        });

    ui.separator();

    // Resetting the draft is the same thing the dialog's own `Reset` does for the
    // visible tab: nothing is applied here, `OK` records the `grid …` lines that
    // put these defaults into effect, so the console stays the truth.
    if ui.button(t.button_grid_reset).clicked() {
        *grid = GridSettings::default();
    }
    ui.label(t.grid_project_note);
}

/// Grows `bounds` - the bounding box of one table row - to cover `response`.
fn grow(bounds: &mut Option<egui::Rect>, response: &egui::Response) {
    let rect = response.rect;
    *bounds = Some(bounds.map_or(rect, |current| current.union(rect)));
}

/// `text` in bold when it belongs to the chosen navigation style.
fn emphasised(text: &'static str, emphasised: bool) -> egui::RichText {
    let text = egui::RichText::new(text);
    if emphasised { text.strong() } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::{
        BackgroundTheme, ConsolePalette, GRID_FADE_DEFAULT, Gradient, GridColors,
    };

    /// Colors that differ from the defaults in every field.
    fn sample_colors() -> GuiColors {
        GuiColors {
            background: BackgroundTheme {
                mode: BackgroundMode::Gradient,
                color: egui::Color32::from_rgb(200, 10, 20),
                gradient: Gradient {
                    end_color: egui::Color32::from_rgb(10, 200, 20),
                    direction: GradientDirection::DiagonalUp,
                },
            },
            background_frame: egui::Color32::from_rgb(20, 30, 40),
            background_dialog: egui::Color32::from_rgb(50, 60, 70),
            drag_edge: egui::Color32::from_rgb(90, 100, 110),
            console: ConsolePalette {
                background: egui::Color32::from_rgb(5, 6, 7),
                text: egui::Color32::from_rgb(120, 130, 140),
            },
        }
    }

    /// Font settings that differ from the default in both sizes.
    fn sample_fonts() -> FontSettings {
        FontSettings {
            menu: 20.0,
            console: 16.0,
        }
    }

    /// A language that differs from the default.
    fn sample_language() -> Language {
        Language::French
    }

    /// A navigation style that differs from the default.
    fn sample_navigation() -> NavigationStyle {
        NavigationStyle::Maya
    }

    /// A gizmo placement that differs from the default.
    fn sample_gizmo() -> GizmoSettings {
        GizmoSettings {
            corner: GizmoCorner::BottomLeft,
            size: 132.0,
        }
    }

    /// A contextual menu appearance that differs from the default.
    fn sample_menu() -> MenuSettings {
        MenuSettings {
            background: egui::Color32::from_rgb(0x20, 0x22, 0x28),
            opacity: 0.5,
            text: egui::Color32::from_rgb(0xF0, 0xE0, 0xD0),
            font_size: 17.0,
        }
    }

    /// Ground grid settings that differ from the default.
    fn sample_grid() -> GridSettings {
        GridSettings {
            visible: false,
            scale: 2.5,
            subdivision: 4,
            fade: 120.0,
            colors: GridColors {
                minor: egui::Color32::from_rgb(0x11, 0x22, 0x33),
                ..GridColors::default()
            },
        }
    }

    #[test]
    fn open_starts_from_the_applied_values() {
        let mut dialog = UiSettingsDialog::default();
        let colors = sample_colors();
        let fonts = sample_fonts();
        let language = sample_language();
        let navigation = sample_navigation();
        let gizmo = sample_gizmo();
        let menu = sample_menu();
        let grid = sample_grid();

        dialog.open(colors, fonts, language, navigation, gizmo, menu, grid);

        assert!(dialog.open);
        assert_eq!(dialog.draft, colors);
        assert_eq!(dialog.applied, colors);
        assert_eq!(dialog.draft_fonts, fonts);
        assert_eq!(dialog.applied_fonts, fonts);
        assert_eq!(dialog.draft_language, language);
        assert_eq!(dialog.applied_language, language);
        assert_eq!(dialog.draft_navigation, navigation);
        assert_eq!(dialog.applied_navigation, navigation);
        assert_eq!(dialog.draft_gizmo, gizmo);
        assert_eq!(dialog.applied_gizmo, gizmo);
        assert_eq!(dialog.draft_menu, menu);
        assert_eq!(dialog.applied_menu, menu);
        assert_eq!(dialog.draft_grid, grid);
        assert_eq!(dialog.applied_grid, grid);
        // The dialog opens on the first tab.
        assert_eq!(dialog.tab, SettingsTab::Colors);
    }

    #[test]
    fn accept_keeps_the_draft() {
        let mut dialog = UiSettingsDialog::default();
        let mut colors = GuiColors::default();
        let mut fonts = FontSettings::default();
        let mut language = Language::default();
        let mut navigation = NavigationStyle::default();
        let mut gizmo = GizmoSettings::default();
        let mut menu = MenuSettings::default();
        let mut grid = GridSettings::default();
        dialog.open(colors, fonts, language, navigation, gizmo, menu, grid);

        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        dialog.draft_navigation = sample_navigation();
        dialog.draft_gizmo = sample_gizmo();
        dialog.draft_menu = sample_menu();
        dialog.draft_grid = sample_grid();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        navigation = dialog.draft_navigation;
        gizmo = dialog.draft_gizmo;
        menu = dialog.draft_menu;
        grid = dialog.draft_grid;
        dialog.accept();

        assert!(!dialog.open);
        assert_eq!(colors, sample_colors());
        assert_eq!(fonts, sample_fonts());
        assert_eq!(language, sample_language());
        assert_eq!(navigation, sample_navigation());
        assert_eq!(gizmo, sample_gizmo());
        assert_eq!(menu, sample_menu());
        assert_eq!(grid, sample_grid());
    }

    #[test]
    fn cancel_restores_the_values_from_when_the_dialog_opened() {
        let original_colors = GuiColors::default();
        let original_fonts = FontSettings::default();
        let original_language = Language::default();
        let original_navigation = NavigationStyle::default();
        let original_gizmo = GizmoSettings::default();
        let original_menu = MenuSettings::default();
        let original_grid = GridSettings::default();
        let mut dialog = UiSettingsDialog::default();
        let mut colors = original_colors;
        let mut fonts = original_fonts;
        let mut language = original_language;
        let mut navigation = original_navigation;
        let mut gizmo = original_gizmo;
        let mut menu = original_menu;
        let mut grid = original_grid;
        dialog.open(colors, fonts, language, navigation, gizmo, menu, grid);

        // Simulate a live preview of edits that the user then abandons.
        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        dialog.draft_navigation = sample_navigation();
        dialog.draft_gizmo = sample_gizmo();
        dialog.draft_menu = sample_menu();
        dialog.draft_grid = sample_grid();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        navigation = dialog.draft_navigation;
        gizmo = dialog.draft_gizmo;
        menu = dialog.draft_menu;
        grid = dialog.draft_grid;
        dialog.cancel(
            &mut colors,
            &mut fonts,
            &mut language,
            &mut navigation,
            &mut gizmo,
            &mut menu,
            &mut grid,
        );

        assert!(!dialog.open);
        assert_eq!(colors, original_colors);
        assert_eq!(fonts, original_fonts);
        assert_eq!(language, original_language);
        assert_eq!(navigation, original_navigation);
        assert_eq!(gizmo, original_gizmo);
        assert_eq!(menu, original_menu);
        assert_eq!(grid, original_grid);
    }

    #[test]
    fn resetting_a_tab_puts_only_that_tab_back_to_the_defaults() {
        let mut dialog = UiSettingsDialog::default();
        dialog.open(
            sample_colors(),
            sample_fonts(),
            sample_language(),
            sample_navigation(),
            sample_gizmo(),
            sample_menu(),
            sample_grid(),
        );

        // The `Grid` tab's `Reset to defaults` button (and the dialog's own `Reset`
        // while that tab is visible) goes through this: the grid draft is back to
        // every default value, the other tabs are untouched.
        dialog.tab = SettingsTab::Grid;
        dialog.reset_draft();
        assert_eq!(dialog.draft_grid, GridSettings::default());
        assert_eq!(dialog.draft_grid.fade(), GRID_FADE_DEFAULT);
        assert!(dialog.draft_grid.visible);
        assert_eq!(dialog.draft_grid.scale(), 1.0);
        assert_eq!(dialog.draft_grid.subdivision(), 10);
        assert_eq!(dialog.draft_grid.colors, GridColors::default());
        assert_eq!(dialog.draft, sample_colors());
        assert_eq!(dialog.draft_fonts, sample_fonts());
        assert_eq!(dialog.draft_language, sample_language());
        assert_eq!(dialog.draft_navigation, sample_navigation());
        assert_eq!(dialog.draft_gizmo, sample_gizmo());
        assert_eq!(dialog.draft_menu, sample_menu());

        // Every tab resets, and only its own draft.
        for tab in [
            SettingsTab::Colors,
            SettingsTab::Fonts,
            SettingsTab::Language,
            SettingsTab::ViewControl,
            SettingsTab::Gizmo,
            SettingsTab::ContextMenu,
        ] {
            dialog.tab = tab;
            dialog.reset_draft();
        }
        assert_eq!(dialog.draft, GuiColors::default());
        assert_eq!(dialog.draft_fonts, FontSettings::default());
        assert_eq!(dialog.draft_language, Language::default());
        assert_eq!(dialog.draft_navigation, NavigationStyle::default());
        assert_eq!(dialog.draft_gizmo, GizmoSettings::default());
        assert_eq!(dialog.draft_menu, MenuSettings::default());
        // ... leaving the already-reset grid draft alone.
        assert_eq!(dialog.draft_grid, GridSettings::default());
    }

    #[test]
    fn the_view_control_tab_starts_from_the_applied_style() {
        let mut dialog = UiSettingsDialog::default();
        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
            NavigationStyle::Blender,
            GizmoSettings::default(),
            MenuSettings::default(),
            GridSettings::default(),
        );
        dialog.tab = SettingsTab::ViewControl;

        // Reopening the dialog picks the style that is in effect, not a stale draft.
        dialog.draft_navigation = NavigationStyle::Viewer;
        dialog.accept();
        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
            NavigationStyle::Blender,
            GizmoSettings::default(),
            MenuSettings::default(),
            GridSettings::default(),
        );
        assert_eq!(dialog.draft_navigation, NavigationStyle::Blender);
        assert_eq!(dialog.tab, SettingsTab::ViewControl);
    }

    #[test]
    fn the_tab_survives_closing_and_reopening_the_dialog() {
        let mut dialog = UiSettingsDialog::default();
        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
            NavigationStyle::default(),
            GizmoSettings::default(),
            MenuSettings::default(),
            GridSettings::default(),
        );
        dialog.tab = SettingsTab::Fonts;
        dialog.accept();

        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
            NavigationStyle::default(),
            GizmoSettings::default(),
            MenuSettings::default(),
            GridSettings::default(),
        );
        assert_eq!(dialog.tab, SettingsTab::Fonts);
    }

    #[test]
    fn the_view_control_tab_lays_out_and_frames_the_chosen_row() {
        // A headless context: the tab is drawn twice per style, because a `Grid`
        // discards its first frame while it measures the columns and the framing
        // rules are only meaningful once those measurements exist.
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let rule = ctx.style_of(egui::Theme::Dark).visuals.weak_text_color();

        for mut style in NavigationStyle::ALL {
            let shown = style;
            for pass in 0..2 {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    view_control_tab(ui, &mut style, t);
                });
                assert!(
                    !output.shapes.is_empty(),
                    "pass {pass} of {shown:?} drew nothing"
                );
                // Exactly the two light rules frame the chosen row.
                let rules = output
                    .shapes
                    .iter()
                    .filter(|clipped| match &clipped.shape {
                        egui::Shape::LineSegment { stroke, .. } => stroke.color == rule,
                        _ => false,
                    })
                    .count();
                assert_eq!(
                    rules, 2,
                    "pass {pass} of {shown:?} framed the row with {rules} rules"
                );

                // A headless test has no renderer to upload the font atlas to, so the
                // deltas are dropped explicitly instead of tripping the debug check in
                // `TexturesDelta::drop`.
                output.textures_delta.clear();
            }
            // Laying the tab out never changes the style it displays.
            assert_eq!(style, shown, "the tab changed the style it shows");
        }
    }

    #[test]
    fn the_gizmo_tab_lays_out_and_previews_every_corner() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        for corner in GizmoCorner::ALL {
            let mut gizmo = GizmoSettings { corner, size: 96.0 };
            let shown = gizmo;
            // A `Grid` discards its first pass while it measures the columns.
            for pass in 0..2 {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    gizmo_tab(ui, &mut gizmo, t);
                });
                assert!(
                    !output.shapes.is_empty(),
                    "pass {pass} of {corner:?} drew nothing"
                );
                output.textures_delta.clear();
            }
            // Laying the tab out never changes the placement it shows.
            assert_eq!(gizmo, shown, "the tab changed the placement it shows");
        }
    }

    #[test]
    fn the_corner_picker_covers_every_edge_combination() {
        for corner in GizmoCorner::ALL {
            assert_eq!(corner_at(corner.is_left(), corner.is_top()), corner);
        }
    }

    #[test]
    fn the_context_menu_tab_lays_out_and_keeps_its_draft() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        for opacity in [MENU_OPACITY_MIN, 0.5, MENU_OPACITY_MAX] {
            let mut menu = MenuSettings {
                background: egui::Color32::from_rgb(0x10, 0x20, 0x30),
                opacity,
                ..MenuSettings::default()
            };
            let shown = menu;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                context_menu_tab(ui, &mut menu, t);
            });

            // The checkerboard, the translucent fill, the outline and the sample
            // text all reach the painter.
            assert!(output.shapes.len() > 10, "opacity {opacity} drew little");
            output.textures_delta.clear();
            // Laying the tab out never changes the values it shows.
            assert_eq!(menu, shown);
        }
    }

    #[test]
    fn every_settings_tab_has_a_distinct_label_in_row_order() {
        let t = Language::English.translations();
        let labels = SettingsTab::ALL.map(|tab| tab.label(t));
        assert_eq!(labels.len(), 7);
        for (index, label) in labels.iter().enumerate() {
            assert!(!label.is_empty(), "tab {index} has an empty label");
            let duplicates = labels.iter().filter(|other| *other == label).count();
            assert_eq!(duplicates, 1, "tab {index} label {label:?} is not unique");
        }
        // The dialog opens on the first tab of the row.
        assert_eq!(SettingsTab::ALL[0], SettingsTab::Colors);
        assert_eq!(SettingsTab::default(), SettingsTab::Colors);
    }

    #[test]
    fn the_tab_row_and_the_body_lay_out_on_the_two_surfaces() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let colors = sample_colors();
        let mut tab = SettingsTab::Fonts;

        let mut output = ctx.run_ui(Default::default(), |ui| {
            tab_row(ui, &mut tab, colors, t);
            // The body is drawn on the dialog surface, edge to edge.
            chrome::body(ui, colors, |ui| {
                ui.label(t.label_color);
            });
        });
        assert!(
            !output.shapes.is_empty(),
            "the row and the body drew nothing"
        );
        output.textures_delta.clear();
        // Laying the row out never changes the open tab on its own.
        assert_eq!(tab, SettingsTab::Fonts);
    }

    #[test]
    fn the_grid_tab_lays_out_and_keeps_its_draft() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        for visible in [true, false] {
            for subdivision in [GRID_SUBDIVISION_MIN, 10, GRID_SUBDIVISION_MAX] {
                let mut grid = GridSettings {
                    visible,
                    scale: 2.0,
                    subdivision,
                    fade: 150.0,
                    colors: crate::app::settings::GridColors::default(),
                };
                let shown = grid;
                // A `Grid` discards its first pass while it measures the columns.
                for pass in 0..2 {
                    let mut output = ctx.run_ui(Default::default(), |ui| {
                        grid_tab(ui, &mut grid, t);
                    });
                    assert!(
                        !output.shapes.is_empty(),
                        "pass {pass} of {shown:?} drew nothing"
                    );
                    output.textures_delta.clear();
                }
                // Laying the tab out never changes the settings it shows.
                assert_eq!(grid, shown, "the tab changed the grid it shows");
            }
        }
    }

    /// The screen the headless dialog tests lay out in.
    fn test_screen() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
    }

    /// A pointer move, as the platform integration sends it.
    fn pointer_moved(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }

    /// A primary-button press (`pressed`) or release at `pos`.
    fn pointer_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// The rect the dialog area settles on at `offset`, in a headless context.
    fn dialog_rect(screen: egui::Rect, offset: egui::Vec2) -> egui::Rect {
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        // The first pass only measures the contents; the second one places them.
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |_ui| {
                rect = egui::Modal::new(MODAL_ID.into())
                    .area(dialog_area(offset))
                    .show(&ctx, |ui| {
                        ui.set_width(DIALOG_WIDTH);
                        ui.heading("UI Settings");
                    })
                    .response
                    .rect;
            });
            // A headless test has no renderer to upload the font atlas to.
            output.textures_delta.clear();
        }
        rect
    }

    #[test]
    fn opening_the_dialog_centres_it_again() {
        let mut dialog = UiSettingsDialog::default();
        let open = |dialog: &mut UiSettingsDialog| {
            dialog.open(
                GuiColors::default(),
                FontSettings::default(),
                Language::default(),
                NavigationStyle::default(),
                GizmoSettings::default(),
                MenuSettings::default(),
                GridSettings::default(),
            );
        };

        open(&mut dialog);
        // The user carried the dialog out of the way by its title bar ...
        dialog.offset = egui::vec2(-220.0, 96.0);
        dialog.accept();

        // ... and it opens centred the next time: where it was left is not a
        // setting, so it is neither remembered nor persisted.
        open(&mut dialog);
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
    }

    #[test]
    fn the_dialog_area_follows_the_move_offset() {
        let screen = test_screen();
        let offset = egui::vec2(160.0, -90.0);

        let centred = dialog_rect(screen, egui::Vec2::ZERO);
        let moved = dialog_rect(screen, offset);

        // `ZERO` is where egui centres a modal ...
        assert!(
            (centred.center() - screen.center()).length() < 1.0,
            "the dialog opened at {:?}, not in the centre {:?}",
            centred.center(),
            screen.center()
        );
        // ... and the offset is exactly the displacement the drag writes.
        let delta = moved.center() - centred.center();
        assert!(
            (delta - offset).length() < 0.51,
            "the dialog moved by {delta:?}, not {offset:?}"
        );
    }

    #[test]
    fn the_title_row_is_the_move_handle() {
        let ctx = egui::Context::default();
        let screen = test_screen();
        let title = Language::English.translations().ui_settings_title;
        // The title row spans the top of the layout, so this press lands on it and
        // the pointer leaves the row while it is carried down.
        let press = egui::pos2(200.0, 10.0);
        let moved = egui::pos2(260.0, 40.0);

        // (hovered, dragged) after the pass, and the cursor it asked for.
        let mut state = (false, false);
        let run = |events: Vec<egui::Event>, state: &mut (bool, bool)| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                drag_title(ui, title);
                // The system reads the drag back by id, before laying the modal out.
                let handle = ctx.read_response(drag_handle_id());
                state.0 = handle.is_some_and(|response| response.hovered());
                state.1 = ctx.is_being_dragged(drag_handle_id());
            });
            let cursor = output.platform_output.cursor_icon;
            output.textures_delta.clear();
            cursor
        };

        // egui hit-tests against the previous pass, so the row has to be laid out
        // once before the pointer can be over it.
        run(vec![pointer_moved(press)], &mut state);

        // Hovering the title advertises the move with a grab hand.
        let cursor = run(Vec::new(), &mut state);
        assert_eq!(state, (true, false), "the title row is not hovered");
        assert_eq!(
            cursor,
            egui::CursorIcon::Grab,
            "the title row does not advertise the drag"
        );

        // Pressing closes the hand on the handle: egui marks a drag-only widget as
        // dragged at once, before the pointer has moved.
        let cursor = run(vec![pointer_button(press, true)], &mut state);
        assert_eq!(state, (true, true), "the press did not grab the handle");
        assert_eq!(
            cursor,
            egui::CursorIcon::Grabbing,
            "the pressed handle is not grabbed"
        );

        // The drag survives the pointer leaving the row.
        run(vec![pointer_moved(moved)], &mut state);
        assert_eq!(state, (true, true), "the drag ended when the pointer left");

        // Releasing the button ends the gesture.
        run(vec![pointer_button(moved, false)], &mut state);
        assert!(!state.1, "the drag continued after the release");
    }

    #[test]
    fn the_dialog_is_placed_where_the_pointer_is_while_it_is_dragged() {
        // A centred dialog on a 1280x720 view.
        let view_centre = egui::pos2(640.0, 360.0);
        let mut dialog = UiSettingsDialog::default();
        dialog.open(
            GuiColors::default(),
            FontSettings::default(),
            Language::default(),
            NavigationStyle::default(),
            GizmoSettings::default(),
            MenuSettings::default(),
            GridSettings::default(),
        );

        // Nothing grabbed: the dialog sits where it was left.
        assert_eq!(
            dialog.placement(Some(egui::pos2(10.0, 700.0)), view_centre),
            egui::Vec2::ZERO
        );

        // The press grabs the title bar 60 points above the centre ...
        let press = egui::pos2(400.0, 300.0);
        dialog.follow(view_centre, view_centre, Some(press));
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, Some(press - view_centre));

        // ... so a pointer 60 points right and 40 down of that puts the dialog
        // there in the *same* frame, instead of trailing a frame behind it.
        let moved = egui::pos2(460.0, 340.0);
        let placement = dialog.placement(Some(moved), view_centre);
        assert_eq!(placement, egui::vec2(60.0, 40.0));
        // The grab keeps the point of the title bar that was caught under the
        // pointer: the dialog centre is the pointer minus the grab.
        assert_eq!(view_centre + placement, moved - dialog.grab.unwrap());

        // Pushing it past the window edge leaves nothing to drag back through: the
        // grab is re-anchored on the position the constrain allowed.
        let clamped = egui::pos2(1000.0, 360.0);
        dialog.follow(clamped, view_centre, Some(moved));
        assert_eq!(dialog.offset, clamped - view_centre);
        assert_eq!(
            dialog.placement(Some(moved), view_centre),
            clamped - view_centre
        );

        // Releasing forgets the grab, so the next move starts from the offset.
        dialog.grab = None;
        assert_eq!(
            dialog.placement(Some(moved), view_centre),
            clamped - view_centre
        );
    }
}
