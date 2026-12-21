//! The tiled workspace: the 3D view, the console, the tool sidedock and the two
//! model sheets arranged as `egui_tiles` panes.
//!
//! The menu strip and the status bar stay fixed; the room between them belongs to
//! the tile tree. Every pane has a tab (the tree is simplified with
//! `all_panes_must_have_tabs`), so it can be dragged to any edge, stacked with
//! another pane or resized by dragging a separator. The arrangement and the
//! relative sizes live in [`crate::app::settings::TilesFile`] and are written with
//! the other user settings.
//!
//! The panes draw themselves in their own modules: this module only decides where
//! each pane sits, publishes the rectangle it was given ([`PaneSlot`]) and, for the
//! 3D view, the rectangle the render camera takes ([`TilesView`]). It never draws a
//! pane body, so no UI logic lives here twice.

use bevy::camera::{Projection, Viewport};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::{EguiContexts, egui};
use egui_tiles::{
    Behavior, Container, ContainerKind, EditAction, ResizeState, SimplificationOptions, TabState,
    Tile, TileId, Tiles, Tree, UiResponse,
};

use super::app_bar::bar_height;
use super::chrome;
use super::console::ConsolePanel;
use super::gizmo::context_menu_style;
use super::properties::PropertiesPanel;
use super::section_view::{SECTION_SAVE_COMMAND, SECTION_SAVE_LIBRARY_COMMAND, SectionView};
use super::sidebar::SidebarPanel;
use super::status_bar::status_height;
use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{
    ConsoleLayout, DockSide, FontSettings, GuiColors, MenuSettings, PaneKind, PropertiesLayout,
    SidebarLayout, SidebarSide, TileNode, TilesFile,
};
use crate::command::{CommandRequest, section_name_command};
use crate::i18n::{Language, Translations};

/// Id of the root ui the tree is built in.
const ROOT_UI_ID: &str = "rfea_tiles_root";

/// Id of the tree itself, used by egui to track a tab drag.
const TREE_ID: &str = "rfea_workspace";

/// Id of the section editor tab's rename field, so its text cursor and selection survive the
/// frames of one rename.
const TAB_RENAME_ID: &str = "rfea_section_tab_rename";

/// Narrowest the rename field's tab gets, in egui points, so an empty buffer is still a target.
const TAB_RENAME_MIN_WIDTH: f32 = 80.0;

/// Space to the left and right of a tab's title, in egui points (`egui_tiles`' own default
/// `tab_title_spacing`, which the stock tab keeps): the rename field sits in the same margins.
const TAB_TITLE_SPACING: f32 = 8.0;

/// Size of the cross on the section editor's tab, in egui points (`egui_tiles`' own
/// `close_button_outer_size`, so the editor's tab keeps the stock tab's proportions).
const TAB_CLOSE_SIZE: f32 = 12.0;

/// Room the cross takes before it, in egui points (the stock close button's inner left margin).
const TAB_CLOSE_PADDING: f32 = 4.0;

/// The line the cross of the section editor's tab queues: `section discard` closes the editor -
/// and asks first (the "Unsaved section" prompt) while the draft holds work the project does not
/// have.
const SECTION_DISCARD_COMMAND: &str = "section discard";

/// One pane of the workspace.
///
/// The variants are exactly the [`PaneKind`]s, so the saved file and the running
/// tree name a pane the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Pane {
    /// The 3D view.
    Viewport,
    /// The command-line console.
    Console,
    /// The docked tool sidedock.
    ToolSidedock,
    /// The properties panel: the node table and the beam table as its two tabs.
    Properties,
    /// The custom-section editor: the 2D Y–Z canvas, a tab of the 3D view's group.
    SectionEditor,
}

impl Pane {
    /// Every pane, in the order the workspace stacks them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Viewport,
        Self::Console,
        Self::ToolSidedock,
        Self::Properties,
        Self::SectionEditor,
    ];

    /// The saved name of this pane.
    fn kind(self) -> PaneKind {
        match self {
            Self::Viewport => PaneKind::Viewport,
            Self::Console => PaneKind::Console,
            Self::ToolSidedock => PaneKind::ToolSidedock,
            Self::Properties => PaneKind::Properties,
            Self::SectionEditor => PaneKind::SectionEditor,
        }
    }

    /// The pane a saved name stands for.
    fn of(kind: PaneKind) -> Self {
        match kind {
            PaneKind::Viewport => Self::Viewport,
            PaneKind::Console => Self::Console,
            PaneKind::ToolSidedock => Self::ToolSidedock,
            PaneKind::Properties => Self::Properties,
            PaneKind::SectionEditor => Self::SectionEditor,
        }
    }

    /// Index into the per-pane arrays of [`TilesState`].
    fn index(self) -> usize {
        match self {
            Self::Viewport => 0,
            Self::Console => 1,
            Self::ToolSidedock => 2,
            Self::Properties => 3,
            Self::SectionEditor => 4,
        }
    }

    /// The translated tab title. The editor's is the section's name (see [`TilesBehavior`]).
    fn title(self, t: &Translations) -> &'static str {
        match self {
            Self::Viewport => t.pane_view_3d,
            Self::Console => t.command_line,
            Self::ToolSidedock => t.tool_sidedock,
            Self::Properties => t.pane_properties,
            Self::SectionEditor => t.pane_section,
        }
    }
}

/// The rectangle a panel system draws into this frame.
///
/// The tile tree owns where a pane is; the panel systems own what it draws. They
/// read this slot instead of computing a strip from the window, so a pane that has
/// been dragged into a tab group is simply not laid out (it is [`Self::Hidden`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum PaneSlot {
    /// No tile tree is running (a headless test, or the panel's own draw test):
    /// the panel keeps computing its docked strip as it always did.
    #[default]
    Unmanaged,
    /// The pane is not laid out this frame - hidden, or another tab of its group
    /// is open.
    Hidden,
    /// The rectangle the pane's body occupies, in window points.
    At(egui::Rect),
}

impl PaneSlot {
    /// Whether a tile tree is deciding the layout.
    pub(crate) fn is_tiled(self) -> bool {
        !matches!(self, Self::Unmanaged)
    }
}

/// One edge of the tiled area a pane can be docked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TileSide {
    /// Above the 3D view.
    Top,
    /// Below the 3D view.
    Bottom,
    /// Left of the 3D view.
    Left,
    /// Right of the 3D view.
    Right,
}

impl TileSide {
    /// The direction of the split this edge belongs to.
    fn dir(self) -> egui_tiles::LinearDir {
        match self {
            Self::Top | Self::Bottom => egui_tiles::LinearDir::Vertical,
            Self::Left | Self::Right => egui_tiles::LinearDir::Horizontal,
        }
    }

    /// Whether the pane goes before the 3D view (`true`) or after it.
    fn at_start(self) -> bool {
        matches!(self, Self::Top | Self::Left)
    }

    /// The edge a console dock side stands for.
    pub(crate) fn of_console(dock: DockSide) -> Self {
        match dock {
            DockSide::Top => Self::Top,
            DockSide::Bottom => Self::Bottom,
            DockSide::Left => Self::Left,
            DockSide::Right => Self::Right,
        }
    }

    /// The edge a tool sidedock side stands for.
    pub(crate) fn of_sidebar(side: SidebarSide) -> Self {
        match side {
            SidebarSide::Left => Self::Left,
            SidebarSide::Right => Self::Right,
        }
    }
}

/// A change to the arrangement a command asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LayoutRequest {
    /// Move `pane` to the named edge of the workspace, taking `points` along it.
    Dock {
        /// The pane to move.
        pane: Pane,
        /// The edge it should take.
        side: TileSide,
        /// Its thickness along that edge, in egui points.
        points: f32,
    },
    /// Resize `pane` to `points` along its split.
    Extent {
        /// The pane to resize.
        pane: Pane,
        /// Its new size along the split, in egui points.
        points: f32,
    },
    /// Resize `pane` to `points` **across** the workspace.
    ///
    /// A pane stacked in a column - the properties panel under the tool sidedock - is
    /// sized by the horizontal split that gives the column its width, not by the split it
    /// sits in, so `properties width` moves that share.
    Width {
        /// The pane to resize.
        pane: Pane,
        /// Its new width, in egui points.
        points: f32,
    },
    /// Open `pane`'s tab: it becomes the tab its group shows.
    ///
    /// A pane that shares its group with another one is shown *and* opened by the
    /// command that names it, so the two lists are one tab click apart.
    Focus {
        /// The pane whose tab has to come to the front.
        pane: Pane,
    },
}

/// The live workspace: the tile tree, the persisted shape it last had, and the
/// rectangles the panes took last pass.
#[derive(Resource)]
pub(crate) struct TilesState {
    /// The tile tree the ui draws.
    tree: Tree<Pane>,
    /// The arrangement as it is written to the settings file.
    file: TilesFile,
    /// The changes a command asked for that the next pass has not applied yet, in
    /// the order they were queued - showing a sheet both sizes its pane and opens
    /// its tab.
    requests: Vec<LayoutRequest>,
    /// The rectangle each pane took in the last layout pass.
    rects: [Option<egui::Rect>; 5],
    /// The tree changed and the settings file has not been told yet.
    dirty: bool,
}

impl Default for TilesState {
    /// A workspace laid out from the default panel layouts.
    fn default() -> Self {
        let tree = tree_from_layouts(
            ConsoleLayout::default(),
            SidebarLayout::default(),
            PropertiesLayout::default(),
        );
        let file = file_from_tree(&tree);
        Self {
            tree,
            file,
            requests: Vec::new(),
            rects: [None; 5],
            dirty: false,
        }
    }
}

impl TilesState {
    /// The tile tree, for the tests.
    #[cfg(test)]
    pub(crate) fn tree(&self) -> &Tree<Pane> {
        &self.tree
    }

    /// The rectangle `pane` took in the last pass, if it was laid out.
    pub(crate) fn pane_rect(&self, pane: Pane) -> Option<egui::Rect> {
        self.rects[pane.index()]
    }

    /// Asks the next layout pass to apply `request`.
    ///
    /// Requests queue in the order they were made: a command that both resizes a
    /// pane and opens its tab (`nodetable width`) has both applied.
    pub(crate) fn request(&mut self, request: LayoutRequest) {
        self.requests.push(request);
    }

    /// Takes the layout that has to be written, clearing the flag.
    ///
    /// `None` while nothing changed, so a frame that only laid the tree out again
    /// does not dirty the settings file.
    pub(crate) fn take_dirty(&mut self) -> Option<TilesFile> {
        if self.dirty {
            self.dirty = false;
            Some(self.file.clone())
        } else {
            None
        }
    }

    /// Rebuilds the workspace from a saved arrangement, or from the panel layouts
    /// while none has been saved yet.
    pub(crate) fn rebuild_from(
        &mut self,
        file: &TilesFile,
        console: ConsoleLayout,
        sidebar: SidebarLayout,
        properties: PropertiesLayout,
    ) {
        let previous = self.file.clone();
        self.tree = tree_from_file(file, console, sidebar, properties);
        let stored = if file.is_empty() {
            file_from_tree(&self.tree)
        } else {
            file.clone()
        };
        // Only an arrangement that really moved is written back, so restoring the
        // file the workspace already had does not dirty it. A file that had no
        // `[tiles]` table gets the built workspace written on the first pass.
        self.dirty = file.is_empty() || stored != previous;
        self.file = stored;
        self.rects = [None; 5];
        self.requests.clear();
    }

