use std::sync::Arc;

use audio_processor::AudioProcessor;
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;

mod audio_processor;

#[derive(Params)]
pub struct HotAndHumidParams {
    _editor_state: Arc<EguiState>,
}

impl Default for HotAndHumidParams {
    fn default() -> Self {
        Self { _editor_state: EguiState::from_size(800, 480) }
    }
}

pub struct HotAndHumid {
    params: Arc<HotAndHumidParams>,

    audio_processor: Option<AudioProcessor>,
}

impl Default for HotAndHumid {
    fn default() -> Self {
        Self { params: Arc::new(HotAndHumidParams::default()), audio_processor: None }
    }
}

impl Plugin for HotAndHumid {
    const NAME: &'static str = "HotHumidReverb";
    const VENDOR: &'static str = "Sean Davies";
    const URL: &'static str = "https://youtu.be/dQw4w9WgXcQ";
    const EMAIL: &'static str = "seandavies555@gmail.com";

    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),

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
        self.audio_processor = Some(AudioProcessor::new(*audio_io_layout, *buffer_config));

        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let Some(ref mut processor) = self.audio_processor {
            processor.supply_audio(buffer);
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for HotAndHumid {
    const CLAP_ID: &'static str = "com.sean-davies.hot_humid_reverb";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("hot_humid_reverb");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono, ClapFeature::Utility];
}

impl Vst3Plugin for HotAndHumid {
    const VST3_CLASS_ID: [u8; 16] = *b"Hot_And_Humid___";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx];
}

nih_export_clap!(HotAndHumid);
nih_export_vst3!(HotAndHumid);
