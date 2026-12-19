use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use egui::NumExt;
use hcegui::dnd::Dnd;
use hcegui::mdi::IconButton;
use hsc_draw::StyleMask;
use hsc_prefs::{
    ColorScheme, FilterCheckboxes, FilterExpr, FilterPreset, FilterPresetName, FilterPresetRef,
    FilterRule, FilterSeqPreset, Preferences, PresetRef, PresetsList, PuzzleFilterPreferences,
};
use hsc_view::{PuzzleFiltersState, PuzzleView};
use hyperpuzzle::prelude::*;
use itertools::Itertools;

use crate::L;
use crate::app::App;
use crate::gui::EguiValue;
use crate::gui::components::{
    FancyComboBox, FilterCheckbox, FilterCheckboxAllowedStates, HelpHoverWidget,
    PRESET_NAME_TEXT_EDIT_WIDTH, PresetHeaderUi, PresetSaveStatus, TextEditPopup,
    TextEditPopupResponse,
};
use crate::gui::ext::DndReorderExt;
use crate::gui::markdown::{md, md_inline};
use crate::gui::util::text_width;

const PRESET_LIST_MIN_WIDTH: f32 = 250.0;
const CURRENT_PRESET_MIN_WIDTH: f32 = 200.0;
const N_PIECES_COMPACT_WIDTH_CUTOFF: f32 = 350.0;

// TODO: factor out this (and `ColorsTab` and `DevToolsTab`)
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Hash)]
enum FiltersTab {
    #[default]
    AdHoc,
    PresetsList,
    EditPresets,
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    let l = &L.piece_filters.tabs;

    let mut tab = EguiValue::load_or_default(ui, unique_id!());
    ui.group(|ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::horizontal()
            .id_salt("filters_tab_select")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut *tab, FiltersTab::AdHoc, l.ad_hoc);
                    ui.selectable_value(&mut *tab, FiltersTab::PresetsList, l.presets_list);
                    ui.selectable_value(&mut *tab, FiltersTab::EditPresets, l.edit_presets);
                    HelpHoverWidget::show_right_aligned(ui, L.help.piece_filters);
                });
            });
    });

    ui.group(|ui| {
        egui::ScrollArea::both()
            .id_salt(unique_id!())
            .auto_shrink(false)
            .show(ui, |ui| match *tab {
                FiltersTab::AdHoc => {
                    app.active_puzzle.with_view(|view| view.filters.base = None);
                    show_current_filter_preset_ui(ui, app, false);
                }
                FiltersTab::PresetsList => {
                    ui.set_min_width(PRESET_LIST_MIN_WIDTH);
                    show_filter_presets_list_ui(ui, app, false);
                }
                FiltersTab::EditPresets => {
                    let h = ui.available_height();
                    ui.horizontal(|ui| {
                        ui.set_height(h);
                        ui.vertical(|ui| {
                            ui.set_width(PRESET_LIST_MIN_WIDTH);
                            show_filter_presets_list_ui(ui, app, true);
                        });
                        ui.add(egui::Separator::default().grow(6.0));
                        ui.vertical(|ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("current_filter")
                                .auto_shrink(false)
                                .show(ui, |ui| show_current_filter_preset_ui(ui, app, true));
                        });
                    });
                }
            });
    });
}