    /// The tile a pane lives on, if the tree still holds it.
    fn pane_id(&self, pane: Pane) -> Option<TileId> {
        self.tree.tiles.find_pane(&pane)
    }

    /// Applies the requests commands queued, with the rectangles of the last pass.
    fn apply_pending(&mut self, edited: &mut bool) {
        let pending = std::mem::take(&mut self.requests);
        for request in pending {
            match request {
                LayoutRequest::Dock { pane, side, points } => {
                    self.dock(pane, side);
                    // The pane's rectangle still describes the old layout, so the
                    // requested thickness lands on the next pass, when the new split has
                    // been laid out.
                    self.requests.push(LayoutRequest::Extent { pane, points });
                    *edited = true;
                }
                LayoutRequest::Extent { pane, points } => {
                    if self.resize(pane, points) {
                        *edited = true;
                    } else {
                        // The pane is hidden or on an inactive tab: keep the request until
                        // it has a rectangle to size.
                        self.requests.push(request);
                    }
                }
                LayoutRequest::Width { pane, points } => {
                    if self.resize_across(pane, points) {
                        *edited = true;
                    } else {
                        self.requests.push(request);
                    }
                }
                LayoutRequest::Focus { pane } => {
                    if self.focus(pane) {
                        *edited = true;
                    }
                }
            }
        }
    }

    /// Opens `pane`'s tab, so the command that names a sheet brings it to the front.
    ///
    /// Returns `false` while the pane is hidden (a hidden pane has no tab) or when its
    /// tab is already the one its group shows, so a request that changes nothing never
    /// dirties the saved arrangement.
    fn focus(&mut self, pane: Pane) -> bool {
        let Some(pane_id) = self.pane_id(pane) else {
            return false;
        };
        if !self.tree.tiles.is_visible(pane_id) {
            return false;
        }
        let Some(parent) = self.tree.tiles.parent_of(pane_id) else {
            return false;
        };
        let Some(Tile::Container(Container::Tabs(tabs))) = self.tree.tiles.get_mut(parent) else {
            return false;
        };
        if tabs.is_active(pane_id) {
            return false;
        }
        tabs.set_active(pane_id);
        true
    }

    /// Moves `pane` to `side` of the workspace.
    fn dock(&mut self, pane: Pane, side: TileSide) {
        let Some(pane_id) = self.pane_id(pane) else {
            return;
        };
        ensure_root_split(&mut self.tree, side.dir());
        let Some(root) = self.tree.root else {
            return;
        };
        let count = match self.tree.tiles.get(root) {
            Some(Tile::Container(container)) => container.num_children(),
            _ => 0,
        };
        let index = if side.at_start() { 0 } else { count };
        self.tree
            .move_tile_to_container(pane_id, root, index, false);
        // Something to look at before a `points`-based resize lands: a quarter of
        // the workspace, the share the panel layouts start with too.
        set_pane_fraction(&mut self.tree, pane_id, 0.25);
    }

    /// Gives `pane` `points` along its split, converted with the size the pane
    /// took last pass.
    ///
    /// Returns `false` while the pane has no rectangle yet, so the caller can keep
    /// the request until it is shown.
    fn resize(&mut self, pane: Pane, points: f32) -> bool {
        if !points.is_finite() || points <= 0.0 {
            return true;
        }
        let Some(pane_id) = self.pane_id(pane) else {
            return true;
        };
        let Some(rect) = self.pane_rect(pane) else {
            return false;
        };
        let Some((dir, fraction)) = split_dir_of(&self.tree, pane_id) else {
            return false;
        };
        let drawn = match dir {
            egui_tiles::LinearDir::Horizontal => rect.width(),
            egui_tiles::LinearDir::Vertical => rect.height(),
        };
        if drawn <= 1.0 || fraction <= 0.0 {
            return false;
        }
        // The pane covers `fraction` of its split, so the split is `drawn / fraction`
        // points long and the requested thickness is that many points of it.
        let split = drawn / fraction;
        let next = (points / split).clamp(0.05, 0.95);
        set_pane_fraction(&mut self.tree, pane_id, next);
        true
    }

    /// Gives `pane` `points` **across** the workspace, converted with the rectangle the
    /// pane took last pass.
    ///
    /// A pane stacked in a column - the properties panel under the tool sidedock - is not
    /// sized by its own split but by the horizontal one that gives the column its width,
    /// so the request walks up to the nearest horizontal split. Returns `false` while the
    /// pane has no rectangle yet, so the caller can keep the request until it is shown.
    fn resize_across(&mut self, pane: Pane, points: f32) -> bool {
        if !points.is_finite() || points <= 0.0 {
            return true;
        }
        let Some(pane_id) = self.pane_id(pane) else {
            return true;
        };
        let Some(rect) = self.pane_rect(pane) else {
            return false;
        };
        let Some((split_id, child)) = horizontal_split_of(&self.tree, pane_id) else {
            return true;
        };
        let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get(split_id) else {
            return true;
        };
        let total: f32 = linear
            .children
            .iter()
            .filter(|id| self.tree.tiles.is_visible_in_layout(**id))
            .map(|id| linear.shares[*id])
            .sum();
        if total <= 0.0 {
            return true;
        }
        let fraction = linear.shares[child] / total;
        let drawn = rect.width();
        if drawn <= 1.0 || fraction <= 0.0 {
            return false;
        }
        let split = drawn / fraction;
        let next = (points / split).clamp(0.05, 0.95);
        set_child_fraction(&mut self.tree, split_id, child, next);
        true
    }

    /// Mirrors the panel layouts into tile visibility.
    ///
    /// The layout resources stay the owners of *whether* a pane is shown (a command
    /// writes them), while the tree owns *where* it sits; this is the one bridge
    /// between the two, and it reports whether anything changed so the pass can ask
    /// for a redraw.
    fn sync_visibility(
        &mut self,
        console: ConsoleLayout,
        sidebar: SidebarLayout,
        properties: PropertiesLayout,
        section_editor: bool,
    ) -> bool {
        let wanted = [
            (Pane::Viewport, true),
            (Pane::Console, console.visible),
            (Pane::ToolSidedock, sidebar.visible),
            (Pane::Properties, properties.visible),
            (Pane::SectionEditor, section_editor),
        ];
        let mut changed = false;
        for (pane, visible) in wanted {
            let Some(id) = self.tree.tiles.find_pane(&pane) else {
                continue;
            };
            if self.tree.tiles.is_visible(id) != visible {
                self.tree.tiles.set_visible(id, visible);
                changed = true;
            }
        }
        changed
    }

    /// Remembers where each pane was drawn.
    fn record_rects(&mut self) {
        for pane in Pane::ALL {
            let id = self.tree.tiles.find_pane(&pane);
            self.rects[pane.index()] = id.and_then(|id| self.tree.tiles.rect(id));
        }
    }

    /// Takes the arrangement the tree has now, marking the file dirty when it moved.
    fn capture_layout(&mut self) -> bool {
        let file = file_from_tree(&self.tree);
        if file != self.file {
            self.file = file;
            self.dirty = true;
            true
        } else {
            false
        }
    }
}

/// Makes sure the root of `tree` splits along `dir`.
///
/// A docked pane has to live in a linear container; when the workspace root is a
/// tab group (or splits the other way) it is converted, or wrapped in a new split
/// that keeps it as its only child - the pane being docked is inserted beside it.
fn ensure_root_split(tree: &mut Tree<Pane>, dir: egui_tiles::LinearDir) {
    let Some(root) = tree.root else {
        return;
    };
    let is_dir = matches!(
        tree.tiles.get(root),
        Some(Tile::Container(Container::Linear(linear))) if linear.dir == dir
    );
    if is_dir {
        return;
    }
    match tree.tiles.get(root).and_then(Tile::container_kind) {
        Some(ContainerKind::Horizontal | ContainerKind::Vertical) => {
            let kind = match dir {
                egui_tiles::LinearDir::Horizontal => ContainerKind::Horizontal,
                egui_tiles::LinearDir::Vertical => ContainerKind::Vertical,
            };
            if let Some(Tile::Container(container)) = tree.tiles.get_mut(root) {
                container.set_kind(kind);
            }
        }
        _ => {
            let wrapper = match dir {
                egui_tiles::LinearDir::Horizontal => tree.tiles.insert_horizontal_tile(vec![root]),
                egui_tiles::LinearDir::Vertical => tree.tiles.insert_vertical_tile(vec![root]),
            };
            tree.root = Some(wrapper);
        }
    }
}

/// The direction and the current fraction of the split `pane_id` belongs to.
fn split_dir_of(tree: &Tree<Pane>, pane_id: TileId) -> Option<(egui_tiles::LinearDir, f32)> {
    let (split_id, child) = split_of(tree, pane_id)?;
    let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get(split_id) else {
        return None;
    };
    let children: Vec<TileId> = match tree.tiles.get(split_id) {
        Some(Tile::Container(container)) => container.children().copied().collect(),
        _ => return None,
    };
    let total: f32 = children
        .iter()
        .filter(|id| tree.tiles.is_visible_in_layout(**id))
        .map(|id| linear.shares[*id])
        .sum();
    if total <= 0.0 {
        return None;
    }
    Some((linear.dir, linear.shares[child] / total))
}

/// The linear split `pane_id` is sized by, and the child of that split it belongs
/// to (the tab group it sits in, when it has tabs).
fn split_of(tree: &Tree<Pane>, pane_id: TileId) -> Option<(TileId, TileId)> {
    let parent = tree.tiles.parent_of(pane_id)?;
    match tree.tiles.get(parent) {
        Some(Tile::Container(Container::Linear(_))) => Some((parent, pane_id)),
        Some(Tile::Container(Container::Tabs(_))) => {
            tree.tiles.parent_of(parent).map(|split| (split, parent))
        }
        _ => None,
    }
}

/// The nearest **horizontal** split above `pane_id`, with the child of it the pane belongs
/// to.
///
/// A pane stacked in a column sits in a vertical split; the *width* of that column is a
/// share of the horizontal split above it, which is what a width request sizes.
fn horizontal_split_of(tree: &Tree<Pane>, pane_id: TileId) -> Option<(TileId, TileId)> {
    let mut child = pane_id;
    loop {
        let parent = tree.tiles.parent_of(child)?;
        if let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get(parent)
            && linear.dir == egui_tiles::LinearDir::Horizontal
        {
            return Some((parent, child));
        }
        child = parent;
    }
}

/// Gives `pane_id` the fraction `fraction` of the split it is sized by.
fn set_pane_fraction(tree: &mut Tree<Pane>, pane_id: TileId, fraction: f32) {
    let Some((split_id, child)) = split_of(tree, pane_id) else {
        return;
    };
    set_child_fraction(tree, split_id, child, fraction);
}

