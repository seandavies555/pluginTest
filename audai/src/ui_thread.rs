use crate::AudaiParams;
use nih_plug::prelude::*;
use nih_plug_egui::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2,
};
use nih_plug_egui::resizable_window::ResizableWindow;
use nih_plug_egui::{create_egui_editor, widgets};
use parking_lot::Mutex;
use rust_dsp::FreqValue;
use rust_dsp::filter::chain::FilterChain;
use rust_dsp::filter::design::FilterDesign;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

const MIN_WIDTH: f32 = 800.0;
const MIN_HEIGHT: f32 = 560.0;
const MAX_HISTORY_POINTS: usize = 200;

const MIN_FREQ: f32 = 20.0;
const MAX_FREQ: f32 = 20000.0;
const MIN_DB: f32 = -20.0;
const MAX_DB: f32 = 10.0;

const COLOR_BG: Color32 = Color32::from_rgb(20, 21, 24);
const COLOR_PANEL: Color32 = Color32::from_rgb(28, 30, 35);
const COLOR_PLOT_BG: Color32 = Color32::from_rgb(24, 26, 32);
const COLOR_BORDER: Color32 = Color32::from_rgb(48, 54, 61);
const COLOR_GRID: Color32 = Color32::from_rgb(37, 41, 50);
const COLOR_TEXT_MUTED: Color32 = Color32::from_rgb(139, 148, 158);
const COLOR_TEXT: Color32 = Color32::from_rgb(230, 232, 236);
const COLOR_GREEN: Color32 = Color32::from_rgb(34, 211, 138);
const COLOR_RED: Color32 = Color32::from_rgb(248, 81, 73);
const COLOR_BLUE: Color32 = Color32::from_rgb(56, 189, 248);
const COLOR_AMBER: Color32 = Color32::from_rgb(245, 158, 11);

#[derive(Debug, Clone)]
pub enum UiCmd {
    Reset,
    Stf {
        data: Vec<FreqValue>,
    },
    BestChain {
        chain: FilterChain,
        score: f32,
        diff: Vec<FreqValue>,
        generation: usize,
    },
    Progress {
        generation: usize,
        chain_index: usize,
        chains_per_generation: usize,
        score_count: usize,
        scores_needed: usize,
    },
}

#[derive(Default)]
struct TraceVisibility {
    current: bool,
    best: bool,
    diff: bool,
}

#[derive(Default)]
struct UiState {
    stf_points: Vec<FreqValue>,
    best_chain_points: Vec<FreqValue>,
    diff_points: Vec<FreqValue>,
    best_filters: Vec<FilterDesign>,
    best_score: Option<f32>,
    fitness_history: Vec<(usize, f32)>,
    progress: Option<ProgressSnapshot>,
    traces: TraceVisibility,
    show_settings: bool,
    show_history: bool,
}

#[derive(Clone, Copy)]
struct ProgressSnapshot {
    generation: usize,
    chain_index: usize,
    chains_per_generation: usize,
    score_count: usize,
    scores_needed: usize,
}

impl UiState {
    fn new() -> Self {
        Self {
            traces: TraceVisibility { current: true, best: true, diff: true },
            show_settings: false,
            show_history: false,
            ..Self::default()
        }
    }

    fn drain_messages(&mut self, ui_receiver: &Arc<Mutex<Option<mpsc::Receiver<UiCmd>>>>) {
        let Some(mut lock) = ui_receiver.try_lock_for(Duration::from_millis(5)) else {
            return;
        };
        let Some(ref mut receiver) = *lock else {
            return;
        };

        while let Ok(cmd) = receiver.try_recv() {
            match cmd {
                UiCmd::Reset => {
                    self.stf_points.clear();
                    self.best_chain_points.clear();
                    self.diff_points.clear();
                    self.best_filters.clear();
                    self.best_score = None;
                    self.fitness_history.clear();
                }
                UiCmd::Stf { data } => {
                    self.stf_points = data;
                }
                UiCmd::Progress {
                    generation,
                    chain_index,
                    chains_per_generation,
                    score_count,
                    scores_needed,
                } => {
                    self.progress = Some(ProgressSnapshot {
                        generation,
                        chain_index,
                        chains_per_generation,
                        score_count,
                        scores_needed,
                    });
                }
                UiCmd::BestChain { chain, score, diff, generation } => {
                    self.best_chain_points = chain.get_transfer_function(20, 20000, 48);
                    self.diff_points = diff;
                    self.best_score = Some(score);
                    let mut sorted = chain.filters;
                    sorted.sort_by(|a, b| a.freq.total_cmp(&b.freq));
                    self.best_filters = sorted;
                    self.fitness_history.push((generation, score));
                    if self.fitness_history.len() > MAX_HISTORY_POINTS {
                        let excess = self.fitness_history.len() - MAX_HISTORY_POINTS;
                        self.fitness_history.drain(..excess);
                    }
                }
            }
        }
    }
}

