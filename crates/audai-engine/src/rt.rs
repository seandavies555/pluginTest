use crate::bg::BgWorker;
use crate::config::MAX_FILTERS_PER_CHAIN;
use crate::hardware::HardwareEqSink;
use crate::queue::{AUDIO_QUEUE_CAPACITY, AudioChunkProducer, audio_chunk_queue};
use crate::state::{EngineCommand, EngineShared};
use audai_dsp::chain::{FilterChainTaps, StereoFilterChain};
use std::mem;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use uuid::Uuid;

const CROSSFADE_MS: f32 = 30.0;

pub struct StereoFilterProcessor {
    active_taps: Vec<FilterChainTaps>,
    active_chain: Option<StereoFilterChain>,
    fading_taps: Vec<FilterChainTaps>,
    fading_chain: Option<StereoFilterChain>,
    crossfade_total_samples: usize,
    crossfade_pos: usize,
    recycle_tx: Option<mpsc::Sender<StereoFilterChain>>,
}

impl StereoFilterProcessor {
    pub fn new(
        num_channels: usize,
        sample_rate: f32,
        recycle_tx: Option<mpsc::Sender<StereoFilterChain>>,
    ) -> Self {
        let crossfade_total_samples =
            ((sample_rate * CROSSFADE_MS / 1000.0).round() as usize).max(1);
        let active_taps =
            (0..num_channels).map(|_| FilterChainTaps::new(MAX_FILTERS_PER_CHAIN)).collect();
        let fading_taps =
            (0..num_channels).map(|_| FilterChainTaps::new(MAX_FILTERS_PER_CHAIN)).collect();

        Self {
            active_taps,
            active_chain: None,
            fading_taps,
            fading_chain: None,
            crossfade_total_samples,
            crossfade_pos: crossfade_total_samples,
            recycle_tx,
        }
    }

    fn recycle(&self, chain: StereoFilterChain) {
        if let Some(tx) = &self.recycle_tx {
            let _ = tx.send(chain);
        }
    }

    pub fn update_chain(&mut self, new_chain: StereoFilterChain) {
        if let Some(old_fading) = self.fading_chain.take() {
            self.recycle(old_fading);
        }

        if let Some(prev_active) = self.active_chain.take() {
            self.fading_chain = Some(prev_active);
            mem::swap(&mut self.active_taps, &mut self.fading_taps);
            for taps in &mut self.active_taps {
                taps.reset();
            }
            self.crossfade_pos = 0;
        } else {
            for taps in &mut self.active_taps {
                taps.reset();
            }
            self.crossfade_pos = self.crossfade_total_samples;
        }

        self.active_chain = Some(new_chain);
    }

    pub fn process(&mut self, channels: &mut [&mut [f32]]) {
        let Some(active_chain) = self.active_chain.as_ref() else {
            return;
        };

        let ch_count = channels.len().min(self.active_taps.len());
        let num_samples = channels.first().map_or(0, |c| c.len());

        if let Some(fading_chain) = self.fading_chain.as_ref()
            && self.crossfade_pos < self.crossfade_total_samples
        {
            let total_f = self.crossfade_total_samples as f32;

            for (ch_idx, channel) in channels.iter_mut().take(ch_count).enumerate() {
                let active_f = active_chain.for_channel(ch_idx).filters.as_slice();
                let active_slice = &active_f[..active_f.len().min(MAX_FILTERS_PER_CHAIN)];
                let fading_f = fading_chain.for_channel(ch_idx).filters.as_slice();
                let fading_slice = &fading_f[..fading_f.len().min(MAX_FILTERS_PER_CHAIN)];

                let mut pos = self.crossfade_pos;
                for sample in channel.iter_mut().take(num_samples) {
                    let input = *sample;
                    let new_out = self.active_taps[ch_idx].process_sample(input, active_slice);
                    if pos < self.crossfade_total_samples {
                        let old_out = self.fading_taps[ch_idx].process_sample(input, fading_slice);
                        let alpha = pos as f32 / total_f;
                        *sample = old_out * (1.0 - alpha) + new_out * alpha;
                        pos += 1;
                    } else {
                        *sample = new_out;
                    }
                }
            }

            self.crossfade_pos =
                (self.crossfade_pos + num_samples).min(self.crossfade_total_samples);
            if self.crossfade_pos >= self.crossfade_total_samples
                && let Some(done_chain) = self.fading_chain.take()
            {
                self.recycle(done_chain);
            }
        } else {
            for (ch_idx, channel) in channels.iter_mut().take(ch_count).enumerate() {
                let active_f = active_chain.for_channel(ch_idx).filters.as_slice();
                let active_slice = &active_f[..active_f.len().min(MAX_FILTERS_PER_CHAIN)];
                self.active_taps[ch_idx].process_slice(channel, active_slice);
            }
        }
    }

    pub fn chain_id(&self) -> Option<Uuid> {
        self.active_chain.as_ref().map(|c| c.id)
    }
}

pub struct RtEngine {
    shared: Arc<EngineShared>,
    bg_handle: Option<JoinHandle<()>>,
    chain_rx: mpsc::Receiver<StereoFilterChain>,
    audio_tx: AudioChunkProducer,
    filter_processor: StereoFilterProcessor,
}

