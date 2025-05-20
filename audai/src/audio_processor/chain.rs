use rust_dsp::FreqValue;
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::FilterDesign;
use uuid::Uuid;

#[derive(Debug, Default, Clone)]
pub struct FilterChain {
    #[allow(dead_code)]
    pub id: Uuid,

    pub filters: Vec<Filter>,
}

impl FilterChain {
    pub fn new_from_filters(filters: Vec<Filter>) -> Self {
        Self { id: Uuid::new_v4(), filters }
    }

    pub fn new_random_filters(no_filters: usize, sample_rate: f64, channels: usize) -> Self {
        let mut filters: Vec<Filter> = Default::default();
        for _ in 0..no_filters {
            let filter_design = FilterDesign::new_random(sample_rate);

            let filter = Filter::new_from_existing_design(filter_design, channels as u32);
            filters.push(filter);
        }

        Self { id: Uuid::new_v4(), filters }
    }

    pub fn supply_sample(&mut self, sample: f32, channel: usize) -> f32 {
        let mut sample_2 = sample as f64;

        for filter in self.filters.iter_mut() {
            sample_2 = filter.supply_sample(sample_2, channel);
        }
        sample_2 as f32
    }

    #[allow(unused_variables)]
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
            let freq = f32::powf(min_f as f32, 1.0 + i as f32 * values_per_octave as f32);
            let response = self.get_transfer_function_at_f(freq);
            freqs.push(FreqValue { freq: freq as f64, value: response as f64 })
        }

        freqs
    }

    fn get_transfer_function_at_f(&self, f: f32) -> f32 {
        let mut sum = 0.0;
        for filter in self.filters.iter() {
            let value = filter.get_response_at_f(f as f64);
            sum += value as f32;
        }
        sum
    }
}
