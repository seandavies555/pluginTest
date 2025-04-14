use rust_dsp::{Filter, filter_design::FilterDesign};
use uuid::Uuid;

#[derive(Debug, Default, Clone)]
pub struct FilterChain {
    pub id: Uuid,

    pub filters: Vec<Filter>,
}

impl FilterChain {
    pub fn new_with_filters(filters: Vec<Filter>) -> Self {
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

    pub fn get_filters(&self) -> Vec<Filter> {
        self.filters.clone()
    }

    pub fn supply_sample(&mut self, sample: f32, channel: usize) -> f32 {
        let mut sample_2 = sample as f64;

        for filter in self.filters.iter_mut() {
            sample_2 = filter.supply_sample(sample_2, channel);
        }
        sample_2 as f32
    }
}
