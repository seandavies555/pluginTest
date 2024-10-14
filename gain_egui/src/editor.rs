use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, widgets};
use std::sync::Arc;

use crate::GainParams;

pub(crate) fn create_editor(params: Arc<GainParams>, peak_meter: Arc<AtomicF32>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        (),
        |_, _| {},
        move |egui_ctx, setter, _state| {
            egui::CentralPanel::default().show(egui_ctx, |ui| {
                ui.label("Placeholder");
                ui.add(widgets::ParamSlider::for_param(&params.gain, setter));

                ui.label("Also gain, but with a lame widget. Can't even render the value correctly!");

                // TODO: Add a proper custom widget instead of reusing a progress bar
                let peak_meter = util::gain_to_db(peak_meter.load(std::sync::atomic::Ordering::Relaxed));
                let peak_meter_text = if peak_meter > util::MINUS_INFINITY_DB {
                    format!("{peak_meter:.1} dBFS")
                } else {
                    String::from("-inf dBFS")
                };

                let peak_meter_normalized = (peak_meter + 60.0) / 60.0;
                ui.allocate_space(egui::Vec2::splat(2.0));
                ui.add(egui::widgets::ProgressBar::new(peak_meter_normalized).text(peak_meter_text));
            });
        },
    )
}
