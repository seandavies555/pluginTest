use crate::config::{EngineConfig, MAX_DELAY_MS};
use crate::hardware::{
    HardwareEqSink, HardwareSinkStatus, ProcessingTarget, sanitize_chain_for_hardware,
};
use crate::queue::{AudioChunk, AudioChunkConsumer};
use crate::state::{EngineCommand, EngineShared, MAX_HISTORY_POINTS};
use audai_dsp::biquad::{FC_MAX, FC_MIN};
use audai_dsp::chain::{ChannelMode, FilterChain, StereoFilterChain};
use audai_dsp::delay::estimate_delay_samples;
use audai_dsp::optimizer::direct_fit::DirectFitOptimizer;
use audai_dsp::optimizer::genetic::GeneticOptimizer;
use audai_dsp::optimizer::{MeasuredDiff, OptimizerMode, OptimizerUpdate, compute_target_diff};
use audai_dsp::spectrum::{WELCH_FFT_SIZE, WelchAnalyzer, compute_band_weights};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};
use uuid::Uuid;

const ANALYSIS_WINDOW_SAMPLES: usize = WELCH_FFT_SIZE * 3;
const HOP_BETWEEN_MEASUREMENTS: usize = WELCH_FFT_SIZE;
const SETTLING_MARGIN_SAMPLES: usize = 8192;
const EXTERNAL_SETTLING_MARGIN_SAMPLES: usize = 16384;
const RING_SECONDS: usize = 6;

struct SampleRing {
    buf: Vec<f32>,
    write_pos: usize,
    filled: usize,
}

impl SampleRing {
    fn new(capacity: usize) -> Self {
        Self { buf: vec![0.0; capacity.max(1)], write_pos: 0, filled: 0 }
    }

    fn push_slice(&mut self, data: &[f32]) {
        let cap = self.buf.len();
        for &s in data {
            self.buf[self.write_pos] = s;
            self.write_pos = (self.write_pos + 1) % cap;
            if self.filled < cap {
                self.filled += 1;
            }
        }
    }

    fn copy_recent(&self, len: usize, delay_samples: usize, out: &mut Vec<f32>) -> bool {
        let needed = len + delay_samples;
        if self.filled < needed || needed > self.buf.len() {
            return false;
        }
        out.clear();
        out.reserve(len);
        let cap = self.buf.len();
        let start = (self.write_pos + cap - needed) % cap;
        let first_len = (cap - start).min(len);
        out.extend_from_slice(&self.buf[start..start + first_len]);
        let rem = len - first_len;
        if rem > 0 {
            out.extend_from_slice(&self.buf[..rem]);
        }
        true
    }
}

enum ChannelOptimizer {
    Fast(Box<DirectFitOptimizer>),
    Genetic(Box<GeneticOptimizer>),
}

impl ChannelOptimizer {
    fn new(
        sample_rate: f32,
        config: EngineConfig,
        initial: Option<FilterChain>,
        seed: Option<u64>,
    ) -> Self {
        match config.optimizer.mode {
            OptimizerMode::FastCalibration => Self::Fast(Box::new(DirectFitOptimizer::new(
                sample_rate,
                config.optimizer,
                initial,
            ))),
            OptimizerMode::Genetic => {
                Self::Genetic(Box::new(GeneticOptimizer::new(sample_rate, config.optimizer, seed)))
            }
        }
    }

    fn current_chain(&self) -> &FilterChain {
        match self {
            Self::Fast(opt) => opt.current_chain(),
            Self::Genetic(opt) => opt.current_chain(),
        }
    }

    fn best_chain(&self) -> Option<&FilterChain> {
        match self {
            Self::Fast(opt) => opt.best_chain(),
            Self::Genetic(opt) => opt.best_chain(),
        }
    }

    fn supply(
        &mut self,
        measured: &MeasuredDiff,
        signal_rms: f32,
        chain_id: Uuid,
    ) -> OptimizerUpdate {
        match self {
            Self::Fast(opt) => opt.supply_measurement(measured, signal_rms),
            Self::Genetic(opt) => opt.supply_measurement(measured, signal_rms, chain_id),
        }
    }
}

