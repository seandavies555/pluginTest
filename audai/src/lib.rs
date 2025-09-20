use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};

use audio_processor::AudioProcessor;
use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use rust_dsp::FreqValue;

mod audio_processor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commands {
    ClickedUI,
}
#[derive(Params)]
pub struct AudaiParams {
    _editor_state: Arc<bool>,
}

impl Default for AudaiParams {
    fn default() -> Self {
        Self { _editor_state: Arc::new(false) }
    }
}

pub struct Audai {
    params: Arc<AudaiParams>,

    audio_processor: Option<AudioProcessor>,
    rx: mpsc::Receiver<Commands>,

    diff: Arc<AtomicF32>,

    transmitter: Option<crossbeam::channel::Sender<Vec<FreqValue>>>,
}

impl Default for Audai {
    fn default() -> Self {
        let (_tx, rx) = mpsc::channel();

        Self {
            params: Arc::new(AudaiParams::default()),
            audio_processor: None,

            rx,
            transmitter: None,
            diff: Arc::new(AtomicF32::new(0.0)),
        }
    }
}

impl Audai {
    fn handle_command(&mut self, command: Commands) {
        match command {
            Commands::ClickedUI => {
                if let Some(processor) = self.audio_processor.as_mut() {
                    processor.regen_filters();
                }
            }
        }
    }
}

impl Plugin for Audai {
    const NAME: &'static str = "Audai";
    const VENDOR: &'static str = "Sean Davies";
    const URL: &'static str = "https://youtu.be/dQw4w9WgXcQ";
    const EMAIL: &'static str = "seandavies555@gmail.com";

    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            aux_input_ports: &[new_nonzero_u32(1)],
            ..AudioIOLayout::const_default()
        },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn initialize(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.audio_processor = Some(AudioProcessor::new(*audio_io_layout, *buffer_config));

        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let Some(ref mut processor) = self.audio_processor {
            let (diff, _stf) = processor.supply_audio(buffer, aux);

            if let Some(diff) = diff {
                self.diff.store(diff, Ordering::Relaxed);
            }

            if let Some(stf) = _stf
                && let Some(tx) = &self.transmitter
            {
                let _ = tx.send(stf);
            }
        }

        if let Ok(command) = self.rx.try_recv() {
            self.handle_command(command);
        }

        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        None
    }
}

impl ClapPlugin for Audai {
    const CLAP_ID: &'static str = "com.sean-davies.audai";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("audai");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Utility];
}

impl Vst3Plugin for Audai {
    const VST3_CLASS_ID: [u8; 16] = *b"AudaiAudai000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_clap!(Audai);
nih_export_vst3!(Audai);
