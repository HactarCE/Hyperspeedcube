use std::str::FromStr;
use std::sync::Arc;

use egui::NumExt;
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{NodeIndex, NodePath, SurfaceIndex, TabIndex, TabPath};
use markdown::md;

/// Expands to a call to an [`egui::Id`] containing a hash of the call site
/// location and any provided arguments.
///
/// Prefer this macro over calling [`egui::Id::with()`] on a constant `&str` to
/// avoid hashing a string at runtime. Even when not using a constant `&str`,
/// [`egui::Id::with()`] runs the risk of overlapping due to different types
/// hashing similarly.
macro_rules! unique_id {
    ($($args:tt)*) => {
        egui::Id::unique((
            // compile-time hash of crate name, file path, line number, and column number
            const {
                const_fnv1a_hash::fnv1a_hash_str_64(env!("CARGO_PKG_NAME"))
                    ^ const_fnv1a_hash::fnv1a_hash_str_64(file!())
                    ^ ((line!() as u64) << 32)
                    ^ column!() as u64
            },
            // also hash any provided arguments
            $($args)*
        ))
    };
}

#[macro_use]
mod util;
mod components;
mod ext;
mod icons;
mod layout;
mod markdown;
mod menu_bar;
mod modals;
mod quick_settings;
mod sidebar;
mod tabs;
mod temp_value;

use parking_lot::Mutex;
pub use tabs::{PuzzleWidget, Query, Tab, UtilityTab, about_text};
pub use temp_value::{EguiOptionValue, EguiValue};

use crate::L;
pub use crate::app::App;
use crate::gui::modals::{MigrationModalAction, SolveSummaryModal};
use crate::gui::temp_value::EguiFlag;
use crate::migration_check::MigrationCheck;

pub struct AppUi {
    pub app: App,

    is_ui_layout_window_visible: bool,
    dock_state: egui_dock::DockState<Tab>,
    sidebar_style: hsc_prefs::SidebarStyle,
    sidebar_utility: Option<UtilityTab>,

    solve_summary_modal: Option<SolveSummaryModal>,
}

impl AppUi {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Initialize puzzle catalog before initializing app state.
        hyperpuzzle::load_global_catalog();

        // Initialize app state.
        let initial_file = std::env::args().nth(1).map(std::path::PathBuf::from);
        let mut app = App::new(cc, initial_file);

