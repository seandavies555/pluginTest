use chain::FilterChain;
use circular_buffer::CircularBuffer;
use filter::ParametricFilter;
use nih_plug::prelude::*;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub mod filter;

pub mod chain;

const FILTERS_PER_CHAIN: usize = 5;

const FILTERS_TO_GENERATE: usize = 100;

const CIRCULAR_BUFFER_SIZE: usize = 48000 * 10;

#[derive(Debug, Default)]
pub struct GrandOperator {
    filter_pool: HashMap<Uuid, ParametricFilter>,

    aux_circular_buffers: Vec<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,

    audio_circular_buffers: Vec<circular_buffer::CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,

    current_chain: Option<FilterChain>,

    audio_io_layout: Option<AudioIOLayout>,
}

impl GrandOperator {
    pub fn new() -> Self {
        let mut filter_pool = HashMap::default();

        for _ in 0..FILTERS_TO_GENERATE {
            let filter = ParametricFilter::new_random();
            let _ = filter_pool.insert(filter.id, filter);
        }

        Self {
            filter_pool,
            aux_circular_buffers: vec![],
            audio_circular_buffers: vec![],
            current_chain: None,
            audio_io_layout: None,
        }
    }

    pub fn initialize(&mut self, audio_io_layout: &AudioIOLayout) {
        if let Some(input_channels) = audio_io_layout.main_input_channels {
            for _ in 0..input_channels.get() {
                self.audio_circular_buffers.push(CircularBuffer::new());
            }
        }
        if let Some(aux_inputs) = audio_io_layout.aux_input_ports.first() {
            for _ in 0..aux_inputs.get() {
                self.aux_circular_buffers.push(CircularBuffer::new());
            }
        }
        self.audio_io_layout = Some(*audio_io_layout)
    }

    pub fn get_chain(&mut self) -> FilterChain {
        let mut filter_ids = HashSet::default();

        for _ in 0..FILTERS_PER_CHAIN {
            let filter = ParametricFilter::new_random();
            let _ = filter_ids.insert(filter.id);
            let _ = self.filter_pool.insert(filter.id, filter);
        }

        FilterChain { id: Uuid::new_v4(), filter_ids }
    }

    pub fn supply_audio<'a>(
        &mut self,
        audio: &[&'a mut [f32]],
        aux_inputs: &[&'a mut [f32]],
        num_samples: usize,
    ) -> Option<FilterChain> {
        self.compare_aux_with_audio(audio, aux_inputs, num_samples);

        self.apply_current_filters_to_audio(audio, num_samples);

        None
    }

    fn compare_aux_with_audio<'a>(
        &mut self,
        audio: &[&'a mut [f32]],
        aux_inputs: &[&'a mut [f32]],
        _num_samples: usize,
    ) {
        for (i, aux) in aux_inputs.iter().enumerate() {
            let aux_buffer = self.aux_circular_buffers.get_mut(i).unwrap();
            aux_buffer.extend_from_slice(aux);
        }
        for (i, audio) in audio.iter().enumerate() {
            let audio_buffer = self.audio_circular_buffers.get_mut(i).unwrap();
            audio_buffer.extend_from_slice(audio);
        }
    }

    fn apply_current_filters_to_audio(&mut self, _audio: &[&mut [f32]], _num_samples: usize) {
        if let Some(ref _chain) = self.current_chain {
            todo!()
        }
    }
}
