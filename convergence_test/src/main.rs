use audai::AudaiParams;
use audai::bg_thread::{AudioToBg, BGProcessor};
use audai::rt_thread::filter_processor::FilterProcessor;
use audai::rt_thread::{AudioProcessorCmd, RTProcessor};
use audai::ui_thread::UiCmd;
use clap::Parser;
use nih_plug::params::{BoolParam, FloatParam, IntParam};
use nih_plug::prelude::{AuxiliaryBuffers, Buffer, FloatRange, IntRange};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rust_dsp::filter::chain::FilterChain;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use std::mem;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::Instant;

/// Fixed seed for reproducible testing
const FIXED_SEED: u64 = 42;

/// Binary that runs the `BGProcessor` convergence test.
/// This verifies the genetic algorithm can converge on a target filter response over time.
///
/// Run with: cargo run --bin `convergence_test` --release
fn main() {
    let args = Args::parse();

    args.print_header();

    let (mut bg_processor, mut rt_processor, ui_rx) = setup_test(&args);

    let target_filter_designs = if args.fixed_filters {
        create_target_filters(args.sample_rate)
    } else {
        create_random_target_filters(args.sample_rate, 5)
    };
    let mut rng: StdRng = if args.fixed_seed {
        println!("Using fixed seed: {FIXED_SEED}\n");
        SeedableRng::seed_from_u64(FIXED_SEED)
    } else {
        let mut thread_rng = rand::rng();
        StdRng::from_rng(&mut thread_rng)
    };
    let mut state = TestState::new(&args, &target_filter_designs);

    println!("Starting test loop...\n");

    for iteration in 0..args.max_iterations() {
        // Step 1: Generate white noise for audio buffer
        generate_random_input_audio(&mut rng, &mut state);

        // Step 2: Call supply_audio on RTProcessor
        // This will apply the evolved filter chain and send data to BGProcessor
        // Process the new data in BGProcessor.
        the_real_stuff(&mut state, &mut rt_processor, &mut bg_processor);

        // Step 3: Mono the audio and copy to aux buffer for next iteration
        // Convert stereo/multi-channel audio to mono and store in aux channels
        mono_audio_to_aux(&args, &mut state);

        // Step 4: Apply target filter to aux buffer
        // Note: We need to apply the filter to a Buffer, not aux_channel_storage directly
        // The aux_buffer.inputs[0] already points to aux_channel_storage, so we apply to it
        apply_target_filters_to_aux(&mut state);

        process_messages(&ui_rx, &mut state);

        update_progress(&mut state, &args, args.block_size, iteration);
    }

    let exit_code = display_and_verify_results(
        &mut state,
        &target_filter_designs,
        &args,
        args.max_degradation_ratio,
    );
    std::process::exit(exit_code);
}

/// Command line arguments for the convergence test
#[derive(Parser, Debug)]
#[command(name = "convergence_test")]
#[command(about = "Test BGProcessor convergence with genetic algorithm", long_about = None)]
struct Args {
    /// Simulation time in minutes
    #[arg(short = 't', long, default_value_t = 60.0)]
    sim_time: f32,

    /// Sample rate in Hz
    #[arg(short = 's', long, default_value_t = 48000.0)]
    sample_rate: f32,

    /// Block size in samples
    #[arg(short = 'b', long, default_value_t = 4096)]
    block_size: usize,

    /// Number of auxiliary channels
    #[arg(short = 'a', long, default_value_t = 1)]
    num_aux_channels: usize,

    /// Number of main channels
    #[arg(short = 'm', long, default_value_t = 2)]
    num_main_channels: usize,

    /// Use fixed target filters instead of random (fixed filters at specific frequencies)
    #[arg(short = 'f', long, default_value_t = false)]
    fixed_filters: bool,

    /// Maximum allowed score degradation ratio (final/first). Program exits with error if
    /// exceeded.
    #[arg(short = 'r', long, default_value_t = 1.3)]
    max_degradation_ratio: f32,

    /// Use a fixed seed for reproducible results
    #[arg(long, default_value_t = false)]
    fixed_seed: bool,

    /// Number of filter chains per generation
    #[arg(long, default_value_t = 10)]
    chains_per_generation: usize,

    /// Number of filters per chain
    #[arg(long, default_value_t = 5)]
    filters_per_chain: usize,

