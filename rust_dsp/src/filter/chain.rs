use crate::FreqValue;
use crate::filter::design::FilterDesign;
use crate::filter::taps::FilterTaps;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FilterChain {
    pub id: Uuid,

    pub filters: Vec<FilterDesign>,
}

impl FilterChain {
    pub fn new_from_filters(filters: Vec<FilterDesign>) -> Self {
        Self { id: Uuid::new_v4(), filters }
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

        let octaves_to_span = f32::log2(max_f as f32 / min_f as f32);
        let values = (octaves_to_span * values_per_octave as f32).round() as usize;

        let mut freqs = Vec::with_capacity(values + 1);
        let min_f_f32 = min_f as f32;
        let max_f_f32 = max_f as f32;

        for i in 0..=values {
            let power = i as f32 / values_per_octave as f32;
            let freq = (min_f_f32 * f32::powf(2.0, power)).min(max_f_f32);
            let response = self.get_transfer_function_at_f(freq);
            freqs.push(FreqValue { freq, magnitude: response });
        }

        freqs
    }

    pub fn get_transfer_function_at_f(&self, f: f32) -> f32 {
        let mut sum = 0.0;
        for filter in &self.filters {
            sum += filter.get_response_at_f(f);
        }
        sum
    }
}

/// A chain of filter taps for a single audio channel
#[derive(Debug, Clone)]
pub struct FilterChainTaps {
    pub taps: Vec<FilterTaps>,
}

impl FilterChainTaps {
    /// Create a new filter chain with the specified number of filters
    pub fn new(num_filters: usize) -> Self {
        Self { taps: vec![FilterTaps::new(); num_filters] }
    }

    /// Zero all filter state taps without reallocating.
    pub fn reset(&mut self) {
        for tap in &mut self.taps {
            tap.reset();
        }
    }

    /// Process a single sample through all filters in sequence.
    #[inline]
    pub fn process_sample(&mut self, mut sample: f32, filter_designs: &[FilterDesign]) -> f32 {
        for (filter_taps, filter_design) in self.taps.iter_mut().zip(filter_designs.iter()) {
            sample = filter_taps.process_sample(sample, filter_design);
        }
        sample
    }

    /// Process a slice of samples through all filters in sequence.
    pub fn process_samples(&mut self, samples: &mut [f32], filter_designs: &[FilterDesign]) {
        for (filter_taps, filter_design) in self.taps.iter_mut().zip(filter_designs.iter()) {
            filter_taps.supply_samples_with_design(samples, filter_design);
        }
    }
}