fn show_filter_presets_list_ui(ui: &mut egui::Ui, app: &mut App, allow_ad_hoc: bool) {
    let mut changed = false;

    let fallback_style = app.prefs.first_custom_style();

    app.active_puzzle.with_opt_view(|view| {
        egui::ScrollArea::vertical()
            .id_salt("filter_presets_list")
            .show(ui, |ui| {
                let ad_hoc_rect = allow_ad_hoc.then(|| reserve_space_for_ad_hoc_preset_name(ui));

                if let Some(view) = view {
                    let puz = view.puzzle();
                    let filter_prefs = app.prefs.filters_mut(&puz);
                    show_filter_presets_list_ui_contents(
                        ui,
                        Some(&puz),
                        filter_prefs,
                        &mut view.filters,
                        &mut changed,
                        fallback_style,
                    );
                    if let Some(rect) = ad_hoc_rect
                        && show_ad_hoc_preset_name(ui, rect, &view.filters.base).clicked()
                    {
                        view.filters.load_preset(filter_prefs, None);
                    }
                    if changed {
                        view.filters.reload(filter_prefs);
                    }
                } else {
                    ui.disable();
                    show_filter_presets_list_ui_contents(
                        ui,
                        None,
                        &mut PuzzleFilterPreferences::default(),
                        &mut PuzzleFiltersState::new_empty(),
                        &mut false,
                        fallback_style,
                    );
                    if let Some(rect) = ad_hoc_rect {
                        show_ad_hoc_preset_name(ui, rect, &None);
                    }
                }
            });
    });

    app.prefs.needs_save |= changed;
}
fn show_filter_presets_list_ui_contents(
    ui: &mut egui::Ui,
    puzzle_type: Option<&Puzzle>,
    filter_prefs: &mut PuzzleFilterPreferences,
    current: &mut PuzzleFiltersState,
    changed: &mut bool,
    fallback_style: Option<PresetRef>,
) {
    let l = L.presets.piece_filters;

    ui.horizontal(|ui| {
        ui.strong(l.saved_presets);
        if let Some(puz) = puzzle_type {
            ui.label(format!("({})", puz.meta.name));
        }
        HelpHoverWidget::show_right_aligned(ui, L.help.piece_filter_presets);
    });

    let mut preset_dnd = Dnd::new(ui, unique_id!());
    let mut seq_dnd = Dnd::new(ui, unique_id!());

    ui.visuals_mut().collapsing_header_frame = true;

    let mut preset_to_activate = None;
    let mut preset_to_delete = None;
    let mut preset_to_rename = None;
    let mut seq_to_delete = None;
    let mut seq_to_rename = None;

    // Show filter presets
    let taken_preset_names = filter_prefs.presets.taken_names();

    for preset in filter_prefs.presets.user_presets_mut() {
        let name = FilterPresetName::new(preset.name().clone());
        preset_dnd.reorderable_with_handle(ui, name.clone(), |ui, i| {
            show_preset_name(
                ui,
                unique_id!(i),
                &taken_preset_names,
                &current.base,
                name,
                &mut preset_to_activate,
                &mut preset_to_rename,
                &mut preset_to_delete,
            );
        });
    }
    if filter_prefs.presets.is_empty() {
        preset_dnd.reorder_drop_zone(
            ui,
            (
                FilterPresetName::default(), // reordering will do nothing
                hcegui::dnd::BeforeOrAfter::After,
            ),
        );
    }

    if ui.button(l.actions.add).clicked() {
        let desired_name = match &current.base {
            Some(r) => r.name().preset,
            None => make_unique_filter_name(&filter_prefs.presets),
        };
        let name = filter_prefs
            .presets
            .save_preset_with_nonconflicting_name(&desired_name, current.current.inner.clone());
        preset_to_activate = Some(FilterPresetName::new(name));
        *changed = true;
    }

    ui.separator();

    let l = &L.presets.piece_filter_sequences;

    ui.horizontal(|ui| {
        ui.strong(l.saved_presets);
        HelpHoverWidget::show_right_aligned(ui, L.help.piece_filter_sequences);
    });

    #[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
    struct ForcedCollapsingState {
        /// State to set.
        state: bool,
        /// Whether to set the state on the next non-dragging frame.
        set: bool,
    }
    impl ForcedCollapsingState {
        fn current_state(self) -> Option<bool> {
            self.set.then_some(self.state)
        }
    }

    // Track whether each `CollapsingHeader`s should be kept open. By default,
    // open them.
    let id = unique_id!(puzzle_type.map(|p| p.id()));
    let mut saved_collapsing_states =
        EguiValue::<Vec<(PresetRef, ForcedCollapsingState)>>::load_or_default(ui, id);
    let mut collapsing_states: HashMap<String, ForcedCollapsingState> = filter_prefs
        .sequences
        .user_presets()
        .map(|p| {
            let default_state = ForcedCollapsingState {
                state: true,
                set: true,
            };
            (p.name().clone(), default_state)
        })
        .collect();
    for (k, v) in &*saved_collapsing_states {
        collapsing_states.insert(k.name(), *v);
    }

    let is_any_dragging = seq_dnd.is_dragging();

    let taken_sequence_names = filter_prefs.sequences.taken_names();

    // Show filter sequences
    for seq_preset in filter_prefs.sequences.user_presets_mut() {
        let taken_preset_names = seq_preset.value.taken_names();

        let seq_ptr = seq_preset.new_ref().ptr();
        let seq_name = seq_preset.name().clone();
        let seq_list = &mut seq_preset.value;
        seq_dnd.reorderable_with_handle(ui, seq_name.clone(), |ui, idx1| {
            let r = egui::CollapsingHeader::new(&seq_name)
                .id_salt(seq_ptr)
                .open(
                    is_any_dragging
                        .then_some(false)
                        .or_else(|| collapsing_states.get(&seq_name)?.current_state()),
                )
                .show_unindented(ui, |ui| {
                    let l = &L.presets.piece_filters;

                    let mut is_first = true;
                    for preset in seq_list.user_presets_mut() {
                        let name = FilterPresetName {
                            seq: Some(seq_name.clone()),
                            preset: preset.name().clone(),
                        };
                        preset_dnd.reorderable_with_handle(ui, name.clone(), |ui, idx2| {
                            show_seq_preset_name(
                                ui,
                                unique_id!(idx1, idx2),
                                &taken_preset_names,
                                &current.base,
                                name,
                                &mut preset.value,
                                &mut preset_to_activate,
                                &mut preset_to_rename,
                                &mut preset_to_delete,
                                &fallback_style,
                                changed,
                                is_first,
                            );
                        });
                        is_first = false;
                    }

                    if ui.button(l.actions.add).clicked() {
                        let desired_name = match &current.base {
                            Some(r) => r.name().preset,
                            None => make_unique_step_name(seq_list),
                        };
                        let preset_name = seq_list.save_preset_with_nonconflicting_name(
                            &desired_name,
                            current.current.clone(),
                        );
                        preset_to_activate = Some(FilterPresetName {
                            seq: Some(seq_name.clone()),
                            preset: preset_name,
                        });
                        *changed = true;
                    }
                });

            if let Some(state) = collapsing_states.get_mut(&seq_name) {
                state.set = is_any_dragging;
                if !is_any_dragging {
                    if r.fully_open() {
                        state.state = true;
                    }
                    if r.fully_closed() {
                        state.state = false;
                    }
                }
            }

            let r = r.header_response.on_hover_ui(|ui| {
                md(
                    ui,
                    L.click_to
                        .rename_or_delete
                        .with(L.inputs.right_click_or_double_click),
                );
                // No alt+click to delete because it's too easy to accidentally
                // delete a whole filter sequence while trying to delete a bunch
                // of presets.
            });

            // Right-click or double-click to rename
            let mut popup = TextEditPopup::new(ui, unique_id!(idx1));
            if r.secondary_clicked() || r.double_clicked() {
                popup.open(seq_name.clone());
            }
            let popup_response = popup.if_open(|popup| {
                let validate_sequence_rename = |new_name: &str| {
                    let l = &l;
                    if new_name.is_empty() {
                        Err(Some(l.errors.empty_name.into()))
                    } else if taken_sequence_names.contains(new_name) {
                        Err(Some(l.errors.name_conflict.into()))
                    } else {
                        Ok(Some(l.actions.rename.into()))
                    }
                };

                popup
                    .text_edit_normalize(hsc_prefs::normalize_preset_name)
                    .text_edit_width(PRESET_NAME_TEXT_EDIT_WIDTH)
                    .text_edit_hint(l.new_name_hint)
                    .confirm_button(&validate_sequence_rename)
                    .delete_button(&|_| Ok(Some(l.actions.delete.into())))
                    .at(ui, &r, egui::vec2(17.0, 1.5))
                    .show()
            });
            if let Some(r) = popup_response {
                match r {
                    TextEditPopupResponse::Confirm(new_name) => {
                        seq_to_rename = Some((seq_name.clone(), new_name));
                    }
                    TextEditPopupResponse::Delete => seq_to_delete = Some(seq_name.clone()),
                    TextEditPopupResponse::Cancel => (),
                }
            }
        });
    }

    *saved_collapsing_states = collapsing_states
        .into_iter()
        .map(|(k, v)| (filter_prefs.sequences.new_ref(&k), v))
        .map(|(k, mut v)| {
            v.set |= seq_to_rename.is_some();
            (k, v)
        })
        .collect();

    if ui.button(l.actions.add).clicked() {
        let seq_name = make_unique_filter_sequence_name(&filter_prefs.sequences);
        let preset_name = "Step 1".to_owned();
        let mut seq = PresetsList::default();
        seq.save_preset(&preset_name, current.current.clone());
        filter_prefs.sequences.save_preset(&seq_name, seq);
        preset_to_activate = Some(FilterPresetName {
            seq: Some(seq_name),
            preset: preset_name,
        });
        *changed = true;
    }

    // Reorder preset
    if let Some(r) = preset_dnd.finish(ui).if_done_dragging() {
        r.reorder_collection(filter_prefs);
        *changed = true;
    }
    // Reorder sequence
    if let Some(r) = seq_dnd.finish(ui).if_done_dragging() {
        r.reorder_collection(&mut filter_prefs.sequences);
        *changed = true;
    }

    // Rename preset
    if let Some((old_name, new_name)) = preset_to_rename {
        filter_prefs.rename_preset(&old_name, &new_name);
        *changed = true;
    }
    // Delete preset
    if let Some(name) = preset_to_delete {
        filter_prefs.remove_preset(&name);
        *changed = true;
    }
    // Activate preset
    if let Some(name) = preset_to_activate {
        current.load_preset(filter_prefs, Some(&name));
    }

    // Rename sequence
    if let Some((old_name, new_name)) = seq_to_rename {
        filter_prefs.sequences.rename(&old_name, &new_name);
        *changed = true;
    }
    // Delete sequence
    if let Some(name) = seq_to_delete {
        filter_prefs.sequences.remove(&name);
        *changed = true;
    }

    if *changed {
        current.mark_changed();
    }
}

