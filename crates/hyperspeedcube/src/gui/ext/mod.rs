use egui::NumExt;

use super::markdown::md;
use crate::locales::HoverStrings;

mod reorderable;

pub use reorderable::DndReorderExt;

pub const EXPLANATION_TOOLTIP_WIDTH: f32 = 300.0;
pub const HELP_TOOLTIP_WIDTH: f32 = 600.0;

pub trait ResponseExt {
    fn on_i18n_hover_explanation(self, strings: &HoverStrings) -> Self;

    fn on_hover_explanation(
        self,
        strong_text: impl AsRef<str>,
        detailed_message: impl AsRef<str>,
    ) -> Self;
}
impl ResponseExt for egui::Response {
    fn on_i18n_hover_explanation(self, strings: &HoverStrings) -> Self {
        if strings.full.is_empty() && strings.desc.is_empty() {
            self
        } else {
            self.on_hover_explanation(strings.full, strings.desc)
        }
    }

    // TODO: clean up
    fn on_hover_explanation(
        self,
        strong_text: impl AsRef<str>,
        detailed_message: impl AsRef<str>,
    ) -> Self {
        self.on_hover_ui(|ui| {
            show_hover_explanation_internal(ui, strong_text.as_ref(), detailed_message.as_ref());
        })
    }
}

fn show_hover_explanation_internal(ui: &mut egui::Ui, strong_text: &str, detailed_message: &str) {
    let w = EXPLANATION_TOOLTIP_WIDTH.at_most(ui.content_rect().width());
    ui.allocate_ui_with_layout(
        egui::vec2(w, 0.0),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            if !strong_text.is_empty() {
                ui.heading(strong_text);
            }
            ui.add_space(3.0);
            if !detailed_message.is_empty() {
                md(ui, detailed_message);
            }
        },
    );
}
