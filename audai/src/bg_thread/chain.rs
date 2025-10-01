use rust_dsp::FreqValue;
use rust_dsp::filter::FilterWithTaps;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct FilterChain {
    pub id: Uuid,

    pub filters: Vec<FilterWithTaps>,
}

impl FilterChain {
    pub fn new_from_filters(filters: Vec<FilterWithTaps>) -> Self {
        Self { id: Uuid::new_v4(), filters }
    }

    pub fn supply_sample(&mut self, sample: f32, channel: usize) -> f32 {
        let mut sample_2 = sample;

        for filter in &mut self.filters {
            sample_2 = filter.supply_sample(sample_2, channel);
        }
        sample_2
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
            freqs.push(FreqValue { freq, value: response });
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