pub(crate) fn create_editor(
    ui_receiver: Arc<Mutex<Option<mpsc::Receiver<UiCmd>>>>,
    params: Arc<AudaiParams>,
    settings_changed: Arc<AtomicBool>,
) -> Option<Box<dyn Editor>> {
    let egui_state = params.editor_state.clone();

    create_egui_editor(
        params.editor_state.clone(),
        UiState::new(),
        |egui_ctx, _state| {
            configure_theme(egui_ctx);
        },
        move |egui_ctx, setter, state| {
            state.drain_messages(&ui_receiver);
            egui_ctx.request_repaint_after(Duration::from_millis(33));

            ResizableWindow::new("audai-window").min_size(Vec2::new(MIN_WIDTH, MIN_HEIGHT)).show(
                egui_ctx,
                egui_state.as_ref(),
                |ui| {
                    draw_top_bar(ui, setter, &params, &settings_changed, state);

                    ui.add_space(4.0);
                    draw_filter_table(ui, state);
                    ui.add_space(6.0);

                    if state.show_settings {
                        egui::SidePanel::right("ga-settings-panel")
                            .resizable(false)
                            .exact_width(250.0)
                            .frame(
                                egui::Frame::new()
                                    .fill(COLOR_PANEL)
                                    .inner_margin(10.0)
                                    .stroke(Stroke::new(1.0_f32, COLOR_BORDER)),
                            )
                            .show_inside(ui, |ui| {
                                draw_settings_panel(ui, setter, &params);
                            });
                    }

                    if state.show_history {
                        egui::TopBottomPanel::bottom("fitness-history-panel")
                            .resizable(false)
                            .exact_height(110.0)
                            .frame(
                                egui::Frame::new()
                                    .fill(COLOR_PANEL)
                                    .inner_margin(8.0)
                                    .stroke(Stroke::new(1.0_f32, COLOR_BORDER)),
                            )
                            .show_inside(ui, |ui| {
                                draw_fitness_history(ui, state);
                            });
                    }

                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(COLOR_BG).inner_margin(4.0))
                        .show_inside(ui, |ui| {
                            draw_spectrum_graph(ui, state);
                        });
                },
            );
        },
    )
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = COLOR_BG;
    visuals.panel_fill = COLOR_BG;
    visuals.extreme_bg_color = COLOR_PLOT_BG;
    visuals.widgets.noninteractive.bg_fill = COLOR_PANEL;
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(35, 39, 48);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 49, 60);
    visuals.widgets.active.bg_fill = Color32::from_rgb(56, 63, 76);
    visuals.selection.bg_fill = Color32::from_rgb(29, 78, 216);
    ctx.set_visuals(visuals);
}

fn toggle_bool_param(setter: &ParamSetter, param: &BoolParam) {
    let next = !param.value();
    setter.begin_set_parameter(param);
    setter.set_parameter(param, next);
    setter.end_set_parameter(param);
}

