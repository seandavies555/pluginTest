use std::f32;
use std::sync::mpsc;
use std::thread::JoinHandle;

use buffer_zone::BufferZoneCmd;
use nih_plug::prelude::*;
use rust_dsp::FreqValue;

use crate::audio_processor::buffer_zone::start_tokio;
use crate::audio_processor::chain::FilterChain;

pub mod buffer_zone;
pub mod chain;
pub mod filter_zone;

const TWO_PI: f32 = f32::consts::PI * 2.0;

pub struct AudioProcessor {
    buffer_zone_tx: tokio::sync::mpsc::Sender<BufferZoneCmd>,

    rx: mpsc::Receiver<AudioProcessorCmd>,

    _handle: JoinHandle<()>,

    current_chain: Option<FilterChain>,
}

pub(crate) enum AudioProcessorCmd {
    AudioDiffResult(f32),
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(
        audio_io_layout: AudioIOLayout,
        buffer_config: BufferConfig,
        triple_buffer_input: triple_buffer::Input<Vec<FreqValue>>,
    ) -> Self {
        nih_log!("new audio processor created");
        let no_of_aux = match audio_io_layout.aux_input_ports.first() {
            Some(number) => number.get() as usize,
            None => 2,
        };

        let (buffer_zone_tx, buffer_zone_rx) = tokio::sync::mpsc::channel(128);
        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();

        let handle = std::thread::spawn(move || {
            start_tokio(
                no_of_aux,
                buffer_config.sample_rate,
                buffer_zone_rx,
                audio_processor_tx,
                triple_buffer_input,
            );
        });

        Self { buffer_zone_tx, rx: audio_processor_rx, _handle: handle, current_chain: None }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(
        &mut self,
        audio: &mut Buffer,
        aux_inputs: &mut AuxiliaryBuffers,
    ) -> Option<f32> {
        if self._handle.is_finished() {
            nih_log!("other thread has stopped");
        }

        self.send_audio_to_other(audio, aux_inputs);

        self.apply_current_filters_to_audio(audio);

        let mut new_diff = None;

        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                AudioProcessorCmd::AudioDiffResult(result) => new_diff = Some(result),
            }
        }

        new_diff
    }

    pub(crate) fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        if let Some(chain) = self.current_chain.as_mut() {
            for channel_samples in audio.iter_samples() {
                for (channel_no, sample) in channel_samples.into_iter().enumerate() {
                    *sample = chain.supply_sample(*sample, channel_no);
                }
            }
        }
    }

    pub fn send_audio_to_other(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        let mut channels = Vec::new();
        for channel in audio.as_slice_immutable() {
            channels.push(channel.to_vec());
        }

        let mut auxs = Vec::new();
        for aux_input in aux_inputs.inputs.iter() {
            for channel in aux_input.as_slice_immutable() {
                auxs.push(channel.to_vec());
            }
        }

        if let Err(e) =
            self.buffer_zone_tx.try_send(BufferZoneCmd::Audio { audio: channels, aux_inputs: auxs })
        {
            nih_error!("error sending audio to buffer zone  {:?}", e);
        }
    }
}
