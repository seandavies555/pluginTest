mod filter_processor;

use std::f32;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;

use filter_processor::FilterProcessor;
use nih_plug::prelude::*;

use crate::AudaiParams;
use crate::bg_thread::chain::FilterChain;
use crate::bg_thread::{BGCmd, BGProcessor};
use crate::ui_thread::UiCmd;

pub(crate) const TWO_PI: f32 = f32::consts::PI * 2.0;

pub(crate) enum AudioProcessorCmd {
    NewChain(FilterChain),
}

pub struct RTProcessor {
    buffer_zone_tx: mpsc::Sender<BGCmd>,

    _handle: JoinHandle<()>,

    rx: mpsc::Receiver<AudioProcessorCmd>,

    filter_processor: FilterProcessor,
    fs: f32,
}

impl RTProcessor {
    pub fn new(
        audio_io_layout: AudioIOLayout,
        buffer_config: BufferConfig,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
    ) -> Self {
        nih_log!("new audio processor created");
        let no_of_aux = match audio_io_layout.aux_input_ports.first() {
            Some(number) => number.get() as usize,
            None => 2,
        };

        let num_channels = audio_io_layout.main_output_channels.map_or(2, |c| c.get() as usize);

        let (buffer_zone_tx, buffer_zone_rx) = mpsc::channel();
        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();

        let handle = std::thread::spawn(move || {
            let mut buffer_zone = BGProcessor::new(
                no_of_aux,
                buffer_config.sample_rate,
                buffer_zone_rx,
                audio_processor_tx,
                ui_tx,
                params,
            );
            buffer_zone.main();
        });

        Self {
            buffer_zone_tx,
            _handle: handle,
            rx: audio_processor_rx,
            filter_processor: FilterProcessor::new(num_channels),
            fs: buffer_config.sample_rate,
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        let start = Instant::now();

        let deadline_us = 1000.0 * 1000.0 * audio.samples() as f32 / self.fs;

        if self._handle.is_finished() {
            nih_log!("other thread has stopped");
        }

        self.apply_current_filters_to_audio(audio);

        let time_after_applying_filters = start.elapsed();

        self.send_audio_to_bg(audio, aux_inputs);

        let time_after_sending_audio = start.elapsed();

        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                AudioProcessorCmd::NewChain(filter_chain) => {
                    self.handle_new_chain(filter_chain);
                }
            }
        }

        let time_after_handling_commands = start.elapsed();
        if time_after_handling_commands.as_micros() as f32 > deadline_us {
            // TODO: fix allocation - nih_log! may allocate for formatting
            nih_log!(
                "missed deadline of {:.0}, took {}",
                deadline_us,
                time_after_handling_commands.as_micros()
            );
            // TODO: fix allocation - nih_log! may allocate for formatting
            nih_log!(
                "after filters {}, after sending {}",
                time_after_applying_filters.as_micros(),
                time_after_sending_audio.as_micros()
            );
        }
    }

    pub(crate) fn handle_new_chain(&mut self, new_chain: FilterChain) {
        self.filter_processor.update_chain(new_chain);
    }

    pub(crate) fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        self.filter_processor.apply_to_audio(audio);
    }

    pub fn send_audio_to_bg(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        // TODO: fix allocation
        let mut channels = Vec::new();
        for channel in audio.as_slice_immutable() {
            // TODO: fix allocation
            channels.push(channel.to_vec());
        }

        // TODO: fix allocation
        let mut auxs = Vec::new();
        for aux_input in aux_inputs.inputs.iter() {
            for channel in aux_input.as_slice_immutable() {
                // TODO: fix allocation
                auxs.push(channel.to_vec());
            }
        }

        if let Some(chain_id) = self.filter_processor.chain_id() {
            if let Err(e) = self.buffer_zone_tx.send(BGCmd::Audio {
                audio: channels,
                aux_inputs: auxs,
                chain_id,
            }) {
                nih_error!("error sending audio to buffer zone  {:?}", e);
            }
        } else {
            nih_log!("not sending audio as no current chain");
        }
    }
}
