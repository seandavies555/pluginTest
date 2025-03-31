use fundsp::hacker::BiquadCoefs;
use rand::Rng;
use uuid::Uuid;
const TWO_PI: f64 = 2.0 * std::f64::consts::PI;
const FC_MAX: u32 = 30000;
const FC_MIN: u32 = 10;

const GAIN_MAX: i32 = 15;
const GAIN_MIN: i32 = -15;

const Q_MAX: f32 = 5.0;
const Q_MIN: f32 = 0.5;

#[derive(Debug, Default, Clone, Copy)]
#[allow(dead_code)]
pub struct ParametricFilter {
    pub id: Uuid,
    pub gain_cb: i32,
    pub q: f32,
    pub fc: u32,
}
impl ParametricFilter {
    pub fn new_random() -> Self {
        let mut rng = rand::thread_rng();

        Self {
            id: Uuid::new_v4(),
            gain_cb: rng.gen_range(GAIN_MIN..=GAIN_MAX),
            q: rng.gen_range(Q_MIN..=Q_MAX),
            fc: rng.gen_range(FC_MIN..=FC_MAX),
        }
    }

    fn _into_coeffs(&self) -> BiquadCoefs<f64> {
        BiquadCoefs::bell(44100.0, self.fc as f64, self.q as f64, self.gain_cb as f64)
    }
}
