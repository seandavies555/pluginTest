pub mod filter;

pub const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}