fn draw_top_bar(
    ui: &mut egui::Ui,
    setter: &ParamSetter,
    params: &AudaiParams,
    settings_changed: &Arc<AtomicBool>,
    state: &mut UiState,
) {
    egui::Frame::new()
        .fill(COLOR_PANEL)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("AUDAI").strong().size(14.0).color(COLOR_TEXT));
                ui.add_space(6.0);

                let bypassed = params.bypass.value();
                let paused = params.paused.value();
                let (status_label, status_color) = if bypassed {
                    ("● Bypassed", COLOR_RED)
                } else if paused {
                    ("● Paused (Best Applied)", COLOR_AMBER)
                } else {
                    ("● Evolving", COLOR_GREEN)
                };
                ui.label(egui::RichText::new(status_label).size(12.0).color(status_color));

                if let Some(p) = state.progress {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Gen {} · Chain {}/{} ({}/{})",
                            p.generation,
                            p.chain_index,
                            p.chains_per_generation,
                            p.score_count,
                            p.scores_needed
                        ))
                        .size(11.0)
                        .color(COLOR_TEXT_MUTED),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings_btn = egui::Button::new("Settings").selected(state.show_settings);
                    if ui.add(settings_btn).clicked() {
                        state.show_settings = !state.show_settings;
                    }

                    let history_btn = egui::Button::new("History").selected(state.show_history);
                    if ui.add(history_btn).clicked() {
                        state.show_history = !state.show_history;
                    }

                    if ui
                        .button("Reset")
                        .on_hover_text("Restart evolution with a new random population")
                        .clicked()
                    {
                        settings_changed.store(true, Ordering::Release);
                    }

                    let pause_btn = egui::Button::new("Pause Evolution").fill(if paused {
                        Color32::from_rgb(180, 83, 9)
                    } else {
                        Color32::from_rgb(35, 39, 48)
                    });
                    if ui.add(pause_btn).clicked() {
                        toggle_bool_param(setter, &params.paused);
                    }

                    let bypass_btn = egui::Button::new("Bypass").fill(if bypassed {
                        Color32::from_rgb(185, 28, 28)
                    } else {
                        Color32::from_rgb(35, 39, 48)
                    });
                    if ui.add(bypass_btn).clicked() {
                        toggle_bool_param(setter, &params.bypass);
                    }
                });
            });
        });
}

