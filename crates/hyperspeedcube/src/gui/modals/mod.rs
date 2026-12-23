pub mod migration;
pub mod solve_summary;

use hcegui::rounding::GuiRoundingExtRect;
pub use migration::{MigrationModal, MigrationModalAction};
pub use solve_summary::SolveSummaryModal;

const MODAL_PADDING: egui::Vec2 = egui::vec2(24.0, 12.0);

fn show_modal_title_bar(ui: &mut egui::Ui, title: &str) {}

fn show_modal(
    ui: &mut egui::Ui,
    title: &str,
    min_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    ui.vertical_centered(|ui| {
        ui.heading(title);

        let title_rect = ui.min_rect();

        let button_center = title_rect.right_center() - egui::vec2(title_rect.height() / 2.0, 0.0);
        let button_size = egui::Vec2::splat(ui.spacing().icon_width);
        let button_rect =
            egui::Rect::from_center_size(button_center, button_size).round_to_pixels_ui_inward(ui);

        if crate::gui::util::close_button(ui, button_rect).clicked() {
            ui.close();
        }
    });

    ui.add(
        egui::Separator::default().grow(egui::Frame::popup(ui.style()).inner_margin.left as f32),
    );

    egui::ScrollArea::both()
        .id_salt(unique_id!(title))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_min_width(min_width);
            ui.set_max_width(ui.available_width() - 1.0); // TODO: workaround for https://github.com/emilk/egui/issues/7910
            egui::Frame::new()
                .inner_margin(MODAL_PADDING)
                .show(ui, add_contents);
        });
}
