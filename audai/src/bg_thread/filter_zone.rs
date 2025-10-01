// # Proposed Improvements for FilterZone
//
// ## Current Issues:
// 1. **Incomplete Genetic Algorithm**: The `next_generation()` method calculates scores but doesn't
//    use them for selection - it just creates random chains. Need to implement actual evolution
//    logic.
//
// 2. **Magic Constants**: CHAINS_PER_GENERATION, FILTERS_PER_CHAIN, SCORES_NEEDED should be
//    configurable or at least justified with comments explaining the values.
//
// 3. **Poor Naming**: `reset_stuff()` is vague. Should be `reset_generation_state()` or similar.
//
// 4. **Duplicate Code**: Chain creation logic is duplicated in `new()` and `next_generation()`.
//    Extract into `create_random_chain()` helper method.
//
// 5. **Missing Selection Strategy**: Need to implement:
//    - Fitness-based selection (keep top N% of chains)
//    - Crossover (combine filters from parent chains)
//    - Mutation (modify existing filter parameters)
//
// 6. **Inefficient Data Structures**: Using HashMap for chain_pool but also maintaining separate
//    current_population_ids Vec. Consider using a single structure or enum to track generation
//    state.
//
// 7. **No Error Handling**: Channel sends with `let _ =` ignore errors. Should log failures or
//    propagate errors appropriately.
//
// 8. **Misplaced Comments**: Lines 150-155 should be module-level docs, not trailing comments.
//
// 9. **Missing Documentation**: Public methods lack doc comments explaining:
//    - What scores represent
//    - When/how often to call methods
//    - Thread safety guarantees
//
// 10. **Unclear State Management**: The relationship between current_chain, current_chain_index,
//     and the chain_pool is hard to follow. Consider a state machine or clearer phase enum.
//
// ## Suggested Refactoring:
// - Add `GenerationPhase` enum to track state (Evaluating, Evolving, etc.)
// - Extract genetic algorithm operations into separate methods
// - Add comprehensive doc comments
// - Implement proper fitness-based selection and crossover
// - Add logging/metrics for evolution progress

use std::collections::HashMap;

use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN, FilterDesign};
use tokio::sync;
use uuid::Uuid;

use super::chain::FilterChain;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;

pub const CHAINS_PER_GENERATION: usize = 10;

pub const FILTERS_PER_CHAIN: usize = 5;

pub const SCORES_NEEDED: usize = 10;

pub struct FilterZone {
    filter_pool: HashMap<Uuid, FilterDesign>,

    chain_pool: HashMap<Uuid, FilterChain>,

    current_population_ids: Vec<Uuid>,

    current_chain_index: usize,

    current_population_scores: Vec<Vec<f32>>,

    fs: f32,

    pub(crate) current_chain: Option<FilterChain>,

    channels: u32,

    audio_processor_tx: sync::mpsc::UnboundedSender<AudioProcessorCmd>,
    ui_tx: sync::mpsc::UnboundedSender<UiCmd>,
}

impl FilterZone {
    pub fn new(
        fs: f32,
        channels: u32,
        audio_processor_tx: sync::mpsc::UnboundedSender<AudioProcessorCmd>,
        ui_tx: sync::mpsc::UnboundedSender<UiCmd>,
    ) -> Self {
        let mut filter_pool = HashMap::new();
        let mut chain_pool = HashMap::new();
        let mut current_population_ids = Vec::new();

        for _ in 0..CHAINS_PER_GENERATION {
            let mut chain_filters = Vec::new();
            for _ in 0..FILTERS_PER_CHAIN {
                let design = FilterDesign::new_random(fs);
                filter_pool.insert(design.id, design);

                chain_filters.push(Filter::new_from_existing_design(design, channels));
            }
            let chain = FilterChain::new_from_filters(chain_filters);
            current_population_ids.push(chain.id);
            chain_pool.insert(chain.id, chain);
        }

        let mut current_population_scores = vec![];
        for _ in 0..CHAINS_PER_GENERATION {
            current_population_scores.push(Vec::new());
        }

        let mut value = Self {
            filter_pool,
            chain_pool,
            current_chain: None,
            current_population_ids,
            current_chain_index: 0,
            current_population_scores,
            fs,
            channels,
            audio_processor_tx,
            ui_tx,
        };

        value.set_chain_from_index();
        value
    }

    pub(crate) fn supply_filter_score(&mut self, score: f32) {
        if let Some(current_chain_scores) =
            self.current_population_scores.get_mut(self.current_chain_index)
        {
            current_chain_scores.push(score);
            if current_chain_scores.len() == SCORES_NEEDED {
                self.current_chain_index += 1;
                self.set_chain_from_index();
            }
        }
    }

    fn set_chain_from_index(&mut self) {
        if self.current_chain_index == CHAINS_PER_GENERATION {
            self.next_generation();
        }

        if let Some(id) = self.current_population_ids.get(self.current_chain_index)
            && let Some(chain) = self.chain_pool.get(id)
        {
            let _ = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(chain.clone()));
            self.current_chain = Some(chain.clone());
            let _ = self
                .ui_tx
                .send(UiCmd::NewStf { data: chain.get_transfer_function(FC_MIN, FC_MAX, 20) });
        }
    }

    fn next_generation(&mut self) {
        // calculate average score for each chain.

        let mut scores = vec![];
        for set in &self.current_population_scores {
            let sum: f32 = Iterator::sum(set.iter());
            scores.push(sum);
        }

        // keep filters from best proportion of chains.
        // Create some new random filters.
        // Mutate existing filters.
        // Create new chains from the filters we now have.
        self.reset_stuff();
        for _ in 0..CHAINS_PER_GENERATION {
            let mut chain_filters = Vec::new();
            for _ in 0..FILTERS_PER_CHAIN {
                let design = FilterDesign::new_random(self.fs);
                self.filter_pool.insert(design.id, design);

                chain_filters.push(Filter::new_from_existing_design(design, self.channels));
            }
            let chain = FilterChain::new_from_filters(chain_filters);
            self.current_population_ids.push(chain.id);
            self.chain_pool.insert(chain.id, chain);
        }
    }

    fn reset_stuff(&mut self) {
        let mut current_population_scores = vec![];
        for _ in 0..CHAINS_PER_GENERATION {
            current_population_scores.push(Vec::new());
        }
        self.current_population_scores = current_population_scores;
        self.current_chain_index = 0;
        self.current_population_ids = Vec::new();
    }
    // On startup generate a pool of 10 chains each with 10 filters.
    // Select one to be current chain.
    // upon receiving a score, add to list of scores for current chain
    // If chain has enough scores, Move on to next chain in population.
    // If there are no more chains left, we create the population for the next generation.
}
