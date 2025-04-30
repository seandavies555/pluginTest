use std::collections::HashMap;
use std::f32;
use std::sync::Arc;

use chain::FilterChain;
use circular_buffer::{CircularBuffer, Iter};
use nih_plug::prelude::*;
use realfft::num_complex::ComplexFloat;
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use uuid::Uuid;

pub mod chain;

const FILTERS_PER_CHAIN: usize = 5;

#[allow(dead_code)]
const CHAINS_PER_GENERATION: usize = 20;
const TWO_PI: f32 = f32::consts::PI * 2.0;
const CIRCULAR_BUFFER_SIZE: usize = 48000 * 10;

pub struct AudioProcessor {
    /// Contains all filters that can be made part of a chain.
    #[allow(dead_code)]
    filter_pool: HashMap<Uuid, FilterDesign>,

    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<Box<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,

    /// Contains all chains currently in use.
    #[allow(dead_code)]
    chain_pool: HashMap<Uuid, FilterChain>,

    /// Contains the currently being applied filter chain.
    current_chain: Option<FilterChain>,

    /// Current audio io layout.
    audio_io_layout: AudioIOLayout,

    /// Current buffer config.
    buffer_config: BufferConfig,
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(audio_io_layout: AudioIOLayout, buffer_config: BufferConfig) -> Self {
        let mut aux_circular_buffers = vec![];

        if let Some(aux_inputs) = audio_io_layout.aux_input_ports.first() {
            for _ in 0..aux_inputs.get() {
                aux_circular_buffers.push(CircularBuffer::boxed());
            }
        }
        // We should maybe assert we have the same number of input and output channels.
        let input_channels = audio_io_layout.main_input_channels.map_or(2, |v| v.get());

        // Just something so that we know its working.
        let initial_chain = FilterChain {
            id: Uuid::new_v4(),
            filters: Vec::from([Filter::new(
                0.7,
                1000.0,
                -20.0,
                buffer_config.sample_rate as f64,
                FilterType::Bell,
                input_channels as _,
            )]),
        };

        Self {
            filter_pool: HashMap::default(),
            aux_circular_buffers,
            ref_audio_mono_buffer: CircularBuffer::boxed(),
            chain_pool: HashMap::default(),
            current_chain: Some(initial_chain),
            audio_io_layout,
            buffer_config,
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) -> f32 {
        self.push_audio_to_buffers(audio, aux_inputs);

        // Generate a score for the currently active chain based on how well the aux inputs match
        // the previous audio outputted.
        let result = self.compare_aux_with_audio();

        // Apply the currently active chain to the audio.
        self.apply_current_filters_to_audio(audio);

        result
    }

    fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        if let Some(chain) = self.current_chain.as_mut() {
            for channel_samples in audio.iter_samples() {
                for (channel_no, sample) in channel_samples.into_iter().enumerate() {
                    *sample = chain.supply_sample(*sample, channel_no)
                }
            }
        }
    }

    pub(crate) fn regen_filters(&mut self) {
        let channels = unsafe {
            self.audio_io_layout.main_input_channels.unwrap_or(NonZeroU32::new_unchecked(2))
        };

        let chain = FilterChain::new_random_filters(
            FILTERS_PER_CHAIN,
            self.buffer_config.sample_rate as f64,
            channels.get() as usize,
        );

        self.current_chain = Some(chain);
    }

    fn push_audio_to_buffers(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        for (i, aux) in aux_inputs.inputs.iter().enumerate() {
            if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                aux_buffer.extend_from_slice(&aux.as_slice_immutable().concat());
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

    fn fft_and_make_readable(
        &self,
        stuff: Iter<f32>,
        planned_fft: &Arc<dyn RealToComplex<f32>>,
    ) -> Vec<FreqValue> {
        let mut windowed_values = apply_window(stuff);
        let fs = self.buffer_config.sample_rate;
        let mut spectrum = planned_fft.make_output_vec();
        planned_fft.process(&mut windowed_values, &mut spectrum).unwrap();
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

    fn compare_aux_with_audio(&mut self) -> f32 {
        // make a planner
        let mut planner = RealFftPlanner::<f32>::new();

        let fs = self.buffer_config.sample_rate;
        let planned_fft = planner.plan_fft_forward(fs as _);

        let mut aux_spectrums = Vec::new();

        for aux_channel in self.aux_circular_buffers.iter() {
            aux_spectrums.push(self.fft_and_make_readable(aux_channel.iter(), &planned_fft));
        }

        let ref_spectrum =
            self.fft_and_make_readable(self.ref_audio_mono_buffer.iter(), &planned_fft);

        let ref_avg = get_avg(&ref_spectrum);

        for aux_spectrum in aux_spectrums.iter_mut() {
            let diff = ref_avg - get_avg(aux_spectrum);

            for value in aux_spectrum.iter_mut() {
                value.value += diff as f32;
            }
        }

        let mut total_score = 0.0;
        for spectrum in aux_spectrums.iter() {
            let mut score = 0.0;
            for (i, value) in spectrum.iter().enumerate() {
                score += f32::abs(value.value - ref_spectrum[i].value);
            }
            score /= spectrum.len() as f32;
            total_score += score;
        }

        total_score /= aux_spectrums.len() as f32;
        println!("total score is {total_score}dB");
        total_score
    }
}

fn get_avg(thing: &[FreqValue]) -> f64 {
    let mut ref_avg = 0.0;

    for value in thing.iter() {
        ref_avg += value.value as f64;
    }

    ref_avg /= thing.len() as f64;
    ref_avg
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct FreqValue {
    pub freq: f32,
    pub value: f32,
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
