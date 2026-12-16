use nih_plug::nih_log;
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::filter::design::{FC_MAX, FC_MIN};
use rust_dsp::{FreqValue, TWO_PI, power_to_dbfs};
use std::sync::Arc;

pub(super) const FFT_SIZE: usize = 16384 * 8;

const SMOOTH_FFT_POINTS_PER_OCTAVE: f32 = 12.0;

const OCT_FRAC: f32 = 1.0 / SMOOTH_FFT_POINTS_PER_OCTAVE;

/// Normalization factor for total Hann-windowed real-FFT band power so a sine wave of amplitude
/// `A` yields band power `A^2` (`10 * log10(A^2) == 20 * log10(A)` dBFS).
///
/// For a Hann window `0.5 * (1 - cos(2*pi*n/N))`, a unit-amplitude sine concentrates
/// `(1/4)^2 + 2*(1/8)^2 = 3/32` of `N^2` across its main lobe in the one-sided spectrum.
const HANN_POWER_NORM: f32 = (3.0 / 32.0) * (FFT_SIZE as f32) * (FFT_SIZE as f32);

pub(super) struct FftMgr {
    _planner: RealFftPlanner<f32>,
    planned_fft: Arc<dyn RealToComplex<f32>>,
    windowed_values: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch_vec: Vec<Complex32>,
    precompute_window: Vec<f32>,
    fft_power: Vec<f32>,
    frequencies: Vec<f32>,
}

impl FftMgr {
    pub(super) fn new(fs: f32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(FFT_SIZE);
        let spectrum = planned_fft.make_output_vec();
        let windowed_values = planned_fft.make_input_vec();
        let scratch_vec = planned_fft.make_scratch_vec();
        let mut frequencies = Vec::with_capacity(spectrum.len());
        let fft_power = vec![0.0; spectrum.len()];

        // Precalculate bin frequencies (including DC at 0 and Nyquist at fs / 2).
        let freq_increment = (fs / 2.0) / (spectrum.len() - 1) as f32;
        for i in 0..spectrum.len() {
            frequencies.push(freq_increment * i as f32);
        }

        let mut precompute_window = Vec::with_capacity(FFT_SIZE);
        for i in 0..FFT_SIZE {
            let w = 0.5 * (1.0 - f32::cos(TWO_PI * i as f32 / FFT_SIZE as f32));
            precompute_window.push(w);
        }

        Self {
            _planner: planner,
            planned_fft,
            windowed_values,
            spectrum,
            scratch_vec,
            frequencies,
            fft_power,
            precompute_window,
        }
    }

    /// Computes a 1/12-octave smoothed power spectrum (dBFS) and the RMS level of the most recent
    /// `FFT_SIZE` samples from the circular buffer's `(first, second)` slices.
    pub(super) fn fft_with_smoothing(&mut self, values: (&[f32], &[f32])) -> (Vec<FreqValue>, f32) {
        let rms = self.apply_window_and_rms(values);

        if let Err(e) = self.planned_fft.process_with_scratch(
            &mut self.windowed_values,
            &mut self.spectrum,
            &mut self.scratch_vec,
        ) {
            nih_log!("error in fft process {:?}", e);
        }

        self.compute_power_spectrum();

        (self.smoothen_audio(), rms)
    }

    /// Reads the **most recent** `FFT_SIZE` samples from `(first, second)` (where `first` holds
    /// older samples and `second` holds newer samples), applies the Hann window, and returns the
    /// unwindowed RMS amplitude of those `FFT_SIZE` samples.
    fn apply_window_and_rms(&mut self, values: (&[f32], &[f32])) -> f32 {
        let (first, second) = values;
        let total_len = first.len() + second.len();
        let start = total_len.saturating_sub(FFT_SIZE);
        let mut sum_sq: f64 = 0.0;

        if total_len < FFT_SIZE {
            // Buffer isn't full yet; zero-pad leading samples and window whatever we have.
            let pad = FFT_SIZE - total_len;
            self.windowed_values[..pad].fill(0.0);
            for (out_idx, &s) in (pad..).zip(first.iter().chain(second.iter())) {
                sum_sq += f64::from(s) * f64::from(s);
                self.windowed_values[out_idx] = self.precompute_window[out_idx] * s;
            }
            return (sum_sq / (FFT_SIZE as f64)).sqrt() as f32;
        }

        if first.len() > start {
            // Most recent FFT_SIZE samples span the tail of `first` and all of `second`.
            let first_slice = &first[start..];
            let first_count = first_slice.len().min(FFT_SIZE);
            for (dst, (&w, &s)) in self.windowed_values[..first_count]
                .iter_mut()
                .zip(self.precompute_window[..first_count].iter().zip(first_slice.iter()))
            {
                sum_sq += f64::from(s) * f64::from(s);
                *dst = w * s;
            }

            let second_count = FFT_SIZE - first_count;
            let second_slice = &second[..second_count];
            for (dst, (&w, &s)) in self.windowed_values[first_count..FFT_SIZE]
                .iter_mut()
                .zip(self.precompute_window[first_count..FFT_SIZE].iter().zip(second_slice.iter()))
            {
                sum_sq += f64::from(s) * f64::from(s);
                *dst = w * s;
            }
        } else {
            // Most recent FFT_SIZE samples lie entirely at the tail of `second`.
            let second_start = start - first.len();
            let second_slice = &second[second_start..second_start + FFT_SIZE];
            for (dst, (&w, &s)) in self.windowed_values[..FFT_SIZE]
                .iter_mut()
                .zip(self.precompute_window[..FFT_SIZE].iter().zip(second_slice.iter()))
            {
                sum_sq += f64::from(s) * f64::from(s);
                *dst = w * s;
            }
        }

        (sum_sq / (FFT_SIZE as f64)).sqrt() as f32
    }

