use realfft::RealFftPlanner;

const CORR_FFT_SIZE: usize = 32768;

/// Estimates the acoustic/interface round-trip lag (in samples, `mic` lagging behind `reference`)
/// using GCC-PHAT cross-correlation.
pub fn estimate_delay_samples(
    reference: &[f32],
    mic: &[f32],
    max_delay_samples: usize,
) -> Option<usize> {
    let available = reference.len().min(mic.len());
    if available < CORR_FFT_SIZE {
        return None;
    }

    let ref_tail = &reference[reference.len() - CORR_FFT_SIZE..];
    let mic_tail = &mic[mic.len() - CORR_FFT_SIZE..];

    let mut planner = RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(CORR_FFT_SIZE);
    let c2r = planner.plan_fft_inverse(CORR_FFT_SIZE);

    let mut ref_in = ref_tail.to_vec();
    let mut mic_in = mic_tail.to_vec();
    let mut ref_spec = r2c.make_output_vec();
    let mut mic_spec = r2c.make_output_vec();
    let mut scratch = r2c.make_scratch_vec();

    r2c.process_with_scratch(&mut ref_in, &mut ref_spec, &mut scratch).ok()?;
    r2c.process_with_scratch(&mut mic_in, &mut mic_spec, &mut scratch).ok()?;

    let mut cross_spec = c2r.make_input_vec();
    for ((dst, &r), &m) in cross_spec.iter_mut().zip(ref_spec.iter()).zip(mic_spec.iter()) {
        let prod = m * r.conj();
        let mag = prod.norm().max(1e-6);
        *dst = prod / mag;
    }
    cross_spec[0].im = 0.0;
    if let Some(last) = cross_spec.last_mut() {
        last.im = 0.0;
    }

    let mut corr_time = c2r.make_output_vec();
    let mut inv_scratch = c2r.make_scratch_vec();
    c2r.process_with_scratch(&mut cross_spec, &mut corr_time, &mut inv_scratch).ok()?;

    let search_limit = max_delay_samples.min(CORR_FFT_SIZE / 2);
    let mut best_lag = 0;
    let mut best_val = f32::NEG_INFINITY;
    let mut sum_sq = 0.0_f64;

    for (lag, &val) in corr_time.iter().enumerate().take(search_limit + 1) {
        sum_sq += f64::from(val) * f64::from(val);
        if val > best_val {
            best_val = val;
            best_lag = lag;
        }
    }

    let rms = (sum_sq / (search_limit + 1) as f64).sqrt() as f32;
    if rms <= 0.0 || best_val < rms * 3.0 {
        return None;
    }

    Some(best_lag)
}
