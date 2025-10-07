use std::sync::{Arc, mpsc};
use std::time::Instant;

use audai::AudaiParams;
use audai::bg_thread::chain::FilterChain;
use audai::bg_thread::filter_zone::FilterZoneSettings;
use audai::bg_thread::{AudioToBg, BGProcessor};
use audai::rt_thread::AudioProcessorCmd;
use audai::ui_thread::UiCmd;
use clap::Parser;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rust_dsp::filter::FilterWithTaps;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use uuid::Uuid;

/// Fixed seed for reproducible testing
const FIXED_SEED: u64 = 42;

/// Binary that runs the `BGProcessor` convergence test.
/// This verifies the genetic algorithm can converge on a target filter response over time.
///
/// Run with: cargo run --bin `convergence_test` --release
fn main() {
    let args = Args::parse();
    let config = TestConfig::from_args(&args);

    config.print_header();

    let (mut bg_processor, audio_processor_rx, ui_rx, mut audio_input) = setup_test(&config);

    let target_filter_designs = if args.fixed_filters {
        create_target_filters(config.sample_rate)
    } else {
        create_random_target_filters(config.sample_rate, 5)
    };
    let (mut target_filters, mut bg_filters) =
        initialize_filters(&target_filter_designs, config.num_aux_channels);

    let mut rng: StdRng = if args.fixed_seed {
        println!("Using fixed seed: {FIXED_SEED}\n");
        SeedableRng::seed_from_u64(FIXED_SEED)
    } else {
        let mut thread_rng = rand::rng();
        StdRng::from_rng(&mut thread_rng)
    };
    let mut state = TestState::new();

    println!("Starting test loop...\n");

    for iteration in 0..config.max_iterations() {
        process_messages(
            &audio_processor_rx,
            &ui_rx,
            &mut state,
            &mut bg_filters,
            config.num_aux_channels,
        );

        generate_and_process_audio(
            &mut rng,
            &mut target_filters,
            &mut bg_filters,
            &config,
            state.current_chain_id,
            iteration,
            audio_input.input_buffer_publisher(),
        );

        if bg_processor.updated_audio_available() {
            bg_processor.handle_new_audio();
        }

        update_progress(&mut state, &config, config.block_size, iteration);
    }

    let exit_code = display_and_verify_results(
        &state,
        &target_filter_designs,
        &config,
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
    #[arg(short = 'r', long, default_value_t = 1.4)]
    max_degradation_ratio: f32,

    /// Use a fixed seed for reproducible results
    #[arg(long, default_value_t = false)]
    fixed_seed: bool,
}

/// Test configuration parameters
struct TestConfig {
    sample_rate: f32,
    block_size: usize,
    num_aux_channels: usize,
    num_main_channels: usize,
    simulation_time_minutes: f32,
}

impl TestConfig {
    fn from_args(args: &Args) -> Self {
        Self {
            sample_rate: args.sample_rate,
            block_size: args.block_size,
            num_aux_channels: args.num_aux_channels,
            num_main_channels: args.num_main_channels,
            simulation_time_minutes: args.sim_time,
        }
    }
    fn total_samples(&self) -> usize {
        (self.simulation_time_minutes * 60.0 * self.sample_rate) as usize
    }

    fn max_iterations(&self) -> usize {
        self.total_samples() / self.block_size
    }

    fn samples_per_minute(&self) -> usize {
        (60.0 * self.sample_rate) as usize
    }

    fn print_header(&self) {
        println!("\n=== BGProcessor Convergence Test ===\n");
        println!("Sample Rate: {} Hz", self.sample_rate);
        println!("Block Size: {} samples", self.block_size);
        println!("Aux Channels: {}", self.num_aux_channels);
        println!("Simulation Time: {} minutes", self.simulation_time_minutes);
        println!("Total Samples: {}", self.total_samples());
        println!("Max Iterations: {}", self.max_iterations());
    }
}

/// Test state tracking
struct TestState {
    best_scores: Vec<f32>,
    best_chains: Vec<FilterChain>,
    current_chain_id: Option<Uuid>,
    samples_processed: usize,
    minutes_elapsed: usize,
    test_start_time: Instant,
    minute_start_time: Instant,
}

impl TestState {
    fn new() -> Self {
        Self {
            best_scores: Vec::new(),
            best_chains: Vec::new(),
            current_chain_id: None,
            samples_processed: 0,
            minutes_elapsed: 0,
            test_start_time: Instant::now(),
            minute_start_time: Instant::now(),
        }
    }
}

/// Setup communication channels, triple buffer, and `BGProcessor`
fn setup_test(
    config: &TestConfig,
) -> (
    BGProcessor,
    mpsc::Receiver<AudioProcessorCmd>,
    mpsc::Receiver<UiCmd>,
    triple_buffer::Input<AudioToBg>,
) {
    // Create communication channels
    let (audio_processor_tx, audio_processor_rx) = mpsc::channel::<AudioProcessorCmd>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiCmd>();

    // Create triple buffer for audio communication
    let initial_audio_data = AudioToBg {
        audio: vec![vec![0.0; config.block_size]; config.num_main_channels],
        audio_samples: config.block_size,
        aux_inputs: vec![vec![0.0; config.block_size]; config.num_aux_channels],
        aux_samples: config.block_size,
        chain_id: None,
        counter: 0,
    };

    let (audio_input, audio_output) = triple_buffer::triple_buffer(&initial_audio_data);

    // Create parameters
    let params = Arc::new(AudaiParams::default());

    // Create BGProcessor with default filter zone settings
    let filter_zone_settings = FilterZoneSettings::default();
    let bg_processor = BGProcessor::new(
        config.num_aux_channels,
        config.sample_rate,
        audio_processor_tx,
        ui_tx,
        params,
        audio_output,
        filter_zone_settings,
    );

    println!("BGProcessor created successfully\n");

    (bg_processor, audio_processor_rx, ui_rx, audio_input)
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
    println!();
    filters
}

/// Create random target filters that the GA should converge to
fn create_random_target_filters(sample_rate: f32, num_filters: usize) -> Vec<FilterDesign> {
    println!("Creating {num_filters} random target filters:");
    let filters: Vec<FilterDesign> =
        (0..num_filters).map(|_| FilterDesign::new_random_positive(sample_rate)).collect();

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

/// Initialize filter state structures
fn initialize_filters(
    target_designs: &[FilterDesign],
    num_aux_channels: usize,
) -> (Vec<Vec<FilterWithTaps>>, Vec<Vec<FilterWithTaps>>) {
    let target_filters = (0..num_aux_channels)
        .map(|_| {
            target_designs
                .iter()
                .map(|design| FilterWithTaps::new_from_existing_design(*design, 1))
                .collect()
        })
        .collect();

    let bg_filters = (0..num_aux_channels).map(|_| Vec::new()).collect();

    (target_filters, bg_filters)
}

/// Process incoming messages from `BGProcessor` and UI
fn process_messages(
    audio_processor_rx: &mpsc::Receiver<AudioProcessorCmd>,
    ui_rx: &mpsc::Receiver<UiCmd>,
    state: &mut TestState,
    bg_filters: &mut [Vec<FilterWithTaps>],
    num_aux_channels: usize,
) {
    // Check for messages from BGProcessor
    while let Ok(AudioProcessorCmd::NewChain(chain)) = audio_processor_rx.try_recv() {
        state.current_chain_id = Some(chain.id);

        // Update bg_filters with new chain
        for filters in bg_filters.iter_mut().take(num_aux_channels) {
            *filters = chain
                .filters
                .iter()
                .map(|design| FilterWithTaps::new_from_existing_design(*design, 1))
                .collect();
        }
    }

    // Check for UI messages (including NewBestChain with scores)
    while let Ok(ui_cmd) = ui_rx.try_recv() {
        match ui_cmd {
            UiCmd::NewBestChain { chain, score, .. } => {
                state.best_scores.push(score);
                state.best_chains.push(chain);
                println!(
                    "  >>> Generation complete! Best score: {:.6} (total generations: {})",
                    score,
                    state.best_scores.len()
                );
            }
            UiCmd::NewDiff { data: _ } | UiCmd::NewStf { .. } => {
                // Transfer function data, not needed for this test
            }
        }
    }
}

/// Generate white noise and process through filters
fn generate_and_process_audio(
    rng: &mut impl Rng,
    target_filters: &mut [Vec<FilterWithTaps>],
    bg_filters: &mut [Vec<FilterWithTaps>],
    config: &TestConfig,
    current_chain_id: Option<Uuid>,
    iteration: usize,
    mut input_buffer: triple_buffer::InputPublishGuard<AudioToBg>,
) {
    // Generate white noise for reference audio directly into buffer
    for ch in 0..config.num_main_channels {
        for sample_idx in 0..config.block_size {
            input_buffer.audio[ch][sample_idx] = rng.random_range(-1.0..1.0);
        }
    }

    // Generate aux audio by processing main audio through target filters + bg filters
    for aux_idx in 0..config.num_aux_channels {
        for sample_idx in 0..config.block_size {
            // Start with mono mix of main audio
            let mono_sample: f32 = input_buffer.audio.iter().map(|ch| ch[sample_idx]).sum::<f32>()
                / input_buffer.audio.len() as f32;

            let mut processed_sample = mono_sample;

            // Apply target filters
            for filter in &mut target_filters[aux_idx] {
                processed_sample = filter.supply_sample(processed_sample, 0);
            }

            // Apply BG filters (if any)
            for filter in &mut bg_filters[aux_idx] {
                processed_sample = filter.supply_sample(processed_sample, 0);
            }

            input_buffer.aux_inputs[aux_idx][sample_idx] = processed_sample;
        }
    }

    // Set metadata
    input_buffer.audio_samples = config.block_size;
    input_buffer.aux_samples = config.block_size;
    input_buffer.chain_id = current_chain_id;
    input_buffer.counter = iteration;
}

/// Update progress tracking and print when a minute has elapsed
fn update_progress(
    state: &mut TestState,
    config: &TestConfig,
    block_size: usize,
    iteration: usize,
) {
    state.samples_processed += block_size;

    if state.samples_processed >= (state.minutes_elapsed + 1) * config.samples_per_minute() {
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
    state: &TestState,
    target_filter_designs: &[FilterDesign],
    config: &TestConfig,
    max_degradation_ratio: f32,
) -> i32 {
    let total_test_duration = state.test_start_time.elapsed();

    println!("\n=== Test Results ===\n");
    println!("Total generations completed: {}", state.best_scores.len());
    println!(
        "Total simulation time: {:.2}s ({:.2} minutes)",
        total_test_duration.as_secs_f64(),
        total_test_duration.as_secs_f64() / 60.0
    );
    println!(
        "Simulation speed: {:.2}x realtime",
        (config.simulation_time_minutes * 60.0) as f64 / total_test_duration.as_secs_f64()
    );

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

    // Display best filters from each generation
    println!("\n--- Best Filters by Generation ---");
    for (gen_idx, chain) in state.best_chains.iter().enumerate() {
        println!("\nGeneration {} (score: {:.6}):", gen_idx + 1, state.best_scores[gen_idx]);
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

    println!("\n--- Score Progression ---");
    for (generation, score) in state.best_scores.iter().enumerate() {
        println!("  Generation {}: {:.6}", generation + 1, score);
    }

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