        // Override UI style.
        cc.egui_ctx.global_style_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle::solid();
        });

        // Initialize UI.
        let puzzle_widget = app.new_puzzle_widget();
        app.set_active_puzzle(&puzzle_widget);
        app.load_puzzle("hypercube_ft(3)");
        let layout = app
            .prefs
            .layout
            .load_last_loaded_or_default(hsc_prefs::DEFAULT_LAYOUT_PRESET_NAME)
            .value;

        let mut ret = AppUi {
            app,

            is_ui_layout_window_visible: false,
            dock_state: egui_dock::DockState::new(vec![Tab::Puzzle(Some(puzzle_widget))]),
            sidebar_style: hsc_prefs::SidebarStyle::default(),
            sidebar_utility: None,

            solve_summary_modal: None,
        };

        // Load last layout.
        ret.load_layout(&layout, false);

        ret
    }

    fn puzzle_widgets(&self) -> impl Iterator<Item = &Arc<Mutex<PuzzleWidget>>> {
        self.dock_state
            .iter_all_tabs()
            .filter_map(|(_, tab)| tab.puzzle_widget())
    }

    pub fn load_layout(&mut self, layout: &hsc_prefs::UiLayout, keep_extra_puzzle_views: bool) {
        let puzzle_views = self.puzzle_widgets().cloned().collect();

        // Restore dock state.
        let new_dock_state =
            layout::restore_dock_state(&layout.dock_state, puzzle_views, keep_extra_puzzle_views);
        self.dock_state = new_dock_state;

        // Restore sidebar style.
        self.sidebar_style = layout.sidebar_style;

        // Restore sidebar utility.
        self.sidebar_utility = layout
            .sidebar_utility
            .as_deref()
            .unwrap_or_default()
            .parse()
            .ok();
    }

    pub fn build(&mut self, ui: &mut egui::Ui) {
        set_middle_click_delete(ui, self.app.prefs.interaction.middle_click_delete);

        if !self.app.prefs.eula {
            egui::Modal::new(unique_id!()).show(ui, |ui| {
                md(ui, L.eula);
                let mut eula_approved = EguiFlag::load(ui, unique_id!());
                ui.checkbox(&mut eula_approved, L.eula_checkbox);
                ui.add_enabled_ui(*eula_approved, |ui| {
                    if ui.button("Ok").clicked() {
                        self.app.prefs.eula = true;
                    }
                })
            });
        }

        self.app.migration_check.poll();

        let mut migration_action = None;
        if let MigrationCheck::ModalOpen(migration_plan) = &mut self.app.migration_check {
            egui::Modal::new(unique_id!()).show(ui, |ui| {
                let target_size = egui::vec2(700.0, 600.0);
                ui.set_max_size(
                    target_size.at_most(ui.content_rect().size() - egui::Vec2::splat(64.0)),
                );
                migration_action = crate::gui::modals::MigrationModal(migration_plan).show(ui);
            });
        }

        if let Some(action) = migration_action {
            match action {
                MigrationModalAction::Migrate => {
                    if let MigrationCheck::ModalOpen(migration_plan) =
                        std::mem::replace(&mut self.app.migration_check, MigrationCheck::Dismissed)
                    {
                        match migration_plan.apply(&mut self.app.prefs, &mut self.app.stats) {
                            Ok(()) => {
                                self.app.prefs.save(crate::PROGRAM.version.as_deref());
                                if let Err(e) = hsc_stats::save(&self.app.stats) {
                                    log::error!("Error saving stats after migration: {e:?}");
                                }
                            }
                            Err(e) => log::error!("Error applying migrations: {e:?}"),
                        }
                    }
                }
                MigrationModalAction::Dismiss => {
                    self.app.migration_check = MigrationCheck::Dismissed;
                }
            }
        }

        let dark_mode = ui.style().visuals.dark_mode;
        let background_color = self.app.prefs.background_color(dark_mode);

        egui::Panel::top("menu_bar").show(ui, |ui| menu_bar::build(ui, self));

        sidebar::show(self, ui);

        if self.sidebar_style.is_shown()
            && let Some(sidebar_utility) = self.sidebar_utility
        {
            egui::Panel::left("sidebar_utility")
                .default_size(400.0)
                .min_size(sidebar_utility.min_width())
                .max_size(ui.content_rect().width() * 0.75)
                .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().round()); // take all available space, but don't grow ominously
                    ui.vertical_centered(|ui| ui.heading(sidebar_utility.title()));
                    ui.add_space(6.0);
                    sidebar_utility.ui(ui, &mut self.app);
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill({
                let [r, g, b] = background_color.rgb;
                egui::Color32::from_rgb(r, g, b)
            }))
            .show(ui, |ui| {
                ui.spacing_mut().window_margin.top += 18;

                let mut style = egui_dock::Style::from_egui(ui.style());
                style.tab_bar.fill_tab_bar = true;
                style.overlay.overlay_type = egui_dock::OverlayType::HighlightedAreas;
                style.tab.tab_body.stroke = egui::Stroke::NONE;
                style.tab.tab_body.corner_radius = 0.0.into();
                style.tab.tab_body.inner_margin = 0.0.into();

                let inactive_bg_color = ui.visuals().extreme_bg_color;
                let active_bg_color = ui.visuals().window_fill;
                let active_fg_color = ui.visuals().widgets.active.fg_stroke.color;

                let base_tab_style = egui_dock::TabInteractionStyle {
                    outline_color: egui::Color32::TRANSPARENT,
                    corner_radius: 0.0.into(),
                    bg_fill: inactive_bg_color,
                    text_color: ui.visuals().text_color(),
                };

                style.tab.inactive = base_tab_style.clone();

                style.tab.hovered = egui_dock::TabInteractionStyle {
                    bg_fill: inactive_bg_color.gamma_multiply(0.5).blend(active_bg_color),
                    ..base_tab_style.clone()
                };

                style.tab.inactive_with_kb_focus = style.tab.hovered.clone();
                style.tab.inactive_with_kb_focus.outline_color = active_fg_color;

                style.tab.active = egui_dock::TabInteractionStyle {
                    bg_fill: active_bg_color,
                    ..base_tab_style.clone()
                };

                style.tab.active_with_kb_focus = style.tab.active.clone();
                style.tab.active_with_kb_focus.outline_color = active_fg_color;

                style.tab.focused = egui_dock::TabInteractionStyle {
                    bg_fill: active_bg_color,
                    text_color: ui.visuals().strong_text_color(),
                    ..base_tab_style.clone()
                };

                // Update puzzle views
                for (_, tab) in self.dock_state.iter_all_tabs() {
                    if let Some(p) = tab.puzzle_widget() {
                        p.lock().update(ui, &mut self.app.prefs);
                    }
                }

                let mut tab_viewer = TabViewer {
                    app: &mut self.app,
                    added_nodes: vec![],
                };
                egui_dock::DockArea::new(&mut self.dock_state)
                    .style(style)
                    .show_add_buttons(true)
                    .show_leaf_close_all_buttons(false)
                    .show_leaf_collapse_buttons(false)
                    .show_inside(ui, &mut tab_viewer);
                for node_path in tab_viewer.added_nodes {
                    self.dock_state.set_focused_node_and_surface(node_path);
                    self.dock_state
                        .push_to_focused_leaf(Tab::Puzzle(Some(self.app.new_puzzle_widget())));
                }
                if self.dock_state.main_surface().is_empty() {
                    self.dock_state
                        .main_surface_mut()
                        .push_to_first_leaf(Tab::Puzzle(Some(self.app.new_puzzle_widget())));
                }

                self.app.active_puzzle.with_view(|v| {
                    if v.sim.lock().has_been_fully_scrambled()
                        && v.sim.lock().handle_solve_summary_request()
                    {
                        match SolveSummaryModal::new(&v.sim, &mut self.app.stats, &self.app.prefs) {
                            Ok(m) => self.solve_summary_modal = Some(m),
                            Err(e) => {
                                rfd::MessageDialog::new()
                                    .set_level(rfd::MessageLevel::Error)
                                    .set_title("Failed to verify solution")
                                    .set_description(e.to_string())
                                    .show();
                            }
                        };
                    }
                });
                let is_special_anim_in_progress = self
                    .app
                    .active_puzzle
                    .with_sim(|s| s.special_anim_t().is_some())
                    == Some(true);
                if let Some(solve_summary_modal) = &mut self.solve_summary_modal
                    && !is_special_anim_in_progress
                {
                    let r = egui::Modal::new(unique_id!()).show(ui, |ui| {
                        let target_size = egui::vec2(625.0, 750.0);
                        ui.set_max_size(
                            target_size.at_most(ui.content_rect().size() - egui::Vec2::splat(64.0)),
                        );
                        solve_summary_modal.show(ui, &mut self.app);
                    });
                    if r.should_close() {
                        self.solve_summary_modal = None;
                    }
                }
            });

        // Animate puzzle views.
        let mut puzzle_widget_to_focus = None;
        for (i, tab) in self.dock_state.iter_all_tabs_mut() {
            if let Tab::Puzzle(Some(puzzle_widget)) = tab {
                let mut puzzle_widget = puzzle_widget.lock();
                if puzzle_widget.wants_focus {
                    puzzle_widget.wants_focus = false;
                    puzzle_widget_to_focus = Some(i);
                }
                if let Some(sim) = puzzle_widget.sim() {
                    let mut sim = sim.lock();
                    // TODO: step once per simulation, not once per view
                    let needs_redraw = sim.step(&self.app.animation_prefs.value);
                    if needs_redraw {
                        // TODO: only request redraw for visible puzzles
                        ui.request_repaint();
                    }
                }
            }
        }
        if let Some(tab_path) = puzzle_widget_to_focus {
            self.dock_state
                .set_focused_node_and_surface(tab_path.node_path());
        }

        if let Some((_rect, Tab::Puzzle(Some(p)))) = self.dock_state.find_active_focused()
            && !self.app.active_puzzle.contains(p)
        {
            self.app.set_active_puzzle(p);
        }

        // Submit wgpu commands before egui does.
        self.app.gfx.submit();

        // TODO: key combo popup
        // key_combo_popup::build(ctx, app);

        // Autosave if necessary.
        self.app.autosave();

        // Confirm discard before close.
        if ui.input(|input| input.viewport().close_requested())
            && !self.confirm_discard_all_puzzles(L.confirm_discard.exit)
        {
            ui.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }

    fn iter_tabs(&self) -> impl '_ + Iterator<Item = (TabPath, &Tab)> {
        self.dock_state
            .iter_surfaces()
            .enumerate()
            .flat_map(|(i, surface)| {
                let i = SurfaceIndex(i);
                surface.iter_nodes().enumerate().flat_map(move |(j, node)| {
                    let j = NodeIndex(j);
                    node.iter_tabs().enumerate().map(move |(k, tab)| {
                        let k = TabIndex(k);
                        (TabPath::new(i, j, k), tab)
                    })
                })
            })
    }

    pub fn find_docked_utility(&self, tab: UtilityTab) -> Option<TabPath> {
        self.iter_tabs()
            .find(|&(_, t)| *t == Tab::Utility(tab))
            .map(|(tab_path, _)| tab_path)
    }

    pub fn is_docked_utility_open(&self, tab: UtilityTab) -> bool {
        self.find_docked_utility(tab).is_some()
    }

    fn close_sidebar_utility(&mut self, tab: UtilityTab) {
        if self.sidebar_utility == Some(tab) {
            self.sidebar_utility = None;
        }
    }

    pub fn close_utility(&mut self, tab: UtilityTab) {
        self.close_sidebar_utility(tab);
        if let Some(index) = self.find_docked_utility(tab) {
            self.dock_state.remove_tab(index);
        }
    }

    pub fn toggle_sidebar_utility(&mut self, tab: UtilityTab) {
        if self.sidebar_utility == Some(tab) {
            self.sidebar_utility = None;
        } else {
            self.sidebar_utility = Some(tab);
        }
    }

    pub fn toggle_docked_utility(&mut self, tab: UtilityTab) {
        self.close_sidebar_utility(tab);
        if let Some(tab_path) = self.find_docked_utility(tab) {
            let Some(leaf) = self.dock_state[tab_path.node_path()].get_leaf_mut() else {
                log::error!("Error closing docked utility: found tab at non-leaf");
                return;
            };
            let is_visible = leaf.active == tab_path.tab;
            if is_visible {
                // Open and visible, so close the tab
                self.dock_state.remove_tab(tab_path);
            } else {
                // Open but not visible, so focus the tab
                let _ = leaf.set_active_tab(tab_path.tab);
                self.dock_state
                    .set_focused_node_and_surface(tab_path.node_path());
            }
        } else {
            // Not open, so open the tab
            self.dock_state.push_to_focused_leaf(Tab::Utility(tab));
        }
    }

    pub fn activate_docked_utility(&mut self, tab: UtilityTab) {
        if let Some(tab_path) = self.find_docked_utility(tab) {
            let _ = self.dock_state.set_active_tab(tab_path);
            self.dock_state
                .set_focused_node_and_surface(tab_path.node_path());
        } else {
            self.dock_state.push_to_focused_leaf(Tab::Utility(tab));
        }
    }

    /// Shows a dialog asking the user to confirm discarding ALL puzzle states,
    /// and returns `true` if they do confirm. The dialog is only shown if there
    /// are unsaved changes that the user might want to save.
    ///
    /// Returns `true` if there is no puzzle views.
    pub(crate) fn confirm_discard_all_puzzles(&mut self, description: &str) -> bool {
        let needs_confirm_discard = self.puzzle_widgets().any(|widget| {
            widget.lock().sim().is_some_and(|sim| {
                sim.lock()
                    .needs_confirm_discard(&self.app.prefs.interaction)
            })
        });
        crate::confirm_discard(needs_confirm_discard, description)
    }

    /// Shows a dialog asking the user to confirm discarding the current active
    /// puzzle states, and returns `true` if they do confirm. The dialog is only
    /// shown if there are unsaved changes that the user might want to save.
    ///
    /// Returns `true` if there is no active puzzle view.
    pub(crate) fn confirm_discard_active_puzzle(&mut self, description: &str) -> bool {
        self.app
            .active_puzzle
            .with_widget(|puzzle_widget| {
                let needs_confirm_discard =
                    puzzle_widget.needs_confirm_discard(&self.app.prefs.interaction);
                crate::confirm_discard(needs_confirm_discard, description)
            })
            .unwrap_or(true)
    }
}

