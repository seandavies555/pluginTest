use crate::filter::design::FilterDesign;
use serde::{Deserialize, Serialize};

const DENORMAL_THRESHOLD: f64 = 1e-25;

/// Transposed Direct Form II biquad state in `f64` for improved low-frequency numerical accuracy
/// and resistance to coefficient-modulation transients.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FilterTaps {
    z1: f64,
    z2: f64,
}

impl Default for FilterTaps {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterTaps {
    pub const fn new() -> Self {
        Self { z1: 0.0, z2: 0.0 }
    }

    pub const fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, sample: f32, design: &FilterDesign) -> f32 {
        let x = f64::from(sample);
        let y = design.b0 * x + self.z1;
        let next_z1 = design.b1 * x - design.a1 * y + self.z2;
        let next_z2 = design.b2 * x - design.a2 * y;

        self.z1 = if next_z1.abs() < DENORMAL_THRESHOLD { 0.0 } else { next_z1 };
        self.z2 = if next_z2.abs() < DENORMAL_THRESHOLD { 0.0 } else { next_z2 };

        y as f32
    }

    pub fn supply_samples_with_design(&mut self, samples: &mut [f32], design: &FilterDesign) {
        for sample in samples {
            *sample = self.process_sample(*sample, design);
        }
    }
}
