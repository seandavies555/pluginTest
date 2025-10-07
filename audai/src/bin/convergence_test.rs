use std::sync::{Arc, mpsc};

use audai::AudaiParams;
use audai::bg_thread::chain::FilterChain;
use audai::bg_thread::{AudioToBg, BGProcessor};
use audai::rt_thread::AudioProcessorCmd;
use audai::ui_thread::UiCmd;
use rand::Rng;
use rust_dsp::filter::FilterWithTaps;
use rust_dsp::filter::filter_design::{FilterDesign, FilterType};
use uuid::Uuid;

/// Binary that runs the `BGProcessor` convergence test.
/// This verifies the genetic algorithm can converge on a target filter response over time.
///
/// Run with: cargo run --bin `convergence_test`
fn main() {
    const SAMPLE_RATE: f32 = 48000.0;
    const BLOCK_SIZE: usize = 4096;
    const NUM_AUX_CHANNELS: usize = 1;
    const NUM_MAIN_CHANNELS: usize = 2;
    const SIMULATION_TIME_MINUTES: f32 = 60.0; // Time to simulate in minutes

    // Calculate total samples and iterations based on simulation time
    let total_samples = (SIMULATION_TIME_MINUTES * 60.0 * SAMPLE_RATE) as usize;
    let max_iterations = total_samples / BLOCK_SIZE;

    println!("\n=== BGProcessor Convergence Test ===\n");
    println!("Sample Rate: {SAMPLE_RATE} Hz");
    println!("Block Size: {BLOCK_SIZE} samples");
    println!("Aux Channels: {NUM_AUX_CHANNELS}");
    println!("Simulation Time: {SIMULATION_TIME_MINUTES} minutes");
    println!("Total Samples: {total_samples}");
    println!("Max Iterations: {max_iterations}");

    // Create communication channels
    let (audio_processor_tx, audio_processor_rx) = mpsc::channel::<AudioProcessorCmd>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiCmd>();

    // Create triple buffer for audio communication
    let initial_audio_data = AudioToBg {
        audio: vec![vec![0.0; BLOCK_SIZE]; NUM_MAIN_CHANNELS],
        audio_samples: BLOCK_SIZE,
        aux_inputs: vec![vec![0.0; BLOCK_SIZE]; NUM_AUX_CHANNELS],
        aux_samples: BLOCK_SIZE,
        chain_id: None,
        counter: 0,
    };

    let (mut audio_input, audio_output) = triple_buffer::triple_buffer(&initial_audio_data);

    // Create parameters
    let params = Arc::new(AudaiParams::default());

    // Create BGProcessor
    let mut bg_processor = BGProcessor::new(
        NUM_AUX_CHANNELS,
        SAMPLE_RATE,
        audio_processor_tx,
        ui_tx,
        params,
        audio_output,
    );

    println!("BGProcessor created successfully\n");

    // Create 5 target filters that the GA should converge to
    println!("Creating 5 target filters:");
    let target_filter_designs = vec![
        FilterDesign::new(1.0 / 0.4, 40.0, 5.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 160.0, 5.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 640.0, 5.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 2560.0, 5.0, SAMPLE_RATE, FilterType::Bell),
        FilterDesign::new(1.0 / 0.4, 10240.0, 5.0, SAMPLE_RATE, FilterType::Bell),
    ];
    println!();

    // Create FilterWithTaps for target filters (one per aux channel)
    let mut target_filters: Vec<Vec<FilterWithTaps>> = (0..NUM_AUX_CHANNELS)
        .map(|_| {
            target_filter_designs
                .iter()
                .map(|design| FilterWithTaps::new_from_existing_design(*design, 1))
                .collect()
        })
        .collect();

    // Track filters received from BGProcessor
    let mut bg_filters: Vec<Vec<FilterWithTaps>> =
        (0..NUM_AUX_CHANNELS).map(|_| Vec::new()).collect();

    // White noise generator helper
    let mut rng = rand::rng();

    // Track scores and best chains from NewBestChain messages
    let mut best_scores: Vec<f32> = Vec::new();
    let mut best_chains: Vec<FilterChain> = Vec::new();
    let mut current_chain_id: Option<Uuid> = None;

    // Progress tracking
    let samples_per_minute = (60.0 * SAMPLE_RATE) as usize;
    let mut samples_processed = 0;
    let mut minutes_elapsed = 0;

    // Performance tracking
    let test_start_time = std::time::Instant::now();
    let mut minute_start_time = std::time::Instant::now();

    println!("Starting test loop...\n");

    for iteration in 0..max_iterations {
        // Check for messages from BGProcessor
        while let Ok(cmd) = audio_processor_rx.try_recv() {
            match cmd {
                AudioProcessorCmd::NewChain(chain) => {
                    current_chain_id = Some(chain.id);

                    // Update bg_filters with new chain
                    for filters in bg_filters.iter_mut().take(NUM_AUX_CHANNELS) {
                        *filters = chain
                            .filters
                            .iter()
                            .map(|design| FilterWithTaps::new_from_existing_design(*design, 1))
                            .collect();
                    }
                }
            }
        }

        // Check for UI messages (including NewBestChain with scores)
        while let Ok(ui_cmd) = ui_rx.try_recv() {
            match ui_cmd {
                UiCmd::NewBestChain { chain, score, .. } => {
                    best_scores.push(score);
                    best_chains.push(chain);
                    println!(
                        "  >>> Generation complete! Best score: {:.6} (total generations: {})",
                        score,
                        best_scores.len()
                    );
                }
                UiCmd::NewDiff { data: _ } | UiCmd::NewStf { .. } => {
                    // Transfer function data, not needed for this test
                }
            }
        }

        // Generate white noise for reference audio
        let mut main_audio = vec![vec![0.0; BLOCK_SIZE]; NUM_MAIN_CHANNELS];
        for channel in &mut main_audio {
            for sample in channel.iter_mut() {
                *sample = rng.random_range(-1.0..1.0);
            }
        }

        // Generate aux audio by processing main audio through target filters + bg filters
        let mut aux_audio = vec![vec![0.0; BLOCK_SIZE]; NUM_AUX_CHANNELS];

        for aux_idx in 0..NUM_AUX_CHANNELS {
            for sample_idx in 0..BLOCK_SIZE {
                // Start with mono mix of main audio
                let mono_sample: f32 = main_audio.iter().map(|ch| ch[sample_idx]).sum::<f32>()
                    / main_audio.len() as f32;

                let mut processed_sample = mono_sample;

                // Apply target filters
                for filter in &mut target_filters[aux_idx] {
                    processed_sample = filter.supply_sample(processed_sample, 0);
                }

                // Apply BG filters (if any)
                for filter in &mut bg_filters[aux_idx] {
                    processed_sample = filter.supply_sample(processed_sample, 0);
                }

                aux_audio[aux_idx][sample_idx] = processed_sample;
            }
        }

        // Send audio to BGProcessor
        let audio_to_bg = AudioToBg {
            audio: main_audio,
            audio_samples: BLOCK_SIZE,
            aux_inputs: aux_audio,
            aux_samples: BLOCK_SIZE,
            chain_id: current_chain_id,
            counter: iteration,
        };

        audio_input.input_buffer_mut().clone_from(&audio_to_bg);
        audio_input.publish();

        // Let BGProcessor handle the new audio
        if bg_processor.updated_audio_available() {
            bg_processor.handle_new_audio();
        }

        // Track progress and print when a minute has elapsed
        samples_processed += BLOCK_SIZE;
        if samples_processed >= (minutes_elapsed + 1) * samples_per_minute {
            let minute_duration = minute_start_time.elapsed();
            minutes_elapsed += 1;
            println!(
                "  [Progress] {} minute(s) of audio simulated (iteration {}) - took {:.2}s",
                minutes_elapsed,
                iteration + 1,
                minute_duration.as_secs_f64()
            );
            minute_start_time = std::time::Instant::now();
        }
    }

    let total_test_duration = test_start_time.elapsed();

    println!("\n=== Test Results ===\n");
    println!("Total generations completed: {}", best_scores.len());
    println!(
        "Total simulation time: {:.2}s ({:.2} minutes)",
        total_test_duration.as_secs_f64(),
        total_test_duration.as_secs_f64() / 60.0
    );
    println!(
        "Simulation speed: {:.2}x realtime",
        (SIMULATION_TIME_MINUTES * 60.0) as f64 / total_test_duration.as_secs_f64()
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
    for (gen_idx, chain) in best_chains.iter().enumerate() {
        println!("\nGeneration {} (score: {:.6}):", gen_idx + 1, best_scores[gen_idx]);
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
    for (generation, score) in best_scores.iter().enumerate() {
        println!("  Generation {}: {:.6}", generation + 1, score);
    }

    // Verify that scores are generally decreasing
    if best_scores.len() >= 2 {
        let first_score = best_scores[0];
        let last_score = *best_scores.last().unwrap();
        let improvement = ((first_score - last_score) / first_score) * 100.0;

        println!("\n--- Summary ---");
        println!("First generation score: {first_score:.6}");
        println!("Last generation score:  {last_score:.6}");
        println!("Improvement: {improvement:.2}%");

        // Display filter comparison for last generation
        if let Some(last_chain) = best_chains.last() {
            println!("\n--- Final Convergence Comparison (sorted by frequency) ---");

            // Sort both target and evolved filters by frequency
            let mut sorted_targets = target_filter_designs.clone();
            sorted_targets.sort_by(|a, b| a.freq.partial_cmp(&b.freq).unwrap());

            let mut sorted_evolved = last_chain.filters.clone();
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
                println!(
                    "  Diff:    freq={freq_diff:6.2}%,   Q={q_diff:5.2}%, gain={gain_diff:6.2} dB"
                );
            }
        }

        // Check that we see improvement
        if last_score < first_score {
            println!("\n✓ Test passed! Scores decreased over time, indicating convergence.");
        } else {
            eprintln!(
                "\n✗ Test failed! Scores did not decrease (first: {first_score:.6}, last: {last_score:.6})"
            );
            std::process::exit(1);
        }
    } else {
        println!("\nWarning: Not enough generations completed to verify convergence.");
        println!("Only {} generation(s) completed.", best_scores.len());
    }
}
