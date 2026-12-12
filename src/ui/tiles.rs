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
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RequestRedraw};
use bevy_egui::{EguiContexts, egui};
use egui_tiles::{
    Behavior, Container, ContainerKind, EditAction, ResizeState, SimplificationOptions, TabState,
    Tile, TileId, Tiles, Tree, UiResponse,
};

use super::app_bar::bar_height;
use super::beam_table::BeamTablePanel;
use super::chrome;
use super::console::ConsolePanel;
use super::node_table::NodeTablePanel;
use super::sidebar::SidebarPanel;
use super::status_bar::status_height;
use crate::app::input::{TilesView, UiPointerCapture};
use crate::app::settings::{
    BeamTableLayout, ConsoleLayout, DockSide, FontSettings, GuiColors, NodeTableLayout, PaneKind,
    SidebarLayout, SidebarSide, TileNode, TilesFile,
};
use crate::i18n::{Language, Translations};

/// Id of the root ui the tree is built in.
const ROOT_UI_ID: &str = "rfea_tiles_root";

/// Id of the tree itself, used by egui to track a tab drag.
const TREE_ID: &str = "rfea_workspace";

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
    /// The node table.
    NodeTable,
    /// The beam table.
    BeamTable,
}

impl Pane {
    /// Every pane, in the order the workspace stacks them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Viewport,
        Self::Console,
        Self::ToolSidedock,
        Self::NodeTable,
        Self::BeamTable,
    ];

    /// The saved name of this pane.
    fn kind(self) -> PaneKind {
        match self {
            Self::Viewport => PaneKind::Viewport,
            Self::Console => PaneKind::Console,
            Self::ToolSidedock => PaneKind::ToolSidedock,
            Self::NodeTable => PaneKind::NodeTable,
            Self::BeamTable => PaneKind::BeamTable,
        }
    }

    /// The pane a saved name stands for.
    fn of(kind: PaneKind) -> Self {
        match kind {
            PaneKind::Viewport => Self::Viewport,
            PaneKind::Console => Self::Console,
            PaneKind::ToolSidedock => Self::ToolSidedock,
            PaneKind::NodeTable => Self::NodeTable,
            PaneKind::BeamTable => Self::BeamTable,
        }
    }

    /// Index into the per-pane arrays of [`TilesState`].
    fn index(self) -> usize {
        match self {
            Self::Viewport => 0,
            Self::Console => 1,
            Self::ToolSidedock => 2,
            Self::NodeTable => 3,
            Self::BeamTable => 4,
        }
    }

    /// The translated tab title.
    fn title(self, t: &Translations) -> &'static str {
        match self {
            Self::Viewport => t.pane_view_3d,
            Self::Console => t.command_line,
            Self::ToolSidedock => t.tool_sidedock,
            Self::NodeTable => t.sidebar_frame_nodes,
            Self::BeamTable => t.sidebar_frame_beams,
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
}