/// Gives `child` the fraction `fraction` of `split_id`, sharing the rest between its
/// siblings in their current proportions.
fn set_child_fraction(tree: &mut Tree<Pane>, split_id: TileId, child: TileId, fraction: f32) {
    let visible: Vec<TileId> = match tree.tiles.get(split_id) {
        Some(Tile::Container(container)) => container
            .children()
            .copied()
            .filter(|id| tree.tiles.is_visible_in_layout(*id))
            .collect(),
        _ => return,
    };
    let Some(Tile::Container(Container::Linear(linear))) = tree.tiles.get_mut(split_id) else {
        return;
    };
    let fraction = fraction.clamp(0.05, 0.95);
    let others: Vec<TileId> = visible.into_iter().filter(|id| *id != child).collect();
    let other_sum: f32 = others.iter().map(|id| linear.shares[*id]).sum();
    for id in &others {
        let share = if other_sum > 0.0 {
            linear.shares[*id] / other_sum * (1.0 - fraction)
        } else {
            (1.0 - fraction) / others.len() as f32
        };
        linear.shares.set_share(*id, share);
    }
    linear.shares.set_share(child, fraction);
}

/// Builds the workspace a settings file describes, or the one its panel layouts
/// ask for while no arrangement has been saved yet.
pub(crate) fn tree_from_file(
    file: &TilesFile,
    console: ConsoleLayout,
    sidebar: SidebarLayout,
    properties: PropertiesLayout,
) -> Tree<Pane> {
    if file.is_empty() {
        return tree_from_layouts(console, sidebar, properties);
    }
    // Every pane must survive the round trip: a hand-edited file that dropped one
    // (or named it twice) is refused, and the panel layouts rebuild the workspace.
    if let Some(tree) = tree_from_nodes(file)
        && Pane::ALL
            .iter()
            .all(|pane| tree.tiles.find_pane(pane).is_some())
    {
        return tree;
    }
    tree_from_layouts(console, sidebar, properties)
}

/// Builds the default workspace from the panel layouts.
///
/// This is what a settings file written before the tile tree existed restores: the
/// console on its dock side, the tool sidedock on its side **with the properties panel
/// stacked under it**, and the 3D view taking the rest. The shares are the fractions the
/// panels start with; a drag stores the user's own values from then on.
fn tree_from_layouts(
    console: ConsoleLayout,
    sidebar: SidebarLayout,
    properties: PropertiesLayout,
) -> Tree<Pane> {
    let mut tiles = Tiles::default();
    // The 3D view and the custom-section editor share one tab group: the editor opens as a tab
    // **against** the 3D view, and only one of the two is shown at a time.
    let view = tiles.insert_pane(Pane::Viewport);
    let editor = tiles.insert_pane(Pane::SectionEditor);
    let view_tabs = tiles.insert_tab_tile(vec![view, editor]);
    tiles.set_visible(editor, false);

    let console_pane = tiles.insert_pane(Pane::Console);
    let console_tabs = tiles.insert_tab_tile(vec![console_pane]);
    let center = match console.dock {
        DockSide::Bottom => tiles.insert_vertical_tile(vec![view_tabs, console_tabs]),
        DockSide::Top => tiles.insert_vertical_tile(vec![console_tabs, view_tabs]),
        DockSide::Left => tiles.insert_horizontal_tile(vec![console_tabs, view_tabs]),
        DockSide::Right => tiles.insert_horizontal_tile(vec![view_tabs, console_tabs]),
    };
    set_share_list(&mut tiles, center, &[(view_tabs, 5.0), (console_tabs, 2.0)]);

    // The tool sidedock takes a column and the properties panel is stacked **under** it:
    // the tools on top, the list of what they make below.
    let tool_pane = tiles.insert_pane(Pane::ToolSidedock);
    let tool_tabs = tiles.insert_tab_tile(vec![tool_pane]);
    let properties_pane = tiles.insert_pane(Pane::Properties);
    let properties_tabs = tiles.insert_tab_tile(vec![properties_pane]);
    let side = tiles.insert_vertical_tile(vec![tool_tabs, properties_tabs]);
    set_share_list(
        &mut tiles,
        side,
        &[(tool_tabs, 1.0), (properties_tabs, 1.0)],
    );

    let root = match sidebar.side {
        SidebarSide::Left => tiles.insert_horizontal_tile(vec![side, center]),
        SidebarSide::Right => tiles.insert_horizontal_tile(vec![center, side]),
    };
    set_share_list(&mut tiles, root, &[(side, 2.5), (center, 7.5)]);

    tiles.set_visible(properties_pane, properties.visible);
    Tree::new(TREE_ID, root, tiles)
}

/// Sets the shares of `children` on a container that was just built.
fn set_share_list(tiles: &mut Tiles<Pane>, container: TileId, shares: &[(TileId, f32)]) {
    let Some(Tile::Container(Container::Linear(linear))) = tiles.get_mut(container) else {
        return;
    };
    for (child, share) in shares {
        linear.shares.set_share(*child, *share);
    }
}

/// Rebuilds a tree from a saved node list, refusing anything malformed.
fn tree_from_nodes(file: &TilesFile) -> Option<Tree<Pane>> {
    let root_index = file.root?;
    let mut tiles = Tiles::default();
    let mut built: Vec<Option<TileId>> = vec![None; file.nodes.len()];
    let mut visiting = vec![false; file.nodes.len()];
    let root = build_node(root_index, file, &mut tiles, &mut built, &mut visiting)?;
    Some(Tree::new(TREE_ID, root, tiles))
}

/// Builds one node of a saved list, children first.
fn build_node(
    index: usize,
    file: &TilesFile,
    tiles: &mut Tiles<Pane>,
    built: &mut [Option<TileId>],
    visiting: &mut [bool],
) -> Option<TileId> {
    if index >= file.nodes.len() || visiting[index] {
        return None;
    }
    if built[index].is_some() {
        // A node referenced twice would be a tile with two parents; refuse it.
        return None;
    }
    visiting[index] = true;
    let id = match &file.nodes[index] {
        TileNode::Pane { pane, visible } => {
            let id = tiles.insert_pane(Pane::of(*pane));
            tiles.set_visible(id, *visible);
            id
        }
        TileNode::Tabs { children, active } => {
            let ids = build_children(children, file, tiles, built, visiting)?;
            let id = tiles.insert_tab_tile(ids.clone());
            if let Some(Tile::Container(Container::Tabs(tabs))) = tiles.get_mut(id) {
                tabs.active = active
                    .and_then(|active| children.iter().position(|child| *child == active))
                    .and_then(|position| ids.get(position).copied());
            }
            id
        }
        TileNode::Horizontal { children, shares } => {
            let ids = build_children(children, file, tiles, built, visiting)?;
            let id = tiles.insert_horizontal_tile(ids.clone());
            set_saved_shares(tiles, id, &ids, shares);
            id
        }
        TileNode::Vertical { children, shares } => {
            let ids = build_children(children, file, tiles, built, visiting)?;
            let id = tiles.insert_vertical_tile(ids.clone());
            set_saved_shares(tiles, id, &ids, shares);
            id
        }
    };
    built[index] = Some(id);
    visiting[index] = false;
    Some(id)
}

/// Builds every child of a saved container, in order.
fn build_children(
    children: &[usize],
    file: &TilesFile,
    tiles: &mut Tiles<Pane>,
    built: &mut [Option<TileId>],
    visiting: &mut [bool],
) -> Option<Vec<TileId>> {
    children
        .iter()
        .map(|child| build_node(*child, file, tiles, built, visiting))
        .collect()
}

/// Applies a saved share list, falling back to an even split.
fn set_saved_shares(tiles: &mut Tiles<Pane>, container: TileId, ids: &[TileId], shares: &[f32]) {
    let Some(Tile::Container(Container::Linear(linear))) = tiles.get_mut(container) else {
        return;
    };
    for (position, id) in ids.iter().enumerate() {
        let share = shares
            .get(position)
            .copied()
            .filter(|share| share.is_finite() && *share > 0.0)
            .unwrap_or(1.0);
        linear.shares.set_share(*id, share);
    }
}

/// Writes the tree as the flat node list the settings file holds.
pub(crate) fn file_from_tree(tree: &Tree<Pane>) -> TilesFile {
    let mut file = TilesFile::default();
    let Some(root) = tree.root else {
        return file;
    };
    file.root = Some(write_node(root, tree, &mut file));
    file
}

/// Writes one tile and its children, returning the index the node got.
fn write_node(id: TileId, tree: &Tree<Pane>, file: &mut TilesFile) -> usize {
    let node = match tree.tiles.get(id) {
        Some(Tile::Pane(pane)) => TileNode::Pane {
            pane: pane.kind(),
            visible: tree.tiles.is_visible(id),
        },
        Some(Tile::Container(Container::Tabs(tabs))) => {
            let children: Vec<usize> = tabs
                .children
                .iter()
                .map(|child| write_node(*child, tree, file))
                .collect();
            let active = tabs
                .active
                .and_then(|active| tabs.children.iter().position(|child| *child == active))
                .and_then(|position| children.get(position).copied());
            TileNode::Tabs { children, active }
        }
        Some(Tile::Container(Container::Linear(linear))) => {
            let children: Vec<usize> = linear
                .children
                .iter()
                .map(|child| write_node(*child, tree, file))
                .collect();
            let shares = linear
                .children
                .iter()
                .map(|child| linear.shares[*child])
                .collect();
            match linear.dir {
                egui_tiles::LinearDir::Horizontal => TileNode::Horizontal { children, shares },
                egui_tiles::LinearDir::Vertical => TileNode::Vertical { children, shares },
            }
        }
        // The workspace never builds a grid; a hand-edited file that holds one is
        // flattened into a left-to-right split so nothing is lost.
        Some(Tile::Container(Container::Grid(grid))) => {
            let children: Vec<usize> = grid
                .children()
                .map(|child| write_node(*child, tree, file))
                .collect();
            TileNode::Horizontal {
                children,
                shares: Vec::new(),
            }
        }
        None => TileNode::Horizontal {
            children: Vec::new(),
            shares: Vec::new(),
        },
    };
    let index = file.nodes.len();
    file.nodes.push(node);
    index
}

/// The `egui_tiles` behaviour: the look of the tabs and separators, the pane
/// titles and the "the user edited the tree" signal.
struct TilesBehavior<'a> {
    /// Translated tab titles.
    t: &'a Translations,
    /// The chrome colours every tab and separator is drawn with.
    colors: GuiColors,
    /// Set by [`Behavior::on_edit`] when the user moved something.
    edited: bool,
    /// Set by [`Behavior::resize_stroke`] while a separator is **hovered or dragged**.
    ///
    /// A separator's grab band straddles the edge of the panes it divides, so it lies *inside*
    /// the 3D pane as well as beside it - which is why the workspace has to claim the pointer
    /// there (see [`pointer_is_captured`]).
    resizing: std::cell::Cell<bool>,
    /// The custom-section draft the editor tab is titled with; `None` while none is open, where
    /// the pane's own translated title stands.
    editor_title: Option<&'a str>,
    /// Whether that draft can be saved - the `Save` and `Save to library` items of the tab's menu
    /// are enabled by it, like the canvas' own save items.
    savable: bool,
    /// The in-place rename of the editor tab, while the tab strip hands one [`TabRename`] in.
    rename: Option<&'a mut TabRename>,
    /// The name the rename field committed this frame (`Enter`, or the keyboard taken away):
    /// read after the tree is drawn, and queued as `section name "<name>"`.
    renamed: Option<String>,
    /// The command line an item of the tab's menu queued this frame (`Save`, `Save to library`):
    /// read after the tree is drawn and sent to the command bus like any other line.
    saved: Option<&'static str>,
    /// The user's menu look, for the tab's context menu.
    menu: MenuSettings,
    /// The cross of the section editor's tab pressed this frame: read after the tree is drawn and
    /// queued as `section discard`, which closes the editor - and asks first while the draft
    /// holds work the project does not have.
    closed: bool,
}

