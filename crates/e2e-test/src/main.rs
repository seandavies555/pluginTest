use anyhow::{Result, ensure};
use audai_dsp::biquad::{FilterDesign, FilterType};
use audai_dsp::chain::{ChannelMode, FilterChain, StereoFilterChain};
use audai_dsp::noise::PinkNoiseGenerator;
use audai_dsp::optimizer::OptimizerMode;
use audai_engine::config::{EngineConfig, PresetFile};
use audai_engine::rt::{RtEngine, StereoFilterProcessor};
use audai_engine::state::{EngineCommand, EngineShared};
use clap::Parser;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use std::collections::VecDeque;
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
    println!("\n[1/4] Fast Calibration — Linked Stereo + Pink Noise");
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
        "\n[2/4] Fast Calibration — Dual-Mono L/R + 25 ms Delay Detection + Tilt + Boost + Shelves"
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
    println!("\n[3/4] Genetic Algorithm — Multi-Generation Convergence");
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
    println!("\n[4/4] JSON Preset Export/Import Round-Trip & Pause-Applies-Best");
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

fn main() -> Result<()> {
    let args = Args::parse();
    let preset = run_fast_calibration_linked(args.seed)?;
    run_dual_mono_delayed_tilt(args.seed)?;
    run_genetic_algorithm(args.seed)?;
    verify_preset_roundtrip_and_pause(&preset)?;
    println!("\nAll end-to-end tests passed!");
    Ok(())
}
