use filter_design::{FilterDesign, FilterType};

pub mod filter_design;
use num::complex::ComplexFloat;
use realfft::RealFftPlanner;
const TWO_PI: f64 = 2.0 * std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct Filter {
    filter_design: FilterDesign,

    channel_taps: Vec<FilterTaps>,
}
#[derive(Debug, Clone, Copy)]
pub struct FilterTaps {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Default for FilterTaps {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterTaps {
    pub fn new() -> Self {
        Self { x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
}

impl Filter {
    pub fn new(q: f64, freq: f64, gain: f64, sample_rate: f64, filter_type: FilterType, channels: usize) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { channel_taps, filter_design: FilterDesign::new(q, freq, gain, sample_rate, filter_type) }
    }

    pub fn new_from_existing_design(filter_design: FilterDesign, channels: u32) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { filter_design, channel_taps }
    }

    pub fn supply_sample(&mut self, sample: f64, channel: usize) -> f64 {
        let taps = match self.channel_taps.get_mut(channel) {
            Some(taps) => taps,
            None => {
                let no_we_have = self.channel_taps.len();
                let no_we_need = channel + 1 - no_we_have;
                for _ in 0..no_we_need {
                    self.channel_taps.push(FilterTaps::new())
                }
                self.channel_taps.get_mut(channel).unwrap()
            }
        };

        let y0 = self.filter_design.b0 * sample + self.filter_design.b1 * taps.x1 + self.filter_design.b2 * taps.x2
            - self.filter_design.a1 * taps.y1
            - self.filter_design.a2 * taps.y2;
        taps.x2 = taps.x1;
        taps.x1 = sample;

        taps.y2 = taps.y1;
        taps.y1 = y0;
        return y0;
    }
    pub fn get_response_at_f(&self, freq: f64) -> f64 {
        self.filter_design.get_response_at_f(freq)
    }
}

pub fn generate_sine_wave(length_ms: usize, freq: f64, sample_rate: u32) -> Vec<f64> {
    let mut results = Vec::new();

    let length_samples: usize = sample_rate as usize * length_ms / 1000;

    for i in 0..=length_samples {
        let time = i as f64 / sample_rate as f64;
        let y = f64::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

pub fn generate_sine_wave_samples(length_samples: usize, freq: f64, sample_rate: u32) -> Vec<f64> {
    let mut results = Vec::new();

    for i in 0..length_samples {
        let time = i as f64 / sample_rate as f64;
        let y = f64::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

// hann/hanning window.
pub fn apply_window(signal: &[f64]) -> Vec<f64> {
    let mut windowed = Vec::new();

    for i in 0..signal.len() {
        let thing = 1.0 - f64::cos(TWO_PI * i as f64 / signal.len() as f64);
        windowed.push(signal[i] * thing);
    }

    windowed
}

pub fn fft_audio(audio: &[f64], sample_rate: f64) -> Vec<FreqValue> {
    // make a planner
    let mut planner = RealFftPlanner::<f64>::new();

    let mut windowed_values = apply_window(audio);

    let planned_fft = planner.plan_fft_forward(audio.len());

    let mut spectrum = planned_fft.make_output_vec();

    planned_fft.process(&mut windowed_values, &mut spectrum).unwrap();

    let freq_increment = (sample_rate / 2.0) / (spectrum.len() - 1) as f64;

    spectrum
        .iter()
        .enumerate()
        .map(|(i, linear_value)| FreqValue {
            freq: i as f64 * freq_increment,
            // divide by spectrum length or audio length?
            value: 20.0 * f64::log10(linear_value.abs() / spectrum.len() as f64),
        })
        .collect()
}

#[derive(Debug)]
pub struct FreqValue {
    pub freq: f64,
    pub value: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANNELS: usize = 1;
    const CHANNEL: usize = 0;

    fn get_db_from_ratio(ratio: f64) -> f64 {
        20.0 * f64::log10(ratio)
    }

    mod low_pass {
        use super::*;
        #[test]
        fn no_effect_far_below_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 1000.0;
            let filter_q = 2.0;
            let sine_freq = 10.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::LowPass, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
        }

        #[test]
        fn large_affect_far_above_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 50.0;
            let filter_q = 2.0;
            let sine_freq = 5000.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::LowPass, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            assert!(measured_change < -60.0, "measured change was {measured_change}");
        }
    }

    mod high_pass {
        use super::*;
        #[test]
        fn large_effect_far_below_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 1000.0;
            let filter_q = 2.0;
            let sine_freq = 10.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::HighPass, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);
            assert!(measured_change < -60.0, "measured change was {measured_change}");
        }

        #[test]
        fn no_effect_far_above_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 50.0;
            let filter_q = 2.0;
            let sine_freq = 5000.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::HighPass, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);
            assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
        }
    }

