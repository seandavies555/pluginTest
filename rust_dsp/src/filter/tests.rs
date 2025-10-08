use super::*;
use crate::TWO_PI;

const CHANNELS: usize = 1;
const CHANNEL: usize = 0;

fn get_db_from_ratio(ratio: f32) -> f32 {
    20.0 * f32::log10(ratio)
}

fn generate_sine_wave(length_ms: usize, freq: f32, sample_rate: u32) -> Vec<f32> {
    let mut results = Vec::new();

    let length_samples: usize = sample_rate as usize * length_ms / 1000;

    for i in 0..=length_samples {
        let time = i as f32 / sample_rate as f32;
        let y = f32::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

mod low_pass {
    use super::*;
    use crate::filter::FilterWithTaps;
    #[test]
    fn no_effect_far_below_freq() {
        let sample_rate = 44100.0;
        let filter_gain = -6.0;
        let filter_freq = 1000.0;
        let filter_q = 2.0;
        let sine_freq = 10.0;

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::LowPass,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::LowPass,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::HighPass,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::HighPass,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::LowShelf,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::LowShelf,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::HighShelf,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::HighShelf,
            CHANNELS,
        );

        let inputs = generate_sine_wave(1000, sine_freq, sample_rate as u32);
        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::Bell,
            CHANNELS,
        );

        let mut silence = Vec::new();
        for _i in 0..1000 {
            silence.push(0.0);
        }
        let mut results: Vec<f32> = Vec::new();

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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::Bell,
            CHANNELS,
        );

        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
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

        let mut filter = FilterWithTaps::new(
            filter_q,
            filter_freq,
            filter_gain,
            sample_rate,
            FilterType::Bell,
            CHANNELS,
        );

        let mut outputs: Vec<f32> = Vec::new();

        for value in &inputs {
            outputs.push(filter.supply_sample(*value, CHANNEL));
        }

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = get_db_from_ratio(out_sum / in_sum);

        assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
    }
}
