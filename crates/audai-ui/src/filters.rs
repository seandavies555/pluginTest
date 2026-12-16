use crate::{
    AudaiUiState, COLOR_BORDER, COLOR_PANEL, COLOR_RED, COLOR_TEXT, COLOR_TEXT_MUTED,
    FilterChannelTab,
};
use audai_dsp::biquad::FilterType;
use audai_dsp::chain::ChannelMode;
use audai_engine::config::EngineConfig;
use audai_engine::state::UiSnapshot;
use egui::{Color32, CornerRadius, Frame, Grid, Margin, RichText, ScrollArea, Stroke, Ui};

const fn short_type(ft: FilterType) -> &'static str {
    match ft {
        FilterType::Bell => "Bell",
        FilterType::LowShelf => "LS",
        FilterType::HighShelf => "HS",
        FilterType::LowPass => "LP",
        FilterType::HighPass => "HP",
    }
}

pub fn draw(
    ui: &mut Ui,
    ui_state: &mut AudaiUiState,
    config: &EngineConfig,
    snapshot: &UiSnapshot,
) {
    Frame::new()
        .fill(COLOR_PANEL)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let Some(best_chain) = &snapshot.best_chain else {
                ui.label(
                    RichText::new("Waiting for first room measurement to complete...")
                        .italics()
                        .size(11.0)
                        .color(COLOR_TEXT_MUTED),
                );
                return;
            };

            if matches!(config.channel_mode, ChannelMode::DualMono) {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut ui_state.filter_tab,
                        FilterChannelTab::Left,
                        "Left Ch",
                    );
                    ui.selectable_value(
                        &mut ui_state.filter_tab,
                        FilterChannelTab::Right,
                        "Right Ch",
                    );
                });
                ui.add_space(2.0);
            } else {
                ui_state.filter_tab = FilterChannelTab::Left;
            }

            let chain = match ui_state.filter_tab {
                FilterChannelTab::Left => &best_chain.left,
                FilterChannelTab::Right => &best_chain.right,
            };

            ScrollArea::horizontal().show(ui, |ui| {
                Grid::new("audai-filters-grid").spacing([14.0, 2.0]).show(ui, |ui| {
                    let score_text = snapshot.best_score.map_or_else(
                        || "Best".to_owned(),
                        |s| format!("{:.2} dB RMS", s.max(0.0).sqrt()),
                    );
                    ui.label(RichText::new(score_text).strong().size(11.0).color(COLOR_RED));
                    for (idx, filter) in chain.filters.iter().enumerate() {
                        ui.label(
                            RichText::new(format!(
                                "F{} ({})",
                                idx + 1,
                                short_type(filter.filter_type)
                            ))
                            .strong()
                            .size(11.0)
                            .color(Color32::from_rgb(249, 130, 108)),
                        );
                    }
                    ui.end_row();

                    ui.label(RichText::new("fc").strong().size(11.0).color(COLOR_TEXT_MUTED));
                    for filter in &chain.filters {
                        ui.label(
                            RichText::new(format!("{:.0} Hz", filter.freq))
                                .size(11.0)
                                .color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();

                    ui.label(RichText::new("Gain").strong().size(11.0).color(COLOR_TEXT_MUTED));
                    for filter in &chain.filters {
                        ui.label(
                            RichText::new(format!("{:+.1} dB", filter.gain))
                                .size(11.0)
                                .color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();

                    ui.label(RichText::new("Q").strong().size(11.0).color(COLOR_TEXT_MUTED));
                    for filter in &chain.filters {
                        ui.label(
                            RichText::new(format!("{:.2}", filter.q)).size(11.0).color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();
                });
            });
        });
}
