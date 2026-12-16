use crate::FreqValue;
use crate::biquad::FilterDesign;
use crate::chain::FilterChain;
use crate::optimizer::{MeasuredDiff, OptimizerConfig, OptimizerProgress, OptimizerUpdate};
use crate::spectrum::average_spectra;
use indexmap::IndexMap;
use rand::SeedableRng;
use rand::prelude::IndexedRandom;
use rand::rngs::StdRng;
use std::collections::HashMap;
use uuid::Uuid;

pub struct GeneticOptimizer {
    sample_rate: f32,
    config: OptimizerConfig,
    chain_pool: IndexMap<Uuid, FilterChain>,
    scores: HashMap<Uuid, Vec<(f32, Vec<FreqValue>)>>,
    current_index: usize,
    best_chain: Option<FilterChain>,
    fallback_chain: FilterChain,
    generation: usize,
    rng: StdRng,
}

impl GeneticOptimizer {
    pub fn new(sample_rate: f32, config: OptimizerConfig, seed: Option<u64>) -> Self {
        let rng = if let Some(s) = seed {
            StdRng::seed_from_u64(s)
        } else {
            let mut trng = rand::rng();
            StdRng::from_rng(&mut trng)
        };

        let mut opt = Self {
            sample_rate,
            config,
            chain_pool: IndexMap::new(),
            scores: HashMap::new(),
            current_index: 0,
            best_chain: None,
            fallback_chain: FilterChain::flat(),
            generation: 1,
            rng,
        };
        opt.generate_initial_population();
        opt
    }

    pub fn current_chain(&self) -> &FilterChain {
        self.chain_pool
            .get_index(self.current_index)
            .or_else(|| self.chain_pool.get_index(0))
            .map_or(&self.fallback_chain, |(_, c)| c)
    }

    pub const fn best_chain(&self) -> Option<&FilterChain> {
        self.best_chain.as_ref()
    }

    pub fn progress(&self) -> OptimizerProgress {
        let cur_id = self.current_chain().id;
        let measurements = self.scores.get(&cur_id).map_or(0, Vec::len);
        OptimizerProgress {
            generation: self.generation,
            candidate_index: self.current_index + 1,
            candidates_total: self.chain_pool.len(),
            measurements,
            measurements_needed: self.config.ga_scores_needed.max(1),
        }
    }

    pub fn supply_measurement(
        &mut self,
        measured: &MeasuredDiff,
        signal_rms: f32,
        chain_id: Uuid,
    ) -> OptimizerUpdate {
        let cur_id = self.current_chain().id;
        if chain_id != cur_id
            || signal_rms <= self.config.silence_rms_threshold
            || !measured.score.is_finite()
        {
            return OptimizerUpdate { next_chain: None, new_best: None, progress: self.progress() };
        }

        let entry = self.scores.entry(chain_id).or_default();
        entry.push((measured.score, measured.diff.clone()));

        if entry.len() < self.config.ga_scores_needed.max(1) {
            return OptimizerUpdate { next_chain: None, new_best: None, progress: self.progress() };
        }

        if self.current_index + 1 < self.chain_pool.len() {
            self.current_index += 1;
            let next = self.current_chain().clone();
            return OptimizerUpdate {
                next_chain: Some(next),
                new_best: None,
                progress: self.progress(),
            };
        }

        let (best_chain, best_score, best_diff, completed_gen) = self.evolve_generation();
        let next = self.current_chain().clone();
        OptimizerUpdate {
            next_chain: Some(next),
            new_best: Some((best_chain, best_score, best_diff, completed_gen)),
            progress: self.progress(),
        }
    }

    fn build_random_chain(&mut self) -> FilterChain {
        let target_len = self.config.filters_per_chain.max(1);
        let limit = self.config.ga_max_attempts.max(100);
        let mut filters = Vec::with_capacity(target_len);
        let mut attempts = 0;

        while filters.len() < target_len && attempts < limit {
            let design =
                FilterDesign::new_random(self.sample_rate, self.config.bounds, &mut self.rng);
            if design.is_allowed_in_set(&filters) {
                filters.push(design);
            }
            attempts += 1;
        }
        if filters.is_empty() {
            filters.push(FilterDesign::new_random(
                self.sample_rate,
                self.config.bounds,
                &mut self.rng,
            ));
        }
        FilterChain::new_from_filters(filters)
    }