    /// Computes squared magnitude `re^2 + im^2` for **every** bin (including Nyquist).
    /// Avoids `sqrt()` and auto-vectorizes cleanly on stable Rust without `portable_simd`.
    fn compute_power_spectrum(&mut self) {
        for (dst, bin) in self.fft_power.iter_mut().zip(self.spectrum.iter()) {
            *dst = bin.re * bin.re + bin.im * bin.im;
        }
    }

    /// Sums FFT power into 1/12-octave bands from `FC_MIN` up to `FC_MAX`, properly advancing
    /// past empty bands at high sample rates and flushing the final band.
    fn smoothen_audio(&self) -> Vec<FreqValue> {
        let band_ratio = f32::powf(2.0, OCT_FRAC);
        let mut lower_edge = FC_MIN as f32;
        let mut upper_edge = lower_edge * band_ratio;
        let max_freq = FC_MAX as f32;

        let mut results = Vec::new();
        let mut running_power = 0.0_f32;
        let mut bin_count: usize = 0;

        for (&freq, &power) in self.frequencies.iter().zip(self.fft_power.iter()) {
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
                        freq: f32::sqrt(lower_edge * upper_edge),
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

        // Flush the final accumulated band.
        if bin_count > 0 && lower_edge < max_freq {
            results.push(FreqValue {
                magnitude: power_to_dbfs(running_power / HANN_POWER_NORM),
                freq: f32::sqrt(lower_edge * upper_edge),
            });
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bg_thread::BUFFER_SIZE;
    use circular_buffer::CircularBuffer;
    use rust_dsp::{dbfs_to_linear, linear_to_dbfs};
    use std::f32::consts::SQRT_2;

    #[test]
    fn test_fft_with_known_sine_wave() {
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 1000.0;
        const AMPLITUDE: f32 = 0.5;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            buffer.push_back(AMPLITUDE * phase.sin());
        }

        let (result, rms) = fft_mgr.fft_with_smoothing(buffer.as_slices());
        assert!(!result.is_empty(), "FFT result should not be empty");
        assert!((rms - AMPLITUDE / SQRT_2).abs() < 0.01);

        let peak = result
            .iter()
            .max_by(|a, b| a.magnitude.total_cmp(&b.magnitude))
            .expect("non-empty spectrum");

        assert!(
            (peak.freq - TEST_FREQUENCY).abs() < 50.0,
            "Peak frequency {} Hz is not close to expected {} Hz",
            peak.freq,
            TEST_FREQUENCY
        );
        assert!(
            (peak.magnitude - linear_to_dbfs(AMPLITUDE)).abs() < 1.0,
            "Expected peak {:.2} dB is not close to measured {:.2} dB",
            linear_to_dbfs(AMPLITUDE),
            peak.magnitude
        );
    }

    #[test]
    fn test_fft_with_low_frequency() {
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 100.0;
        const AMPLITUDE: f32 = 0.5;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            buffer.push_back(AMPLITUDE * phase.sin());
        }

        let (result, _) = fft_mgr.fft_with_smoothing(buffer.as_slices());
        assert!(!result.is_empty());

        let peak = result
            .iter()
            .max_by(|a, b| a.magnitude.total_cmp(&b.magnitude))
            .expect("non-empty spectrum");

        assert!(
            (peak.freq - TEST_FREQUENCY).abs() < 10.0,
            "Peak frequency {} Hz is not close to expected {TEST_FREQUENCY} Hz",
            peak.freq
        );
        assert!(
            (peak.magnitude - linear_to_dbfs(AMPLITUDE)).abs() < 1.0,
            "Expected peak {:.2} dB is not close to measured {:.2} dB",
            linear_to_dbfs(AMPLITUDE),
            peak.magnitude
        );
    }

    #[test]
    fn test_fft_with_silence() {
        const SAMPLE_RATE: f32 = 48000.0;
        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for _ in 0..BUFFER_SIZE {
            buffer.push_back(0.0);
        }

        let (result, rms) = fft_mgr.fft_with_smoothing(buffer.as_slices());
        assert!(!result.is_empty());
        assert_eq!(rms, 0.0);

        for freq_value in &result {
            assert!(
                freq_value.magnitude < -100.0,
                "Silence should produce very low magnitudes, got {} dB at {} Hz",
                freq_value.magnitude,
                freq_value.freq
            );
        }
    }

    #[test]
    fn check_no_energy_is_lost() {
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 60.0;
        const AMPLITUDE: f32 = 1.0;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            buffer.push_back(AMPLITUDE * phase.sin());
        }

        let (result, _) = fft_mgr.fft_with_smoothing(buffer.as_slices());
        assert!(!result.is_empty());

        let total_power: f32 = result.iter().map(|v| dbfs_to_linear(v.magnitude).powi(2)).sum();
        let sum_db = power_to_dbfs(total_power);
        let expected = linear_to_dbfs(AMPLITUDE);
        assert!(
            (expected - sum_db).abs() < 1.0,
            "Expected energy {expected:.2} dB is not close to total {sum_db:.2} dB",
        );
    }

