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
// 5. **Missing Selection Strategy**: Need to implement:
//    - Fitness-based selection (keep top N% of chains)
//    - Crossover (combine filters from parent chains)
//    - Mutation (modify existing filter parameters)
//
// 7. **No Error Handling**: Channel sends with `let _ =` ignore errors. Should log failures or
//    propagate errors appropriately.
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
use rand::prelude::*;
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

const PROMOTION_PERCENTAGE: f32 = 0.3;

const RANDOM_PERCENTAGE: f32 = 0.1;

const MAX_ATTEMPTS: usize = 1000;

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
        Self {
            filter_pool: Default::default(),
            chain_pool: Default::default(),
            current_chain: None,
            current_population_scores: Default::default(),
            fs,
            channels,
            audio_processor_tx,
            ui_tx,
        }
    }

    pub(crate) fn populate_reset_filters(&mut self) {
        self.chain_pool = Default::default();
        self.filter_pool = Default::default();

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
        // 1. Sort chains by fitness (lower score is better) and promote the best ones
        let mut sorted_chains: Vec<_> = self
            .current_population_scores
            .iter()
            .map(|(id, scores)| {
                let sum: f32 = scores.iter().sum();
                (*id, sum)
            })
            .collect();
        sorted_chains.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());

        nih_log!("scores are {sorted_chains:?}");

        let num_promoted = (CHAINS_PER_GENERATION as f32 * PROMOTION_PERCENTAGE).round() as usize;
        let promoted_ids: Vec<Uuid> =
            sorted_chains.iter().take(num_promoted).map(|(id, _)| *id).collect();

        nih_log!("Promoting {} chains out of {}", num_promoted, CHAINS_PER_GENERATION);

        // 2. Generate a filter pool from promoted chains
        let mut filter_pool: Vec<FilterDesign> = Vec::new();
        for chain_id in &promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                for filter in &chain.filters {
                    filter_pool.push(*filter.design());
                }
            }
        }
        nih_log!("Filter pool has {} filters from promoted chains", filter_pool.len());

        // 3. Add random filters to the pool (proportion of random filters)
        let num_random = (filter_pool.len() as f32 * RANDOM_PERCENTAGE).round() as usize;
        for _ in 0..num_random {
            filter_pool.push(FilterDesign::new_random(self.fs));
        }
        nih_log!("Added {} random filters, pool now has {} filters", num_random, filter_pool.len());

        // 4. Create new chains from the filter pool
        let num_new_chains = CHAINS_PER_GENERATION - num_promoted;
        let mut new_chains = Vec::new();
        let mut rng = rand::rng();

        for i in 0..num_new_chains {
            let mut new_filters = Vec::new();
            let mut attempts = 0;

            while new_filters.len() < FILTERS_PER_CHAIN && attempts < MAX_ATTEMPTS {
                if let Some(filter_design) = filter_pool.choose(&mut rng) {
                    new_filters
                        .push(Filter::new_from_existing_design(*filter_design, self.channels));
                }
                attempts += 1;
            }

            if new_filters.len() == FILTERS_PER_CHAIN {
                new_chains.push(FilterChain::new_from_filters(new_filters));
            } else {
                nih_log!("Failed to create chain {} after {} attempts", i, MAX_ATTEMPTS);
            }
        }
        nih_log!("Created {} new chains from crossover", new_chains.len());

        // 5. Mutate filters in new chains
        for chain in &mut new_chains {
            let mutated_filters: Vec<_> = chain
                .filters
                .iter()
                .map(|filter| {
                    let mutated_design = filter.design().create_mutation();
                    Filter::new_from_existing_design(mutated_design, self.channels)
                })
                .collect();

            *chain = FilterChain::new_from_filters(mutated_filters);
        }
        nih_log!("Mutated all filters in new chains");

        // 6. Build the new population: promoted chains + new chains
        let mut new_population = IndexMap::new();

        // Add promoted chains
        for chain_id in &promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                new_population.insert(*chain_id, chain.clone());
            }
        }

        // Add new chains
        for chain in new_chains {
            new_population.insert(chain.id, chain);
        }

        // Update the population
        self.chain_pool = new_population;
        self.current_population_scores.clear();

        nih_log!("New generation ready with {} chains", self.chain_pool.len());

        // Set the first chain from the new generation as current
        if let Some((_, first_chain)) = self.chain_pool.get_index(0) {
            self.set_new_chain(&first_chain.clone());
        }
    }

    pub(crate) fn check_chain_id(&self, chain_id: Uuid) -> bool {
        if let Some(current_chain) = &self.current_chain
            && chain_id == current_chain.id
        {
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) enum FilterZoneError {
    FailedToGetIndexOfChain(Uuid),
    FailedToGetChainByIndex(usize),
}
