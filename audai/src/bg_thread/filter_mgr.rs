use crate::AudaiParams;
use crate::bg_thread::get_avg_aux_spectrum;
use crate::rt_thread::AudioProcessorCmd;
use crate::ui_thread::UiCmd;
use indexmap::IndexMap;
use nih_plug::nih_log;
use rand::prelude::*;
use rust_dsp::FreqValue;
use rust_dsp::filter::chain::FilterChain;
use rust_dsp::filter::design::{FC_MAX, FC_MIN, FilterDesign};
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::mpsc::SendError;
use std::sync::{Arc, mpsc};
use std::time::Instant;
use uuid::Uuid;

/// Configuration settings for the genetic algorithm filter zone
#[derive(Debug, Clone, Copy)]
pub struct FilterMgrSettings {
    pub chains_per_generation: usize,
    pub filters_per_chain: usize,
    pub scores_needed: usize,
    /// Minimum RMS signal amplitude (linear) required in both reference and mic buffers before a
    /// measurement is accepted (prevents scoring silence).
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
            score_threshold: 0.0001,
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
    best_chain: Option<FilterChain>,
    audio_processor_tx: mpsc::Sender<AudioProcessorCmd>,
    ui_tx: mpsc::Sender<UiCmd>,
    time_at_gen: Instant,
    settings: FilterMgrSettings,
    generation: usize,
}

impl From<&Arc<AudaiParams>> for FilterMgrSettings {
    fn from(value: &Arc<AudaiParams>) -> Self {
        Self {
            chains_per_generation: (value.chains_per_generation.value() as usize).max(1),
            filters_per_chain: (value.filters_per_chain.value() as usize).max(1),
            scores_needed: (value.scores_needed.value() as usize).max(1),
            score_threshold: value.score_threshold.value().max(0.0),
            promotion_percentage: value.promotion_percentage.value().clamp(0.0, 1.0),
            random_percentage: value.random_percentage.value().clamp(0.0, 1.0),
            max_attempts: (value.max_attempts.value() as usize).max(1),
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
            chain_pool: IndexMap::default(),
            current_chain: None,
            best_chain: None,
            current_population_scores: HashMap::default(),
            fs,
            audio_processor_tx,
            ui_tx,
            time_at_gen: Instant::now(),
            settings,
            generation: 1,
        };

        let _ = mgr.ui_tx.send(UiCmd::Reset);
        mgr.generate_initial_filters();

        if let Some((_, first_chain)) = mgr.chain_pool.get_index(0) {
            let first = first_chain.clone();
            mgr.set_new_chain(&first);
            mgr.send_progress(1, 0);
        }

        mgr
    }

    fn build_random_chain(&self) -> FilterChain {
        let mut chain_filters = Vec::with_capacity(self.settings.filters_per_chain);
        let mut attempts = 0;
        let limit = self.settings.max_attempts.max(100);
        while chain_filters.len() < self.settings.filters_per_chain && attempts < limit {
            let design = FilterDesign::new_random(self.fs);
            if design.is_allowed_in_set(&chain_filters) {
                chain_filters.push(design);
            }
            attempts += 1;
        }
        // Guarantee at least one filter even under extreme settings.
        if chain_filters.is_empty() {
            chain_filters.push(FilterDesign::new_random(self.fs));
        }
        FilterChain::new_from_filters(chain_filters)
    }

    pub(crate) fn generate_initial_filters(&mut self) {
        self.chain_pool = IndexMap::default();
        self.current_population_scores = HashMap::default();

        while self.chain_pool.len() < self.settings.chains_per_generation {
            let chain = self.build_random_chain();
            self.chain_pool.insert(chain.id, chain);
        }
    }

