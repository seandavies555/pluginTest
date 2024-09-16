use std::collections::{HashMap, HashSet};

use chain::FilterChain;
use circular_buffer::CircularBuffer;
use filter::ParametricFilter;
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
}

impl GrandOperator {
    pub fn new(audio_inputs: usize, aux_inputs: usize) -> Self {
        let mut filter_pool = HashMap::default();

        for _ in 0..FILTERS_TO_GENERATE {
            let filter = ParametricFilter::new_random();
            let _ = filter_pool.insert(filter.id, filter);
        }

        let mut aux_circular_buffers = vec![];
        for _ in 0..aux_inputs {
            aux_circular_buffers.push(CircularBuffer::new())
        }

        let mut audio_circular_buffers = vec![];
        for _ in 0..audio_inputs {
            audio_circular_buffers.push(CircularBuffer::new())
        }

        Self {
            filter_pool,
            aux_circular_buffers,
            audio_circular_buffers,
            current_chain: None,
        }
    }

    pub fn get_chain(&mut self) -> FilterChain {
        let mut filter_ids = HashSet::default();

        for _ in 0..FILTERS_PER_CHAIN {
            let filter = ParametricFilter::new_random();
            let _ = filter_ids.insert(filter.id);
            let _ = self.filter_pool.insert(filter.id, filter);
        }

        FilterChain {
            id: Uuid::new_v4(),
            filter_ids,
        }
    }

    pub fn supply_audio<'a>(
        &mut self,
        audio: &Vec<&'a mut [f32]>,

        aux_inputs: Vec<&'a mut [f32]>,
        num_samples: u32,
    ) -> Option<FilterChain> {
        self.compare_aux_with_audio(audio, aux_inputs, num_samples);

        self.apply_current_filters_to_audio(audio, num_samples);

        None
    }

    fn compare_aux_with_audio<'a>(
        &mut self,
        audio: &Vec<&'a mut [f32]>,

        aux_inputs: Vec<&'a mut [f32]>,
        _num_samples: u32,
    ) {
        for (i, aux) in aux_inputs.iter().enumerate() {
            let aux_buffer = self.aux_circular_buffers.get_mut(i).unwrap();
            aux_buffer.extend_from_slice(*aux);
        }
        for (i, audio) in audio.iter().enumerate() {
            let audio_buffer = self.audio_circular_buffers.get_mut(i).unwrap();
            audio_buffer.extend_from_slice(*audio);
        }
    }

    fn apply_current_filters_to_audio<'a>(
        &mut self,
        _audio: &Vec<&'a mut [f32]>,
        _num_samples: u32,
    ) {
        if let Some(ref _chain) = self.current_chain {
            todo!()
        }
    }
}
