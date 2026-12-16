use crate::FreqValue;
use crate::biquad::{FilterDesign, FilterTaps};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FilterChain {
    pub id: Uuid,
    pub filters: Vec<FilterDesign>,
}

impl FilterChain {
    pub fn new_from_filters(mut filters: Vec<FilterDesign>) -> Self {
        filters.sort_by(|a, b| a.freq.total_cmp(&b.freq));
        Self { id: Uuid::new_v4(), filters }
    }

    pub fn flat() -> Self {
        Self { id: Uuid::new_v4(), filters: Vec::new() }
    }

    #[must_use]
    pub fn with_sample_rate(&self, sample_rate: f32) -> Self {
        Self {
            id: self.id,
            filters: self.filters.iter().map(|f| f.with_sample_rate(sample_rate)).collect(),
        }
    }

    pub fn get_transfer_function(
        &self,
        min_f: u32,
        max_f: u32,
        values_per_octave: u32,
    ) -> Vec<FreqValue> {
        if min_f == 0 || max_f <= min_f || values_per_octave == 0 {
            return Vec::new();
        }

        let octaves_to_span = (max_f as f32 / min_f as f32).log2();
        let values = (octaves_to_span * values_per_octave as f32).round() as usize;

        let mut freqs = Vec::with_capacity(values + 1);
        let min_f_f32 = min_f as f32;
        let max_f_f32 = max_f as f32;

        for i in 0..=values {
            let power = i as f32 / values_per_octave as f32;
            let freq = (min_f_f32 * 2.0_f32.powf(power)).min(max_f_f32);
            let magnitude = self.get_response_at_f(freq);
            freqs.push(FreqValue { freq, magnitude });
        }

        freqs
    }

    pub fn get_response_at_f(&self, freq: f32) -> f32 {
        self.filters.iter().map(|f| f.get_response_at_f(freq)).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChannelMode {
    #[default]
    Linked,
    DualMono,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StereoFilterChain {
    pub id: Uuid,
    pub mode: ChannelMode,
    pub left: FilterChain,
    pub right: FilterChain,
}

impl Default for StereoFilterChain {
    fn default() -> Self {
        Self::linked(FilterChain::flat())
    }
}

impl StereoFilterChain {
    pub fn linked(chain: FilterChain) -> Self {
        Self { id: chain.id, mode: ChannelMode::Linked, right: chain.clone(), left: chain }
    }

    pub fn dual_mono(left: FilterChain, right: FilterChain) -> Self {
        Self { id: Uuid::new_v4(), mode: ChannelMode::DualMono, left, right }
    }

    pub const fn for_channel(&self, channel_index: usize) -> &FilterChain {
        match self.mode {
            ChannelMode::Linked => &self.left,
            ChannelMode::DualMono => {
                if channel_index.is_multiple_of(2) {
                    &self.left
                } else {
                    &self.right
                }
            }
        }
    }

    #[must_use]
    pub fn with_sample_rate(&self, sample_rate: f32) -> Self {
        Self {
            id: self.id,
            mode: self.mode,
            left: self.left.with_sample_rate(sample_rate),
            right: self.right.with_sample_rate(sample_rate),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FilterChainTaps {
    pub taps: Vec<FilterTaps>,
}

impl FilterChainTaps {
    pub fn new(capacity: usize) -> Self {
        Self { taps: vec![FilterTaps::new(); capacity] }
    }

    pub fn reset(&mut self) {
        for tap in &mut self.taps {
            tap.reset();
        }
    }

    #[inline]
    pub fn process_sample(&mut self, mut sample: f32, filter_designs: &[FilterDesign]) -> f32 {
        for (tap, design) in self.taps.iter_mut().zip(filter_designs.iter()) {
            sample = tap.process_sample(sample, design);
        }
        sample
    }

    pub fn process_slice(&mut self, samples: &mut [f32], filter_designs: &[FilterDesign]) {
        for (tap, design) in self.taps.iter_mut().zip(filter_designs.iter()) {
            tap.process_slice(samples, design);
        }
    }
}