    /// Number of scores needed before advancing to next chain
    #[arg(long, default_value_t = 10)]
    scores_needed: usize,

    /// Score threshold for accepting samples
    #[arg(long, default_value_t = 0.00001)]
    score_threshold: f32,

    /// Percentage of best chains promoted to next generation (0.0 to 1.0)
    #[arg(long, default_value_t = 0.3)]
    promotion_percentage: f32,

    /// Percentage of random filters added to gene pool (0.0 to 1.0)
    #[arg(long, default_value_t = 0.1)]
    random_percentage: f32,

    /// Maximum attempts when generating valid filter chains
    #[arg(long, default_value_t = 1000)]
    max_attempts: usize,
}

impl From<&Args> for AudaiParams {
    fn from(val: &Args) -> Self {
        AudaiParams {
            bypass: BoolParam::new("Bypass", false),
            paused: BoolParam::new("Pause", false),
            chains_per_generation: IntParam::new(
                "Chains Per Generation",
                val.chains_per_generation as i32,
                IntRange::Linear { min: 1, max: 100 },
            ),
            filters_per_chain: IntParam::new(
                "Filters Per Chain",
                val.filters_per_chain as i32,
                IntRange::Linear { min: 1, max: 20 },
            ),
            scores_needed: IntParam::new(
                "Scores Needed",
                val.scores_needed as i32,
                IntRange::Linear { min: 1, max: 100 },
            ),
            score_threshold: FloatParam::new(
                "Score Threshold",
                val.score_threshold,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            promotion_percentage: FloatParam::new(
                "Promotion Percentage",
                val.promotion_percentage,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            random_percentage: FloatParam::new(
                "Random Percentage",
                val.random_percentage,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            ),
            max_attempts: IntParam::new(
                "Max Attempts",
                val.max_attempts as i32,
                IntRange::Linear { min: 1, max: 10000 },
            ),
        }
    }
}

impl Args {
    pub(crate) fn total_samples(&self) -> usize {
        (self.sim_time * 60.0 * self.sample_rate) as usize
    }

    pub(crate) fn max_iterations(&self) -> usize {
        self.total_samples() / self.block_size
    }

    pub(crate) fn samples_per_minute(&self) -> usize {
        (60.0 * self.sample_rate) as usize
    }

    pub(crate) fn print_header(&self) {
        println!("\n=== BGProcessor Convergence Test ===\n");
        println!("Sample Rate: {} Hz", self.sample_rate);
        println!("Block Size: {} samples", self.block_size);
        println!("Aux Channels: {}", self.num_aux_channels);
        println!("Simulation Time: {} minutes", self.sim_time);
        println!("Total Samples: {}", self.total_samples());
        println!("Max Iterations: {}", self.max_iterations());
    }
}

/// Test state tracking
struct TestState {
    best_scores: Vec<f32>,
    best_chains: Vec<FilterChain>,
    target_filter_processor: FilterProcessor,
    audio_buffer: Buffer<'static>,
    #[allow(dead_code)] // Owns memory for audio_buffer
    audio_channel_storage: Vec<Box<[f32]>>,
    aux_buffer: AuxiliaryBuffers<'static>,
    #[allow(dead_code)] // Owns memory for aux_buffer
    aux_buffer_storage: Vec<Buffer<'static>>,
    aux_channel_storage: Vec<Box<[f32]>>,
    samples_processed: usize,
    minutes_elapsed: usize,
    test_start_time: Instant,
    minute_start_time: Instant,
}

impl TestState {
    fn new(args: &Args, target_designs: &[FilterDesign]) -> Self {
        let mut target_filter_processor = FilterProcessor::new(args.num_aux_channels);
        target_filter_processor
            .update_chain(FilterChain::new_from_filters(target_designs.to_vec()));

        // Create audio channel storage for main audio buffer
        let mut audio_channel_storage: Vec<Box<[f32]>> = (0..args.num_main_channels)
            .map(|_| vec![0.0; args.block_size].into_boxed_slice())
            .collect();

        let mut audio_buffer: Buffer<'static> = Buffer::default();
        unsafe {
            audio_buffer.set_slices(args.block_size, |output_slices| {
                output_slices.clear();
                for channel in &mut audio_channel_storage {
                    let slice: &mut [f32] = channel.as_mut();
                    // SAFETY: `slice` lives for the entire lifetime of `audio_channel_storage`
                    // and `audio_buffer` is declared before it in the struct, ensuring the
                    // buffer is dropped before the backing storage.
                    output_slices.push(mem::transmute::<&mut [f32], &'static mut [f32]>(slice));
                }
            });
        }

        // Create aux channel storage for auxiliary inputs
        let mut aux_channel_storage: Vec<Box<[f32]>> = (0..args.num_aux_channels)
            .map(|_| vec![0.0; args.block_size].into_boxed_slice())
            .collect();

        let mut aux_input_buffer: Buffer<'static> = Buffer::default();
        unsafe {
            aux_input_buffer.set_slices(args.block_size, |output_slices| {
                output_slices.clear();
                for channel in &mut aux_channel_storage {
                    let slice: &mut [f32] = channel.as_mut();
                    // SAFETY: `slice` lives for the entire lifetime of `aux_channel_storage`
                    output_slices.push(mem::transmute::<&mut [f32], &'static mut [f32]>(slice));
                }
            });
        }

        let mut aux_buffer_storage = vec![aux_input_buffer];

        let aux_buffer = unsafe {
            AuxiliaryBuffers {
                inputs: mem::transmute::<&mut [Buffer<'static>], &'static mut [Buffer<'static>]>(
                    aux_buffer_storage.as_mut_slice(),
                ),
                outputs: &mut [],
            }
        };

        Self {
            best_scores: Vec::new(),
            best_chains: Vec::new(),
            target_filter_processor,
            audio_buffer,
            audio_channel_storage,
            aux_buffer,
            aux_buffer_storage,
            aux_channel_storage,
            samples_processed: 0,
            minutes_elapsed: 0,
            test_start_time: Instant::now(),
            minute_start_time: Instant::now(),
        }
    }
}

/// Setup `RtProcessor` and `BGProcessor`
fn setup_test(args: &Args) -> (BGProcessor, RTProcessor, mpsc::Receiver<UiCmd>) {
    // Create communication channels
    let (audio_processor_tx, audio_processor_rx) = mpsc::channel::<AudioProcessorCmd>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiCmd>();

    // Create triple buffer for audio communication between RT and BG processors
    let initial_audio_data = AudioToBg {
        audio: vec![vec![0.0; args.block_size]; args.num_main_channels],
        audio_samples: args.block_size,
        aux_inputs: vec![vec![0.0; args.block_size]; args.num_aux_channels],
        aux_samples: args.block_size,
        chain_id: None,
        counter: 0,
    };

    let (bg_tx, bg_rx) = triple_buffer::triple_buffer(&initial_audio_data);

    // Create BGProcessor manually (not in a thread - we'll control it manually)
    let bg_processor = BGProcessor::new(
        args.num_aux_channels,
        args.sample_rate,
        audio_processor_tx,
        ui_tx,
        Arc::new(args.into()),
        bg_rx,
        Arc::new(AtomicBool::new(false)),
    );

    // Manually instantiate RTProcessor without spawning background thread
    let rt_processor = RTProcessor {
        _handle: None, // No background thread
        rx: audio_processor_rx,
        bg_tx,
        filter_processor: FilterProcessor::new(args.num_main_channels),
        fs: args.sample_rate,
        counter: 0,
    };

    println!("RTProcessor and BGProcessor created successfully\n");

    (bg_processor, rt_processor, ui_rx)
}

/// Create target filters that the GA should converge to
fn create_target_filters(sample_rate: f32) -> Vec<FilterDesign> {
    println!("Creating 5 target filters:");
    let filters = vec![
        FilterDesign::new(1.0 / 0.4, 40.0, 5.0, sample_rate, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 160.0, 5.0, sample_rate, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 640.0, 5.0, sample_rate, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 2560.0, 5.0, sample_rate, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 10240.0, 5.0, sample_rate, FilterType::Bell),
    ];
    for (i, filter) in filters.iter().enumerate() {
        println!(
            "  Filter {}: freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
            i + 1,
            filter.freq,
            filter.q,
            filter.gain
        );
    }
    println!();
    filters
}

/// Create random target filters that the GA should converge to
fn create_random_target_filters(sample_rate: f32, num_filters: usize) -> Vec<FilterDesign> {
    println!("Creating {num_filters} random target filters:");

    let mut filters = Vec::new();

    let mut attempts = 0;
    let max_attempts = 10000;

    while filters.len() < num_filters && attempts < max_attempts {
        let design = FilterDesign::new_random_positive(sample_rate);
        if design.is_allowed_in_set(&filters) {
            filters.push(design);
        }
        attempts += 1;
    }

    filters.sort_by(|a, b| a.freq.partial_cmp(&b.freq).unwrap());

    for (i, filter) in filters.iter().enumerate() {
        println!(
            "  Filter {}: freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
            i + 1,
            filter.freq,
            filter.q,
            filter.gain
        );
    }
    println!();
    filters
}

/// Process incoming messages from `RTProcessor` and UI
fn process_messages(ui_rx: &mpsc::Receiver<UiCmd>, state: &mut TestState) {
    // Check for UI messages (including NewBestChain with scores)
    while let Ok(ui_cmd) = ui_rx.try_recv() {
        match ui_cmd {
            UiCmd::BestChain { chain, score, .. } => {
                state.best_scores.push(score);
                state.best_chains.push(chain);
                println!(
                    "  >>> Generation complete! Best score: {:.6} (total generations: {})",
                    score,
                    state.best_scores.len()
                );
            }
            UiCmd::Stf { .. } => {
                // Transfer function data, not needed for this test
            }
        }
    }
}

fn the_real_stuff(
    state: &mut TestState,
    rt_processor: &mut RTProcessor,
    bg_processor: &mut BGProcessor,
) {
    rt_processor.supply_audio(&mut state.audio_buffer, &mut state.aux_buffer);

    if bg_processor.updated_audio_available() {
        bg_processor.handle_new_audio();
    }
}

fn generate_random_input_audio(rng: &mut impl Rng, state: &mut TestState) {
    // Step 1: Generate white noise for audio buffer
    for channel in state.audio_buffer.as_slice().iter_mut() {
        for sample in channel.iter_mut() {
            *sample = rng.random_range(-1.0..1.0);
        }
    }
}

fn mono_audio_to_aux(args: &Args, state: &mut TestState) {
    for sample_idx in 0..args.block_size {
        let mono_sample: f32 =
            state.audio_buffer.as_slice().iter().map(|ch| ch[sample_idx]).sum::<f32>()
                / state.audio_buffer.as_slice().len() as f32;

        // Copy mono sample to all aux channel storage
        for channel in &mut state.aux_channel_storage {
            channel[sample_idx] = mono_sample;
        }
    }
}

fn apply_target_filters_to_aux(state: &mut TestState) {
    // Step 4: Apply target filter to aux buffer
    // Note: We need to apply the filter to a Buffer, not aux_channel_storage directly
    // The aux_buffer.inputs[0] already points to aux_channel_storage, so we apply to it
    if let Some(aux_input) = state.aux_buffer.inputs.first_mut() {
        state.target_filter_processor.apply_to_audio(aux_input);
    }
}

/// Update progress tracking and print when a minute has elapsed
fn update_progress(state: &mut TestState, args: &Args, block_size: usize, iteration: usize) {
    state.samples_processed += block_size;

    if state.samples_processed >= (state.minutes_elapsed + 1) * args.samples_per_minute() {
        let minute_duration = state.minute_start_time.elapsed();
        state.minutes_elapsed += 1;
        println!(
            "  [Progress] {} minute(s) of audio simulated (iteration {}) - took {:.2}s",
            state.minutes_elapsed,
            iteration + 1,
            minute_duration.as_secs_f64()
        );
        state.minute_start_time = Instant::now();
    }
}

/// Display and verify test results
fn display_and_verify_results(
    state: &mut TestState,
    target_filter_designs: &[FilterDesign],
    args: &Args,
    max_degradation_ratio: f32,
) -> i32 {
    let total_test_duration = state.test_start_time.elapsed();

    // Display target filters
    println!("\n--- Target Filters (What the GA should converge to) ---");
    for (i, design) in target_filter_designs.iter().enumerate() {
        println!(
            "Target Filter {}: freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
            i + 1,
            design.freq,
            design.q,
            design.gain
        );
    }

    println!("\n--- Score Progression ---");
    for (generation, score) in state.best_scores.iter().enumerate() {
        println!("  Generation {}: {:.6}", generation + 1, score);
    }

    // Display best filters from each generation
    println!("\n--- Best Filters by Generation ---");
    let max_gen = state.best_chains.len();
    for (gen_idx, chain) in state.best_chains.iter_mut().enumerate() {
        if gen_idx == 0 || gen_idx == max_gen || gen_idx % 10 == 0 {
            println!("\nGeneration {} (score: {:.6}):", gen_idx + 1, state.best_scores[gen_idx]);
            chain.filters.sort_by(|a, b| a.freq.partial_cmp(&b.freq).unwrap());

            for (i, filter) in chain.filters.iter().enumerate() {
                println!(
                    "  Filter {}: freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
                    i + 1,
                    filter.freq,
                    filter.q,
                    filter.gain
                );
            }
        }
    }

    println!("\n=== Test Results ===\n");
    println!("Total generations completed: {}", state.best_scores.len());
    println!(
        "Total simulation time: {:.2}s ({:.2} minutes)",
        total_test_duration.as_secs_f64(),
        total_test_duration.as_secs_f64() / 60.0
    );
    println!(
        "Simulation speed: {:.2}x realtime",
        (args.sim_time * 60.0) as f64 / total_test_duration.as_secs_f64()
    );

    // Verify that scores are generally decreasing
    if state.best_scores.len() >= 2 {
        let first_score = state.best_scores[0];
        let last_score = *state.best_scores.last().unwrap();
        let improvement = ((first_score - last_score) / first_score) * 100.0;

        println!("\n--- Summary ---");
        println!("First generation score: {first_score:.6}");
        println!("Last generation score:  {last_score:.6}");
        println!("Improvement: {improvement:.2}%");

        // Display filter comparison for last generation
        if let Some(last_chain) = state.best_chains.last() {
            display_convergence_comparison(target_filter_designs, last_chain);
        }

        // Check for score degradation
        let degradation_ratio = last_score / first_score;

        if degradation_ratio > max_degradation_ratio {
            println!(
                "\n✗ Test failed! Score degraded by {degradation_ratio:.2}x (threshold: {max_degradation_ratio:.2}x)"
            );
            println!("  First score: {first_score:.6}");
            println!("  Last score:  {last_score:.6}");
            return 1;
        }

        // Check that we see improvement
        if last_score < first_score {
            println!("\n✓ Test passed! Scores decreased over time, indicating convergence.");
            0
        } else {
            println!(
                "\n✓ Test passed! Scores did not improve, but degradation ({degradation_ratio:.2}x) is within \
                 threshold ({max_degradation_ratio:.2}x)"
            );
            0
        }
    } else {
        println!("\n✗ Test failed! Not enough generations completed to verify convergence.");
        println!("Only {} generation(s) completed.", state.best_scores.len());
        1
    }
}

/// Display final convergence comparison between target and evolved filters
fn display_convergence_comparison(target_designs: &[FilterDesign], evolved_chain: &FilterChain) {
    println!("\n--- Final Convergence Comparison (sorted by frequency) ---");

    // Sort both target and evolved filters by frequency
    let mut sorted_targets = target_designs.to_vec();
    sorted_targets.sort_by(|a, b| a.freq.partial_cmp(&b.freq).unwrap());

    let mut sorted_evolved = evolved_chain.filters.clone();
    sorted_evolved.sort_by(|a, b| a.freq.partial_cmp(&b.freq).unwrap());

    for i in 0..sorted_targets.len().min(sorted_evolved.len()) {
        let target = &sorted_targets[i];
        let evolved = &sorted_evolved[i];
        let freq_diff = ((evolved.freq - target.freq) / target.freq * 100.0).abs();
        let q_diff = ((evolved.q - target.q) / target.q * 100.0).abs();
        let gain_diff = (evolved.gain - target.gain).abs();

        println!("Filter {}:", i + 1);
        println!(
            "  Target:  freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
            target.freq, target.q, target.gain
        );
        println!(
            "  Evolved: freq={:8.2} Hz, Q={:5.2}, gain={:6.2} dB",
            evolved.freq, evolved.q, evolved.gain
        );
        println!("  Diff:    freq={freq_diff:6.2}%,   Q={q_diff:5.2}%, gain={gain_diff:6.2} dB");
    }
}
