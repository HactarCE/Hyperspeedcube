use std::borrow::Cow;
use std::sync::Arc;

use hsc_prefs::{ModifiedPreset, SidebarStyle};
use hyperkdl::ValueSchema;
use itertools::Itertools;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::L;
use crate::gui::markdown::md;
use crate::gui::tabs::UtilityTab;
use crate::gui::{AppUi, PuzzleWidget, Tab};

const ROOT_NODE: egui_dock::NodeIndex = egui_dock::NodeIndex::root();

const PUZZLE_VIEW_TAB_NAME: &str = "PuzzleView";

pub fn build_layout_presets_ui(ui: &mut egui::Ui, app_ui: &mut AppUi) {
    let mut is_ui_layout_window_visible = app_ui.is_ui_layout_window_visible;
    egui::Window::new(L.presets.ui_layout.saved_presets)
        .open(&mut is_ui_layout_window_visible)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(24.0, 24.0))
        .title_bar(false)
        .resizable(false)
        .show(ui, |ui| {
            let current_layout = hsc_prefs::UiLayout {
                sidebar_style: app_ui.sidebar_style,
                sidebar_utility: app_ui.sidebar_utility.map(|tab| tab.to_string()),
                dock_state: dock_state_from_egui(ui, &app_ui.dock_state),
            };
            let mut current = ModifiedPreset {
                base: app_ui
                    .app
                    .prefs
                    .layout
                    .last_loaded_or_default(hsc_prefs::DEFAULT_LAYOUT_PRESET_NAME),
                value: current_layout.clone(),
            };
            let mut changed = false;

            crate::gui::components::PresetsUi {
                id: unique_id!(),
                presets: &mut app_ui.app.prefs.layout,
                current: &mut current,
                changed: &mut changed,
                text: &L.presets.ui_layout,
                autosave: false,
                vscroll: false,
                help_contents: None,
                extra_validation: None,
            }
            .show(ui, None, |mut prefs_ui| {
                prefs_ui.collapsing(L.prefs.layout.sidebar.title, |mut prefs_ui| {
                    let sidebar_utility_name: Cow<'_, str> = match app_ui.sidebar_utility {
                        Some(utility_tab) => {
                            L.prefs.layout.sidebar.open.with(utility_tab.title()).into()
                        }
                        None => L.prefs.layout.sidebar.closed.into(),
                    };
                    md(prefs_ui.ui, sidebar_utility_name);
                    prefs_ui.selectable_values(
                        access!(.sidebar_style),
                        &[
                            (SidebarStyle::Disabled, L.prefs.layout.sidebar.disabled),
                            (SidebarStyle::IconsOnly, L.prefs.layout.sidebar.collapsed),
                            (SidebarStyle::IconsAndText, L.prefs.layout.sidebar.expanded),
                        ],
                    );
                });

                prefs_ui.collapsing(L.prefs.layout.dock_tree.title, |prefs_ui| {
                    md(prefs_ui.ui, dock_state_to_md_string(&app_ui.dock_state));
                });
            });

            app_ui.sidebar_style = current.value.sidebar_style;

            app_ui.app.prefs.needs_save |= changed;

            if changed && current.value != current_layout {
                app_ui.load_layout(&current.value, true);
            }
        });
    app_ui.is_ui_layout_window_visible = is_ui_layout_window_visible;
}

pub(super) fn restore_dock_state(
    serialized: &hsc_prefs::DockState,
    puzzle_views: Vec<Arc<Mutex<PuzzleWidget>>>,
    keep_extra_puzzle_views: bool,
) -> egui_dock::DockState<Tab> {
    let mut puzzle_views = puzzle_views.into_iter();

    // Restore main surface
    let mut dock_state = egui_dock::DockState::new(vec![]);
    let tree = dock_state.main_surface_mut();
    restore_ui_layout_node(&serialized.main_surface, tree, ROOT_NODE, &mut puzzle_views);

    // Restore each window
    for window in &serialized.windows {
        restore_floating_window(window, &mut dock_state, &mut puzzle_views);
    }

    // Add unused puzzle views
    if keep_extra_puzzle_views {
        let remaining_tabs = puzzle_views
            .filter(|puzzle_view| puzzle_view.lock().view().is_some())
            .map(|puzzle_view| Tab::Puzzle(Some(puzzle_view)))
            .collect_vec();
        if !remaining_tabs.is_empty() {
            dock_state.add_window(remaining_tabs);
        }
    }

    dock_state
}

