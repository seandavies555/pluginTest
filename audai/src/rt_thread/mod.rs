pub mod filter_processor;

use crate::AudaiParams;
use crate::bg_thread::{AudioToBg, BGProcessor};
use crate::ui_thread::UiCmd;
use filter_processor::FilterProcessor;
use nih_plug::prelude::*;
use rust_dsp::filter::chain::FilterChain;
use std::f32;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Instant;
use triple_buffer::triple_buffer;

const MAX_AUDIO: usize = 7068;
const MAX_AUX: usize = 2;

#[derive(Clone)]
pub enum AudioProcessorCmd {
    NewChain(FilterChain),
}

pub struct RTProcessor {
    _handle: Option<JoinHandle<()>>,

    rx: mpsc::Receiver<AudioProcessorCmd>,

    bg_tx: triple_buffer::Input<AudioToBg>,

    filter_processor: FilterProcessor,

    fs: f32,

    counter: usize,
}

impl RTProcessor {
    pub(crate) fn new(
        audio_io_layout: AudioIOLayout,
        buffer_config: BufferConfig,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
        settings_changed: Arc<AtomicBool>,
    ) -> Self {
        nih_log!("new audio processor created");
        let no_of_aux = match audio_io_layout.aux_input_ports.first() {
            Some(number) => number.get() as usize,
            None => 2,
        };

        let num_channels = audio_io_layout.main_output_channels.map_or(2, |c| c.get() as usize);

        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();

        let mut audio_channels = Vec::new();

        let mut aux_channels = Vec::new();

        for _ in 0..num_channels {
            let audio = vec![0.0; MAX_AUDIO];
            audio_channels.push(audio);
        }

        for _ in 0..MAX_AUX {
            aux_channels.push(vec![0.0; MAX_AUDIO]);
        }

        let (bg_tx, bg_rx) = triple_buffer(&AudioToBg {
            audio: audio_channels,
            aux_inputs: aux_channels,
            chain_id: None,
            audio_samples: 0,
            aux_samples: 0,
            counter: 0,
        });

        let handle = std::thread::spawn(move || {
            let mut buffer_zone = BGProcessor::new(
                no_of_aux,
                buffer_config.sample_rate,
                audio_processor_tx,
                ui_tx,
                params,
                bg_rx,
                settings_changed,
            );
            buffer_zone.main();
        });

        Self {
            _handle: Some(handle),
            rx: audio_processor_rx,
            filter_processor: FilterProcessor::new(num_channels),
            fs: buffer_config.sample_rate,
            bg_tx,
            counter: 0,
        }
    }

    pub fn new_no_thread(
        rx: mpsc::Receiver<AudioProcessorCmd>,
        bg_tx: triple_buffer::Input<AudioToBg>,
        filter_processor: FilterProcessor,
        fs: f32,
        counter: usize,
    ) -> Self {
        Self { _handle: None, rx, bg_tx, filter_processor, fs, counter }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        let start = Instant::now();

        let deadline_us = 1000.0 * 1000.0 * audio.samples() as f32 / self.fs;

        if let Some(handle) = self._handle.as_ref()
            && handle.is_finished()
        {
            nih_log!("other thread has stopped");
        }

        self.send_audio_to_bg(audio, aux_inputs);

        let time_after_sending_audio = start.elapsed();

        self.apply_current_filters_to_audio(audio);

        let time_after_applying_filters = start.elapsed();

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
                "after sending {}, after applying {}",
                time_after_sending_audio.as_micros(),
                time_after_applying_filters.as_micros(),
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
        self.counter += 1;

        let mut buffer = self.bg_tx.input_buffer_publisher();

        buffer.counter = self.counter;
        buffer.chain_id = self.filter_processor.chain_id();

        for (channel_no, channel) in audio.as_slice_immutable().iter().enumerate() {
            for (i, sample) in channel.iter().enumerate() {
                buffer.audio[channel_no][i] = *sample;
            }
        }
        buffer.audio_samples = audio.samples();

        for aux in aux_inputs.inputs.iter() {
            buffer.aux_samples = aux.samples();
            for (aux_no, channel) in aux.as_slice_immutable().iter().enumerate() {
                for (i, sample) in channel.iter().enumerate() {
                    buffer.aux_inputs[aux_no][i] = *sample;
                }
            }
        }
    }
}
