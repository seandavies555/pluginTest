use std::sync::Arc;

use nih_plug::nih_log;
use realfft::num_complex::{Complex32, ComplexFloat};
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN};
use rust_dsp::{FreqValue, TWO_PI};

use crate::bg_thread::linear_to_dbfs;

pub const FFT_SIZE: usize = 16384 * 8;

const SMOOTH_FFT_POINTS_PER_OCTAVE: f32 = 12.0;

const OCT_FRAC: f32 = 1.0 / SMOOTH_FFT_POINTS_PER_OCTAVE;

pub struct FftMgr {
    _planner: RealFftPlanner<f32>,

    planned_fft: Arc<dyn RealToComplex<f32>>,

    windowed_values: Vec<f32>,

    spectrum: Vec<Complex32>,
    scratch_vec: Vec<Complex32>,

    precompute_window: Vec<f32>,

    db_values: Vec<FreqValue>,
}

impl FftMgr {
    pub fn new(fs: f32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(FFT_SIZE);
        let spectrum = planned_fft.make_output_vec();
        let windowed_values = planned_fft.make_input_vec();
        let scratch_vec = planned_fft.make_scratch_vec();
        let mut db_values = Vec::with_capacity(spectrum.len());

        // Precalculate the frequencies.
        let freq_increment = (fs / 2.0) / (spectrum.len() - 1) as f32;
        for i in 0..spectrum.len() {
            let freq = freq_increment * i as f32;
            db_values.push(FreqValue { freq, magnitude: 0.0 });
        }

        let mut precompute_window = Vec::new();

        for i in 0..FFT_SIZE {
            let thing = 0.5 * (1.0 - f32::cos(TWO_PI * i as f32 / FFT_SIZE as f32));
            precompute_window.push(thing);
        }
        Self {
            _planner: planner,
            planned_fft,
            windowed_values,
            spectrum,
            scratch_vec,

            db_values,
            precompute_window,
        }
    }

    pub fn fft(&mut self, values: circular_buffer::Iter<f32>) {
        self.apply_window(values);

        if let Err(e) = self.planned_fft.process_with_scratch(
            &mut self.windowed_values,
            &mut self.spectrum,
            &mut self.scratch_vec,
        ) {
            nih_log!("error in fft process {:?}", e);
        }

        self.convert_to_freqvalue();
    }

    pub fn fft_with_smoothing(&mut self, values: circular_buffer::Iter<f32>) -> Vec<FreqValue> {
        self.fft(values);
        self.smoothen_audio()
    }

    fn apply_window(&mut self, values: circular_buffer::Iter<f32>) {
        for (i, value) in values.enumerate() {
            self.windowed_values[i] = value * self.precompute_window[i];
        }
    }

    // todo performance optimise this
    fn convert_to_freqvalue(&mut self) {
        for (i, linear_value) in self.spectrum.iter().enumerate() {
            self.db_values[i].magnitude =
                linear_to_dbfs(linear_value.abs() / self.spectrum.len() as f32);
        }
    }

