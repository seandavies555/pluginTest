use crate::biquad::{FC_MAX, FC_MIN};
use crate::{FreqValue, TWO_PI, power_to_dbfs};
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::Arc;

pub const WELCH_FFT_SIZE: usize = 16384;
pub const WELCH_HOP_SIZE: usize = WELCH_FFT_SIZE / 2;

const SMOOTH_POINTS_PER_OCTAVE: f32 = 12.0;
const OCT_FRAC: f32 = 1.0 / SMOOTH_POINTS_PER_OCTAVE;
const HANN_POWER_NORM: f32 = (3.0 / 32.0) * (WELCH_FFT_SIZE as f32) * (WELCH_FFT_SIZE as f32);

#[derive(Debug, Clone)]
pub struct SpectrumAnalysis {
    pub bands: Vec<FreqValue>,
    pub rms: f32,
}

pub struct WelchAnalyzer {
    _planner: RealFftPlanner<f32>,
    planned_fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    windowed: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    avg_power: Vec<f32>,
    frequencies: Vec<f32>,
}

impl WelchAnalyzer {
    pub fn new(sample_rate: f32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let planned_fft = planner.plan_fft_forward(WELCH_FFT_SIZE);
        let spectrum = planned_fft.make_output_vec();
        let windowed = planned_fft.make_input_vec();
        let scratch = planned_fft.make_scratch_vec();
        let avg_power = vec![0.0; spectrum.len()];

        let freq_inc = (sample_rate / 2.0) / (spectrum.len() - 1) as f32;
        let frequencies = (0..spectrum.len()).map(|i| freq_inc * i as f32).collect();
        let window = (0..WELCH_FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (TWO_PI * i as f32 / WELCH_FFT_SIZE as f32).cos()))
            .collect();

        Self {
            _planner: planner,
            planned_fft,
            window,
            windowed,
            spectrum,
            scratch,
            avg_power,
            frequencies,
        }
    }

    pub fn analyze_channel(&mut self, samples: &[f32]) -> SpectrumAnalysis {
        self.analyze_channels(&[samples])
    }

    pub fn analyze_channels(&mut self, channels: &[&[f32]]) -> SpectrumAnalysis {
        self.avg_power.fill(0.0);
        let mut segment_count: usize = 0;
        let mut sum_sq: f64 = 0.0;
        let mut total_samples: usize = 0;

        for &ch in channels {
            for &s in ch {
                sum_sq += f64::from(s) * f64::from(s);
            }
            total_samples += ch.len();

            if ch.len() < WELCH_FFT_SIZE {
                continue;
            }

            let mut offset = 0;
            while offset + WELCH_FFT_SIZE <= ch.len() {
                let slice = &ch[offset..offset + WELCH_FFT_SIZE];
                for (dst, (&w, &s)) in
                    self.windowed.iter_mut().zip(self.window.iter().zip(slice.iter()))
                {
                    *dst = w * s;
                }

                if self
                    .planned_fft
                    .process_with_scratch(&mut self.windowed, &mut self.spectrum, &mut self.scratch)
                    .is_ok()
                {
                    for (acc, bin) in self.avg_power.iter_mut().zip(self.spectrum.iter()) {
                        *acc += bin.re * bin.re + bin.im * bin.im;
                    }
                    segment_count += 1;
                }

                offset += WELCH_HOP_SIZE;
            }
        }

        if segment_count > 0 {
            let inv = 1.0 / segment_count as f32;
            for p in &mut self.avg_power {
                *p *= inv;
            }
        }

        let rms =
            if total_samples > 0 { (sum_sq / total_samples as f64).sqrt() as f32 } else { 0.0 };

        SpectrumAnalysis { bands: self.smoothen_power(), rms }
    }

    fn smoothen_power(&self) -> Vec<FreqValue> {
        let band_ratio = 2.0_f32.powf(OCT_FRAC);
        let mut lower_edge = FC_MIN as f32;
        let mut upper_edge = lower_edge * band_ratio;
        let max_freq = FC_MAX as f32;

        let mut results = Vec::new();
        let mut running_power = 0.0_f32;
        let mut bin_count: usize = 0;

        for (&freq, &power) in self.frequencies.iter().zip(self.avg_power.iter()) {
            if lower_edge >= max_freq {
                break;
            }
            if freq < lower_edge {
                continue;
            }

            while freq >= upper_edge && lower_edge < max_freq {
                if bin_count > 0 {
                    results.push(FreqValue {
                        magnitude: power_to_dbfs(running_power / HANN_POWER_NORM),
                        freq: (lower_edge * upper_edge).sqrt(),
                    });
                }
                running_power = 0.0;
                bin_count = 0;
                lower_edge = upper_edge;
                upper_edge = lower_edge * band_ratio;
            }

            if lower_edge < max_freq && freq >= lower_edge && freq < upper_edge {
                running_power += power;
                bin_count += 1;
            }
        }

        if bin_count > 0 && lower_edge < max_freq {
            results.push(FreqValue {
                magnitude: power_to_dbfs(running_power / HANN_POWER_NORM),
                freq: (lower_edge * upper_edge).sqrt(),
            });
        }

        results
    }
}

pub fn compute_band_weights(ref_spectrum: &[FreqValue]) -> Vec<f32> {
    if ref_spectrum.is_empty() {
        return Vec::new();
    }
    let peak_db = ref_spectrum
        .iter()
        .map(|v| v.magnitude)
        .filter(|m| m.is_finite())
        .fold(f32::NEG_INFINITY, f32::max);

    if !peak_db.is_finite() {
        return vec![1.0; ref_spectrum.len()];
    }

    // Smoothly attenuate bands more than 35 dB below the reference peak so quiet music bands
    // dominated by room noise floor do not corrupt the optimization error.
    let floor_db = peak_db - 45.0;
    ref_spectrum
        .iter()
        .map(|v| {
            let rel = (v.magnitude - floor_db) / 20.0;
            rel.clamp(0.05, 1.0)
        })
        .collect()
}

pub fn average_spectra(spectra: &[Vec<FreqValue>]) -> Vec<FreqValue> {
    if spectra.is_empty() {
        return Vec::new();
    }
    let len = spectra.iter().map(Vec::len).min().unwrap_or(0);
    let inv = 1.0 / spectra.len() as f32;
    (0..len)
        .map(|i| {
            let sum: f32 = spectra.iter().map(|s| s[i].magnitude).sum();
            FreqValue { freq: spectra[0][i].freq, magnitude: sum * inv }
        })
        .collect()
}
