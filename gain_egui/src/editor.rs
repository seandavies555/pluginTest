use nih_plug::editor::Editor;

use nih_plug_egui::{create_egui_editor, egui};
use std::sync::Arc;

use crate::GainParams;

pub(crate) fn create_editor(params: Arc<GainParams>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        (),
        |_, _| {},
        move |egui_ctx, _setter, _state| {
            egui::CentralPanel::default().show(egui_ctx, |ui| {
                ui.label("Placeholder");
            });
        },
    )
}
