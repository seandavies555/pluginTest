use crate::{
    AudaiUiState, COLOR_BG, COLOR_BLUE, COLOR_BORDER, COLOR_GREEN, COLOR_GRID, COLOR_PLOT_BG,
    COLOR_PURPLE, COLOR_RED, COLOR_TEXT, COLOR_TEXT_MUTED, FilterChannelTab, TraceKind,
    TraceVisibility,
};
use audai_dsp::FreqValue;
use audai_dsp::chain::ChannelMode;
use audai_engine::config::EngineConfig;
use audai_engine::state::UiSnapshot;
use egui::{
    Align, Align2, Button, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect, RichText,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2,
};
use std::fmt::Write as _;

const MIN_FREQ: f32 = 20.0;
const MAX_FREQ: f32 = 20000.0;
const MIN_DB: f32 = -20.0;
const MAX_DB: f32 = 12.0;

struct PlotTransform {
    plot_rect: Rect,
    log_min: f32,
    log_max: f32,
}

impl PlotTransform {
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

pub fn draw(
    ui: &mut Ui,
    ui_state: &mut AudaiUiState,
    config: &EngineConfig,
    snapshot: &UiSnapshot,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Frequency Response").strong().size(11.5).color(COLOR_TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            legend_toggle(ui, "Target", COLOR_PURPLE, &mut ui_state.traces, TraceKind::Target);
            legend_toggle(ui, "Measured Diff", COLOR_BLUE, &mut ui_state.traces, TraceKind::Diff);
            legend_toggle(ui, "Best Filters", COLOR_RED, &mut ui_state.traces, TraceKind::Best);
            legend_toggle(
                ui,
                "Active Filters",
                COLOR_GREEN,
                &mut ui_state.traces,
                TraceKind::Current,
            );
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

    let xform = PlotTransform::new(plot_rect);
    draw_grid(&painter, rect, &xform);

    let plot_painter = painter.with_clip_rect(plot_rect);
    draw_traces(&plot_painter, ui_state, config, snapshot, &xform);

    if let Some(cursor) = response.hover_pos()
        && plot_rect.contains(cursor)
    {
        draw_hover(&painter, &plot_painter, ui_state, snapshot, &xform, cursor);
    }
}

fn draw_grid(painter: &Painter, outer_rect: Rect, xform: &PlotTransform) {
    let plot_rect = xform.plot_rect;
    for freq in [32.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0] {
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
        StrokeKind::Inside,
    );
    painter.text(
        pos2(plot_rect.center().x, outer_rect.bottom() - 4.0),
        Align2::CENTER_BOTTOM,
        "Frequency (Hz)",
        FontId::proportional(10.5),
        COLOR_TEXT_MUTED,
    );
}

fn draw_traces(
    plot_painter: &Painter,
    ui_state: &AudaiUiState,
    config: &EngineConfig,
    snapshot: &UiSnapshot,
    xform: &PlotTransform,
) {
    let dual = matches!(config.channel_mode, ChannelMode::DualMono);

    if ui_state.traces.is_visible(TraceKind::Target) {
        draw_polyline(plot_painter, &snapshot.target_curve, COLOR_PURPLE, 1.4, xform);
    }
    if ui_state.traces.is_visible(TraceKind::Diff) {
        draw_polyline(plot_painter, &snapshot.diff_left_curve, COLOR_BLUE, 1.8, xform);
        if dual {
            draw_polyline(
                plot_painter,
                &snapshot.diff_right_curve,
                Color32::from_rgba_unmultiplied(56, 189, 248, 130),
                1.4,
                xform,
            );
        }
    }
    if ui_state.traces.is_visible(TraceKind::Best) {
        draw_polyline(plot_painter, &snapshot.best_left_curve, COLOR_RED, 2.0, xform);
        if dual {
            draw_polyline(
                plot_painter,
                &snapshot.best_right_curve,
                Color32::from_rgba_unmultiplied(248, 81, 73, 140),
                1.6,
                xform,
            );
        }
        if let Some(best_chain) = &snapshot.best_chain {
            let active_ch = match ui_state.filter_tab {
                FilterChannelTab::Left => &best_chain.left,
                FilterChannelTab::Right => &best_chain.right,
            };
            for (idx, f) in active_ch.filters.iter().enumerate() {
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
    }
    if ui_state.traces.is_visible(TraceKind::Current) {
        draw_polyline(plot_painter, &snapshot.active_left_curve, COLOR_GREEN, 2.0, xform);
        if dual {
            draw_polyline(
                plot_painter,
                &snapshot.active_right_curve,
                Color32::from_rgba_unmultiplied(34, 211, 138, 135),
                1.5,
                xform,
            );
        }
    }
}

fn draw_hover(
    painter: &Painter,
    plot_painter: &Painter,
    ui_state: &AudaiUiState,
    snapshot: &UiSnapshot,
    xform: &PlotTransform,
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
    if ui_state.traces.is_visible(TraceKind::Current)
        && let Some(v) = interpolate_db(&snapshot.active_left_curve, freq)
    {
        let _ = write!(readout, "  |  Act {v:+.1}dB");
    }
    if ui_state.traces.is_visible(TraceKind::Best)
        && let Some(v) = interpolate_db(&snapshot.best_left_curve, freq)
    {
        let _ = write!(readout, "  |  Best {v:+.1}dB");
    }
    if ui_state.traces.is_visible(TraceKind::Diff)
        && let Some(v) = interpolate_db(&snapshot.diff_left_curve, freq)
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
        StrokeKind::Inside,
    );
    painter.galley(badge_pos + Vec2::new(6.0, 3.0), galley, COLOR_TEXT);
}

fn legend_toggle(
    ui: &mut Ui,
    label: &str,
    color: Color32,
    traces: &mut TraceVisibility,
    kind: TraceKind,
) {
    let active = traces.is_visible(kind);
    let text_color = if active { color } else { COLOR_TEXT_MUTED };
    let btn = Button::new(RichText::new(format!("■ {label}")).size(11.0).color(text_color))
        .fill(if active { Color32::from_rgb(30, 34, 42) } else { COLOR_BG });
    if ui.add(btn).clicked() {
        traces.toggle(kind);
    }
}

fn draw_polyline(
    painter: &Painter,
    points: &[FreqValue],
    color: Color32,
    width: f32,
    xform: &PlotTransform,
) {
    if points.len() < 2 {
        return;
    }
    let screen_pts: Vec<Pos2> = points
        .iter()
        .map(|fv| pos2(xform.freq_to_x(fv.freq), xform.db_to_y(fv.magnitude)))
        .collect();
    painter.add(Shape::line(screen_pts, Stroke::new(width, color)));
}

fn interpolate_db(points: &[FreqValue], freq: f32) -> Option<f32> {
    if points.len() < 2 || freq < points.first()?.freq || freq > points.last()?.freq {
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
