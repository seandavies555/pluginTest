#![allow(semicolon_in_expressions_from_non_local_macros)]

use audai_dsp::chain::{ChannelMode, StereoFilterChain};
use audai_dsp::optimizer::OptimizerMode;
use audai_engine::config::{EngineConfig, MAX_DELAY_MS, MAX_FILTERS_PER_CHAIN, PresetFile};
use audai_engine::rt::RtEngine;
use audai_engine::state::{EngineCommand, EngineShared, UiSnapshot};
use audai_ui::{AudaiUiState, UiCommand, configure_theme, draw_audai_ui};
use nih_plug::editor::Editor;
use nih_plug::prelude::*;
use nih_plug_egui::egui::Vec2;
use nih_plug_egui::resizable_window::ResizableWindow;
use nih_plug_egui::{EguiState, create_egui_editor};
use parking_lot::Mutex;
use rfd::FileDialog;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

const MAX_AUX_CHANNELS: usize = 8;

#[derive(Enum, PartialEq, Eq, Clone, Copy)]
pub enum VstOptimizerMode {
    #[name = "Fast Calibration"]
    FastCalibration,
    #[name = "Genetic Algorithm"]
    Genetic,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy)]
pub enum VstChannelMode {
    #[name = "Stereo Linked"]
    Linked,
    #[name = "Dual-Mono L/R"]
    DualMono,
}

#[derive(Params)]
pub struct AudaiVst3Params {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,

    #[persist = "learned-chain"]
    pub persisted_chain: Arc<Mutex<Option<StereoFilterChain>>>,

    #[id = "bypass"]
    pub bypass: BoolParam,

    #[id = "paused"]
    pub paused: BoolParam,

    #[id = "optimizer_mode"]
    pub optimizer_mode: EnumParam<VstOptimizerMode>,

    #[id = "channel_mode"]
    pub channel_mode: EnumParam<VstChannelMode>,

    #[id = "filters_per_chain"]
    pub filters_per_chain: IntParam,

    #[id = "target_tilt"]
    pub target_tilt: FloatParam,

    #[id = "max_cut"]
    pub max_cut: FloatParam,

    #[id = "max_boost"]
    pub max_boost: FloatParam,

    #[id = "allow_shelves"]
    pub allow_shelves: BoolParam,

    #[id = "delay_ms"]
    pub delay_ms: FloatParam,

    #[id = "calibration_frames"]
    pub calibration_frames: IntParam,

    #[id = "chains_per_generation"]
    pub chains_per_generation: IntParam,

    #[id = "scores_needed"]
    pub scores_needed: IntParam,

    #[id = "promotion_percentage"]
    pub promotion_percentage: FloatParam,

    #[id = "random_percentage"]
    pub random_percentage: FloatParam,
}

impl Default for AudaiVst3Params {
    fn default() -> Self {
        let def = EngineConfig::default();
        Self {
            editor_state: EguiState::from_size(940, 640),
            persisted_chain: Arc::new(Mutex::new(None)),
            bypass: BoolParam::new("Bypass", def.bypass),
            paused: BoolParam::new("Pause", def.paused),
            optimizer_mode: EnumParam::new("Optimizer Mode", VstOptimizerMode::FastCalibration),
            channel_mode: EnumParam::new("Channel Mode", VstChannelMode::Linked),
            filters_per_chain: IntParam::new(
                "Filters Per Chain",
                def.optimizer.filters_per_chain as i32,
                IntRange::Linear { min: 1, max: MAX_FILTERS_PER_CHAIN as i32 },
            ),
            target_tilt: FloatParam::new(
                "Target Tilt",
                def.optimizer.target.tilt_db_per_octave,
                FloatRange::Linear { min: -2.0, max: 1.0 },
            ),
            max_cut: FloatParam::new(
                "Max Cut",
                def.optimizer.bounds.gain_min,
                FloatRange::Linear { min: -18.0, max: 0.0 },
            ),
            max_boost: FloatParam::new(
                "Max Boost",
                def.optimizer.bounds.gain_max,
                FloatRange::Linear { min: 0.0, max: 12.0 },
            ),
            allow_shelves: BoolParam::new("Allow Shelves", def.optimizer.bounds.allow_shelves),
            delay_ms: FloatParam::new(
                "Delay Compensation",
                def.delay_ms,
                FloatRange::Linear { min: 0.0, max: MAX_DELAY_MS },
            ),
            calibration_frames: IntParam::new(
                "Calibration Frames",
                def.optimizer.calibration_frames as i32,
                IntRange::Linear { min: 1, max: 16 },
            ),
            chains_per_generation: IntParam::new(
                "Chains Per Generation",
                def.optimizer.ga_chains_per_generation as i32,
                IntRange::Linear { min: 2, max: 60 },
            ),
            scores_needed: IntParam::new(
                "Scores Needed",
                def.optimizer.ga_scores_needed as i32,
                IntRange::Linear { min: 1, max: 20 },
            ),
            promotion_percentage: FloatParam::new(
                "Promotion Percentage",
                def.optimizer.ga_promotion_percentage,
                FloatRange::Linear { min: 0.05, max: 0.8 },
            ),
            random_percentage: FloatParam::new(
                "Random Percentage",
                def.optimizer.ga_random_percentage,
                FloatRange::Linear { min: 0.0, max: 0.5 },
            ),
        }
    }
}

