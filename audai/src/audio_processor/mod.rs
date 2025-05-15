use std::f32;
use std::sync::mpsc;
use std::thread::JoinHandle;

use buffer_zone::{BufferZone, BufferZoneCmd};
use chain::FilterChain;
use nih_plug::prelude::*;
use uuid::Uuid;

pub mod buffer_zone;
pub mod chain;

const FILTERS_PER_CHAIN: usize = 5;

const TWO_PI: f32 = f32::consts::PI * 2.0;

pub struct AudioProcessor {
    /// Contains the currently being applied filter chain.
    current_chain: Option<FilterChain>,

    /// Current audio io layout.
    audio_io_layout: AudioIOLayout,

    /// Current buffer config.
    buffer_config: BufferConfig,

    buffer_zone_tx: mpsc::Sender<BufferZoneCmd>,

    rx: mpsc::Receiver<AudioProcessorCmd>,

    _handle: JoinHandle<()>,
}

pub(crate) enum AudioProcessorCmd {
    AudioDiffResult(f32),
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(audio_io_layout: AudioIOLayout, buffer_config: BufferConfig) -> Self {
        let no_of_aux = match audio_io_layout.aux_input_ports.first() {
            Some(number) => number.get() as usize,
            None => 2,
        };

        // Just something so that we know its working.
        let initial_chain = FilterChain { id: Uuid::new_v4(), filters: Vec::new() };
        let (buffer_zone_tx, buffer_zone_rx) = mpsc::channel();
        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();

        let mut buffer_zone = BufferZone::new(
            no_of_aux,
            buffer_config.sample_rate,
            buffer_zone_rx,
            audio_processor_tx,
        );

        let handle = std::thread::spawn(move || buffer_zone.main());

        Self {
            current_chain: Some(initial_chain),
            audio_io_layout,
            buffer_config,
            buffer_zone_tx,
            rx: audio_processor_rx,
            _handle: handle,
        }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(
        &mut self,
        audio: &mut Buffer,
        aux_inputs: &mut AuxiliaryBuffers,
    ) -> Option<f32> {
        self.send_audio_to_other(audio, aux_inputs);

        // Apply the currently active chain to the audio.
        self.apply_current_filters_to_audio(audio);

        if let Ok(AudioProcessorCmd::AudioDiffResult(result)) = self.rx.try_recv() {
            return Some(result);
        }

        None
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

        let _ =
            self.buffer_zone_tx.send(BufferZoneCmd::Audio { mono_audio, aux_inputs: aux_things });
    }

    fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        if let Some(chain) = self.current_chain.as_mut() {
            for channel_samples in audio.iter_samples() {
                for (channel_no, sample) in channel_samples.into_iter().enumerate() {
                    *sample = chain.supply_sample(*sample, channel_no)
                }
            }
        }
    }

    pub fn regen_filters(&mut self) {
        let channels = unsafe {
            self.audio_io_layout.main_input_channels.unwrap_or(NonZeroU32::new_unchecked(2))
        };

        let chain = FilterChain::new_random_filters(
            FILTERS_PER_CHAIN,
            self.buffer_config.sample_rate as f64,
            channels.get() as usize,
        );

        self.current_chain = Some(chain);
    }
}
