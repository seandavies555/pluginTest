use anyhow::{Result, ensure};
use audai_dsp::biquad::{FilterDesign, FilterType};
use audai_dsp::chain::{ChannelMode, FilterChain, StereoFilterChain};
use audai_dsp::noise::PinkNoiseGenerator;
use audai_dsp::optimizer::OptimizerMode;
use audai_engine::config::{EngineConfig, PresetFile};
use audai_engine::hardware::{HardwareEqSink, HardwareSafetyConfig, ProcessingTarget};
use audai_engine::rt::{HeadlessOptions, RtEngine, StereoFilterProcessor};
use audai_engine::state::{EngineCommand, EngineShared};
use clap::Parser;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const SAMPLE_RATE: f32 = 48000.0;
const BLOCK_SIZE: usize = 2048;

#[derive(Parser, Debug)]
#[command(name = "e2e-test", about = "End-to-end verification of Audai DSP & engine")]
struct Args {
    #[arg(long, default_value_t = 42)]
    seed: u64,
}

fn fixed_room_chain() -> FilterChain {
    FilterChain::new_from_filters(vec![
        FilterDesign::new(2.5, 60.0, 6.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 220.0, 5.5, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 800.0, 5.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 2800.0, 5.5, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 9500.0, 5.0, SAMPLE_RATE, FilterType::Bell),
    ])
}

