use crate::FreqValue;
use crate::biquad::{FC_MIN, FilterBounds, FilterDesign, FilterType, max_safe_fc};
use crate::chain::FilterChain;
use crate::optimizer::{MeasuredDiff, OptimizerConfig, OptimizerProgress, OptimizerUpdate};
use crate::spectrum::average_spectra;

pub struct DirectFitOptimizer {
    sample_rate: f32,
    config: OptimizerConfig,
    collected_room_curves: Vec<Vec<FreqValue>>,
    collected_weights: Vec<Vec<f32>>,
    current_chain: FilterChain,
    best_chain: Option<FilterChain>,
    best_score: Option<f32>,
    iteration: usize,
}

impl DirectFitOptimizer {
    pub fn new(
        sample_rate: f32,
        config: OptimizerConfig,
        initial_chain: Option<FilterChain>,
    ) -> Self {
        let current =
            initial_chain.map_or_else(FilterChain::flat, |c| c.with_sample_rate(sample_rate));
        Self {
            sample_rate,
            config,
            collected_room_curves: Vec::new(),
            collected_weights: Vec::new(),
            current_chain: current,
            best_chain: None,
            best_score: None,
            iteration: 0,
        }
    }

    pub const fn current_chain(&self) -> &FilterChain {
        &self.current_chain
    }

    pub const fn best_chain(&self) -> Option<&FilterChain> {
        self.best_chain.as_ref()
    }

    pub fn progress(&self) -> OptimizerProgress {
        OptimizerProgress {
            generation: self.iteration.max(1),
            candidate_index: 1,
            candidates_total: 1,
            measurements: self.collected_room_curves.len(),
            measurements_needed: self.config.calibration_frames.max(1),
        }
    }

    pub fn supply_measurement(
        &mut self,
        measured: &MeasuredDiff,
        signal_rms: f32,
    ) -> OptimizerUpdate {
        if signal_rms <= self.config.silence_rms_threshold || !measured.score.is_finite() {
            return OptimizerUpdate { next_chain: None, new_best: None, progress: self.progress() };
        }

        // Recover the bare uncompensated room response relative to target by removing the
        // currently active filter chain's analytical transfer function.
        let bare_room: Vec<FreqValue> = measured
            .diff
            .iter()
            .map(|fv| FreqValue {
                freq: fv.freq,
                magnitude: fv.magnitude - self.current_chain.get_response_at_f(fv.freq),
            })
            .collect();

        self.collected_room_curves.push(bare_room);
        self.collected_weights.push(measured.weights.clone());

        let needed = self.config.calibration_frames.max(1);
        if self.collected_room_curves.len() < needed {
            return OptimizerUpdate { next_chain: None, new_best: None, progress: self.progress() };
        }

        let avg_room = average_spectra(&self.collected_room_curves);
        let avg_weights = average_weights(&self.collected_weights, avg_room.len());
        self.collected_room_curves.clear();
        self.collected_weights.clear();

        let fitted = fit_parametric_chain(
            &avg_room,
            &avg_weights,
            self.sample_rate,
            self.config.filters_per_chain,
            self.config.bounds,
        );

        let predicted_residual = residual_curve(&avg_room, &fitted, &avg_weights);
        let predicted_score = weighted_mse(&predicted_residual, &avg_weights);

        self.iteration += 1;
        let chain_changed = self.best_score.is_none_or(|prev| predicted_score <= prev + 0.05);
        if chain_changed {
            self.current_chain = fitted.clone();
            self.best_chain = Some(fitted.clone());
            self.best_score = Some(predicted_score);
        }

        let report_chain = self.best_chain.clone().unwrap_or(fitted);
        let report_score =
            if self.iteration == 1 { measured.score.min(predicted_score) } else { measured.score };

        OptimizerUpdate {
            next_chain: if chain_changed { Some(report_chain.clone()) } else { None },
            new_best: Some((report_chain, report_score, measured.diff.clone(), self.iteration)),
            progress: self.progress(),
        }
    }
}

fn average_weights(weight_sets: &[Vec<f32>], len: usize) -> Vec<f32> {
    if weight_sets.is_empty() || len == 0 {
        return vec![1.0; len];
    }
    let inv = 1.0 / weight_sets.len() as f32;
    (0..len)
        .map(|i| weight_sets.iter().filter_map(|ws| ws.get(i).copied()).sum::<f32>() * inv)
        .collect()
}

fn residual_curve(room: &[FreqValue], chain: &FilterChain, weights: &[f32]) -> Vec<FreqValue> {
    let raw: Vec<FreqValue> = room
        .iter()
        .map(|fv| FreqValue {
            freq: fv.freq,
            magnitude: fv.magnitude + chain.get_response_at_f(fv.freq),
        })
        .collect();

    let mut w_sum = 0.0_f32;
    let mut w_mean = 0.0_f32;
    for (v, &w) in raw.iter().zip(weights.iter()) {
        w_mean += v.magnitude * w;
        w_sum += w;
    }
    let mean = if w_sum > 0.0 { w_mean / w_sum } else { 0.0 };

    raw.into_iter().map(|v| FreqValue { freq: v.freq, magnitude: v.magnitude - mean }).collect()
}

