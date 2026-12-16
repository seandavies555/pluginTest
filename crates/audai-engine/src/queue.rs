use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;

pub const AUDIO_QUEUE_CAPACITY: usize = 64;

#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub main: Vec<Vec<f32>>,
    pub main_samples: usize,
    pub aux: Vec<Vec<f32>>,
    pub aux_samples: usize,
    pub chain_id: Option<Uuid>,
}

impl AudioChunk {
    pub fn new(num_main_channels: usize, num_aux_channels: usize, max_block_size: usize) -> Self {
        let cap = max_block_size.max(1);
        Self {
            main: (0..num_main_channels).map(|_| vec![0.0; cap]).collect(),
            main_samples: 0,
            aux: (0..num_aux_channels).map(|_| vec![0.0; cap]).collect(),
            aux_samples: 0,
            chain_id: None,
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

// SAFETY: Single-producer (`AudioChunkProducer`) writes only `slots[head & mask]` while free and
// publishes via Release on `head`; single-consumer (`AudioChunkConsumer`) reads only
// `slots[tail & mask]` after Acquire on `head` and frees via Release on `tail`.
unsafe impl Send for RingInner {}
unsafe impl Sync for RingInner {}

pub struct AudioChunkProducer {
    inner: Arc<RingInner>,
}

pub struct AudioChunkConsumer {
    inner: Arc<RingInner>,
}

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
    pub fn try_push_with<F: FnOnce(&mut AudioChunk)>(&mut self, fill: F) -> bool {
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= self.inner.slots.len() {
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }

        let slot_idx = head & self.inner.mask;
        // SAFETY: Producer exclusively owns `slots[slot_idx]` until `head` advances.
        let slot = unsafe { &mut *self.inner.slots[slot_idx].get() };
        fill(slot);

        self.inner.head.store(head.wrapping_add(1), Ordering::Release);
        true
    }
}

impl AudioChunkConsumer {
    pub fn try_pop_with<F: FnOnce(&AudioChunk)>(&mut self, consume: F) -> bool {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        if tail == head {
            return false;
        }

        let slot_idx = tail & self.inner.mask;
        // SAFETY: Producer published `slots[slot_idx]` via Release on `head`.
        let slot = unsafe { &*self.inner.slots[slot_idx].get() };
        consume(slot);

        self.inner.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn take_dropped_count(&self) -> usize {
        self.inner.dropped.swap(0, Ordering::Relaxed)
    }
}