fn asymmetric_room_right_chain() -> FilterChain {
    FilterChain::new_from_filters(vec![
        FilterDesign::new(2.0, 95.0, 7.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 450.0, -4.5, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.5, 1900.0, 6.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(2.0, 6500.0, 5.0, SAMPLE_RATE, FilterType::Bell),
    ])
}

struct DelayLine {
    buf: VecDeque<f32>,
}

impl DelayLine {
    fn new(delay_samples: usize) -> Self {
        Self { buf: VecDeque::from(vec![0.0; delay_samples]) }
    }

    fn process_in_place(&mut self, samples: &mut [f32]) {
        if self.buf.is_empty() {
            return;
        }
        for s in samples {
            self.buf.push_back(*s);
            *s = self.buf.pop_front().unwrap_or(0.0);
        }
    }
}

fn run_fast_calibration_linked(seed: u64) -> Result<PresetFile> {
    println!("\n[1/5] Fast Calibration — Linked Stereo + Pink Noise");
    let start = Instant::now();

    let mut cfg = EngineConfig::default();
    cfg.optimizer.mode = OptimizerMode::FastCalibration;
    cfg.optimizer.filters_per_chain = 5;
    cfg.optimizer.calibration_frames = 3;

    let shared = EngineShared::new(cfg);
    let (mut rt, mut bg) =
        RtEngine::new_headless(SAMPLE_RATE, 2, 2, BLOCK_SIZE, shared.clone(), None, Some(seed));

    let mut room = StereoFilterProcessor::new(2, SAMPLE_RATE, None);
    room.update_chain(StereoFilterChain::linked(fixed_room_chain()));

    let mut pink = PinkNoiseGenerator::new(seed, 0.25);
    let mut main_l = vec![0.0_f32; BLOCK_SIZE];
    let mut main_r = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_l = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_r = vec![0.0_f32; BLOCK_SIZE];

    // Simulate 16 seconds of audio (~3 full fast-calibration passes)
    let blocks = ((16.0 * SAMPLE_RATE) as usize) / BLOCK_SIZE;
    for _ in 0..blocks {
        pink.fill_stereo(&mut main_l, &mut main_r);
        let mut main_slices: [&mut [f32]; 2] = [&mut main_l, &mut main_r];
        let aux_slices: [&[f32]; 2] = [&mic_l, &mic_r];
        rt.process(&mut main_slices, &aux_slices);
        bg.step();

        mic_l.copy_from_slice(&main_l);
        mic_r.copy_from_slice(&main_r);
        let mut mic_slices: [&mut [f32]; 2] = [&mut mic_l, &mut mic_r];
        room.process(&mut mic_slices);
    }

    let snap = shared.snapshot();
    ensure!(snap.fitness_history.len() >= 2, "Expected >= 2 fast-cal passes");
    let initial_mse = snap.fitness_history[0].1;
    let final_mse = snap.fitness_history.last().map_or(f32::INFINITY, |p| p.1);
    let best_chain = snap.best_chain.clone().expect("expected learned chain");

    println!(
        "  initial MSE: {initial_mse:.3} -> final MSE: {final_mse:.3} ({:.1}% reduction, {:.2}s)",
        ((initial_mse - final_mse) / initial_mse.max(1e-6)) * 100.0,
        start.elapsed().as_secs_f32()
    );
    ensure!(
        final_mse < initial_mse * 0.35 || final_mse < 0.75,
        "Fast calibration did not converge tightly enough: {initial_mse:.3} -> {final_mse:.3}"
    );

    Ok(PresetFile::new(SAMPLE_RATE, cfg, best_chain, snap.best_score))
}

fn run_dual_mono_delayed_tilt(seed: u64) -> Result<()> {
    println!(
        "\n[2/5] Fast Calibration — Dual-Mono L/R + 25 ms Delay Detection + Tilt + Boost + Shelves"
    );
    let start = Instant::now();

    let mut cfg = EngineConfig { channel_mode: ChannelMode::DualMono, ..EngineConfig::default() };
    cfg.optimizer.mode = OptimizerMode::FastCalibration;
    cfg.optimizer.filters_per_chain = 6;
    cfg.optimizer.calibration_frames = 3;
    cfg.optimizer.bounds.gain_min = -12.0;
    cfg.optimizer.bounds.gain_max = 6.0;
    cfg.optimizer.bounds.allow_shelves = true;
    cfg.optimizer.target.tilt_db_per_octave = -0.5;

    let shared = EngineShared::new(cfg);
    let (mut rt, mut bg) =
        RtEngine::new_headless(SAMPLE_RATE, 2, 2, BLOCK_SIZE, shared.clone(), None, Some(seed));

    let mut room = StereoFilterProcessor::new(2, SAMPLE_RATE, None);
    room.update_chain(StereoFilterChain::dual_mono(
        fixed_room_chain(),
        asymmetric_room_right_chain(),
    ));

    let true_delay_ms = 25.0_f32;
    let delay_samples = (true_delay_ms * SAMPLE_RATE / 1000.0).round() as usize;
    let mut delay_l = DelayLine::new(delay_samples);
    let mut delay_r = DelayLine::new(delay_samples);

    let mut rng = StdRng::seed_from_u64(seed + 7);
    let mut main_l = vec![0.0_f32; BLOCK_SIZE];
    let mut main_r = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_l = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_r = vec![0.0_f32; BLOCK_SIZE];

    let total_blocks = ((18.0 * SAMPLE_RATE) as usize) / BLOCK_SIZE;
    for block_idx in 0..total_blocks {
        for (l, r) in main_l.iter_mut().zip(main_r.iter_mut()) {
            *l = rng.random_range(-0.4..0.4);
            *r = rng.random_range(-0.4..0.4);
        }

        if block_idx == 25 {
            shared.send_command(EngineCommand::DetectDelay);
        }

        let mut main_slices: [&mut [f32]; 2] = [&mut main_l, &mut main_r];
        let aux_slices: [&[f32]; 2] = [&mic_l, &mic_r];
        rt.process(&mut main_slices, &aux_slices);
        bg.step();

        mic_l.copy_from_slice(&main_l);
        mic_r.copy_from_slice(&main_r);
        let mut mic_slices: [&mut [f32]; 2] = [&mut mic_l, &mut mic_r];
        room.process(&mut mic_slices);
        delay_l.process_in_place(&mut mic_l);
        delay_r.process_in_place(&mut mic_r);
    }

    let snap = shared.snapshot();
    let detected = snap.detected_delay_ms.expect("expected GCC-PHAT delay detection");
    // Account for 1-block simulation feedback lag between `rt.process` and `mic`
    let expected_ms = true_delay_ms + (BLOCK_SIZE as f32 * 1000.0 / SAMPLE_RATE);
    println!(
        "  detected delay: {detected:.2} ms (expected ~{expected_ms:.2} ms), passes: {}, took {:.2}s",
        snap.fitness_history.len(),
        start.elapsed().as_secs_f32()
    );
    ensure!(
        (detected - expected_ms).abs() < 3.0,
        "Delay detection off: got {detected:.2} ms, expected ~{expected_ms:.2} ms"
    );

    let chain = snap.best_chain.expect("expected dual-mono chain");
    ensure!(matches!(chain.mode, ChannelMode::DualMono));
    ensure!(!chain.left.filters.is_empty() && !chain.right.filters.is_empty());

    let final_mse = snap.fitness_history.last().map_or(f32::INFINITY, |p| p.1);
    println!("  dual-mono final MSE: {final_mse:.3}");
    ensure!(final_mse < 2.0, "Dual-mono final MSE too high: {final_mse:.3}");
    Ok(())
}

fn run_genetic_algorithm(seed: u64) -> Result<()> {
    println!("\n[3/5] Genetic Algorithm — Multi-Generation Convergence");
    let start = Instant::now();

    let mut cfg = EngineConfig::default();
    cfg.optimizer.mode = OptimizerMode::Genetic;
    cfg.optimizer.filters_per_chain = 5;
    cfg.optimizer.ga_chains_per_generation = 8;
    cfg.optimizer.ga_scores_needed = 2;

    let shared = EngineShared::new(cfg);
    let (mut rt, mut bg) =
        RtEngine::new_headless(SAMPLE_RATE, 2, 2, BLOCK_SIZE, shared.clone(), None, Some(seed));

    let mut room = StereoFilterProcessor::new(2, SAMPLE_RATE, None);
    room.update_chain(StereoFilterChain::linked(fixed_room_chain()));

    let mut rng = StdRng::seed_from_u64(seed + 101);
    let mut main_l = vec![0.0_f32; BLOCK_SIZE];
    let mut main_r = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_l = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_r = vec![0.0_f32; BLOCK_SIZE];

    let total_blocks = ((90.0 * SAMPLE_RATE) as usize) / BLOCK_SIZE;
    for _ in 0..total_blocks {
        for (l, r) in main_l.iter_mut().zip(main_r.iter_mut()) {
            *l = rng.random_range(-0.5..0.5);
            *r = rng.random_range(-0.5..0.5);
        }

        let mut main_slices: [&mut [f32]; 2] = [&mut main_l, &mut main_r];
        let aux_slices: [&[f32]; 2] = [&mic_l, &mic_r];
        rt.process(&mut main_slices, &aux_slices);
        bg.step();

        mic_l.copy_from_slice(&main_l);
        mic_r.copy_from_slice(&main_r);
        let mut mic_slices: [&mut [f32]; 2] = [&mut mic_l, &mut mic_r];
        room.process(&mut mic_slices);
    }

    let snap = shared.snapshot();
    ensure!(snap.fitness_history.len() >= 3, "Expected >= 3 GA generations");
    let first = snap.fitness_history[0].1;
    let last = snap.fitness_history.last().map_or(f32::INFINITY, |p| p.1);
    println!(
        "  generations: {}, gen1 MSE: {first:.3} -> last MSE: {last:.3} ({:.2}s)",
        snap.fitness_history.len(),
        start.elapsed().as_secs_f32()
    );
    ensure!(last < first, "GA did not improve: {first:.3} -> {last:.3}");
    Ok(())
}

fn verify_preset_roundtrip_and_pause(preset: &PresetFile) -> Result<()> {
    println!("\n[4/5] JSON Preset Export/Import Round-Trip & Pause-Applies-Best");
    let json = preset.to_json_pretty()?;
    let decoded = PresetFile::from_json(&json)?;

    ensure!(decoded.version == PresetFile::CURRENT_VERSION);
    ensure!(decoded.chain.left.filters.len() == preset.chain.left.filters.len());

    let shared = EngineShared::new(decoded.config);
    let (mut rt, mut bg) = RtEngine::new_headless(
        SAMPLE_RATE,
        2,
        2,
        BLOCK_SIZE,
        shared.clone(),
        Some(decoded.chain),
        Some(1),
    );

    shared.update_config(|c| c.paused = true);
    bg.step();

    let mut main_l = vec![0.1_f32; BLOCK_SIZE];
    let mut main_r = vec![0.1_f32; BLOCK_SIZE];
    let mic = vec![0.0_f32; BLOCK_SIZE];
    let mut main_slices: [&mut [f32]; 2] = [&mut main_l, &mut main_r];
    let aux_slices: [&[f32]; 2] = [&mic, &mic];
    rt.process(&mut main_slices, &aux_slices);

    let snap = shared.snapshot();
    let expected = preset.chain.left.get_response_at_f(220.0);
    let actual = snap.best_chain.as_ref().expect("persisted chain").left.get_response_at_f(220.0);
    ensure!((expected - actual).abs() < 1e-4, "Preset transfer function mismatch");
    println!("  JSON round-trip ({} bytes) & paused best-chain restore OK", json.len());
    Ok(())
}

struct VirtualAmpState {
    processor: StereoFilterProcessor,
    bypassed: bool,
    max_observed_gain: f32,
}

struct VirtualAmpSink {
    state: Arc<Mutex<VirtualAmpState>>,
}

impl HardwareEqSink for VirtualAmpSink {
    fn name(&self) -> &'static str {
        "Virtual PLM 20K44"
    }

    fn apply_chain(&mut self, chain: &StereoFilterChain) -> Result<(), String> {
        let mut guard = self.state.lock().map_err(|e| e.to_string())?;
        for f in chain.left.filters.iter().chain(chain.right.filters.iter()) {
            guard.max_observed_gain = guard.max_observed_gain.max(f.gain);
        }
        guard.processor.update_chain(chain.clone());
        drop(guard);
        Ok(())
    }

    fn set_bypass(&mut self, bypassed: bool) -> Result<(), String> {
        let mut guard = self.state.lock().map_err(|e| e.to_string())?;
        guard.bypassed = bypassed;
        drop(guard);
        Ok(())
    }
}

