use std::collections::HashMap;
use std::fmt::Display;
use std::sync::mpsc::SendError;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use indexmap::IndexMap;
use nih_plug::nih_log;
use rand::prelude::*;
use rust_dsp::FreqValue;
use rust_dsp::filter::filter_design::{FC_MAX, FC_MIN, FilterDesign};
use uuid::Uuid;

use super::chain::FilterChain;
use crate::AudaiParams;
use crate::bg_thread::get_avg_aux_spectrum;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;

/// Configuration settings for the genetic algorithm filter zone
#[derive(Debug, Clone, Copy)]
pub struct FilterMgrSettings {
    pub chains_per_generation: usize,
    pub filters_per_chain: usize,
    pub scores_needed: usize,
    pub score_threshold: f32,
    pub promotion_percentage: f32,
    pub random_percentage: f32,
    pub max_attempts: usize,
}

impl Default for FilterMgrSettings {
    fn default() -> Self {
        Self {
            chains_per_generation: 20,
            filters_per_chain: 5,
            scores_needed: 10,
            score_threshold: 0.01,
            promotion_percentage: 0.3,
            random_percentage: 0.1,
            max_attempts: 1000,
        }
    }
}

pub struct FilterMgr {
    chain_pool: IndexMap<Uuid, FilterChain>,
    current_population_scores: HashMap<Uuid, Vec<(f32, Vec<FreqValue>)>>,
    pub fs: f32,
    current_chain: Option<FilterChain>,
    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
    ui_tx: mpsc::Sender<UiCmd>,
    time_at_gen: Instant,
    settings: FilterMgrSettings,
}

impl From<&Arc<AudaiParams>> for FilterMgrSettings {
    fn from(value: &Arc<AudaiParams>) -> Self {
        Self {
            chains_per_generation: value.chains_per_generation.value() as usize,
            filters_per_chain: value.filters_per_chain.value() as usize,
            scores_needed: value.scores_needed.value() as usize,
            score_threshold: value.score_threshold.value(),
            promotion_percentage: value.promotion_percentage.value(),
            random_percentage: value.random_percentage.value(),
            max_attempts: value.max_attempts.value() as usize,
        }
    }
}

impl FilterMgr {
    pub fn new(
        fs: f32,
        audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
        ui_tx: mpsc::Sender<UiCmd>,
        settings: FilterMgrSettings,
    ) -> Self {
        let mut mgr = Self {
            chain_pool: Default::default(),
            current_chain: None,
            current_population_scores: Default::default(),
            fs,
            audio_processor_tx,
            ui_tx,
            time_at_gen: Instant::now(),
            settings,
        };

        mgr.generate_initial_filters();

        let (_, first_chain) = mgr.chain_pool.get_index(0).unwrap();

        mgr.set_new_chain(&first_chain.clone());

        mgr
    }

    pub(crate) fn generate_initial_filters(&mut self) {
        self.chain_pool = Default::default();

        self.current_population_scores = Default::default();

        while self.chain_pool.len() < self.settings.chains_per_generation {
            let mut chain_filters = Vec::new();
            while chain_filters.len() < self.settings.filters_per_chain {
                let design = FilterDesign::new_random(self.fs);
                if is_filter_allowed(&design, &chain_filters) {
                    chain_filters.push(design);
                }
            }

            let chain = FilterChain::new_from_filters(chain_filters);

            self.chain_pool.insert(chain.id, chain);
        }
    }

    pub(crate) fn supply_filter_score(
        &mut self,
        score: f32,
        chain_id: Uuid,
        diff_spectrum: Vec<FreqValue>,
    ) -> Result<Option<FilterChain>, FilterZoneError> {
        let current_chain_info = self.current_population_scores.entry(chain_id).or_default();

        // scores of all zeros imply silence is flowing through.
        if score > self.settings.score_threshold {
            current_chain_info.push((score, diff_spectrum));
        }

        if current_chain_info.len() == self.settings.scores_needed {
            let next_index = self
                .chain_pool
                .get_index_of(&chain_id)
                .ok_or(FilterZoneError::FailedToGetIndexOfChain(chain_id))?
                + 1;

            if next_index == self.settings.chains_per_generation {
                return self.next_generation().map(Some);
            }
            let (_, new_chain) = self
                .chain_pool
                .get_index(next_index)
                .ok_or(FilterZoneError::FailedToGetChainByIndex(next_index))?;

            return Ok(Some(new_chain.clone()));
        }

        Ok(None)
    }

