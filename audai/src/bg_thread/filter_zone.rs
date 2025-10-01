use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use indexmap::IndexMap;
use nih_plug::nih_log;
use rand::prelude::*;
use rust_dsp::filter::FilterWithTaps;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN, FilterDesign};
use uuid::Uuid;

use super::chain::FilterChain;
use crate::AudaiParams;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;

pub const CHAINS_PER_GENERATION: usize = 10;

pub const FILTERS_PER_CHAIN: usize = 5;

pub const SCORES_NEEDED: usize = 10;

const SCORE_THRESHOLD: f32 = 0.01;

const PROMOTION_PERCENTAGE: f32 = 0.3;

const RANDOM_PERCENTAGE: f32 = 0.1;

const MAX_ATTEMPTS: usize = 1000;

pub struct FilterZone {
    chain_pool: IndexMap<Uuid, FilterChain>,
    current_population_scores: HashMap<Uuid, Vec<f32>>,
    fs: f32,
    current_chain: Option<FilterChain>,
    channels: u32,
    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
    ui_tx: mpsc::Sender<UiCmd>,
    params: Arc<AudaiParams>,
}

impl FilterZone {
    pub fn new(
        fs: f32,
        channels: u32,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
        ui_tx: mpsc::Sender<UiCmd>,
        params: &Arc<AudaiParams>,
    ) -> Self {
        let mut zone = Self {
            chain_pool: Default::default(),
            current_chain: None,
            current_population_scores: Default::default(),
            fs,
            channels,
            audio_processor_tx,
            ui_tx,
            params: params.clone(),
        };

        if let Some(lock) = params.chain_pool.try_lock_for(Duration::from_millis(50)) {
            if lock.len() == CHAINS_PER_GENERATION {
                nih_log!("loading chains from params");
                for chain in lock.iter() {
                    zone.chain_pool.insert(chain.id, chain.clone());
                }
            } else {
                nih_log!("not loading chains from params, wrong length {}", lock.len());
                zone.populate_reset_filters();
            }
        } else {
            nih_log!("not loading chains from params, couldnt get lock ");
            zone.populate_reset_filters();
        }

        let (_, first_chain) = zone.chain_pool.get_index(0).unwrap();

        zone.set_new_chain(&first_chain.clone());

        zone
    }

    pub(crate) fn populate_reset_filters(&mut self) {
        self.chain_pool = Default::default();

        self.current_population_scores = Default::default();
        for _ in 0..CHAINS_PER_GENERATION {
            let mut chain_filters = Vec::new();
            for _ in 0..FILTERS_PER_CHAIN {
                let design = FilterDesign::new_random(self.fs);

                chain_filters.push(FilterWithTaps::new_from_existing_design(design, self.channels));
            }
            let chain = FilterChain::new_from_filters(chain_filters);

            self.chain_pool.insert(chain.id, chain);
        }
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
        if let Err(e) = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(new_chain.clone()))
        {
            nih_log!("failed to send new chain {e:?}");
        }
        self.current_chain = Some(new_chain.clone());
        if let Err(e) = self
            .ui_tx
            .send(UiCmd::NewStf { data: new_chain.get_transfer_function(FC_MIN, FC_MAX, 20) })
        {
            nih_log!("failed to send new stf {e:?}");
        }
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
                    new_filters.push(FilterWithTaps::new_from_existing_design(
                        *filter_design,
                        self.channels,
                    ));
                }
                attempts += 1;

                if attempts.is_power_of_two() && attempts > 16 {
                    nih_log!("{} attempts made", attempts);
                }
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
                    FilterWithTaps::new_from_existing_design(mutated_design, self.channels)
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
        if let Some(mut lock) = self.params.chain_pool.try_lock_for(Duration::from_millis(50)) {
            *lock = self.chain_pool.values().cloned().collect();
            nih_log!("chains written to mutex {}", lock.len());
        }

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
