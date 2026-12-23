use std::collections::BTreeMap;
use std::path::Path;

use hcegui::rounding::GuiRoundingExtRect;

use crate::L;
use crate::gui::components::{FancyCheckbox, FancyCheckboxAllowedStates};
use crate::gui::markdown::{md, md_inline};
use crate::gui::util::close_button;
use crate::migration_check::MigrationPlan;

const MIN_WIDTH: f32 = 300.0;
const SINGLE_COLUMN_WIDTH_THRESHOLD: f32 = 500.0;

#[derive(Debug)]
pub struct MigrationModal<'a>(pub &'a mut MigrationPlan);

impl MigrationModal<'_> {
    /// Shows the modal contents.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<MigrationModalAction> {
        let mut action = None;

        super::show_modal(ui, L.migration.title, MIN_WIDTH, |ui| {
            if ui.available_width() > SINGLE_COLUMN_WIDTH_THRESHOLD {
                ui.columns(2, |uis| {
                    self.show_action_ui(&mut uis[0], false, &mut action);
                    self.show_explanation(&mut uis[1], false);
                });
            } else {
                self.show_explanation(ui, true);
                self.show_action_ui(ui, true, &mut action);
            }
        });

        action
    }

    fn show_explanation(&self, ui: &mut egui::Ui, is_single_column: bool) {
        let plan = &*self.0;
        let current_version = crate::PROGRAM.version.as_deref().unwrap_or("unknown");

        ui.group(|ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, is_single_column])
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        // Template parameters are sorted by name:
                        // `(new_version, old_version)`
                        md(
                            ui,
                            L.migration
                                .explain
                                .with(current_version, &plan.last_version),
                        );
                    })
                });
        });
    }

    fn show_action_ui(
        &mut self,
        ui: &mut egui::Ui,
        is_single_column: bool,
        action: &mut Option<MigrationModalAction>,
    ) {
        let plan = &mut *self.0;

        ui.group(|ui| {
            ui.heading(L.migration.migrations.heading);
            egui::ScrollArea::new([false, !is_single_column])
                .id_salt(unique_id!())
                .auto_shrink([false, is_single_column])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::CollapsingHeader::new(L.migration.migrations.color_system_ids)
                        .default_open(true)
                        .show(ui, |ui| {
                            migration_map_checkboxes(
                                ui,
                                unique_id!(),
                                L.migration.migrations.prefs,
                                &mut plan.prefs_color_system_ids,
                            );
                        });
                    egui::CollapsingHeader::new(L.migration.migrations.puzzle_ids)
                        .default_open(true)
                        .show(ui, |ui| {
                            migration_map_checkboxes(
                                ui,
                                unique_id!(),
                                L.migration.migrations.prefs,
                                &mut plan.prefs_puzzle_ids,
                            );
                            migration_map_checkboxes(
                                ui,
                                unique_id!(),
                                L.migration.migrations.solves_dir,
                                &mut plan.solves_puzzle_ids,
                            );
                            migration_map_checkboxes(
                                ui,
                                unique_id!(),
                                L.migration.migrations.stats,
                                &mut plan.stats_puzzle_ids,
                            );
                        });

                    ui.add_space(16.0);
                    ui.heading(L.migration.backup.heading);

                    let prefs_filename = hsc_paths::prefs_file()
                        .ok()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "?".to_owned());
                    let stats_filename = hsc_paths::stats_file()
                        .ok()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "?".to_owned());

                    ui.checkbox(
                        &mut plan.backup_prefs,
                        md_inline(
                            ui,
                            L.migration
                                .backup
                                .backup_preferences
                                .with(&filename_string(hsc_paths::prefs_file())),
                        ),
                    );
                    ui.checkbox(
                        &mut plan.backup_solves,
                        md_inline(
                            ui,
                            L.migration.backup.backup_solves_dir.with(
                                &filename_string(hsc_paths::solves_dir()),
                                &plan.solves_dir_size,
                            ),
                        ),
                    );
                    ui.checkbox(
                        &mut plan.backup_stats,
                        md_inline(ui, L.migration.backup.stats.with(&stats_filename)),
                    );

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().button_padding += egui::vec2(8.0, 8.0);
                        if ui.button(L.migration.migrate).clicked() {
                            *action = Some(MigrationModalAction::Migrate);
                        }
                        if ui.button(L.migration.dismiss).clicked() {
                            *action = Some(MigrationModalAction::Dismiss);
                        }
                    });
                });
        });
    }
}

