use std::sync::Arc;

use nih_plug::nih_log;
use realfft::num_complex::{Complex32, ComplexFloat};
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::FreqValue;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN};

use crate::bg_thread::linear_to_dbfs;
use crate::rt_thread::TWO_PI;
pub const FFT_SIZE: usize = 16384 * 8;

const SMOOTH_FFT_POINTS_PER_OCTAVE: f32 = 12.0;

const OCT_FRAC: f32 = 1.0 / SMOOTH_FFT_POINTS_PER_OCTAVE;

pub struct FftZone {
    _planner: RealFftPlanner<f32>,

    planned_fft: Arc<dyn RealToComplex<f32>>,

    windowed_values: Vec<f32>,

    spectrum: Vec<Complex32>,
    scratch_vec: Vec<Complex32>,
    fs: f32,
    db_values: Vec<FreqValue>,
}

impl FftZone {
    pub fn new(fs: f32) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(FFT_SIZE);
        let spectrum = planned_fft.make_output_vec();
        let windowed_values = planned_fft.make_input_vec();
        let scratch_vec = planned_fft.make_scratch_vec();
        let mut db_values = Vec::with_capacity(spectrum.len());
        for _ in 0..spectrum.len() {
            db_values.push(FreqValue { freq: 0.0, value: 0.0 });
        }
        Self {
            _planner: planner,
            planned_fft,
            windowed_values,
            spectrum,
            scratch_vec,
            fs,
            db_values,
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
        let length = values.len();

        for (i, value) in values.enumerate() {
            let thing = 0.5 * (1.0 - f32::cos(TWO_PI * i as f32 / length as f32));

            self.windowed_values[i] = value * thing;
        }
    }

    fn convert_to_freqvalue(&mut self) {
        let freq_increment = (self.fs / 2.0) / (self.spectrum.len() - 1) as f32;

        for (i, linear_value) in self.spectrum.iter().enumerate() {
            let db_value = linear_to_dbfs(linear_value.abs() / self.spectrum.len() as f32);
            self.db_values[i] = FreqValue { freq: i as f32 * freq_increment, value: db_value };
        }
    }

    fn smoothen_audio(&mut self) -> Vec<FreqValue> {
        let mut edge_index = 1;
        let mut value_index = 0;
        let mut lower_edge = FC_MIN as f32;
        let mut upper_edge = FC_MIN as f32 * f32::powf(2.0, edge_index as f32 * OCT_FRAC);

        let mut results = Vec::new();
        let mut running_total = 0.0;
        let mut no_averaged = 0;

        while value_index < self.db_values.len() && self.db_values[value_index].freq < FC_MAX as f32
        {
            let value = self.db_values[value_index];

            if value.freq > upper_edge {
                results.push(FreqValue {
                    value: running_total / no_averaged as f32,
                    freq: f32::sqrt(lower_edge * upper_edge),
                });
                running_total = 0.0;
                no_averaged = 0;

                lower_edge = FC_MIN as f32 * f32::powf(2.0, edge_index as f32 * OCT_FRAC);
                edge_index += 1;
                upper_edge = FC_MIN as f32 * f32::powf(2.0, edge_index as f32 * OCT_FRAC);
            } else if value.freq > lower_edge {
                running_total += value.value;
                no_averaged += 1;
                value_index += 1;
            } else {
                value_index += 1;
            }
        }
        // results.push(FreqValue {
        //     value: running_total / no_averaged as f32,
        //     freq: f32::sqrt(lower_edge * upper_edge),
        // });
        results
    }
}
