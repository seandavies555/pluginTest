use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

/// Number of pre-allocated audio chunks in the lock-free RT -> BG ring buffer.
///
/// Must be a power of two. 64 chunks at 256 samples / 48 kHz holds ~340 ms of audio,
/// ensuring the BG thread never drops buffers even while computing a 131k-point FFT.
pub const AUDIO_QUEUE_CAPACITY: usize = 64;

#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub audio: Vec<Vec<f32>>,
    pub audio_samples: usize,
    pub aux_inputs: Vec<Vec<f32>>,
    pub aux_samples: usize,
    pub chain_id: Option<Uuid>,
    pub counter: usize,
}

impl AudioChunk {
    pub fn new(num_main_channels: usize, num_aux_channels: usize, max_block_size: usize) -> Self {
        let cap = max_block_size.max(1);
        Self {
            audio: (0..num_main_channels).map(|_| vec![0.0; cap]).collect(),
            audio_samples: 0,
            aux_inputs: (0..num_aux_channels).map(|_| vec![0.0; cap]).collect(),
            aux_samples: 0,
            chain_id: None,
            counter: 0,
        }
    }
}

struct RingInner {
    slots: Box<[UnsafeCell<AudioChunk>]>,
    mask: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicUsize,
}

// SAFETY: Single-producer single-consumer discipline is enforced by splitting into
// `AudioChunkProducer` (only accesses `slots[head & mask]` while slot is free) and
// `AudioChunkConsumer` (only accesses `slots[tail & mask]` while slot is published),
// synchronized via Release/Acquire ordering on `head` and `tail`.
unsafe impl Send for RingInner {}
unsafe impl Sync for RingInner {}

pub struct AudioChunkProducer {
    inner: Arc<RingInner>,
}

pub struct AudioChunkConsumer {
    inner: Arc<RingInner>,
}

/// Create a lock-free, zero-RT-allocation SPSC queue of pre-allocated `AudioChunk` slots.
pub fn audio_chunk_queue(
    capacity: usize,
    num_main_channels: usize,
    num_aux_channels: usize,
    max_block_size: usize,
) -> (AudioChunkProducer, AudioChunkConsumer) {
    let cap = capacity.next_power_of_two().max(2);
    let slots = (0..cap)
        .map(|_| {
            UnsafeCell::new(AudioChunk::new(num_main_channels, num_aux_channels, max_block_size))
        })
        .collect::<Vec<_>>()
        .into_boxed_slice();

    let inner = Arc::new(RingInner {
        slots,
        mask: cap - 1,
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
        dropped: AtomicUsize::new(0),
    });

    (AudioChunkProducer { inner: inner.clone() }, AudioChunkConsumer { inner })
}

impl AudioChunkProducer {
    /// Try to write one audio chunk into the next free slot without blocking or allocating.
    /// Returns `true` if the chunk was enqueued, or `false` if the ring was full.
    pub fn try_push_with<F: FnOnce(&mut AudioChunk)>(&mut self, fill: F) -> bool {
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= self.inner.slots.len() {
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }

        let slot_idx = head & self.inner.mask;
        // SAFETY: Only the producer touches `slots[slot_idx]` while `head - tail < len`.
        let slot = unsafe { &mut *self.inner.slots[slot_idx].get() };
        fill(slot);

        self.inner.head.store(head.wrapping_add(1), Ordering::Release);
        true
    }
}

impl AudioChunkConsumer {
    /// Try to consume the oldest queued audio chunk without blocking.
    /// Returns `true` if a chunk was visited, or `false` if the queue is empty.
    pub fn try_pop_with<F: FnOnce(&AudioChunk)>(&mut self, consume: F) -> bool {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        if tail == head {
            return false;
        }

        let slot_idx = tail & self.inner.mask;
        // SAFETY: Producer has released `slots[slot_idx]` via `head.store(..., Release)` and
        // will not reuse it until `tail` advances past it.
        let slot = unsafe { &*self.inner.slots[slot_idx].get() };
        consume(slot);

        self.inner.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn take_dropped_count(&self) -> usize {
        self.inner.dropped.swap(0, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_fifo_order_without_dropping() {
        let (mut prod, mut cons) = audio_chunk_queue(8, 2, 1, 16);

        for i in 0..8 {
            let pushed = prod.try_push_with(|chunk| {
                chunk.counter = i + 1;
                chunk.audio_samples = 4;
                chunk.audio[0][0] = i as f32;
            });
            assert!(pushed);
        }

        // Queue is now full; 9th push should report dropped.
        assert!(!prod.try_push_with(|_| {}));
        assert_eq!(cons.take_dropped_count(), 1);

        // Drain all 8 chunks in exact FIFO order.
        for i in 0..8 {
            let mut seen = None;
            assert!(cons.try_pop_with(|chunk| {
                seen = Some((chunk.counter, chunk.audio[0][0]));
            }));
            assert_eq!(seen, Some((i + 1, i as f32)));
        }

        assert!(!cons.try_pop_with(|_| {}));
    }
}