/// The live workspace: the tile tree, the persisted shape it last had, and the
/// rectangles the panes took last pass.
#[derive(Resource)]
pub(crate) struct TilesState {
    /// The tile tree the ui draws.
    tree: Tree<Pane>,
    /// The arrangement as it is written to the settings file.
    file: TilesFile,
    /// A command asked for a change the next pass has not applied yet.
    request: Option<LayoutRequest>,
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
            NodeTableLayout::default(),
            BeamTableLayout::default(),
        );
        let file = file_from_tree(&tree);
        Self {
            tree,
            file,
            request: None,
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
    pub(crate) fn request(&mut self, request: LayoutRequest) {
        self.request = Some(request);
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
        node_table: NodeTableLayout,
        beam_table: BeamTableLayout,
    ) {
        let previous = self.file.clone();
        self.tree = tree_from_file(file, console, sidebar, node_table, beam_table);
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
        self.request = None;
    }

    /// The tile a pane lives on, if the tree still holds it.
    fn pane_id(&self, pane: Pane) -> Option<TileId> {
        self.tree.tiles.find_pane(&pane)
    }

    /// Applies the request a command queued, with the rectangles of the last pass.
    fn apply_pending(&mut self, edited: &mut bool) {
        let Some(request) = self.request.take() else {
            return;
        };
        match request {
            LayoutRequest::Dock { pane, side, points } => {
                self.dock(pane, side);
                // The pane's rectangle still describes the old layout, so the
                // requested thickness lands on the next pass, when the new split has
                // been laid out.
                self.request = Some(LayoutRequest::Extent { pane, points });
            }
            LayoutRequest::Extent { pane, points } => {
                if !self.resize(pane, points) {
                    // The pane is hidden or on an inactive tab: keep the request until
                    // it has a rectangle to size.
                    self.request = Some(request);
                }
            }
        }
        *edited = true;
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
        node_table: NodeTableLayout,
        beam_table: BeamTableLayout,
    ) -> bool {
        let wanted = [
            (Pane::Viewport, true),
            (Pane::Console, console.visible),
            (Pane::ToolSidedock, sidebar.visible),
            (Pane::NodeTable, node_table.visible),
            (Pane::BeamTable, beam_table.visible),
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

/// Gives `child` the fraction `fraction` of its split, sharing the rest between
/// its siblings in their current proportions.
fn set_pane_fraction(tree: &mut Tree<Pane>, pane_id: TileId, fraction: f32) {
    let Some((split_id, child)) = split_of(tree, pane_id) else {
        return;
    };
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
    node_table: NodeTableLayout,
    beam_table: BeamTableLayout,
) -> Tree<Pane> {
    if file.is_empty() {
        return tree_from_layouts(console, sidebar, node_table, beam_table);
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
    tree_from_layouts(console, sidebar, node_table, beam_table)
}

/// Builds the default workspace from the four panel layouts.
///
/// This is what a settings file written before the tile tree existed restores: the
/// console on its dock side, the sheets on the left, the tool sidedock on its side
/// and the 3D view taking the rest. The shares are the fractions the panels start
/// with; a drag stores the user's own values from then on.
fn tree_from_layouts(
    console: ConsoleLayout,
    sidebar: SidebarLayout,
    node_table: NodeTableLayout,
    beam_table: BeamTableLayout,
) -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let view = tiles.insert_pane(Pane::Viewport);

    let console_pane = tiles.insert_pane(Pane::Console);
    let console_tabs = tiles.insert_tab_tile(vec![console_pane]);
    let center = match console.dock {
        DockSide::Bottom => tiles.insert_vertical_tile(vec![view, console_tabs]),
        DockSide::Top => tiles.insert_vertical_tile(vec![console_tabs, view]),
        DockSide::Left => tiles.insert_horizontal_tile(vec![console_tabs, view]),
        DockSide::Right => tiles.insert_horizontal_tile(vec![view, console_tabs]),
    };
    set_share_list(&mut tiles, center, &[(view, 5.0), (console_tabs, 2.0)]);

    let node_pane = tiles.insert_pane(Pane::NodeTable);
    let beam_pane = tiles.insert_pane(Pane::BeamTable);
    let sheets = tiles.insert_tab_tile(vec![node_pane, beam_pane]);
    let with_sheets = tiles.insert_horizontal_tile(vec![sheets, center]);
    set_share_list(&mut tiles, with_sheets, &[(sheets, 2.5), (center, 7.5)]);

    let tool_pane = tiles.insert_pane(Pane::ToolSidedock);
    let tool_tabs = tiles.insert_tab_tile(vec![tool_pane]);
    let root = match sidebar.side {
        SidebarSide::Left => tiles.insert_horizontal_tile(vec![tool_tabs, with_sheets]),
        SidebarSide::Right => tiles.insert_horizontal_tile(vec![with_sheets, tool_tabs]),
    };
    set_share_list(&mut tiles, root, &[(with_sheets, 7.5), (tool_tabs, 2.5)]);

    tiles.set_visible(node_pane, node_table.visible);
    tiles.set_visible(beam_pane, beam_table.visible);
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
}

impl Behavior<Pane> for TilesBehavior<'_> {
    fn pane_ui(&mut self, _ui: &mut egui::Ui, _tile_id: TileId, _pane: &mut Pane) -> UiResponse {
        // The pane bodies are drawn by their own systems, into the rectangle the
        // layout publishes; the tree only paints its chrome.
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        pane.title(self.t).into()
    }

    fn is_tab_closable(&self, _tiles: &Tiles<Pane>, _tile_id: TileId) -> bool {
        // Closing a tab would delete the pane from the tree; hiding it is the
        // command-owned `console hide` / `nodetable hide` / ... instead.
        false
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
        match resize_state {
            ResizeState::Idle => egui::Stroke::new(1.0, self.colors.background_frame),
            ResizeState::Hovering | ResizeState::Dragging => {
                egui::Stroke::new(1.0, self.colors.drag_edge)
            }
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
    node_table_layout: Res<NodeTableLayout>,
    beam_table_layout: Res<BeamTableLayout>,
    mut state: ResMut<TilesState>,
    mut console: ResMut<ConsolePanel>,
    mut sidebar: ResMut<SidebarPanel>,
    mut node_table: ResMut<NodeTablePanel>,
    mut beam_table: ResMut<BeamTablePanel>,
    mut view: ResMut<TilesView>,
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
        node_table.pane = PaneSlot::Hidden;
        beam_table.pane = PaneSlot::Hidden;
        view.set_viewport(None);
        capture.capture(true);
        return;
    }

    let mut edited = false;
    state.apply_pending(&mut edited);
    if state.sync_visibility(
        *console_layout,
        *sidebar_layout,
        *node_table_layout,
        *beam_table_layout,
    ) {
        edited = true;
    }

    let mut root = egui::Ui::new(
        ctx.clone(),
        ROOT_UI_ID.into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(area),
    );
    let mut behavior = TilesBehavior {
        t: language.translations(),
        colors: *colors,
        edited: false,
    };
    state.tree.ui(&mut behavior, &mut root);
    edited |= behavior.edited;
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
        &mut node_table,
        &mut beam_table,
        &mut view,
    );

    // The pointer is captured everywhere in the tiled area except on the 3D view
    // itself; the tab bars and the separators sit outside every pane body, so they
    // capture too, which is what keeps the camera out of a tile drag.
    let pointer = ctx.input(|input| input.pointer.hover_pos());
    let captured = pointer.is_some_and(|pos| area.contains(pos) && !view.contains(pos));
    capture.capture(captured);
}

/// Copies the rectangles of the last pass into the panel resources and the 3D view.
fn publish_slots(
    state: &TilesState,
    console: &mut ConsolePanel,
    sidebar: &mut SidebarPanel,
    node_table: &mut NodeTablePanel,
    beam_table: &mut BeamTablePanel,
    view: &mut TilesView,
) {
    console.pane = slot(state.pane_rect(Pane::Console));
    sidebar.pane = slot(state.pane_rect(Pane::ToolSidedock));
    node_table.pane = slot(state.pane_rect(Pane::NodeTable));
    beam_table.pane = slot(state.pane_rect(Pane::BeamTable));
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
        // The viewport is visible, the sheets are not - the defaults of the panels
        // the workspace is built from.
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
        assert!(!visible(Pane::NodeTable));
        assert!(!visible(Pane::BeamTable));
    }

    #[test]
    fn the_saved_arrangement_rebuilds_the_same_tree() {
        let state = TilesState::default();
        let file = file_from_tree(state.tree());
        let rebuilt = tree_from_file(
            &file,
            ConsoleLayout::default(),
            SidebarLayout::default(),
            NodeTableLayout::default(),
            BeamTableLayout::default(),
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
            .find_pane(&Pane::NodeTable)
            .expect("the default workspace holds the node table");
        assert!(!state.tree().tiles.is_visible(id));

        // `show` is what `nodetable show` writes, and what the file has to hold.
        state.tree.tiles.set_visible(id, true);
        let file = file_from_tree(state.tree());
        assert_eq!(
            file.pane(PaneKind::NodeTable).map(|(_, visible)| visible),
            Some(true)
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
            NodeTableLayout::default(),
            BeamTableLayout::default(),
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
        assert!(
            console.min.y >= view.max.y - 1.0,
            "the console sits under the view"
        );
        assert!(
            tool.min.x >= view.max.x - 1.0,
            "the sidedock sits beside the view"
        );
        // A hidden sheet keeps its tile but takes no room.
        assert!(state.pane_rect(Pane::NodeTable).is_none());
        assert!(
            state
                .tree()
                .tiles
                .find_pane(&Pane::NodeTable)
                .is_some_and(|id| !state.tree().tiles.is_visible(id))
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
}
