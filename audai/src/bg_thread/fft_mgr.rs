use crate::bg_thread::BUFFER_SIZE;
use nih_plug::nih_log;
use realfft::num_complex::{Complex32, ComplexFloat};
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::filter::design::{FC_MAX, FC_MIN};
use rust_dsp::{FreqValue, TWO_PI, linear_to_dbfs};
use std::simd::{StdFloat, f32x8};
use std::sync::Arc;

pub const FFT_SIZE: usize = 16384 * 8;

const SMOOTH_FFT_POINTS_PER_OCTAVE: f32 = 12.0;

const OCT_FRAC: f32 = 1.0 / SMOOTH_FFT_POINTS_PER_OCTAVE;

// Alignment necessary for simd processing
#[repr(align(256))]
pub struct FftMgr {
    _planner: RealFftPlanner<f32>,
    planned_fft: Arc<dyn RealToComplex<f32>>,
    windowed_values: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch_vec: Vec<Complex32>,
    precompute_window: Vec<f32>,
    fft_mag: Vec<f32>,
    frequencies: Vec<f32>,
}

impl FftMgr {
    pub fn new(fs: f32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(FFT_SIZE);
        let spectrum = planned_fft.make_output_vec();
        let windowed_values = planned_fft.make_input_vec();
        let scratch_vec = planned_fft.make_scratch_vec();
        let mut frequencies = Vec::with_capacity(spectrum.len());
        let mut fft_mag = Vec::new();

        // Precalculate the frequencies.
        let freq_increment = (fs / 2.0) / (spectrum.len() - 1) as f32;
        for i in 0..spectrum.len() {
            let freq = freq_increment * i as f32;
            frequencies.push(freq);
            fft_mag.push(0.0);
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
            frequencies,
            fft_mag,
            precompute_window,
        }
    }

    pub fn fft_with_smoothing(&mut self, values: (&[f32], &[f32])) -> Vec<FreqValue> {
        self.apply_window(values);

        if let Err(e) = self.planned_fft.process_with_scratch(
            &mut self.windowed_values,
            &mut self.spectrum,
            &mut self.scratch_vec,
        ) {
            nih_log!("error in fft process {:?}", e);
        }

        self.take_abs_of_spectrum();

        self.smoothen_audio()
    }

    fn apply_window(&mut self, values: (&[f32], &[f32])) {
        let (first, second) = values;

        let start = BUFFER_SIZE - FFT_SIZE;

        let values_from_first = if first.len() > start { first.len() - start } else { 0 };

        let values_from_second = FFT_SIZE - values_from_first;

        for i in 0..values_from_first {
            self.windowed_values[i] = self.precompute_window[i] * first[start + i];
        }

        for (i, value) in second.iter().enumerate().take(values_from_second) {
            let index = i + values_from_first;
            self.windowed_values[index] = self.precompute_window[index] * value;
        }
    }

    fn take_abs_of_spectrum(&mut self) {
        let simd_width = 8;
        for i in 0..(self.spectrum.len() / simd_width) {
            let increment = simd_width * i;

            let real = f32x8::from_array([
                self.spectrum[increment].re(),
                self.spectrum[increment + 1].re(),
                self.spectrum[increment + 2].re(),
                self.spectrum[increment + 3].re(),
                self.spectrum[increment + 4].re(),
                self.spectrum[increment + 5].re(),
                self.spectrum[increment + 6].re(),
                self.spectrum[increment + 7].re(),
            ]);
            let im = f32x8::from_array([
                self.spectrum[increment].im(),
                self.spectrum[increment + 1].im(),
                self.spectrum[increment + 2].im(),
                self.spectrum[increment + 3].im(),
                self.spectrum[increment + 4].im(),
                self.spectrum[increment + 5].im(),
                self.spectrum[increment + 6].im(),
                self.spectrum[increment + 7].im(),
            ]);

            let abs = (real * real + im * im).sqrt();
            abs.copy_to_slice(&mut self.fft_mag[increment..increment + simd_width]);
        }
    }

