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
// 4. **Duplicate Code**: Chain creation logic is duplicated in `new()` and `next_generation()`.
//    Extract into `create_random_chain()` helper method.
//
// 5. **Missing Selection Strategy**: Need to implement:
//    - Fitness-based selection (keep top N% of chains)
//    - Crossover (combine filters from parent chains)
//    - Mutation (modify existing filter parameters)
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
// ## Suggested Refactoring:
// - Add `GenerationPhase` enum to track state (Evaluating, Evolving, etc.)
// - Extract genetic algorithm operations into separate methods
// - Add comprehensive doc comments
// - Implement proper fitness-based selection and crossover
// - Add logging/metrics for evolution progress

use std::collections::HashMap;

use indexmap::IndexMap;
use nih_plug::nih_log;
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN, FilterDesign};
use tokio::sync;
use uuid::Uuid;

use super::chain::FilterChain;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;

pub const CHAINS_PER_GENERATION: usize = 5;

pub const FILTERS_PER_CHAIN: usize = 5;

pub const SCORES_NEEDED: usize = 5;

const SCORE_THRESHOLD: f32 = 0.1;

pub struct FilterZone {
    filter_pool: HashMap<Uuid, FilterDesign>,

    chain_pool: IndexMap<Uuid, FilterChain>,

    current_population_scores: HashMap<Uuid, Vec<f32>>,

    fs: f32,

    current_chain: Option<FilterChain>,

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
        let mut chain_pool = IndexMap::new();

        for _ in 0..CHAINS_PER_GENERATION {
            let mut chain_filters = Vec::new();
            for _ in 0..FILTERS_PER_CHAIN {
                let design = FilterDesign::new_random(fs);
                filter_pool.insert(design.id, design);

                chain_filters.push(Filter::new_from_existing_design(design, channels));
            }
            let chain = FilterChain::new_from_filters(chain_filters);

            chain_pool.insert(chain.id, chain);
        }

        let mut value = Self {
            filter_pool,
            chain_pool,
            current_chain: None,

            current_population_scores: Default::default(),
            fs,
            channels,
            audio_processor_tx,
            ui_tx,
        };

        let (_, first_chain) = value.chain_pool.get_index(0).unwrap();

        value.set_new_chain(&first_chain.clone());

        value
    }

    pub(crate) fn supply_filter_score(
        &mut self,
        score: f32,
        chain_id: Uuid,
    ) -> Result<(), FilterZoneError> {
        let current_chain_scores = self.current_population_scores.entry(chain_id).or_default();
        if score > SCORE_THRESHOLD {
            current_chain_scores.push(score);
        }

        if current_chain_scores.len() == SCORES_NEEDED {
            nih_log!("enough scores {} , {:?}", current_chain_scores.len(), current_chain_scores);
            let next_index = self
                .chain_pool
                .get_index_of(&chain_id)
                .ok_or(FilterZoneError::FailedToGetIndexOfChain(chain_id))?
                + 1;

            if next_index == CHAINS_PER_GENERATION {
                self.next_generation();
            } else {
                let (_, new_chain) = self
                    .chain_pool
                    .get_index(next_index)
                    .ok_or(FilterZoneError::FailedToGetChainByIndex(next_index))?;

                self.set_new_chain(&new_chain.clone());
            }
        }

        Ok(())
    }

    fn set_new_chain(&mut self, new_chain: &FilterChain) {
        let _ = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(new_chain.clone()));
        self.current_chain = Some(new_chain.clone());
        let _ = self
            .ui_tx
            .send(UiCmd::NewStf { data: new_chain.get_transfer_function(FC_MIN, FC_MAX, 20) });
    }

    fn next_generation(&mut self) {
        let mut scores = vec![];
        for (id, score_set) in &self.current_population_scores {
            let sum: f32 = Iterator::sum(score_set.iter());
            scores.push((id, sum));
        }
        nih_log!("scores are {scores:?}");

        // keep filters from best proportion of chains.
        // Create some new random filters.
        // Mutate existing filters.
        // Create new chains from the filters we now have.
        self.current_population_scores = Default::default();
        for _ in 0..CHAINS_PER_GENERATION {
            let mut chain_filters = Vec::new();
            for _ in 0..FILTERS_PER_CHAIN {
                let design = FilterDesign::new_random(self.fs);
                self.filter_pool.insert(design.id, design);

                chain_filters.push(Filter::new_from_existing_design(design, self.channels));
            }
            let chain = FilterChain::new_from_filters(chain_filters);

            self.chain_pool.insert(chain.id, chain);
        }

        let (_, first_chain) = self.chain_pool.get_index(0).unwrap();

        self.set_new_chain(&first_chain.clone());
    }

    pub(crate) fn check_chain_id(&self, chain_id: Uuid) -> bool {
        if let Some(current_chain) = &self.current_chain
            && chain_id == current_chain.id
        {
            true
        } else {
            nih_log!(
                "chain id check failed. No current chain id. tested: {}, current {:?}",
                chain_id,
                self.current_chain
            );
            false
        }
    }
    // On startup generate a pool of 10 chains each with 10 filters.
    // Select one to be current chain.
    // upon receiving a score, add to list of scores for current chain
    // If chain has enough scores, Move on to next chain in population.
    // If there are no more chains left, we create the population for the next generation.
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) enum FilterZoneError {
    FailedToGetIndexOfChain(Uuid),
    FailedToGetChainByIndex(usize),
}