fn draw_filter_table(ui: &mut egui::Ui, state: &UiState) {
    egui::Frame::new()
        .fill(COLOR_PANEL)
        .corner_radius(CornerRadius::same(4))
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            if state.best_filters.is_empty() {
                ui.label(
                    egui::RichText::new("Waiting for first generation to complete...")
                        .italics()
                        .size(11.0)
                        .color(COLOR_TEXT_MUTED),
                );
                return;
            }

            egui::ScrollArea::horizontal().show(ui, |ui| {
                egui::Grid::new("best-filters-grid").spacing([14.0, 2.0]).show(ui, |ui| {
                    let score_text = state.best_score.map_or_else(
                        || "Best".to_owned(),
                        |s| format!("{:.2} dB RMS", s.max(0.0).sqrt()),
                    );
                    ui.label(egui::RichText::new(score_text).strong().size(11.0).color(COLOR_RED));
                    for (idx, filter) in state.best_filters.iter().enumerate() {
                        ui.label(
                            egui::RichText::new(format!("F{} ({:?})", idx + 1, filter.filter_type))
                                .strong()
                                .size(11.0)
                                .color(Color32::from_rgb(249, 130, 108)),
                        );
                    }
                    ui.end_row();

                    ui.label(egui::RichText::new("fc").strong().size(11.0).color(COLOR_TEXT_MUTED));
                    for filter in &state.best_filters {
                        ui.label(
                            egui::RichText::new(format!("{:.0} Hz", filter.freq))
                                .size(11.0)
                                .color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();

                    ui.label(
                        egui::RichText::new("Gain").strong().size(11.0).color(COLOR_TEXT_MUTED),
                    );
                    for filter in &state.best_filters {
                        ui.label(
                            egui::RichText::new(format!("{:+.1} dB", filter.gain))
                                .size(11.0)
                                .color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();

                    ui.label(egui::RichText::new("Q").strong().size(11.0).color(COLOR_TEXT_MUTED));
                    for filter in &state.best_filters {
                        ui.label(
                            egui::RichText::new(format!("{:.2}", filter.q))
                                .size(11.0)
                                .color(COLOR_TEXT),
                        );
                    }
                    ui.end_row();
                });
            });
        });
}

fn draw_settings_panel(ui: &mut egui::Ui, setter: &ParamSetter, params: &AudaiParams) {
    ui.label(egui::RichText::new("GA SETTINGS").strong().size(12.0).color(COLOR_TEXT));
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new("Changing parameters resets evolution and syncs with DAW automation.")
            .size(10.5)
            .color(COLOR_AMBER),
    );
    ui.add_space(8.0);

    egui::ScrollArea::vertical().show(ui, |ui| {
        param_row(ui, "Chains / Generation", &params.chains_per_generation, setter);
        param_row(ui, "Filters / Chain", &params.filters_per_chain, setter);
        param_row(ui, "Scores Needed", &params.scores_needed, setter);
        param_row(ui, "Signal Silence Threshold", &params.score_threshold, setter);
        param_row(ui, "Promotion Rate", &params.promotion_percentage, setter);
        param_row(ui, "Random Injection", &params.random_percentage, setter);
        param_row(ui, "Max Placement Attempts", &params.max_attempts, setter);
    });
}

fn param_row<P: Param>(ui: &mut egui::Ui, label: &str, param: &P, setter: &ParamSetter) {
    ui.label(egui::RichText::new(label).size(11.0).color(COLOR_TEXT));
    ui.add(widgets::ParamSlider::for_param(param, setter).with_width(220.0));
    ui.add_space(6.0);
}

struct SpectrumPlotTransform {
    plot_rect: Rect,
    log_min: f32,
    log_max: f32,
}

impl SpectrumPlotTransform {
    fn new(plot_rect: Rect) -> Self {
        Self { plot_rect, log_min: MIN_FREQ.log10(), log_max: MAX_FREQ.log10() }
    }

    fn freq_to_x(&self, freq: f32) -> f32 {
        let lf = freq.clamp(MIN_FREQ, MAX_FREQ).log10();
        self.plot_rect.left()
            + ((lf - self.log_min) / (self.log_max - self.log_min)) * self.plot_rect.width()
    }

    fn x_to_freq(&self, x: f32) -> f32 {
        let norm = ((x - self.plot_rect.left()) / self.plot_rect.width()).clamp(0.0, 1.0);
        10.0_f32.powf(self.log_min + norm * (self.log_max - self.log_min))
    }

    fn db_to_y(&self, db: f32) -> f32 {
        let clamped = db.clamp(MIN_DB, MAX_DB);
        self.plot_rect.bottom() - ((clamped - MIN_DB) / (MAX_DB - MIN_DB)) * self.plot_rect.height()
    }

    fn y_to_db(&self, y: f32) -> f32 {
        let norm = ((self.plot_rect.bottom() - y) / self.plot_rect.height()).clamp(0.0, 1.0);
        MIN_DB + norm * (MAX_DB - MIN_DB)
    }
}

fn draw_spectrum_graph(ui: &mut egui::Ui, state: &mut UiState) {
    // Interactive legend toggles along the top of the plot
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Frequency Response").strong().size(11.5).color(COLOR_TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            legend_toggle(ui, "Measured Diff", COLOR_BLUE, &mut state.traces.diff);
            legend_toggle(ui, "Best Filters", COLOR_RED, &mut state.traces.best);
            legend_toggle(ui, "Current Filters", COLOR_GREEN, &mut state.traces.current);
        });
    });

    let avail = ui.available_size();
    let (rect, response) =
        ui.allocate_exact_size(avail.max(Vec2::new(200.0, 160.0)), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), COLOR_PLOT_BG);

    let plot_rect = Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top() + 14.0),
        pos2(rect.right() - 18.0, rect.bottom() - 32.0),
    );
    if plot_rect.width() <= 10.0 || plot_rect.height() <= 10.0 {
        return;
    }

    let xform = SpectrumPlotTransform::new(plot_rect);
    draw_spectrum_grid(&painter, rect, &xform);

    let plot_painter = painter.with_clip_rect(plot_rect);
    draw_spectrum_traces(&plot_painter, state, &xform);

    if let Some(pointer) = response.hover_pos()
        && plot_rect.contains(pointer)
    {
        draw_spectrum_hover(&painter, &plot_painter, state, &xform, pointer);
    }
}

fn draw_spectrum_grid(painter: &egui::Painter, outer_rect: Rect, xform: &SpectrumPlotTransform) {
    let plot_rect = xform.plot_rect;

    let freqs = [32.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
    for freq in freqs {
        let x = xform.freq_to_x(freq);
        painter.line_segment(
            [pos2(x, plot_rect.top()), pos2(x, plot_rect.bottom())],
            Stroke::new(1.0_f32, COLOR_GRID),
        );
        let label = if freq >= 1000.0 {
            format!("{}k", (freq / 1000.0) as u32)
        } else {
            format!("{}", freq as u32)
        };
        painter.text(
            pos2(x, plot_rect.bottom() + 4.0),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(10.0),
            COLOR_TEXT_MUTED,
        );
    }

    for db in [-20, -15, -10, -5, 0, 5, 10] {
        let y = xform.db_to_y(db as f32);
        let stroke = if db == 0 {
            Stroke::new(1.0_f32, Color32::from_rgb(72, 79, 88))
        } else {
            Stroke::new(1.0_f32, COLOR_GRID)
        };
        painter.line_segment([pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)], stroke);
        painter.text(
            pos2(plot_rect.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{db}dB"),
            FontId::proportional(10.0),
            if db == 0 { COLOR_TEXT } else { COLOR_TEXT_MUTED },
        );
    }

    painter.rect_stroke(
        plot_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0_f32, COLOR_BORDER),
        egui::StrokeKind::Inside,
    );
    painter.text(
        pos2(plot_rect.center().x, outer_rect.bottom() - 4.0),
        Align2::CENTER_BOTTOM,
        "Frequency (Hz)",
        FontId::proportional(10.5),
        COLOR_TEXT_MUTED,
    );
}

