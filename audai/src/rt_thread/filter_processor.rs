use nih_plug::prelude::*;
use rust_dsp::filter::chain::{FilterChain, FilterChainTaps};
use std::mem;
use std::sync::mpsc;

/// Matches `AudaiParams::filters_per_chain` maximum so taps never need to allocate on the RT thread.
pub const MAX_FILTERS_PER_CHAIN: usize = 20;

/// Smooth crossfade duration when swapping candidate filter chains (eliminates clicks/transients).
const CROSSFADE_MS: f32 = 30.0;

/// Manages filter chains and their state across audio channels with click-free crossfading and
/// zero real-time heap allocations.
pub struct FilterProcessor {
    /// Pre-allocated taps for the currently active chain (one per channel, each with
    /// `MAX_FILTERS_PER_CHAIN` taps).
    active_taps: Vec<FilterChainTaps>,
    active_chain: Option<FilterChain>,

    /// Pre-allocated taps for the outgoing chain during a crossfade.
    fading_taps: Vec<FilterChainTaps>,
    fading_chain: Option<FilterChain>,

    crossfade_total_samples: usize,
    crossfade_pos: usize,

    /// Optional channel to recycle retired `FilterChain`s back to the background thread so
    /// deallocation happens off the RT thread.
    recycle_tx: Option<mpsc::Sender<FilterChain>>,
}

impl FilterProcessor {
    pub fn new(num_channels: usize, sample_rate: f32) -> Self {
        Self::new_with_recycler(num_channels, sample_rate, None)
    }

    pub fn new_with_recycler(
        num_channels: usize,
        sample_rate: f32,
        recycle_tx: Option<mpsc::Sender<FilterChain>>,
    ) -> Self {
        let crossfade_total_samples =
            ((sample_rate * CROSSFADE_MS / 1000.0).round() as usize).max(1);
        let active_taps =
            (0..num_channels).map(|_| FilterChainTaps::new(MAX_FILTERS_PER_CHAIN)).collect();
        let fading_taps =
            (0..num_channels).map(|_| FilterChainTaps::new(MAX_FILTERS_PER_CHAIN)).collect();

        Self {
            active_taps,
            active_chain: None,
            fading_taps,
            fading_chain: None,
            crossfade_total_samples,
            crossfade_pos: crossfade_total_samples,
            recycle_tx,
        }
    }

    fn recycle(&self, chain: FilterChain) {
        if let Some(tx) = &self.recycle_tx {
            let _ = tx.send(chain);
        }
    }

    /// Update the filter chain with a click-free crossfade from the previous chain's state to a
    /// freshly reset set of filter taps.
    pub fn update_chain(&mut self, new_chain: FilterChain) {
        // Retire any previously fading chain off the RT thread.
        if let Some(old_fading) = self.fading_chain.take() {
            self.recycle(old_fading);
        }

        if let Some(prev_active) = self.active_chain.take() {
            // Move active chain and its live taps into the outgoing crossfade slot.
            self.fading_chain = Some(prev_active);
            mem::swap(&mut self.active_taps, &mut self.fading_taps);
            for taps in &mut self.active_taps {
                taps.reset();
            }
            self.crossfade_pos = 0;
        } else {
            for taps in &mut self.active_taps {
                taps.reset();
            }
            self.crossfade_pos = self.crossfade_total_samples;
        }

        self.active_chain = Some(new_chain);
    }

    /// Apply the current filter chain (and crossfade if transitioning) to the audio buffer.
    pub fn apply_to_audio(&mut self, audio: &mut Buffer) {
        let Some(active_chain) = self.active_chain.as_ref() else {
            return;
        };

        let active_len = active_chain.filters.len().min(MAX_FILTERS_PER_CHAIN);
        let active_filters = &active_chain.filters[..active_len];

        let num_samples = audio.samples();
        let channels = audio.as_slice();
        let ch_count = channels.len().min(self.active_taps.len());

        if let Some(fading_chain) = self.fading_chain.as_ref()
            && self.crossfade_pos < self.crossfade_total_samples
        {
            let fading_len = fading_chain.filters.len().min(MAX_FILTERS_PER_CHAIN);
            let fading_filters = &fading_chain.filters[..fading_len];
            let total_f = self.crossfade_total_samples as f32;

            for (ch_idx, channel) in channels.iter_mut().take(ch_count).enumerate() {
                let mut pos = self.crossfade_pos;
                for sample in channel.iter_mut().take(num_samples) {
                    let input = *sample;
                    let new_out = self.active_taps[ch_idx].process_sample(input, active_filters);
                    if pos < self.crossfade_total_samples {
                        let old_out =
                            self.fading_taps[ch_idx].process_sample(input, fading_filters);
                        let alpha = pos as f32 / total_f;
                        *sample = old_out * (1.0 - alpha) + new_out * alpha;
                        pos += 1;
                    } else {
                        *sample = new_out;
                    }
                }
            }

            self.crossfade_pos =
                (self.crossfade_pos + num_samples).min(self.crossfade_total_samples);
            if self.crossfade_pos >= self.crossfade_total_samples
                && let Some(done_chain) = self.fading_chain.take()
            {
                self.recycle(done_chain);
            }
        } else {
            for (ch_idx, channel) in channels.iter_mut().take(ch_count).enumerate() {
                self.active_taps[ch_idx].process_samples(channel, active_filters);
            }
        }
    }

    /// Get the ID of the current chain, if one exists.
    pub fn chain_id(&self) -> Option<uuid::Uuid> {
        self.active_chain.as_ref().map(|c| c.id)
    }
}
