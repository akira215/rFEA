//! The Section dialog: builds a parametric profile and queues the line that creates it.
//!
//! The dialog only edits a **draft**: the shape, a name, the dimensions in the project's
//! length unit and the group the profile is assigned to. `OK` queues one
//! `section add parametric …` line, so the console records the creation exactly as a typed
//! line would and the model computes the properties from the outline. While the draft is
//! valid the body previews the profile and reads its area and moments back - the values the
//! solver will use, measured from the same geometry the section is built with.
//!
//! It is carried out of the way by dragging its title bar ([`super::modal_drag`]), like
//! `ui settings`, and it reopens centred.

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy_egui::{EguiContexts, egui};

use crate::app::settings::GuiColors;
use crate::command::CommandRequest;
use crate::i18n::Language;
use crate::model::units::{SECTION_UNIT, format_number, from_metres, to_metres};
use crate::model::{Contours, Dimensions, GroupId, SectionProperties, Shape};

use super::chrome;
use super::modal_drag;

/// Width of the dialog contents, in egui points.
const DIALOG_WIDTH: f32 = 380.0;

/// Height of the profile preview, in egui points.
const PREVIEW_HEIGHT: f32 = 150.0;

/// Id of the modal, used by egui to key the dialog area.
const MODAL_ID: &str = "rfea_section_modal";

/// The profile being described: everything `OK` turns into a command line.
#[derive(Debug, Clone, PartialEq)]
struct SectionDraft {
    /// The family the profile belongs to.
    shape: Shape,
    /// The name the user typed.
    name: String,
    /// The dimensions, in **millimetres** ([`SECTION_UNIT`]), in the family's canonical order.
    dimensions: Vec<(&'static str, f64)>,
    /// The group the profile is assigned to, or `None` for "leave the groups alone".
    group: Option<GroupId>,
}

impl Default for SectionDraft {
    fn default() -> Self {
        Self {
            shape: Shape::Round,
            name: String::new(),
            dimensions: default_dimensions(Shape::Round),
            group: None,
        }
    }
}

impl SectionDraft {
    /// A draft on the default profile of `shape`, assigned to `group`.
    fn new(shape: Shape, group: GroupId) -> Self {
        Self {
            shape,
            name: String::new(),
            dimensions: default_dimensions(shape),
            group: Some(group),
        }
    }

    /// The same draft, describing `shape` with its defaults.
    fn with_shape(&self, shape: Shape) -> Self {
        Self {
            shape,
            dimensions: default_dimensions(shape),
            ..self.clone()
        }
    }

    /// The dimensions in metres, as the model takes them.
    fn metres(&self) -> Vec<(&'static str, f64)> {
        self.dimensions
            .iter()
            .map(|(name, value)| (*name, to_metres(SECTION_UNIT, *value)))
            .collect()
    }

    /// The geometry the draft describes, or `None` while it describes none.
    fn contours(&self) -> Option<(Dimensions, Contours)> {
        let dimensions = Dimensions::of(self.shape, self.metres()).ok()?;
        let contours = self.shape.build(&dimensions);
        contours.is_section().then_some((dimensions, contours))
    }

    /// The properties of the profile the draft describes, or `None` while it describes none.
    fn properties(&self) -> Option<SectionProperties> {
        let (dimensions, contours) = self.contours()?;
        SectionProperties::of(
            &contours,
            self.shape.torsion(&dimensions),
            self.shape.shear(),
        )
        .ok()
    }

    /// The line `OK` queues.
    fn command(&self) -> String {
        let mut line = format!(
            "section add parametric {} \"{}\"",
            self.shape.token(),
            self.name.trim()
        );
        for (name, value) in &self.dimensions {
            line.push_str(&format!(" {name}={}", format_number(*value)));
        }
        if let Some(group) = self.group {
            line.push_str(&format!(" group {group}"));
        }
        line
    }
}

/// The dimensions of `shape` at their defaults, written in millimetres ([`SECTION_UNIT`]).
fn default_dimensions(shape: Shape) -> Vec<(&'static str, f64)> {
    shape
        .dimensions()
        .iter()
        .map(|dimension| (dimension.name, from_metres(SECTION_UNIT, dimension.default)))
        .collect()
}

/// Open state plus the pending profile of the Section dialog.
#[derive(Resource, Debug, Default)]
pub(crate) struct SectionDialog {
    /// Whether the dialog is currently shown.
    open: bool,
    /// Where the dialog sits, as a displacement from the centre of the view.
    offset: egui::Vec2,
    /// Where the pointer grabbed the title bar, as a displacement from the centre of the
    /// dialog; `None` unless a drag is running.
    grab: Option<egui::Vec2>,
    /// The profile being described; sent to the bus as a command on `OK`.
    draft: SectionDraft,
}

impl SectionDialog {
    /// Opens the dialog on the default profile of the `round` family, assigned to `group`.
    ///
    /// The dimension fields are **always** in millimetres ([`SECTION_UNIT`]): a profile is
    /// described in mm whatever the project length unit is.
    pub(crate) fn open(&mut self, group: GroupId) {
        self.open = true;
        self.offset = egui::Vec2::ZERO;
        self.grab = None;
        self.draft = SectionDraft::new(Shape::Round, group);
    }
    /// Closes the dialog; the accepted profile travels as a command, not through here.
    fn accept(&mut self) {
        self.open = false;
    }

