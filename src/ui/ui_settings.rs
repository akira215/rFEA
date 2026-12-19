//! `Settings ▸ UI Settings…`: a modal with `Colors`, `Fonts`, `Language`,
//! `View control`, `Gizmo`, `Context menu`, `Grid`, `Crosshair` and `Section view` tabs.
//!
//! Edits are previewed live: the drafts are copied into [`GuiColors`],
//! [`FontSettings`], [`Language`], [`NavigationStyle`], [`GizmoSettings`],
//! [`MenuSettings`], [`GridSettings`], [`CursorDisplay`] and [`SectionDisplay`] on every
//! change, so the viewport background, the frame clear color, the console, the size of the
//! menu text, the language, the mouse bindings of the 3D view, the corner and size of the
//! orientation gizmo, the appearance of the contextual menus, the ground grid, the
//! creation crosshair and the way the section editor draws its draft follow the controls
//! while the dialog is open. Cancel - or `Esc`, or a click on the backdrop - puts back the
//! values that were applied when the dialog opened.
//!
//! `OK` does not write anything itself: it sends the accepted colors, font sizes,
//! language, navigation style, gizmo placement, context menu appearance, grid settings,
//! crosshair and section view appearance to the command bus, so the console log contains
//! the exact lines that reproduce them.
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
    BackgroundMode, CURSOR_OPACITY_MAX, CURSOR_OPACITY_MIN, CURSOR_SIZE_MAX, CURSOR_SIZE_MIN,
    CURSOR_TEXT_SIZE_MAX, CURSOR_TEXT_SIZE_MIN, ConstructionStyle, CursorDisplay, FONT_SIZE_MAX,
    FONT_SIZE_MIN, FontSettings, GIZMO_SIZE_MAX, GIZMO_SIZE_MIN, GRID_FADE_MAX, GRID_FADE_MIN,
    GRID_SCALE_MAX, GRID_SCALE_MIN, GRID_SUBDIVISION_MAX, GRID_SUBDIVISION_MIN, GizmoCorner,
    GizmoSettings, GradientDirection, GridColorTarget, GridSettings, GuiColors,
    HIGHLIGHT_DIAMETER_MAX, HIGHLIGHT_DIAMETER_MIN, MENU_OPACITY_MAX, MENU_OPACITY_MIN,
    MenuSettings, NavigationStyle, SECTION_CONSTRUCTION_WIDTH_MAX, SECTION_CONSTRUCTION_WIDTH_MIN,
    SECTION_FILL_OPACITY_MAX, SECTION_FILL_OPACITY_MIN, SECTION_HANDLE_SIZE_MAX,
    SECTION_HANDLE_SIZE_MIN, SECTION_LINE_WIDTH_MAX, SECTION_LINE_WIDTH_MIN,
    SECTION_POINT_SIZE_MAX, SECTION_POINT_SIZE_MIN, SectionDisplay,
};
use crate::command::{
    CommandRequest, color_commands, cursor_commands, font_commands, gizmo_commands, grid_commands,
    language_command, menu_commands, navigation_command, sections_commands,
};
use crate::i18n::{Language, Translations};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents in egui points.
///
/// Wide enough for the four-column navigation table of the `View control` tab and
/// for the eight tab labels on one row.
const DIALOG_WIDTH: f32 = 640.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_ui_settings_modal";

/// Id of the gradient direction combo box.
const DIRECTION_COMBO_ID: &str = "rfea_gradient_direction";

/// Id of the table of the application chrome surfaces.
const APPLICATION_COLORS_ID: &str = "rfea_application_colors";

/// Id of the table of navigation styles, whose rows are the style selector.
const NAVIGATION_TABLE_ID: &str = "rfea_navigation_table";

/// Id of the ground-grid colour table.
const GRID_COLORS_ID: &str = "rfea_grid_colors";

/// Gap between two sections of a tab, in egui points.
const SECTION_GAP: f32 = 6.0;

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
    /// Span and colour of the creation crosshair, size and colour of its text.
    Crosshair,
    /// How the custom-section editor draws its draft: the point marker, the line, a
    /// construction object, the open-point ring, the closed-contour highlight, the
    /// tessellation and the arc handles.
    SectionView,
}