fn dock_state_from_egui(
    ctx: &egui::Context,
    dock_state: &egui_dock::DockState<Tab>,
) -> hsc_prefs::DockState {
    hsc_prefs::DockState {
        main_surface: ui_layout_node_from_egui(dock_state.main_surface(), ROOT_NODE),
        windows: dock_state
            .iter_surfaces()
            .enumerate()
            .filter_map(|(i, surface)| match surface {
                egui_dock::Surface::Window(tree, _window_state) => {
                    let surf_index = egui_dock::SurfaceIndex(i);
                    let id = egui::Id::unique(format!("window {surf_index:?}")); // must match egui_dock internals
                    let area_state = egui::AreaState::load(ctx, id);
                    Some(hsc_prefs::FloatingWindow {
                        x: area_state.map(|s| s.left_top_pos().x),
                        y: area_state.map(|s| s.left_top_pos().y),
                        w: area_state.and_then(|s| Some(s.size?.x)),
                        h: area_state.and_then(|s| Some(s.size?.y)),
                        contents: ui_layout_node_from_egui(tree, ROOT_NODE),
                    })
                }
                _ => None,
            })
            .collect(),
    }
}

fn restore_floating_window(
    serialized: &hsc_prefs::FloatingWindow,
    dock_state: &mut egui_dock::DockState<Tab>,
    puzzle_views: &mut impl Iterator<Item = Arc<Mutex<PuzzleWidget>>>,
) {
    let surface_index = dock_state.add_window(vec![]);
    let tree = &mut dock_state[surface_index];
    restore_ui_layout_node(&serialized.contents, tree, ROOT_NODE, puzzle_views);
    let window_state = dock_state
        .get_window_state_mut(surface_index)
        .expect("expected window");
    if let (Some(x), Some(y)) = (serialized.x, serialized.y) {
        window_state.set_position(egui::pos2(x, y));
    }
    if let (Some(w), Some(h)) = (serialized.w, serialized.h) {
        window_state.set_size(egui::vec2(w, h));
    }
}

fn restore_ui_layout_node(
    serialized: &hsc_prefs::UiLayoutNode,
    tree: &mut egui_dock::Tree<Tab>,
    node_index: egui_dock::NodeIndex,
    puzzle_views: &mut impl Iterator<Item = Arc<Mutex<PuzzleWidget>>>,
) {
    match serialized {
        hsc_prefs::UiLayoutNode::Empty => {
            tree[node_index] = egui_dock::Node::Empty;
        }
        hsc_prefs::UiLayoutNode::Leaf { active_tab, tabs } => {
            tree[node_index] = egui_dock::Node::leaf_with(if tabs.is_empty() {
                vec![Tab::default()]
            } else {
                tabs.iter()
                    .map(|tab| {
                        if tab == PUZZLE_VIEW_TAB_NAME {
                            Tab::Puzzle(puzzle_views.next())
                        } else {
                            match tab.parse() {
                                Ok(u) => Tab::Utility(u),
                                Err(_) => Tab::Puzzle(None),
                            }
                        }
                    })
                    .collect()
            });
            if *active_tab < tabs.len() {
                let _ = tree.set_active_tab(node_index, *active_tab);
            }
        }
        hsc_prefs::UiLayoutNode::SplitV {
            fraction,
            top,
            bottom,
        } => {
            tree.split_below(node_index, *fraction, vec![Tab::default()]);
            restore_ui_layout_node(top, tree, node_index.left(), puzzle_views);
            restore_ui_layout_node(bottom, tree, node_index.right(), puzzle_views);
        }
        hsc_prefs::UiLayoutNode::SplitH {
            fraction,
            left,
            right,
        } => {
            tree.split_right(node_index, *fraction, vec![Tab::default()]);
            restore_ui_layout_node(left, tree, node_index.left(), puzzle_views);
            restore_ui_layout_node(right, tree, node_index.right(), puzzle_views);
        }
    }
}

