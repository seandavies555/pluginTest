use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use atomic_float::AtomicF32;
use audio_processor::AudioProcessor;
use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use rust_dsp::FreqValue;
use triple_buffer::TripleBuffer;

mod audio_processor;
mod editor;

use crate::editor::Data;

#[derive(Params)]
pub struct AudaiParams {
    /// This plugin really doesn't need its own bypass parameter, but it's still useful to have a
    /// dedicated one so it can be shown in the GUI. This is linked to the host's bypass if the
    /// host supports it.
    #[id = "bypass"]
    pub bypass: BoolParam,

    #[id = "gain"]
    pub gain: FloatParam,
    gain_value_changed: Arc<AtomicBool>,
}

impl Default for AudaiParams {
    fn default() -> Self {
        let gain_value_changed = Arc::new(AtomicBool::new(false));
        let v = gain_value_changed.clone();
        let param_callback = Arc::new(move |_: f32| {
            v.store(true, Ordering::Relaxed);
        });
        Self {
            bypass: BoolParam::new("Bypass", false),
            gain: FloatParam::new(
                "Gain",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-30.0),
                    max: util::db_to_gain(30.0),
                    factor: FloatRange::gain_skew_factor(-30.0, 30.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(50.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(2))
            .with_string_to_value(formatters::s2v_f32_gain_to_db())
            .with_callback(param_callback.clone()),
            gain_value_changed,
        }
    }
}

pub struct Audai {
    params: Arc<AudaiParams>,

    audio_processor: Option<AudioProcessor>,

    diff: Arc<AtomicF32>,

    /// When the GUI is open we compute the spectrum on the audio thread and send it to the GUI.
    triple_buffer_input: triple_buffer::Input<Vec<FreqValue>>,
    /// This can be cloned and moved into the editor.
    triple_buffer_output: Arc<Mutex<triple_buffer::Output<Vec<FreqValue>>>>,
}

impl Default for Audai {
    fn default() -> Self {
        let (triple_buffer_input, triple_buffer_output) =
            TripleBuffer::new(&Vec::with_capacity(4000)).split();

        Self {
            params: Arc::new(AudaiParams::default()),
            audio_processor: None,

            diff: Arc::new(AtomicF32::new(0.0)),
            triple_buffer_input,
            triple_buffer_output: Arc::new(Mutex::new(triple_buffer_output)),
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
        if self.audio_processor.is_none() {
            self.audio_processor = Some(AudioProcessor::new(*audio_io_layout, *buffer_config));
        }

        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let Some(ref mut processor) = self.audio_processor {
            let (diff, stf) = processor.supply_audio(buffer, aux);

            if let Some(diff) = diff {
                self.diff.store(diff, Ordering::Relaxed);
            }

            if let Some(stf) = stf {
                self.triple_buffer_input.write(stf);
            }
        }

        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let data = Data { spectrum: self.triple_buffer_output.clone() };
        // crate::editor::create(data, self.params.editor_state.clone())
        Some(editor::editor2(data, self.params.clone()))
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