fn show_seq_preset_name(
    ui: &mut egui::Ui,
    id: egui::Id,
    taken_names: &HashSet<String>,
    current: &Option<FilterPresetRef>,
    name: FilterPresetName,
    value: &mut FilterSeqPreset,
    to_activate: &mut Option<FilterPresetName>,
    to_rename: &mut Option<(FilterPresetName, String)>,
    to_delete: &mut Option<FilterPresetName>,
    fallback_style: &Option<PresetRef>,
    changed: &mut bool,
    is_first: bool,
) {
    ui.horizontal(|ui| {
        // "Include previous" button
        ui.scope(|ui| {
            if is_first {
                ui.disable();
            }
            if is_first && value.include_previous {
                value.include_previous = false;
                *changed = true;
            }
            let icon;
            let hover;
            if value.include_previous {
                let inactive_text_color = &mut ui.visuals_mut().widgets.inactive.fg_stroke.color;
                *inactive_text_color = inactive_text_color.gamma_multiply(0.3);
                icon = mdi!(ui, ARROW_RIGHT_BOTTOM);
                hover = L.piece_filters.include_previous;
            } else {
                icon = mdi!(ui, CIRCLE_OUTLINE);
                hover = L.piece_filters.ignore_previous;
            }

            let r = ui.add(IconButton::small(icon).selectable(false));
            // Show hover text only when not clicked so that the tooltip
            // resizes when the state changes.
            if r.clicked() {
                value.include_previous.toggle();
                value.inner.fallback_style = if value.include_previous {
                    None
                } else {
                    fallback_style.clone()
                };
                *changed = true;
            } else if r.hovered() || r.has_focus() {
                r.show_tooltip_ui(|ui| {
                    md(ui, hover);
                });
            }
        });

        show_preset_name(
            ui,
            id,
            taken_names,
            current,
            name,
            to_activate,
            to_rename,
            to_delete,
        );
    });
}

