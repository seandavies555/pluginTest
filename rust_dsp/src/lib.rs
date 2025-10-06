pub mod filter;

use num::complex::ComplexFloat;
use realfft::RealFftPlanner;
const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

pub fn generate_sine_wave(length_ms: usize, freq: f32, sample_rate: u32) -> Vec<f32> {
    let mut results = Vec::new();

    let length_samples: usize = sample_rate as usize * length_ms / 1000;

    for i in 0..=length_samples {
        let time = i as f32 / sample_rate as f32;
        let y = f32::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

pub fn generate_sine_wave_samples(length_samples: usize, freq: f32, sample_rate: f32) -> Vec<f32> {
    let mut results = Vec::new();

    for i in 0..length_samples {
        let time = i as f32 / sample_rate;
        let y = f32::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

// hann/hanning window.
pub fn apply_window(signal: &[f32]) -> Vec<f32> {
    let mut windowed = Vec::new();

    for i in 0..signal.len() {
        let thing = 1.0 - f32::cos(TWO_PI * i as f32 / signal.len() as f32);
        windowed.push(signal[i] * thing);
    }

    windowed
}

pub fn fft_audio(audio: &[f32], sample_rate: f32) -> Vec<FreqValue> {
    // make a planner
    let mut planner = RealFftPlanner::<f32>::new();

    let mut windowed_values = apply_window(audio);

    let planned_fft = planner.plan_fft_forward(audio.len());

    let mut spectrum = planned_fft.make_output_vec();

    planned_fft.process(&mut windowed_values, &mut spectrum).unwrap();

    let freq_increment = (sample_rate / 2.0) / (spectrum.len() - 1) as f32;

    spectrum
        .iter()
        .enumerate()
        .map(|(i, linear_value)| FreqValue {
            freq: i as f32 * freq_increment,
            // divide by spectrum length or audio length?
            magnitude: 20.0 * f32::log10(linear_value.abs() / spectrum.len() as f32),
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct FreqValue {
    pub freq: f32,
    pub magnitude: f32,
}
