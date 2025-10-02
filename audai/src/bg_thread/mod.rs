use std::f32;
use std::sync::{Arc, mpsc};
use std::thread::sleep;
use std::time::Duration;

use circular_buffer::{CircularBuffer, Iter};
use nih_plug::prelude::*;
use realfft::num_complex::ComplexFloat;
use realfft::num_traits::Signed;
use realfft::{RealFftPlanner, RealToComplex};
use rust_dsp::FreqValue;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN};
use uuid::Uuid;

use crate::AudaiParams;
use crate::bg_thread::filter_zone::FilterZone;
use crate::rt_thread::{AudioProcessorCmd, TWO_PI};
use crate::ui_thread::UiCmd;
pub const SAMPLE_RATE: usize = 48000;
pub const RECORDING_LENGTH: usize = 5;

pub const FFT_SIZE: usize = 16384 * 8;

pub const SAMPLES_UNTIL_BETWEEN_FFT: usize = 16384;
pub const BUFFER_SIZE: usize = RECORDING_LENGTH * SAMPLE_RATE;

pub const RATIO_FOR_OVERLAP: f32 = 1.25;

const DIFF_MAGNIFICATION_POWER: f32 = 2.0;

const SMOOTH_FFT_POINTS_PER_OCTAVE: f32 = 12.0;

const OCT_FRAC: f32 = 1.0 / SMOOTH_FFT_POINTS_PER_OCTAVE;

pub(crate) mod chain;
mod filter_zone;

pub struct BGProcessor {
    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<Box<CircularBuffer<BUFFER_SIZE, f32>>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<CircularBuffer<BUFFER_SIZE, f32>>,

    _planner: RealFftPlanner<f32>,

    planned_fft: Arc<dyn RealToComplex<f32>>,

    fs: f32,

    rx: mpsc::Receiver<BGCmd>,

    samples_since_calc: usize,

    filter_zone: FilterZone,

    ui_tx: mpsc::Sender<UiCmd>,

    #[allow(dead_code)]
    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,

    params: Arc<AudaiParams>,
}

#[derive(Debug)]
pub(crate) enum BGCmd {
    Audio { audio: Vec<Vec<f32>>, aux_inputs: Vec<Vec<f32>>, chain_id: Uuid },
}

impl BGProcessor {
    pub(crate) fn new(
        no_aux_buffers: usize,
        fs: f32,
        rx: mpsc::Receiver<BGCmd>,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
    ) -> Self {
        let mut aux_circular_buffers = vec![];

        for _ in 0..no_aux_buffers {
            let mut circ_buffer = CircularBuffer::boxed();
            circ_buffer.fill(0.0);
            aux_circular_buffers.push(circ_buffer);
        }

        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(FFT_SIZE);

        let mut ref_audio_mono_buffer = CircularBuffer::boxed();
        ref_audio_mono_buffer.fill(0.0);

        let filter_zone = FilterZone::new(fs, audio_processor_tx.clone(), ui_tx.clone());

        Self {
            aux_circular_buffers,
            ref_audio_mono_buffer,
            _planner: planner,
            planned_fft,
            fs,
            rx,
            ui_tx,
            audio_processor_tx,
            samples_since_calc: 0,
            filter_zone,
            params,
        }
    }

    pub fn main(&mut self) {
        loop {
            while let Ok(message) = self.rx.try_recv() {
                match message {
                    BGCmd::Audio { audio, aux_inputs, chain_id } => {
                        self.handle_audio(&audio, &aux_inputs, chain_id);
                    }
                }
            }

            sleep(Duration::from_millis(50));
        }
    }

    pub fn handle_audio(&mut self, audio: &[Vec<f32>], aux_inputs: &[Vec<f32>], chain_id: Uuid) {
        for (i, aux_channel) in aux_inputs.iter().enumerate() {
            if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                aux_buffer.extend_from_slice(aux_channel);
            }
        }

        let mono_audio = convert_to_mono(audio);

        self.ref_audio_mono_buffer.extend_from_slice(&mono_audio);

