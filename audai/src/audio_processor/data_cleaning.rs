use circular_buffer::Iter;

use super::WINDOW_SIZE;
const TWO_PI: f64 = 2.0 * std::f64::consts::PI;
pub(crate) fn calculate_score(ref_audio: &mut [f32], aux_audio: &mut [f32]) -> f32 {
    // Get the last X seconds of audio from the aux audio buffers.
    // Get X seconds of audio from the reference audio buffers offset back in time by our loopback time.

    let (ref_spectrum, aux_spectrum) = get_normalised_spectrums(ref_audio, aux_audio);

    let mut score = 0.0;
    for (i, value) in ref_spectrum.iter().enumerate() {
        score += f32::abs(value - aux_spectrum[i]);
    }
    score
    // apply windowing to the audio.
    // FFT the audio.
    // Smoothen the FFTs.
    // Optional(subtract the pre measured background audio fft from the measurement fft)
    // Normalise the two ffts to have identical average value.
    // Subtract the measurement from the reference audio.
    // Take the average value of the resulting FFT.
}

fn get_normalised_spectrums(ref_audio: &mut [f32], aux_audio: &mut [f32]) -> (Vec<f32>, Vec<f32>) {
    let ref_spectrum = get_spectrum(ref_audio);
    let aux_spectrum = get_spectrum(aux_audio);
    let vol_diff = get_avg(&ref_spectrum) - get_avg(&aux_spectrum);
    let aux_spectrum_normalised = aux_spectrum.iter().map(|sample| sample + vol_diff).collect();

    (ref_spectrum, aux_spectrum_normalised)
}
fn get_spectrum(audio: &mut [f32]) -> Vec<f32> {
    let mut planner = realfft::RealFftPlanner::<f32>::new();
    let r2c = planner.plan_fft_forward(WINDOW_SIZE);

    let mut spectrum = r2c.make_output_vec();
    let _ = r2c.process(audio, &mut spectrum);

    let mut output = Vec::with_capacity(spectrum.len());

    for (i, value) in spectrum.iter().enumerate() {
        output[i] = 20.0 * f32::log10(value.norm());
    }
    output
}

fn get_avg(spectrum: &[f32]) -> f32 {
    let sum: f32 = spectrum.iter().sum();
    sum / spectrum.len() as f32
}

// hann/hanning window.
pub fn apply_window(iterator: Iter<f32>) -> Vec<f32> {
    let length = iterator.len();
    let mut windowed = Vec::with_capacity(length);

    for (i, value) in iterator.enumerate() {
        let thing = 1.0 - f32::cos(TWO_PI as f32 * i as f32 / length as f32);
        windowed.push(value * thing);
    }

    windowed
}
