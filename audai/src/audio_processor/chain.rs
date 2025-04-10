use rust_dsp::Filter;
use uuid::Uuid;

#[derive(Debug, Default, Clone)]
pub struct FilterChain {
    pub id: Uuid,

    pub filters: Vec<Filter>,
}

impl FilterChain {
    pub fn supply_sample(&mut self, sample: f32, channel: usize) -> f32 {
        let mut sample_2 = sample as f64;

        for filter in self.filters.iter_mut() {
            sample_2 = filter.supply_sample(sample_2, channel);
        }
        sample_2 as f32
    }
}