    fn generate_initial_population(&mut self) {
        self.chain_pool.clear();
        self.scores.clear();
        self.current_index = 0;
        let pop_size = self.config.ga_chains_per_generation.max(1);
        while self.chain_pool.len() < pop_size {
            let chain = self.build_random_chain();
            self.chain_pool.insert(chain.id, chain);
        }
    }

    fn mutation_scale(&self) -> f32 {
        // Gentle annealing over generations so early generations explore broadly and later
        // generations fine-tune.
        (1.0 / (1.0 + 0.08 * (self.generation.saturating_sub(1)) as f32)).clamp(0.25, 1.0)
    }

    fn evolve_generation(&mut self) -> (FilterChain, f32, Vec<FreqValue>, usize) {
        let completed_gen = self.generation;
        let mut ranked: Vec<(Uuid, f32, Vec<FreqValue>)> = self
            .scores
            .iter()
            .filter(|(_, s)| !s.is_empty())
            .map(|(&id, s)| {
                let mean_score = s.iter().map(|(sc, _)| *sc).sum::<f32>() / s.len() as f32;
                let diffs: Vec<Vec<FreqValue>> = s.iter().map(|(_, d)| d.clone()).collect();
                (id, mean_score, average_spectra(&diffs))
            })
            .collect();
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));

        let (best_chain, best_score, best_diff) = ranked
            .first()
            .and_then(|(id, sc, diff)| {
                self.chain_pool.get(id).map(|c| (c.clone(), *sc, diff.clone()))
            })
            .unwrap_or_else(|| (self.current_chain().clone(), 0.0, Vec::new()));

        self.best_chain = Some(best_chain.clone());

        let pop_size = self.config.ga_chains_per_generation.max(1);
        let desired_promoted = (pop_size as f32
            * self.config.ga_promotion_percentage.clamp(0.0, 1.0))
        .round() as usize;
        let num_promoted = desired_promoted.clamp(1, ranked.len().max(1));

        let promoted_ids: Vec<Uuid> =
            ranked.iter().take(num_promoted).map(|(id, _, _)| *id).collect();

        let mut filter_pool: Vec<FilterDesign> = Vec::new();
        for id in &promoted_ids {
            if let Some(chain) = self.chain_pool.get(id) {
                filter_pool.extend_from_slice(&chain.filters);
            }
        }

        let num_random = (filter_pool.len() as f32
            * self.config.ga_random_percentage.clamp(0.0, 1.0))
        .round() as usize;
        for _ in 0..num_random {
            filter_pool.push(FilterDesign::new_random(
                self.sample_rate,
                self.config.bounds,
                &mut self.rng,
            ));
        }

        let num_new = pop_size.saturating_sub(promoted_ids.len());
        let scale = self.mutation_scale();
        let mut new_chains = Vec::with_capacity(num_new);

        for _ in 0..num_new {
            let mut filters = Vec::new();
            let mut attempts = 0;
            while filters.len() < self.config.filters_per_chain.max(1)
                && attempts < self.config.ga_max_attempts.max(100)
            {
                if let Some(cand) = filter_pool.choose(&mut self.rng) {
                    let mutated = cand.create_mutation(self.config.bounds, scale, &mut self.rng);
                    if mutated.is_allowed_in_set(&filters) {
                        filters.push(mutated);
                    }
                }
                attempts += 1;
            }
            if filters.len() == self.config.filters_per_chain.max(1) {
                new_chains.push(FilterChain::new_from_filters(filters));
            } else {
                new_chains.push(self.build_random_chain());
            }
        }

        let mut next_pop = IndexMap::with_capacity(pop_size);
        for id in &promoted_ids {
            if let Some(chain) = self.chain_pool.get(id) {
                next_pop.insert(*id, chain.clone());
            }
        }
        for chain in new_chains {
            next_pop.insert(chain.id, chain);
        }
        if next_pop.is_empty() {
            let fallback = self.build_random_chain();
            next_pop.insert(fallback.id, fallback);
        }

        self.chain_pool = next_pop;
        self.scores.clear();
        self.current_index = 0;
        self.generation += 1;

        (best_chain, best_score, best_diff, completed_gen)
    }
}