fn reserve_space_for_ad_hoc_preset_name(ui: &mut egui::Ui) -> egui::Rect {
    ui.scope_builder(egui::UiBuilder::new().sizing_pass().invisible(), |ui| {
        let _ = ui.selectable_label(false, "");
        ui.separator();
    })
    .response
    .rect
}

fn show_ad_hoc_preset_name(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    current: &Option<FilterPresetRef>,
) -> egui::Response {
    let rect = egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), rect.y_range());
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        let r = ui
            .with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                ui.selectable_label(current.is_none(), L.piece_filters.tabs.ad_hoc)
            })
            .inner;
        ui.separator();
        r
    })
    .inner
}

fn show_preset_name(
    ui: &mut egui::Ui,
    id: egui::Id,
    taken_names: &HashSet<String>,
    current: &Option<FilterPresetRef>,
    name: FilterPresetName,
    to_activate: &mut Option<FilterPresetName>,
    to_rename: &mut Option<(FilterPresetName, String)>,
    to_delete: &mut Option<FilterPresetName>,
) {
    let l = &L.presets.piece_filters;

    let is_active = current.as_ref().is_some_and(|r| r.name() == name);

    let r = ui.selectable_label(is_active, &name.preset);

    let r = r.on_hover_ui(|ui| {
        md(ui, L.click_to.activate.with(L.inputs.click));
        md(
            ui,
            L.click_to.rename.with(L.inputs.right_click_or_double_click),
        );
        crate::gui::md_middle_click_to_delete(ui);
    });

    // Click to activate
    if r.clicked() {
        *to_activate = Some(name.clone());
    }

    // Right-click to rename
    let mut popup = TextEditPopup::new(ui, unique_id!(id));
    if r.secondary_clicked() || r.double_clicked() {
        popup.open(name.preset.clone());
    }
    let popup_response = popup.if_open(|popup| {
        let validate_preset_rename = move |new_name: &str| {
            if new_name.is_empty() {
                Err(Some(l.errors.empty_name.into()))
            } else if taken_names.contains(new_name) {
                Err(Some(l.errors.name_conflict.into()))
            } else {
                Ok(Some(l.actions.rename.into()))
            }
        };

        popup
            .text_edit_normalize(hsc_prefs::normalize_preset_name)
            .text_edit_width(PRESET_NAME_TEXT_EDIT_WIDTH)
            .text_edit_hint(l.new_name_hint)
            .confirm_button(&validate_preset_rename)
            .delete_button(&|_| Ok(Some(l.actions.delete.into())))
            .at(ui, &r, egui::vec2(7.0, 1.5))
            .show()
    });
    if let Some(r) = popup_response {
        match r {
            TextEditPopupResponse::Confirm(new_name) => {
                *to_rename = Some((name.clone(), new_name));
            }
            TextEditPopupResponse::Delete => *to_delete = Some(name.clone()),
            TextEditPopupResponse::Cancel => (),
        }
    }

    // Alt+click to delete
    if crate::gui::middle_clicked(ui, &r) {
        *to_delete = Some(name.clone());
    }
}

