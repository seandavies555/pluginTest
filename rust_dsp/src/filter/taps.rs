use crate::filter::design::FilterDesign;
use serde::{Deserialize, Serialize};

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