    fn smoothen_audio(&mut self) -> Vec<FreqValue> {
        let mut value_index = 0;
        let mut lower_edge = FC_MIN as f32;
        let mut upper_edge = FC_MIN as f32 * f32::powf(2.0, OCT_FRAC);

        let mut results = Vec::new();
        let mut running_total = 0.0;
        let mut no_averaged = 0;

        // While we still have values and we're in the range we care about.
        while value_index < self.db_values.len() && lower_edge < FC_MAX as f32 {
            let value = self.db_values[value_index];

            // If we're out of the range for this bin, move to the next bin.
            if value.freq > upper_edge {
                results.push(FreqValue {
                    magnitude: running_total / no_averaged as f32,
                    freq: f32::sqrt(lower_edge * upper_edge),
                });
                running_total = 0.0;
                no_averaged = 0;
                lower_edge = upper_edge;
                upper_edge = lower_edge * f32::powf(2.0, OCT_FRAC);
            }
            // only count the value if its in the range we care about.
            if value.freq > lower_edge {
                running_total += value.magnitude;
                no_averaged += 1;
            }
            // increment the index.
            value_index += 1;
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use circular_buffer::CircularBuffer;

    use super::*;

    #[test]
    fn test_fft_with_known_sine_wave() {
        // Test parameters
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 1000.0; // 1 kHz sine wave
        const AMPLITUDE: f32 = 0.5;

        // Create FftMgr
        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate sine wave test signal
        let mut buffer = CircularBuffer::<FFT_SIZE, f32>::new();
        for i in 0..FFT_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            let sample = AMPLITUDE * phase.sin();
            buffer.push_back(sample);
        }

        // Run FFT with smoothing
        let result = fft_mgr.fft_with_smoothing(buffer.iter());

        // Validate results
        assert!(!result.is_empty(), "FFT result should not be empty");

        // Find the peak in the smoothed spectrum
        let mut max_magnitude = f32::NEG_INFINITY;
        let mut peak_freq = 0.0;
        for freq_value in &result {
            if freq_value.magnitude > max_magnitude {
                max_magnitude = freq_value.magnitude;
                peak_freq = freq_value.freq;
            }
        }

        // Check that peak is within reasonable range of test frequency
        let freq_tolerance = 50.0; // Allow 50 Hz tolerance due to smoothing/binning
        assert!(
            (peak_freq - TEST_FREQUENCY).abs() < freq_tolerance,
            "Peak frequency {} Hz is not close to expected {} Hz (diff: {} Hz)",
            peak_freq,
            TEST_FREQUENCY,
            (peak_freq - TEST_FREQUENCY).abs()
        );

        // Check that magnitude is reasonable
        // Note: Hann window has coherent gain of ~0.5 (-6dB), plus normalization and smoothing
        // So we expect the peak to be significantly lower than 0 dB
        assert!(
            max_magnitude > -120.0 && max_magnitude < 0.0,
            "Peak magnitude {} dB is outside expected range for amplitude {} sine wave",
            max_magnitude,
            AMPLITUDE
        );
        println!(
            "expected peak_freq: {:.2} expected max_mag {:.2}",
            TEST_FREQUENCY,
            linear_to_dbfs(AMPLITUDE)
        );
        println!("peak_freq: {:.2} max_mag {:.2}", peak_freq, max_magnitude);

        // Verify all frequencies are in expected range
        for freq_value in &result {
            assert!(
                freq_value.freq >= FC_MIN as f32 && freq_value.freq <= FC_MAX as f32,
                "Frequency {} is outside expected range [{}, {}]",
                freq_value.freq,
                FC_MIN,
                FC_MAX
            );
        }
    }

    #[test]
    fn test_fft_with_low_frequency() {
        // Test with low frequency sine wave (60 Hz)
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 60.0; // 60 Hz sine wave
        const AMPLITUDE: f32 = 0.5;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate low frequency sine wave
        let mut buffer = CircularBuffer::<FFT_SIZE, f32>::new();
        for i in 0..FFT_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            let sample = AMPLITUDE * phase.sin();
            buffer.push_back(sample);
        }

        let result = fft_mgr.fft_with_smoothing(buffer.iter());

        assert!(!result.is_empty(), "FFT result should not be empty");

        // Find the peak
        let mut max_magnitude = f32::NEG_INFINITY;
        let mut peak_freq = 0.0;
        for freq_value in &result {
            if freq_value.magnitude > max_magnitude {
                max_magnitude = freq_value.magnitude;
                peak_freq = freq_value.freq;
            }
        }

        println!(
            "expected peak_freq: {:.2} expected max_mag {:.2}",
            TEST_FREQUENCY,
            linear_to_dbfs(AMPLITUDE)
        );
        println!("peak_freq: {:.2} max_mag {:.2}", peak_freq, max_magnitude);

        // Check that peak is near the test frequency
        let freq_tolerance = 50.0;
        assert!(
            (peak_freq - TEST_FREQUENCY).abs() < freq_tolerance,
            "Peak frequency {} Hz is not close to expected {} Hz",
            peak_freq,
            TEST_FREQUENCY
        );

        // Check magnitude is reasonable
        assert!(
            max_magnitude > -120.0 && max_magnitude < 0.0,
            "Peak magnitude {} dB is outside expected range",
            max_magnitude
        );
    }

    #[test]
    fn test_fft_with_silence() {
        // Test with silence (all zeros)
        const SAMPLE_RATE: f32 = 48000.0;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate silence
        let mut buffer = CircularBuffer::<FFT_SIZE, f32>::new();
        for _ in 0..FFT_SIZE {
            buffer.push_back(0.0);
        }

        let result = fft_mgr.fft_with_smoothing(buffer.iter());

        let mut max_magnitude = f32::NEG_INFINITY;

        for freq_value in &result {
            if freq_value.magnitude > max_magnitude {
                max_magnitude = freq_value.magnitude;
            }
        }

        println!("max_mag {:.2}", max_magnitude);

        assert!(!result.is_empty(), "FFT result should not be empty");

        // All magnitudes should be very low (near -144 dB minimum)
        for freq_value in &result {
            assert!(
                freq_value.magnitude < -100.0,
                "Silence should produce very low magnitudes, got {} dB at {} Hz",
                freq_value.magnitude,
                freq_value.freq
            );
        }
    }
}
