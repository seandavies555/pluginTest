use std::f32;

pub mod filter;

pub const MIN_DB: f32 = -144.0;

pub const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}

pub fn linear_to_dbfs(linear_value: f32) -> f32 {
    if !linear_value.is_finite() || linear_value <= 0.0 {
        return MIN_DB;
    }
    let db = 20.0 * f32::log10(linear_value);
    if !db.is_finite() {
        return MIN_DB;
    }
    db.max(MIN_DB)
}

pub fn power_to_dbfs(power_value: f32) -> f32 {
    if !power_value.is_finite() || power_value <= 0.0 {
        return MIN_DB;
    }
    let db = 10.0 * f32::log10(power_value);
    if !db.is_finite() {
        return MIN_DB;
    }
    db.max(MIN_DB)
}

pub fn dbfs_to_linear(value: f32) -> f32 {
    f32::powf(10.0, value / 20.0)
}