impl SettingsTab {
    /// Every tab, in the order the tab row lists them.
    const ALL: [Self; 9] = [
        Self::Colors,
        Self::Fonts,
        Self::Language,
        Self::ViewControl,
        Self::Gizmo,
        Self::ContextMenu,
        Self::Grid,
        Self::Crosshair,
        Self::SectionView,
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
            Self::Crosshair => t.tab_crosshair,
            Self::SectionView => t.tab_section_view,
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
    /// Creation crosshair being edited, previewed live into [`CursorDisplay`].
    draft_cursor: CursorDisplay,
    /// Creation crosshair as applied when the dialog opened, restored on cancel.
    applied_cursor: CursorDisplay,
    /// Section editor appearance being edited, previewed live into [`SectionDisplay`].
    draft_section: SectionDisplay,
    /// Section editor appearance as applied when the dialog opened, restored on cancel.
    applied_section: SectionDisplay,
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
        cursor: CursorDisplay,
        section: SectionDisplay,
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
        self.draft_cursor = cursor;
        self.applied_cursor = cursor;
        self.draft_section = section;
        self.applied_section = section;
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
            SettingsTab::Crosshair => self.draft_cursor = CursorDisplay::default(),
            SettingsTab::SectionView => self.draft_section = SectionDisplay::default(),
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
        cursor: &mut CursorDisplay,
        section: &mut SectionDisplay,
    ) {
        *colors = self.applied;
        *fonts = self.applied_fonts;
        *language = self.applied_language;
        *navigation = self.applied_navigation;
        *gizmo = self.applied_gizmo;
        *menu = self.applied_menu;
        *grid = self.applied_grid;
        *cursor = self.applied_cursor;
        *section = self.applied_section;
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
    mut cursor: ResMut<CursorDisplay>,
    mut section_display: ResMut<SectionDisplay>,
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
            // The scheme is read once as well: the tabs that draw their frames need it
            // while they edit their own draft.
            let scheme = dialog.draft;
            chrome::body(ui, *colors, |ui| {
                match tab {
                    SettingsTab::Colors => colors_tab(ui, &mut dialog.draft, t),
                    SettingsTab::Fonts => fonts_tab(ui, &mut dialog.draft_fonts, scheme, t),
                    SettingsTab::Language => language_tab(ui, &mut dialog.draft_language),
                    SettingsTab::ViewControl => {
                        view_control_tab(ui, &mut dialog.draft_navigation, scheme, t);
                    }
                    SettingsTab::Gizmo => gizmo_tab(ui, &mut dialog.draft_gizmo, t),
                    SettingsTab::ContextMenu => {
                        context_menu_tab(ui, &mut dialog.draft_menu, scheme, t);
                    }
                    SettingsTab::Grid => grid_tab(ui, &mut dialog.draft_grid, scheme, t),
                    SettingsTab::Crosshair => {
                        crosshair_tab(ui, &mut dialog.draft_cursor, scheme, t)
                    }
                    SettingsTab::SectionView => {
                        section_view_tab(ui, &mut dialog.draft_section, scheme, t)
                    }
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
    if dialog.draft_cursor != *cursor {
        // The crosshair is drawn from the resource too, so the next point an armed
        // creation tool aims at already uses the new span and colours.
        *cursor = dialog.draft_cursor.clamped();
        redraw.write(RequestRedraw);
    }
    if dialog.draft_section != *section_display {
        // The section editor draws from the resource as well, so an open section draft
        // already follows the new marker, line, fill and handle look; `Cancel` puts the
        // previous appearance back.
        *section_display = dialog.draft_section.clamped();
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
        for command in cursor_commands(dialog.draft_cursor) {
            requests.write(CommandRequest::new(command));
        }
        for command in sections_commands(dialog.draft_section) {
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
            &mut cursor,
            &mut section_display,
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
///
/// The three groups are drawn as titled sections of the body, because they belong to
/// three different parts of the interface: the 3D viewport, the application chrome and
/// the command line.
fn colors_tab(ui: &mut egui::Ui, colors: &mut GuiColors, t: &Translations) {
    // The sections are painted with the scheme, so they need a copy of it while the
    // controls below borrow the draft.
    let scheme = *colors;

    chrome::section(ui, scheme, t.colors_section_viewport, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    // The application chrome: the surfaces every bar, dialog, section, well and
    // chosen line is drawn on - plus the colour of every edge the user can drag (the
    // console panel, the tool sidedock).
    chrome::section(ui, scheme, t.colors_section_application, |ui| {
        egui::Grid::new(APPLICATION_COLORS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (label, color) in [
                    (t.label_background_frame, &mut colors.background_frame),
                    (t.label_background_dialog, &mut colors.background_dialog),
                    (t.label_background_top, &mut colors.background_top),
                    (
                        t.label_background_intermediate,
                        &mut colors.background_intermediate,
                    ),
                    (
                        t.label_background_highlighted,
                        &mut colors.background_highlighted,
                    ),
                    (t.label_drag_edge, &mut colors.drag_edge),
                ] {
                    ui.label(label);
                    color_edit_button_srgba(ui, color, Alpha::Opaque);
                    ui.end_row();
                }
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, scheme, t.colors_section_command_line, |ui| {
        ui.horizontal(|ui| {
            ui.label(t.label_background);
            color_edit_button_srgba(ui, &mut colors.console.background, Alpha::Opaque);
            ui.label(t.label_text);
            color_edit_button_srgba(ui, &mut colors.console.text, Alpha::Opaque);
        });
    });
}

/// Draws the `Fonts` tab, editing `fonts` in place.
///
/// The two sizes are edited by two sliders over the same range; they are independent
/// settings, so each one previews only its own part of the interface.
/// The contextual menu's text size belongs to the `Context menu` tab.
fn fonts_tab(ui: &mut egui::Ui, fonts: &mut FontSettings, colors: GuiColors, t: &Translations) {
    chrome::section(ui, colors, t.fonts_section_sizes, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.fonts_section_preview, |ui| {
        // The sample sits on the intermediate surface, in the console font, so it
        // follows the slider in the same frame the value changes; the menu size
        // previews itself on this very dialog, whose labels are menu text.
        chrome::intermediate(ui, colors, |ui| {
            ui.label(
                egui::RichText::new(t.preview_sample)
                    .font(egui::FontId::monospace(fonts.console())),
            );
        });
    });
}

/// Draws the `Language` tab, selecting the interface language in place.
///
/// Each language is listed in its own tongue, so a user can find their language
/// even while the interface is in another one.
fn language_tab(ui: &mut egui::Ui, language: &mut Language) {
    for choice in Language::ALL {
        ui.radio_value(language, choice, choice.label());
    }
}

/// Draws the `View control` tab: the table of the navigation styles, whose row is the
/// selector.
///
/// The table lists every style, not just the selected one, so the user can compare the
/// chord sets before choosing - and a click on a row picks that style, as clicking the
/// line of a list would. The row of the style in use is filled with the *highlighted*
/// surface and its chords are drawn in bold, so the chords that actually apply stand
/// out while the other styles stay comparable. Its cells are the translated description
/// of `viewport::orbit::drag_gesture`, which is the code the camera actually runs.
fn view_control_tab(
    ui: &mut egui::Ui,
    style: &mut NavigationStyle,
    colors: GuiColors,
    t: &Translations,
) {
    // The row of the style in use, as the grid counts rows: row 0 is the header.
    let selected = NavigationStyle::ALL
        .into_iter()
        .position(|choice| choice == *style)
        .map(|index| index + 1);
    // The bounds of the row under the pointer are collected while the grid is laid out:
    // the hover outline needs the final width, which is only known once every column
    // has been measured.
    let mut hovered_row: Option<egui::Rect> = None;

    egui::Grid::new(NAVIGATION_TABLE_ID)
        .num_columns(4)
        .spacing([12.0, 4.0])
        // `striped` is only a row-colour picker, so the highlight and the stripes come
        // from this one closure - and a row background is painted *behind* its cells.
        .with_row_color(move |row, grid_style| {
            if Some(row) == selected {
                Some(colors.background_highlighted)
            } else if row % 2 == 1 {
                Some(grid_style.visuals.faint_bg_color)
            } else {
                None
            }
        })
        .show(ui, |ui| {
            let mut header = None;
            for heading in [t.table_style, t.table_orbit, t.table_pan, t.table_zoom] {
                grow(
                    &mut header,
                    &ui.label(egui::RichText::new(heading).strong()),
                );
            }
            ui.end_row();

            for choice in NavigationStyle::ALL {
                let chosen = choice == *style;
                let mut bounds = None;

                let name = t.navigation_style(choice);
                grow(&mut bounds, &ui.label(emphasised(name, chosen)));
                for chord in t.navigation_gestures(choice) {
                    // For the style in use these are the chords that actually apply,
                    // so they are highlighted with the style name.
                    grow(&mut bounds, &ui.label(emphasised(chord, chosen)));
                }
                ui.end_row();

                // Every cell produced a label, so `bounds` always holds the row.
                if let Some(bounds) = bounds {
                    // The whole line is the hit area: the table *is* the selector.
                    let response = ui
                        .interact(bounds, navigation_row_id(choice), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        *style = choice;
                    }
                    if response.hovered() {
                        hovered_row = Some(bounds);
                    }
                }
            }
        });

    // The outline of the row a click would pick is painted *over* the grid, so it can
    // never cover the chords it points at.
    if let Some(row) = hovered_row {
        ui.painter().rect_stroke(
            row.expand(1.0),
            egui::CornerRadius::same(2),
            egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
            egui::StrokeKind::Inside,
        );
    }
}

/// Id of the click target of one row of the navigation table.
///
/// A fixed id per style - not the one egui would derive from the layout - so the row
/// keeps its interaction between frames and a test can read its rect back.
fn navigation_row_id(style: NavigationStyle) -> egui::Id {
    egui::Id::new(("rfea_navigation_row", style.name()))
}

/// Draws the `Gizmo` tab: a live preview whose corners are the corner picker, and the
/// size slider.
///
/// The preview is a miniature of the 3D view, so the corner can be picked by clicking
/// the corner of the view it belongs to, and the size judged, before the dialog is
/// accepted. The corner under the pointer is outlined and named, so the four zones need
/// no legend.
fn gizmo_tab(ui: &mut egui::Ui, gizmo: &mut GizmoSettings, t: &Translations) {
    ui.horizontal(|ui| {
        ui.label(t.label_gizmo_position);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 120.0), egui::Sense::hover());
        let response = ui
            .interact(rect, gizmo_preview_id(), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);

        let hovered = response
            .hover_pos()
            .map(|pos| corner_at(pos.x < rect.center().x, pos.y < rect.center().y));
        if let Some(corner) = hovered {
            // The name of the zone, not a sentence about it.
            response.clone().on_hover_text(t.gizmo_corner(corner));
        }
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            gizmo.corner = corner_at(pos.x < rect.center().x, pos.y < rect.center().y);
        }

        paint_gizmo_preview(ui, rect, *gizmo, hovered);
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

/// Id of the preview, which is the corner picker of the tab.
///
/// Fixed instead of derived from the layout, so the click target survives the frame
/// and a test can read its rect back.
fn gizmo_preview_id() -> egui::Id {
    egui::Id::new("rfea_gizmo_preview")
}

/// The corner of the view at `left`/`top`.
fn corner_at(left: bool, top: bool) -> GizmoCorner {
    GizmoCorner::ALL
        .into_iter()
        .find(|corner| corner.is_left() == left && corner.is_top() == top)
        .expect("every combination of edges exists")
}

/// The quarter of `rect` that picks `corner`.
fn corner_zone(rect: egui::Rect, corner: GizmoCorner) -> egui::Rect {
    let x = if corner.is_left() {
        (rect.left(), rect.center().x)
    } else {
        (rect.center().x, rect.right())
    };
    let y = if corner.is_top() {
        (rect.top(), rect.center().y)
    } else {
        (rect.center().y, rect.bottom())
    };
    egui::Rect::from_min_max(egui::pos2(x.0, y.0), egui::pos2(x.1, y.1))
}

/// Paints a miniature of the 3D view with the gizmo disc where it will sit.
///
/// The quadrant under the pointer is outlined, so the preview reads as the picker it
/// is; the four zones themselves are not drawn, they would only crowd the miniature.
fn paint_gizmo_preview(
    ui: &egui::Ui,
    rect: egui::Rect,
    gizmo: GizmoSettings,
    hovered: Option<GizmoCorner>,
) {
    let visuals = ui.visuals();
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, visuals.weak_text_color()),
        egui::StrokeKind::Inside,
    );

    if let Some(corner) = hovered {
        // The area a click would pick that corner from.
        painter.rect_stroke(
            corner_zone(rect, corner),
            2.0,
            egui::Stroke::new(1.0, visuals.selection.bg_fill),
            egui::StrokeKind::Inside,
        );
    }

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

/// Draws the `Context menu` tab: the background, the text and a live preview, each in
/// its own section.
fn context_menu_tab(
    ui: &mut egui::Ui,
    menu: &mut MenuSettings,
    colors: GuiColors,
    t: &Translations,
) {
    chrome::section(ui, colors, t.menu_section_background, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.menu_section_font, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.menu_section_preview, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 56.0), egui::Sense::hover());
        paint_context_menu_preview(ui, rect, *menu, t.projection_parallel);
    });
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

/// Draws the `Grid` tab: the visibility and geometry of the grid, the two greys of its
/// lines and the reset, each in its own section.
///
/// The axis lines are not part of the tab: they keep the fixed red/green that makes
/// the ground plane readable. The tab is its own preview: every control edits the
/// draft that is copied into the resource the viewport draws from, so the grid
/// behind the dialog follows while the values are being set.
fn grid_tab(ui: &mut egui::Ui, grid: &mut GridSettings, colors: GuiColors, t: &Translations) {
    chrome::section(ui, colors, t.grid_section_settings, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.grid_section_ticks, |ui| {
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
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.grid_section_reset, |ui| {
        // Resetting the draft is the same thing the dialog's own `Reset` does for the
        // visible tab: nothing is applied here, `OK` records the `grid …` lines that
        // put these defaults into effect, so the console stays the truth.
        if ui.button(t.button_grid_reset).clicked() {
            *grid = GridSettings::default();
        }
    });
}

/// Id of the table of the `Crosshair` tab's controls.
const CROSSHAIR_FIELDS_ID: &str = "rfea_crosshair_fields";

/// Id of the table of the text controls of the `Crosshair` tab.
const CURSOR_TEXT_FIELDS_ID: &str = "rfea_cursor_text_fields";

/// Id of the table of the plate controls of the `Crosshair` tab.
const CURSOR_PLATE_FIELDS_ID: &str = "rfea_cursor_plate_fields";

/// Suffix of the two size fields of the `Crosshair` tab: both are in points, like every other
/// screen-space number of the shell.
const POINTS_SUFFIX: &str = " pt";

/// Draws the `Crosshair` tab: the crosshair an armed creation tool aims with, the text written
/// beside it, and the plates of the three coordinate fields.
///
/// The tab is its own preview - every control edits the draft that is copied into the resource the
/// overlay draws from, so a tool already in the user's hand aims with the new span, colours and
/// transparency while they are being set. Nothing is applied from here: `OK` sends the seven
/// `cursor …` lines, so the console keeps the exact commands that reproduce the crosshair.
fn crosshair_tab(
    ui: &mut egui::Ui,
    cursor: &mut CursorDisplay,
    colors: GuiColors,
    t: &Translations,
) {
    chrome::section(ui, colors, t.crosshair_section_crosshair, |ui| {
        egui::Grid::new(CROSSHAIR_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.label_cursor_size);
                ui.add(
                    egui::DragValue::new(&mut cursor.size)
                        .speed(0.5)
                        .range(CURSOR_SIZE_MIN..=CURSOR_SIZE_MAX)
                        .max_decimals(1)
                        .suffix(POINTS_SUFFIX),
                );
                ui.end_row();

                ui.label(t.label_color);
                color_edit_button_srgba(ui, &mut cursor.color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.crosshair_section_text, |ui| {
        egui::Grid::new(CURSOR_TEXT_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.label_cursor_text_size);
                ui.add(
                    egui::DragValue::new(&mut cursor.text_size)
                        .speed(0.1)
                        .range(CURSOR_TEXT_SIZE_MIN..=CURSOR_TEXT_SIZE_MAX)
                        .max_decimals(1)
                        .suffix(POINTS_SUFFIX),
                );
                ui.end_row();

                ui.label(t.label_text);
                color_edit_button_srgba(ui, &mut cursor.text_color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.crosshair_section_field, |ui| {
        egui::Grid::new(CURSOR_PLATE_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.label_cursor_field_color);
                color_edit_button_srgba(ui, &mut cursor.field_color, Alpha::Opaque);
                ui.end_row();

                ui.label(t.label_cursor_locked_color);
                color_edit_button_srgba(ui, &mut cursor.locked_color, Alpha::Opaque);
                ui.end_row();

                // One transparency governs all three plates, so the block reads as one group.
                ui.label(t.label_menu_opacity);
                ui.add(
                    egui::Slider::new(&mut cursor.opacity, CURSOR_OPACITY_MIN..=CURSOR_OPACITY_MAX)
                        .fixed_decimals(2),
                );
                ui.end_row();
            });
    });
}

/// Id of the table of the point controls of the `Section view` tab.
const SECTION_POINT_FIELDS_ID: &str = "rfea_section_point_fields";

/// Id of the table of the line controls of the `Section view` tab.
const SECTION_LINE_FIELDS_ID: &str = "rfea_section_line_fields";

/// Id of the table of the construction controls of the `Section view` tab.
const SECTION_CONSTRUCTION_FIELDS_ID: &str = "rfea_section_construction_fields";

/// Id of the table of the open-point ring controls of the `Section view` tab.
const SECTION_RING_FIELDS_ID: &str = "rfea_section_ring_fields";

/// Id of the table of the closed-contour fill controls of the `Section view` tab.
const SECTION_FILL_FIELDS_ID: &str = "rfea_section_fill_fields";

/// Id of the table of the tessellation controls of the `Section view` tab.
const SECTION_MESH_FIELDS_ID: &str = "rfea_section_mesh_fields";

/// Id of the table of the arc-handle controls of the `Section view` tab.
const SECTION_HANDLE_FIELDS_ID: &str = "rfea_section_handle_fields";

/// Id of the construction line-type combo box of the `Section view` tab.
const CONSTRUCTION_STYLE_COMBO_ID: &str = "rfea_ui_section_construction_style";

/// Suffix of the two size fields of the `Section view` tab measured in millimetres - the
/// section's own length unit, a world size.
const MILLIMETRE_SUFFIX: &str = " mm";

/// Draws the `Section view` tab: how the custom-section editor draws its draft - the point
/// marker, the drawn line, a construction object, the ring of an open point, the highlight of a
/// closed contour, the tessellation and the arc handles.
///
/// The tab is its own preview - every control edits the draft that is copied into the
/// [`SectionDisplay`] the editor draws from, so an open section draft follows the new marker,
/// line, fill and handle look while the values are being set. Nothing is applied from here: `OK`
/// sends the fourteen `sections …` lines, so the console keeps the exact commands that reproduce
/// the editor.
fn section_view_tab(
    ui: &mut egui::Ui,
    display: &mut SectionDisplay,
    colors: GuiColors,
    t: &Translations,
) {
    chrome::section(ui, colors, t.sections_frame_point, |ui| {
        egui::Grid::new(SECTION_POINT_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_size);
                ui.add(
                    egui::DragValue::new(&mut display.point_size)
                        .speed(0.1)
                        .range(SECTION_POINT_SIZE_MIN..=SECTION_POINT_SIZE_MAX)
                        .max_decimals(1)
                        .suffix(MILLIMETRE_SUFFIX),
                );
                ui.end_row();

                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.point_color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_line, |ui| {
        egui::Grid::new(SECTION_LINE_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_width);
                ui.add(
                    egui::DragValue::new(&mut display.line_width)
                        .speed(0.1)
                        .range(SECTION_LINE_WIDTH_MIN..=SECTION_LINE_WIDTH_MAX)
                        .max_decimals(1)
                        .suffix(POINTS_SUFFIX),
                );
                ui.end_row();

                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.line_color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_construction, |ui| {
        egui::Grid::new(SECTION_CONSTRUCTION_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_width);
                ui.add(
                    egui::DragValue::new(&mut display.construction_width)
                        .speed(0.1)
                        .range(SECTION_CONSTRUCTION_WIDTH_MIN..=SECTION_CONSTRUCTION_WIDTH_MAX)
                        .max_decimals(1)
                        .suffix(POINTS_SUFFIX),
                );
                ui.end_row();

                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.construction_color, Alpha::Opaque);
                ui.end_row();

                ui.label(t.sections_frame_line_type);
                egui::ComboBox::from_id_salt(CONSTRUCTION_STYLE_COMBO_ID)
                    .selected_text(construction_style_label(t, display.construction_style))
                    .show_ui(ui, |ui| {
                        for style in ConstructionStyle::ALL {
                            ui.selectable_value(
                                &mut display.construction_style,
                                style,
                                construction_style_label(t, style),
                            );
                        }
                    });
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_ring, |ui| {
        egui::Grid::new(SECTION_RING_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_over_diameter);
                ui.add(
                    egui::DragValue::new(&mut display.ring_diameter)
                        .speed(0.1)
                        .range(HIGHLIGHT_DIAMETER_MIN..=HIGHLIGHT_DIAMETER_MAX)
                        .max_decimals(1)
                        .suffix(POINTS_SUFFIX),
                );
                ui.end_row();

                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.ring_color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_fill, |ui| {
        egui::Grid::new(SECTION_FILL_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.fill_color, Alpha::Opaque);
                ui.end_row();

                ui.label(t.sections_frame_opacity);
                ui.add(
                    egui::DragValue::new(&mut display.fill_opacity)
                        .speed(0.01)
                        .range(SECTION_FILL_OPACITY_MIN..=SECTION_FILL_OPACITY_MAX)
                        .max_decimals(2),
                );
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_mesh, |ui| {
        egui::Grid::new(SECTION_MESH_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.mesh_color, Alpha::Opaque);
                ui.end_row();
            });
    });

    ui.add_space(SECTION_GAP);

    chrome::section(ui, colors, t.sections_frame_handle, |ui| {
        egui::Grid::new(SECTION_HANDLE_FIELDS_ID)
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.sections_frame_size);
                ui.add(
                    egui::DragValue::new(&mut display.handle_size)
                        .speed(0.1)
                        .range(SECTION_HANDLE_SIZE_MIN..=SECTION_HANDLE_SIZE_MAX)
                        .max_decimals(1)
                        .suffix(MILLIMETRE_SUFFIX),
                );
                ui.end_row();

                ui.label(t.sections_frame_color);
                color_edit_button_srgba(ui, &mut display.handle_color, Alpha::Opaque);
                ui.end_row();
            });
    });
}

/// The name of one construction line type, translated.
fn construction_style_label(t: &Translations, style: ConstructionStyle) -> &'static str {
    match style {
        ConstructionStyle::Solid => t.sections_frame_solid,
        ConstructionStyle::Dashed => t.sections_frame_dashed,
        ConstructionStyle::Dotted => t.sections_frame_dotted,
    }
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
            background_top: egui::Color32::from_rgb(40, 50, 60),
            background_intermediate: egui::Color32::from_rgb(35, 45, 55),
            background_highlighted: egui::Color32::from_rgb(100, 110, 120),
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

    /// A creation crosshair that differs from the defaults in every field.
    fn sample_cursor() -> CursorDisplay {
        CursorDisplay {
            size: 40.0,
            color: egui::Color32::from_rgb(10, 20, 30),
            text_size: 20.0,
            text_color: egui::Color32::from_rgb(40, 50, 60),
            field_color: egui::Color32::from_rgb(70, 80, 90),
            locked_color: egui::Color32::from_rgb(100, 110, 120),
            opacity: 0.4,
        }
    }

    /// A section editor appearance that differs from the defaults in every field.
    fn sample_section() -> SectionDisplay {
        SectionDisplay {
            point_size: 4.0,
            point_color: egui::Color32::from_rgb(10, 20, 30),
            line_width: 2.5,
            line_color: egui::Color32::from_rgb(40, 50, 60),
            construction_width: 3.0,
            construction_color: egui::Color32::from_rgb(70, 80, 90),
            construction_style: ConstructionStyle::Dotted,
            ring_diameter: 12.0,
            ring_color: egui::Color32::from_rgb(100, 110, 120),
            fill_color: egui::Color32::from_rgb(130, 140, 150),
            fill_opacity: 0.6,
            mesh_color: egui::Color32::from_rgb(160, 170, 180),
            handle_size: 5.0,
            handle_color: egui::Color32::from_rgb(190, 200, 210),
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
        let section = sample_section();

        dialog.open(
            colors,
            fonts,
            language,
            navigation,
            gizmo,
            menu,
            grid,
            CursorDisplay::default(),
            section,
        );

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
        assert_eq!(dialog.draft_section, section);
        assert_eq!(dialog.applied_section, section);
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
        let mut cursor = CursorDisplay::default();
        let mut section = SectionDisplay::default();
        dialog.open(
            colors, fonts, language, navigation, gizmo, menu, grid, cursor, section,
        );

        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        dialog.draft_navigation = sample_navigation();
        dialog.draft_gizmo = sample_gizmo();
        dialog.draft_menu = sample_menu();
        dialog.draft_grid = sample_grid();
        dialog.draft_cursor = sample_cursor();
        dialog.draft_section = sample_section();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        navigation = dialog.draft_navigation;
        gizmo = dialog.draft_gizmo;
        menu = dialog.draft_menu;
        grid = dialog.draft_grid;
        cursor = dialog.draft_cursor;
        section = dialog.draft_section;
        dialog.accept();

        assert!(!dialog.open);
        assert_eq!(colors, sample_colors());
        assert_eq!(fonts, sample_fonts());
        assert_eq!(language, sample_language());
        assert_eq!(navigation, sample_navigation());
        assert_eq!(gizmo, sample_gizmo());
        assert_eq!(menu, sample_menu());
        assert_eq!(grid, sample_grid());
        assert_eq!(cursor, sample_cursor());
        assert_eq!(section, sample_section());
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
        let original_cursor = CursorDisplay::default();
        let original_section = SectionDisplay::default();
        let mut dialog = UiSettingsDialog::default();
        let mut colors = original_colors;
        let mut fonts = original_fonts;
        let mut language = original_language;
        let mut navigation = original_navigation;
        let mut gizmo = original_gizmo;
        let mut menu = original_menu;
        let mut grid = original_grid;
        let mut cursor = original_cursor;
        let mut section = original_section;
        dialog.open(
            colors, fonts, language, navigation, gizmo, menu, grid, cursor, section,
        );

        // Simulate a live preview of edits that the user then abandons.
        dialog.draft = sample_colors();
        dialog.draft_fonts = sample_fonts();
        dialog.draft_language = sample_language();
        dialog.draft_navigation = sample_navigation();
        dialog.draft_gizmo = sample_gizmo();
        dialog.draft_menu = sample_menu();
        dialog.draft_grid = sample_grid();
        dialog.draft_cursor = sample_cursor();
        dialog.draft_section = sample_section();
        colors = dialog.draft;
        fonts = dialog.draft_fonts;
        language = dialog.draft_language;
        navigation = dialog.draft_navigation;
        gizmo = dialog.draft_gizmo;
        menu = dialog.draft_menu;
        grid = dialog.draft_grid;
        cursor = dialog.draft_cursor;
        section = dialog.draft_section;
        dialog.cancel(
            &mut colors,
            &mut fonts,
            &mut language,
            &mut navigation,
            &mut gizmo,
            &mut menu,
            &mut grid,
            &mut cursor,
            &mut section,
        );

        assert!(!dialog.open);
        assert_eq!(colors, original_colors);
        assert_eq!(fonts, original_fonts);
        assert_eq!(language, original_language);
        assert_eq!(navigation, original_navigation);
        assert_eq!(gizmo, original_gizmo);
        assert_eq!(menu, original_menu);
        assert_eq!(grid, original_grid);
        assert_eq!(cursor, original_cursor);
        assert_eq!(section, original_section);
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
            sample_cursor(),
            sample_section(),
        );

        // Every draft holds something the user edited ...
        dialog.draft_cursor = sample_cursor();
        dialog.draft_section = sample_section();
        // ... and the `Grid` tab's `Reset to defaults` button (and the dialog's own
        // `Reset` while that tab is visible) goes through this: the grid draft is back to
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
        assert_eq!(dialog.draft_section, sample_section());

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
        // ... and the crosshair of the `Crosshair` tab, which the loop above skipped, is
        // still exactly what the user set.
        assert_eq!(dialog.draft_cursor, sample_cursor());

        // The `Crosshair` tab resets its own draft too - and nothing else.
        dialog.tab = SettingsTab::Crosshair;
        dialog.reset_draft();
        assert_eq!(dialog.draft_cursor, CursorDisplay::default());

        // The `Section view` tab resets its own draft too - and nothing else.
        dialog.tab = SettingsTab::SectionView;
        dialog.reset_draft();
        assert_eq!(dialog.draft_section, SectionDisplay::default());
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
            CursorDisplay::default(),
            SectionDisplay::default(),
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
            CursorDisplay::default(),
            SectionDisplay::default(),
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
            CursorDisplay::default(),
            SectionDisplay::default(),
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
            CursorDisplay::default(),
            SectionDisplay::default(),
        );
        assert_eq!(dialog.tab, SettingsTab::Fonts);
    }

    #[test]
    fn the_view_control_tab_lays_out_and_highlights_the_chosen_row() {
        // A headless context: a `Grid` paints a row's background from the row heights
        // measured by the previous pass, so the first pass has no highlight yet.
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let colors = GuiColors::default();

        for mut style in NavigationStyle::ALL {
            let shown = style;
            let mut highlights = Vec::new();
            for pass in 0..3 {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    view_control_tab(ui, &mut style, colors, t);
                });
                assert!(
                    !output.shapes.is_empty(),
                    "pass {pass} of {shown:?} drew nothing"
                );
                // One row - the style in use - takes the highlighted surface.
                let count = output
                    .shapes
                    .iter()
                    .filter(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect) => rect.fill == colors.background_highlighted,
                        _ => false,
                    })
                    .count();
                highlights.push(count);
                // The framing rules are gone: nothing else is drawn over the grid.
                assert!(
                    !output
                        .shapes
                        .iter()
                        .any(|clipped| matches!(&clipped.shape, egui::Shape::LineSegment { .. })),
                    "pass {pass} of {shown:?} still draws rules around the row"
                );

                // A headless test has no renderer to upload the font atlas to, so the
                // deltas are dropped explicitly instead of tripping the debug check in
                // `TexturesDelta::drop`.
                output.textures_delta.clear();
            }
            assert_eq!(
                highlights.last().copied(),
                Some(1),
                "{shown:?} highlighted {highlights:?} rows instead of one"
            );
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
                context_menu_tab(ui, &mut menu, GuiColors::default(), t);
            });

            // The checkerboard, the translucent fill, the outline and the sample
            // text all reach the painter.
            assert!(output.shapes.len() > 10, "opacity {opacity} drew little");
            // `Background`, `Font` and `Preview`: three sections on the top-level
            // surface.
            let colors = GuiColors::default();
            let sections = output
                .shapes
                .iter()
                .filter(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => {
                        rect.fill == colors.background_top && rect.rect.width() > 100.0
                    }
                    _ => false,
                })
                .count();
            assert_eq!(sections, 3, "opacity {opacity} drew {sections} sections");
            output.textures_delta.clear();
            // Laying the tab out never changes the values it shows.
            assert_eq!(menu, shown);
        }
    }