fn show_current_filter_preset_ui(ui: &mut egui::Ui, app: &mut App, show_header_row: bool) {
    app.active_puzzle.with_opt_view(|view| {
        if let Some(view) = view {
            show_current_filter_preset_ui_contents(ui, &mut app.prefs, view, show_header_row);
        } else {
            ui.label("No active puzzle");
        }
    });
}
fn show_current_filter_preset_ui_contents(
    ui: &mut egui::Ui,
    prefs: &mut Preferences,
    view: &mut PuzzleView,
    show_header_row: bool,
) {
    ui.set_min_width(CURRENT_PRESET_MIN_WIDTH);

    let mut style_options = vec![(None, crate::DEFAULT_STYLE_NAME.into())];
    for style in prefs.filter_styles.user_presets() {
        style_options.push((Some(style.new_ref()), style.name().to_owned().into()));
    }

    let puz = view.puzzle();
    let filter_prefs = prefs.filters_mut(&puz);

    if let Some(preset_ref) = &view.filters.base
        && !filter_prefs.has_preset(&preset_ref.name())
    {
        view.filters.base = None;
    }

    let preset_name = view.filters.base.as_ref().map(|r| r.to_string());

    if show_header_row {
        ui.add(PresetHeaderUi::<()> {
            text: &L.presets.piece_filters,
            preset_name: preset_name.as_deref().unwrap_or(""),

            help_contents: None,
            yaml: None,
            save_status: PresetSaveStatus::Autosave,

            save_preset: &mut false,
        });
    }

    let puz = view.puzzle();

    let mut changed = false;
    let mut changed_include_previous = false;

    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .id_salt("filter_preset_rules")
        .show(ui, |ui| {
            let current = &mut view.filters.current;

            let mut dnd = Dnd::new(ui, unique_id!());
            let is_any_dragging = dnd.is_dragging();

            let show_compact_text = ui.available_width() < N_PIECES_COMPACT_WIDTH_CUTOFF;

            let mut to_delete = None;

            let mut rules: Vec<(usize, &mut FilterRule)> =
                current.inner.rules.iter_mut().enumerate().collect();
            let masks = rules.iter().map(|(_, rule)| rule.eval(&puz)).collect_vec();
            if prefs.interaction.reverse_filter_rules {
                rules.reverse();
            }

            let count_pieces = masks.iter().all(|m| m.is_simple_piece_mask(&puz));

            let mut remaining = StyleMask::new_full(&puz);

            let mut is_first = true;
            for (i, rule) in rules {
                let rule_mask = &masks[i]; // pieces this rule could affect
                let affected = remaining.clone() & &masks[i]; // pieces this rule actually affects in context
                let affected_count = if count_pieces {
                    affected.piece_internals.len()
                } else {
                    affected.stickers.len()
                };

                if rule.enabled {
                    remaining &= &masks[i].complement();
                }

                dnd.reorderable_with_handle(ui, i, |ui, _| {
                    ui.vertical(|ui| {
                        egui::Sides::new().shrink_left().show(
                            ui,
                            |ui| {
                                let n = affected_count;
                                let l = L.piece_filters.show;
                                let object_str = if count_pieces {
                                    l.n_pieces_object.with(n)
                                } else {
                                    l.n_stickers_object.with(n)
                                };
                                let checkbox_str = if show_compact_text {
                                    object_str
                                } else {
                                    l.with_style.with(&object_str).into()
                                };
                                let r = ui.checkbox(&mut rule.enabled, md_inline(ui, checkbox_str));
                                changed |= r.changed();

                                let r = &ui.add(
                                    FancyComboBox::new(
                                        unique_id!(i),
                                        &mut rule.style,
                                        &style_options,
                                    )
                                    .autofit(false)
                                    .max_width(ui.available_width()),
                                );
                                changed |= r.changed();
                            },
                            |ui| {
                                if ui.button(mdi!(ui, TRASH_CAN_OUTLINE)).clicked() {
                                    to_delete = Some(i);
                                }
                            },
                        );
                        let previous_rule_count = if count_pieces {
                            rule_mask.piece_internals.len() - affected.piece_internals.len()
                        } else {
                            rule_mask.stickers.len() - affected.stickers.len()
                        };
                        if !std::mem::take(&mut is_first) {
                            let n = previous_rule_count;
                            let l = L.piece_filters.previous;
                            let object_str = if count_pieces {
                                l.n_pieces_object.with(n)
                            } else {
                                l.n_stickers_object.with(n)
                            };
                            if prefs.interaction.reverse_filter_rules {
                                md(ui, l.override_rule.with(&object_str));
                            } else {
                                md(ui, l.match_rule.with(&object_str));
                            }
                        }

                        let r = show_filter_expr_ui(ui, i, &mut rule.expr, &puz);
                        if r.changed() {
                            changed = true;
                            rule.update_checkboxes_from_expr();
                        }

                        let has_checkboxes = rule.as_checkboxes(&*puz).is_some();
                        let show_checkboxes = if has_checkboxes {
                            &mut rule.show_checkboxes
                        } else {
                            &mut false
                        };
                        ui.add_enabled_ui(has_checkboxes, |ui| {
                            ui.toggle_value(
                                show_checkboxes,
                                (
                                    mdi!(ui, CHECKBOX_MULTIPLE_MARKED_OUTLINE),
                                    L.piece_filters.checkboxes.show,
                                ),
                            )
                            .on_disabled_hover_text(
                                L.piece_filters.cannot_be_expressed_as_checkboxes,
                            )
                        });

                        if *show_checkboxes && !is_any_dragging {
                            let mut checkboxes_changed = false;
                            if let Some(checkboxes) = rule.as_checkboxes(&*puz) {
                                show_filter_checkboxes_ui(
                                    i,
                                    ui,
                                    checkboxes,
                                    &puz,
                                    &view.colors.value,
                                    prefs,
                                    &mut checkboxes_changed,
                                );
                            }
                            if checkboxes_changed {
                                changed = true;
                                rule.update_expr_from_checkboxes(&*puz);
                            }
                        }

                        ui.add_space(ui.spacing().item_spacing.y * 2.0);
                    });
                });
            }

            if let Some(i) = to_delete {
                changed = true;
                current.inner.rules.remove(i);
            }

            if let Some(r) = dnd.finish(ui).if_done_dragging() {
                r.reorder(&mut current.inner.rules);
                changed = true;
            }

            ui.horizontal_wrapped(|ui| {
                if ui
                    .button((mdi!(ui, PLUS), L.piece_filters.add_rule))
                    .clicked()
                {
                    changed = true;
                    current.inner.rules.push(FilterRule::new());
                }
            });

            ui.separator();

            if view.filters.base.as_ref().is_some_and(|r| r.seq.is_some()) {
                let l = L.piece_filters.show_remaining;
                let object_str = if count_pieces {
                    l.targets.pieces
                } else {
                    l.targets.stickers
                };
                let r = ui.checkbox(
                    &mut current.include_previous,
                    l.with_previous_filter.with(object_str),
                );
                if r.clicked() {
                    changed = true;
                    changed_include_previous = true;
                    if current.include_previous {
                        current.inner.fallback_style = None;
                    } else {
                        current.inner.fallback_style = prefs.first_custom_style();
                    }
                }
            }

            let mut ui_builder = egui::UiBuilder::new();
            if current.include_previous {
                ui_builder = ui_builder.invisible();
            }
            ui.scope_builder(ui_builder, |ui| {
                ui.horizontal(|ui| {
                    let l = L.piece_filters.show_remaining;
                    let object_str = if count_pieces {
                        l.targets.pieces
                    } else {
                        l.targets.stickers
                    };
                    ui.label(if show_compact_text {
                        l.with_style_compact.with(object_str)
                    } else {
                        l.with_style.with(object_str)
                    });
                    let r = ui.add(
                        FancyComboBox::new(
                            unique_id!(),
                            &mut current.inner.fallback_style,
                            style_options.clone(),
                        )
                        .autofit(false)
                        .max_width(ui.available_width()),
                    );
                    changed |= r.changed();
                });
            });
        });

    if changed {
        view.filters.mark_changed();

        let filter_prefs = prefs.filters_mut(&puz);
        if let Some(preset_ref) = &view.filters.base {
            let preset_name = preset_ref.name();
            filter_prefs.save_preset(&preset_name, view.filters.current.clone());
            view.filters.load_preset(filter_prefs, Some(&preset_name));
            prefs.needs_save = true;
        }
    }

    if changed_include_previous {
        // Update fallback *after* saving changes to preferences.
        view.filters
            .update_combined_fallback_preset(prefs.filters_mut(&puz));
    }
}