fn draw_spectrum_traces(
    plot_painter: &egui::Painter,
    state: &UiState,
    xform: &SpectrumPlotTransform,
) {
    let freq_to_x = |f| xform.freq_to_x(f);
    let db_to_y = |db| xform.db_to_y(db);

    if state.traces.diff {
        draw_polyline(plot_painter, &state.diff_points, COLOR_BLUE, 1.8, &freq_to_x, &db_to_y);
    }
    if state.traces.best {
        draw_polyline(plot_painter, &state.best_chain_points, COLOR_RED, 2.0, &freq_to_x, &db_to_y);
        for (idx, f) in state.best_filters.iter().enumerate() {
            let p = pos2(xform.freq_to_x(f.freq), xform.db_to_y(f.gain));
            plot_painter.circle_filled(p, 4.0, COLOR_RED);
            plot_painter.circle_stroke(p, 4.0, Stroke::new(1.2_f32, COLOR_BG));
            plot_painter.text(
                pos2(p.x, p.y - 7.0),
                Align2::CENTER_BOTTOM,
                format!("F{}", idx + 1),
                FontId::proportional(9.5),
                Color32::from_rgb(249, 130, 108),
            );
        }
    }
    if state.traces.current {
        draw_polyline(plot_painter, &state.stf_points, COLOR_GREEN, 2.0, &freq_to_x, &db_to_y);
    }
}

fn draw_spectrum_hover(
    painter: &egui::Painter,
    plot_painter: &egui::Painter,
    state: &UiState,
    xform: &SpectrumPlotTransform,
    cursor: Pos2,
) {
    let plot_rect = xform.plot_rect;
    let hair = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(201, 209, 217, 90));
    plot_painter
        .line_segment([pos2(cursor.x, plot_rect.top()), pos2(cursor.x, plot_rect.bottom())], hair);
    plot_painter
        .line_segment([pos2(plot_rect.left(), cursor.y), pos2(plot_rect.right(), cursor.y)], hair);

    let freq = xform.x_to_freq(cursor.x);
    let db = xform.y_to_db(cursor.y);
    let freq_str =
        if freq >= 1000.0 { format!("{:.2} kHz", freq / 1000.0) } else { format!("{freq:.0} Hz") };

    let mut readout = format!("{freq_str}  |  {db:+.1} dB");
    if state.traces.current
        && let Some(v) = interpolate_db(&state.stf_points, freq)
    {
        let _ = write!(readout, "  |  Cur {v:+.1}dB");
    }
    if state.traces.best
        && let Some(v) = interpolate_db(&state.best_chain_points, freq)
    {
        let _ = write!(readout, "  |  Best {v:+.1}dB");
    }
    if state.traces.diff
        && let Some(v) = interpolate_db(&state.diff_points, freq)
    {
        let _ = write!(readout, "  |  Diff {v:+.1}dB");
    }

    let badge_pos = pos2(plot_rect.left() + 8.0, plot_rect.top() + 8.0);
    let galley = painter.layout_no_wrap(readout, FontId::proportional(11.0), COLOR_TEXT);
    let badge_rect = Rect::from_min_size(badge_pos, galley.size() + Vec2::new(12.0, 6.0));
    painter.rect_filled(
        badge_rect,
        CornerRadius::same(3),
        Color32::from_rgba_unmultiplied(20, 21, 24, 225),
    );
    painter.rect_stroke(
        badge_rect,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, COLOR_BORDER),
        egui::StrokeKind::Inside,
    );
    painter.galley(badge_pos + Vec2::new(6.0, 3.0), galley, COLOR_TEXT);
}

fn legend_toggle(ui: &mut egui::Ui, label: &str, color: Color32, active: &mut bool) {
    let text_color = if *active { color } else { COLOR_TEXT_MUTED };
    let btn =
        egui::Button::new(egui::RichText::new(format!("■ {label}")).size(11.0).color(text_color))
            .fill(if *active { Color32::from_rgb(30, 34, 42) } else { COLOR_BG });
    if ui.add(btn).clicked() {
        *active = !*active;
    }
}

