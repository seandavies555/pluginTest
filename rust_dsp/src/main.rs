use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::FilterType;
use rust_dsp::{fft_audio, generate_sine_wave_samples};

const SAMPLE_RATE: f64 = 44100.0;
const TEST_FREQ: f64 = 1000.0;
const TEST_Q: f64 = 2.0;
const TEST_GAIN: f64 = 0.0;
const LENGTH_SECONDS: f64 = 1.0 / 25.0;

pub fn main() {
    let mut filter = Filter::new(TEST_Q, TEST_FREQ, TEST_GAIN, SAMPLE_RATE, FilterType::Bell, 1);

    let mut values =
        generate_sine_wave_samples((LENGTH_SECONDS * SAMPLE_RATE) as usize, TEST_FREQ, SAMPLE_RATE);

    for value in values.iter_mut() {
        *value = filter.supply_sample(*value, 0);
    }

    let returned = fft_audio(&values, SAMPLE_RATE);

    for value in &returned {
        println!("{value:?}");
    }
    let max = returned.iter().reduce(|a, b| if a.value > b.value { a } else { b }).unwrap();
    print!("max {max:?}");
}
