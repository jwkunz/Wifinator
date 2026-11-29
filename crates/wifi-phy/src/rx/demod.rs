//! Symbol by symbol: transform, pilot tracking, equalisation and soft decisions.

use super::channel::{self, Estimate};
use super::sync::Timing;
use crate::complex::Cf32;
use crate::fft::N;
use crate::mapping::Modulation;
use crate::ofdm::{self, CP, PILOT_VALUES, PILOTS, SYMBOL};

// ANCHOR: tracker
/// A second-order tracker of a quantity that changes steadily: it follows both the value and its change per symbol.
/// The gains start high, to acquire quickly, and fall to the given floors.
#[derive(Clone, Copy, Debug)]
struct Tracker {
    value: f32,
    step: f32,
    alpha_floor: f32,
    beta_floor: f32,
}

impl Tracker {
    fn new(alpha_floor: f32, beta_floor: f32) -> Self {
        Self { value: 0.0, step: 0.0, alpha_floor, beta_floor }
    }

    fn predict(&mut self) -> f32 {
        self.value += self.step;
        self.value
    }

    /// Takes the error of the prediction made for symbol `n` (from 0).
    fn correct(&mut self, n: usize, error: f32) {
        let n = (n + 1) as f32;
        let alpha = (2.0 * (2.0 * n - 1.0) / (n * (n + 1.0))).min(1.0).max(self.alpha_floor);
        self.value += alpha * error;
        // The first measurement says nothing about the change, and the second one little.
        if n > 2.0 {
            let beta = (6.0 / (n * (n + 1.0))).max(self.beta_floor);
            self.step += beta * error;
        }
    }
}
// ANCHOR_END: tracker

/// Demodulates the symbols of one frame in order, starting with SIGNAL.
#[derive(Clone, Debug)]
pub struct Demodulator {
    timing: Timing,
    estimate: Estimate,
    backoff: usize,
    /// Start of the next symbol's cyclic prefix.
    next: usize,
    /// Number of the next symbol: 0 is SIGNAL.
    n: usize,
    /// Phase common to all subcarriers: what remains of the frequency offset, and phase noise.
    phase: Tracker,
    /// Phase per subcarrier index: the drift of the sample clock.
    slope: Tracker,
    error: f32,
    points: usize,
}

impl Demodulator {
    pub fn new(timing: &Timing, estimate: &Estimate, backoff: usize) -> Self {
        Self {
            timing: *timing,
            estimate: estimate.clone(),
            backoff,
            next: timing.long_start + 2 * N,
            n: 0,
            phase: Tracker::new(0.35, 0.03),
            slope: Tracker::new(0.12, 0.005),
            error: 0.0,
            points: 0,
        }
    }

    pub fn next_symbol_start(&self) -> usize {
        self.next
    }

    pub fn reset_error(&mut self) {
        self.error = 0.0;
        self.points = 0;
    }

    /// The error vector magnitude since the last reset, relative to the constellation's unit power.
    pub fn evm_db(&self) -> f32 {
        10.0 * (self.error / self.points.max(1) as f32).max(1e-12).log10()
    }

    // ANCHOR: symbol
    /// The 48 x N_BPSC soft bits of the next symbol, still interleaved. `None` if the samples end first.
    pub fn symbol(&mut self, samples: &[Cf32], modulation: Modulation) -> Option<Vec<f32>> {
        let y = channel::transform(samples, &self.timing, self.next + CP - self.backoff)?;
        let h = &self.estimate.channel;
        let polarity = ofdm::polarity(self.n);

        // Each pilot's value turned back by what was sent and by the channel: its angle is the phase error and its
        // size is the reliability |H|^2.
        let phase = self.phase.predict();
        let slope = self.slope.predict();
        let pilots: [(f32, Cf32, f32); 4] = std::array::from_fn(|i| {
            let k = PILOTS[i];
            let b = ofdm::bin(k);
            let turned = y[b] * h[b].conj().scale(PILOT_VALUES[i] * polarity);
            let predicted = Cf32::cis(-(phase + slope * k as f32));
            (k as f32, turned * predicted, h[b].norm_sqr())
        });
        let common = pilots.iter().fold(Cf32::ZERO, |a, p| a + p.1);
        let phase_error = common.arg();
        let (mut num, mut den) = (0.0, 0.0);
        for (k, value, weight) in pilots {
            let residual = (value * Cf32::cis(-phase_error)).arg();
            num += weight * k * residual;
            den += weight * k * k;
        }
        self.phase.correct(self.n, phase_error);
        if den > 0.0 {
            self.slope.correct(self.n, num / den);
        }

        let mut soft = Vec::with_capacity(48 * modulation.bits());
        for k in ofdm::data_subcarriers() {
            let b = ofdm::bin(k);
            let gain = h[b].norm_sqr();
            if gain <= 0.0 {
                soft.extend(std::iter::repeat_n(0.0, modulation.bits()));
                continue;
            }
            let turn = Cf32::cis(-(self.phase.value + self.slope.value * k as f32));
            let point = y[b] * turn / h[b];
            let start = soft.len();
            modulation.soft_demap(point, gain / self.estimate.noise, &mut soft);
            let mut hard = [0u8; 6];
            for (slot, &v) in hard.iter_mut().zip(&soft[start..]) {
                *slot = u8::from(v > 0.0);
            }
            self.error += (point - modulation.map(&hard[..modulation.bits()])).norm_sqr();
            self.points += 1;
        }

        self.next += SYMBOL;
        self.n += 1;
        // A drift of more than three quarters of a sample: move the window and take the step out of the slope.
        let sample = 2.0 * std::f32::consts::PI / N as f32;
        if self.slope.value < -0.75 * sample {
            // The signal arrives later and later.
            self.next += 1;
            self.slope.value += sample;
        } else if self.slope.value > 0.75 * sample {
            self.next -= 1;
            self.slope.value -= sample;
        }
        Some(soft)
    }
    // ANCHOR_END: symbol
}
