use crate::args::Args;
use audai::rt_thread::filter_processor::FilterProcessor;
use nih_plug::prelude::{AuxiliaryBuffers, Buffer};
use rust_dsp::filter::chain::FilterChain;
use rust_dsp::filter::design::FilterDesign;
use std::mem;
use std::time::Instant;

/// Test state tracking
pub(crate) struct TestState {
    pub best_scores: Vec<f32>,
    pub best_chains: Vec<FilterChain>,
    pub target_filter_processor: FilterProcessor,
    pub audio_buffer: Buffer<'static>,
    #[allow(dead_code)] // Owns memory for audio_buffer
    pub audio_channel_storage: Vec<Box<[f32]>>,
    pub aux_buffer: AuxiliaryBuffers<'static>,
    #[allow(dead_code)] // Owns memory for aux_buffer
    pub aux_buffer_storage: Vec<Buffer<'static>>,
    pub aux_channel_storage: Vec<Box<[f32]>>,
    pub samples_processed: usize,
    pub minutes_elapsed: usize,
    pub test_start_time: Instant,
    pub minute_start_time: Instant,
}

impl TestState {
    pub(crate) fn new(args: &Args, target_designs: &[FilterDesign]) -> Self {
        let mut target_filter_processor =
            FilterProcessor::new(args.num_aux_channels, args.sample_rate);
        target_filter_processor
            .update_chain(FilterChain::new_from_filters(target_designs.to_vec()));

        // Create audio channel storage for main audio buffer
        let mut audio_channel_storage: Vec<Box<[f32]>> = (0..args.num_main_channels)
            .map(|_| vec![0.0; args.block_size].into_boxed_slice())
            .collect();

        let mut audio_buffer: Buffer<'static> = Buffer::default();
        unsafe {
            audio_buffer.set_slices(args.block_size, |output_slices| {
                output_slices.clear();
                for channel in &mut audio_channel_storage {
                    let slice: &mut [f32] = channel.as_mut();
                    // SAFETY: `slice` lives for the entire lifetime of `audio_channel_storage`
                    // and `audio_buffer` is declared before it in the struct, ensuring the
                    // buffer is dropped before the backing storage.
                    output_slices.push(mem::transmute::<&mut [f32], &'static mut [f32]>(slice));
                }
            });
        }

        // Create aux channel storage for auxiliary inputs
        let mut aux_channel_storage: Vec<Box<[f32]>> = (0..args.num_aux_channels)
            .map(|_| vec![0.0; args.block_size].into_boxed_slice())
            .collect();

        let mut aux_input_buffer: Buffer<'static> = Buffer::default();
        unsafe {
            aux_input_buffer.set_slices(args.block_size, |output_slices| {
                output_slices.clear();
                for channel in &mut aux_channel_storage {
                    let slice: &mut [f32] = channel.as_mut();
                    // SAFETY: `slice` lives for the entire lifetime of `aux_channel_storage`
                    output_slices.push(mem::transmute::<&mut [f32], &'static mut [f32]>(slice));
                }
            });
        }

        let mut aux_buffer_storage = vec![aux_input_buffer];

        let aux_buffer = unsafe {
            AuxiliaryBuffers {
                inputs: mem::transmute::<&mut [Buffer<'static>], &'static mut [Buffer<'static>]>(
                    aux_buffer_storage.as_mut_slice(),
                ),
                outputs: &mut [],
            }
        };

        Self {
            best_scores: Vec::new(),
            best_chains: Vec::new(),
            target_filter_processor,
            audio_buffer,
            audio_channel_storage,
            aux_buffer,
            aux_buffer_storage,
            aux_channel_storage,
            samples_processed: 0,
            minutes_elapsed: 0,
            test_start_time: Instant::now(),
            minute_start_time: Instant::now(),
        }
    }
}
