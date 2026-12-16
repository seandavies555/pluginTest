use crate::{COLOR_BLUE, COLOR_TEXT, COLOR_TEXT_MUTED, UiActions, UiCommand};
use audai_dsp::chain::ChannelMode;
use audai_dsp::optimizer::OptimizerMode;
use audai_engine::config::{EngineConfig, MAX_DELAY_MS, MAX_FILTERS_PER_CHAIN};
use audai_engine::hardware::ProcessingTarget;
use audai_engine::state::UiSnapshot;
use egui::{RichText, ScrollArea, Slider, Ui};

pub fn draw(
    ui: &mut Ui,
    config: &mut EngineConfig,
    snapshot: &UiSnapshot,
    actions: &mut UiActions,
) {
    ui.label(RichText::new("OPTIMIZATION & EQ").strong().size(12.0).color(COLOR_TEXT));
    ui.add_space(6.0);

    ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Optimizer Mode").size(11.0).color(COLOR_TEXT_MUTED));
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut config.optimizer.mode,
                OptimizerMode::FastCalibration,
                "Fast Calibration",
            );
            ui.selectable_value(&mut config.optimizer.mode, OptimizerMode::Genetic, "Genetic Algo");
        });
        ui.add_space(6.0);

        ui.label(RichText::new("Channel Mode").size(11.0).color(COLOR_TEXT_MUTED));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut config.channel_mode, ChannelMode::Linked, "Stereo Linked");
            ui.selectable_value(&mut config.channel_mode, ChannelMode::DualMono, "Dual-Mono L/R");
        });
        ui.add_space(8.0);

        ui.label(RichText::new("EQ Topology & Target").strong().size(11.0).color(COLOR_BLUE));
        ui.add(
            Slider::new(&mut config.optimizer.filters_per_chain, 1..=MAX_FILTERS_PER_CHAIN)
                .text("Filters"),
        );
        ui.add(
            Slider::new(&mut config.optimizer.target.tilt_db_per_octave, -2.0..=1.0)
                .step_by(0.05)
                .suffix(" dB/oct")
                .text("Tilt"),
        );
        ui.add(
            Slider::new(&mut config.optimizer.bounds.gain_min, -18.0..=0.0)
                .step_by(0.5)
                .suffix(" dB")
                .text("Max Cut"),
        );
        ui.add(
            Slider::new(&mut config.optimizer.bounds.gain_max, 0.0..=12.0)
                .step_by(0.5)
                .suffix(" dB")
                .text("Max Boost"),
        );
        ui.checkbox(&mut config.optimizer.bounds.allow_shelves, "Allow Low/High Shelves");
        ui.add_space(8.0);

        ui.label(RichText::new("Acoustic Alignment").strong().size(11.0).color(COLOR_BLUE));
        ui.add(
            Slider::new(&mut config.delay_ms, 0.0..=MAX_DELAY_MS)
                .step_by(0.5)
                .suffix(" ms")
                .text("Delay"),
        );
        ui.horizontal(|ui| {
            if ui.button("Auto-Detect Delay").clicked() {
                actions.command = Some(UiCommand::DetectDelay);
            }
            if let Some(d) = snapshot.detected_delay_ms {
                ui.label(RichText::new(format!("({d:.1} ms)")).size(10.5).color(COLOR_TEXT_MUTED));
            }
        });
        ui.add_space(8.0);

        if matches!(config.processing_target, ProcessingTarget::ExternalHardware) {
            draw_hardware_safety(ui, config);
        }

        draw_optimizer_settings(ui, config);
    });
}

fn draw_hardware_safety(ui: &mut Ui, config: &mut EngineConfig) {
    ui.label(RichText::new("External Hardware Safety").strong().size(11.0).color(COLOR_BLUE));
    ui.checkbox(&mut config.hardware_safety.armed, "Arm External EQ Output");
    ui.add(
        Slider::new(&mut config.hardware_safety.max_boost_db, 0.0..=6.0)
            .step_by(0.5)
            .suffix(" dB")
            .text("HW Boost Cap"),
    );
    ui.add(
        Slider::new(&mut config.hardware_safety.min_update_interval_ms, 50..=2000)
            .suffix(" ms")
            .text("Push Interval"),
    );
    ui.add_space(8.0);
}

fn draw_optimizer_settings(ui: &mut Ui, config: &mut EngineConfig) {
    match config.optimizer.mode {
        OptimizerMode::FastCalibration => {
            ui.label(RichText::new("Fast Calibration").strong().size(11.0).color(COLOR_BLUE));
            ui.add(
                Slider::new(&mut config.optimizer.calibration_frames, 1..=16).text("Avg Frames"),
            );
        }
        OptimizerMode::Genetic => {
            ui.label(RichText::new("Genetic Algorithm").strong().size(11.0).color(COLOR_BLUE));
            ui.add(
                Slider::new(&mut config.optimizer.ga_chains_per_generation, 2..=60)
                    .text("Chains/Gen"),
            );
            ui.add(
                Slider::new(&mut config.optimizer.ga_scores_needed, 1..=20).text("Scores Needed"),
            );
            ui.add(
                Slider::new(&mut config.optimizer.ga_promotion_percentage, 0.05..=0.8)
                    .step_by(0.05)
                    .text("Promotion"),
            );
            ui.add(
                Slider::new(&mut config.optimizer.ga_random_percentage, 0.0..=0.5)
                    .step_by(0.05)
                    .text("Random Pool"),
            );
        }
    }
}
