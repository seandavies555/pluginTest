use std::f32;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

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

    current_chain: Option<FilterChain>,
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

        Self { buffer_zone_tx, _handle: handle, rx: audio_processor_rx, current_chain: None }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        if self._handle.is_finished() {
            nih_log!("other thread has stopped");
        }

        self.apply_current_filters_to_audio(audio);

        self.send_audio_to_bg(audio, aux_inputs);

        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                AudioProcessorCmd::NewChain(filter_chain) => {
                    self.handle_new_chain(filter_chain);
                }
            }
        }
    }

    pub(crate) fn handle_new_chain(&mut self, mut new_chain: FilterChain) {
        if let Some(old_chain) = self.current_chain.as_mut() {
            for (i, old_filter) in old_chain.filters.iter().enumerate() {
                if let Some(new_filter) = new_chain.filters.get_mut(i) {
                    new_filter.replace_taps(old_filter.channel_taps.clone());
                }
            }
        }
        self.current_chain = Some(new_chain);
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

    pub fn send_audio_to_bg(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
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

        if let Some(chain) = &self.current_chain {
            if let Err(e) = self.buffer_zone_tx.send(BGCmd::Audio {
                audio: channels,
                aux_inputs: auxs,
                chain_id: chain.id,
            }) {
                nih_error!("error sending audio to buffer zone  {:?}", e);
            }
        } else {
            nih_log!("not sending audio as no current chain");
        }
    }
}
