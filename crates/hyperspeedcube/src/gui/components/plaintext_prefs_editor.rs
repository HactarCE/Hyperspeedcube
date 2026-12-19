use std::marker::PhantomData;

use eyre::{OptionExt, Result, bail};
use hcegui::mdi::IconButton;
use itertools::Itertools;

use crate::L;
use crate::gui::EguiValue;
use crate::gui::ext::ResponseExt;

#[derive(Debug, Clone)]
struct PlaintextYamlEditorState {
    contents: String,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct PlaintextPrefsEditor<T> {
    pub id: egui::Id,
    // state: EguiValue<PlaintextYamlEditorState>,
    _marker: PhantomData<T>,
}
impl<T> PlaintextPrefsEditor<T>
where
    T: hyperkdl::DocSchema,
{
    pub fn new(ui: &mut egui::Ui, id: egui::Id) -> PlaintextPrefsEditor<T> {
        Self {
            id,
            _marker: PhantomData,
        }
    }

    pub fn is_open(&self, ui: &egui::Ui) -> bool {
        self.state(ui).is_some()
    }
    pub fn open(&self, ui: &egui::Ui, value: &T) {
        self.set_state(
            ui,
            Some(PlaintextYamlEditorState {
                contents: {
                    let mut node = value.to_kdl_doc();
                    node.autoformat();
                    node.to_string()
                },
            }),
        );
    }
    pub fn close(&self, ui: &egui::Ui) {
        self.set_state(ui, None);
    }

    pub fn show_edit_as_plaintext_button(&self, ui: &mut egui::Ui, value: &T) -> egui::Response {
        let r = ui
            .add(IconButton::small(mdi!(ui, PENCIL)).selectable(self.is_open(ui)))
            .on_i18n_hover_explanation(&L.edit_as_plaintext);
        if r.clicked() {
            match self.is_open(ui) {
                true => self.close(ui),
                false => self.open(ui, value),
            }
        }
        r
    }

    fn state(&self, ui: &egui::Ui) -> Option<PlaintextYamlEditorState> {
        ui.data(|data| data.get_temp::<PlaintextYamlEditorState>(self.id))
    }
    fn set_state(&self, ui: &egui::Ui, state: Option<PlaintextYamlEditorState>) {
        ui.data_mut(|data| match state {
            Some(state) => {
                data.insert_temp::<PlaintextYamlEditorState>(self.id, state);
            }
            None => {
                data.remove::<PlaintextYamlEditorState>(self.id);
            }
        });
    }

    pub fn show(&self, ui: &mut egui::Ui) -> Option<egui::Response> {
        self.state(ui).map(|mut state| {
            let deserialization_error = self.deserialize(ui).and_then(|result| result.err());
            if deserialization_error.is_some() {
                // Change the outline around the text editor to red.
                let visuals = ui.visuals_mut();
                let error_color = visuals.error_fg_color;
                visuals.selection.stroke.color = error_color;
                visuals.widgets.active.bg_stroke.color = error_color;
                visuals.widgets.hovered.bg_stroke.color = error_color;
                visuals.widgets.inactive.bg_stroke.color = error_color;
            }

            // Setting `.lock_focus(true)` makes the tab key insert tab
            // characters (`\t`). YAML wants two spaces per tab, but
            // right now there's no easy way to make that happen.
            let r = egui::TextEdit::multiline(&mut state.contents)
                .font(egui::TextStyle::Monospace) // for cursor height
                .code_editor()
                .lock_focus(false)
                .min_size(ui.available_size())
                .show(ui)
                .response
                .response;

            if r.changed() {
                self.set_state(ui, Some(state));
            }

            r
        })
    }

    pub fn deserialize(&self, ui: &egui::Ui) -> Option<Result<T>> {
        self.state(ui).map(|state| {
            let doc = hyperkdl::kdl::KdlDocument::parse(&state.contents)?;
            let mut warnings = vec![];
            let ret = T::from_kdl_doc(&doc, hyperkdl::DeserCtx::new(&mut warnings));
            if !warnings.is_empty() {
                bail!("{}", warnings.iter().join("\n"));
            }
            ret.ok_or_eyre("error deserializing")
        })
    }
}