    #[test]
    fn every_settings_tab_has_a_distinct_label_in_row_order() {
        let t = Language::English.translations();
        let labels = SettingsTab::ALL.map(|tab| tab.label(t));
        assert_eq!(labels.len(), 9);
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
                        grid_tab(ui, &mut grid, GuiColors::default(), t);
                    });
                    assert!(
                        !output.shapes.is_empty(),
                        "pass {pass} of {shown:?} drew nothing"
                    );
                    // `Grid settings`, `Line ticks` and `Reset`: three sections on the
                    // top-level surface.
                    let colors = GuiColors::default();
                    let sections = output
                        .shapes
                        .iter()
                        .filter(|clipped| match &clipped.shape {
                            egui::Shape::Rect(rect) => {
                                rect.fill == colors.background_top && rect.rect.width() > 100.0
                            }
                            _ => false,
                        })
                        .count();
                    assert_eq!(sections, 3, "pass {pass} drew {sections} sections");
                    output.textures_delta.clear();
                }
                // Laying the tab out never changes the settings it shows.
                assert_eq!(grid, shown, "the tab changed the grid it shows");
            }
        }
    }

    #[test]
    fn the_crosshair_tab_lays_out_its_three_sections_and_keeps_its_draft() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let mut cursor = sample_cursor();
        let shown = cursor;

        // A `Grid` discards its first pass while it measures the columns.
        for pass in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                crosshair_tab(ui, &mut cursor, GuiColors::default(), t);
            });
            // The glyphs are rasterized by a renderer this test does not have, and a dropped
            // `textures_delta` aborts the process: it is emptied before anything is asserted.
            output.textures_delta.clear();
            let shapes = std::mem::take(&mut output.shapes);
            assert!(!shapes.is_empty(), "pass {pass} drew nothing");

            // `Crosshair`, `Text` and `Field`: three sections on the top-level surface.
            let colors = GuiColors::default();
            let sections = shapes
                .iter()
                .filter(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => {
                        rect.fill == colors.background_top && rect.rect.width() > 100.0
                    }
                    _ => false,
                })
                .count();
            assert_eq!(sections, 3, "pass {pass} drew {sections} sections");

            // Both sizes, both colours and the plates are labelled - the name of each control and
            // nothing else.
            let written: Vec<String> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            for expected in [
                t.crosshair_section_crosshair,
                t.crosshair_section_text,
                t.crosshair_section_field,
                t.label_cursor_size,
                t.label_cursor_text_size,
                t.label_cursor_field_color,
                t.label_cursor_locked_color,
                t.label_menu_opacity,
                t.label_color,
                t.label_text,
            ] {
                assert!(
                    written.iter().any(|text| text == expected),
                    "pass {pass} did not write {expected:?}: {written:?}"
                );
            }
        }

        // Laying the tab out never changes the settings it shows.
        assert_eq!(cursor, shown, "the tab changed the crosshair it shows");
    }

    #[test]
    fn the_section_view_tab_lays_out_its_seven_sections_and_keeps_its_draft() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let mut display = sample_section();
        let shown = display;

        // A `Grid` discards its first pass while it measures the columns.
        for pass in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                section_view_tab(ui, &mut display, GuiColors::default(), t);
            });
            // The glyphs are rasterized by a renderer this test does not have, and a dropped
            // `textures_delta` aborts the process: it is emptied before anything is asserted.
            output.textures_delta.clear();
            let shapes = std::mem::take(&mut output.shapes);
            assert!(!shapes.is_empty(), "pass {pass} drew nothing");

            // `Point`, `Line`, `Construction`, `Ring`, `Fill`, `Mesh` and `Handle`: seven
            // sections on the top-level surface.
            let colors = GuiColors::default();
            let sections = shapes
                .iter()
                .filter(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => {
                        rect.fill == colors.background_top && rect.rect.width() > 100.0
                    }
                    _ => false,
                })
                .count();
            assert_eq!(sections, 7, "pass {pass} drew {sections} sections");

            // Every control is labelled with its own name and nothing else.
            let written: Vec<String> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            for expected in [
                t.sections_frame_point,
                t.sections_frame_line,
                t.sections_frame_construction,
                t.sections_frame_ring,
                t.sections_frame_fill,
                t.sections_frame_mesh,
                t.sections_frame_handle,
                t.sections_frame_size,
                t.sections_frame_width,
                t.sections_frame_over_diameter,
                t.sections_frame_color,
                t.sections_frame_opacity,
                t.sections_frame_line_type,
                // The construction line type combo shows the style in the draft.
                t.sections_frame_dotted,
            ] {
                assert!(
                    written.iter().any(|text| text == expected),
                    "pass {pass} did not write {expected:?}: {written:?}"
                );
            }
        }

        // Laying the tab out never changes the settings it shows.
        assert_eq!(display, shown, "the tab changed the section view it shows");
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
                CursorDisplay::default(),
                SectionDisplay::default(),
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
            CursorDisplay::default(),
            SectionDisplay::default(),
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

    #[test]
    fn the_colors_tab_lays_out_its_three_sections() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();

        for mode in [BackgroundMode::Solid, BackgroundMode::Gradient] {
            let mut colors = GuiColors {
                background: BackgroundTheme {
                    mode,
                    ..GuiColors::default().background
                },
                ..GuiColors::default()
            };
            let shown = colors;
            // The gradient direction listbox discards its first pass.
            for pass in 0..2 {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    colors_tab(ui, &mut colors, t);
                });
                // The 3D viewport, the application chrome and the command line: three
                // sections, each drawn on the top-level surface. A colour swatch can
                // hold that colour too, so only a full-width fill counts as a section.
                let sections = output
                    .shapes
                    .iter()
                    .filter(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect) => {
                            rect.fill == colors.background_top && rect.rect.width() > 100.0
                        }
                        _ => false,
                    })
                    .count();
                assert_eq!(
                    sections, 3,
                    "pass {pass} of {mode:?} drew {sections} sections"
                );
                output.textures_delta.clear();
            }
            // Laying the tab out never changes the colours it shows.
            assert_eq!(colors, shown);
        }
    }

    #[test]
    fn the_fonts_tab_frames_both_sections_and_previews_on_the_intermediate_surface() {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let colors = GuiColors::default();
        let mut fonts = sample_fonts();
        let shown = fonts;

        // The first pass only measures the sliders.
        for pass in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                fonts_tab(ui, &mut fonts, colors, t);
            });
            let fills = |color: egui::Color32| {
                output
                    .shapes
                    .iter()
                    .filter(|clipped| match &clipped.shape {
                        egui::Shape::Rect(rect) => rect.fill == color && rect.rect.width() > 100.0,
                        _ => false,
                    })
                    .count()
            };
            // `Size settings` and `Preview` are sections on the top-level surface, and
            // the sample sits in one well on the intermediate surface.
            assert_eq!(
                fills(colors.background_top),
                2,
                "pass {pass} drew another number of sections"
            );
            assert_eq!(
                fills(colors.background_intermediate),
                1,
                "pass {pass} drew another number of wells"
            );
            output.textures_delta.clear();
        }
        // Laying the tab out never changes the sizes it shows.
        assert_eq!(fonts, shown);
    }

    #[test]
    fn clicking_a_row_of_the_navigation_table_selects_that_style() {
        // A headless context: egui hit-tests against the *previous* pass, so the row
        // is laid out once before the pointer can move onto it.
        let ctx = egui::Context::default();
        let screen = test_screen();
        let t = Language::English.translations();
        let mut style = NavigationStyle::default();
        // A style that is *not* in use, so the click has to change it.
        let target = NavigationStyle::Maya;

        let run = |events: Vec<egui::Event>, style: &mut NavigationStyle| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                view_control_tab(ui, style, GuiColors::default(), t);
            });
            let cursor = output.platform_output.cursor_icon;
            // A headless test has no renderer to upload the font atlas to.
            output.textures_delta.clear();
            cursor
        };

        run(Vec::new(), &mut style);
        let row = ctx
            .read_response(navigation_row_id(target))
            .expect("the row registered no interaction")
            .rect;

        // The row advertises the click with a pointing hand ...
        let cursor = run(vec![pointer_moved(row.center())], &mut style);
        assert_eq!(
            cursor,
            egui::CursorIcon::PointingHand,
            "the row does not advertise the click"
        );

        // ... and picking it selects that style - on release, like any click.
        run(vec![pointer_button(row.center(), true)], &mut style);
        assert_eq!(
            style,
            NavigationStyle::default(),
            "the press selected the style"
        );
        run(vec![pointer_button(row.center(), false)], &mut style);
        assert_eq!(style, target, "the click did not select the row");
    }

    #[test]
    fn clicking_a_quadrant_of_the_gizmo_preview_places_the_gizmo_there() {
        // A headless context: egui hit-tests against the *previous* pass, so the
        // preview is laid out once before the pointer can move onto it.
        let ctx = egui::Context::default();
        let screen = test_screen();
        let t = Language::English.translations();
        let mut gizmo = GizmoSettings::default();

        let run = |events: Vec<egui::Event>, gizmo: &mut GizmoSettings| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| gizmo_tab(ui, gizmo, t));
            // A headless test has no renderer to upload the font atlas to.
            output.textures_delta.clear();
        };

        run(Vec::new(), &mut gizmo);
        let preview = ctx
            .read_response(gizmo_preview_id())
            .expect("the preview registered no interaction")
            .rect;

        // Each quarter of the preview picks the corner of the view it stands for.
        for corner in GizmoCorner::ALL {
            let zone = corner_zone(preview, corner);
            run(vec![pointer_moved(zone.center())], &mut gizmo);
            run(vec![pointer_button(zone.center(), true)], &mut gizmo);
            run(vec![pointer_button(zone.center(), false)], &mut gizmo);
            assert_eq!(
                gizmo.corner, corner,
                "clicking {corner:?} picked another corner"
            );
        }
    }
}
