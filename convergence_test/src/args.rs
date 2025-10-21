use audai::AudaiParams;
use clap::Parser;
use nih_plug::params::{BoolParam, FloatParam, IntParam};
use nih_plug::prelude::{FloatRange, IntRange};

/// Command line arguments for the convergence test
#[derive(Parser, Debug)]
#[command(name = "convergence_test")]
#[command(about = "Test BGProcessor convergence with genetic algorithm", long_about = None)]
pub(crate) struct Args {
    /// Simulation time in minutes
    #[arg(short = 't', long, default_value_t = 60.0)]
    pub sim_time: f32,

    /// Sample rate in Hz
    #[arg(short = 's', long, default_value_t = 48000.0)]
    pub sample_rate: f32,

    /// Block size in samples
    #[arg(short = 'b', long, default_value_t = 4096)]
    pub block_size: usize,

    /// Number of auxiliary channels
    #[arg(short = 'a', long, default_value_t = 1)]
    pub num_aux_channels: usize,

    /// Number of main channels
    #[arg(short = 'm', long, default_value_t = 2)]
    pub num_main_channels: usize,

    /// Use fixed target filters instead of random (fixed filters at specific frequencies)
    #[arg(short = 'f', long, default_value_t = false)]
    pub fixed_filters: bool,

    /// Maximum allowed score degradation ratio (final/first). Program exits with error if
    /// exceeded.
    #[arg(short = 'r', long, default_value_t = 1.3)]
    pub max_degradation_ratio: f32,

    /// Maximum allowed score before error.
    #[arg(long, default_value_t = 10.0)]
    pub max_difference: f32,

    /// Use a fixed seed for reproducible results
    #[arg(long, default_value_t = false)]
    pub fixed_seed: bool,

    /// Number of filter chains per generation
    #[arg(long, default_value_t = 10)]
    pub chains_per_generation: usize,

    /// Number of filters per chain
    #[arg(long, default_value_t = 5)]
    pub filters_per_chain: usize,

    /// Number of scores needed before advancing to next chain
    #[arg(long, default_value_t = 10)]
    pub scores_needed: usize,

    /// Score threshold for accepting samples
    #[arg(long, default_value_t = 0.00001)]
    pub score_threshold: f32,

    /// Percentage of best chains promoted to next generation (0.0 to 1.0)
    #[arg(long, default_value_t = 0.3)]
    pub promotion_percentage: f32,

    /// Percentage of random filters added to gene pool (0.0 to 1.0)
    #[arg(long, default_value_t = 0.1)]
    pub random_percentage: f32,

    /// Maximum attempts when generating valid filter chains
    #[arg(long, default_value_t = 1000)]
    pub max_attempts: usize,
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