impl AudaiVst3Params {
    fn to_engine_config(&self) -> EngineConfig {
        let mut cfg = EngineConfig {
            bypass: self.bypass.value(),
            paused: self.paused.value(),
            channel_mode: match self.channel_mode.value() {
                VstChannelMode::Linked => ChannelMode::Linked,
                VstChannelMode::DualMono => ChannelMode::DualMono,
            },
            delay_ms: self.delay_ms.value(),
            ..EngineConfig::default()
        };
        cfg.optimizer.mode = match self.optimizer_mode.value() {
            VstOptimizerMode::FastCalibration => OptimizerMode::FastCalibration,
            VstOptimizerMode::Genetic => OptimizerMode::Genetic,
        };
        cfg.optimizer.filters_per_chain = self.filters_per_chain.value().max(1) as usize;
        cfg.optimizer.target.tilt_db_per_octave = self.target_tilt.value();
        cfg.optimizer.bounds.gain_min = self.max_cut.value();
        cfg.optimizer.bounds.gain_max = self.max_boost.value();
        cfg.optimizer.bounds.allow_shelves = self.allow_shelves.value();
        cfg.optimizer.calibration_frames = self.calibration_frames.value().max(1) as usize;
        cfg.optimizer.ga_chains_per_generation = self.chains_per_generation.value().max(2) as usize;
        cfg.optimizer.ga_scores_needed = self.scores_needed.value().max(1) as usize;
        cfg.optimizer.ga_promotion_percentage = self.promotion_percentage.value();
        cfg.optimizer.ga_random_percentage = self.random_percentage.value();
        cfg
    }

    fn apply_engine_config(&self, setter: &ParamSetter, cfg: &EngineConfig) {
        set_bool(setter, &self.bypass, cfg.bypass);
        set_bool(setter, &self.paused, cfg.paused);
        set_enum(
            setter,
            &self.optimizer_mode,
            match cfg.optimizer.mode {
                OptimizerMode::FastCalibration => VstOptimizerMode::FastCalibration,
                OptimizerMode::Genetic => VstOptimizerMode::Genetic,
            },
        );
        set_enum(
            setter,
            &self.channel_mode,
            match cfg.channel_mode {
                ChannelMode::Linked => VstChannelMode::Linked,
                ChannelMode::DualMono => VstChannelMode::DualMono,
            },
        );
        set_int(setter, &self.filters_per_chain, cfg.optimizer.filters_per_chain as i32);
        set_float(setter, &self.target_tilt, cfg.optimizer.target.tilt_db_per_octave);
        set_float(setter, &self.max_cut, cfg.optimizer.bounds.gain_min);
        set_float(setter, &self.max_boost, cfg.optimizer.bounds.gain_max);
        set_bool(setter, &self.allow_shelves, cfg.optimizer.bounds.allow_shelves);
        set_float(setter, &self.delay_ms, cfg.delay_ms);
        set_int(setter, &self.calibration_frames, cfg.optimizer.calibration_frames as i32);
        set_int(setter, &self.chains_per_generation, cfg.optimizer.ga_chains_per_generation as i32);
        set_int(setter, &self.scores_needed, cfg.optimizer.ga_scores_needed as i32);
        set_float(setter, &self.promotion_percentage, cfg.optimizer.ga_promotion_percentage);
        set_float(setter, &self.random_percentage, cfg.optimizer.ga_random_percentage);
    }
}

fn set_bool(setter: &ParamSetter, param: &BoolParam, val: bool) {
    if param.value() != val {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, val);
        setter.end_set_parameter(param);
    }
}

fn set_int(setter: &ParamSetter, param: &IntParam, val: i32) {
    if param.value() != val {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, val);
        setter.end_set_parameter(param);
    }
}

fn set_float(setter: &ParamSetter, param: &FloatParam, val: f32) {
    if (param.value() - val).abs() > 1e-5 {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, val);
        setter.end_set_parameter(param);
    }
}

fn set_enum<T: Enum + PartialEq + 'static>(setter: &ParamSetter, param: &EnumParam<T>, val: T) {
    if param.value() != val {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, val);
        setter.end_set_parameter(param);
    }
}

pub struct AudaiVst3 {
    params: Arc<AudaiVst3Params>,
    shared: Arc<EngineShared>,
    engine: Option<RtEngine>,
}

impl Default for AudaiVst3 {
    fn default() -> Self {
        let params = Arc::new(AudaiVst3Params::default());
        let shared = EngineShared::new(params.to_engine_config());
        Self { params, shared, engine: None }
    }
}

impl Plugin for AudaiVst3 {
    const NAME: &'static str = "Audai";
    const VENDOR: &'static str = "Sean Davies";
    const URL: &'static str = "https://github.com/seandavies/audai";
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
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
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
        self.engine = None;

