use nih_plug::editor::Editor;
use nih_plug::prelude::*;

use nih_plug_egui::{
    create_egui_editor,
    egui::{self, Vec2},
    resizable_window::ResizableWindow,
    widgets,
};
use std::sync::Arc;

use crate::AudaiParams;

pub(crate) fn create_editor(params: Arc<AudaiParams>, peak_meter: Arc<AtomicF32>) -> Option<Box<dyn Editor>> {
    let egui_state = params.editor_state.clone();
    create_egui_editor(
        params.editor_state.clone(),
        (),
        |_, _| {},
        move |egui_ctx, setter, _state| {
            ResizableWindow::new("res-wind").min_size(Vec2::new(800.0, 480.0)).show(
                egui_ctx,
                egui_state.as_ref(),
                |ui| {
                    ui.label("Gain");
                    ui.add(widgets::ParamSlider::for_param(&params.gain, setter));

                    ui.label("Also gain, but with a lame widget. Can't even render the value correctly!");
                    // This is a simple naieve version of a parameter slider that's not aware of how
                    // the parameters work
                    ui.add(
                        egui::widgets::Slider::from_get_set(-30.0..=30.0, |new_value| match new_value {
                            Some(new_value_db) => {
                                let new_value = util::gain_to_db(new_value_db as f32);

                                setter.begin_set_parameter(&params.gain);
                                setter.set_parameter(&params.gain, new_value);
                                setter.end_set_parameter(&params.gain);

                                new_value_db
                            }
                            None => util::gain_to_db(params.gain.value()) as f64,
                        })
                        .suffix(" dB"),
                    );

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
                },
            );
        },
    )
}