    fn smoothen_audio(&mut self) -> Vec<FreqValue> {
        let mut value_index = 0;
        let mut lower_edge = FC_MIN as f32;
        let mut upper_edge = FC_MIN as f32 * f32::powf(2.0, OCT_FRAC);

        let mut results = Vec::new();
        let mut running_total = 0.0;

        // While we still have values and we're in the range we care about.
        while value_index < self.frequencies.len() && lower_edge < FC_MAX as f32 {
            let freq = self.frequencies[value_index];

            // If we're out of the range for this bin, move to the next bin.
            if freq > upper_edge {
                results.push(FreqValue {
                    // we normalise by spectrum length here to reduce number of divisions.
                    magnitude: linear_to_dbfs(running_total / self.spectrum.len() as f32),
                    freq: f32::sqrt(lower_edge * upper_edge),
                });
                running_total = 0.0;

                lower_edge = upper_edge;
                upper_edge = lower_edge * f32::powf(2.0, OCT_FRAC);
            }
            // only count the value if its in the range we care about.
            if freq > lower_edge {
                running_total += self.fft_mag[value_index];
            }
            // increment the index.
            value_index += 1;
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use circular_buffer::CircularBuffer;
    use rust_dsp::dbfs_to_linear;

    #[test]
    fn test_fft_with_known_sine_wave() {
        // Test parameters
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 1000.0; // 1 kHz sine wave
        const AMPLITUDE: f32 = 0.5;

        // Create FftMgr
        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate sine wave test signal
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            let sample = AMPLITUDE * phase.sin();
            buffer.push_back(sample);
        }

        // Run FFT with smoothing
        let result = fft_mgr.fft_with_smoothing(buffer.as_slices());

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

        let energy_tolerance = 3.0;
        assert!(
            (max_magnitude - linear_to_dbfs(AMPLITUDE)).abs() < energy_tolerance,
            "Expected peak {} dB is not close to peak {} dB",
            max_magnitude,
            linear_to_dbfs(AMPLITUDE),
        );
        println!("expected peak_freq: {TEST_FREQUENCY:.2} peak_freq {peak_freq:.2}");
        println!("expected_max_mag: {:.2} max_mag {:.2}", linear_to_dbfs(AMPLITUDE), max_magnitude);
    }

    #[test]
    fn test_fft_with_low_frequency() {
        // Test with low frequency sine wave (60 Hz)
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 100.0;
        const AMPLITUDE: f32 = 0.5;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate low frequency sine wave
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            let sample = AMPLITUDE * phase.sin();
            buffer.push_back(sample);
        }

        let result = fft_mgr.fft_with_smoothing(buffer.as_slices());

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

        println!("expected peak_freq: {TEST_FREQUENCY:.2} peak_freq {peak_freq:.2}");
        println!("expected_max_mag: {:.2} max_mag {:.2}", linear_to_dbfs(AMPLITUDE), max_magnitude);

        // Check that peak is near the test frequency
        let freq_tolerance = 10.0;
        assert!(
            (peak_freq - TEST_FREQUENCY).abs() < freq_tolerance,
            "Peak frequency {peak_freq} Hz is not close to expected {TEST_FREQUENCY} Hz"
        );

        let energy_tolerance = 3.0;
        assert!(
            (max_magnitude - linear_to_dbfs(AMPLITUDE)).abs() < energy_tolerance,
            "Expected peak {} dB is not close to peak {} dB",
            max_magnitude,
            linear_to_dbfs(AMPLITUDE),
        );
    }

    #[test]
    fn test_fft_with_silence() {
        // Test with silence (all zeros)
        const SAMPLE_RATE: f32 = 48000.0;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate silence
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for _ in 0..BUFFER_SIZE {
            buffer.push_back(0.0);
        }

        let result = fft_mgr.fft_with_smoothing(buffer.as_slices());

        let mut max_magnitude = f32::NEG_INFINITY;

        for freq_value in &result {
            if freq_value.magnitude > max_magnitude {
                max_magnitude = freq_value.magnitude;
            }
        }

        println!("silence max_mag {max_magnitude:.2}");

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

    #[test]
    fn check_no_energy_is_lost() {
        // Test with low frequency sine wave (60 Hz)
        const SAMPLE_RATE: f32 = 48000.0;
        const TEST_FREQUENCY: f32 = 60.0; // 60 Hz sine wave
        const AMPLITUDE: f32 = 1.0;

        let mut fft_mgr = FftMgr::new(SAMPLE_RATE);

        // Generate low frequency sine wave
        let mut buffer = CircularBuffer::<BUFFER_SIZE, f32>::boxed();
        for i in 0..BUFFER_SIZE {
            let phase = TWO_PI * TEST_FREQUENCY * (i as f32) / SAMPLE_RATE;
            let sample = AMPLITUDE * phase.sin();
            buffer.push_back(sample);
        }

        let result = fft_mgr.fft_with_smoothing(buffer.as_slices());

        assert!(!result.is_empty(), "FFT result should not be empty");

        let sum = linear_to_dbfs(result.iter().map(|v| dbfs_to_linear(v.magnitude)).sum::<f32>());

        let expected = linear_to_dbfs(AMPLITUDE);
        println!("Expected {expected:.2} sum {sum:.2}");
        let energy_tolerance = 3.0;
        assert!(
            (expected - sum).abs() < energy_tolerance,
            "Expected Energy {expected} dB is not close to sum {sum} dB",
        );
    }
}
