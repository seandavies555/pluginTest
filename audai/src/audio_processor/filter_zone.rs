use std::collections::HashMap;

use nih_plug::prelude::*;
use rust_dsp::FreqValue;
use rust_dsp::filter::Filter;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN, FilterDesign};
use uuid::Uuid;

use super::chain::FilterChain;

pub const CHAINS_PER_GENERATION: usize = 10;

pub const FILTERS_PER_CHAIN: usize = 10;

pub const SCORES_NEEDED: usize = 10;

pub struct FilterZone {
    filter_pool: HashMap<Uuid, FilterDesign>,

    chain_pool: HashMap<Uuid, FilterChain>,

    current_population_ids: Vec<Uuid>,

    current_chain_index: usize,

    current_population_scores: Vec<Vec<f32>>,

    current_chain: Option<FilterChain>,

    fs: f64,

    channels: u32,
}

impl FilterZone {
    pub fn new(fs: f64, channels: u32) -> Self {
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

        Self {
            filter_pool,
            chain_pool,
            current_chain: None,
            current_population_ids,
            current_chain_index: 0,
            current_population_scores,
            fs,
            channels,
        }
    }

    pub(crate) fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        if let Some(chain) = self.current_chain.as_mut() {
            for channel_samples in audio.iter_samples() {
                for (channel_no, sample) in channel_samples.into_iter().enumerate() {
                    *sample = chain.supply_sample(*sample, channel_no)
                }
            }
        }
    }

    pub(crate) fn regen_filters(&mut self, channels: u32, fs: f64) {
        let chain = FilterChain::new_random_filters(FILTERS_PER_CHAIN, fs, channels as usize);

        self.current_chain = Some(chain);
    }

    pub(crate) fn supply_filter_score(&mut self, score: f32) -> Option<Vec<FreqValue>> {
        if let Some(current_chain_scores) =
            self.current_population_scores.get_mut(self.current_chain_index)
        {
            current_chain_scores.push(score);
            if current_chain_scores.len() == SCORES_NEEDED {
                self.current_chain_index += 1;
                return Some(self.set_chain_from_index());
            }
        }
        None
    }

    fn set_chain_from_index(&mut self) -> Vec<FreqValue> {
        if self.current_chain_index == CHAINS_PER_GENERATION {
            self.next_generation();
        }
        if let Some(id) = self.current_population_ids.get(self.current_chain_index) {
            if let Some(chain) = self.chain_pool.get(id) {
                self.current_chain = Some(chain.clone());
                nih_log!("new chain set {:?}", self.current_chain);
                return chain.get_transfer_function(FC_MIN, FC_MAX, 4);
            }
        }

        Vec::new()
    }
    fn next_generation(&mut self) {
        // calculate average score for each chain.

        let mut scores = vec![];
        for set in self.current_population_scores.iter() {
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
