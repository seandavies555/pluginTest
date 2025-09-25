use std::f32;
use std::sync::mpsc;
use std::thread::JoinHandle;

use buffer_zone::BufferZoneCmd;
use filter_zone::FilterZone;
use nih_plug::prelude::*;
use rust_dsp::FreqValue;

use crate::audio_processor::buffer_zone::start_tokio;

pub mod buffer_zone;
pub mod chain;
pub mod filter_zone;

const TWO_PI: f32 = f32::consts::PI * 2.0;

pub struct AudioProcessor {
    buffer_zone_tx: tokio::sync::mpsc::Sender<BufferZoneCmd>,

    rx: mpsc::Receiver<AudioProcessorCmd>,

    _handle: JoinHandle<()>,

    filter_zone: FilterZone,
}

pub(crate) enum AudioProcessorCmd {
    AudioDiffResult(f32),
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(audio_io_layout: AudioIOLayout, buffer_config: BufferConfig) -> Self {
        nih_log!("new audio processor created");
        let no_of_aux = match audio_io_layout.aux_input_ports.first() {
            Some(number) => number.get() as usize,
            None => 2,
        };

        let (buffer_zone_tx, buffer_zone_rx) = tokio::sync::mpsc::channel(128);
        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();

        let handle = std::thread::spawn(move || {
            start_tokio(no_of_aux, buffer_config.sample_rate, buffer_zone_rx, audio_processor_tx);
        });

        Self {
            buffer_zone_tx,
            rx: audio_processor_rx,
            _handle: handle,
            // TODO fix me, channels shouldnt need to be passed in.
            filter_zone: FilterZone::new(buffer_config.sample_rate as f64, 2),
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(
        &mut self,
        audio: &mut Buffer,
        aux_inputs: &mut AuxiliaryBuffers,
    ) -> (Option<f32>, Option<Vec<FreqValue>>) {
        if self._handle.is_finished() {
            nih_log!("other thread has stopped");
        }

        self.send_audio_to_other(audio, aux_inputs);

        // Apply the currently active chain to the audio.
        self.filter_zone.apply_current_filters_to_audio(audio);

        if let Ok(AudioProcessorCmd::AudioDiffResult(result)) = self.rx.try_recv() {
            let stf = self.filter_zone.supply_filter_score(result);
            return (Some(result), stf);
        }

        (None, None)
    }

    pub fn send_audio_to_other(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        let mut mono_audio = vec![];

        for frame in audio.iter_samples() {
            let mut avg: f32 = 0.0;
            let length = frame.len();
            for sample in frame {
                avg += *sample;
            }
            mono_audio.push(avg / length as f32);
        }
        let mut aux_things = vec![];
        if let Some(mic_input_audio) = aux_inputs.inputs.first_mut() {
            for _ in 0..mic_input_audio.channels() {
                aux_things.push(Vec::new());
            }
            for frame in mic_input_audio.iter_samples() {
                for (channel, sample) in frame.into_iter().enumerate() {
                    if let Some(aux_buffer) = aux_things.get_mut(channel) {
                        aux_buffer.push(*sample);
                    }
                }
            }
        }

        if let Err(e) = self
            .buffer_zone_tx
            .try_send(BufferZoneCmd::Audio { mono_audio, aux_inputs: aux_things })
        {
            nih_error!("error sending audio to buffer zone  {:?}", e);
        }
    }
}
