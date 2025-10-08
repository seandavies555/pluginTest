use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::FreqValue;
use crate::filter::FilterTaps;
use crate::filter::filter_design::FilterDesign;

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
        let octaves_to_span = f32::log2(max_f as f32 / min_f as f32);
        let values_float = octaves_to_span * values_per_octave as f32;
        let values = values_float.round() as usize;

        let mut freqs = vec![];

        for i in 0..values {
            let power = i as f32 * (1.0 / values_per_octave as f32);
            let freq = 20.0 * f32::powf(2.0, power);
            let response = self.get_transfer_function_at_f(freq);
            freqs.push(FreqValue { freq, magnitude: response });
        }

        freqs
    }

    fn get_transfer_function_at_f(&self, f: f32) -> f32 {
        let mut sum = 0.0;
        for filter in &self.filters {
            let value = filter.get_response_at_f(f);
            sum += value;
        }
        sum
    }
}

/// A chain of filter taps for a single audio channel
pub struct FilterChainTaps {
    pub taps: Vec<FilterTaps>,
}

impl FilterChainTaps {
    /// Create a new filter chain with the specified number of filters
    pub fn new(num_filters: usize) -> Self {
        // TODO: fix allocation
        Self { taps: vec![FilterTaps::new(); num_filters] }
    }

    /// Process a sample through all filters in sequence
    pub fn process_sample(&mut self, sample: f32, filter_designs: &[FilterDesign]) -> f32 {
        let mut sample = sample;

        for (filter_taps, filter_design) in self.taps.iter_mut().zip(filter_designs.iter()) {
            sample = filter_taps.supply_sample_with_design(sample, filter_design);
        }
        sample
    }
}
