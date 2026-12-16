use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub mod biquad;
pub mod chain;
pub mod delay;
pub mod noise;
pub mod optimizer;
pub mod spectrum;
pub mod target;

pub const MIN_DB: f32 = -144.0;
pub const TWO_PI: f32 = 2.0 * PI;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}

pub fn linear_to_dbfs(linear_value: f32) -> f32 {
    if !linear_value.is_finite() || linear_value <= 0.0 {
        return MIN_DB;
    }
    let db = 20.0 * linear_value.log10();
    if !db.is_finite() {
        return MIN_DB;
    }
    db.max(MIN_DB)
}

pub fn power_to_dbfs(power_value: f32) -> f32 {
    if !power_value.is_finite() || power_value <= 0.0 {
        return MIN_DB;
    }
    let db = 10.0 * power_value.log10();
    if !db.is_finite() {
        return MIN_DB;
    }
    db.max(MIN_DB)
}

pub fn dbfs_to_linear(value: f32) -> f32 {
    10.0_f32.powf(value / 20.0)
}
