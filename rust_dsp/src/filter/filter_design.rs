use num::Complex;
use num::complex::ComplexFloat;
use rand::Rng;
use rand_distr::Normal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::TWO_PI;
/// Maximum frequency a bell filter should have as its Fc
pub const FC_MAX: u32 = 20000;
/// Minimum frequency a bell filter should have as its Fc
pub const FC_MIN: u32 = 20;

/// Max bell filter gain.
const GAIN_MAX: f32 = 0.0;
/// Min bell filter gain.
const GAIN_MIN: f32 = -10.0;

/// Max bell filter Q.
const Q_MAX: f32 = 9.0;
/// Min bell filter Q.
const Q_MIN: f32 = 1.0;

const STDEV_FC: f32 = 0.5 * 0.5;

const STDEV_GAIN: f32 = 2.0 * 0.5;

const STDEV_Q: f32 = 0.5 * 0.5;

/// Contains all design characteristics for a filter, along with the coefficients for a bi quad.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FilterDesign {
    /// Unique ID of the filter design.
    pub id: Uuid,
    pub q: f32,
    pub freq: f32,
    pub sample_rate: f32,
    pub gain: f32,
    pub filter_type: FilterType,
    /// The following are the filter coefficients. a0 is always 1, B correspond to inputs, and A to
    /// previous outputs.
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a0: f32,
    pub a1: f32,
    pub a2: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum FilterType {
    Bell,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl FilterDesign {
    pub fn get_response_at_f(&self, freq: f32) -> f32 {
        let normalised_freq = freq / self.sample_rate;

        let poles = self.a0 * Complex::new(0.0, 0.0 * normalised_freq * TWO_PI).exp()
            + self.a1 * Complex::new(0.0, -1.0 * normalised_freq * TWO_PI).exp()
            + self.a2 * Complex::new(0.0, -2.0 * normalised_freq * TWO_PI).exp();

        let zeros = self.b0 * Complex::new(0.0, 0.0 * normalised_freq * TWO_PI).exp()
            + self.b1 * Complex::new(0.0, -1.0 * normalised_freq * TWO_PI).exp()
            + self.b2 * Complex::new(0.0, -2.0 * normalised_freq * TWO_PI).exp();

        let res = zeros.fdiv(poles);
        20.0 * f32::log10(res.abs())
    }

    pub fn get_f1_f2(&self) -> (f32, f32) {
        let bw = self.freq / self.q;
        let f1 =
            f32::midpoint(-bw, f32::sqrt(f32::powf(bw, 2.0) + 4.0 * f32::powf(self.freq, 2.0)));
        let f2 = bw + f1;
        (f1, f2)
    }

    pub fn is_allowed_in_set(&self, existing_filters: &[FilterDesign]) -> bool {
        let (f1, f2) = self.get_f1_f2();

        for design in existing_filters {
            let (f1_ex, f2_ex) = design.get_f1_f2();
            if !(f2 < f1_ex || f1 > f2_ex) {
                return false;
            }
        }
        true
    }
}

impl FilterDesign {
    /// Generate a new random bell filter using the given sample rate.
    /// Q will be between `Q_MAX` and `Q_MIN`, gain between `GAIN_MAX` and `GAIN_MIN` and Fc between
    /// `FC_MAX` and `FC_MIN`. Fc is generated such that each octave has an equal chance of
    /// being chosen, rather than each frequency, preventing Fc from always being very high.
    pub fn new_random(sample_rate: f32) -> Self {
        let mut rng = rand::rng();

        let gain_cb = rng.random_range(GAIN_MIN..=GAIN_MAX);
        let q = rng.random_range(Q_MIN..=Q_MAX);

        let fc_alpha = ((rng.random_range(0..=FC_MAX) as f32) / FC_MAX as f32)
            * f32::log2(FC_MAX as f32 / FC_MIN as f32);
        let fc = FC_MIN as f32 * f32::powf(2.0, fc_alpha);

        FilterDesign::new(q, fc, gain_cb, sample_rate, FilterType::Bell)
    }

    pub fn new_random_positive(sample_rate: f32) -> Self {
        let mut rng = rand::rng();

        let new_max = -GAIN_MIN;

        let gain_cb = rng.random_range(GAIN_MAX..=new_max);
        let q = rng.random_range(Q_MIN..=Q_MAX);

        let fc_alpha = ((rng.random_range(0..=FC_MAX) as f32) / FC_MAX as f32)
            * f32::log2(FC_MAX as f32 / FC_MIN as f32);
        let fc = FC_MIN as f32 * f32::powf(2.0, fc_alpha);

        FilterDesign::new(q, fc, gain_cb, sample_rate, FilterType::Bell)
    }

    /// Create a new filter design.
    pub fn new(q: f32, freq: f32, gain: f32, sample_rate: f32, filter_type: FilterType) -> Self {
        let a: f32 = f32::powf(10.0, gain / 40.0);
        let omega: f32 = (TWO_PI * freq) / sample_rate;
        let tsin: f32 = f32::sin(omega);
        let tcos: f32 = f32::cos(omega);

        let alpha: f32 = tsin / (q * 2.0);

        // https://www.w3.org/TR/audio-eq-cookbook/
        let (a0, a1, a2, b0, b1, b2) = match filter_type {
            FilterType::Bell => {
                let a0: f32 = 1.0 + alpha / a;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha / a;

                let b0 = 1.0 + alpha * a;
                let b1 = -2.0 * tcos;
                let b2 = 1.0 - alpha * a;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::LowShelf => {
                let b0 = a * ((a + 1.0) - (a - 1.0) * tcos + 2.0 * alpha * a.sqrt());
                let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) - (a - 1.0) * tcos - 2.0 * alpha * a.sqrt());
                let a0 = (a + 1.0) + (a - 1.0) * tcos + 2.0 * alpha * a.sqrt();
                let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * tcos);
                let a2 = (a + 1.0) + (a - 1.0) * tcos - 2.0 * alpha * a.sqrt();

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::HighShelf => {
                let b0 = a * ((a + 1.0) + (a - 1.0) * tcos + 2.0 * alpha * a.sqrt());
                let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) + (a - 1.0) * tcos - 2.0 * alpha * a.sqrt());
                let a0 = (a + 1.0) - (a - 1.0) * tcos + 2.0 * alpha * a.sqrt();
                let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * tcos);
                let a2 = (a + 1.0) - (a - 1.0) * tcos - 2.0 * alpha * a.sqrt();

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::LowPass => {
                let b0 = 0.5 * (1.0 - tcos);
                let b1 = 1.0 - tcos;
                let b2 = 0.5 * (1.0 - tcos);
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::HighPass => {
                let b0 = 0.5 * (1.0 + tcos);
                let b1 = -(1.0 + tcos);
                let b2 = 0.5 * (1.0 + tcos);
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha;

                (a0, a1, a2, b0, b1, b2)
            }
        };

        Self {
            id: Uuid::new_v4(),
            q,
            freq,
            sample_rate,
            gain,
            filter_type,
            a0: 1.0, // We normalise coefficients to have a0 as 1 for unity gain.
            a1: a1 / a0,
            a2: a2 / a0,
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
        }
    }

    #[must_use]
    pub fn create_mutation(&self) -> Self {
        let mut rng = rand::rng();

        let new_fc = (self.freq * f32::powf(2.0, rng.sample(Normal::new(0.0, STDEV_FC).unwrap())))
            .clamp(FC_MIN as f32, FC_MAX as f32);

        let new_gain: f32 = (self.gain
            + rng.sample::<f32, Normal<f32>>(Normal::new(0.0, STDEV_GAIN).unwrap()))
        .clamp(GAIN_MIN, GAIN_MAX);

        let new_q = (self.q * f32::powf(2.0, rng.sample(Normal::new(0.0, STDEV_Q).unwrap())))
            .clamp(Q_MIN, Q_MAX);

        Self::new(new_q, new_fc, new_gain, self.sample_rate, FilterType::Bell)
    }
}

#[cfg(test)]
mod test {
    use super::FilterDesign;
    use crate::filter::filter_design::{FC_MAX, FC_MIN};

    #[test]
    fn test_freqs() {
        for _ in 0..10 {
            let filter = FilterDesign::new_random(48000.0);
            assert!(filter.freq >= FC_MIN as f32);
            assert!(filter.freq <= FC_MAX as f32);
        }
    }
}
