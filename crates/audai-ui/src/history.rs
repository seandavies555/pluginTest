use crate::{
    COLOR_BLUE, COLOR_GREEN, COLOR_GRID, COLOR_PLOT_BG, COLOR_RED, COLOR_TEXT, COLOR_TEXT_MUTED,
};
use audai_engine::state::UiSnapshot;
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, Ui, Vec2, pos2,
};

pub fn draw(ui: &mut Ui, snapshot: &UiSnapshot) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Convergence (RMS Error vs Iteration)")
                .strong()
                .size(11.0)
                .color(COLOR_TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let (Some(&(_, first)), Some(&(_, last))) =
                (snapshot.fitness_history.first(), snapshot.fitness_history.last())
            {
                let first_rms = first.max(0.0).sqrt();
                let last_rms = last.max(0.0).sqrt();
                if snapshot.fitness_history.len() > 1 && first_rms > 0.0 {
                    let imp = ((first_rms - last_rms) / first_rms) * 100.0;
                    let color = if imp >= 0.0 { COLOR_GREEN } else { COLOR_RED };
                    ui.label(RichText::new(format!("{:+.1}%", -imp)).size(11.0).color(color));
                }
                ui.label(
                    RichText::new(format!("Latest: {last_rms:.2} dB"))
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

    if snapshot.fitness_history.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Convergence history will plot after the first pass completes",
            FontId::proportional(11.0),
            COLOR_TEXT_MUTED,
        );
        return;
    }

    let rms_vals: Vec<f32> =
        snapshot.fitness_history.iter().map(|&(_, s)| s.max(0.0).sqrt()).collect();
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
        painter.add(Shape::line(pts.clone(), Stroke::new(1.8_f32, COLOR_BLUE)));
    }
    for p in pts {
        painter.circle_filled(p, 2.5, Color32::from_rgb(125, 211, 252));
    }
}
