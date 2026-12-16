use audai_dsp::biquad::FilterDesign;
use audai_dsp::chain::{FilterChain, StereoFilterChain};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProcessingTarget {
    #[default]
    LocalInline,
    ExternalHardware,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HardwareSafetyConfig {
    pub armed: bool,
    pub max_boost_db: f32,
    pub min_update_interval_ms: u32,
}

impl Default for HardwareSafetyConfig {
    fn default() -> Self {
        Self { armed: false, max_boost_db: 0.0, min_update_interval_ms: 250 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HardwareSinkStatus {
    pub target_name: String,
    pub armed: bool,
    pub applied_updates: u64,
    pub bypassed: bool,
    pub last_error: Option<String>,
}

pub trait HardwareEqSink: Send {
    fn name(&self) -> &str;
    fn apply_chain(&mut self, chain: &StereoFilterChain) -> Result<(), String>;
    fn set_bypass(&mut self, bypassed: bool) -> Result<(), String>;
}

#[derive(Debug, Default)]
pub struct DryRunHardwareSink {
    last_chain: Option<StereoFilterChain>,
    bypassed: bool,
}

impl DryRunHardwareSink {
    pub const fn new() -> Self {
        Self { last_chain: None, bypassed: false }
    }

    pub const fn last_chain(&self) -> Option<&StereoFilterChain> {
        self.last_chain.as_ref()
    }
}

impl HardwareEqSink for DryRunHardwareSink {
    fn name(&self) -> &'static str {
        "External Amp (Dry-Run)"
    }

    fn apply_chain(&mut self, chain: &StereoFilterChain) -> Result<(), String> {
        self.last_chain = Some(chain.clone());
        Ok(())
    }

    fn set_bypass(&mut self, bypassed: bool) -> Result<(), String> {
        self.bypassed = bypassed;
        Ok(())
    }
}

pub fn sanitize_chain_for_hardware(
    chain: &StereoFilterChain,
    safety: HardwareSafetyConfig,
) -> StereoFilterChain {
    let max_boost = safety.max_boost_db.clamp(0.0, 12.0);
    let clamp_filters = |src: &FilterChain| {
        let filters: Vec<FilterDesign> = src
            .filters
            .iter()
            .map(|f| {
                let clamped_gain = f.gain.min(max_boost);
                if (clamped_gain - f.gain).abs() < f32::EPSILON {
                    *f
                } else {
                    FilterDesign::new(f.q, f.freq, clamped_gain, f.sample_rate, f.filter_type)
                }
            })
            .collect();
        FilterChain { id: src.id, filters }
    };

    StereoFilterChain {
        id: chain.id,
        mode: chain.mode,
        left: clamp_filters(&chain.left),
        right: clamp_filters(&chain.right),
    }
}