#[must_use]
fn show_filter_expr_ui(
    ui: &mut egui::Ui,
    i: usize,
    expr_string: &mut String,
    puz: &std::sync::Arc<Puzzle>,
) -> egui::Response {
    ui.scope(|ui| {
        let err = expr_string
            .parse::<FilterExpr>()
            .unwrap_or_else(|e: !| e) // TODO: .into_ok()
            .validate(puz)
            .err();
        if err.is_some() {
            ui.visuals_mut().selection.stroke.color = ui.visuals().warn_fg_color;
            ui.visuals_mut().widgets.hovered.bg_stroke.color = ui.visuals().warn_fg_color;
            ui.visuals_mut().widgets.active.bg_stroke.color = ui.visuals().warn_fg_color;
        }
        let r = ui.add(
            egui::TextEdit::multiline(expr_string)
                .id_salt(unique_id!(i))
                .desired_width(f32::INFINITY)
                .desired_rows(1),
        );
        // Hide tooltip for one frame when text edit changes to give it a chance
        // to resize.
        if let Some(e) = err
            && (r.has_focus() || r.hovered())
            && !r.changed()
        {
            r.show_tooltip_ui(|ui| {
                ui.colored_label(ui.visuals().warn_fg_color, e);
            });
        }
        r
    })
    .inner
}

