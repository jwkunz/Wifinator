//! A radio channel for testing the PHY model: reflections, sample clock and carrier errors, noise.
//!
//! Everything is driven by a seeded generator, so every run can be repeated.

pub mod hdl;
pub mod per;
pub mod rng;
pub mod study;

pub use rng::Rng;
use wifi_phy::{Cf32, SAMPLE_RATE};

/// Mean power of a block of samples.
pub fn power(samples: &[Cf32]) -> f32 {
    samples.iter().map(|v| v.norm_sqr()).sum::<f32>() / samples.len().max(1) as f32
}

/// Random reflections with power falling exponentially with delay, normalised to unit total power.
///
/// `delay_spread_ns` is the decay constant; zero gives a single path of random phase.
pub fn rayleigh_taps(delay_spread_ns: f32, rng: &mut Rng) -> Vec<Cf32> {
    if delay_spread_ns <= 0.0 {
        return vec![Cf32::cis(rng.uniform() * std::f32::consts::TAU)];
    }
    let period_ns = 1e9 / SAMPLE_RATE;
    let count = (5.0 * delay_spread_ns / period_ns).ceil() as usize + 1;
    let weights: Vec<f32> = (0..count).map(|k| (-(k as f32) * period_ns / delay_spread_ns).exp()).collect();
    let total: f32 = weights.iter().sum();
    weights.iter().map(|w| rng.complex_gaussian(w / total)).collect()
}

/// Convolves with the taps.
pub fn filter(samples: &[Cf32], taps: &[Cf32]) -> Vec<Cf32> {
    let mut out = vec![Cf32::ZERO; samples.len() + taps.len() - 1];
    for (i, &v) in samples.iter().enumerate() {
        for (j, &t) in taps.iter().enumerate() {
            out[i + j] += v * t;
        }
    }
    out
}

/// Samples the signal with a clock that is `ppm` parts per million fast, by windowed-sinc interpolation.
pub fn resample(samples: &[Cf32], ppm: f64) -> Vec<Cf32> {
    resample_by(samples, 1.0 / (1.0 + ppm * 1e-6))
}

/// Interpolates at positions `0, step, 2 step, ...` of the input. `step` must be near or below one: there is no
/// filtering against aliasing.
pub fn resample_by(samples: &[Cf32], step: f64) -> Vec<Cf32> {
    /// Input samples on each side of the interpolated point.
    const HALF: i64 = 12;
    let length = (samples.len() as f64 / step) as usize;
    (0..length)
        .map(|n| {
            let at = n as f64 * step;
            let base = at.floor() as i64;
            let fraction = at - base as f64;
            let mut sum = Cf32::ZERO;
            for k in -HALF + 1..=HALF {
                let Some(&v) = usize::try_from(base + k).ok().and_then(|i| samples.get(i)) else {
                    continue;
                };
                let x = k as f64 - fraction;
                let sinc =
                    if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                let u = std::f64::consts::PI * x / HALF as f64;
                // Blackman window.
                let window = 0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos();
                sum += v.scale((sinc * window) as f32);
            }
            sum
        })
        .collect()
}

/// Shifts the signal up by `hertz`, starting at phase `phase`.
pub fn frequency_shift(samples: &mut [Cf32], hertz: f64, phase: f64) {
    let step = std::f64::consts::TAU * hertz / f64::from(SAMPLE_RATE);
    for (n, v) in samples.iter_mut().enumerate() {
        *v *= Cf32::cis(((phase + step * n as f64) % std::f64::consts::TAU) as f32);
    }
}

/// What happens to a frame between the transmitter and the receiver.
#[derive(Clone, Copy, Debug)]
pub struct Channel {
    /// Signal to noise ratio in the 20 MHz channel, or no noise. The signal power is that of the frame before
    /// reflections, so fading changes the ratio actually seen, as it does in the air.
    pub snr_db: Option<f32>,
    /// Carrier frequency offset in hertz.
    pub cfo_hz: f64,
    /// Sample clock offset in parts per million.
    pub clock_ppm: f64,
    /// Decay constant of the reflections; `None` for an ideal path with no phase turn.
    pub delay_spread_ns: Option<f32>,
    /// Silence before and after the frame, in samples.
    pub lead: usize,
    pub trail: usize,
    /// Overall amplitude factor.
    pub gain: f32,
}

impl Default for Channel {
    fn default() -> Self {
        Self { snr_db: None, cfo_hz: 0.0, clock_ppm: 0.0, delay_spread_ns: None, lead: 300, trail: 100, gain: 1.0 }
    }
}

impl Channel {
    // ANCHOR: apply
    /// Passes one frame through the channel.
    pub fn apply(&self, frame: &[Cf32], rng: &mut Rng) -> Vec<Cf32> {
        let signal_power = power(frame);
        let mut x = match self.delay_spread_ns {
            Some(spread) => filter(frame, &rayleigh_taps(spread, rng)),
            None => frame.to_vec(),
        };
        if self.clock_ppm != 0.0 {
            x = resample(&x, self.clock_ppm);
        }
        let mut out = vec![Cf32::ZERO; self.lead];
        out.append(&mut x);
        out.resize(out.len() + self.trail, Cf32::ZERO);
        let phase = if self.cfo_hz != 0.0 { f64::from(rng.uniform()) * std::f64::consts::TAU } else { 0.0 };
        frequency_shift(&mut out, self.cfo_hz, phase);
        let noise = self.snr_db.map(|snr| signal_power / 10f32.powf(snr / 10.0));
        for v in &mut out {
            if let Some(noise) = noise {
                *v += rng.complex_gaussian(noise);
            }
            *v = v.scale(self.gain);
        }
        out
    }
    // ANCHOR_END: apply
}