struct TabViewer<'a> {
    app: &'a mut App,
    added_nodes: Vec<NodePath>,
}

impl egui_dock::TabViewer for TabViewer<'_> {
    type Tab = Tab;

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        tab.ui(ui, self.app);
    }

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        match tab {
            Tab::Puzzle(puz) => egui::Id::unique(Arc::as_ptr(
                puz.get_or_insert_with(|| self.app.new_puzzle_widget()),
            )),
            Tab::Utility(utility) => egui::Id::unique(utility),
        }
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title()
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> OnCloseResponse {
        let Some(puzzle_widget) = tab.puzzle_widget() else {
            return OnCloseResponse::Close;
        };
        // Don't hold the widget lock across the modal confirmation dialog.
        let needs_confirm_discard = puzzle_widget
            .lock()
            .needs_confirm_discard(&self.app.prefs.interaction);
        if crate::confirm_discard(needs_confirm_discard, L.confirm_discard.close_tab) {
            OnCloseResponse::Close
        } else {
            OnCloseResponse::Ignore
        }
    }

    fn on_add(&mut self, path: NodePath) {
        self.added_nodes.push(path);
    }

    fn scroll_bars(&self, _tab: &Self::Tab) -> [bool; 2] {
        [false; 2]
    }
}

fn middle_clicked(ui: &egui::Ui, r: &egui::Response) -> bool {
    r.middle_clicked() && get_middle_click_delete(ui)
        || ui.input(|input| input.modifiers.alt && !input.modifiers.command) && r.clicked()
}
fn get_middle_click_delete(ui: &egui::Ui) -> bool {
    ui.data(|data| data.get_temp(middle_click_delete_id()))
        .unwrap_or_default()
}
fn set_middle_click_delete(ui: &egui::Ui, middle_click_delete: bool) {
    ui.data_mut(|data| data.insert_temp(middle_click_delete_id(), middle_click_delete));
}
fn middle_click_delete_id() -> egui::Id {
    unique_id!()
}

fn middle_click_to_delete_text(ui: &mut egui::Ui) -> String {
    let input_text = if get_middle_click_delete(ui) {
        L.inputs.middle_click_or_alt_click
    } else {
        L.inputs.alt_click
    };
    L.click_to.delete.with(input_text)
}
fn md_middle_click_to_delete(ui: &mut egui::Ui) -> egui::Response {
    let text = middle_click_to_delete_text(ui);
    markdown::md(ui, text)
}