/// What an item of the editor tab's context menu asked for on one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabMenu {
    /// No item pressed.
    None,
    /// `Rename`: open the title field on the draft's name.
    Rename,
    /// `Save`: queue `section save`.
    Save,
    /// `Save to library`: queue `section user save`.
    SaveLibrary,
}

/// The in-place rename of the section editor's tab: the title field the `Rename` item of the
/// tab's context menu opens.
///
/// It is the tab strip's own transient, like the console prompt's buffer: the field's text, and
/// whether it has been given the keyboard yet. The name it commits is the `section name` command
/// line - the draft's name, made unique among the sections of the project by the command.
#[derive(Resource, Debug, Default)]
pub(crate) struct TabRename {
    /// The text the field holds, or `None` while no tab is being renamed.
    text: Option<String>,
    /// Whether the field was given the keyboard: it takes the focus - and selects the whole name,
    /// so typing replaces it - on the first frame of the rename only.
    focused: bool,
}

impl TabRename {
    /// Opens the field on `name`, the name the draft carries now.
    fn begin(&mut self, name: &str) {
        self.text = Some(name.to_owned());
        self.focused = false;
    }

    /// Puts the field down, committing nothing (`Esc`, the name committed, or the draft closed).
    pub(crate) fn cancel(&mut self) {
        self.text = None;
        self.focused = false;
    }

    /// Whether the title is a text field right now.
    pub(crate) fn active(&self) -> bool {
        self.text.is_some()
    }
}

/// What the rename field asked for on one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RenameOutcome {
    /// Still typing: the field stays in the tab.
    Editing,
    /// `Enter`, or a click that took the keyboard away: the name typed, ready to be queued.
    Commit(String),
    /// `Esc`, a blank name or no field at all: the rename ends, the name stays as it was.
    Cancel,
}

/// What the tab strip reads and writes besides its panes: the in-place rename of the section
/// editor's tab, the command requests the tabs queue and the user's menu look.
///
/// Grouped into one [`SystemParam`] so the system keeps a handful of parameters - a Bevy system
/// holds at most sixteen.
#[derive(SystemParam)]
pub(crate) struct TabStrip<'w> {
    /// The in-place rename of a tab's title (`Rename` of the section editor tab's menu).
    rename: ResMut<'w, TabRename>,
    /// The command requests the tab strip queues: the name a rename commits is the `section
    /// name` line, like every other action of the interface.
    requests: MessageWriter<'w, CommandRequest>,
    /// The contextual-menu look the tab's menu is drawn with.
    menu: Res<'w, MenuSettings>,
}

/// The stock `egui_tiles` tab - a title on a flat button - reached through a wrapper that only
/// forwards the workspace's look and its [`Behavior::on_tab_button`], so the section editor's tab
/// can put a rename field in place of its title while every other tab keeps the stock one.
struct StockTab<'a, 'b> {
    /// The workspace's behaviour the look and the tab button come from.
    behavior: &'a mut TilesBehavior<'b>,
}

impl Behavior<Pane> for StockTab<'_, '_> {
    fn pane_ui(&mut self, _ui: &mut egui::Ui, _tile_id: TileId, _pane: &mut Pane) -> UiResponse {
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        self.behavior.tab_title_for_pane(pane)
    }

    fn tab_hover_cursor_icon(&self) -> egui::CursorIcon {
        self.behavior.tab_hover_cursor_icon()
    }

    fn tab_bg_color(
        &self,
        visuals: &egui::Visuals,
        tiles: &Tiles<Pane>,
        tile_id: TileId,
        state: &TabState,
    ) -> egui::Color32 {
        self.behavior.tab_bg_color(visuals, tiles, tile_id, state)
    }

    fn tab_text_color(
        &self,
        visuals: &egui::Visuals,
        tiles: &Tiles<Pane>,
        tile_id: TileId,
        state: &TabState,
    ) -> egui::Color32 {
        self.behavior.tab_text_color(visuals, tiles, tile_id, state)
    }

    fn tab_outline_stroke(
        &self,
        visuals: &egui::Visuals,
        tiles: &Tiles<Pane>,
        tile_id: TileId,
        state: &TabState,
    ) -> egui::Stroke {
        self.behavior
            .tab_outline_stroke(visuals, tiles, tile_id, state)
    }

    fn on_tab_button(
        &mut self,
        tiles: &mut Tiles<Pane>,
        tile_id: TileId,
        response: egui::Response,
    ) -> egui::Response {
        self.behavior.on_tab_button(tiles, tile_id, response)
    }
}

impl Behavior<Pane> for TilesBehavior<'_> {
    fn pane_ui(&mut self, _ui: &mut egui::Ui, _tile_id: TileId, _pane: &mut Pane) -> UiResponse {
        // The pane bodies are drawn by their own systems, into the rectangle the
        // layout publishes; the tree only paints its chrome.
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        // The editor's tab carries the name of the section being drawn, so the tab says what
        // the canvas holds - the name the `section custom` line printed.
        match pane {
            Pane::SectionEditor => self.editor_title.unwrap_or(self.t.pane_section).into(),
            other => other.title(self.t).into(),
        }
    }

    fn tab_ui(
        &mut self,
        tiles: &mut Tiles<Pane>,
        ui: &mut egui::Ui,
        id: egui::Id,
        tile_id: TileId,
        state: &TabState,
    ) -> egui::Response {
        // The section editor's tab while its title is being renamed: the title is a text field
        // in the tab (`Rename` of the tab's menu). Every other tab keeps the stock look, and so
        // does the editor's once the rename is over.
        let editor = matches!(tiles.get(tile_id), Some(Tile::Pane(Pane::SectionEditor)));
        if editor && self.rename.as_ref().is_some_and(|rename| rename.active()) {
            let Some(rename) = self.rename.take() else {
                return StockTab { behavior: self }.tab_ui(tiles, ui, id, tile_id, state);
            };
            let (response, outcome) = rename_tab_ui(self.colors, ui, rename, state);
            match outcome {
                RenameOutcome::Editing => {}
                RenameOutcome::Commit(name) => {
                    rename.cancel();
                    self.renamed = Some(name);
                }
                RenameOutcome::Cancel => rename.cancel(),
            }
            self.rename = Some(rename);
            return response;
        }
        if editor && let Some(title) = self.editor_title {
            // The editor's tab: the draft's name and, while a draft is open (`state.closable`),
            // the cross that closes the editor (`section discard`), drawn with the workspace's
            // own colours.
            let (response, closed) = editor_tab_ui(self.colors, ui, id, title, state);
            if closed {
                self.closed = true;
            }
            return response;
        }
        StockTab { behavior: self }.tab_ui(tiles, ui, id, tile_id, state)
    }

    fn is_tab_closable(&self, tiles: &Tiles<Pane>, tile_id: TileId) -> bool {
        // Only the section editor's tab carries a cross, and only while a draft is open: pressing
        // it closes the editor (`section discard`). The docked panels are hidden by their own
        // commands (`console hide`, `properties hide`, ...), never deleted from the tree, so
        // their tabs stay unclosable.
        matches!(tiles.get(tile_id), Some(Tile::Pane(Pane::SectionEditor)))
            && self.editor_title.is_some()
    }

    fn on_tab_close(&mut self, tiles: &mut Tiles<Pane>, tile_id: TileId) -> bool {
        // Returning `true` makes `egui_tiles` delete the pane from the tree; the editor is closed
        // by its command instead, which hides the pane like every other pane is hidden. The
        // editor's cross is drawn by `TAB_UI` itself and sets `closed` directly - this is the
        // behaviour's own close request (a middle click on the tab), answered the same way.
        if matches!(tiles.get(tile_id), Some(Tile::Pane(Pane::SectionEditor))) {
            self.closed = true;
        }
        false
    }

    fn on_tab_button(
        &mut self,
        tiles: &mut Tiles<Pane>,
        tile_id: TileId,
        button_response: egui::Response,
    ) -> egui::Response {
        // Only the section editor's tab has a menu, and only while a draft is open: `Rename`
        // turns the title into a text field in the tab, and `Save` / `Save to library` queue the
        // very lines the canvas' menu does (`section save`, `section user save`), enabled while
        // the draft can be saved. The menu is drawn from the global style, so the user's menu
        // look is swapped in for its duration only, like the canvas' own context menu.
        let editor = matches!(tiles.get(tile_id), Some(Tile::Pane(Pane::SectionEditor)));
        let (Some(rename), Some(title)) = (self.rename.as_deref(), self.editor_title) else {
            return button_response;
        };
        if !editor || rename.active() {
            return button_response;
        }
        let ctx = button_response.ctx.clone();
        let previous = ctx.global_style();
        let theme = ctx.theme();
        ctx.set_style_of(theme, context_menu_style(&previous, self.menu));
        let mut chosen = TabMenu::None;
        let savable = self.savable;
        let _ = button_response.context_menu(|ui| {
            if ui.button(self.t.tab_rename).clicked() {
                chosen = TabMenu::Rename;
                ui.close();
            }
            // A gap between `Rename` and the two save items, like the canvas' own menu.
            ui.separator();
            if ui
                .add_enabled(savable, egui::Button::new(self.t.section_menu_save))
                .clicked()
            {
                chosen = TabMenu::Save;
                ui.close();
            }
            if ui
                .add_enabled(savable, egui::Button::new(self.t.section_menu_save_library))
                .clicked()
            {
                chosen = TabMenu::SaveLibrary;
                ui.close();
            }
        });
        ctx.set_style_of(theme, previous);
        match chosen {
            TabMenu::Rename => {
                if let Some(rename) = self.rename.as_deref_mut() {
                    rename.begin(title);
                }
            }
            TabMenu::Save => self.saved = Some(SECTION_SAVE_COMMAND),
            TabMenu::SaveLibrary => self.saved = Some(SECTION_SAVE_LIBRARY_COMMAND),
            TabMenu::None => {}
        }
        button_response
    }

    fn tab_hover_cursor_icon(&self) -> egui::CursorIcon {
        // A tab is a click target - it opens the pane it names - so the pointer stays an
        // arrow over it. The grab cursor belongs to the empty room beside the tabs, which
        // drags the whole pane group; egui_tiles advertises that itself, on the tab bar's
        // own background.
        egui::CursorIcon::Default
    }

    fn tab_bg_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        state: &TabState,
    ) -> egui::Color32 {
        chrome::tab_fill(state.active, false, self.colors)
    }

    fn tab_text_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        state: &TabState,
    ) -> egui::Color32 {
        chrome::foregrounds(chrome::tab_fill(state.active, false, self.colors)).strong
    }

    fn tab_bar_color(&self, _visuals: &egui::Visuals) -> egui::Color32 {
        self.colors.background_frame
    }

    fn tab_bar_hline_stroke(&self, _visuals: &egui::Visuals) -> egui::Stroke {
        egui::Stroke::NONE
    }

    fn tab_outline_stroke(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &Tiles<Pane>,
        _tile_id: TileId,
        _state: &TabState,
    ) -> egui::Stroke {
        egui::Stroke::NONE
    }

    fn resize_stroke(&self, _style: &egui::Style, resize_state: ResizeState) -> egui::Stroke {
        if resize_state != ResizeState::Idle {
            // The pointer is on a separator, or dragging one: it belongs to the workspace, even
            // where the grab band covers the 3D pane (`pointer_is_captured`).
            self.resizing.set(true);
        }
        match resize_state {
            // Only the drag itself lights a separator. Hovering one used to paint the
            // drag edge colour too, which draws a bar the height of the whole
            // workspace at whatever edge the pointer happens to rest on - it read as
            // an artifact beside the pane under the pointer whenever the window
            // opened there. The pointer still turns into the resize cursor on hover
            // (egui_tiles asks for it), so the separator stays discoverable.
            ResizeState::Idle | ResizeState::Hovering => {
                egui::Stroke::new(1.0, self.colors.background_frame)
            }
            ResizeState::Dragging => egui::Stroke::new(1.0, self.colors.drag_edge),
        }
    }

    fn drag_preview_color(&self, _visuals: &egui::Visuals) -> egui::Color32 {
        self.colors.background_highlighted.gamma_multiply(0.45)
    }

    fn simplification_options(&self) -> SimplificationOptions {
        SimplificationOptions {
            // Every pane keeps a tab, so every pane can be dragged after any move.
            all_panes_must_have_tabs: true,
            ..SimplificationOptions::default()
        }
    }

    fn on_edit(&mut self, _edit: EditAction) {
        self.edited = true;
    }
}

