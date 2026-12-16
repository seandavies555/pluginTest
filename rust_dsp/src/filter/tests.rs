use crate::filter::design::{FilterDesign, FilterType};
use crate::filter::taps::FilterTaps;
use crate::{TWO_PI, linear_to_dbfs};

fn generate_sine_wave(length_ms: usize, freq: f32, fs: u32) -> Vec<f32> {
    let mut results = Vec::new();

    let length_samples: usize = fs as usize * length_ms / 1000;

    for i in 0..=length_samples {
        let time = i as f32 / fs as f32;
        let y = f32::sin(TWO_PI * freq * time);
        results.push(y);
    }

    results
}

mod low_pass {
    use super::*;

    #[test]
    fn no_effect_far_below_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 1000.0;
        let q = 2.0;
        let sine_freq = 10.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::LowPass);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
    }

    #[test]
    fn large_affect_far_above_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 50.0;
        let q = 2.0;
        let sine_freq = 5000.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::LowPass);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        assert!(measured_change < -60.0, "measured change was {measured_change}");
    }
}

mod high_pass {
    use super::*;
    #[test]
    fn large_effect_far_below_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 1000.0;
        let q = 2.0;
        let sine_freq = 10.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::HighPass);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);
        assert!(measured_change < -60.0, "measured change was {measured_change}");
    }

    #[test]
    fn no_effect_far_above_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 50.0;
        let q = 2.0;
        let sine_freq = 5000.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::HighPass);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);
        assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
    }
}

mod low_shelf {
    use super::*;
    #[test]
    fn gains_correctly_far_from_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 1000.0;
        let q = 2.0;
        let sine_freq = 10.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::LowShelf);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        let measured_diff = gain - measured_change;

        assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
    }

    #[test]
    fn no_effect_far_above_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 50.0;
        let q = 2.0;
        let sine_freq = 5000.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::LowShelf);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        assert!(measured_change.abs() < 0.005, "measured change was {}", measured_change.abs());
    }
}

mod high_shelf {

    use super::*;
    #[test]
    fn gains_correctly_far_from_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 10.0;
        let q = 2.0;
        let sine_freq = 1000.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::HighShelf);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        let measured_diff = gain - measured_change;

        assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
    }

    #[test]
    fn no_effect_far_below_freq() {
        let fs = 44100.0;
        let gain = -6.0;
        let filter_freq = 5000.0;
        let q = 2.0;
        let sine_freq = 50.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::HighShelf);

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);
        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        assert!(measured_change.abs() < 0.005, "measured change was {}", measured_change.abs());
    }
}

mod bell {
    use super::*;

    #[test]
    fn silence_stays_silence() {
        let fs = 44100.0;
        let gain = -5.0;
        let filter_freq = 1000.0;
        let q = 2.0;

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::Bell);

        let mut silence = Vec::new();
        for _i in 0..1000 {
            silence.push(0.0);
        }

        let mut results: Vec<f32> = silence.clone();

        taps.supply_samples_with_design(&mut results, &design);

        assert_eq!(results, silence);
    }

    #[test]
    fn has_expected_effect_at_center() {
        let fs = 88200.0;
        let gain = -6.0;
        let filter_freq = 5512.5;
        let q = 2.0;

        let inputs = generate_sine_wave(1000, filter_freq, fs as u32);

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::Bell);

        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        let measured_diff = gain - measured_change;

        assert!(measured_diff.abs() < 0.005, "measured diff was {}", measured_diff.abs());
    }

    #[test]
    fn far_from_center_not_affected() {
        let fs = 88200.0;

        let gain = 6.0;
        let filter_freq = 10000.0;
        let q = 2.0;
        let sine_freq = filter_freq / 100.0;

        let inputs = generate_sine_wave(1000, sine_freq, fs as u32);

        let mut taps = FilterTaps::new();

        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::Bell);

        let mut outputs: Vec<f32> = inputs.clone();

        taps.supply_samples_with_design(&mut outputs, &design);

        let in_sum: f32 = inputs.iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs.iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        assert!(measured_change.abs() < 0.005, "measured change was {measured_change}");
    }

    #[test]
    fn low_freq_at_high_sample_rate_accurate() {
        let fs = 96000.0;
        let gain = -6.0;
        let filter_freq = 25.0;
        let q = 2.0;

        // 2 seconds of 25 Hz sine wave at 96 kHz
        let inputs = generate_sine_wave(2000, filter_freq, fs as u32);
        let mut taps = FilterTaps::new();
        let design = FilterDesign::new(q, filter_freq, gain, fs, FilterType::Bell);

        let mut outputs = inputs.clone();
        taps.supply_samples_with_design(&mut outputs, &design);

        // Measure steady-state second half
        let half = inputs.len() / 2;
        let in_sum: f32 = inputs[half..].iter().map(|v| v.abs()).sum();
        let out_sum: f32 = outputs[half..].iter().map(|v| v.abs()).sum();
        let measured_change = linear_to_dbfs(out_sum / in_sum);

        let measured_diff = (gain - measured_change).abs();
        assert!(measured_diff < 0.05, "measured diff at 25Hz/96kHz was {measured_diff}");
    }
}

mod chain {
    use super::*;
    use crate::filter::chain::FilterChain;

    #[test]
    fn transfer_function_respects_min_f() {
        let design = FilterDesign::new(2.0, 500.0, -6.0, 48000.0, FilterType::Bell);
        let chain = FilterChain::new_from_filters(vec![design]);

        let tf = chain.get_transfer_function(100, 1600, 12);
        assert!(!tf.is_empty());
        assert!((tf.first().unwrap().freq - 100.0).abs() < 0.01);
        assert!((tf.last().unwrap().freq - 1600.0).abs() < 0.01);
    }
}