    /// Closes the dialog without creating anything.
    fn close(&mut self) {
        self.open = false;
    }

    /// Whether the dialog is currently shown.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// The offset that places the dialog in this frame.
    fn placement(&self, pointer: Option<egui::Pos2>, view_centre: egui::Pos2) -> egui::Vec2 {
        modal_drag::placement(self.offset, self.grab, pointer, view_centre)
    }

    /// Records where the frame put the dialog and re-anchors a running drag on it.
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

/// Draws the Section dialog while it is open.
pub(crate) fn section_dialog(
    mut contexts: EguiContexts,
    mut dialog: ResMut<SectionDialog>,
    language: Res<Language>,
    colors: Res<GuiColors>,
    model: Res<crate::model::Model>,
    mut requests: MessageWriter<CommandRequest>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    if !dialog.open {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let t = language.translations();
    let unit_name = SECTION_UNIT.name();

    // Button presses are collected instead of acted on inside the closure, so the resource
    // is only mutated once the egui pass is over.
    let mut accept = false;
    let mut cancel = false;

    // The title bar is the move handle; the running drag is read before the modal is laid
    // out, so the placement comes from the pointer in the same frame.
    let handle_id = modal_drag::drag_handle_id(egui::Id::new(MODAL_ID));
    let dragging = ctx.is_being_dragged(handle_id);
    let gesture_changed = dragging != dialog.grab.is_some();
    if !dragging {
        dialog.grab = None;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let view_centre = ctx.content_rect().center();
    let placement = dialog.placement(pointer, view_centre);
    let before = dialog.offset;

    let modal = egui::Modal::new(MODAL_ID.into())
        .area(modal_drag::modal_area(egui::Id::new(MODAL_ID), placement))
        .frame(modal_drag::modal_frame(ctx, *colors))
        .show(ctx, |ui| {
            ui.set_width(DIALOG_WIDTH);
            ui.visuals_mut().override_text_color =
                Some(chrome::foregrounds(colors.background_frame).strong);
            modal_drag::drag_title(ui, handle_id, t.section_dialog_title);
            ui.separator();

            chrome::body(ui, *colors, |ui| {
                let mut picked_shape = dialog.draft.shape;
                ui.horizontal(|ui| {
                    ui.label(t.label_section_shape);
                    egui::ComboBox::from_id_salt("rfea_section_shape")
                        .selected_text(t.section_shape(dialog.draft.shape))
                        .show_ui(ui, |ui| {
                            for shape in Shape::ALL {
                                ui.selectable_value(
                                    &mut picked_shape,
                                    shape,
                                    t.section_shape(shape),
                                );
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label(t.label_section_name);
                    ui.add(
                        egui::TextEdit::singleline(&mut dialog.draft.name)
                            .desired_width(f32::INFINITY),
                    );
                });

                let selected = dialog
                    .draft
                    .group
                    .and_then(|id| model.group(id))
                    .map(|group| group.name.clone())
                    .unwrap_or_else(|| t.section_none.to_owned());
                ui.horizontal(|ui| {
                    ui.label(t.label_section_group);
                    egui::ComboBox::from_id_salt("rfea_section_group")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(dialog.draft.group.is_none(), t.section_none)
                                .clicked()
                            {
                                dialog.draft.group = None;
                            }
                            for group in model.groups() {
                                if ui
                                    .selectable_label(
                                        dialog.draft.group == Some(group.id),
                                        &group.name,
                                    )
                                    .clicked()
                                {
                                    dialog.draft.group = Some(group.id);
                                }
                            }
                        });
                });

                ui.horizontal(|ui| {
                    for (name, value) in dialog.draft.dimensions.iter_mut() {
                        ui.label(*name);
                        ui.add(
                            egui::DragValue::new(value)
                                .speed(0.01)
                                .max_decimals(4)
                                .suffix(format!(" {unit_name}")),
                        );
                    }
                });

                // The shape decides the dimensions, so switching it starts the new family
                // from its own defaults and keeps the name and the group.
                if picked_shape != dialog.draft.shape {
                    dialog.draft = dialog.draft.with_shape(picked_shape);
                }

                ui.separator();
                let properties = dialog.draft.properties();
                let preview = dialog.draft.contours();
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), PREVIEW_HEIGHT),
                    egui::Sense::hover(),
                );
                paint_preview(
                    ui,
                    rect,
                    *colors,
                    preview.as_ref().map(|(_, contours)| contours),
                );

                if let Some(properties) = &properties {
                    ui.label(format!(
                        "A {} cm2   J {} cm4   Iy {} cm4   Iz {} cm4",
                        value(properties.area_cm2()),
                        value(SectionProperties::cm4(properties.j)),
                        value(SectionProperties::cm4(properties.iy)),
                        value(SectionProperties::cm4(properties.iz)),
                    ));
                }

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = properties.is_some() && !dialog.draft.name.trim().is_empty();
                    accept = ui
                        .add_enabled(ready, egui::Button::new(t.button_ok))
                        .clicked();
                    cancel = ui.button(t.button_cancel).clicked();
                });
            });
        });