fn run_external_hardware_tap(seed: u64) -> Result<()> {
    println!("\n[5/5] External Hardware Amp — Non-Inline Dante Tap + PA Safety Guardrail");
    let start = Instant::now();

    let mut cfg = EngineConfig {
        processing_target: ProcessingTarget::ExternalHardware,
        hardware_safety: HardwareSafetyConfig {
            armed: true,
            max_boost_db: 0.0,
            min_update_interval_ms: 0,
        },
        ..EngineConfig::default()
    };
    cfg.optimizer.mode = OptimizerMode::FastCalibration;
    cfg.optimizer.filters_per_chain = 5;
    cfg.optimizer.calibration_frames = 3;
    cfg.optimizer.bounds.gain_max = 6.0;

    let amp_state = Arc::new(Mutex::new(VirtualAmpState {
        processor: StereoFilterProcessor::new(2, SAMPLE_RATE, None),
        bypassed: false,
        max_observed_gain: f32::NEG_INFINITY,
    }));
    let sink = VirtualAmpSink { state: amp_state.clone() };

    let shared = EngineShared::new(cfg);
    let (mut rt, mut bg) = RtEngine::new_headless_with_options(
        SAMPLE_RATE,
        2,
        2,
        BLOCK_SIZE,
        shared.clone(),
        HeadlessOptions {
            initial_chain: None,
            seed: Some(seed),
            hardware_sink: Some(Box::new(sink)),
        },
    );

    let mut room = StereoFilterProcessor::new(2, SAMPLE_RATE, None);
    room.update_chain(StereoFilterChain::linked(fixed_room_chain()));

    let mut pink = PinkNoiseGenerator::new(seed + 55, 0.25);
    let mut src_l = vec![0.0_f32; BLOCK_SIZE];
    let mut src_r = vec![0.0_f32; BLOCK_SIZE];
    let mut tap_l = vec![0.0_f32; BLOCK_SIZE];
    let mut tap_r = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_l = vec![0.0_f32; BLOCK_SIZE];
    let mut mic_r = vec![0.0_f32; BLOCK_SIZE];

    let blocks = ((20.0 * SAMPLE_RATE) as usize) / BLOCK_SIZE;
    for _ in 0..blocks {
        pink.fill_stereo(&mut src_l, &mut src_r);

        tap_l.copy_from_slice(&src_l);
        tap_r.copy_from_slice(&src_r);
        let mut tap_slices: [&mut [f32]; 2] = [&mut tap_l, &mut tap_r];
        let aux_slices: [&[f32]; 2] = [&mic_l, &mic_r];
        rt.process(&mut tap_slices, &aux_slices);
        ensure!(tap_l == src_l && tap_r == src_r, "ExternalHardware mode must not alter ref audio");
        bg.step();

        mic_l.copy_from_slice(&src_l);
        mic_r.copy_from_slice(&src_r);
        {
            let mut amp = amp_state.lock().expect("amp lock");
            if !amp.bypassed {
                let mut amp_slices: [&mut [f32]; 2] = [&mut mic_l, &mut mic_r];
                amp.processor.process(&mut amp_slices);
            }
        }
        let mut mic_slices: [&mut [f32]; 2] = [&mut mic_l, &mut mic_r];
        room.process(&mut mic_slices);
    }

    let snap = shared.snapshot();
    let hw = snap.hardware_status.as_ref().expect("expected hardware status");
    let final_mse = snap.fitness_history.last().map_or(f32::INFINITY, |p| p.1);
    let max_gain = amp_state.lock().expect("amp lock").max_observed_gain;
    println!(
        "  target: {}, pushes: {}, max amp gain: {max_gain:+.2} dB, final MSE: {final_mse:.3} ({:.2}s)",
        hw.target_name,
        hw.applied_updates,
        start.elapsed().as_secs_f32()
    );
    ensure!(hw.armed && hw.applied_updates >= 2, "Expected >= 2 hardware EQ pushes");
    ensure!(max_gain <= 0.001, "PA boost guardrail violated: {max_gain:+.2} dB");
    ensure!(final_mse < 0.75, "Virtual-amp closed-loop MSE too high: {final_mse:.3}");
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    let preset = run_fast_calibration_linked(args.seed)?;
    run_dual_mono_delayed_tilt(args.seed)?;
    run_genetic_algorithm(args.seed)?;
    verify_preset_roundtrip_and_pause(&preset)?;
    run_external_hardware_tap(args.seed)?;
    println!("\nAll end-to-end tests passed!");
    Ok(())
}
