use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use parking_lot::Mutex;
use rt_thread::RTProcessor;

pub mod bg_thread;

pub mod rt_thread;
pub mod ui_thread;

use ui_thread::{Data, UiCmd};

#[derive(Params)]
pub struct AudaiParams {
    /// This plugin really doesn't need its own bypass parameter, but it's still useful to have a
    /// dedicated one so it can be shown in the GUI. This is linked to the host's bypass if the
    /// host supports it.
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[id = "paused"]
    pub paused: BoolParam,

    // Filter Zone Settings
    #[id = "chains_per_generation"]
    pub chains_per_generation: IntParam,

    #[id = "filters_per_chain"]
    pub filters_per_chain: IntParam,

    #[id = "scores_needed"]
    pub scores_needed: IntParam,

    #[id = "score_threshold"]
    pub score_threshold: FloatParam,

    #[id = "promotion_percentage"]
    pub promotion_percentage: FloatParam,

    #[id = "random_percentage"]
    pub random_percentage: FloatParam,

    #[id = "max_attempts"]
    pub max_attempts: IntParam,
}

impl AudaiParams {
    pub fn new(settings_changed: &Arc<AtomicBool>) -> Self {
        Self {
            bypass: BoolParam::new("Bypass", false),
            paused: BoolParam::new("Pause", false),
            chains_per_generation: IntParam::new(
                "Chains Per Generation",
                10,
                IntRange::Linear { min: 1, max: 100 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            filters_per_chain: IntParam::new(
                "Filters Per Chain",
                5,
                IntRange::Linear { min: 1, max: 20 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            scores_needed: IntParam::new(
                "Scores Needed",
                10,
                IntRange::Linear { min: 1, max: 100 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            score_threshold: FloatParam::new(
                "Score Threshold",
                0.0001,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            promotion_percentage: FloatParam::new(
                "Promotion Percentage",
                0.3,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            random_percentage: FloatParam::new(
                "Random Percentage",
                0.1,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
            max_attempts: IntParam::new(
                "Max Attempts",
                1000,
                IntRange::Linear { min: 1, max: 10000 },
            )
            .with_callback(Self::settings_changed_callback(settings_changed)),
        }
    }

    fn settings_changed_callback<T>(
        settings_changed: &Arc<AtomicBool>,
    ) -> Arc<dyn Fn(T) + Send + Sync> {
        let settings_changed = settings_changed.clone();
        Arc::new(move |_| settings_changed.store(true, Ordering::Release))
    }
}

pub struct Audai {
    params: Arc<AudaiParams>,

    audio_processor: Option<RTProcessor>,

    diff: Arc<AtomicF32>,

    ui_rx: Arc<Mutex<Option<mpsc::Receiver<UiCmd>>>>,

    settings_changed: Arc<AtomicBool>,
}

impl Default for Audai {
    fn default() -> Self {
        let settings_changed = Arc::new(AtomicBool::new(false));

        Self {
            params: Arc::new(AudaiParams::new(&settings_changed)),
            audio_processor: None,
            ui_rx: Arc::new(Mutex::new(None)),
            diff: Arc::new(AtomicF32::new(0.0)),
            settings_changed,
        }
    }
}

impl Plugin for Audai {
    const NAME: &'static str = "Audai";
    const VENDOR: &'static str = "Sean Davies";
    const URL: &'static str = "https://youtu.be/dQw4w9WgXcQ";
    const EMAIL: &'static str = "seandavies555@gmail.com";

    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[new_nonzero_u32(1)],
        ..AudioIOLayout::const_default()
    }];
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
        self.audio_processor = Some(RTProcessor::new(
            *audio_io_layout,
            *buffer_config,
            ui_tx,
            self.params.clone(),
            self.settings_changed.clone(),
        ));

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

impl Vst3Plugin for Audai {
    const VST3_CLASS_ID: [u8; 16] = *b"AudaiAudai000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_vst3!(Audai);