#[derive(Debug, Copy, Clone)]
pub enum MigrationModalAction {
    Migrate,
    Dismiss,
}

fn common_checkbox_state(migrations: &BTreeMap<String, (String, bool)>) -> Option<Option<bool>> {
    let mut iter = migrations
        .values()
        .map(|(_, selected)| if *selected { Some(true) } else { None });
    let first = iter.next()?;
    iter.all(|state| state == first).then_some(first)
}

fn migration_map_checkboxes(
    ui: &mut egui::Ui,
    id: egui::Id,
    label: &str,
    migrations: &mut BTreeMap<String, (String, bool)>,
) {
    let mut common_state = common_checkbox_state(migrations);
    let selected = migrations
        .iter()
        .filter(|(_, (_, is_selected))| *is_selected)
        .count();
    let total = migrations.len();
    let header_text = format!("{label} ({selected}/{total})");

    if migrations.is_empty() {
        ui.scope(|ui| {
            ui.disable();
            ui.visuals_mut().indent_has_left_vline = false;
            ui.indent(0, |ui| {
                ui.add(FancyCheckbox::new(
                    FancyCheckboxAllowedStates::NeutralCheck,
                    common_state.as_mut(),
                    header_text,
                ));
            });
        });
        return;
    }

    egui::collapsing_header::CollapsingState::load_with_default_open(ui, id, false)
        .show_header(ui, |ui| {
            let r = ui.add(FancyCheckbox::new(
                FancyCheckboxAllowedStates::NeutralCheck,
                common_state.as_mut(),
                header_text,
            ));
            if r.changed() {
                let new_selected = match common_state {
                    Some(Some(selected)) => selected,
                    Some(None) => false,
                    None => true,
                };
                for (_, selected) in migrations.values_mut() {
                    *selected = new_selected;
                }
            }
        })
        .body(|ui| {
            ui.add_space(6.0);
            for (i, (old_id, (new_id, is_selected))) in migrations.iter_mut().enumerate() {
                egui::ScrollArea::new([true, false])
                    .id_salt((label, old_id))
                    .show(ui, |ui| {
                        let job = migration_id_job(ui, old_id, new_id);
                        ui.add_space(6.0);
                        ui.checkbox(is_selected, job);
                    });
            }
        });
}

fn migration_id_job(ui: &egui::Ui, old_id: &str, new_id: &str) -> egui::text::LayoutJob {
    let visuals = ui.visuals();
    let mono = egui::FontId::new(12.0, egui::FontFamily::Monospace);

    let red = if visuals.dark_mode {
        egui::Color32::from_rgb(180, 80, 80)
    } else {
        egui::Color32::from_rgb(180, 0, 0)
    };

    let green = if visuals.dark_mode {
        egui::Color32::from_rgb(100, 200, 100)
    } else {
        egui::Color32::from_rgb(0, 100, 0)
    };

    let mono_text_format = |color| egui::TextFormat::simple(mono.clone(), color);

    let mut job = egui::text::LayoutJob::default();
    job.append("old: ", 0.0, mono_text_format(visuals.text_color()));
    job.append(old_id, 0.0, mono_text_format(red));
    job.append("\nnew: ", 0.0, mono_text_format(visuals.text_color()));
    job.append(new_id, 0.0, mono_text_format(green));
    job
}

fn filename_string(path: Result<&'static Path, hsc_paths::NoPaths>) -> String {
    // IIFE to mimic try_block
    (|| Some(path.ok()?.file_name()?.to_string_lossy().into_owned()))()
        .unwrap_or_else(|| "?".to_string())
}