pub struct HeadlessOptions {
    pub initial_chain: Option<StereoFilterChain>,
    pub seed: Option<u64>,
    pub hardware_sink: Option<Box<dyn HardwareEqSink>>,
}

impl RtEngine {
    pub fn spawn(
        sample_rate: f32,
        num_main_channels: usize,
        num_aux_channels: usize,
        max_block_size: usize,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
    ) -> Self {
        Self::spawn_with_hardware(
            sample_rate,
            num_main_channels,
            num_aux_channels,
            max_block_size,
            shared,
            initial_chain,
            None,
        )
    }

    pub fn spawn_with_hardware(
        sample_rate: f32,
        num_main_channels: usize,
        num_aux_channels: usize,
        max_block_size: usize,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
        hardware_sink: Option<Box<dyn HardwareEqSink>>,
    ) -> Self {
        shared.reset_shutdown();
        let main_ch = num_main_channels.max(1);
        let aux_ch = num_aux_channels.max(1);

        let (chain_tx, chain_rx) = mpsc::channel();
        let (recycle_tx, recycle_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (audio_tx, audio_rx) =
            audio_chunk_queue(AUDIO_QUEUE_CAPACITY, main_ch, aux_ch, max_block_size);

        shared.attach_command_sender(cmd_tx);

        let bg_shared = shared.clone();
        let handle = thread::spawn(move || {
            let mut worker = BgWorker::new(
                sample_rate,
                main_ch,
                aux_ch,
                bg_shared,
                audio_rx,
                chain_tx,
                cmd_rx,
                Some(recycle_rx),
                initial_chain,
                None,
                hardware_sink,
            );
            worker.run_loop();
        });

        Self {
            shared,
            bg_handle: Some(handle),
            chain_rx,
            audio_tx,
            filter_processor: StereoFilterProcessor::new(main_ch, sample_rate, Some(recycle_tx)),
        }
    }

    pub fn new_headless(
        sample_rate: f32,
        num_main_channels: usize,
        num_aux_channels: usize,
        max_block_size: usize,
        shared: Arc<EngineShared>,
        initial_chain: Option<StereoFilterChain>,
        seed: Option<u64>,
    ) -> (Self, BgWorker) {
        Self::new_headless_with_options(
            sample_rate,
            num_main_channels,
            num_aux_channels,
            max_block_size,
            shared,
            HeadlessOptions { initial_chain, seed, hardware_sink: None },
        )
    }

    pub fn new_headless_with_options(
        sample_rate: f32,
        num_main_channels: usize,
        num_aux_channels: usize,
        max_block_size: usize,
        shared: Arc<EngineShared>,
        options: HeadlessOptions,
    ) -> (Self, BgWorker) {
        shared.reset_shutdown();
        let main_ch = num_main_channels.max(1);
        let aux_ch = num_aux_channels.max(1);

        let (chain_tx, chain_rx) = mpsc::channel();
        let (recycle_tx, recycle_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();
        let (audio_tx, audio_rx) =
            audio_chunk_queue(AUDIO_QUEUE_CAPACITY, main_ch, aux_ch, max_block_size);

        shared.attach_command_sender(cmd_tx);

        let worker = BgWorker::new(
            sample_rate,
            main_ch,
            aux_ch,
            shared.clone(),
            audio_rx,
            chain_tx,
            cmd_rx,
            Some(recycle_rx),
            options.initial_chain,
            options.seed,
            options.hardware_sink,
        );

        let rt = Self {
            shared,
            bg_handle: None,
            chain_rx,
            audio_tx,
            filter_processor: StereoFilterProcessor::new(main_ch, sample_rate, Some(recycle_tx)),
        };

        (rt, worker)
    }

    pub fn process(&mut self, main_io: &mut [&mut [f32]], aux_in: &[&[f32]]) {
        while let Ok(new_chain) = self.chain_rx.try_recv() {
            self.filter_processor.update_chain(new_chain);
        }

        if self.shared.is_bypassed() {
            return;
        }

        let chain_id = self.filter_processor.chain_id();
        self.audio_tx.try_push_with(|chunk| {
            chunk.chain_id = chain_id;

            let mut main_samples = main_io.first().map_or(0, |c| c.len());
            for (ch_idx, src) in main_io.iter().enumerate() {
                if let Some(dst) = chunk.main.get_mut(ch_idx) {
                    let count = src.len().min(dst.len());
                    dst[..count].copy_from_slice(&src[..count]);
                    main_samples = main_samples.min(count);
                }
            }
            chunk.main_samples = main_samples;

            let mut aux_samples = main_samples;
            let mut copied_aux = 0;
            for (ch_idx, src) in aux_in.iter().enumerate() {
                if let Some(dst) = chunk.aux.get_mut(ch_idx) {
                    let count = src.len().min(dst.len());
                    dst[..count].copy_from_slice(&src[..count]);
                    aux_samples = aux_samples.min(count);
                    copied_aux += 1;
                }
            }
            chunk.aux_samples = if copied_aux > 0 { aux_samples } else { 0 };
        });

        if !self.shared.is_external_eq() {
            self.filter_processor.process(main_io);
        }
    }
}

impl Drop for RtEngine {
    fn drop(&mut self) {
        self.shared.request_shutdown();
        if let Some(handle) = self.bg_handle.take() {
            let _ = handle.join();
        }
    }
}
