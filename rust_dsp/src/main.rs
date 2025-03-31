use rust_dsp::generate_sine_wave_samples;
use rust_dsp::{fft_audio, filter_design::FilterType, Filter};

pub fn main() {
    let test_freq: f64 = 1000.0;

    let sample_rate = 44100.0;

    let mut filter = Filter::new(2.0, test_freq, 0.0, sample_rate, FilterType::Bell);

    let mut values = generate_sine_wave_samples((sample_rate / 25.00) as usize, test_freq, sample_rate as _);

    for value in values.iter_mut() {
        *value = filter.supply_sample(*value);
    }

    let returned = fft_audio(&values, sample_rate);

    for value in &returned {
        println!("{:?}", value);
    }
    let max = returned.iter().reduce(|a, b| if a.value > b.value { a } else { b }).unwrap();
    print!("max {:?}", max);
}
