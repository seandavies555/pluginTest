use audio_processor::AudioProcessor;

use nih_plug::editor::Editor;
use nih_plug::prelude::*;

use nih_plug_egui::EguiState;

use nih_plug_egui::{
    create_egui_editor,
    egui::{self, Vec2},
    resizable_window::ResizableWindow,
};
use std::sync::{Arc, mpsc};

#[allow(dead_code)]
mod audio_processor;

/// This is mostly identical to the gain example, minus some fluff, and with a GUI.
pub struct Audai {
    params: Arc<AudaiParams>,

    audio_processor: Option<AudioProcessor>,
    rx: mpsc::Receiver<Commands>,
    tx: mpsc::Sender<Commands>,
}

#[derive(Params)]
pub struct AudaiParams {
    /// The editor state, saved together with the parameter state so the custom scaling can be
    /// restored.
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,
}

impl Default for Audai {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { params: Arc::new(AudaiParams::default()), audio_processor: None, tx, rx }
    }
}

impl Default for AudaiParams {
    fn default() -> Self {
        Self { editor_state: EguiState::from_size(800, 480) }
    }
}

impl Plugin for Audai {
    const NAME: &'static str = "Audai";
    const VENDOR: &'static str = "Sean Davies";
    const URL: &'static str = "https://youtu.be/dQw4w9WgXcQ";
    const EMAIL: &'static str = "email@email.com";

    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = Commands;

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
            processor.supply_audio(buffer, aux);
        }

        if let Ok(thing) = self.rx.try_recv() {
            self.handle_command(thing);
        }

        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = self.params.clone();

        let egui_state = params.editor_state.clone();

        let transmitter = self.tx.clone();

        create_egui_editor(
            self.params.editor_state.clone(),
            (),
            |_, _| {},
            move |egui_ctx, _setter, _state| {
                ResizableWindow::new("res-wind").min_size(Vec2::new(800.0, 480.0)).show(
                    egui_ctx,
                    egui_state.as_ref(),
                    |ui| {
                        if ui.add(egui::Button::new("click me")).clicked() {
                            let _ = transmitter.send(Commands::ClickedUI);
                        }
                    },
                );
            },
        )
    }
}

pub enum Commands {
    ClickedUI,
}

impl Audai {
    fn handle_command(&mut self, command: Commands) {
        match command {
            Commands::ClickedUI => {
                self.regen_filters();
            }
        }
    }

    fn regen_filters(&mut self) {
        if let Some(thing) = self.audio_processor.as_mut() {
            thing.regen_filters();
        }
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
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_clap!(Audai);
nih_export_vst3!(Audai);
