use std::f32;
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use nih_plug::prelude::*;
use rust_dsp::filter::FilterTaps;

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

    /// Filter taps: Vec<channel> of Vec<filter>
    /// `filter_taps[channel_idx][filter_idx]` gives taps for that filter on that channel
    filter_taps: Vec<Vec<FilterTaps>>,

    num_channels: usize,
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
            current_chain: None,
            filter_taps: vec![],
            num_channels,
        }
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

    pub(crate) fn handle_new_chain(&mut self, new_chain: FilterChain) {
        let num_filters = new_chain.filters.len();

        // Preserve existing taps if chain size matches, otherwise reinitialize
        if self.filter_taps.is_empty()
            || self.filter_taps[0].len() != num_filters
            || self.filter_taps.len() != self.num_channels
        {
            // Reinitialize taps: vec of channels, each with vec of filters
            self.filter_taps = vec![vec![FilterTaps::new(); num_filters]; self.num_channels];
        }
        // If sizes match, keep existing taps to preserve filter state

        self.current_chain = Some(new_chain);
    }

    pub(crate) fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        let Some(chain) = self.current_chain.as_ref() else {
            return;
        };

        for channel in audio.as_slice() {
            // TODO copy from send audio to bg
        }

        for frame in audio.iter_samples() {
            for (channel_no, sample) in frame.into_iter().enumerate() {
                // Get the filter taps for this channel
                if let Some(channel_taps) = self.filter_taps.get_mut(channel_no) {
                    // Apply each filter in the chain
                    for (filter_idx, filter_design) in chain.filters.iter().enumerate() {
                        if let Some(taps) = channel_taps.get_mut(filter_idx) {
                            *sample = taps.supply_sample_with_design(*sample, filter_design);
                        }
                    }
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