fn show_filter_checkboxes_ui(
    id: impl egui::AsIdSalt,
    ui: &mut egui::Ui,
    filters: &mut FilterCheckboxes,
    puzzle: &Puzzle,
    color_scheme: &ColorScheme,
    prefs: &Preferences,
    changed: &mut bool,
) {
    let _ = filters.colors.resize(puzzle.colors.len());
    let _ = filters.piece_types.resize(puzzle.piece_types.len());

    let allowed_states = FilterCheckboxAllowedStates::NeutralShowHide;
    egui::collapsing_header::CollapsingState::load_with_default_open(ui, unique_id!(&id), true)
        .show_header(ui, |ui| {
            let mut common_state = get_common_state(filters.colors.iter_values());
            let r = ui.add(FilterCheckbox::new(
                allowed_states,
                common_state.as_mut(),
                L.piece_filters.checkboxes.colors,
            ));
            *changed |= r.changed();
            if r.changed() {
                filters.colors.fill(common_state.flatten());
            }
        })
        .body(|ui| {
            let states_iter = filters.colors.iter_values_mut();
            let rgbs_iter = color_scheme
                .values()
                .map(|color| prefs.color_palette.get(color).unwrap_or_default());
            let color_names = puzzle.colors.names.list().iter_values();

            // TODO: refactor
            let show_the_things = |ui: &mut egui::Ui| {
                for ((state, rgb), display_name) in states_iter.zip(rgbs_iter).zip(color_names) {
                    let r = &ui.add(
                        FilterCheckbox::new(allowed_states, Some(state), &**display_name)
                            .color(rgb.to_egui_color32())
                            .indent(),
                    );
                    *changed |= r.changed();
                }
            };

            if puzzle.colors.len() > 12 {
                egui::Frame {
                    stroke: egui::Stroke {
                        width: 1.0,
                        color: ui.visuals().window_stroke.color,
                    },
                    inner_margin: egui::Margin::same(3),
                    ..Default::default()
                }
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(unique_id!(&id))
                        .min_scrolled_height(300.0)
                        .max_height(100.0)
                        .show(ui, |ui| {
                            show_the_things(ui);
                            ui.set_min_width(ui.min_rect().width() + 50.0);
                        });
                });
            } else {
                show_the_things(ui);
            }
        });

    show_piece_type_hierarchy(
        unique_id!(&id),
        ui,
        L.piece_filters.checkboxes.piece_types,
        &puzzle.piece_type_hierarchy,
        &mut filters.piece_types,
        true,
        changed,
    );
}

