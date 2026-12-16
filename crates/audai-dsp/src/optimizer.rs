use crate::FreqValue;
use crate::biquad::FilterBounds;
use crate::chain::FilterChain;
use crate::target::TargetCurve;
use serde::{Deserialize, Serialize};

pub mod direct_fit;
pub mod genetic;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OptimizerMode {
    #[default]
    FastCalibration,
    Genetic,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OptimizerConfig {
    pub mode: OptimizerMode,
    pub filters_per_chain: usize,
    pub bounds: FilterBounds,
    pub target: TargetCurve,
    pub silence_rms_threshold: f32,
    pub calibration_frames: usize,
    pub ga_chains_per_generation: usize,
    pub ga_scores_needed: usize,
    pub ga_promotion_percentage: f32,
    pub ga_random_percentage: f32,
    pub ga_max_attempts: usize,
}

impl Default for OptimizerConfig {
    fn default() -> Self {
        Self {
            mode: OptimizerMode::FastCalibration,
            filters_per_chain: 5,
            bounds: FilterBounds::default(),
            target: TargetCurve::default(),
            silence_rms_threshold: 0.0001,
            calibration_frames: 4,
            ga_chains_per_generation: 10,
            ga_scores_needed: 4,
            ga_promotion_percentage: 0.3,
            ga_random_percentage: 0.1,
            ga_max_attempts: 1000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeasuredDiff {
    pub diff: Vec<FreqValue>,
    pub weights: Vec<f32>,
    pub score: f32,
}

pub fn compute_target_diff(
    ref_spectrum: &[FreqValue],
    mic_spectrum: &[FreqValue],
    weights: &[f32],
    target: TargetCurve,
) -> MeasuredDiff {
    let len = ref_spectrum.len().min(mic_spectrum.len()).min(weights.len());
    if len == 0 {
        return MeasuredDiff { diff: Vec::new(), weights: Vec::new(), score: 0.0 };
    }

    let raw_diff: Vec<FreqValue> = (0..len)
        .map(|i| {
            let freq = ref_spectrum[i].freq;
            let raw =
                (mic_spectrum[i].magnitude - ref_spectrum[i].magnitude) - target.gain_at_freq(freq);
            FreqValue { freq, magnitude: raw }
        })
        .collect();

    let mut weight_sum = 0.0_f32;
    let mut weighted_mean = 0.0_f32;
    for (v, &w) in raw_diff.iter().zip(weights.iter().take(len)) {
        if v.magnitude.is_finite() {
            weighted_mean += v.magnitude * w;
            weight_sum += w;
        }
    }
    let offset = if weight_sum > 0.0 { weighted_mean / weight_sum } else { 0.0 };

    let mut mse_num = 0.0_f32;
    let diff: Vec<FreqValue> = raw_diff
        .into_iter()
        .zip(weights.iter().take(len))
        .map(|(v, &w)| {
            let centered = v.magnitude - offset;
            if centered.is_finite() {
                mse_num += centered * centered * w;
            }
            FreqValue { freq: v.freq, magnitude: centered }
        })
        .collect();

    let score = if weight_sum > 0.0 { mse_num / weight_sum } else { 0.0 };

    MeasuredDiff { diff, weights: weights[..len].to_vec(), score }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OptimizerProgress {
    pub generation: usize,
    pub candidate_index: usize,
    pub candidates_total: usize,
    pub measurements: usize,
    pub measurements_needed: usize,
}

#[derive(Debug, Clone)]
pub struct OptimizerUpdate {
    pub next_chain: Option<FilterChain>,
    pub new_best: Option<(FilterChain, f32, Vec<FreqValue>, usize)>,
    pub progress: OptimizerProgress,
}
