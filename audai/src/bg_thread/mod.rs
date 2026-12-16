use crate::AudaiParams;
use crate::audio_queue::{AudioChunk, AudioChunkConsumer};
use crate::bg_thread::fft_mgr::{FFT_SIZE, FftMgr};
use crate::bg_thread::filter_mgr::FilterMgr;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;
use circular_buffer::CircularBuffer;
use nih_plug::prelude::*;
use rust_dsp::FreqValue;
use rust_dsp::filter::chain::FilterChain;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::sleep;
use std::time::Duration;
use uuid::Uuid;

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

    audio_rx: AudioChunkConsumer,

    samples_since_calc: usize,

    filter_zone: FilterMgr,

    ui_tx: mpsc::Sender<UiCmd>,

    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,

    params: Arc<AudaiParams>,

    fft_zone: FftMgr,

    settings_changed: Arc<AtomicBool>,

    shutdown: Arc<AtomicBool>,

    recycle_rx: Option<mpsc::Receiver<FilterChain>>,

    was_paused: bool,
}

impl BGProcessor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        no_aux_buffers: usize,
        fs: f32,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
        audio_rx: AudioChunkConsumer,
        settings_changed: Arc<AtomicBool>,
        shutdown: Arc<AtomicBool>,
        recycle_rx: Option<mpsc::Receiver<FilterChain>>,
    ) -> Self {
        let mut aux_circular_buffers = vec![];

        for _ in 0..no_aux_buffers.max(1) {
            let mut circ_buffer = CircularBuffer::boxed();
            circ_buffer.fill(0.0);
            aux_circular_buffers.push(circ_buffer);
        }

        let mut ref_audio_mono_buffer = CircularBuffer::boxed();
        ref_audio_mono_buffer.fill(0.0);

        let filter_zone =
            FilterMgr::new(fs, audio_processor_tx.clone(), ui_tx.clone(), (&params).into());

        let was_paused = params.paused.value();

        Self {
            aux_circular_buffers,
            ref_audio_mono_buffer,
            audio_rx,
            settings_changed,
            shutdown,
            recycle_rx,
            was_paused,
            ui_tx,
            audio_processor_tx,
            samples_since_calc: 0,
            filter_zone,
            params,
            fft_zone: FftMgr::new(fs),
        }
    }

    pub fn main(&mut self) {
        while !self.shutdown.load(Ordering::Acquire) {
            // Reclaim retired chains off the RT thread.
            if let Some(rx) = &self.recycle_rx {
                while rx.try_recv().is_ok() {}
            }

            // Detect pause/unpause transitions so pausing switches to the best chain found so far.
            let is_paused = self.params.paused.value();
            if is_paused != self.was_paused {
                self.was_paused = is_paused;
                if is_paused {
                    self.filter_zone.apply_best_chain_to_rt();
                } else {
                    self.samples_since_calc = 0;
                    self.filter_zone.resume_current_chain_to_rt();
                }
            }

            // Drain every queued audio chunk in FIFO order without sleeping between chunks.
            let mut processed_any = false;
            while self.process_next_chunk() {
                processed_any = true;
            }

            let dropped = self.audio_rx.take_dropped_count();
            if dropped > 0 {
                nih_log!("BGProcessor missed {dropped} audio chunk(s)");
            }

            // If settings have been changed, reinitialize the GA.
            if self.settings_changed.load(Ordering::Acquire) {
                self.initialise_settings();
            }

            if !processed_any {
                sleep(Duration::from_millis(2));
            }
        }
    }

    fn initialise_settings(&mut self) {
        self.settings_changed.store(false, Ordering::Release);

        self.filter_zone = FilterMgr::new(
            self.filter_zone.fs,
            self.audio_processor_tx.clone(),
            self.ui_tx.clone(),
            (&self.params).into(),
        );
        self.samples_since_calc = 0;
    }

    /// Consume and process a single queued audio chunk if available. Returns `true` if a chunk
    /// was processed.
    pub fn process_next_chunk(&mut self) -> bool {
        // Avoid borrowing `self` twice by pulling chunk metadata & copying into circular buffers.
        let mut chain_id = None;
        let mut new_samples = 0;

        let got_chunk = self.audio_rx.try_pop_with(|chunk: &AudioChunk| {
            new_samples = chunk.audio_samples;
            chain_id = chunk.chain_id;

            let aux_samples = chunk.aux_samples.min(new_samples);
            for (i, aux_channel) in chunk.aux_inputs.iter().enumerate() {
                if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                    aux_buffer.extend_from_slice(&aux_channel[..aux_samples]);
                }
            }

            if !chunk.audio.is_empty() && new_samples > 0 {
                let ch_count_f = chunk.audio.len() as f32;
                let mono_audio = (0..new_samples).map(|sample_idx| {
                    let sum: f32 = chunk.audio.iter().map(|ch| ch[sample_idx]).sum();
                    sum / ch_count_f
                });
                self.ref_audio_mono_buffer.extend(mono_audio);
            }
        });

        if !got_chunk {
            return false;
        }

        self.advance_after_audio(chain_id, new_samples);
        true
    }

    fn advance_after_audio(&mut self, chain_id: Option<Uuid>, new_samples: usize) {
        let Some(chain_id) = chain_id else { return };

        if self.filter_zone.chain_id_matches(chain_id) && !self.params.paused.value() {
            self.samples_since_calc += new_samples;
        }

        if (self.samples_since_calc as f32) < (FFT_SIZE as f32 * RATIO_FOR_OVERLAP) {
            return;
        }

        let (score, signal_rms, chain_id, diff_spectrum) = self.generate_score(chain_id);

        match self.filter_zone.supply_filter_score(score, signal_rms, chain_id, diff_spectrum) {
            Ok(Some(new_chain)) => {
                self.samples_since_calc = 0;
                self.filter_zone.set_new_chain(&new_chain);
            }
            Ok(None) => {
                self.samples_since_calc =
                    self.samples_since_calc.saturating_sub(SAMPLES_UNTIL_BETWEEN_FFT);
            }
            Err(e) => {
                self.samples_since_calc =
                    self.samples_since_calc.saturating_sub(SAMPLES_UNTIL_BETWEEN_FFT);
                nih_log!("error in supply filter score {}", e);
            }
        }
    }

    pub fn generate_score(&mut self, chain_id: Uuid) -> (f32, f32, Uuid, Vec<FreqValue>) {
        let mut aux_spectrums = Vec::with_capacity(self.aux_circular_buffers.len());
        let mut min_aux_rms = f32::INFINITY;

        for aux_buffer in &self.aux_circular_buffers {
            let (spectrum, rms) = self.fft_zone.fft_with_smoothing(aux_buffer.as_slices());
            min_aux_rms = min_aux_rms.min(rms);
            aux_spectrums.push(spectrum);
        }

        let (ref_spectrum, ref_rms) =
            self.fft_zone.fft_with_smoothing(self.ref_audio_mono_buffer.as_slices());

        // Signal RMS is the minimum of reference and mic RMS so silence on either side gates scoring.
        let signal_rms = ref_rms.min(min_aux_rms);

        level_match(&ref_spectrum, &mut aux_spectrums);

        let avg_aux_spectrum = get_avg_aux_spectrum(&aux_spectrums);
        let len = avg_aux_spectrum.len().min(ref_spectrum.len());

        let diff_spectrum: Vec<FreqValue> = (0..len)
            .map(|i| FreqValue {
                magnitude: avg_aux_spectrum[i].magnitude - ref_spectrum[i].magnitude,
                freq: avg_aux_spectrum[i].freq,
            })
            .collect();

        let score = if diff_spectrum.is_empty() {
            0.0
        } else {
            diff_spectrum.iter().map(|v| v.magnitude * v.magnitude).sum::<f32>()
                / diff_spectrum.len() as f32
        };

        (score, signal_rms, chain_id, diff_spectrum)
    }
}

impl Drop for BGProcessor {
    fn drop(&mut self) {
        nih_log!("BGProcessor stopped cleanly");
    }
}

pub(crate) fn get_avg_aux_spectrum(aux_spectrums: &[Vec<FreqValue>]) -> Vec<FreqValue> {
    if aux_spectrums.is_empty() {
        return Vec::new();
    }
    let spectrum_len = aux_spectrums.iter().map(Vec::len).min().unwrap_or(0);

    let mut final_spectrum = Vec::with_capacity(spectrum_len);
    let count_f = aux_spectrums.len() as f32;

    for i in 0..spectrum_len {
        let mut sum = 0.0;
        let freq = aux_spectrums[0][i].freq;
        for spectrum in aux_spectrums {
            sum += spectrum[i].magnitude;
        }
        final_spectrum.push(FreqValue { freq, magnitude: sum / count_f });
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

fn get_avg(values: &[FreqValue]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0;
    for value in values {
        if value.magnitude.is_finite() {
            sum += value.magnitude;
        }
    }
    sum / values.len() as f32
}