/// The section editor's tab while its title is being renamed: a text field in the tab, sized to
/// the name being typed, on the tab's own background (`Rename` of the tab's menu opened it).
///
/// `Enter` - or a click that takes the keyboard away - commits the name; `Esc`, or a blank one,
/// puts the rename down and keeps the name as it was.
fn rename_tab_ui(
    colors: GuiColors,
    ui: &mut egui::Ui,
    rename: &mut TabRename,
    state: &TabState,
) -> (egui::Response, RenameOutcome) {
    let Some(mut text) = rename.text.take() else {
        return (
            ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover()),
            RenameOutcome::Cancel,
        );
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let fill = chrome::tab_fill(state.active, false, colors);
    let text_color = chrome::foregrounds(fill).strong;
    let field_id = egui::Id::new(TAB_RENAME_ID);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), text_color);
    let width = (galley.size().x + 2.0 * TAB_TITLE_SPACING).max(TAB_RENAME_MIN_WIDTH);
    let (_, tab_rect) = ui.allocate_space(egui::vec2(width, ui.available_height()));
    if ui.is_rect_visible(tab_rect) && !state.is_being_dragged {
        ui.painter().rect_filled(tab_rect.shrink(0.5), 0.0, fill);
    }
    let edit = egui::TextEdit::singleline(&mut text)
        .id(field_id)
        .font(font)
        .text_color(text_color)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(width - 2.0 * TAB_TITLE_SPACING);
    let inner = ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(tab_rect.shrink2(egui::vec2(TAB_TITLE_SPACING, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| ui.add(edit),
    );
    let response = inner.inner;
    if !rename.focused {
        // The first frame of the rename: the field takes the keyboard with the whole name
        // selected, so typing replaces it.
        rename.focused = true;
        response.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), field_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(text.chars().count()),
            )));
        egui::TextEdit::store_state(ui.ctx(), field_id, state);
    }
    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let outcome = if escape {
        RenameOutcome::Cancel
    } else if enter || response.lost_focus() {
        let name = text.trim().to_owned();
        if name.is_empty() {
            RenameOutcome::Cancel
        } else {
            RenameOutcome::Commit(name)
        }
    } else {
        rename.text = Some(text);
        RenameOutcome::Editing
    };
    (response, outcome)
}

/// The section editor's tab: the draft's name and - while `state.closable`, which the behaviour
/// answers true while a draft is open - the **cross** at its right edge that closes the editor.
///
/// The geometry is the stock `egui_tiles` tab's (`TAB_TITLE_SPACING` margins, the close button's
/// size), but the fill, the title and the cross take the workspace's own colours
/// (`chrome::tab_fill` / `chrome::foregrounds`): the stock tab paints its cross with the egui
/// theme's stroke, which belongs to no surface of the chrome. Answers the tab's response and
/// whether the cross (or a middle click on the tab) asked to close the editor.
fn editor_tab_ui(
    colors: GuiColors,
    ui: &mut egui::Ui,
    id: egui::Id,
    title: &str,
    state: &TabState,
) -> (egui::Response, bool) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let fill = chrome::tab_fill(state.active, false, colors);
    let text_color = chrome::foregrounds(fill).strong;
    let galley = ui
        .painter()
        .layout_no_wrap(title.to_owned(), font, text_color);
    let close_room = if state.closable {
        TAB_CLOSE_PADDING + TAB_CLOSE_SIZE
    } else {
        0.0
    };
    let width = galley.size().x + 2.0 * TAB_TITLE_SPACING + close_room;
    let (_, tab_rect) = ui.allocate_space(egui::vec2(width, ui.available_height()));
    let response = ui.interact(tab_rect, id, egui::Sense::click_and_drag());
    let mut closed = false;
    if ui.is_rect_visible(tab_rect) && !state.is_being_dragged {
        ui.painter().rect_filled(tab_rect.shrink(0.5), 0.0, fill);
        let position = egui::Align2::LEFT_CENTER
            .align_size_within_rect(galley.size(), tab_rect.shrink(TAB_TITLE_SPACING))
            .min;
        ui.painter().galley(position, galley, text_color);
        if state.closable {
            let button = egui::Align2::RIGHT_CENTER.align_size_within_rect(
                egui::Vec2::splat(TAB_CLOSE_SIZE),
                tab_rect.shrink(TAB_TITLE_SPACING),
            );
            let close = ui
                .interact(
                    button,
                    ui.auto_id_with("tab_close_btn"),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::Default);
            let cross_color = if close.hovered() {
                chrome::foregrounds(fill).hovered
            } else {
                text_color
            };
            let rect = button.shrink(2.0);
            let stroke = egui::Stroke::new(1.0, cross_color);
            ui.painter()
                .line_segment([rect.left_top(), rect.right_bottom()], stroke);
            ui.painter()
                .line_segment([rect.right_top(), rect.left_bottom()], stroke);
            if close.clicked() {
                closed = true;
            }
        }
        if response.clicked_by(egui::PointerButton::Middle) {
            closed = true;
        }
    }
    (response, closed)
}

/// Draws the workspace and publishes where each pane ended up.
///
/// Runs first among the panels: the tile tree decides the rectangles, then the
/// panel systems draw their bodies into them, then the overlays clip to the 3D
/// pane. It also publishes the hit test the 3D view honours, so a pointer on a tab,
/// a table or a separator never moves the camera.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tiles_panel(
    mut contexts: EguiContexts,
    fonts: Res<FontSettings>,
    colors: Res<GuiColors>,
    language: Res<Language>,
    console_layout: Res<ConsoleLayout>,
    sidebar_layout: Res<SidebarLayout>,
    properties_layout: Res<PropertiesLayout>,
    mut state: ResMut<TilesState>,
    mut console: ResMut<ConsolePanel>,
    mut sidebar: ResMut<SidebarPanel>,
    mut properties: ResMut<PropertiesPanel>,
    mut view: ResMut<TilesView>,
    mut editor: ResMut<SectionView>,
    mut tabs: TabStrip,
    mut capture: ResMut<UiPointerCapture>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    let ctx = ctx.clone();

    // The two shell strips stay fixed; the tiles take the room between them, which
    // is exactly the band the docked panels used to share.
    let window = ctx.viewport_rect();
    let area = egui::Rect::from_min_max(
        egui::pos2(window.min.x, window.min.y + bar_height(*fonts)),
        egui::pos2(window.max.x, window.max.y - status_height(*fonts)),
    );

    // Nothing to lay out in a window too small for the strips: the panes are all
    // hidden this frame, and no camera viewport is published.
    if area.width() <= 1.0 || area.height() <= 1.0 {
        console.pane = PaneSlot::Hidden;
        sidebar.pane = PaneSlot::Hidden;
        properties.pane = PaneSlot::Hidden;
        editor.pane = PaneSlot::Hidden;
        view.set_viewport(None);
        capture.capture(true);
        return;
    }

    let mut edited = false;
    // The layout resources own *whether* a pane is shown, so they are mirrored into
    // the tree first: a request that opens a tab (`properties show`) needs the pane to
    // be in the layout, or there is no tab to open yet.
    if state.sync_visibility(
        *console_layout,
        *sidebar_layout,
        *properties_layout,
        editor.visible,
    ) {
        edited = true;
    }
    state.apply_pending(&mut edited);

    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(area),
    );
    // The tab title has to outlive the behaviour: it keeps a slice while the tree draws, and the
    // pane slots below borrow the same resource mutably.
    let editor_title = editor.title().map(str::to_owned);
    // Whether the draft can be saved: the `Save` and `Save to library` items of the tab's menu
    // read the same check the canvas' menu does (`SectionView::savable`).
    let savable = editor.savable();
    // A rename belongs to the draft the tab was titled with: a draft closed (or replaced) while
    // its title is a text field takes the field with it.
    if editor_title.is_none() {
        tabs.rename.cancel();
    }
    let mut behavior = TilesBehavior {
        t: language.translations(),
        colors: *colors,
        edited: false,
        resizing: std::cell::Cell::new(false),
        editor_title: editor_title.as_deref(),
        savable,
        rename: Some(&mut tabs.rename),
        renamed: None,
        saved: None,
        closed: false,
        menu: *tabs.menu,
    };
    state.tree.ui(&mut behavior, &mut root);
    edited |= behavior.edited;
    let committed = behavior.renamed.take();
    let saved = behavior.saved.take();
    let closed = behavior.closed;
    state.record_rects();
    // A redraw is asked for only when the arrangement really moved: a request kept
    // for a hidden pane is not a change, and must not keep the shell awake.
    if edited && state.capture_layout() {
        redraw.write(RequestRedraw);
    }

    publish_slots(
        &state,
        &mut console,
        &mut sidebar,
        &mut properties,
        &mut editor,
        &mut view,
    );

    // The pointer is captured everywhere in the tiled area except on the 3D view itself; the tab
    // bars and the separators sit outside every pane body, so they capture too, which is what
    // keeps the camera and the selection window out of a tile drag. A separator is the exception
    // that has to be spelled out: its grab band straddles the pane edge and therefore covers part
    // of the 3D pane, so the rectangle test alone let a press there start a lasso while the user
    // was grabbing the tool sidedock's edge.
    let pointer = ctx.input(|input| input.pointer.hover_pos());
    let captured = pointer_is_captured(pointer, behavior.resizing.get(), area, &view);
    capture.capture(captured);

    // The name the tab's field committed is the command line every other rename takes: the
    // command makes it unique among the sections of the project and puts it on the draft. It is
    // queued once the tree's borrows are done with.
    if let Some(name) = committed {
        tabs.rename.cancel();
        tabs.requests
            .write(CommandRequest::new(section_name_command(&name)));
        redraw.write(RequestRedraw);
    }
    // The command an item of the tab's menu queued - `Save` or `Save to library` - is the very
    // line the canvas' menu and the console take.
    if let Some(line) = saved {
        tabs.requests.write(CommandRequest::new(line));
        redraw.write(RequestRedraw);
    }
    // The cross of the editor tab closes the editor: `section discard` hides the pane (through
    // `editor.visible`, the way every pane is hidden) and asks first while the draft holds work
    // the project does not have. The tile itself stays in the tree.
    if closed {
        tabs.requests
            .write(CommandRequest::new(SECTION_DISCARD_COMMAND));
        redraw.write(RequestRedraw);
    }
}