        let main_ch = audio_io_layout.main_output_channels.map_or(2, |c| c.get() as usize);
        let aux_ch: usize =
            audio_io_layout.aux_input_ports.iter().map(|c| c.get() as usize).sum::<usize>().max(1);

        self.shared.set_config(self.params.to_engine_config());
        let persisted = self.params.persisted_chain.lock().clone();

        self.engine = Some(RtEngine::spawn(
            buffer_config.sample_rate,
            main_ch,
            aux_ch,
            buffer_config.max_buffer_size as usize,
            self.shared.clone(),
            persisted,
        ));
        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(engine) = self.engine.as_mut() else {
            return ProcessStatus::Normal;
        };

        let mut aux_slices: [&[f32]; MAX_AUX_CHANNELS] = [&[]; MAX_AUX_CHANNELS];
        let mut aux_count = 0;
        for bus in aux.inputs.iter() {
            for ch in bus.as_slice_immutable() {
                if aux_count < MAX_AUX_CHANNELS {
                    aux_slices[aux_count] = ch;
                    aux_count += 1;
                }
            }
        }

        engine.process(buffer.as_slice(), &aux_slices[..aux_count]);
        ProcessStatus::Normal
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = self.params.clone();
        let shared = self.shared.clone();
        let egui_state = params.editor_state.clone();

        create_egui_editor(
            params.editor_state.clone(),
            AudaiUiState::default(),
            |ctx, _| configure_theme(ctx),
            move |ctx, setter, ui_state| {
                ctx.request_repaint_after(Duration::from_millis(33));

                let host_cfg = params.to_engine_config();
                if host_cfg != shared.config() {
                    shared.set_config(host_cfg);
                }

                let snapshot = shared.snapshot();
                if let Some(best) = &snapshot.best_chain {
                    let mut guard = params.persisted_chain.lock();
                    if guard.as_ref().is_none_or(|prev| prev.id != best.id) {
                        *guard = Some(best.clone());
                    }
                }

                ResizableWindow::new("audai-vst3-window").min_size(Vec2::new(820.0, 560.0)).show(
                    ctx,
                    egui_state.as_ref(),
                    |ui| {
                        let actions = draw_audai_ui(ui, ui_state, &host_cfg, &snapshot);

                        if let Some(next_cfg) = actions.updated_config {
                            params.apply_engine_config(setter, &next_cfg);
                            shared.set_config(next_cfg);
                        }
                        if let Some(cmd) = actions.command {
                            match cmd {
                                UiCommand::Reset => {
                                    *params.persisted_chain.lock() = None;
                                    shared.send_command(EngineCommand::Reset);
                                }
                                UiCommand::DetectDelay => {
                                    shared.send_command(EngineCommand::DetectDelay);
                                }
                                UiCommand::ExportJson => {
                                    if let Some(chain) = snapshot.best_chain.clone() {
                                        export_preset(ui_state, &snapshot, &host_cfg, chain);
                                    }
                                }
                                UiCommand::ImportJson => {
                                    import_preset(ui_state, &params, setter, &shared);
                                }
                            }
                        }
                    },
                );
            },
        )
    }
}

fn export_preset(
    ui_state: &mut AudaiUiState,
    snapshot: &UiSnapshot,
    cfg: &EngineConfig,
    chain: StereoFilterChain,
) {
    if let Some(path) = FileDialog::new()
        .add_filter("JSON Preset", &["json"])
        .set_file_name("audai-preset.json")
        .save_file()
    {
        let preset =
            PresetFile::new(snapshot.sample_rate.max(48000.0), *cfg, chain, snapshot.best_score);
        match preset.to_json_pretty().map(|json| fs::write(&path, json)) {
            Ok(Ok(())) => {
                ui_state.status_banner = Some(format!("Exported preset to {}", path.display()));
            }
            Ok(Err(e)) => ui_state.status_banner = Some(format!("Write failed: {e}")),
            Err(e) => ui_state.status_banner = Some(format!("Serialize failed: {e}")),
        }
    }
}

fn import_preset(
    ui_state: &mut AudaiUiState,
    params: &AudaiVst3Params,
    setter: &ParamSetter,
    shared: &EngineShared,
) {
    if let Some(path) = FileDialog::new().add_filter("JSON Preset", &["json"]).pick_file() {
        match fs::read_to_string(&path).map(|text| PresetFile::from_json(&text)) {
            Ok(Ok(preset)) => {
                params.apply_engine_config(setter, &preset.config);
                shared.set_config(preset.config);
                *params.persisted_chain.lock() = Some(preset.chain.clone());
                shared.send_command(EngineCommand::ApplyChain(preset.chain));
                ui_state.status_banner = Some(format!("Loaded preset from {}", path.display()));
            }
            Ok(Err(e)) => ui_state.status_banner = Some(format!("Invalid preset JSON: {e}")),
            Err(e) => ui_state.status_banner = Some(format!("Read failed: {e}")),
        }
    }
}

impl Vst3Plugin for AudaiVst3 {
    const VST3_CLASS_ID: [u8; 16] = *b"AudaiAudai000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nih_export_vst3!(AudaiVst3);