    #[test]
    fn test_circular_buffer_wraparound_reads_newest_samples() {
        // Regression test for Bug #1: when CircularBuffer wraps such that `first.len() <= start`,
        // `apply_window` must read the NEWEST `FFT_SIZE` samples at the tail of `second`, not the
        // stale samples at `second[0..FFT_SIZE]`.
        const SAMPLE_RATE: f32 = 48000.0;
        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();

        // Fill entire buffer with 200 Hz (stale audio).
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * 200.0 * (i as f32) / SAMPLE_RATE;
            buffer.push_back(0.5 * phase.sin());
        }
        // Push 200_000 more samples of 200 Hz so `first.len() == BUFFER_SIZE - 200_000 == 280_000`,
        // which is <= `BUFFER_SIZE - FFT_SIZE` (348_928).
        for i in 0..200_000 {
            let phase = TWO_PI * 200.0 * (i as f32) / SAMPLE_RATE;
            buffer.push_back(0.5 * phase.sin());
        }
        // Now push `FFT_SIZE` samples of 4000 Hz (the newest audio!).
        for i in 0..FFT_SIZE {
            let phase = TWO_PI * 4000.0 * (i as f32) / SAMPLE_RATE;
            buffer.push_back(0.5 * phase.sin());
        }

        let (first, second) = buffer.as_slices();
        assert!(first.len() <= BUFFER_SIZE - FFT_SIZE);
        assert!(second.len() >= FFT_SIZE);

        let (result, _) = fft_mgr.fft_with_smoothing((first, second));
        let peak = result
            .iter()
            .max_by(|a, b| a.magnitude.total_cmp(&b.magnitude))
            .expect("non-empty spectrum");

        assert!(
            (peak.freq - 4000.0).abs() < 200.0,
            "Expected peak near 4000 Hz (newest audio), got {:.1} Hz (stale audio!)",
            peak.freq
        );
    }

    #[test]
    fn test_high_sample_rate_no_empty_minus_144_bands() {
        // Regression test for Bug #3: at 192 kHz, narrow 1/12-octave bands near 20 Hz may contain
        // zero FFT bins; `smoothen_audio` must skip empty bands rather than emitting -144 dB.
        const SAMPLE_RATE: f32 = 192_000.0;
        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();

        // Broadband signal (deterministic LCG noise)
        let mut state: u32 = 0x1234_5678;
        for _ in 0..BUFFER_SIZE {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let sample = ((state >> 8) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0;
            buffer.push_back(sample);
        }

        let (result, _) = fft_mgr.fft_with_smoothing(buffer.as_slices());
        assert!(!result.is_empty());
        for fv in &result {
            assert!(
                fv.magnitude > -120.0,
                "Unexpected empty/-144 dB band at {:.1} Hz: {:.2} dB",
                fv.freq,
                fv.magnitude
            );
        }
    }
}