fn weighted_mse(residual: &[FreqValue], weights: &[f32]) -> f32 {
    let mut num = 0.0_f32;
    let mut den = 0.0_f32;
    for (v, &w) in residual.iter().zip(weights.iter()) {
        num += v.magnitude * v.magnitude * w;
        den += w;
    }
    if den > 0.0 { num / den } else { 0.0 }
}

fn eval_filters_mse(room: &[FreqValue], filters: &[FilterDesign], weights: &[f32]) -> f32 {
    let len = room.len().min(weights.len());
    if len == 0 {
        return 0.0;
    }

    let mut w_sum = 0.0_f32;
    let mut w_mean = 0.0_f32;
    let mut vals = Vec::with_capacity(len);
    for (fv, &w) in room.iter().zip(weights.iter()).take(len) {
        let mut resp = 0.0_f32;
        for f in filters {
            resp += f.get_response_at_f(fv.freq);
        }
        let val = fv.magnitude + resp;
        vals.push(val);
        w_mean += val * w;
        w_sum += w;
    }
    let mean = if w_sum > 0.0 { w_mean / w_sum } else { 0.0 };

    let mut num = 0.0_f32;
    for (v, &w) in vals.iter().zip(weights.iter().take(len)) {
        let d = v - mean;
        num += d * d * w;
    }
    if w_sum > 0.0 { num / w_sum } else { 0.0 }
}

#[derive(Clone, Copy)]
struct FitContext<'a> {
    room_curve: &'a [FreqValue],
    weights: &'a [f32],
    sample_rate: f32,
    fc_max: f32,
    gain_lo: f32,
    gain_hi: f32,
    q_lo: f32,
    q_hi: f32,
    allow_shelves: bool,
}

pub fn fit_parametric_chain(
    room_curve: &[FreqValue],
    weights: &[f32],
    sample_rate: f32,
    num_filters: usize,
    bounds: FilterBounds,
) -> FilterChain {
    if room_curve.is_empty() || num_filters == 0 {
        return FilterChain::flat();
    }

    let q_lo = bounds.q_min.max(0.2);
    let ctx = FitContext {
        room_curve,
        weights,
        sample_rate,
        fc_max: max_safe_fc(sample_rate),
        gain_lo: bounds.gain_min.min(bounds.gain_max),
        gain_hi: bounds.gain_max.max(bounds.gain_min),
        q_lo,
        q_hi: bounds.q_max.max(q_lo + 0.01),
        allow_shelves: bounds.allow_shelves,
    };

    let mut filters: Vec<FilterDesign> = Vec::with_capacity(num_filters);
    greedy_place_filters(ctx, num_filters, &mut filters);
    refine_filters_coordinate_descent(ctx, &mut filters);

    FilterChain::new_from_filters(filters)
}

fn greedy_place_filters(ctx: FitContext<'_>, num_filters: usize, filters: &mut Vec<FilterDesign>) {
    for _ in 0..num_filters {
        let current_mse = eval_filters_mse(ctx.room_curve, filters, ctx.weights);
        let cur_chain = FilterChain::new_from_filters(filters.clone());
        let residual = residual_curve(ctx.room_curve, &cur_chain, ctx.weights);

        let mut best = best_bell_candidate(ctx, &residual, filters);
        if ctx.allow_shelves {
            let shelf = best_shelf_candidate(ctx, filters);
            if let Some((cand, mse)) = shelf
                && best.is_none_or(|(_, b)| mse < b)
            {
                best = Some((cand, mse));
            }
        }

        if let Some((cand, mse)) = best
            && mse + 1e-4 < current_mse
        {
            filters.push(cand);
        } else {
            break;
        }
    }
}

fn best_bell_candidate(
    ctx: FitContext<'_>,
    residual: &[FreqValue],
    filters: &mut Vec<FilterDesign>,
) -> Option<(FilterDesign, f32)> {
    let mut ranked: Vec<usize> = (0..residual.len()).collect();
    ranked.sort_by(|&a, &b| {
        let sa =
            candidate_salience(residual[a].magnitude, ctx.weights[a], ctx.gain_lo, ctx.gain_hi);
        let sb =
            candidate_salience(residual[b].magnitude, ctx.weights[b], ctx.gain_lo, ctx.gain_hi);
        sb.total_cmp(&sa)
    });

    let mut best: Option<(FilterDesign, f32)> = None;
    for &idx in ranked.iter().take(12) {
        let freq = residual[idx].freq.clamp(FC_MIN as f32, ctx.fc_max);
        let gain = (-residual[idx].magnitude).clamp(ctx.gain_lo, ctx.gain_hi);
        if gain.abs() < 0.15 {
            continue;
        }
        for q_frac in [0.15_f32, 0.4, 0.7] {
            let q = ctx.q_lo * (ctx.q_hi / ctx.q_lo).powf(q_frac);
            let cand = FilterDesign::new(q, freq, gain, ctx.sample_rate, FilterType::Bell);
            try_push_candidate(ctx, cand, filters, &mut best);
        }
    }
    best
}