/// Whether the workspace owns the pointer this frame.
///
/// Everything in the tiled area belongs to the workspace **except the 3D pane's body**, where the
/// camera orbits and the selection window is drawn - plus a separator that is hovered or dragged,
/// whose grab band straddles the pane edge and lies *inside* the 3D pane's rectangle. Without that
/// last case a press on the tool sidedock's edge was an empty-view press: it armed the selection
/// window, so the dock was resized under a lasso.
fn pointer_is_captured(
    pointer: Option<egui::Pos2>,
    resizing: bool,
    area: egui::Rect,
    view: &TilesView,
) -> bool {
    let Some(position) = pointer else {
        return false;
    };
    if !area.contains(position) {
        return false;
    }
    resizing || !view.contains(position)
}

/// Copies the rectangles of the last pass into the panel resources and the 3D view.
///
/// The properties sheet bodies take their rectangle from the [`PropertiesPanel`], which
/// cuts its tab strip out of the pane it was given; this is the pane only.
fn publish_slots(
    state: &TilesState,
    console: &mut ConsolePanel,
    sidebar: &mut SidebarPanel,
    properties: &mut PropertiesPanel,
    editor: &mut SectionView,
    view: &mut TilesView,
) {
    console.pane = slot(state.pane_rect(Pane::Console));
    sidebar.pane = slot(state.pane_rect(Pane::ToolSidedock));
    properties.pane = slot(state.pane_rect(Pane::Properties));
    editor.pane = slot(state.pane_rect(Pane::SectionEditor));
    view.set_viewport(state.pane_rect(Pane::Viewport));
}

/// The slot a pane rectangle means for its panel system.
fn slot(rect: Option<egui::Rect>) -> PaneSlot {
    match rect {
        Some(rect) => PaneSlot::At(rect),
        None => PaneSlot::Hidden,
    }
}

