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
    fs: f32,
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
        for _ in 0..spectrum.len() {
            db_values.push(FreqValue { freq: 0.0, magnitude: 0.0 });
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
            fs,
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

    // todo performance optimise this, maybe we precalculate the freqs.
    fn convert_to_freqvalue(&mut self) {
        let freq_increment = (self.fs / 2.0) / (self.spectrum.len() - 1) as f32;

        for (i, linear_value) in self.spectrum.iter().enumerate() {
            let db_value = linear_to_dbfs(linear_value.abs() / self.spectrum.len() as f32);
            self.db_values[i] = FreqValue { freq: i as f32 * freq_increment, magnitude: db_value };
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
