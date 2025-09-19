use filter_design::{FilterDesign, FilterType};
pub mod filter_design;
#[cfg(test)]
mod tests;
#[derive(Debug, Clone)]
pub struct Filter {
    design: FilterDesign,

    channel_taps: Vec<FilterTaps>,
}

impl Filter {
    pub fn new(
        q: f64,
        freq: f64,
        gain: f64,
        sample_rate: f64,
        filter_type: FilterType,
        channels: usize,
    ) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { channel_taps, design: FilterDesign::new(q, freq, gain, sample_rate, filter_type) }
    }

    /// Create a new filter that uses an existing `FilterDesign`.
    pub fn new_from_existing_design(filter_design: FilterDesign, channels: u32) -> Self {
        let mut channel_taps = Vec::new();
        for _ in 0..channels {
            channel_taps.push(FilterTaps::new());
        }

        Self { design: filter_design, channel_taps }
    }

    /// Suppply a sample to the filter on a given channel, will return the output value of the
    /// filter.
    pub fn supply_sample(&mut self, sample: f64, channel: usize) -> f64 {
        let taps = match self.channel_taps.get_mut(channel) {
            Some(taps) => taps,
            None => {
                let no_we_have = self.channel_taps.len();
                let no_we_need = channel + 1 - no_we_have;
                for _ in 0..no_we_need {
                    self.channel_taps.push(FilterTaps::new());
                }
                self.channel_taps.get_mut(channel).unwrap()
            }
        };

        let y0 = self.design.b0 * sample + self.design.b1 * taps.x1 + self.design.b2 * taps.x2
            - self.design.a1 * taps.y1
            - self.design.a2 * taps.y2;
        taps.x2 = taps.x1;
        taps.x1 = sample;

        taps.y2 = taps.y1;
        taps.y1 = y0;
        y0
    }

    pub fn design(&self) -> &FilterDesign {
        &self.design
    }

    /// Get the magnitude in dB of the frequency response at the requested frequency.
    pub fn get_response_at_f(&self, freq: f64) -> f64 {
        self.design.get_response_at_f(freq)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FilterTaps {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Default for FilterTaps {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterTaps {
    pub fn new() -> Self {
        Self { x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
}