/// Gives the render camera the 3D pane as its viewport.
///
/// The camera used to render the whole window; now it renders the 3D tile only, so
/// the tile can be dragged anywhere without the scene spilling under the console or
/// the tables. `is_active` is turned off while the 3D pane is hidden or another tab
/// of its group is open, because a zero-size viewport would reach
/// `Projection::update` and panic.
pub(crate) fn apply_viewport_to_camera(
    view: Res<TilesView>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<Camera3d>>,
) {
    let Some(rect) = view.viewport() else {
        for (mut camera, _) in &mut cameras {
            if camera.is_active {
                camera.is_active = false;
            }
        }
        return;
    };
    let Ok(window) = windows.single() else {
        return;
    };
    let scale = window.scale_factor();
    let physical = UVec2::new(
        window.resolution.physical_width(),
        window.resolution.physical_height(),
    );
    let min = egui::vec2(rect.min.x, rect.min.y) * scale;
    let size = egui::vec2(rect.width(), rect.height()) * scale;
    if size.x < 1.0 || size.y < 1.0 || physical.x == 0 || physical.y == 0 {
        for (mut camera, _) in &mut cameras {
            camera.is_active = false;
        }
        return;
    }
    let position = UVec2::new(min.x.max(0.0) as u32, min.y.max(0.0) as u32);
    let size = UVec2::new(size.x as u32, size.y as u32).min(physical.saturating_sub(position));
    if size.x == 0 || size.y == 0 {
        for (mut camera, _) in &mut cameras {
            camera.is_active = false;
        }
        return;
    }
    for (mut camera, mut projection) in &mut cameras {
        let viewport = Viewport {
            physical_position: position,
            physical_size: size,
            depth: 0.0..1.0,
        };
        // `Viewport` has no `PartialEq`; compare what it holds so an unchanged layout
        // does not mark the camera changed on every pass.
        let same = camera.viewport.as_ref().is_some_and(|current| {
            current.physical_position == position
                && current.physical_size == size
                && current.depth == (0.0..1.0)
        });
        let activating = !camera.is_active;
        if !same {
            camera.viewport = Some(viewport);
        }
        // `camera_system` may have run before this pass, using the previous
        // viewport. Re-derive the projection for the pane now, so the matrix this
        // frame is rendered with (and the grid reads) already has the pane's aspect.
        if !same || activating {
            let logical = camera
                .logical_viewport_size()
                .unwrap_or_else(|| Vec2::new(rect.width(), rect.height()));
            if logical.x >= 1.0 && logical.y >= 1.0 {
                projection.update(logical.x, logical.y);
                camera.computed.clip_from_view = projection.get_clip_from_view();
            }
        }
        if !camera.is_active {
            camera.is_active = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panes a tree holds, in `Pane::ALL` order.
    fn held_panes(tree: &Tree<Pane>) -> Vec<Pane> {
        Pane::ALL
            .into_iter()
            .filter(|pane| tree.tiles.find_pane(pane).is_some())
            .collect()
    }

    #[test]
    fn the_default_workspace_holds_every_pane() {
        let state = TilesState::default();
        assert_eq!(held_panes(state.tree()), Pane::ALL.to_vec());
        // Every pane of the default workspace is shown: the properties panel takes the
        // room under the tool sidedock.
        let visible = |pane: Pane| {
            state
                .tree()
                .tiles
                .find_pane(&pane)
                .is_some_and(|id| state.tree().tiles.is_visible(id))
        };
        assert!(visible(Pane::Viewport));
        assert!(visible(Pane::Console));
        assert!(visible(Pane::ToolSidedock));
        assert!(visible(Pane::Properties));
    }

    #[test]
    fn the_saved_arrangement_rebuilds_the_same_tree() {
        let state = TilesState::default();
        let file = file_from_tree(state.tree());
        let rebuilt = tree_from_file(
            &file,
            ConsoleLayout::default(),
            SidebarLayout::default(),
            PropertiesLayout::default(),
        );
        assert_eq!(held_panes(&rebuilt), Pane::ALL.to_vec());
        assert_eq!(file_from_tree(&rebuilt), file);
    }

    #[test]
    fn a_hidden_pane_keeps_its_place_in_the_saved_file() {
        let mut state = TilesState::default();
        let id = state
            .tree()
            .tiles
            .find_pane(&Pane::Properties)
            .expect("the default workspace holds the properties panel");
        assert!(state.tree().tiles.is_visible(id));

        // `hide` is what `properties hide` writes; the tile keeps its place in the tree.
        state.tree.tiles.set_visible(id, false);
        let file = file_from_tree(state.tree());
        assert_eq!(
            file.pane(PaneKind::Properties).map(|(_, visible)| visible),
            Some(false)
        );
        assert_eq!(held_panes(state.tree()), Pane::ALL.to_vec());
    }

    #[test]
    fn a_malformed_file_falls_back_to_the_panel_layouts() {
        let file = TilesFile {
            nodes: vec![TileNode::Horizontal {
                children: vec![7],
                shares: vec![1.0],
            }],
            root: Some(0),
        };
        let tree = tree_from_file(
            &file,
            ConsoleLayout::default(),
            SidebarLayout::default(),
            PropertiesLayout::default(),
        );
        assert_eq!(held_panes(&tree), Pane::ALL.to_vec());
    }

    #[test]
    fn a_saved_share_is_the_share_the_tree_uses() {
        let mut state = TilesState::default();
        let console = state
            .tree()
            .tiles
            .find_pane(&Pane::Console)
            .expect("the default workspace holds the console");
        set_pane_fraction(&mut state.tree, console, 0.4);
        let file = file_from_tree(state.tree());
        let rebuilt = tree_from_nodes(&file).expect("the saved tree is well formed");
        assert_eq!(file_from_tree(&rebuilt), file);
    }

    /// Runs one real egui layout pass over `state`, as the panel system does.
    fn run_layout(state: &mut TilesState) -> bool {
        let ctx = egui::Context::default();
        let t = Language::English.translations();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut edited = false;
        let mut output = ctx.run_ui(input, |ui| {
            let mut root = egui::Ui::new(
                ui.ctx().clone(),
                egui::Id::new("rfea_tiles_test"),
                egui::UiBuilder::new()
                    .layer_id(egui::LayerId::background())
                    .max_rect(screen),
            );
            let mut behavior = TilesBehavior {
                t,
                colors: GuiColors::default(),
                edited: false,
                resizing: std::cell::Cell::new(false),
                editor_title: None,
                rename: None,
                renamed: None,
                savable: false,
                saved: None,
                closed: false,
                menu: MenuSettings::default(),
            };
            state.tree.ui(&mut behavior, &mut root);
            edited = behavior.edited;
        });
        // The delta belongs to a renderer this test does not have.
        output.textures_delta.clear();
        state.record_rects();
        edited
    }

    #[test]
    fn a_layout_pass_gives_every_visible_pane_a_rectangle() {
        let mut state = TilesState::default();
        let _ = run_layout(&mut state);
        let view = state
            .pane_rect(Pane::Viewport)
            .expect("the 3D view is visible");
        let console = state
            .pane_rect(Pane::Console)
            .expect("the console is visible");
        let tool = state
            .pane_rect(Pane::ToolSidedock)
            .expect("the tool sidedock is visible");
        let properties = state
            .pane_rect(Pane::Properties)
            .expect("the properties panel is visible");
        assert!(
            console.min.y >= view.max.y - 1.0,
            "the console sits under the view"
        );
        assert!(
            tool.min.x >= view.max.x - 1.0,
            "the sidedock sits beside the view"
        );
        // The properties panel is stacked **under** the tool sidedock, in its column.
        assert!(
            properties.min.y >= tool.max.y - 1.0,
            "the properties panel sits under the tool sidedock: {tool:?} / {properties:?}"
        );
        assert!(
            (properties.min.x - tool.min.x).abs() <= 1.0
                && (properties.max.x - tool.max.x).abs() <= 1.0,
            "the two share the column: {tool:?} / {properties:?}"
        );
    }

    #[test]
    fn a_hidden_pane_never_opens_a_tab() {
        let mut state = TilesState::default();
        let id = state
            .tree()
            .tiles
            .find_pane(&Pane::Properties)
            .expect("the default workspace holds the properties panel");
        state.tree.tiles.set_visible(id, false);
        let _ = run_layout(&mut state);
        // `properties hide` takes the pane out of the layout, so a bare focus request must
        // not bring it back.
        state.request(LayoutRequest::Focus {
            pane: Pane::Properties,
        });
        let mut edited = false;
        state.apply_pending(&mut edited);
        let _ = run_layout(&mut state);
        assert!(!edited, "a hidden pane has no tab to open");
        assert!(state.pane_rect(Pane::Properties).is_none());
    }

    #[test]
    fn a_width_request_and_a_focus_are_both_applied() {
        let mut state = TilesState::default();
        let _ = run_layout(&mut state);
        let before = state
            .pane_rect(Pane::Properties)
            .expect("the properties panel is visible")
            .width();

        // `properties width` makes two requests: the resize of the column the panel sits in
        // and the focus that opens it. Both have to survive the queue.
        state.request(LayoutRequest::Width {
            pane: Pane::Properties,
            points: 220.0,
        });
        state.request(LayoutRequest::Focus {
            pane: Pane::Properties,
        });
        let mut edited = false;
        state.apply_pending(&mut edited);
        assert!(edited, "the width landed");
        assert!(state.requests.is_empty(), "no request is left waiting");
        let _ = run_layout(&mut state);
        let after = state
            .pane_rect(Pane::Properties)
            .expect("the properties panel is visible")
            .width();
        assert!(
            after < before - 1.0,
            "the requested width landed: {before} -> {after}"
        );
    }

    #[test]
    fn docking_the_console_moves_it_to_that_edge() {
        let mut state = TilesState::default();
        let _ = run_layout(&mut state);
        let view = state
            .pane_rect(Pane::Viewport)
            .expect("the view is visible");
        let console = state
            .pane_rect(Pane::Console)
            .expect("the console is visible");
        assert!(console.min.y >= view.max.y - 1.0);

        state.request(LayoutRequest::Dock {
            pane: Pane::Console,
            side: TileSide::Left,
            points: 300.0,
        });
        let mut edited = false;
        state.apply_pending(&mut edited);
        let _ = run_layout(&mut state);
        let view = state
            .pane_rect(Pane::Viewport)
            .expect("the view is visible");
        let console = state
            .pane_rect(Pane::Console)
            .expect("the console is visible");
        assert!(console.max.x <= view.min.x + 1.0, "the console docked left");
        assert!(
            console.width() < console.height(),
            "a left dock is a column"
        );
    }

    #[test]
    fn the_camera_projection_follows_the_tile_viewport() {
        use bevy::camera::OrthographicProjection;

        let mut app = App::new();
        let mut window = Window::default();
        window.resolution.set_physical_resolution(1200, 800);
        app.world_mut().spawn((window, PrimaryWindow));

        let entity = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera {
                    viewport: None,
                    ..default()
                },
                Projection::Orthographic(OrthographicProjection::default_3d()),
            ))
            .id();

        let rect = egui::Rect::from_min_size(egui::pos2(40.0, 30.0), egui::vec2(700.0, 300.0));
        let mut view = TilesView::default();
        view.set_viewport(Some(rect));
        app.insert_resource(view)
            .add_systems(Update, apply_viewport_to_camera);
        app.update();

        let camera = app
            .world()
            .get::<Camera>(entity)
            .expect("the camera is spawned");
        let viewport = camera.viewport.as_ref().expect("the pane is the viewport");
        assert_eq!(viewport.physical_position, UVec2::new(40, 30));
        assert_eq!(viewport.physical_size, UVec2::new(700, 300));

        // The projection this frame renders with is the pane's, not the window's.
        let mut pane = Projection::Orthographic(OrthographicProjection::default_3d());
        pane.update(700.0, 300.0);
        assert!(
            camera
                .computed
                .clip_from_view
                .abs_diff_eq(pane.get_clip_from_view(), 1e-5),
            "the camera matrix must use the pane's aspect"
        );
        let mut window = Projection::Orthographic(OrthographicProjection::default_3d());
        window.update(1200.0, 800.0);
        assert!(
            !camera
                .computed
                .clip_from_view
                .abs_diff_eq(window.get_clip_from_view(), 1e-5),
            "the window aspect must not leak into the camera matrix"
        );
    }

    #[test]
    fn a_size_request_narrows_the_pane_it_names() {
        let mut state = TilesState::default();
        let _ = run_layout(&mut state);
        let before = state
            .pane_rect(Pane::Console)
            .expect("the console is visible");
        state.request(LayoutRequest::Extent {
            pane: Pane::Console,
            points: 120.0,
        });
        let mut edited = false;
        state.apply_pending(&mut edited);
        let _ = run_layout(&mut state);
        let after = state
            .pane_rect(Pane::Console)
            .expect("the console is visible");
        assert!(
            after.height() < before.height(),
            "a thinner console: {} -> {}",
            before.height(),
            after.height()
        );
    }

    #[test]
    fn only_the_empty_tab_bar_advertises_the_drag() {
        // Over a tab the pointer stays an arrow: a tab is a click target, it opens the
        // pane. The grab cursor is for the empty room beside the tabs, which drags the
        // whole group - egui_tiles sets it on the tab bar background itself.
        let behavior = TilesBehavior {
            t: Language::English.translations(),
            colors: GuiColors::default(),
            edited: false,
            resizing: std::cell::Cell::new(false),
            editor_title: None,
            rename: None,
            renamed: None,
            savable: false,
            saved: None,
            closed: false,
            menu: MenuSettings::default(),
        };
        assert_eq!(behavior.tab_hover_cursor_icon(), egui::CursorIcon::Default);
    }

    #[test]
    fn only_a_running_drag_lights_a_separator() {
        // A separator at rest and under the pointer keeps the frame colour, so no bar
        // is ever drawn along an edge the user is merely beside - that bar was the
        // "orange line" beside the console when the window opened under the pointer.
        let colors = GuiColors::default();
        let behavior = TilesBehavior {
            t: Language::English.translations(),
            colors,
            edited: false,
            resizing: std::cell::Cell::new(false),
            editor_title: None,
            rename: None,
            renamed: None,
            savable: false,
            saved: None,
            closed: false,
            menu: MenuSettings::default(),
        };
        let style = egui::Style::default();
        assert!(
            !behavior.resizing.get(),
            "a separator at rest claims no pointer"
        );
        for state in [ResizeState::Idle, ResizeState::Hovering] {
            assert_eq!(
                behavior.resize_stroke(&style, state).color,
                colors.background_frame,
                "{state:?} must not light the separator"
            );
        }
        // The drag itself still shows the edge it is moving.
        assert_eq!(
            behavior.resize_stroke(&style, ResizeState::Dragging).color,
            colors.drag_edge
        );
        // A hovered or dragged separator claims the pointer for the workspace, which is what
        // keeps a press on its grab band from starting a selection window.
        assert!(behavior.resizing.get());
    }

    #[test]
    fn a_pointer_on_a_separator_belongs_to_the_workspace_even_over_the_view() {
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let mut view = TilesView::default();
        view.set_viewport(Some(egui::Rect::from_min_size(
            egui::pos2(160.0, 0.0),
            egui::vec2(240.0, 300.0),
        )));
        // The edge between the view and the tool sidedock: it is inside the view rectangle
        // (`Rect::contains` is inclusive) and inside the separator's grab band.
        let edge = egui::pos2(160.0, 120.0);
        assert!(view.viewport().is_some_and(|rect| rect.contains(edge)));
        assert!(
            pointer_is_captured(Some(edge), true, area, &view),
            "the separator owns the pointer it is grabbing"
        );
        // The same point with no separator under the pointer is a click on the empty view.
        assert!(!pointer_is_captured(Some(edge), false, area, &view));
        // Inside the view, away from every separator, the camera and the window own it.
        assert!(!pointer_is_captured(
            Some(egui::pos2(220.0, 120.0)),
            false,
            area,
            &view
        ));
        // Outside the tiled area (the menu and status strips) the workspace claims nothing.
        assert!(!pointer_is_captured(
            Some(egui::pos2(200.0, -10.0)),
            true,
            area,
            &view
        ));
        // A hidden 3D pane leaves the whole tiled area to the workspace.
        let hidden = TilesView::default();
        assert!(pointer_is_captured(
            Some(egui::pos2(220.0, 120.0)),
            false,
            area,
            &hidden
        ));
        // No pointer, no capture.
        assert!(!pointer_is_captured(None, true, area, &view));
    }

    #[test]
    fn the_custom_section_editor_is_a_hidden_tab_against_the_3d_view() {
        let state = TilesState::default();
        let editor = state
            .pane_id(Pane::SectionEditor)
            .expect("the editor pane is in the tree");
        let view = state.pane_id(Pane::Viewport).expect("the 3D view is");
        // Nothing to draw until a custom section is opened: the tab is not even shown.
        assert!(!state.tree.tiles.is_visible(editor));
        // It is a tab **of the 3D view's group**, so opening it hides the 3D view instead of
        // taking a separate rectangle.
        assert_eq!(
            state.tree.tiles.parent_of(editor),
            state.tree.tiles.parent_of(view)
        );
    }

    #[test]
    fn the_editor_tab_is_titled_with_the_section_and_falls_back_to_its_name() {
        let mut behavior = TilesBehavior {
            t: Language::English.translations(),
            colors: GuiColors::default(),
            edited: false,
            resizing: std::cell::Cell::new(false),
            editor_title: Some("Bar 2"),
            rename: None,
            renamed: None,
            savable: false,
            saved: None,
            closed: false,
            menu: MenuSettings::default(),
        };
        assert_eq!(
            behavior.tab_title_for_pane(&Pane::SectionEditor).text(),
            "Bar 2"
        );
        assert_eq!(
            behavior.tab_title_for_pane(&Pane::Viewport).text(),
            "3D view"
        );

        // With no draft open the pane's own title stands, so the tab is never nameless.
        let mut behavior = TilesBehavior {
            editor_title: None,
            ..behavior
        };
        assert_eq!(
            behavior.tab_title_for_pane(&Pane::SectionEditor).text(),
            "Section"
        );
    }

    #[test]
    fn the_editor_tab_offers_rename_and_the_item_opens_the_title_field() {
        // One headless pass of a stand-in tab button handed to the behaviour as the editor's tab:
        // answers the labels painted and the button's rectangle.
        fn pass(
            ctx: &egui::Context,
            state: &mut TilesState,
            rename: &mut TabRename,
            savable: bool,
            events: Vec<egui::Event>,
        ) -> (Vec<(String, egui::Rect)>, egui::Rect, Option<&'static str>) {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let t = Language::English.translations();
            let editor = state
                .pane_id(Pane::SectionEditor)
                .expect("the editor pane is in the tree");
            let tiles = &mut state.tree.tiles;
            let mut behavior = TilesBehavior {
                t,
                colors: GuiColors::default(),
                edited: false,
                resizing: std::cell::Cell::new(false),
                editor_title: Some("Bar 2"),
                rename: Some(rename),
                renamed: None,
                savable,
                saved: None,
                closed: false,
                menu: MenuSettings::default(),
            };
            let button = std::cell::Cell::new(egui::Rect::NOTHING);
            let mut output = ctx.run_ui(input, |ui| {
                let response = ui.button("Bar 2");
                button.set(response.rect);
                let _ = behavior.on_tab_button(tiles, editor, response);
            });
            output.textures_delta.clear();
            let labels = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                    )),
                    _ => None,
                })
                .collect();
            (labels, button.get(), behavior.saved)
        }

        /// Opens the tab's menu with a hover and a right press/release; answers the labels
        /// painted with their rectangles.
        fn open_menu(
            ctx: &egui::Context,
            state: &mut TilesState,
            rename: &mut TabRename,
            savable: bool,
        ) -> Vec<(String, egui::Rect)> {
            let modifiers = egui::Modifiers::default();
            let click = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }
            };
            let secondary = egui::PointerButton::Secondary;
            let at = pass(ctx, state, rename, savable, Vec::new()).1.center();
            let mut labels = Vec::new();
            for events in [
                vec![egui::Event::PointerMoved(at)],
                vec![click(at, secondary, true)],
                vec![click(at, secondary, false)],
                Vec::new(),
            ] {
                labels = pass(ctx, state, rename, savable, events).0;
            }
            labels
        }

        /// Left-clicks the menu item at `at`; answers the command line it queued, if any.
        fn click_item(
            ctx: &egui::Context,
            state: &mut TilesState,
            rename: &mut TabRename,
            savable: bool,
            at: egui::Pos2,
        ) -> Option<&'static str> {
            let modifiers = egui::Modifiers::default();
            let click = |pos: egui::Pos2, button: egui::PointerButton, pressed: bool| {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }
            };
            let primary = egui::PointerButton::Primary;
            let mut saved = None;
            for events in [
                vec![egui::Event::PointerMoved(at)],
                vec![click(at, primary, true)],
                vec![click(at, primary, false)],
            ] {
                saved = pass(ctx, state, rename, savable, events).2;
            }
            saved
        }

        let ctx = egui::Context::default();
        let mut state = TilesState::default();
        let mut rename = TabRename::default();

        // Hover, the right press and its release, then a pass with the menu open.
        let labels = open_menu(&ctx, &mut state, &mut rename, true);
        let target = labels
            .iter()
            .find(|(text, _)| text == "Rename")
            .map(|(_, rect)| rect.center())
            .expect("the tab's menu offers Rename");
        assert!(
            !rename.active(),
            "the menu alone opens no field: {labels:?}"
        );

        // A left click on `Rename` opens the title field on the draft's name.
        click_item(&ctx, &mut state, &mut rename, true, target);
        assert!(rename.active(), "Rename opens the title field");
        assert_eq!(rename.text.as_deref(), Some("Bar 2"));
        rename.cancel();

        // The menu carries the two save lines while the draft can be saved, and each queues its
        // own line - the very lines the canvas' menu and the console take.
        let labels = open_menu(&ctx, &mut state, &mut rename, true);
        for item in ["Rename", "Save section", "Save to library"] {
            assert!(
                labels.iter().any(|(text, _)| text == item),
                "`{item}` is not painted: {labels:?}"
            );
        }
        let save = labels
            .iter()
            .find(|(text, _)| text == "Save section")
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Save section");
        assert_eq!(
            click_item(&ctx, &mut state, &mut rename, true, save),
            Some(SECTION_SAVE_COMMAND)
        );

        let labels = open_menu(&ctx, &mut state, &mut rename, true);
        let library = labels
            .iter()
            .find(|(text, _)| text == "Save to library")
            .map(|(_, rect)| rect.center())
            .expect("the menu offers Save to library");
        assert_eq!(
            click_item(&ctx, &mut state, &mut rename, true, library),
            Some(SECTION_SAVE_LIBRARY_COMMAND)
        );

        // With an open chain (`savable == false`) both items paint and are inert: a click on one
        // queues nothing.
        let labels = open_menu(&ctx, &mut state, &mut rename, false);
        for item in ["Save section", "Save to library"] {
            let at = labels
                .iter()
                .find(|(text, _)| text == item)
                .map(|(_, rect)| rect.center())
                .expect("the item paints while disabled");
            assert_eq!(
                click_item(&ctx, &mut state, &mut rename, false, at),
                None,
                "`{item}` queued a line while disabled"
            );
        }
    }

    #[test]
    fn the_editor_tab_is_the_only_closable_tab_and_its_cross_asks_to_close_the_editor() {
        let mut state = TilesState::default();
        let editor = state
            .pane_id(Pane::SectionEditor)
            .expect("the editor pane is in the tree");
        let console = state
            .pane_id(Pane::Console)
            .expect("the console pane is in the tree");

        // Only the editor's tab carries a cross, and only while a draft is open.
        let mut behavior = TilesBehavior {
            t: Language::English.translations(),
            colors: GuiColors::default(),
            edited: false,
            resizing: std::cell::Cell::new(false),
            editor_title: Some("Bar 2"),
            rename: None,
            renamed: None,
            savable: false,
            saved: None,
            closed: false,
            menu: MenuSettings::default(),
        };
        assert!(behavior.is_tab_closable(&state.tree.tiles, editor));
        assert!(!behavior.is_tab_closable(&state.tree.tiles, console));
        behavior.editor_title = None;
        assert!(!behavior.is_tab_closable(&state.tree.tiles, editor));
        behavior.editor_title = Some("Bar 2");

        // The behaviour's own close request (a middle click on the tab) must never delete the
        // pane from the tree - the editor is closed by `section discard` instead.
        assert!(!behavior.on_tab_close(&mut state.tree.tiles, console));
        assert!(!behavior.closed);
        assert!(!behavior.on_tab_close(&mut state.tree.tiles, editor));
        assert!(behavior.closed);
        assert!(
            state.tree.tiles.get(editor).is_some(),
            "the editor pane stays in the tree"
        );

        // One headless pass of the editor's tab: the closed flag, the tab's rectangle and the
        // text painted.
        fn pass(
            ctx: &egui::Context,
            state: &mut TilesState,
            editor: TileId,
            closable: bool,
            events: Vec<egui::Event>,
        ) -> (bool, egui::Rect, Vec<(String, egui::Rect)>) {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut behavior = TilesBehavior {
                t: Language::English.translations(),
                colors: GuiColors::default(),
                edited: false,
                resizing: std::cell::Cell::new(false),
                editor_title: Some("Bar 2"),
                rename: None,
                renamed: None,
                savable: false,
                saved: None,
                closed: false,
                menu: MenuSettings::default(),
            };
            let tab_state = TabState {
                active: true,
                is_being_dragged: false,
                closable,
            };
            let rect = std::cell::Cell::new(egui::Rect::NOTHING);
            let mut output = ctx.run_ui(input, |ui| {
                let id = egui::Id::new("rfea_test_editor_tab");
                let response = behavior.tab_ui(&mut state.tree.tiles, ui, id, editor, &tab_state);
                rect.set(response.rect);
            });
            output.textures_delta.clear();
            let labels = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                    )),
                    _ => None,
                })
                .collect();
            (behavior.closed, rect.get(), labels)
        }

        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers::default();
        let click = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        // The tab is titled with the draft and holds the cross at its right edge.
        let (closed, tab, labels) = pass(&ctx, &mut state, editor, true, Vec::new());
        assert!(!closed);
        assert!(
            labels.iter().any(|(text, _)| text == "Bar 2"),
            "the tab is titled with the draft: {labels:?}"
        );
        let cross = egui::pos2(
            tab.right() - TAB_TITLE_SPACING - TAB_CLOSE_SIZE / 2.0,
            tab.center().y,
        );
        // Pressing the cross asks to close the editor - and the tile stays in the tree.
        let _ = pass(
            &ctx,
            &mut state,
            editor,
            true,
            vec![egui::Event::PointerMoved(cross)],
        );
        let _ = pass(&ctx, &mut state, editor, true, vec![click(cross, true)]);
        let (closed, tab_after, _) =
            pass(&ctx, &mut state, editor, true, vec![click(cross, false)]);
        assert!(closed, "the cross asks to close the editor");
        assert!(state.tree.tiles.get(editor).is_some());
        assert_eq!(tab_after, tab, "a pass keeps the tab where it was");

        // With no draft open there is no cross, and the right edge of the tab closes nothing.
        let (closed, _, _) = pass(
            &ctx,
            &mut state,
            editor,
            false,
            vec![egui::Event::PointerMoved(cross)],
        );
        assert!(!closed);
        let _ = pass(&ctx, &mut state, editor, false, vec![click(cross, true)]);
        let (closed, _, _) = pass(&ctx, &mut state, editor, false, vec![click(cross, false)]);
        assert!(!closed, "no draft, no cross");
    }

    #[test]
    fn the_tab_rename_field_takes_the_keyboard_and_commits_its_name() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 80.0));
        let state = TabState {
            active: true,
            is_being_dragged: false,
            closable: false,
        };
        // One pass of the field: what it asked for, and whether it holds the keyboard.
        let run = |ctx: &egui::Context,
                   rename: &mut TabRename,
                   events: Vec<egui::Event>|
         -> (RenameOutcome, bool) {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut outcome = RenameOutcome::Editing;
            let mut focused = false;
            let mut output = ctx.run_ui(input, |ui| {
                let (response, next) = rename_tab_ui(GuiColors::default(), ui, rename, &state);
                focused = response.has_focus();
                outcome = next;
            });
            output.textures_delta.clear();
            (outcome, focused)
        };
        let key = |key: egui::Key, pressed: bool| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        };

        // No field while no tab is being renamed.
        let mut rename = TabRename::default();
        assert!(!rename.active());
        let (outcome, focused) = run(&ctx, &mut rename, Vec::new());
        assert_eq!(outcome, RenameOutcome::Cancel);
        assert!(!focused);

        // `Rename` opens the field on the draft's name; it takes the keyboard on the first pass
        // and is the field in hand on the next.
        rename.begin("Bar");
        assert!(rename.active());
        let (outcome, _) = run(&ctx, &mut rename, Vec::new());
        assert_eq!(outcome, RenameOutcome::Editing);
        assert!(rename.text.is_some(), "the field stays in the tab");
        let (outcome, focused) = run(&ctx, &mut rename, Vec::new());
        assert_eq!(outcome, RenameOutcome::Editing);
        assert!(focused, "the field holds the keyboard");

        // The whole name is selected, so typing replaces it; `Enter` commits the typed name.
        let (outcome, _) = run(
            &ctx,
            &mut rename,
            vec![
                egui::Event::Text("Build".to_owned()),
                key(egui::Key::Enter, true),
                key(egui::Key::Enter, false),
            ],
        );
        assert_eq!(outcome, RenameOutcome::Commit("Build".to_owned()));
        assert!(!rename.active(), "the title is a title again");

        // `Esc` puts the rename down without committing anything.
        rename.begin("Bar");
        let _ = run(&ctx, &mut rename, Vec::new());
        let _ = run(&ctx, &mut rename, Vec::new());
        let (outcome, _) = run(
            &ctx,
            &mut rename,
            vec![key(egui::Key::Escape, true), key(egui::Key::Escape, false)],
        );
        assert_eq!(outcome, RenameOutcome::Cancel);
        assert!(!rename.active());
    }
}