fn get_common_state<'a>(
    states: impl IntoIterator<Item = &'a Option<bool>>,
) -> Option<Option<bool>> {
    states.into_iter().all_equal_value().ok().cloned()
}

fn show_piece_type_hierarchy(
    id: egui::Id,
    ui: &mut egui::Ui,
    name: &str,
    hierarchy: &PieceTypeHierarchy,
    filter_states: &mut PerPieceType<Option<bool>>,
    is_root: bool,
    changed: &mut bool,
) {
    egui::collapsing_header::CollapsingState::load_with_default_open(
        ui,
        unique_id!(id, hierarchy as *const _),
        is_root,
    )
    .show_header(ui, |ui| {
        let mut common_state =
            get_common_state(hierarchy.types.iter().map(|ty| &filter_states[ty]));
        let r = ui.add(FilterCheckbox::new(
            FilterCheckboxAllowedStates::NeutralHide,
            common_state.as_mut(),
            name,
        ));
        *changed |= r.changed();
        if r.changed() {
            for ty in hierarchy.types.iter() {
                filter_states[ty] = common_state.flatten();
            }
        }
    })
    .body(|ui| {
        for (k, node) in &hierarchy.nodes {
            let name = node.display.as_ref().unwrap_or(k);
            match &node.contents {
                PieceTypeHierarchyNodeContents::Category(cat) => {
                    show_piece_type_hierarchy(id, ui, name, cat, filter_states, false, changed);
                }
                PieceTypeHierarchyNodeContents::Type(ty) => {
                    let r = &ui.add(
                        FilterCheckbox::new(
                            FilterCheckboxAllowedStates::NeutralHide,
                            Some(&mut filter_states[*ty]),
                            name,
                        )
                        .indent(),
                    );
                    *changed |= r.changed();
                }
            }
        }
    });
}

fn make_unique_filter_name(presets: &PresetsList<FilterPreset>) -> String {
    (1..)
        .map(|i| format!("Filter preset {i}"))
        .find(|s| !presets.contains_key(s))
        .expect("ran out of filter preset names!")
}
fn make_unique_step_name(seq_list: &PresetsList<FilterSeqPreset>) -> String {
    (1..)
        .map(|i| format!("Step {i}"))
        .find(|s| !seq_list.contains_key(s))
        .expect("ran out of filter preset names!")
}
fn make_unique_filter_sequence_name(
    sequences: &PresetsList<PresetsList<FilterSeqPreset>>,
) -> String {
    (1..)
        .map(|i| format!("Filter sequence {i}"))
        .find(|s| !sequences.contains_key(s))
        .expect("ran out of filter sequence names!")
}
