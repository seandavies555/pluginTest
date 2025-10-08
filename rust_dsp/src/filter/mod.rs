use filter_design::{FilterDesign, FilterType};
use serde::{Deserialize, Serialize};
pub mod chain;
pub mod filter_design;
#[cfg(test)]
mod tests;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterWithTaps {
    pub design: FilterDesign,

    pub channel_taps: Vec<FilterTaps>,
}

impl FilterWithTaps {
    pub fn new(
        q: f32,
        freq: f32,
        gain: f32,
        sample_rate: f32,
        filter_type: FilterType,
        channels: usize,
    ) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { channel_taps, design: FilterDesign::new(q, freq, gain, sample_rate, filter_type) }
    }

    /// Create a new filter that uses an existing `FilterDesign`.
    pub fn new_from_existing_design(filter_design: FilterDesign, channels: u32) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { design: filter_design, channel_taps }
    }

    /// Supply a sample to the filter on a given channel, will return the output value of the
    /// filter.
    pub fn supply_samples(&mut self, samples: &mut [f32], channel: usize) {
        self.channel_taps[channel].supply_samples_with_design(samples, &self.design);
    }

    pub fn design(&self) -> &FilterDesign {
        &self.design
    }

    /// Get the magnitude in dB of the frequency response at the requested frequency.
    pub fn get_response_at_f(&self, freq: f32) -> f32 {
        self.design.get_response_at_f(freq)
    }

    pub fn replace_coeffs(&mut self, filter_design: FilterDesign) {
        self.design = filter_design;
    }

    pub fn replace_taps(&mut self, filter_taps: Vec<FilterTaps>) {
        self.channel_taps = filter_taps;
    }
}

// TODO: Performance optimization - copy filter coefficients (b0, b1, b2, a1, a2) directly into
// FilterTaps to eliminate pointer chasing through FilterDesign reference on every sample.
// Update coefficients when filter design changes rather than dereferencing on every sample.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FilterTaps {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Default for FilterTaps {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterTaps {
    pub fn new() -> Self {
        Self { x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }

    fn supply_sample_with_design(&mut self, sample: f32, design: &FilterDesign) -> f32 {
        let y0 = design.b0 * sample + design.b1 * self.x1 + design.b2 * self.x2
            - design.a1 * self.y1
            - design.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = sample;

        self.y2 = self.y1;
        self.y1 = y0;
        y0
    }
    pub fn supply_samples_with_design(&mut self, samples: &mut [f32], design: &FilterDesign) {
        for sample in samples {
            *sample = self.supply_sample_with_design(*sample, design);
        }
    }
}
