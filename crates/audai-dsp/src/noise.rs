const OCTAVES: usize = 16;

#[derive(Debug, Clone, Copy)]
pub struct PinkNoiseGenerator {
    rows: [f32; OCTAVES],
    running_sum: f32,
    counter: u32,
    rng_state: u64,
    gain: f32,
}

impl Default for PinkNoiseGenerator {
    fn default() -> Self {
        Self::new(0xA0DA_1001_5EED_CAFE, 0.18)
    }
}

impl PinkNoiseGenerator {
    pub const fn new(seed: u64, gain: f32) -> Self {
        Self {
            rows: [0.0; OCTAVES],
            running_sum: 0.0,
            counter: 0,
            rng_state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
            gain,
        }
    }

    #[inline]
    fn next_white(rng_state: &mut u64) -> f32 {
        let mut x = *rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *rng_state = x;
        let norm = (x >> 40) as f32 / ((1u32 << 24) as f32);
        norm * 2.0 - 1.0
    }

    #[inline]
    pub fn next_sample(&mut self) -> f32 {
        let prev = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let diff = prev ^ self.counter;

        for (i, row) in self.rows.iter_mut().enumerate() {
            if (diff & (1 << i)) != 0 {
                self.running_sum -= *row;
                *row = Self::next_white(&mut self.rng_state);
                self.running_sum += *row;
            }
        }

        let white = Self::next_white(&mut self.rng_state);
        let pink = (self.running_sum + white) / (OCTAVES as f32 + 1.0);
        (pink * 3.0 * self.gain).clamp(-0.95, 0.95)
    }

    pub fn fill_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let s = self.next_sample();
            *l = s;
            *r = s;
        }
    }
}
