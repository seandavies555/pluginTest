use std::f32;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::thread::sleep;
use std::time::Duration;

use circular_buffer::CircularBuffer;
use nih_plug::prelude::*;
use realfft::num_traits::Signed;
use rust_dsp::FreqValue;
use uuid::Uuid;

use crate::AudaiParams;
use crate::bg_thread::fft_mgr::{FFT_SIZE, FftMgr};
use crate::bg_thread::filter_mgr::FilterMgr;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;

pub const RECORDING_LENGTH: usize = 5;

pub const SAMPLES_UNTIL_BETWEEN_FFT: usize = 16384;
pub const BUFFER_SIZE: usize = RECORDING_LENGTH * 96000;

pub const RATIO_FOR_OVERLAP: f32 = 1.25;

mod fft_mgr;
pub mod filter_mgr;

pub struct BGProcessor {
    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<Box<CircularBuffer<BUFFER_SIZE, f32>>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<CircularBuffer<BUFFER_SIZE, f32>>,

    audio_rx: triple_buffer::Output<AudioToBg>,

    samples_since_calc: usize,

    filter_zone: FilterMgr,

    ui_tx: mpsc::Sender<UiCmd>,

    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,

    params: Arc<AudaiParams>,

    fft_zone: FftMgr,

    settings_changed: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
pub struct AudioToBg {
    pub audio: Vec<Vec<f32>>,
    pub audio_samples: usize,
    pub aux_inputs: Vec<Vec<f32>>,
    pub aux_samples: usize,
    pub chain_id: Option<Uuid>,
    pub counter: usize,
}

impl BGProcessor {
    pub fn new(
        no_aux_buffers: usize,
        fs: f32,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
        audio_rx: triple_buffer::Output<AudioToBg>,
        settings_changed: Arc<AtomicBool>,
    ) -> Self {
        let mut aux_circular_buffers = vec![];

        for _ in 0..no_aux_buffers {
            let mut circ_buffer = CircularBuffer::boxed();
            circ_buffer.fill(0.0);
            aux_circular_buffers.push(circ_buffer);
        }

        let mut ref_audio_mono_buffer = CircularBuffer::boxed();
        ref_audio_mono_buffer.fill(0.0);

        let filter_zone =
            FilterMgr::new(fs, audio_processor_tx.clone(), ui_tx.clone(), (&params).into());

        Self {
            aux_circular_buffers,
            ref_audio_mono_buffer,
            audio_rx,
            settings_changed,
            ui_tx,
            audio_processor_tx,
            samples_since_calc: 0,
            filter_zone,
            params,
            fft_zone: FftMgr::new(fs),
        }
    }

    pub fn main(&mut self) {
        loop {
            if self.updated_audio_available() {
                self.handle_new_audio();
            }

            // If settings have been changed, we need to deal with it.
            if self.settings_changed.load(std::sync::atomic::Ordering::SeqCst) {
                println!("resetting filter zone");
                self.initialise_settings();
            }

            sleep(Duration::from_millis(10));
        }
    }

    fn initialise_settings(&mut self) {
        self.settings_changed.store(false, std::sync::atomic::Ordering::SeqCst);

        self.filter_zone = FilterMgr::new(
            self.filter_zone.fs,
            self.audio_processor_tx.clone(),
            self.ui_tx.clone(),
            (&self.params).into(),
        );
        self.samples_since_calc = 0;
    }

    pub fn updated_audio_available(&mut self) -> bool {
        let prev_counter = self.audio_rx.peek_output_buffer().counter;
        let updated = self.audio_rx.update();
        let new_counter = self.audio_rx.peek_output_buffer().counter;
        let diff = new_counter - prev_counter;
        if diff > 1 {
            nih_log!("Missed audio buffer, diff was {}", diff);
        }
        updated
    }

    pub fn handle_new_audio(&mut self) {
        let buffer = self.audio_rx.peek_output_buffer();
        let new_samples = buffer.audio_samples;
        let aux_inputs = &buffer.aux_inputs;
        let audio = &buffer.audio;

        // Push the microphone audio into the right buffer.
        for (i, aux_channel) in aux_inputs.iter().enumerate() {
            if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                aux_buffer.extend_from_slice(&aux_channel[0..new_samples]);
            }
        }

