pub mod filter_processor;

use crate::AudaiParams;
use crate::audio_queue::{AUDIO_QUEUE_CAPACITY, AudioChunkProducer, audio_chunk_queue};
use crate::bg_thread::BGProcessor;
use crate::ui_thread::UiCmd;
use filter_processor::FilterProcessor;
use nih_plug::prelude::*;
use rust_dsp::filter::chain::FilterChain;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

#[derive(Clone)]
pub enum AudioProcessorCmd {
    NewChain(FilterChain),
}

pub struct RTProcessor {
    bg_handle: Option<JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
    rx: mpsc::Receiver<AudioProcessorCmd>,
    bg_tx: AudioChunkProducer,
    filter_processor: FilterProcessor,
    counter: usize,
}

impl RTProcessor {
    pub(crate) fn new(
        audio_io_layout: AudioIOLayout,
        buffer_config: BufferConfig,
        ui_tx: mpsc::Sender<UiCmd>,
        params: Arc<AudaiParams>,
        settings_changed: Arc<AtomicBool>,
    ) -> Self {
        let total_aux_channels: usize =
            audio_io_layout.aux_input_ports.iter().map(|c| c.get() as usize).sum::<usize>().max(1);

        let num_channels = audio_io_layout.main_output_channels.map_or(2, |c| c.get() as usize);
        let max_block_size = (buffer_config.max_buffer_size as usize).max(1);

        let (audio_processor_tx, audio_processor_rx) = mpsc::channel();
        let (recycle_tx, recycle_rx) = mpsc::channel();
        let (bg_tx, bg_rx) = audio_chunk_queue(
            AUDIO_QUEUE_CAPACITY,
            num_channels,
            total_aux_channels,
            max_block_size,
        );

        let shutdown = Arc::new(AtomicBool::new(false));
        let bg_shutdown = shutdown.clone();

        let handle = thread::spawn(move || {
            let mut bg = BGProcessor::new(
                total_aux_channels,
                buffer_config.sample_rate,
                audio_processor_tx,
                ui_tx,
                params,
                bg_rx,
                settings_changed,
                bg_shutdown,
                Some(recycle_rx),
            );
            bg.main();
        });

        Self {
            bg_handle: Some(handle),
            shutdown,
            rx: audio_processor_rx,
            bg_tx,
            filter_processor: FilterProcessor::new_with_recycler(
                num_channels,
                buffer_config.sample_rate,
                Some(recycle_tx),
            ),
            counter: 0,
        }
    }

    pub fn new_no_thread(
        rx: mpsc::Receiver<AudioProcessorCmd>,
        bg_tx: AudioChunkProducer,
        filter_processor: FilterProcessor,
        counter: usize,
    ) -> Self {
        Self {
            bg_handle: None,
            shutdown: Arc::new(AtomicBool::new(false)),
            rx,
            bg_tx,
            filter_processor,
            counter,
        }
    }

    /// Supply audio to the audio processor (real-time safe, lock-free, allocation-free).
    pub fn supply_audio(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        self.send_audio_to_bg(audio, aux_inputs);
        self.apply_current_filters_to_audio(audio);

        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                AudioProcessorCmd::NewChain(filter_chain) => {
                    self.handle_new_chain(filter_chain);
                }
            }
        }
    }

    pub(crate) fn handle_new_chain(&mut self, new_chain: FilterChain) {
        self.filter_processor.update_chain(new_chain);
    }

    pub(crate) fn apply_current_filters_to_audio(&mut self, audio: &mut Buffer) {
        self.filter_processor.apply_to_audio(audio);
    }

    pub fn send_audio_to_bg(&mut self, audio: &mut Buffer, aux_inputs: &mut AuxiliaryBuffers) {
        self.counter = self.counter.wrapping_add(1);
        let counter = self.counter;
        let chain_id = self.filter_processor.chain_id();
        let main_slices = audio.as_slice_immutable();

        self.bg_tx.try_push_with(|chunk| {
            chunk.counter = counter;
            chunk.chain_id = chain_id;

            let mut main_samples = audio.samples();
            for (ch_idx, src) in main_slices.iter().enumerate() {
                if let Some(dst) = chunk.audio.get_mut(ch_idx) {
                    let count = src.len().min(dst.len());
                    dst[..count].copy_from_slice(&src[..count]);
                    main_samples = main_samples.min(count);
                }
            }
            chunk.audio_samples = main_samples;

            let mut aux_dst_idx = 0;
            let mut aux_samples = main_samples;
            for aux_bus in aux_inputs.inputs.iter() {
                for src in aux_bus.as_slice_immutable() {
                    if let Some(dst) = chunk.aux_inputs.get_mut(aux_dst_idx) {
                        let count = src.len().min(dst.len());
                        dst[..count].copy_from_slice(&src[..count]);
                        aux_samples = aux_samples.min(count);
                    }
                    aux_dst_idx += 1;
                }
            }
            chunk.aux_samples = if aux_dst_idx > 0 { aux_samples } else { 0 };
        });
    }
}

impl Drop for RTProcessor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(handle) = self.bg_handle.take() {
            let _ = handle.join();
        }
    }
}
