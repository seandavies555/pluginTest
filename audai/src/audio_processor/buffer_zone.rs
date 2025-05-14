use std::f32;
use std::sync::{Arc, mpsc};

use circular_buffer::{CircularBuffer, Iter};
use nih_plug::prelude::*;
use realfft::num_complex::ComplexFloat;
use realfft::{RealFftPlanner, RealToComplex};

use super::{AudioProcessorCmd, TWO_PI};
pub const CIRCULAR_BUFFER_SIZE: usize = 48000;

pub struct BufferZone {
    /// Contains the audio from the microphones.
    aux_circular_buffers: Vec<Box<CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>>,

    /// Contains the monoed audio that we are using as our reference.
    ref_audio_mono_buffer: Box<CircularBuffer<CIRCULAR_BUFFER_SIZE, f32>>,
    #[allow(dead_code)]
    planner: RealFftPlanner<f32>,

    planned_fft: Arc<dyn RealToComplex<f32>>,

    fs: f32,

    rx: mpsc::Receiver<BufferZoneCmd>,

    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
}

pub(crate) enum BufferZoneCmd {
    Audio { mono_audio: Vec<f32>, aux_inputs: Vec<Vec<f32>> },
    DoComparison,
}

impl BufferZone {
    pub fn new(
        no_aux_buffers: usize,
        fs: f32,
        rx: mpsc::Receiver<BufferZoneCmd>,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
    ) -> Self {
        let mut aux_circular_buffers = vec![];

        for _ in 0..no_aux_buffers {
            aux_circular_buffers.push(CircularBuffer::boxed());
        }

        // make a planner
        let mut planner = RealFftPlanner::<f32>::new();

        let planned_fft = planner.plan_fft_forward(fs as _);

        Self {
            aux_circular_buffers,
            ref_audio_mono_buffer: CircularBuffer::boxed(),
            planner,
            planned_fft,
            fs,
            rx,
            audio_processor_tx,
        }
    }

    pub fn push_audio_to_buffers(&mut self, mono_audio: Vec<f32>, aux_inputs: Vec<Vec<f32>>) {
        for (i, aux_channel) in aux_inputs.iter().enumerate() {
            if let Some(aux_buffer) = self.aux_circular_buffers.get_mut(i) {
                aux_buffer.extend_from_slice(aux_channel);
            }
        }

        self.ref_audio_mono_buffer.extend_from_slice(&mono_audio);
    }

    pub fn main(&mut self) {
        loop {
            if let Ok(thing) = self.rx.recv() {
                match thing {
                    BufferZoneCmd::Audio { mono_audio, aux_inputs } => {
                        self.push_audio_to_buffers(mono_audio, aux_inputs)
                    }
                    BufferZoneCmd::DoComparison => self.compare_aux_with_audio(),
                }
            }
        }
    }

    pub fn compare_aux_with_audio(&mut self) {
        let mut aux_spectrums = Vec::new();

        for aux_channel in self.aux_circular_buffers.iter() {
            aux_spectrums.push(self.fft_and_make_readable(aux_channel.iter()));
        }

        let ref_spectrum = self.fft_and_make_readable(self.ref_audio_mono_buffer.iter());

        let ref_avg = get_avg(&ref_spectrum);

        for aux_spectrum in aux_spectrums.iter_mut() {
            let diff = ref_avg - get_avg(aux_spectrum);
            nih_log!("ref avg = {} diff = {}", ref_avg, diff);

            for value in aux_spectrum.iter_mut() {
                value.value += diff as f32;
            }
        }

        let mut total_score = 0.0;
        for aux_spectrum in aux_spectrums.iter() {
            let mut score = 0.0;
            for (i, value) in aux_spectrum.iter().enumerate() {
                score += f32::abs(value.value - ref_spectrum[i].value);
            }
            nih_log!("score is {}, aux spectrum length is {}", score, aux_spectrum.len());
            score /= aux_spectrum.len() as f32;
            total_score += score;
        }

        total_score /= aux_spectrums.len() as f32;
        nih_log!("total score is {total_score}dB, no of aux spectrums is {}", aux_spectrums.len());
        nih_log!("");

        let _ = self.audio_processor_tx.send(AudioProcessorCmd::ValueReturned(total_score));
    }

    fn fft_and_make_readable(&self, stuff: Iter<f32>) -> Vec<FreqValue> {
        let mut windowed_values = apply_window(stuff);

        let mut spectrum = self.planned_fft.make_output_vec();
        if let Err(e) = self.planned_fft.process(&mut windowed_values, &mut spectrum) {
            nih_log!("error in fft process {:?}", e);
        }
        let freq_increment = (self.fs / 2.0) / (spectrum.len() - 1) as f32;
        spectrum
            .iter()
            .enumerate()
            .map(|(i, linear_value)| FreqValue {
                freq: i as f32 * freq_increment,
                // divide by spectrum length or audio length?
                value: 20.0 * f32::log10(linear_value.abs() / spectrum.len() as f32),
            })
            .collect()
    }
}

// hann/hanning window.
pub fn apply_window(iterator: circular_buffer::Iter<f32>) -> Vec<f32> {
    let avg = get_avg_3(iterator.clone());
    nih_log!("pre-windowed average value is {}dB", 20.0 * f64::log10(avg));

    let length = iterator.len();
    let mut windowed = Vec::with_capacity(length);

    for (i, value) in iterator.enumerate() {
        let thing = 0.5 * (1.0 - f32::cos(TWO_PI * i as f32 / length as f32));

        windowed.push(value * thing);
    }

    let avg = get_avg_2(windowed.iter());
    nih_log!("windowed average value is {}dB", 20.0 * f64::log10(avg));

    windowed
}

fn get_avg(thing: &[FreqValue]) -> f64 {
    let mut ref_avg = 0.0;

    for value in thing.iter() {
        ref_avg += value.value as f64;
    }

    ref_avg /= thing.len() as f64;

    ref_avg
}

fn get_avg_3(thing: circular_buffer::Iter<f32>) -> f64 {
    let mut ref_avg = 0.0;
    let length = thing.len();

    for value in thing {
        ref_avg += *value as f64;
    }

    ref_avg /= length as f64;

    ref_avg
}

fn get_avg_2(thing: std::slice::Iter<f32>) -> f64 {
    let mut ref_avg = 0.0;
    let length = thing.len();

    for value in thing {
        ref_avg += *value as f64;
    }

    ref_avg /= length as f64;
    ref_avg
}
#[derive(Debug)]
#[allow(dead_code)]
pub struct FreqValue {
    pub freq: f32,
    pub value: f32,
}
