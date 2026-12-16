use crate::{
    AudaiUiState, COLOR_AMBER, COLOR_BORDER, COLOR_GREEN, COLOR_PANEL, COLOR_RED, COLOR_TEXT,
    COLOR_TEXT_MUTED, UiActions, UiCommand,
};
use audai_dsp::optimizer::OptimizerMode;
use audai_engine::config::EngineConfig;
use audai_engine::state::UiSnapshot;
use egui::{Align, Button, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Ui};

pub fn draw(
    ui: &mut Ui,
    ui_state: &mut AudaiUiState,
    config: &mut EngineConfig,
    snapshot: &UiSnapshot,
    actions: &mut UiActions,
) {
    Frame::new()
        .fill(COLOR_PANEL)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("AUDAI").strong().size(14.0).color(COLOR_TEXT));
                ui.add_space(6.0);

                let (status_label, status_color) = if config.bypass {
                    ("● Bypassed", COLOR_RED)
                } else if config.paused {
                    ("● Paused (Best Applied)", COLOR_AMBER)
                } else {
                    match config.optimizer.mode {
                        OptimizerMode::FastCalibration => ("● Fast Cal", COLOR_GREEN),
                        OptimizerMode::Genetic => ("● Evolving", COLOR_GREEN),
                    }
                };
                ui.label(RichText::new(status_label).size(12.0).color(status_color));

                let p = snapshot.progress;
                if p.candidates_total > 0 {
                    ui.add_space(8.0);
                    let progress_text = match config.optimizer.mode {
                        OptimizerMode::FastCalibration => {
                            format!(
                                "Pass {} ({}/{})",
                                p.generation, p.measurements, p.measurements_needed
                            )
                        }
                        OptimizerMode::Genetic => format!(
                            "Gen {} · Chain {}/{} ({}/{})",
                            p.generation,
                            p.candidate_index,
                            p.candidates_total,
                            p.measurements,
                            p.measurements_needed
                        ),
                    };
                    ui.label(RichText::new(progress_text).size(11.0).color(COLOR_TEXT_MUTED));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::new("Settings").selected(ui_state.show_settings)).clicked() {
                        ui_state.show_settings = !ui_state.show_settings;
                    }
                    if ui.add(Button::new("History").selected(ui_state.show_history)).clicked() {
                        ui_state.show_history = !ui_state.show_history;
                    }
                    if ui.button("Import").on_hover_text("Load JSON filter preset").clicked() {
                        actions.command = Some(UiCommand::ImportJson);
                    }
                    let export_btn = Button::new("Export");
                    if ui
                        .add_enabled(snapshot.best_chain.is_some(), export_btn)
                        .on_hover_text("Export learned filter chain as JSON")
                        .clicked()
                    {
                        actions.command = Some(UiCommand::ExportJson);
                    }
                    if ui.button("Reset").on_hover_text("Restart optimization").clicked() {
                        actions.command = Some(UiCommand::Reset);
                    }

                    let pause_btn = Button::new("Pause").fill(if config.paused {
                        Color32::from_rgb(180, 83, 9)
                    } else {
                        Color32::from_rgb(35, 39, 48)
                    });
                    if ui.add(pause_btn).clicked() {
                        config.paused = !config.paused;
                    }

                    let bypass_btn = Button::new("Bypass").fill(if config.bypass {
                        Color32::from_rgb(185, 28, 28)
                    } else {
                        Color32::from_rgb(35, 39, 48)
                    });
                    if ui.add(bypass_btn).clicked() {
                        config.bypass = !config.bypass;
                    }
                });
            });
        });
}
