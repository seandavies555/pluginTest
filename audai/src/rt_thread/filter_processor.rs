use nih_plug::prelude::*;
use rust_dsp::filter::chain::{FilterChain, FilterChainTaps};

/// Manages filter chains and their state across audio channels
pub(crate) struct FilterProcessor {
    /// Filter chain taps for each audio channel
    channel_taps: Vec<FilterChainTaps>,

    current_chain: Option<FilterChain>,

    num_channels: usize,
}

impl FilterProcessor {
    pub fn new(num_channels: usize) -> Self {
        Self { channel_taps: vec![], current_chain: None, num_channels }
    }

    /// Update the filter chain, preserving filter state when possible
    pub fn update_chain(&mut self, new_chain: FilterChain) {
        let num_filters = new_chain.filters.len();

        // Preserve existing taps if chain size matches, otherwise reinitialize
        if self.need_to_reinitialise(num_filters) {
            // TODO: fix allocation
            // Reinitialize taps: one FilterChainTaps per channel
            self.channel_taps = Vec::new();
            for _ in 0..self.num_channels {
                // TODO: fix allocation
                self.channel_taps.push(FilterChainTaps::new(num_filters));
            }
        }
        // If sizes match, keep existing taps to preserve filter state

        self.current_chain = Some(new_chain);
    }

    fn need_to_reinitialise(&self, num_filters: usize) -> bool {
        self.channel_taps.is_empty()
            || self.channel_taps[0].taps.len() != num_filters
            || self.channel_taps.len() != self.num_channels
    }

    /// Apply the current filter chain to the audio buffer
    pub fn apply_to_audio(&mut self, audio: &mut Buffer) {
        let Some(chain) = self.current_chain.as_ref() else {
            return;
        };

        for (channel_no, channel) in audio.as_slice().iter_mut().enumerate() {
            for sample in channel.iter_mut() {
                *sample = self.channel_taps[channel_no].process_sample(*sample, &chain.filters);
            }
        }
    }

    /// Get the ID of the current chain, if one exists
    pub fn chain_id(&self) -> Option<uuid::Uuid> {
        self.current_chain.as_ref().map(|c| c.id)
    }
}
