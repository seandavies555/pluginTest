use chain::FilterChain;
use circular_buffer::CircularBuffer;
use data_cleaning::calculate_score;
use filter::ParametricFilter;
use nih_plug::prelude::*;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub mod filter;

pub mod chain;

mod data_cleaning;

const FILTERS_PER_CHAIN: usize = 5;
const WINDOW_SIZE: usize = 1024;
const CHAINS_PER_GENERATION: usize = 20;
const DELAY_LOOPBACK_SAMPLES: usize = 0;
const CIRCULAR_BUFFER_SIZE: usize = 48000 * 10;

pub struct AudioProcessor {
    /// Contains all filters that can be made part of a chain.
    filter_pool: HashMap<Uuid, ParametricFilter>,

    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,

    /// Contains all chains currently in use.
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
    pub fn new(audio_io_layout: &AudioIOLayout, buffer_config: &BufferConfig) -> Self {
        let mut filter_pool = HashMap::default();
        let mut aux_circular_buffers = vec![];

        let mut chain_pool = HashMap::default();

        if let Some(aux_inputs) = audio_io_layout.aux_input_ports.first() {
            for _ in 0..aux_inputs.get() {
                aux_circular_buffers.push(CircularBuffer::new());
            }
        }

        for _ in 0..CHAINS_PER_GENERATION {
            let mut filters: HashSet<Uuid> = Default::default();
            for _ in 0..FILTERS_PER_CHAIN {
                let filter = ParametricFilter::new_random();
                filters.insert(filter.id);
                let _ = filter_pool.insert(filter.id, filter);
            }
            let chain = FilterChain { id: Uuid::new_v4(), filter_ids: filters };
            chain_pool.insert(chain.id, chain);
        }

        Self {
            filter_pool,
            aux_circular_buffers,
            ref_audio_mono_buffer: CircularBuffer::boxed(),
            chain_pool,
            current_chain: None,
            audio_io_layout: *audio_io_layout,
            buffer_config: *buffer_config,
        }
    }

    /// Supply audio to the audio processor.
    #[allow(dead_code)]
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &[&mut [f32]], num_samples: usize) {
        // self.push_audio_to_buffers(audio, aux_inputs, num_samples);

        // // Generate a score for the currently active chain based on how well the aux inputs match the previous audio outputted.
        // self.compare_aux_with_audio();

        // // Apply the currently active chain to the audio.
        // self.apply_current_filters_to_audio(audio, num_samples);
    }

    fn push_audio_to_buffers(&mut self, audio: &mut Buffer, aux_inputs: &[&mut [f32]], _num_samples: usize) {
        // push the aux audio into the respective buffers.
        for (i, aux) in aux_inputs.iter().enumerate() {
            let aux_buffer = self.aux_circular_buffers.get_mut(i).unwrap();
            aux_buffer.extend_from_slice(aux);
        }
        // push the "reference" audio into the audio buffers.
        let mut mono_audio: Vec<f32> = vec![0.0; audio.samples()];

        for channel_samples in audio.as_slice_immutable() {
            for (i, sample) in channel_samples.iter().enumerate() {
                mono_audio[i] += *sample;
            }
        }

        self.ref_audio_mono_buffer.extend_from_slice(&mono_audio);
    }

    fn compare_aux_with_audio(&mut self) {
        let aux_buffer = self.aux_circular_buffers.first().unwrap();
        let mut ref_audio = vec![];
        let mut aux_audio = vec![];
        let audio_len = self.ref_audio_mono_buffer.len();
        if audio_len > WINDOW_SIZE {
            for i in 0..WINDOW_SIZE {
                ref_audio.push(
                    *self.ref_audio_mono_buffer.get(audio_len - WINDOW_SIZE - DELAY_LOOPBACK_SAMPLES + i).unwrap(),
                );
                aux_audio.push(*aux_buffer.get(audio_len - WINDOW_SIZE + i).unwrap());
            }
        }

        let _score = calculate_score(ref_audio.as_mut_slice(), aux_audio.as_mut_slice());
    }

    fn apply_current_filters_to_audio(&mut self, _audio: &mut Buffer, _num_samples: usize) {
        if let Some(ref _chain) = self.current_chain {
            for id in _chain.filter_ids.iter() {
                if let Some(_filter) = self.filter_pool.get(id) {
                    todo!()
                }
            }
            todo!()
        }
    }
}
