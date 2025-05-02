use std::collections::HashMap;
use std::f32;

use buffer_zone::BufferZone;
use chain::FilterChain;
use nih_plug::prelude::*;
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use uuid::Uuid;

pub mod buffer_zone;
pub mod chain;

const FILTERS_PER_CHAIN: usize = 5;

#[allow(dead_code)]
const CHAINS_PER_GENERATION: usize = 20;
const TWO_PI: f32 = f32::consts::PI * 2.0;

pub struct AudioProcessor {
    /// Contains all filters that can be made part of a chain.
    #[allow(dead_code)]
    filter_pool: HashMap<Uuid, FilterDesign>,

    buffer_zone: BufferZone,

    /// Contains all chains currently in use.
    #[allow(dead_code)]
    chain_pool: HashMap<Uuid, FilterChain>,

    /// Contains the currently being applied filter chain.
    current_chain: Option<FilterChain>,

    /// Current audio io layout.
    audio_io_layout: AudioIOLayout,

    /// Current buffer config.
    buffer_config: BufferConfig,

    counter: u32,
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(audio_io_layout: AudioIOLayout, buffer_config: BufferConfig) -> Self {
        let no_aux = match audio_io_layout.aux_input_ports.first() {
            Some(no) => no.get() as usize,
            None => 2,
        };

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

            buffer_zone: BufferZone::new(no_aux),
            chain_pool: HashMap::default(),
            current_chain: Some(initial_chain),
            audio_io_layout,
            buffer_config,
            counter: 0,
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(
        &mut self,
        audio: &mut Buffer,
        aux_inputs: &mut AuxiliaryBuffers,
    ) -> Option<f32> {
        self.buffer_zone.push_audio_to_buffers(audio, aux_inputs, self.counter);
        self.counter += 1;

        // Generate a score for the currently active chain based on how well the aux inputs match
        // the previous audio outputted.
        let result = match self.counter % 128 == 0 {
            true => Some(self.buffer_zone.compare_aux_with_audio(self.buffer_config.sample_rate)),
            false => None,
        };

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
}