fn ui_layout_node_from_egui(
    tree: &egui_dock::Tree<Tab>,
    subtree_root: egui_dock::NodeIndex,
) -> hsc_prefs::UiLayoutNode {
    let node = if tree.is_empty() {
        &egui_dock::Node::Empty
    } else {
        &tree[subtree_root]
    };
    match node {
        egui_dock::Node::Empty => hsc_prefs::UiLayoutNode::Empty,
        egui_dock::Node::Leaf(leaf_node) => hsc_prefs::UiLayoutNode::Leaf {
            active_tab: leaf_node.active.0,
            tabs: leaf_node
                .tabs
                .iter()
                .map(|tab| match tab {
                    Tab::Puzzle(_) => PUZZLE_VIEW_TAB_NAME.to_owned(),
                    Tab::Utility(utility_tab) => utility_tab.to_string(),
                })
                .collect(),
        },
        egui_dock::Node::Vertical(split_node) => hsc_prefs::UiLayoutNode::SplitV {
            fraction: split_node.fraction,
            top: Box::new(ui_layout_node_from_egui(tree, subtree_root.left())),
            bottom: Box::new(ui_layout_node_from_egui(tree, subtree_root.right())),
        },
        egui_dock::Node::Horizontal(split_node) => hsc_prefs::UiLayoutNode::SplitH {
            fraction: split_node.fraction,
            left: Box::new(ui_layout_node_from_egui(tree, subtree_root.left())),
            right: Box::new(ui_layout_node_from_egui(tree, subtree_root.right())),
        },
    }
}

fn dock_state_to_md_string(dock_state: &egui_dock::DockState<Tab>) -> String {
    let mut ret = String::new();
    for (i, surface) in dock_state.iter_surfaces().enumerate() {
        if let Some(tree) = surface.node_tree() {
            if egui_dock::SurfaceIndex(i).is_main() {
                ret += "* main surface\n";
            } else {
                ret += "* floating window\n";
            }
            write_md_subtree(&mut ret, 1, tree, ROOT_NODE);
        }
    }
    ret
}

fn write_md_subtree(
    ret: &mut String,
    indent: usize,
    tree: &egui_dock::Tree<Tab>,
    subtree_root: egui_dock::NodeIndex,
) {
    let node = if tree.is_empty() {
        &egui_dock::Node::Empty
    } else {
        &tree[subtree_root]
    };
    match node {
        egui_dock::Node::Empty => write_md_bullet(ret, indent, L.prefs.layout.dock_tree.empty),
        egui_dock::Node::Leaf(leaf_node) => {
            write_md_bullet(ret, indent, L.prefs.layout.dock_tree.tab_group);
            for (i, tab) in leaf_node.tabs().iter().enumerate() {
                let mut title: Cow<'_, str> = match tab {
                    Tab::Puzzle(_) => L.prefs.layout.dock_tree.puzzle_view.into(),
                    Tab::Utility(utility_tab) => L
                        .prefs
                        .layout
                        .dock_tree
                        .utility_tab
                        .with(utility_tab.title())
                        .into(),
                };
                if i == leaf_node.active.0 {
                    *title.to_mut() += L.prefs.layout.dock_tree.active_suffix;
                }
                write_md_bullet(ret, indent + 1, &title);
            }
        }
        egui_dock::Node::Vertical(split_node) => {
            let percent = (split_node.fraction * 100.0).round().to_string();
            let text = L.prefs.layout.dock_tree.v_split.with(&percent);
            write_md_bullet(ret, indent, &text);
            write_md_subtree(ret, indent + 1, tree, subtree_root.left());
            write_md_subtree(ret, indent + 1, tree, subtree_root.right());
        }
        egui_dock::Node::Horizontal(split_node) => {
            let percent = (split_node.fraction * 100.0).round().to_string();
            let text = L.prefs.layout.dock_tree.h_split.with(&percent);
            write_md_bullet(ret, indent, &text);
            write_md_subtree(ret, indent + 1, tree, subtree_root.left());
            write_md_subtree(ret, indent + 1, tree, subtree_root.right());
        }
    }
}

fn write_md_bullet(ret: &mut String, indent: usize, contents: &str) {
    for _ in 0..indent {
        *ret += "  ";
    }
    *ret += "* ";
    *ret += contents;
    *ret += "\n";
}