    /// Supply a fitness measurement for `chain_id`, gated by actual signal RMS rather than error
    /// magnitude so a converged flat room (`score -> 0`) is never rejected as silence.
    pub(crate) fn supply_filter_score(
        &mut self,
        score: f32,
        signal_rms: f32,
        chain_id: Uuid,
        diff_spectrum: Vec<FreqValue>,
    ) -> Result<Option<FilterChain>, FilterZoneError> {
        if !score.is_finite() {
            return Ok(None);
        }

        let current_chain_info = self.current_population_scores.entry(chain_id).or_default();

        // Gate on real signal RMS so silence isn't scored while near-zero error IS accepted.
        if signal_rms > self.settings.score_threshold {
            current_chain_info.push((score, diff_spectrum));
        }

        let score_count = current_chain_info.len();
        if score_count >= self.settings.scores_needed {
            let next_index = self
                .chain_pool
                .get_index_of(&chain_id)
                .ok_or(FilterZoneError::FailedToGetIndexOfChain(chain_id))?
                + 1;

            if next_index >= self.chain_pool.len() {
                return self.next_generation().map(Some);
            }
            let (_, new_chain) = self
                .chain_pool
                .get_index(next_index)
                .ok_or(FilterZoneError::FailedToGetChainByIndex(next_index))?;

            let new_chain = new_chain.clone();
            self.send_progress(next_index + 1, 0);
            return Ok(Some(new_chain));
        }

        if let Some(current_index) = self.chain_pool.get_index_of(&chain_id) {
            self.send_progress(current_index + 1, score_count);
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

    /// Apply the best chain found so far to the RT processor (used when evolution is paused so
    /// the listener hears the best correction rather than a random mid-test candidate).
    pub(crate) fn apply_best_chain_to_rt(&self) {
        if let Some(best) = &self.best_chain {
            if let Err(e) = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(best.clone()))
            {
                nih_log!("failed to send best chain on pause {e}");
            }
            let _ = self
                .ui_tx
                .send(UiCmd::Stf { data: best.get_transfer_function(FC_MIN, FC_MAX, 20) });
        }
    }

    /// Resume sending the active candidate chain to the RT processor after unpausing.
    pub(crate) fn resume_current_chain_to_rt(&self) {
        if let Some(current) = &self.current_chain {
            let _ = self.audio_processor_tx.send(AudioProcessorCmd::NewChain(current.clone()));
            let _ = self
                .ui_tx
                .send(UiCmd::Stf { data: current.get_transfer_function(FC_MIN, FC_MAX, 20) });
        }
    }

    fn next_generation(&mut self) -> Result<FilterChain, FilterZoneError> {
        // 1. Sort chains by fitness and promote the best ones (always promote at least 1).
        let promoted_ids = self.sort_and_promote_chains();

        // 2. Generate a filter pool from promoted chains.
        let mut filter_pool = self.build_filter_pool(&promoted_ids);

        // 3. Add random filters to the pool.
        self.add_random_filters(&mut filter_pool);

        // 4. Create new chains from the filter pool.
        let num_new_chains = self.settings.chains_per_generation.saturating_sub(promoted_ids.len());
        let mut new_chains = self.create_chains_by_crossover(&filter_pool, num_new_chains);

        // 5. Mutate filters in new chains.
        self.mutate_chains(&mut new_chains);

        // 6. Top up with random chains if crossover fell short so population never shrinks.
        while promoted_ids.len() + new_chains.len() < self.settings.chains_per_generation {
            new_chains.push(self.build_random_chain());
        }

        // 7. Build the new population: promoted chains + new chains.
        self.assemble_new_population(&promoted_ids, new_chains)
    }

    /// Sort chains by fitness score and select the best ones for promotion.
    fn sort_and_promote_chains(&mut self) -> Vec<Uuid> {
        let mut sorted_chains: Vec<_> = self
            .current_population_scores
            .iter()
            .filter(|(_, scores)| !scores.is_empty())
            .map(|(id, scores)| {
                let diffs_for_id: Vec<Vec<FreqValue>> =
                    scores.iter().map(|(_, diff_spectrums)| diff_spectrums).cloned().collect();
                let avg_diff = get_avg_aux_spectrum(&diffs_for_id);
                let mean_score: f32 =
                    scores.iter().map(|(score, _)| score).sum::<f32>() / scores.len() as f32;
                (*id, mean_score, avg_diff)
            })
            .collect();

        // NaN-safe ordering (cannot panic).
        sorted_chains.sort_by(|a, b| a.1.total_cmp(&b.1));

        if let Some((id, score, diff)) = sorted_chains.first()
            && let Some(best_chain) = self.chain_pool.get(id)
        {
            self.best_chain = Some(best_chain.clone());
            let _ = self.ui_tx.send(UiCmd::BestChain {
                chain: best_chain.clone(),
                score: *score,
                diff: diff.clone(),
                generation: self.generation,
            });
        }

        let desired = (self.settings.chains_per_generation as f32
            * self.settings.promotion_percentage)
            .round() as usize;
        let num_promoted = desired.clamp(1, sorted_chains.len().max(1));

        let promoted_ids: Vec<Uuid> =
            sorted_chains.iter().take(num_promoted).map(|(id, _, _)| *id).collect();

        nih_log!(
            "Promoting {} chains out of {}",
            promoted_ids.len(),
            self.settings.chains_per_generation
        );

        promoted_ids
    }

    /// Build a filter pool from promoted chains.
    fn build_filter_pool(&self, promoted_ids: &[Uuid]) -> Vec<FilterDesign> {
        let mut filter_pool: Vec<FilterDesign> = Vec::new();
        for chain_id in promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                for filter in &chain.filters {
                    filter_pool.push(*filter);
                }
            }
        }
        filter_pool
    }

    /// Add random filters to the gene pool.
    fn add_random_filters(&self, filter_pool: &mut Vec<FilterDesign>) {
        let num_random =
            (filter_pool.len() as f32 * self.settings.random_percentage).round() as usize;
        for _ in 0..num_random {
            filter_pool.push(FilterDesign::new_random(self.fs));
        }
    }

    /// Create new chains through crossover from the filter pool.
    fn create_chains_by_crossover(
        &self,
        filter_pool: &[FilterDesign],
        num_new_chains: usize,
    ) -> Vec<FilterChain> {
        let mut new_chains = Vec::with_capacity(num_new_chains);
        if filter_pool.is_empty() {
            return new_chains;
        }
        let mut rng = rand::rng();

        for i in 0..num_new_chains {
            let mut new_filters = Vec::new();
            let mut attempts = 0;

            while new_filters.len() < self.settings.filters_per_chain
                && attempts < self.settings.max_attempts
            {
                if let Some(filter_design) = filter_pool.choose(&mut rng)
                    && filter_design.is_allowed_in_set(&new_filters)
                {
                    new_filters.push(*filter_design);
                }
                attempts += 1;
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
        new_chains
    }

    /// Mutate filters in the new chains.
    fn mutate_chains(&self, new_chains: &mut [FilterChain]) {
        for chain in new_chains {
            let mut mutated_filters = Vec::new();
            let mut attempts = 0;
            while mutated_filters.len() < chain.filters.len()
                && attempts < self.settings.max_attempts
            {
                let mutated_filter = chain.filters[mutated_filters.len()].create_mutation();
                if mutated_filter.is_allowed_in_set(&mutated_filters) {
                    mutated_filters.push(mutated_filter);
                }
                attempts += 1;
            }

            let new_filters = if mutated_filters.len() == chain.filters.len() {
                mutated_filters
            } else {
                chain.filters.clone()
            };

            *chain = FilterChain::new_from_filters(new_filters);
        }
    }

    /// Assemble the new population from promoted and new chains.
    fn assemble_new_population(
        &mut self,
        promoted_ids: &[Uuid],
        new_chains: Vec<FilterChain>,
    ) -> Result<FilterChain, FilterZoneError> {
        let mut new_population = IndexMap::new();

        for chain_id in promoted_ids {
            if let Some(chain) = self.chain_pool.get(chain_id) {
                new_population.insert(*chain_id, chain.clone());
            }
        }

        for chain in new_chains {
            new_population.insert(chain.id, chain);
        }

        if new_population.is_empty() {
            let fallback = self.build_random_chain();
            new_population.insert(fallback.id, fallback);
        }

        self.chain_pool = new_population;
        self.current_population_scores.clear();
        self.generation += 1;

        nih_log!(
            "New generation {} ready with {} chains ({}s)",
            self.generation,
            self.chain_pool.len(),
            self.time_at_gen.elapsed().as_secs()
        );
        self.time_at_gen = Instant::now();

        self.send_progress(1, 0);

        let (_, new_chain) =
            self.chain_pool.get_index(0).ok_or(FilterZoneError::FailedToGetChainByIndex(0))?;

        Ok(new_chain.clone())
    }

    fn send_progress(&self, chain_index: usize, score_count: usize) {
        let _ = self.ui_tx.send(UiCmd::Progress {
            generation: self.generation,
            chain_index,
            chains_per_generation: self.chain_pool.len(),
            score_count,
            scores_needed: self.settings.scores_needed,
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_perfect_zero_score_when_signal_is_present() {
        let (rt_tx, _rt_rx) = mpsc::channel();
        let (ui_tx, _ui_rx) = mpsc::channel();
        let settings = FilterMgrSettings {
            chains_per_generation: 2,
            filters_per_chain: 2,
            scores_needed: 1,
            score_threshold: 0.0001,
            promotion_percentage: 0.0, // Edge case: 0% promotion must not empty population!
            random_percentage: 0.0,
            max_attempts: 100,
        };

        let mut mgr = FilterMgr::new(48000.0, rt_tx, ui_tx, settings);
        let first_id = mgr.current_chain.as_ref().unwrap().id;
        let diff = vec![FreqValue { freq: 1000.0, magnitude: 0.0 }];

        // Silence (rms = 0.0) should be ignored.
        let res = mgr.supply_filter_score(0.0, 0.0, first_id, diff.clone()).unwrap();
        assert!(res.is_none());

        // Loud signal with perfect 0.0 error MUST be accepted and advance to chain 2!
        let next = mgr.supply_filter_score(0.0, 0.25, first_id, diff.clone()).unwrap();
        assert!(next.is_some());
        let second = next.unwrap();
        mgr.set_new_chain(&second);

        // Advancing past chain 2 with promotion_percentage == 0.0 must still produce generation 2!
        let gen2 = mgr.supply_filter_score(0.0, 0.25, second.id, diff).unwrap();
        assert!(gen2.is_some());
        assert_eq!(mgr.generation, 2);
        assert_eq!(mgr.chain_pool.len(), 2);
    }
}
