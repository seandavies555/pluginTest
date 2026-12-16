use crate::hardware::{HardwareSafetyConfig, ProcessingTarget};
use audai_dsp::chain::{ChannelMode, StereoFilterChain};
use audai_dsp::optimizer::OptimizerConfig;
use serde::{Deserialize, Serialize};

pub const MAX_FILTERS_PER_CHAIN: usize = 20;
pub const MAX_DELAY_MS: f32 = 250.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EngineConfig {
    pub bypass: bool,
    pub paused: bool,
    pub channel_mode: ChannelMode,
    pub delay_ms: f32,
    pub optimizer: OptimizerConfig,
    #[serde(default)]
    pub processing_target: ProcessingTarget,
    #[serde(default)]
    pub hardware_safety: HardwareSafetyConfig,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            bypass: false,
            paused: false,
            channel_mode: ChannelMode::Linked,
            delay_ms: 0.0,
            optimizer: OptimizerConfig::default(),
            processing_target: ProcessingTarget::LocalInline,
            hardware_safety: HardwareSafetyConfig::default(),
        }
    }
}

impl EngineConfig {
    pub fn optimizer_changed(&self, other: &Self) -> bool {
        self.channel_mode != other.channel_mode || self.optimizer != other.optimizer
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetFile {
    pub version: u32,
    pub sample_rate: f32,
    pub config: EngineConfig,
    pub chain: StereoFilterChain,
    pub best_score_mse: Option<f32>,
}

impl PresetFile {
    pub const CURRENT_VERSION: u32 = 1;

    pub const fn new(
        sample_rate: f32,
        config: EngineConfig,
        chain: StereoFilterChain,
        best_score_mse: Option<f32>,
    ) -> Self {
        Self { version: Self::CURRENT_VERSION, sample_rate, config, chain, best_score_mse }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}
