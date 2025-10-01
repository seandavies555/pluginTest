use std::sync::{Arc, mpsc};
use std::time::Duration;

use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use parking_lot::Mutex;
use rt_thread::RTProcessor;

mod bg_thread;

mod rt_thread;
mod ui_thread;

use ui_thread::{Data, UiCmd};

use crate::bg_thread::chain::FilterChain;

#[derive(Params)]
pub(crate) struct AudaiParams {
    /// This plugin really doesn't need its own bypass parameter, but it's still useful to have a
    /// dedicated one so it can be shown in the GUI. This is linked to the host's bypass if the
    /// host supports it.
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[persist = "chain_pool"]
    pub chain_pool: Mutex<Vec<FilterChain>>,
}

impl Default for AudaiParams {
    fn default() -> Self {
        Self { bypass: BoolParam::new("Bypass", false), chain_pool: Mutex::new(Vec::new()) }
    }
}

pub struct Audai {
    params: Arc<AudaiParams>,

    audio_processor: Option<RTProcessor>,

    diff: Arc<AtomicF32>,

    ui_rx: Arc<Mutex<Option<mpsc::Receiver<UiCmd>>>>,
}

impl Default for Audai {
    fn default() -> Self {
        Self {
            params: Arc::new(AudaiParams::default()),
            audio_processor: None,
            ui_rx: Arc::new(Mutex::new(None)),
            diff: Arc::new(AtomicF32::new(0.0)),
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
        nih_log!("initialise called");

        let (ui_tx, ui_rx) = mpsc::channel();
        self.audio_processor =
            Some(RTProcessor::new(*audio_io_layout, *buffer_config, ui_tx, self.params.clone()));

        if let Some(mut lock) = self.ui_rx.try_lock_for(Duration::from_millis(500)) {
            let _ = lock.replace(ui_rx);
            true
        } else {
            false
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if !self.params.bypass.value()
            && let Some(ref mut processor) = self.audio_processor
        {
            processor.supply_audio(buffer, aux);
        }

        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let data = Data { ui_receiver: self.ui_rx.clone(), diff: self.diff.clone() };

        Some(ui_thread::create_editor(data, self.params.clone()))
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
