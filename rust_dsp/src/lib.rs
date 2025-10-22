use num::Signed;
use std::f32;

pub mod filter;

const MIN_DB: f32 = -144.0;

pub const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}

pub fn linear_to_dbfs(linear_value: f32) -> f32 {
    let linear_value = 20.0 * f32::log10(linear_value);

    if !linear_value.is_normal() {
        if linear_value.is_infinite() {
            if linear_value.is_positive() {
                return 0.0;
            }
            return MIN_DB;
        } else if linear_value.is_nan() {
            return MIN_DB;
        }
    }
    linear_value
}

pub fn dbfs_to_linear(value: f32) -> f32 {
    f32::powf(10.0, value / 20.0)
}
