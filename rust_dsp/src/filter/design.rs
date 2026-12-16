use num::Complex;
use rand::Rng;
use rand_distr::Normal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

/// Safe upper cutoff frequency for a given sample rate (strictly below Nyquist to avoid pole
/// instability).
pub fn max_safe_fc(sample_rate: f32) -> f32 {
    (sample_rate * 0.45).min(FC_MAX as f32).max(FC_MIN as f32 + 1.0)
}

/// Contains all design characteristics for a filter, along with normalized `f64` biquad
/// coefficients for numerical stability at low frequencies and high sample rates.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FilterDesign {
    /// Unique ID of the filter design.
    pub id: Uuid,
    pub q: f32,
    pub freq: f32,
    pub sample_rate: f32,
    pub gain: f32,
    pub filter_type: FilterType,
    /// Normalized filter coefficients (`a0` is always `1.0`). `b*` correspond to inputs and `a*`
    /// to previous outputs.
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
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
        let omega = -std::f64::consts::TAU * (freq as f64) / (self.sample_rate as f64);
        let z_inv = Complex::from_polar(1.0, omega);
        let z_inv2 = z_inv * z_inv;

        let zeros = Complex::new(self.b0, 0.0) + z_inv * self.b1 + z_inv2 * self.b2;
        let poles = Complex::new(self.a0, 0.0) + z_inv * self.a1 + z_inv2 * self.a2;

        let mag = (zeros / poles).norm();
        if mag <= 0.0 || !mag.is_finite() {
            return crate::MIN_DB;
        }
        (20.0 * mag.log10()) as f32
    }

    pub fn get_f1_f2(&self) -> (f32, f32) {
        let bw = self.freq / self.q;
        let f1 =
            f32::midpoint(-bw, f32::sqrt(f32::powf(bw, 2.0) + 4.0 * f32::powf(self.freq, 2.0)));
        let f2 = bw + f1;
        (f1, f2)
    }

    pub fn is_allowed_in_set(&self, existing_filters: &[Self]) -> bool {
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
    /// `fc` and `q` are sampled log-uniformly so every octave and Q-decade has equal probability;
    /// `gain` is sampled uniformly in dB between `GAIN_MIN` and `GAIN_MAX`.
    pub fn new_random(sample_rate: f32) -> Self {
        let mut rng = rand::rng();
        let fc_max = max_safe_fc(sample_rate);

        let gain_db = rng.random_range(GAIN_MIN..=GAIN_MAX);
        let q_alpha = rng.random::<f32>() * (Q_MAX / Q_MIN).log2();
        let q = Q_MIN * 2.0_f32.powf(q_alpha);

        let fc_alpha = rng.random::<f32>() * (fc_max / FC_MIN as f32).log2();
        let fc = FC_MIN as f32 * 2.0_f32.powf(fc_alpha);

        Self::new(q, fc, gain_db, sample_rate, FilterType::Bell)
    }

    pub fn new_random_positive(sample_rate: f32) -> Self {
        let mut rng = rand::rng();
        let fc_max = max_safe_fc(sample_rate);
        let new_max = -GAIN_MIN;

        let gain_db = rng.random_range(GAIN_MAX..=new_max);
        let q_alpha = rng.random::<f32>() * (Q_MAX / Q_MIN).log2();
        let q = Q_MIN * 2.0_f32.powf(q_alpha);

        let fc_alpha = rng.random::<f32>() * (fc_max / FC_MIN as f32).log2();
        let fc = FC_MIN as f32 * 2.0_f32.powf(fc_alpha);

        Self::new(q, fc, gain_db, sample_rate, FilterType::Bell)
    }

    /// Create a new filter design using `f64` Audio EQ Cookbook formulas, clamping cutoff
    /// safely below Nyquist.
    pub fn new(q: f32, freq: f32, gain: f32, sample_rate: f32, filter_type: FilterType) -> Self {
        let safe_sr = sample_rate.max(1000.0);
        let clamped_freq = freq.clamp(1.0, safe_sr * 0.49);
        let clamped_q = q.max(0.05);

        let a: f64 = 10.0_f64.powf((gain as f64) / 40.0);
        let omega: f64 = (std::f64::consts::TAU * (clamped_freq as f64)) / (safe_sr as f64);
        let tsin: f64 = omega.sin();
        let tcos: f64 = omega.cos();
        let alpha: f64 = tsin / ((clamped_q as f64) * 2.0);

        // https://www.w3.org/TR/audio-eq-cookbook/
        let (a0, a1, a2, b0, b1, b2) = match filter_type {
            FilterType::Bell => {
                let a0 = 1.0 + alpha / a;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha / a;

                let b0 = 1.0 + alpha * a;
                let b1 = -2.0 * tcos;
                let b2 = 1.0 - alpha * a;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::LowShelf => {
                let two_sqrt_a_alpha = 2.0 * alpha * a.sqrt();
                let b0 = a * ((a + 1.0) - (a - 1.0) * tcos + two_sqrt_a_alpha);
                let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) - (a - 1.0) * tcos - two_sqrt_a_alpha);
                let a0 = (a + 1.0) + (a - 1.0) * tcos + two_sqrt_a_alpha;
                let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * tcos);
                let a2 = (a + 1.0) + (a - 1.0) * tcos - two_sqrt_a_alpha;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::HighShelf => {
                let two_sqrt_a_alpha = 2.0 * alpha * a.sqrt();
                let b0 = a * ((a + 1.0) + (a - 1.0) * tcos + two_sqrt_a_alpha);
                let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) + (a - 1.0) * tcos - two_sqrt_a_alpha);
                let a0 = (a + 1.0) - (a - 1.0) * tcos + two_sqrt_a_alpha;
                let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * tcos);
                let a2 = (a + 1.0) - (a - 1.0) * tcos - two_sqrt_a_alpha;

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
                let b0 = f64::midpoint(1.0, tcos);
                let b1 = -(1.0 + tcos);
                let b2 = f64::midpoint(1.0, tcos);
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha;

                (a0, a1, a2, b0, b1, b2)
            }
        };

        Self {
            id: Uuid::new_v4(),
            q: clamped_q,
            freq: clamped_freq,
            sample_rate: safe_sr,
            gain,
            filter_type,
            a0: 1.0, // Normalized so a0 == 1.0.
            a1: a1 / a0,
            a2: a2 / a0,
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
        }
    }

    /// Create a mutated copy of this filter design using Gaussian perturbations.
    ///
    /// # Panics
    ///
    /// Panics if the internal Gaussian standard deviation constants are invalid (NaN).
    #[must_use]
    pub fn create_mutation(&self) -> Self {
        let mut rng = rand::rng();
        let fc_max = max_safe_fc(self.sample_rate);

        let new_fc = (self.freq * f32::powf(2.0, rng.sample(Normal::new(0.0, STDEV_FC).unwrap())))
            .clamp(FC_MIN as f32, fc_max);

        let new_gain: f32 = (self.gain
            + rng.sample::<f32, Normal<f32>>(Normal::new(0.0, STDEV_GAIN).unwrap()))
        .clamp(GAIN_MIN, GAIN_MAX);

        let new_q = (self.q * f32::powf(2.0, rng.sample(Normal::new(0.0, STDEV_Q).unwrap())))
            .clamp(Q_MIN, Q_MAX);

        Self::new(new_q, new_fc, new_gain, self.sample_rate, self.filter_type)
    }
}

#[cfg(test)]
mod test {
    use super::{FC_MIN, FilterDesign, FilterType, max_safe_fc};

    #[test]
    fn test_freqs() {
        for _ in 0..100 {
            let filter = FilterDesign::new_random(48000.0);
            assert!(filter.freq >= FC_MIN as f32);
            assert!(filter.freq <= max_safe_fc(48000.0));
        }
    }

    #[test]
    fn test_nyquist_clamping_low_sample_rate() {
        // 32 kHz has Nyquist at 16 kHz; requesting 20 kHz must clamp safely below Nyquist.
        let filter = FilterDesign::new(2.0, 20000.0, -6.0, 32000.0, FilterType::Bell);
        assert!(filter.freq < 16000.0);
        assert!(filter.b0.is_finite() && filter.a1.is_finite() && filter.a2.is_finite());
        // Stability condition for normalized biquad: |a2| < 1 and |a1| < 1 + a2
        assert!(filter.a2.abs() < 1.0);
        assert!(filter.a1.abs() < 1.0 + filter.a2);
    }
}