    pub(crate) fn set_new_chain(&mut self, new_chain: &FilterChain) {
        if let Err(e) = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(new_chain.clone()))
        {
            nih_log!("failed to send NewChainCmd {e}");
        }

        self.current_chain = Some(new_chain.clone());
        if let Err(e) = self
            .ui_tx
            .send(UiCmd::Stf { data: new_chain.get_transfer_function(FC_MIN, FC_MAX, 20) })
        {
            nih_log!("failed to send Stf {e}");
        }
    }

    fn next_generation(&mut self) -> Result<FilterChain, FilterZoneError> {
        // 1. Sort chains by fitness and promote the best ones
        let promoted_ids = self.sort_and_promote_chains();

        // 2. Generate a filter pool from promoted chains
        let mut filter_pool = self.build_filter_pool(&promoted_ids);

        // 3. Add random filters to the pool
        self.add_random_filters(&mut filter_pool);

        // 4. Create new chains from the filter pool
        let num_new_chains = self.settings.chains_per_generation - promoted_ids.len();
        let mut new_chains = self.create_chains_by_crossover(&filter_pool, num_new_chains);

        // 5. Mutate filters in new chains
        self.mutate_chains(&mut new_chains);

        // 6. Build the new population: promoted chains + new chains
        self.assemble_new_population(&promoted_ids, new_chains)
    }

    /// Sort chains by fitness score and select the best ones for promotion
    fn sort_and_promote_chains(&self) -> Vec<Uuid> {
        let mut sorted_chains: Vec<_> = self
            .current_population_scores
            .iter()
            .map(|(id, scores)| {
                let diffs_for_id: Vec<Vec<FreqValue>> =
                    scores.iter().map(|(_, diff_spectrums)| diff_spectrums).cloned().collect();
                let avg_diff = get_avg_aux_spectrum(&diffs_for_id);
                let sum: f32 =
                    scores.iter().map(|(score, _)| score).sum::<f32>() / scores.len() as f32;
                (*id, sum, avg_diff)
            })
            .collect();
        sorted_chains.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());

        if let Some((id, score, diff)) = sorted_chains.first()
            && let Some(best_chain) = self.chain_pool.get(id)
        {
            let _ = self.ui_tx.send(UiCmd::BestChain {
                chain: best_chain.clone(),
                score: *score,
                diff: diff.clone(),
            });
        }

        let num_promoted = (self.settings.chains_per_generation as f32
            * self.settings.promotion_percentage)
            .round() as usize;
        let promoted_ids: Vec<Uuid> =
            sorted_chains.iter().take(num_promoted).map(|(id, _, _)| *id).collect();

        nih_log!(
            "Promoting {} chains out of {}",
            num_promoted,
            self.settings.chains_per_generation
        );

        promoted_ids
    }

    /// Build a filter pool from promoted chains
    fn build_filter_pool(&self, promoted_ids: &[Uuid]) -> Vec<FilterDesign> {
        let mut filter_pool: Vec<FilterDesign> = Vec::new();
        for chain_id in promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                for filter in &chain.filters {
                    filter_pool.push(*filter);
                }
            }
        }
        nih_log!("Filter pool has {} filters from promoted chains", filter_pool.len());
        filter_pool
    }

    /// Add random filters to the gene pool
    fn add_random_filters(&self, filter_pool: &mut Vec<FilterDesign>) {
        let num_random =
            (filter_pool.len() as f32 * self.settings.random_percentage).round() as usize;
        for _ in 0..num_random {
            filter_pool.push(FilterDesign::new_random(self.fs));
        }
        nih_log!("Added {} random filters, pool now has {} filters", num_random, filter_pool.len());
    }

    /// Create new chains through crossover from the filter pool
    fn create_chains_by_crossover(
        &self,
        filter_pool: &[FilterDesign],
        num_new_chains: usize,
    ) -> Vec<FilterChain> {
        let mut new_chains = Vec::new();
        let mut rng = rand::rng();

        for i in 0..num_new_chains {
            let mut new_filters = Vec::new();
            let mut attempts = 0;

            while new_filters.len() < self.settings.filters_per_chain
                && attempts < self.settings.max_attempts
            {
                if let Some(filter_design) = filter_pool.choose(&mut rng)
                    && is_filter_allowed(filter_design, &new_filters)
                {
                    new_filters.push(*filter_design);
                }
                attempts += 1;

                if attempts.is_power_of_two() && attempts > 16 {
                    nih_log!("{} attempts made", attempts);
                }
            }

            if new_filters.len() == self.settings.filters_per_chain {
                new_chains.push(FilterChain::new_from_filters(new_filters));
            } else {
                nih_log!(
                    "Failed to create chain {} after {} attempts",
                    i,
                    self.settings.max_attempts
                );
            }
        }
        nih_log!("Created {} new chains from crossover", new_chains.len());
        new_chains
    }

    /// Mutate filters in the new chains
    fn mutate_chains(&self, new_chains: &mut [FilterChain]) {
        for chain in new_chains {
            let mut mutated_filters = Vec::new();
            let mut attempts = 0;
            while mutated_filters.len() < self.settings.filters_per_chain
                && attempts < self.settings.max_attempts
            {
                let mutated_filter = chain.filters[mutated_filters.len()].create_mutation();
                if is_filter_allowed(&mutated_filter, &mutated_filters) {
                    mutated_filters.push(mutated_filter);
                }
                attempts += 1;
            }

            let new_filters = if mutated_filters.len() == self.settings.filters_per_chain {
                mutated_filters
            } else {
                nih_log!("failed to mutate filters");
                chain.filters.clone()
            };

            *chain = FilterChain::new_from_filters(new_filters);
        }
        nih_log!("Mutated all filters in new chains");
    }

    /// Assemble the new population from promoted and new chains
    fn assemble_new_population(
        &mut self,
        promoted_ids: &[Uuid],
        new_chains: Vec<FilterChain>,
    ) -> Result<FilterChain, FilterZoneError> {
        let mut new_population = IndexMap::new();

        // Add promoted chains
        for chain_id in promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                new_population.insert(*chain_id, chain.clone());
            } else {
                nih_log!("failed to find promoted chain in chain pool");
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
        nih_log!("time for generation is {}s", self.time_at_gen.elapsed().as_secs());
        self.time_at_gen = Instant::now();

        // Return the new first chain
        let (_, new_chain) =
            self.chain_pool.get_index(0).ok_or(FilterZoneError::FailedToGetChainByIndex(0))?;

        Ok(new_chain.clone())
    }

    pub(crate) fn chain_id_matches(&self, chain_id: Uuid) -> bool {
        self.current_chain.as_ref().map(|c| c.id) == Some(chain_id)
    }
}

#[derive(Debug, Clone)]
pub enum FilterZoneError {
    FailedToGetIndexOfChain(Uuid),
    FailedToGetChainByIndex(usize),
    FailedToSendAudioProcessorCmd(SendError<AudioProcessorCmd>),
    FailedToSendUiCmd(SendError<UiCmd>),
}

impl Display for FilterZoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FilterZoneError::FailedToGetIndexOfChain(uuid) => {
                write!(f, "get index of chain {uuid}")
            }
            FilterZoneError::FailedToGetChainByIndex(index) => {
                write!(f, "get chain by index {index}")
            }
            FilterZoneError::FailedToSendAudioProcessorCmd(e) => {
                write!(f, "send audio processor cmd {e}")
            }
            FilterZoneError::FailedToSendUiCmd(e) => {
                write!(f, "send ui cmd {e}")
            }
        }
    }
}

pub fn is_filter_allowed(new_design: &FilterDesign, existing_filter: &[FilterDesign]) -> bool {
    let (f1, f2) = new_design.get_f1_f2();

    for design in existing_filter {
        let (f1_ex, f2_ex) = design.get_f1_f2();
        if !(f2 < f1_ex || f1 > f2_ex) {
            return false;
        }
    }
    true
}
