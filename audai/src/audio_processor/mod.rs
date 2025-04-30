use std::collections::HashMap;
use std::f32;

use chain::FilterChain;
use circular_buffer::{CircularBuffer, Iter};
use nih_plug::prelude::*;
use realfft::RealFftPlanner;
use realfft::num_complex::ComplexFloat;
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use uuid::Uuid;

pub mod chain;

const FILTERS_PER_CHAIN: usize = 5;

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
        let mut filter_pool = HashMap::default();
        let mut aux_circular_buffers = vec![];

        let mut chain_pool = HashMap::default();

        if let Some(aux_inputs) = audio_io_layout.aux_input_ports.first() {
            for _ in 0..aux_inputs.get() {
                aux_circular_buffers.push(CircularBuffer::boxed());
            }
        }

        let channels = unsafe { audio_io_layout.main_input_channels.unwrap_or(NonZeroU32::new_unchecked(2)) };

        for _ in 0..CHAINS_PER_GENERATION {
            let chain = FilterChain::new_random_filters(
                FILTERS_PER_CHAIN,
                buffer_config.sample_rate as f64,
                channels.get() as usize,
            );

            for filter in chain.get_filters() {
                let _ = filter_pool.insert(filter.design.id, filter.design);
            }

            chain_pool.insert(chain.id, chain);
        }

        let mut initial_filters = Vec::new();

        let filter_design_1 = FilterDesign::new(0.7, 1000.0, -20.0, buffer_config.sample_rate as f64, FilterType::Bell);
        let filter1 = Filter::new_from_existing_design(filter_design_1, 2);
        initial_filters.push(filter1);
        let initial_chain = FilterChain { id: Uuid::new_v4(), filters: initial_filters };

        Self {
            filter_pool,
            aux_circular_buffers,
            ref_audio_mono_buffer: CircularBuffer::boxed(),
            chain_pool,
            current_chain: Some(initial_chain),
            audio_io_layout,
            buffer_config,
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        self.push_audio_to_buffers(audio, aux_inputs);

        // Generate a score for the currently active chain based on how well the aux inputs match the previous audio
        // outputted. self.compare_aux_with_audio();

        // // Apply the currently active chain to the audio.
        self.apply_current_filters_to_audio(audio);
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
        let channels = unsafe { self.audio_io_layout.main_input_channels.unwrap_or(NonZeroU32::new_unchecked(2)) };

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
    #[allow(dead_code)]
    fn compare_aux_with_audio(&mut self) {
        // make a planner
        let mut planner = RealFftPlanner::<f32>::new();
        let planned_fft = planner.plan_fft_forward(48000);

        let mut spectrii = Vec::new();

        for aux_buffer in self.aux_circular_buffers.iter() {
            let mut windowed_values = apply_window(aux_buffer.iter());

            let mut spectrum = planned_fft.make_output_vec();
            planned_fft.process(&mut windowed_values, &mut spectrum).unwrap();
            let freq_increment = (48000.0 / 2.0) / (spectrum.len() - 1) as f32;
            let spectrum_db: Vec<FreqValue> = spectrum
                .iter()
                .enumerate()
                .map(|(i, linear_value)| FreqValue {
                    freq: i as f32 * freq_increment,
                    // divide by spectrum length or audio length?
                    value: 20.0 * f32::log10(linear_value.abs() / spectrum.len() as f32),
                })
                .collect();
            spectrii.push(spectrum_db);
        }

        let mut windowed_ref = apply_window(self.ref_audio_mono_buffer.iter());

        let mut spectrum = planned_fft.make_output_vec();
        planned_fft.process(&mut windowed_ref, &mut spectrum).unwrap();

        let freq_increment = (48000.0 / 2.0) / (spectrum.len() - 1) as f32;
        let spectrum_db_ref: Vec<FreqValue> = spectrum
            .iter()
            .enumerate()
            .map(|(i, linear_value)| FreqValue {
                freq: i as f32 * freq_increment,
                // divide by spectrum length or audio length?
                value: 20.0 * f32::log10(linear_value.abs() / spectrum.len() as f32),
            })
            .collect();

        let mut ref_avg = 0.0;

        for value in spectrum_db_ref.iter() {
            ref_avg += value.value as f64;
        }

        ref_avg /= spectrum_db_ref.len() as f64;

        for spectrum in spectrii.iter_mut() {
            let mut avg = 0.0;

            for value in spectrum.iter() {
                avg += value.value as f64;
            }

            avg /= spectrum.len() as f64;

            let diff = ref_avg - avg;

            for value in spectrum.iter_mut() {
                value.value -= diff as f32;
            }
        }

        let mut total_score = 0.0;
        for spectrum in spectrii.iter() {
            let mut score = 0.0;
            for (i, value) in spectrum.iter().enumerate() {
                score += f32::abs(value.value - spectrum_db_ref[i].value);
            }
            score /= spectrum.len() as f32;
            total_score += score;
        }

        total_score /= spectrii.len() as f32;
        println!("total score is {total_score}dB");
    }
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
