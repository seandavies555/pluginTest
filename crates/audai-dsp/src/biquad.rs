use crate::MIN_DB;
use num::Complex;
use rand::{Rng, RngExt};
use rand_distr::Normal;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use uuid::Uuid;

pub const FC_MAX: u32 = 20000;
pub const FC_MIN: u32 = 20;

const DENORMAL_THRESHOLD: f64 = 1e-25;

pub fn max_safe_fc(sample_rate: f32) -> f32 {
    (sample_rate * 0.45).min(FC_MAX as f32).max(FC_MIN as f32 + 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterType {
    Bell,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FilterBounds {
    pub gain_min: f32,
    pub gain_max: f32,
    pub q_min: f32,
    pub q_max: f32,
    pub allow_shelves: bool,
}

impl Default for FilterBounds {
    fn default() -> Self {
        Self { gain_min: -10.0, gain_max: 0.0, q_min: 1.0, q_max: 9.0, allow_shelves: false }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FilterDesign {
    pub id: Uuid,
    pub q: f32,
    pub freq: f32,
    pub sample_rate: f32,
    pub gain: f32,
    pub filter_type: FilterType,
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
}

impl FilterDesign {
    pub fn new(q: f32, freq: f32, gain: f32, sample_rate: f32, filter_type: FilterType) -> Self {
        let safe_sr = sample_rate.max(1000.0);
        let clamped_freq = freq.clamp(1.0, safe_sr * 0.49);
        let clamped_q = q.max(0.05);

        let a: f64 = 10.0_f64.powf(f64::from(gain) / 40.0);
        let omega: f64 = (TAU * f64::from(clamped_freq)) / f64::from(safe_sr);
        let tsin: f64 = omega.sin();
        let tcos: f64 = omega.cos();
        let alpha: f64 = tsin / (f64::from(clamped_q) * 2.0);

        let (a0, a1, a2, b0, b1, b2) = match filter_type {
            FilterType::Bell => (
                1.0 + alpha / a,
                -2.0 * tcos,
                1.0 - alpha / a,
                1.0 + alpha * a,
                -2.0 * tcos,
                1.0 - alpha * a,
            ),
            FilterType::LowShelf => {
                let two_sqrt_a_alpha = 2.0 * alpha * a.sqrt();
                (
                    (a + 1.0) + (a - 1.0) * tcos + two_sqrt_a_alpha,
                    -2.0 * ((a - 1.0) + (a + 1.0) * tcos),
                    (a + 1.0) + (a - 1.0) * tcos - two_sqrt_a_alpha,
                    a * ((a + 1.0) - (a - 1.0) * tcos + two_sqrt_a_alpha),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * tcos),
                    a * ((a + 1.0) - (a - 1.0) * tcos - two_sqrt_a_alpha),
                )
            }
            FilterType::HighShelf => {
                let two_sqrt_a_alpha = 2.0 * alpha * a.sqrt();
                (
                    (a + 1.0) - (a - 1.0) * tcos + two_sqrt_a_alpha,
                    2.0 * ((a - 1.0) - (a + 1.0) * tcos),
                    (a + 1.0) - (a - 1.0) * tcos - two_sqrt_a_alpha,
                    a * ((a + 1.0) + (a - 1.0) * tcos + two_sqrt_a_alpha),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * tcos),
                    a * ((a + 1.0) + (a - 1.0) * tcos - two_sqrt_a_alpha),
                )
            }
            FilterType::LowPass => (
                1.0 + alpha,
                -2.0 * tcos,
                1.0 - alpha,
                0.5 * (1.0 - tcos),
                1.0 - tcos,
                0.5 * (1.0 - tcos),
            ),
            FilterType::HighPass => (
                1.0 + alpha,
                -2.0 * tcos,
                1.0 - alpha,
                f64::midpoint(1.0, tcos),
                -(1.0 + tcos),
                f64::midpoint(1.0, tcos),
            ),
        };

        Self {
            id: Uuid::new_v4(),
            q: clamped_q,
            freq: clamped_freq,
            sample_rate: safe_sr,
            gain,
            filter_type,
            a0: 1.0,
            a1: a1 / a0,
            a2: a2 / a0,
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
        }
    }

    pub fn new_random(sample_rate: f32, bounds: FilterBounds, rng: &mut impl Rng) -> Self {
        let fc_max = max_safe_fc(sample_rate);
        let gain_lo = bounds.gain_min.min(bounds.gain_max);
        let gain_hi = bounds.gain_max.max(bounds.gain_min);
        let q_lo = bounds.q_min.max(0.2);
        let q_hi = bounds.q_max.max(q_lo + 0.01);

        let filter_type = if bounds.allow_shelves {
            match rng.random_range(0..10) {
                0 => FilterType::LowShelf,
                1 => FilterType::HighShelf,
                _ => FilterType::Bell,
            }
        } else {
            FilterType::Bell
        };

        let (fc_lo, fc_hi) = match filter_type {
            FilterType::LowShelf => (FC_MIN as f32, 300.0_f32.min(fc_max)),
            FilterType::HighShelf => (2000.0_f32.min(fc_max * 0.5), fc_max),
            FilterType::Bell | FilterType::LowPass | FilterType::HighPass => {
                (FC_MIN as f32, fc_max)
            }
        };

        let gain_db = rng.random_range(gain_lo..=gain_hi);
        let q_alpha = rng.random::<f32>() * (q_hi / q_lo).log2();
        let q = match filter_type {
            FilterType::LowShelf | FilterType::HighShelf => rng.random_range(0.5..=1.2),
            FilterType::Bell | FilterType::LowPass | FilterType::HighPass => {
                q_lo * 2.0_f32.powf(q_alpha)
            }
        };
        let fc_alpha = rng.random::<f32>() * (fc_hi / fc_lo).log2();
        let fc = fc_lo * 2.0_f32.powf(fc_alpha);

        Self::new(q, fc, gain_db, sample_rate, filter_type)
    }

    pub fn get_response_at_f(&self, freq: f32) -> f32 {
        let omega = -TAU * f64::from(freq) / f64::from(self.sample_rate);
        let z_inv = Complex::from_polar(1.0, omega);
        let z_inv2 = z_inv * z_inv;

        let zeros = Complex::new(self.b0, 0.0) + z_inv * self.b1 + z_inv2 * self.b2;
        let poles = Complex::new(self.a0, 0.0) + z_inv * self.a1 + z_inv2 * self.a2;

        let mag = (zeros / poles).norm();
        if mag <= 0.0 || !mag.is_finite() {
            return MIN_DB;
        }
        (20.0 * mag.log10()) as f32
    }

    pub fn get_f1_f2(&self) -> (f32, f32) {
        let bw = self.freq / self.q;
        let f1 = f32::midpoint(-bw, (bw * bw + 4.0 * self.freq * self.freq).sqrt());
        let f2 = bw + f1;
        (f1, f2)
    }

    pub fn is_allowed_in_set(&self, existing_filters: &[Self]) -> bool {
        let (f1, f2) = self.get_f1_f2();

        for design in existing_filters {
            if matches!(self.filter_type, FilterType::LowShelf)
                && matches!(design.filter_type, FilterType::LowShelf)
            {
                return false;
            }
            if matches!(self.filter_type, FilterType::HighShelf)
                && matches!(design.filter_type, FilterType::HighShelf)
            {
                return false;
            }
            if matches!(self.filter_type, FilterType::Bell)
                && matches!(design.filter_type, FilterType::Bell)
            {
                let (f1_ex, f2_ex) = design.get_f1_f2();
                if !(f2 < f1_ex || f1 > f2_ex) {
                    return false;
                }
            }
        }
        true
    }

    #[must_use]
    pub fn create_mutation(&self, bounds: FilterBounds, scale: f32, rng: &mut impl Rng) -> Self {
        let fc_max = max_safe_fc(self.sample_rate);
        let gain_lo = bounds.gain_min.min(bounds.gain_max);
        let gain_hi = bounds.gain_max.max(bounds.gain_min);
        let q_lo = bounds.q_min.max(0.2);
        let q_hi = bounds.q_max.max(q_lo + 0.01);

        let stdev_fc = (0.25 * scale).max(0.02);
        let stdev_gain = (1.0 * scale).max(0.1);
        let stdev_q = (0.25 * scale).max(0.02);

        let fc_delta = Normal::new(0.0, stdev_fc).map_or(0.0, |d| rng.sample(d));
        let gain_delta = Normal::new(0.0, stdev_gain).map_or(0.0, |d| rng.sample(d));
        let q_delta = Normal::new(0.0, stdev_q).map_or(0.0, |d| rng.sample(d));

        let new_fc = (self.freq * 2.0_f32.powf(fc_delta)).clamp(FC_MIN as f32, fc_max);
        let new_gain = (self.gain + gain_delta).clamp(gain_lo, gain_hi);
        let new_q = match self.filter_type {
            FilterType::LowShelf | FilterType::HighShelf => {
                (self.q * 2.0_f32.powf(q_delta)).clamp(0.4, 1.5)
            }
            FilterType::Bell | FilterType::LowPass | FilterType::HighPass => {
                (self.q * 2.0_f32.powf(q_delta)).clamp(q_lo, q_hi)
            }
        };

        Self::new(new_q, new_fc, new_gain, self.sample_rate, self.filter_type)
    }

    #[must_use]
    pub fn with_sample_rate(&self, sample_rate: f32) -> Self {
        if (self.sample_rate - sample_rate).abs() < 0.5 {
            return *self;
        }
        Self::new(self.q, self.freq, self.gain, sample_rate, self.filter_type)
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct FilterTaps {
    z1: f64,
    z2: f64,
}

impl FilterTaps {
    pub const fn new() -> Self {
        Self { z1: 0.0, z2: 0.0 }
    }

    pub const fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, sample: f32, design: &FilterDesign) -> f32 {
        let x = f64::from(sample);
        let y = design.b0 * x + self.z1;
        let next_z1 = design.b1 * x - design.a1 * y + self.z2;
        let next_z2 = design.b2 * x - design.a2 * y;

        self.z1 = if next_z1.abs() < DENORMAL_THRESHOLD { 0.0 } else { next_z1 };
        self.z2 = if next_z2.abs() < DENORMAL_THRESHOLD { 0.0 } else { next_z2 };

        y as f32
    }

    pub fn process_slice(&mut self, samples: &mut [f32], design: &FilterDesign) {
        for sample in samples {
            *sample = self.process_sample(*sample, design);
        }
    }
}
