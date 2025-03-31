use num::{Complex, complex::ComplexFloat};

use crate::TWO_PI;
#[derive(Debug)]
pub struct FilterDesign {
    pub q: f64,
    pub freq: f64,
    pub sample_rate: f64,
    pub gain: f64,
    pub filter_type: FilterType,
    pub a0: f64,
    pub a1: f64,
    pub a2: f64,
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
}

#[derive(Debug)]
pub enum FilterType {
    Bell,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl FilterDesign {
    pub fn get_response_at_f(&self, freq: f64) -> f64 {
        let normalised_freq = freq / self.sample_rate;

        let poles = self.a0 * Complex::new(0.0, 0.0 * normalised_freq * TWO_PI).exp()
            + self.a1 * Complex::new(0.0, -1.0 * normalised_freq * TWO_PI).exp()
            + self.a2 * Complex::new(0.0, -2.0 * normalised_freq * TWO_PI).exp();

        let zeros = self.b0 * Complex::new(0.0, 0.0 * normalised_freq * TWO_PI).exp()
            + self.b1 * Complex::new(0.0, -1.0 * normalised_freq * TWO_PI).exp()
            + self.b2 * Complex::new(0.0, -2.0 * normalised_freq * TWO_PI).exp();

        let res = zeros.fdiv(poles);
        20.0 * f64::log10(res.abs())
    }
}

impl FilterDesign {
    pub fn new(q: f64, freq: f64, gain: f64, sample_rate: f64, filter_type: FilterType) -> Self {
        let a: f64 = f64::powf(10.0, gain / 40.0);
        let omega: f64 = (TWO_PI * freq) / sample_rate;
        let tsin: f64 = f64::sin(omega);
        let tcos: f64 = f64::cos(omega);

        let alpha: f64 = tsin / (q * 2.0);

        // https://www.w3.org/TR/audio-eq-cookbook/
        let (a0, a1, a2, b0, b1, b2) = match filter_type {
            FilterType::Bell => {
                let a0: f64 = 1.0 + alpha / a;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha / a;

                let b0 = 1.0 + alpha * a;
                let b1 = -2.0 * tcos;
                let b2 = 1.0 - alpha * a;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::LowShelf => {
                let b0 = a * ((a + 1.0) - (a - 1.0) * tcos + 2.0 * alpha * a.sqrt());
                let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) - (a - 1.0) * tcos - 2.0 * alpha * a.sqrt());
                let a0 = (a + 1.0) + (a - 1.0) * tcos + 2.0 * alpha * a.sqrt();
                let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * tcos);
                let a2 = (a + 1.0) + (a - 1.0) * tcos - 2.0 * alpha * a.sqrt();

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::HighShelf => {
                let b0 = a * ((a + 1.0) + (a - 1.0) * tcos + 2.0 * alpha * a.sqrt());
                let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * tcos);
                let b2 = a * ((a + 1.0) + (a - 1.0) * tcos - 2.0 * alpha * a.sqrt());
                let a0 = (a + 1.0) - (a - 1.0) * tcos + 2.0 * alpha * a.sqrt();
                let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * tcos);
                let a2 = (a + 1.0) - (a - 1.0) * tcos - 2.0 * alpha * a.sqrt();

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::LowPass => {
                let b0 = 0.5 * (1.0 - tcos);
                let b1 = 1.0 - tcos;
                let b2 = 0.5 * (1.0 - tcos);
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha;

                (a0, a1, a2, b0, b1, b2)
            }
            FilterType::HighPass => {
                let b0 = 0.5 * (1.0 + tcos);
                let b1 = -(1.0 + tcos);
                let b2 = 0.5 * (1.0 + tcos);
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * tcos;
                let a2 = 1.0 - alpha;

                (a0, a1, a2, b0, b1, b2)
            }
        };

        Self {
            q,
            freq,
            sample_rate,
            gain,
            filter_type,
            a0: 1.0, // We normalise coefficients to have a0 as 1 for unity gain.
            a1: a1 / a0,
            a2: a2 / a0,
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
        }
    }
}