    mod low_shelf {
        use super::*;
        #[test]
        fn gains_correctly_far_from_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 1000.0;
            let filter_q = 2.0;
            let sine_freq = 10.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::LowShelf, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            let measured_diff = filter_gain - measured_change;

            assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
        }

        #[test]
        fn no_effect_far_above_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 50.0;
            let filter_q = 2.0;
            let sine_freq = 5000.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::LowShelf, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            assert!(measured_change.abs() < 0.005, "measured change was {}", measured_change.abs());
        }
    }

    mod high_shelf {
        use super::*;
        #[test]
        fn gains_correctly_far_from_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 10.0;
            let filter_q = 2.0;
            let sine_freq = 1000.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::HighShelf, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            let measured_diff = filter_gain - measured_change;

            assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
        }

        #[test]
        fn no_effect_far_below_freq() {
            let sample_rate = 44100.0;
            let filter_gain = -6.0;
            let filter_freq = 5000.0;
            let filter_q = 2.0;
            let sine_freq = 50.0;

            let mut filter =
                Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::HighShelf, CHANNELS);

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            assert!(measured_change.abs() < 0.005, "measured change was {}", measured_change.abs());
        }
    }

    mod bell {
        use super::*;
        #[test]
        fn silence_stays_silence() {
            let sample_rate = 44100.0;
            let filter_gain = -5.0;
            let filter_freq = 1000.0;
            let filter_q = 2.0;

            let mut filter = Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::Bell, CHANNELS);

            let mut silence = Vec::new();
            for _i in 0..1000 {
                silence.push(0.0);
            }
            let mut results: Vec<f64> = Vec::new();

            for value in &silence {
                results.push(filter.supply_sample(*value, CHANNEL));
            }

            assert_eq!(results, silence);
        }

        #[test]
        fn has_expected_effect_at_center() {
            let sample_rate = 88200.0;
            let filter_gain = -6.0;
            let filter_freq = 5512.5;
            let filter_q = 2.0;

            let inputs = generate_sine_wave(1000, filter_freq, sample_rate as u32);

            let mut filter = Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::Bell, CHANNELS);

            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            let measured_diff = filter_gain - measured_change;

            assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
        }

        #[test]
        fn far_from_center_not_affected() {
            let sample_rate = 88200.0;

            let filter_gain = 6.0;
            let filter_freq = 10000.0;
            let filter_q = 2.0;
            let sine_freq = filter_freq / 100.0;

            let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);

            let mut filter = Filter::new(filter_q, filter_freq, filter_gain, sample_rate, FilterType::Bell, CHANNELS);

            let mut outputs: Vec<f64> = Vec::new();

            for value in &inputs {
                outputs.push(filter.supply_sample(*value, CHANNEL));
            }

            let in_sum: f64 = inputs.iter().map(|v| v.abs()).sum();
            let out_sum: f64 = outputs.iter().map(|v| v.abs()).sum();
            let measured_change = get_db_from_ratio(out_sum / in_sum);

            assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
        }
    }
}