pub struct BgWorker {
    sample_rate: f32,
    shared: Arc<EngineShared>,
    audio_rx: AudioChunkConsumer,
    chain_tx: mpsc::Sender<StereoFilterChain>,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    recycle_rx: Option<mpsc::Receiver<StereoFilterChain>>,
    ref_rings: Vec<SampleRing>,
    aux_rings: Vec<SampleRing>,
    analyzer: WelchAnalyzer,
    config: EngineConfig,
    left_opt: ChannelOptimizer,
    right_opt: Option<ChannelOptimizer>,
    active_chain: StereoFilterChain,
    best_chain: Option<StereoFilterChain>,
    samples_since_calc: usize,
    was_paused: bool,
    was_bypassed: bool,
    seed: Option<u64>,
    hardware_sink: Option<Box<dyn HardwareEqSink>>,
    hardware_updates: u64,
    last_hw_push: Option<Instant>,
    last_hw_error: Option<String>,
    scratch_ref_l: Vec<f32>,
    scratch_ref_r: Vec<f32>,
    scratch_aux_l: Vec<f32>,
    scratch_aux_r: Vec<f32>,
}

impl BgWorker {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sample_rate: f32,
        num_main_channels: usize,
        num_aux_channels: usize,
        shared: Arc<EngineShared>,
        audio_rx: AudioChunkConsumer,
        chain_tx: mpsc::Sender<StereoFilterChain>,
        cmd_rx: mpsc::Receiver<EngineCommand>,
        recycle_rx: Option<mpsc::Receiver<StereoFilterChain>>,
        initial_chain: Option<StereoFilterChain>,
        seed: Option<u64>,
        hardware_sink: Option<Box<dyn HardwareEqSink>>,
    ) -> Self {
        let ring_cap = ((sample_rate as usize) * RING_SECONDS).max(ANALYSIS_WINDOW_SAMPLES * 2);
        let config = shared.config();

        let (init_l, init_r) = match &initial_chain {
            Some(c) => (Some(c.left.clone()), Some(c.right.clone())),
            None => (None, None),
        };

        let left_opt = ChannelOptimizer::new(sample_rate, config, init_l, seed);
        let right_opt = match config.channel_mode {
            ChannelMode::Linked => None,
            ChannelMode::DualMono => {
                Some(ChannelOptimizer::new(sample_rate, config, init_r, seed.map(|s| s + 1)))
            }
        };

        let active_chain = compose_stereo_chain(config.channel_mode, &left_opt, right_opt.as_ref());

        let mut worker = Self {
            sample_rate,
            shared,
            audio_rx,
            chain_tx,
            cmd_rx,
            recycle_rx,
            ref_rings: (0..num_main_channels.max(1)).map(|_| SampleRing::new(ring_cap)).collect(),
            aux_rings: (0..num_aux_channels.max(1)).map(|_| SampleRing::new(ring_cap)).collect(),
            analyzer: WelchAnalyzer::new(sample_rate),
            config,
            left_opt,
            right_opt,
            active_chain: active_chain.clone(),
            best_chain: initial_chain,
            samples_since_calc: 0,
            was_paused: config.paused,
            was_bypassed: config.bypass,
            seed,
            hardware_sink,
            hardware_updates: 0,
            last_hw_push: None,
            last_hw_error: None,
            scratch_ref_l: Vec::with_capacity(ANALYSIS_WINDOW_SAMPLES),
            scratch_ref_r: Vec::with_capacity(ANALYSIS_WINDOW_SAMPLES),
            scratch_aux_l: Vec::with_capacity(ANALYSIS_WINDOW_SAMPLES),
            scratch_aux_r: Vec::with_capacity(ANALYSIS_WINDOW_SAMPLES),
        };

        worker.dispatch_active_chain(active_chain, true);
        worker.publish_best_snapshot();
        worker.publish_active_curves();
        worker.publish_hardware_status();
        worker
    }

    pub fn run_loop(&mut self) {
        while !self.shared.is_shutdown() {
            let worked = self.step();
            if !worked {
                sleep(Duration::from_millis(2));
            }
        }
    }

    pub fn step(&mut self) -> bool {
        if let Some(rx) = &self.recycle_rx {
            while rx.try_recv().is_ok() {}
        }

        self.handle_commands();
        self.handle_config_changes();

        let mut processed_any = false;
        while self.process_next_chunk() {
            processed_any = true;
        }
        let _ = self.audio_rx.take_dropped_count();
        processed_any
    }

    fn handle_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                EngineCommand::Reset => {
                    self.reinit_optimizers(None);
                }
                EngineCommand::ApplyChain(chain) => {
                    let adapted = chain.with_sample_rate(self.sample_rate);
                    self.best_chain = Some(adapted.clone());
                    self.dispatch_active_chain(adapted.clone(), true);
                    self.reinit_optimizers(Some(adapted));
                }
                EngineCommand::DetectDelay => {
                    self.run_delay_detection();
                }
            }
        }
    }

    fn handle_config_changes(&mut self) {
        let is_bypassed = self.shared.is_bypassed();
        if is_bypassed != self.was_bypassed {
            self.was_bypassed = is_bypassed;
            self.sync_hardware_bypass(is_bypassed);
        }

        let is_paused = self.shared.is_paused();
        if is_paused != self.was_paused {
            self.was_paused = is_paused;
            if is_paused {
                if let Some(best) = self.best_chain.clone() {
                    self.dispatch_active_chain(best, true);
                    self.publish_active_curves();
                }
            } else {
                self.samples_since_calc = 0;
                let cur = compose_stereo_chain(
                    self.config.channel_mode,
                    &self.left_opt,
                    self.right_opt.as_ref(),
                );
                self.dispatch_active_chain(cur, true);
                self.publish_active_curves();
            }
        }

        if self.shared.take_config_dirty() {
            let prev = self.config;
            let next = self.shared.config();
            let needs_reset = prev.optimizer_changed(&next);
            let newly_armed = !prev.hardware_safety.armed && next.hardware_safety.armed;
            let safety_changed = prev.hardware_safety != next.hardware_safety
                || prev.processing_target != next.processing_target;
            self.config = next;

            if needs_reset {
                let keep = if matches!(next.optimizer.mode, OptimizerMode::FastCalibration) {
                    self.best_chain.clone()
                } else {
                    None
                };
                self.reinit_optimizers(keep);
            } else {
                if newly_armed {
                    let chain = self.active_chain.clone();
                    self.dispatch_active_chain(chain, true);
                }
                if safety_changed {
                    self.publish_hardware_status();
                }
                self.publish_active_curves();
            }
        }
    }

    fn reinit_optimizers(&mut self, initial: Option<StereoFilterChain>) {
        let (init_l, init_r) = match &initial {
            Some(c) => (Some(c.left.clone()), Some(c.right.clone())),
            None => (None, None),
        };
        self.left_opt = ChannelOptimizer::new(self.sample_rate, self.config, init_l, self.seed);
        self.right_opt = match self.config.channel_mode {
            ChannelMode::Linked => None,
            ChannelMode::DualMono => Some(ChannelOptimizer::new(
                self.sample_rate,
                self.config,
                init_r,
                self.seed.map(|s| s + 1),
            )),
        };

        let active =
            compose_stereo_chain(self.config.channel_mode, &self.left_opt, self.right_opt.as_ref());
        self.best_chain = initial;
        self.samples_since_calc = 0;
        self.dispatch_active_chain(active, true);

        self.shared.mutate_snapshot(|snap| {
            snap.diff_left_curve.clear();
            snap.diff_right_curve.clear();
            snap.best_score = None;
            snap.fitness_history.clear();
        });
        self.publish_best_snapshot();
        self.publish_active_curves();
    }

    fn run_delay_detection(&mut self) {
        let max_delay_samples =
            ((MAX_DELAY_MS * self.sample_rate / 1000.0).round() as usize).max(1);
        let len = 32768;
        if !self.ref_rings[0].copy_recent(len, 0, &mut self.scratch_ref_l)
            || !self.aux_rings[0].copy_recent(len, 0, &mut self.scratch_aux_l)
        {
            return;
        }
        if let Some(lag_samples) =
            estimate_delay_samples(&self.scratch_ref_l, &self.scratch_aux_l, max_delay_samples)
        {
            let delay_ms =
                (lag_samples as f32 * 1000.0 / self.sample_rate).clamp(0.0, MAX_DELAY_MS);
            self.config.delay_ms = delay_ms;
            self.shared.update_config(|c| c.delay_ms = delay_ms);
            self.shared.mutate_snapshot(|snap| {
                snap.detected_delay_ms = Some(delay_ms);
            });
        }
    }

    pub fn process_next_chunk(&mut self) -> bool {
        let mut chain_id = None;
        let mut new_samples = 0;

        let popped = self.audio_rx.try_pop_with(|chunk: &AudioChunk| {
            chain_id = chunk.chain_id;
            new_samples = chunk.main_samples;

            for (i, ch) in chunk.main.iter().enumerate() {
                if let Some(ring) = self.ref_rings.get_mut(i) {
                    ring.push_slice(&ch[..new_samples]);
                }
            }
            let aux_n = chunk.aux_samples.min(new_samples);
            for (i, ch) in chunk.aux.iter().enumerate() {
                if let Some(ring) = self.aux_rings.get_mut(i) {
                    ring.push_slice(&ch[..aux_n]);
                }
            }
        });

        if !popped {
            return false;
        }

        if let Some(cid) = chain_id
            && cid == self.active_chain.id
            && !self.shared.is_paused()
        {
            self.samples_since_calc += new_samples;
        }

        let settling = match self.config.processing_target {
            ProcessingTarget::LocalInline => SETTLING_MARGIN_SAMPLES,
            ProcessingTarget::ExternalHardware => EXTERNAL_SETTLING_MARGIN_SAMPLES,
        };
        let needed = ANALYSIS_WINDOW_SAMPLES + settling;
        if self.samples_since_calc >= needed {
            self.evaluate_window();
        }
        true
    }

    fn evaluate_window(&mut self) {
        let delay_samples = (self.config.delay_ms.clamp(0.0, MAX_DELAY_MS) * self.sample_rate
            / 1000.0)
            .round() as usize;

        if !self.ref_rings[0].copy_recent(
            ANALYSIS_WINDOW_SAMPLES,
            delay_samples,
            &mut self.scratch_ref_l,
        ) || !self.aux_rings[0].copy_recent(ANALYSIS_WINDOW_SAMPLES, 0, &mut self.scratch_aux_l)
        {
            return;
        }

        let has_ref_r = self.ref_rings.len() > 1
            && self.ref_rings[1].copy_recent(
                ANALYSIS_WINDOW_SAMPLES,
                delay_samples,
                &mut self.scratch_ref_r,
            );
        let has_aux_r = self.aux_rings.len() > 1
            && self.aux_rings[1].copy_recent(ANALYSIS_WINDOW_SAMPLES, 0, &mut self.scratch_aux_r);

        match self.config.channel_mode {
            ChannelMode::Linked => self.evaluate_linked(has_ref_r, has_aux_r),
            ChannelMode::DualMono => self.evaluate_dual_mono(has_ref_r, has_aux_r),
        }
    }

    fn evaluate_linked(&mut self, has_ref_r: bool, has_aux_r: bool) {
        let ref_analysis = if has_ref_r {
            self.analyzer.analyze_channels(&[&self.scratch_ref_l, &self.scratch_ref_r])
        } else {
            self.analyzer.analyze_channel(&self.scratch_ref_l)
        };
        let aux_analysis = if has_aux_r {
            self.analyzer.analyze_channels(&[&self.scratch_aux_l, &self.scratch_aux_r])
        } else {
            self.analyzer.analyze_channel(&self.scratch_aux_l)
        };

        let signal_rms = ref_analysis.rms.min(aux_analysis.rms);
        let weights = compute_band_weights(&ref_analysis.bands);
        let measured = compute_target_diff(
            &ref_analysis.bands,
            &aux_analysis.bands,
            &weights,
            self.config.optimizer.target,
        );

        let update = self.left_opt.supply(&measured, signal_rms, self.active_chain.left.id);
        self.apply_linked_update(update, signal_rms);
    }

    fn evaluate_dual_mono(&mut self, has_ref_r: bool, has_aux_r: bool) {
        let ref_l = self.analyzer.analyze_channel(&self.scratch_ref_l);
        let aux_l = self.analyzer.analyze_channel(&self.scratch_aux_l);
        let ref_r = if has_ref_r {
            self.analyzer.analyze_channel(&self.scratch_ref_r)
        } else {
            ref_l.clone()
        };
        let aux_r = if has_aux_r {
            self.analyzer.analyze_channel(&self.scratch_aux_r)
        } else {
            aux_l.clone()
        };

        let rms_l = ref_l.rms.min(aux_l.rms);
        let rms_r = ref_r.rms.min(aux_r.rms);
        let signal_rms = rms_l.min(rms_r);

        let weights_l = compute_band_weights(&ref_l.bands);
        let weights_r = compute_band_weights(&ref_r.bands);
        let diff_l = compute_target_diff(
            &ref_l.bands,
            &aux_l.bands,
            &weights_l,
            self.config.optimizer.target,
        );
        let diff_r = compute_target_diff(
            &ref_r.bands,
            &aux_r.bands,
            &weights_r,
            self.config.optimizer.target,
        );

        let upd_l = self.left_opt.supply(&diff_l, rms_l, self.active_chain.left.id);
        let upd_r = self
            .right_opt
            .as_mut()
            .map(|opt| opt.supply(&diff_r, rms_r, self.active_chain.right.id));

        let switched =
            upd_l.next_chain.is_some() || upd_r.as_ref().is_some_and(|u| u.next_chain.is_some());
        if switched {
            self.samples_since_calc = 0;
            let next_stereo = compose_stereo_chain(
                ChannelMode::DualMono,
                &self.left_opt,
                self.right_opt.as_ref(),
            );
            self.dispatch_active_chain(next_stereo, false);
        } else {
            self.samples_since_calc =
                self.samples_since_calc.saturating_sub(HOP_BETWEEN_MEASUREMENTS);
        }

        let new_best_l = upd_l.new_best;
        let new_best_r = upd_r.and_then(|u| u.new_best);

        if let Some((best_l, score_l, diff_curve_l, generation)) = new_best_l {
            let (best_r, score_r, diff_curve_r) = match new_best_r {
                Some((r, sc, d, _)) => (r, sc, d),
                None => (
                    self.right_opt
                        .as_ref()
                        .and_then(ChannelOptimizer::best_chain)
                        .cloned()
                        .unwrap_or_else(|| self.active_chain.right.clone()),
                    score_l,
                    diff_r.diff,
                ),
            };
            let avg_score = f32::midpoint(score_l, score_r);
            let best_stereo = StereoFilterChain::dual_mono(best_l.clone(), best_r.clone());
            self.best_chain = Some(best_stereo.clone());
            self.shared.mutate_snapshot(|snap| {
                snap.best_left_curve = best_l.get_transfer_function(FC_MIN, FC_MAX, 48);
                snap.best_right_curve = best_r.get_transfer_function(FC_MIN, FC_MAX, 48);
                snap.diff_left_curve = diff_curve_l;
                snap.diff_right_curve = diff_curve_r;
                snap.best_chain = Some(best_stereo);
                snap.best_score = Some(avg_score);
                snap.fitness_history.push((generation, avg_score));
                if snap.fitness_history.len() > MAX_HISTORY_POINTS {
                    let excess = snap.fitness_history.len() - MAX_HISTORY_POINTS;
                    snap.fitness_history.drain(..excess);
                }
            });
        }

        self.shared.mutate_snapshot(|snap| {
            snap.progress = upd_l.progress;
            snap.signal_rms = signal_rms;
        });
        self.publish_active_curves();
    }

    fn apply_linked_update(&mut self, update: OptimizerUpdate, signal_rms: f32) {
        if let Some(next_chain) = update.next_chain {
            self.samples_since_calc = 0;
            let next_stereo = StereoFilterChain::linked(next_chain);
            self.dispatch_active_chain(next_stereo, false);
        } else {
            self.samples_since_calc =
                self.samples_since_calc.saturating_sub(HOP_BETWEEN_MEASUREMENTS);
        }

        if let Some((best, score, diff, generation)) = update.new_best {
            let best_stereo = StereoFilterChain::linked(best.clone());
            self.best_chain = Some(best_stereo.clone());
            self.shared.mutate_snapshot(|snap| {
                snap.best_left_curve = best.get_transfer_function(FC_MIN, FC_MAX, 48);
                snap.best_right_curve.clear();
                snap.diff_left_curve = diff;
                snap.diff_right_curve.clear();
                snap.best_chain = Some(best_stereo);
                snap.best_score = Some(score);
                snap.fitness_history.push((generation, score));
                if snap.fitness_history.len() > MAX_HISTORY_POINTS {
                    let excess = snap.fitness_history.len() - MAX_HISTORY_POINTS;
                    snap.fitness_history.drain(..excess);
                }
            });
        }

        self.shared.mutate_snapshot(|snap| {
            snap.progress = update.progress;
            snap.signal_rms = signal_rms;
        });
        self.publish_active_curves();
    }

    fn dispatch_active_chain(&mut self, chain: StereoFilterChain, force_hw: bool) {
        let _ = self.chain_tx.send(chain.clone());
        self.active_chain = chain;

        if !matches!(self.config.processing_target, ProcessingTarget::ExternalHardware) {
            return;
        }
        let safety = self.config.hardware_safety;
        if !safety.armed {
            self.publish_hardware_status();
            return;
        }

        let min_interval = Duration::from_millis(u64::from(safety.min_update_interval_ms));
        let now = Instant::now();
        if !force_hw
            && !min_interval.is_zero()
            && self.last_hw_push.is_some_and(|prev| now.duration_since(prev) < min_interval)
        {
            return;
        }

        let safe_chain = sanitize_chain_for_hardware(&self.active_chain, safety);
        if let Some(sink) = self.hardware_sink.as_mut() {
            match sink.apply_chain(&safe_chain) {
                Ok(()) => {
                    self.hardware_updates += 1;
                    self.last_hw_push = Some(now);
                    self.last_hw_error = None;
                }
                Err(err) => {
                    self.last_hw_error = Some(err);
                }
            }
        }
        self.publish_hardware_status();
    }

    fn sync_hardware_bypass(&mut self, bypassed: bool) {
        if !matches!(self.config.processing_target, ProcessingTarget::ExternalHardware)
            || !self.config.hardware_safety.armed
        {
            return;
        }
        if let Some(sink) = self.hardware_sink.as_mut() {
            match sink.set_bypass(bypassed) {
                Ok(()) => self.last_hw_error = None,
                Err(err) => self.last_hw_error = Some(err),
            }
        }
        self.publish_hardware_status();
    }

    fn publish_hardware_status(&self) {
        let status = match self.config.processing_target {
            ProcessingTarget::LocalInline => None,
            ProcessingTarget::ExternalHardware => {
                let target_name = self
                    .hardware_sink
                    .as_ref()
                    .map_or_else(|| "Unassigned External Amp".to_owned(), |s| s.name().to_owned());
                Some(HardwareSinkStatus {
                    target_name,
                    armed: self.config.hardware_safety.armed,
                    applied_updates: self.hardware_updates,
                    bypassed: self.was_bypassed,
                    last_error: self.last_hw_error.clone(),
                })
            }
        };
        self.shared.mutate_snapshot(|snap| {
            snap.hardware_status = status;
        });
    }

    fn publish_best_snapshot(&self) {
        let (left_curve, right_curve) = match &self.best_chain {
            Some(chain) => {
                let left = chain.left.get_transfer_function(FC_MIN, FC_MAX, 48);
                let right = match chain.mode {
                    ChannelMode::Linked => Vec::new(),
                    ChannelMode::DualMono => chain.right.get_transfer_function(FC_MIN, FC_MAX, 48),
                };
                (left, right)
            }
            None => (Vec::new(), Vec::new()),
        };

        self.shared.mutate_snapshot(|snap| {
            snap.best_left_curve = left_curve;
            snap.best_right_curve = right_curve;
            snap.best_chain.clone_from(&self.best_chain);
        });
    }

    fn publish_active_curves(&self) {
        let left_curve = self.active_chain.left.get_transfer_function(FC_MIN, FC_MAX, 24);
        let right_curve = match self.active_chain.mode {
            ChannelMode::Linked => Vec::new(),
            ChannelMode::DualMono => {
                self.active_chain.right.get_transfer_function(FC_MIN, FC_MAX, 24)
            }
        };
        let target_curve = self.config.optimizer.target.points(FC_MIN, FC_MAX, 24);

        self.shared.mutate_snapshot(|snap| {
            snap.sample_rate = self.sample_rate;
            snap.active_left_curve = left_curve;
            snap.active_right_curve = right_curve;
            snap.target_curve = target_curve;
        });
    }
}

fn compose_stereo_chain(
    mode: ChannelMode,
    left_opt: &ChannelOptimizer,
    right_opt: Option<&ChannelOptimizer>,
) -> StereoFilterChain {
    match mode {
        ChannelMode::Linked => StereoFilterChain::linked(left_opt.current_chain().clone()),
        ChannelMode::DualMono => StereoFilterChain::dual_mono(
            left_opt.current_chain().clone(),
            right_opt
                .map_or_else(|| left_opt.current_chain().clone(), |r| r.current_chain().clone()),
        ),
    }
}
