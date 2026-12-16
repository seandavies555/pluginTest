use crate::FreqValue;
use serde::{Deserialize, Serialize};

const TARGET_PIVOT_HZ: f32 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TargetCurve {
    pub tilt_db_per_octave: f32,
}

impl Default for TargetCurve {
    fn default() -> Self {
        Self { tilt_db_per_octave: 0.0 }
    }
}

impl TargetCurve {
    pub fn gain_at_freq(self, freq: f32) -> f32 {
        if self.tilt_db_per_octave.abs() < 1e-5 || freq <= 0.0 {
            return 0.0;
        }
        let octaves_from_pivot = (freq / TARGET_PIVOT_HZ).log2();
        self.tilt_db_per_octave * octaves_from_pivot
    }

    pub fn points(self, min_f: u32, max_f: u32, values_per_octave: u32) -> Vec<FreqValue> {
        if min_f == 0 || max_f <= min_f || values_per_octave == 0 {
            return Vec::new();
        }
        let octaves = (max_f as f32 / min_f as f32).log2();
        let count = (octaves * values_per_octave as f32).round() as usize;
        let min_f_f32 = min_f as f32;
        let max_f_f32 = max_f as f32;

        (0..=count)
            .map(|i| {
                let freq =
                    (min_f_f32 * 2.0_f32.powf(i as f32 / values_per_octave as f32)).min(max_f_f32);
                FreqValue { freq, magnitude: self.gain_at_freq(freq) }
            })
            .collect()
    }
}