        // Create mono audio by averaging the input channels and dividing by the number of them.
        // Iterator that yields samples from all channels at each position.
        // Iterates from 0..no_samples
        let mono_audio = (0..new_samples).map(|sample_idx| {
            // Iterate across the list of channels, returning the nth sample from each.
            let nth_samples = audio.iter().map(|channel| channel[sample_idx]);
            // Sum the nth samples, and divide by how many samples we summed to avoid going over 1.
            nth_samples.sum::<f32>() / audio.len() as f32
        });

        // Push the mono audio into the buffer.
        self.ref_audio_mono_buffer.extend(mono_audio);

        // Don't do anything else if the buffer has no chain id.
        let Some(chain_id) = buffer.chain_id else { return };

        // If the audio coming in used the filters we expect, and we are not paused in our
        // evolution.
        if self.filter_zone.chain_id_matches(chain_id) && !self.params.paused.value() {
            self.samples_since_calc += new_samples;
        }

        if (self.samples_since_calc as f32) < (FFT_SIZE as f32 * RATIO_FOR_OVERLAP) {
            // we dont yet have enough samples for a calculation.
            return;
        }

        let (score, chain_id, diff_spectrum) = self.generate_score(chain_id);

        match self.filter_zone.supply_filter_score(score, chain_id, diff_spectrum) {
            Ok(Some(new_chain)) => {
                self.samples_since_calc = 0;
                self.filter_zone.set_new_chain(&new_chain);
            }
            Ok(None) => self.samples_since_calc -= SAMPLES_UNTIL_BETWEEN_FFT,
            Err(e) => {
                self.samples_since_calc -= SAMPLES_UNTIL_BETWEEN_FFT;
                nih_log!("error in supply filter score {}", e);
            }
        }
    }

    pub fn generate_score(&mut self, chain_id: Uuid) -> (f32, Uuid, Vec<FreqValue>) {
        // Get the spectrums for each aux channel.
        let mut aux_spectrums: Vec<Vec<FreqValue>> = self
            .aux_circular_buffers
            .iter()
            .map(|aux_channel| {
                self.fft_zone
                    .fft_with_smoothing(aux_channel.range((BUFFER_SIZE - FFT_SIZE)..BUFFER_SIZE))
            })
            .collect();

        // Get the spectrum for the reference audio.
        let ref_spectrum = self.fft_zone.fft_with_smoothing(
            self.ref_audio_mono_buffer.range((BUFFER_SIZE - FFT_SIZE)..BUFFER_SIZE),
        );

        // Match the average levels of the reference and aux spectrums.
        level_match(&ref_spectrum, &mut aux_spectrums);

        let avg_aux_spectrum = get_avg_aux_spectrum(&aux_spectrums);

        let diff_spectrum: Vec<FreqValue> = avg_aux_spectrum
            .iter()
            .enumerate()
            .map(|(i, aux_value)| FreqValue {
                magnitude: aux_value.magnitude - ref_spectrum[i].magnitude,
                freq: aux_value.freq,
            })
            .collect();

        let score = diff_spectrum
            .iter()
            .map(|aux_value| f32::powf(f32::abs(aux_value.magnitude), 2.0))
            .sum::<f32>()
            / diff_spectrum.len() as f32;

        (score, chain_id, diff_spectrum)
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
            score += value.magnitude;
            freq = value.freq;
        }
        final_spectrum.push(FreqValue { freq, magnitude: score / aux_spectrums.len() as f32 });
    }
    final_spectrum
}

fn level_match(reference_spectrum: &[FreqValue], aux_spectrums: &mut [Vec<FreqValue>]) {
    let reference_avg = get_avg(reference_spectrum);
    for spectrum in aux_spectrums.iter_mut() {
        let aux_average = get_avg(spectrum);
        let diff = reference_avg - aux_average;

        for value in spectrum.iter_mut() {
            value.magnitude += diff;
        }
    }
}

fn get_avg(thing: &[FreqValue]) -> f32 {
    let mut sum = 0.0;
    let length = thing.len();

    for value in thing {
        if !value.magnitude.is_finite() {
            nih_error!("error in get_avg {} reported as a value", value.magnitude);
        }
        sum += value.magnitude;
    }

    let result = sum / length as f32;
    if !sum.is_finite() | !result.is_finite() {
        nih_error!("error in get_avg, sum {} result {} length {}", sum, result, length);
    }
    result
}

fn linear_to_dbfs(value: f32) -> f32 {
    const MIN_DB: f32 = -144.0;
    // todo this seems also very slow, explicit vector?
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
