use crate::config::EngineConfig;
use crate::hardware::{HardwareSinkStatus, ProcessingTarget};
use audai_dsp::FreqValue;
use audai_dsp::chain::StereoFilterChain;
use audai_dsp::optimizer::OptimizerProgress;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

pub const MAX_HISTORY_POINTS: usize = 200;

#[derive(Debug, Clone, Default)]
pub struct UiSnapshot {
    pub sample_rate: f32,
    pub active_left_curve: Vec<FreqValue>,
    pub active_right_curve: Vec<FreqValue>,
    pub best_left_curve: Vec<FreqValue>,
    pub best_right_curve: Vec<FreqValue>,
    pub diff_left_curve: Vec<FreqValue>,
    pub diff_right_curve: Vec<FreqValue>,
    pub target_curve: Vec<FreqValue>,
    pub best_chain: Option<StereoFilterChain>,
    pub best_score: Option<f32>,
    pub fitness_history: Vec<(usize, f32)>,
    pub progress: OptimizerProgress,
    pub detected_delay_ms: Option<f32>,
    pub signal_rms: f32,
    pub hardware_status: Option<HardwareSinkStatus>,
}

#[derive(Debug, Clone)]
pub enum EngineCommand {
    ApplyChain(StereoFilterChain),
    Reset,
    DetectDelay,
}

pub struct EngineShared {
    config: RwLock<EngineConfig>,
    bypass: AtomicBool,
    paused: AtomicBool,
    external_eq: AtomicBool,
    config_dirty: AtomicBool,
    shutdown: AtomicBool,
    snapshot: Mutex<UiSnapshot>,
    cmd_tx: Mutex<Option<mpsc::Sender<EngineCommand>>>,
}

impl EngineShared {
    pub fn new(initial_config: EngineConfig) -> Arc<Self> {
        Arc::new(Self {
            bypass: AtomicBool::new(initial_config.bypass),
            paused: AtomicBool::new(initial_config.paused),
            external_eq: AtomicBool::new(matches!(
                initial_config.processing_target,
                ProcessingTarget::ExternalHardware
            )),
            config: RwLock::new(initial_config),
            config_dirty: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            snapshot: Mutex::new(UiSnapshot::default()),
            cmd_tx: Mutex::new(None),
        })
    }

    pub fn config(&self) -> EngineConfig {
        *self.config.read()
    }

    pub fn update_config<F: FnOnce(&mut EngineConfig)>(&self, edit: F) {
        let mut guard = self.config.write();
        let before = *guard;
        edit(&mut guard);
        let after = *guard;
        drop(guard);

        self.bypass.store(after.bypass, Ordering::Release);
        self.paused.store(after.paused, Ordering::Release);
        self.external_eq.store(
            matches!(after.processing_target, ProcessingTarget::ExternalHardware),
            Ordering::Release,
        );
        if before != after {
            self.config_dirty.store(true, Ordering::Release);
        }
    }

    pub fn set_config(&self, next: EngineConfig) {
        self.update_config(|c| *c = next);
    }

    pub fn is_bypassed(&self) -> bool {
        self.bypass.load(Ordering::Acquire)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn is_external_eq(&self) -> bool {
        self.external_eq.load(Ordering::Acquire)
    }

    pub fn take_config_dirty(&self) -> bool {
        self.config_dirty.swap(false, Ordering::AcqRel)
    }

    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::Release);
    }

    pub fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::Acquire)
    }

    pub fn reset_shutdown(&self) {
        self.shutdown.store(false, Ordering::Release);
    }

    pub fn attach_command_sender(&self, tx: mpsc::Sender<EngineCommand>) {
        *self.cmd_tx.lock() = Some(tx);
    }

    pub fn send_command(&self, cmd: EngineCommand) {
        if let Some(tx) = self.cmd_tx.lock().as_ref() {
            let _ = tx.send(cmd);
        }
    }

    pub fn snapshot(&self) -> UiSnapshot {
        self.snapshot.lock().clone()
    }

    pub fn mutate_snapshot<F: FnOnce(&mut UiSnapshot)>(&self, edit: F) {
        edit(&mut self.snapshot.lock());
    }
}