        // If the chain id related to the audio being passed in doesn't match what we expect. don't
        // use this audio for anything. If evolution is paused we also dont do any calculations.
        if self.filter_zone.check_chain_id(chain_id) && !self.params.paused.value() {
            self.samples_since_calc += mono_audio.len();
            if self.samples_since_calc as f32 > (FFT_SIZE as f32 * RATIO_FOR_OVERLAP) {
                self.compare_aux_with_audio(chain_id);
                self.samples_since_calc -= SAMPLES_UNTIL_BETWEEN_FFT;
            }
        } else {
            self.samples_since_calc = 0;
        }
    }

    pub fn compare_aux_with_audio(&mut self, chain_id: Uuid) {
        let mut aux_spectrums: Vec<Vec<FreqValue>> = self
            .aux_circular_buffers
            .iter()
            .map(|aux_channel| self.fft(aux_channel.range((BUFFER_SIZE - FFT_SIZE)..BUFFER_SIZE)))
            .collect();

        let ref_spectrum =
            self.fft(self.ref_audio_mono_buffer.range((BUFFER_SIZE - FFT_SIZE)..BUFFER_SIZE));

        let ref_avg = get_avg(&ref_spectrum);

        level_match(ref_avg, &mut aux_spectrums);

        let avg_aux_spectrum = get_avg_aux_spectrum(&aux_spectrums);

        let diff_spectrum: Vec<FreqValue> = avg_aux_spectrum
            .iter()
            .enumerate()
            .map(|(i, aux_value)| FreqValue {
                value: aux_value.value - ref_spectrum[i].value,
                freq: aux_value.freq,
            })
            .collect();

        let average_score =
            diff_spectrum.iter().map(|aux_value| f32::abs(aux_value.value)).sum::<f32>()
                / diff_spectrum.len() as f32;

        if let Err(e) = self.filter_zone.supply_filter_score(average_score, chain_id, diff_spectrum)
        {
            nih_log!("failed to supply filter score {:?}", e);
        }

        if let Err(e) = self.ui_tx.send(UiCmd::NewDiff { data: average_score }) {
            nih_log!("failed to send new diff {e:?}");
        }
    }

    fn fft(&self, circ_buffer_iter: Iter<f32>) -> Vec<FreqValue> {
        let mut windowed_values = apply_window(circ_buffer_iter);

        let mut spectrum = self.planned_fft.make_output_vec();
        if let Err(e) = self.planned_fft.process(&mut windowed_values, &mut spectrum) {
            nih_log!("error in fft process {:?}", e);
        }
        let freq_increment = (self.fs / 2.0) / (spectrum.len() - 1) as f32;
        let raw: Vec<FreqValue> = spectrum
            .iter()
            .enumerate()
            .map(|(i, linear_value)| {
                let abs = linear_value.abs();
                let spectrum_len = spectrum.len();
                if spectrum_len == 0 {
                    nih_error!("spectrum length is zero, {i}, {linear_value}");
                }
                let value = linear_to_dbfs(abs / spectrum_len as f32);
                if !value.is_finite() {
                    nih_error!("log is not normal {value}, {i}, {linear_value}");
                }

                FreqValue {
                    freq: i as f32 * freq_increment,
                    // divide by spectrum length or audio length?
                    value,
                }
            })
            .collect();

        // TODO should we be averaging numbers in decibels? I think not. My guess is we need to do
        // the smoothing before conversion to db
        smoothen_fft_octaves(&raw)
    }
}

impl Drop for BGProcessor {
    fn drop(&mut self) {
        nih_log!("buffer zone dropped");
    }
}

fn get_avg_aux_spectrum(aux_spectrums: &[Vec<FreqValue>]) -> Vec<FreqValue> {
    let spectrum_len = aux_spectrums[0].len();

    let mut final_spectrum = Vec::new();

    for i in 0..spectrum_len {
        let mut score = 0.0;
        let mut freq = 0.0;
        for spectrum in aux_spectrums {
            let value = spectrum[i];
            score += value.value;
            freq = value.freq;
        }
        final_spectrum.push(FreqValue { freq, value: score / aux_spectrums.len() as f32 });
    }
    final_spectrum
}

fn level_match(reference_avg: f32, aux_spectrums: &mut [Vec<FreqValue>]) {
    for spectrum in aux_spectrums.iter_mut() {
        let aux_average = get_avg(spectrum);
        let diff = reference_avg - aux_average;

        for value in spectrum.iter_mut() {
            value.value += diff;
        }
    }
}

// hann/hanning window.
pub fn apply_window(iterator: circular_buffer::Iter<f32>) -> Vec<f32> {
    let length = iterator.len();
    let mut windowed = Vec::with_capacity(length);

    for (i, value) in iterator.enumerate() {
        let thing = 0.5 * (1.0 - f32::cos(TWO_PI * i as f32 / length as f32));

        windowed.push(value * thing);
    }

    windowed
}

fn smoothen_fft_octaves(raw_spectrum: &[FreqValue]) -> Vec<FreqValue> {
    let fc_min = FC_MIN;
    let fc_max = FC_MAX;

    let last_step = f32::log2(fc_max as f32 / fc_min as f32);
    let mut edges = vec![];
    let mut edge = 0.0;

    while edge < last_step + OCT_FRAC {
        edges.push(FC_MIN as f32 * f32::powf(2.0, edge));
        edge += OCT_FRAC;
    }

    let mut centres = vec![];
    let mut j = 0;

    // TODO fixme
    for i in 0..(edges.len() - 1) {
        let min = edges[i];
        let max = edges[i + 1];
        let centre = f32::sqrt(min * max);
        let mut no_in_bin = 0;
        let mut running_total = 0.0;
        while j < raw_spectrum.len() && raw_spectrum[j].freq < max {
            let point = raw_spectrum[j];
            if point.freq > min {
                running_total += point.value;
                no_in_bin += 1;
            }
            j += 1;
        }
        centres.push(FreqValue { freq: centre, value: running_total / no_in_bin as f32 });
    }

    centres
}

fn get_avg(thing: &[FreqValue]) -> f32 {
    let mut sum = 0.0;
    let length = thing.len();

    for value in thing {
        if !value.value.is_finite() {
            nih_error!("error in get_avg {} reported as a value", value.value);
        }
        sum += value.value;
    }

    let result = sum / length as f32;
    if !sum.is_finite() | !result.is_finite() {
        nih_error!("error in get_avg, sum {} result {} length {}", sum, result, length);
    }
    result
}

fn linear_to_dbfs(value: f32) -> f32 {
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
const MIN_DB: f32 = -144.0;

fn convert_to_mono(audio: &[Vec<f32>]) -> Vec<f32> {
    let mut output = Vec::new();
    let no_channels = audio.len();
    let no_samples = audio[0].len();
    for i in 0..no_samples {
        let mut avg = 0.0;

        for channel in audio.iter().take(no_channels) {
            avg += channel[i];
        }

        output.push(avg / no_channels as f32);
    }
    output
}