fn draw_polyline(
    painter: &egui::Painter,
    points: &[FreqValue],
    color: Color32,
    width: f32,
    freq_to_x: &impl Fn(f32) -> f32,
    db_to_y: &impl Fn(f32) -> f32,
) {
    if points.len() < 2 {
        return;
    }
    let screen_pts: Vec<Pos2> =
        points.iter().map(|fv| pos2(freq_to_x(fv.freq), db_to_y(fv.magnitude))).collect();
    painter.add(egui::Shape::line(screen_pts, Stroke::new(width, color)));
}

fn interpolate_db(points: &[FreqValue], freq: f32) -> Option<f32> {
    if points.len() < 2 {
        return None;
    }
    if freq < points.first()?.freq || freq > points.last()?.freq {
        return None;
    }
    let idx = points.partition_point(|p| p.freq <= freq);
    if idx == 0 {
        return Some(points[0].magnitude);
    }
    if idx >= points.len() {
        return Some(points[points.len() - 1].magnitude);
    }
    let p0 = points[idx - 1];
    let p1 = points[idx];
    let denom = p1.freq - p0.freq;
    if denom.abs() < f32::EPSILON {
        return Some(p0.magnitude);
    }
    let t = (freq - p0.freq) / denom;
    Some(p0.magnitude + t * (p1.magnitude - p0.magnitude))
}

fn draw_fitness_history(ui: &mut egui::Ui, state: &UiState) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Convergence (RMS Error vs Generation)")
                .strong()
                .size(11.0)
                .color(COLOR_TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let (Some(&(_, first)), Some(&(_, last))) =
                (state.fitness_history.first(), state.fitness_history.last())
            {
                let first_rms = first.max(0.0).sqrt();
                let last_rms = last.max(0.0).sqrt();
                if state.fitness_history.len() > 1 && first_rms > 0.0 {
                    let imp = ((first_rms - last_rms) / first_rms) * 100.0;
                    let color = if imp >= 0.0 { COLOR_GREEN } else { COLOR_RED };
                    ui.label(egui::RichText::new(format!("{:+.1}%", -imp)).size(11.0).color(color));
                }
                ui.label(
                    egui::RichText::new(format!("Latest: {last_rms:.2} dB"))
                        .size(11.0)
                        .color(COLOR_TEXT_MUTED),
                );
            }
        });
    });

    let avail = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(avail.max(Vec2::new(100.0, 50.0)), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(3), COLOR_PLOT_BG);

    if state.fitness_history.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Fitness history will plot after the first generation completes",
            FontId::proportional(11.0),
            COLOR_TEXT_MUTED,
        );
        return;
    }

    let rms_vals: Vec<f32> =
        state.fitness_history.iter().map(|&(_, s)| s.max(0.0).sqrt()).collect();
    let min_v = rms_vals.iter().copied().fold(f32::INFINITY, f32::min);
    let max_v = rms_vals.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let span = (max_v - min_v).max(0.1);

    let plot_rect = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 8.0),
        pos2(rect.right() - 10.0, rect.bottom() - 14.0),
    );
    if plot_rect.width() <= 10.0 || plot_rect.height() <= 10.0 {
        return;
    }

    for (idx, val) in [max_v, min_v].iter().enumerate() {
        let y = if idx == 0 { plot_rect.top() } else { plot_rect.bottom() };
        painter.line_segment(
            [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
            Stroke::new(1.0_f32, COLOR_GRID),
        );
        painter.text(
            pos2(plot_rect.left() - 4.0, y),
            Align2::RIGHT_CENTER,
            format!("{val:.1}dB"),
            FontId::proportional(9.5),
            COLOR_TEXT_MUTED,
        );
    }

    let n = rms_vals.len();
    let pts: Vec<Pos2> = rms_vals
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = if n == 1 {
                plot_rect.center().x
            } else {
                plot_rect.left() + (i as f32 / (n - 1) as f32) * plot_rect.width()
            };
            let y = plot_rect.top() + ((max_v - v) / span) * plot_rect.height();
            pos2(x, y)
        })
        .collect();

    if pts.len() >= 2 {
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.8_f32, COLOR_BLUE)));
    }
    for p in pts {
        painter.circle_filled(p, 2.5, Color32::from_rgb(125, 211, 252));
    }
}