fn best_shelf_candidate(
    ctx: FitContext<'_>,
    filters: &mut Vec<FilterDesign>,
) -> Option<(FilterDesign, f32)> {
    let mut best: Option<(FilterDesign, f32)> = None;
    for (ftype, shelf_freqs) in [
        (FilterType::LowShelf, [60.0_f32, 120.0, 220.0]),
        (FilterType::HighShelf, [3000.0_f32, 6000.0, 10000.0]),
    ] {
        for freq in shelf_freqs {
            let freq = freq.clamp(FC_MIN as f32, ctx.fc_max);
            for gain in [ctx.gain_lo * 0.6, ctx.gain_lo * 0.3, ctx.gain_hi * 0.5] {
                if gain.abs() < 0.2 {
                    continue;
                }
                let cand = FilterDesign::new(0.71, freq, gain, ctx.sample_rate, ftype);
                try_push_candidate(ctx, cand, filters, &mut best);
            }
        }
    }
    best
}

fn try_push_candidate(
    ctx: FitContext<'_>,
    cand: FilterDesign,
    filters: &mut Vec<FilterDesign>,
    best: &mut Option<(FilterDesign, f32)>,
) {
    if !cand.is_allowed_in_set(filters) {
        return;
    }
    filters.push(cand);
    let mse = eval_filters_mse(ctx.room_curve, filters, ctx.weights);
    filters.pop();
    if best.is_none_or(|(_, best_m)| mse < best_m) {
        *best = Some((cand, mse));
    }
}

fn refine_filters_coordinate_descent(ctx: FitContext<'_>, filters: &mut [FilterDesign]) {
    let schedules = [(0.18_f32, 1.5_f32, 0.25_f32), (0.07, 0.6, 0.12), (0.025, 0.2, 0.05)];
    let mut best_mse = eval_filters_mse(ctx.room_curve, filters, ctx.weights);

    for (fc_step, gain_step, q_step) in schedules {
        for _ in 0..2 {
            for i in 0..filters.len() {
                refine_single_filter(ctx, filters, i, fc_step, gain_step, q_step, &mut best_mse);
            }
        }
    }
}

fn refine_single_filter(
    ctx: FitContext<'_>,
    filters: &mut [FilterDesign],
    i: usize,
    fc_step: f32,
    gain_step: f32,
    q_step: f32,
    best_mse: &mut f32,
) {
    let others: Vec<FilterDesign> =
        filters.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &f)| f).collect();
    let ftype = filters[i].filter_type;
    let q_min_i = if matches!(ftype, FilterType::Bell) { ctx.q_lo } else { 0.4 };
    let q_max_i = if matches!(ftype, FilterType::Bell) { ctx.q_hi } else { 1.5 };

    for mult in [2.0_f32.powf(-fc_step), 2.0_f32.powf(fc_step)] {
        let next_fc = (filters[i].freq * mult).clamp(FC_MIN as f32, ctx.fc_max);
        let cand =
            FilterDesign::new(filters[i].q, next_fc, filters[i].gain, ctx.sample_rate, ftype);
        try_replace_filter(ctx, filters, i, cand, Some(&others), best_mse);
    }

    for delta in [-gain_step, gain_step] {
        let next_gain = (filters[i].gain + delta).clamp(ctx.gain_lo, ctx.gain_hi);
        let cand =
            FilterDesign::new(filters[i].q, filters[i].freq, next_gain, ctx.sample_rate, ftype);
        try_replace_filter(ctx, filters, i, cand, None, best_mse);
    }

    for mult in [2.0_f32.powf(-q_step), 2.0_f32.powf(q_step)] {
        let next_q = (filters[i].q * mult).clamp(q_min_i, q_max_i);
        let cand =
            FilterDesign::new(next_q, filters[i].freq, filters[i].gain, ctx.sample_rate, ftype);
        try_replace_filter(ctx, filters, i, cand, Some(&others), best_mse);
    }
}

fn try_replace_filter(
    ctx: FitContext<'_>,
    filters: &mut [FilterDesign],
    i: usize,
    cand: FilterDesign,
    others: Option<&[FilterDesign]>,
    best_mse: &mut f32,
) {
    if let Some(set) = others
        && !cand.is_allowed_in_set(set)
    {
        return;
    }
    let prev = filters[i];
    filters[i] = cand;
    let mse = eval_filters_mse(ctx.room_curve, filters, ctx.weights);
    if mse < *best_mse {
        *best_mse = mse;
    } else {
        filters[i] = prev;
    }
}

fn candidate_salience(residual_db: f32, weight: f32, gain_lo: f32, gain_hi: f32) -> f32 {
    let desired_gain = -residual_db;
    let achievable = desired_gain.clamp(gain_lo, gain_hi);
    achievable.abs() * weight
}
