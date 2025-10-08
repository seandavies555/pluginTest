use std::f32;

use num::Signed;

pub mod filter;

pub const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}

pub fn linear_to_dbfs(value: f32) -> f32 {
    const MIN_DB: f32 = -144.0;
    // todo this seems also very slow, explicit vector?
    let no = 20.0 * f32::log10(value);

    if !no.is_normal() {
        if no.is_infinite() {
            if no.is_positive() {
                return 0.0;
            }
            return MIN_DB;
        } else if no.is_nan() {
            return MIN_DB;
        }
    }
    no
}

pub fn dbfs_to_linear(value: f32) -> f32 {
    f32::powf(10.0, value / 20.0)
}