    if modal.should_close() {
        cancel = true;
    }

    if dragging {
        dialog.follow(modal.response.rect.center(), view_centre, pointer);
    }
    if gesture_changed || dialog.offset != before {
        redraw.write(RequestRedraw);
    }

    if accept {
        let command = dialog.draft.command();
        requests.write(CommandRequest::new(command));
        dialog.accept();
    } else if cancel {
        dialog.close();
    }
}

/// `value` with three decimals at most, no trailing zeros.
fn value(value: f64) -> String {
    format_number((value * 1e3).round() / 1e3)
}

/// Paints `contours` into `rect`, on the recessed well, keeping their aspect ratio.
fn paint_preview(ui: &egui::Ui, rect: egui::Rect, colors: GuiColors, contours: Option<&Contours>) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2, colors.background_intermediate);
    let Some(contours) = contours else {
        return;
    };
    let Some((min, max)) = contours.bounds() else {
        return;
    };
    let span = (max - min).max(bevy::math::DVec2::splat(1e-9));
    let inner = rect.shrink(8.0);
    let scale = (inner.width() / span.x as f32).min(inner.height() / span.y as f32) * 0.9;
    let centre = (min + max) * 0.5;
    let colour = chrome::foregrounds(colors.background_intermediate).strong;
    for points in contours.polylines() {
        let screen: Vec<egui::Pos2> = points
            .iter()
            .map(|point| {
                inner.center()
                    + egui::vec2(
                        ((point.x - centre.x) as f32) * scale,
                        -((point.y - centre.y) as f32) * scale,
                    )
            })
            .collect();
        if screen.len() >= 2 {
            painter.add(egui::Shape::line(screen, egui::Stroke::new(1.0, colour)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dialog opened on group 2.
    fn opened() -> SectionDialog {
        let mut dialog = SectionDialog::default();
        dialog.open(GroupId::new(2));
        dialog
    }

    #[test]
    fn opening_seeds_the_round_defaults_in_millimetres() {
        let dialog = opened();
        assert!(dialog.is_open());
        assert_eq!(dialog.draft.shape, Shape::Round);
        // 2 cm, which is always 20 mm at this interface.
        assert_eq!(dialog.draft.dimensions, vec![("d", 20.0)]);
        assert_eq!(dialog.draft.group, Some(GroupId::new(2)));
        assert_eq!(dialog.offset, egui::Vec2::ZERO);
        assert_eq!(dialog.grab, None);
        // The default profile is a section, so the preview and the read-out are live.
        assert!(dialog.draft.properties().is_some());
    }

    #[test]
    fn the_draft_queues_one_creation_line() {
        let mut dialog = opened();
        dialog.draft.name = "  Bar  ".to_owned();
        assert_eq!(
            dialog.draft.command(),
            "section add parametric round \"Bar\" d=20 group 2"
        );
        // Clearing the group drops the tail: the command then adds the profile only.
        dialog.draft.group = None;
        assert_eq!(
            dialog.draft.command(),
            "section add parametric round \"Bar\" d=20"
        );
    }

    #[test]
    fn switching_the_shape_starts_its_own_dimensions() {
        let mut dialog = opened();
        dialog.draft.name = "Beam".to_owned();
        dialog.draft = dialog.draft.with_shape(Shape::Rect);
        let names: Vec<&str> = dialog
            .draft
            .dimensions
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(names, ["h", "b"]);
        // The defaults are the family's own, in the project unit: 10 cm and 5 cm.
        assert_eq!(dialog.draft.dimensions, vec![("h", 100.0), ("b", 50.0)]);
        // The name and the group survive the switch.
        assert_eq!(dialog.draft.name, "Beam");
        assert_eq!(dialog.draft.group, Some(GroupId::new(2)));
    }

    #[test]
    fn a_profile_with_no_geometry_has_no_preview_and_no_properties() {
        let mut dialog = opened();
        dialog.draft = dialog.draft.with_shape(Shape::Pipe);
        // A wall that swallows the hole: positive dimensions, no profile.
        dialog.draft.dimensions = vec![("d", 20.0), ("t", 10.0)];
        assert!(dialog.draft.contours().is_none());
        assert!(dialog.draft.properties().is_none());
    }

    #[test]
    fn accept_and_close_both_hide_the_dialog() {
        let mut dialog = opened();
        dialog.accept();
        assert!(!dialog.is_open());
        dialog.open(GroupId::new(2));
        dialog.close();
        assert!(!dialog.is_open());
    }
}
