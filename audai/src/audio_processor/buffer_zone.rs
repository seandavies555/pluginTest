use std::sync::Arc;
use std::time::Instant;

use circular_buffer::{CircularBuffer, Iter};
use nih_plug::prelude::*;
use realfft::num_complex::ComplexFloat;
use realfft::{RealFftPlanner, RealToComplex};

use super::TWO_PI;
pub const CIRCULAR_BUFFER_SIZE: usize = 44100;

pub struct BufferZone {
    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<Box<CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,
}

impl BufferZone {
    pub fn new(no_aux_buffers: usize) -> Self {
        let mut aux_circular_buffers = vec![];

        for _ in 0..no_aux_buffers {
            aux_circular_buffers.push(CircularBuffer::boxed());
        }

        Self { aux_circular_buffers, ref_audio_mono_buffer: CircularBuffer::boxed() }
    }

    pub fn push_audio_to_buffers(
        &mut self,
        audio: &mut Buffer,
        aux_inputs: &mut AuxiliaryBuffers,
        counter: u32,
    ) {
        if counter % 128 == 0 {
            let thing = aux_inputs.inputs.len();
            nih_log!("aux inputs length is {thing}");
            for (i, thing) in aux_inputs.inputs.iter_mut().enumerate() {
                let channels = thing.channels();
                let samples = thing.samples();
                nih_log!(
                    "aux input {i} has {channels} channels and {samples} samples per channels"
                );
                for (j, channel_samples) in thing.iter_samples().enumerate() {
                    let length = channel_samples.len();
                    nih_log!("length of channel samples for {j} is {length}");
                }
            }
        }
        for (i, aux) in aux_inputs.inputs.iter_mut().enumerate() {
            if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                for channel_samples in aux.iter_samples() {
                    for sample in channel_samples {
                        // TODO, extremely wrong
                        aux_buffer.extend_from_slice(&[*sample]);
                    }
                }
            }
        }

        for channel_samples in audio.iter_samples() {
            let mut avg: f32 = 0.0;
            let length = channel_samples.len();
            for sample in channel_samples {
                avg += *sample;
            }
            self.ref_audio_mono_buffer.push_back(avg / length as f32);
        }
    }

    pub fn compare_aux_with_audio(&mut self, fs: f32) -> f32 {
        nih_log!("compare aux with audio being run");
        let beginning = Instant::now();

        // make a planner
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(fs as _);

        let mut aux_spectrums = Vec::new();

        for aux_channel in self.aux_circular_buffers.iter() {
            aux_spectrums.push(self.fft_and_make_readable(aux_channel.iter(), &planned_fft, fs));
        }
        let elapsed1 = beginning.elapsed().as_millis();
        nih_log!("elapsed 1 is {}", elapsed1);

        let ref_spectrum =
            self.fft_and_make_readable(self.ref_audio_mono_buffer.iter(), &planned_fft, fs);

        let ref_avg = get_avg(&ref_spectrum);
        let elapsed2 = beginning.elapsed().as_millis();
        nih_log!("elapsed 2 is {}", elapsed2);
        for aux_spectrum in aux_spectrums.iter_mut() {
            let diff = ref_avg - get_avg(aux_spectrum);
            nih_log!("ref avg = {} diff = {}", ref_avg, diff);

            for value in aux_spectrum.iter_mut() {
                value.value += diff as f32;
            }
        }
        let elapsed3 = beginning.elapsed().as_millis();
        nih_log!("elapsed 3 is {}", elapsed3);

        let mut total_score = 0.0;
        for aux_spectrum in aux_spectrums.iter() {
            let mut score = 0.0;
            for (i, value) in aux_spectrum.iter().enumerate() {
                score += f32::abs(value.value - ref_spectrum[i].value);
            }
            nih_log!("score is {}, aux spectrum length is {}", score, aux_spectrum.len());
            score /= aux_spectrum.len() as f32;
            total_score += score;
        }
        let elapsed4 = beginning.elapsed().as_millis();
        nih_log!("elapsed 4 is {}", elapsed4);

        total_score /= aux_spectrums.len() as f32;
        nih_log!("total score is {total_score}dB, no of aux spectrums is {}", aux_spectrums.len());
        nih_log!("");
        total_score
    }

    fn fft_and_make_readable(
        &self,
        stuff: Iter<f32>,
        planned_fft: &Arc<dyn RealToComplex<f32>>,
        fs: f32,
    ) -> Vec<FreqValue> {
        let mut windowed_values = apply_window(stuff);

        let mut spectrum = planned_fft.make_output_vec();
        let result = planned_fft.process(&mut windowed_values, &mut spectrum);
        nih_log!("result of fft process is {:?}", result);
        let freq_increment = (fs / 2.0) / (spectrum.len() - 1) as f32;
        spectrum
            .iter()
            .enumerate()
            .map(|(i, linear_value)| FreqValue {
                freq: i as f32 * freq_increment,
                // divide by spectrum length or audio length?
                value: 20.0 * f32::log10(linear_value.abs() / spectrum.len() as f32),
            })
            .collect()
    }
}

// hann/hanning window.
pub fn apply_window(iterator: Iter<f32>) -> Vec<f32> {
    let length = iterator.len();
    let mut windowed = Vec::with_capacity(length);

    for (i, value) in iterator.enumerate() {
        let thing = 1.0 - f32::cos(TWO_PI * i as f32 / length as f32);
        windowed.push(value * thing);
    }

    windowed
}

fn get_avg(thing: &[FreqValue]) -> f64 {
    let mut ref_avg = 0.0;

    for value in thing.iter() {
        ref_avg += value.value as f64;
    }
    nih_log!("get avg, ref_avg = {}, thing len is {}", ref_avg, thing.len());

    ref_avg /= thing.len() as f64;
    ref_avg
}
#[derive(Debug)]
#[allow(dead_code)]
pub struct FreqValue {
    pub freq: f32,
    pub value: f32,
}
