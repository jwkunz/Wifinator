//! Finding frames: detection on the short training field, timing and frequency from the long one.

use crate::complex::Cf32;
use crate::fft::N;
use crate::preamble;

/// Samples from the start of the preamble to the first long training symbol.
pub const PREAMBLE_TO_LONG: usize = preamble::SHORT + 32;

/// Period of the short training field.
const LAG: usize = 16;

/// Settings of the detector.
#[derive(Clone, Copy, Debug)]
pub struct DetectConfig {
    /// Length of the correlation window.
    pub window: usize,
    /// Level the normalised correlation (0 to 1) must exceed. It is about S/(S+N), so 0.55 reaches a signal to
    /// noise ratio of 1 dB.
    pub threshold: f32,
    /// For how many consecutive samples.
    pub run: usize,
}

impl Default for DetectConfig {
    fn default() -> Self {
        Self { window: 48, threshold: 0.55, run: 24 }
    }
}

/// A short training field found.
#[derive(Clone, Copy, Debug)]
pub struct Detection {
    /// The first sample of the run above the threshold: within about a window of the start of the preamble.
    pub at: usize,
    /// Coarse frequency offset in radians per sample.
    pub coarse_cfo: f32,
}

// ANCHOR: detect
/// The first detection at or after `from`: the signal repeats itself with period 16.
pub fn detect(samples: &[Cf32], from: usize, config: &DetectConfig) -> Option<Detection> {
    let w = config.window;
    if samples.len() < from + w + LAG + config.run {
        return None;
    }
    let product = |m: usize| samples[m + LAG] * samples[m].conj();
    let energy = |m: usize| f64::from(samples[m].norm_sqr());
    // Running sums, in double precision so that they do not drift over long buffers.
    let (mut pr, mut pi, mut e0, mut e1) = (0f64, 0f64, 0f64, 0f64);
    for m in from..from + w {
        let p = product(m);
        pr += f64::from(p.re);
        pi += f64::from(p.im);
        e0 += energy(m);
        e1 += energy(m + LAG);
    }
    let mut run = 0;
    let (mut sum_r, mut sum_i) = (0f64, 0f64);
    let last = samples.len() - w - LAG;
    for n in from..=last {
        let norm = (e0 * e1).sqrt();
        let metric = if norm > 1e-20 { (pr * pr + pi * pi).sqrt() / norm } else { 0.0 };
        if metric > f64::from(config.threshold) {
            run += 1;
            sum_r += pr;
            sum_i += pi;
            if run == config.run {
                let angle = sum_i.atan2(sum_r) as f32;
                return Some(Detection { at: n + 1 - run, coarse_cfo: angle / LAG as f32 });
            }
        } else {
            run = 0;
            (sum_r, sum_i) = (0.0, 0.0);
        }
        if n == last {
            break;
        }
        let (old, new) = (product(n), product(n + w));
        pr += f64::from(new.re) - f64::from(old.re);
        pi += f64::from(new.im) - f64::from(old.im);
        e0 += energy(n + w) - energy(n);
        e1 += energy(n + w + LAG) - energy(n + LAG);
    }
    None
}
// ANCHOR_END: detect

/// Sample timing and frequency offset of a frame.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Index of the first sample of the first long training symbol (past its guard).
    pub long_start: usize,
    /// Frequency offset in radians per sample.
    pub cfo: f32,
}

impl Timing {
    /// Sample `n` with the frequency offset removed. The phase is zero at `long_start`.
    pub fn corrected(&self, samples: &[Cf32], n: usize) -> Cf32 {
        // Double precision keeps the phase accurate over the longest frames.
        let phase = -f64::from(self.cfo) * (n as f64 - self.long_start as f64);
        samples[n] * Cf32::cis((phase % std::f64::consts::TAU) as f32)
    }
}

// ANCHOR: fine
/// Locates the long training symbols after a detection by correlating with the known symbol.
pub fn fine(samples: &[Cf32], detection: &Detection) -> Option<Timing> {
    // Where the first long symbol can be, relative to the detection, and some room before it for the earliest path.
    const FIRST: usize = 96;
    const LAST: usize = 320;
    const EARLY: usize = 8;

    let reference = preamble::long_period();
    let reference_energy: f32 = reference.iter().map(|v| v.norm_sqr()).sum();
    let coarse = Timing { long_start: detection.at, cfo: detection.coarse_cfo };

    let begin = detection.at + FIRST;
    let end = (detection.at + LAST).min(samples.len().checked_sub(2 * N)?);
    if end <= begin {
        return None;
    }
    let corrected: Vec<Cf32> =
        (begin..(end + 2 * N).min(samples.len())).map(|n| coarse.corrected(samples, n)).collect();
    // Normalised correlation of the 64 samples at `i` with the long symbol.
    let correlate = |i: usize| -> f32 {
        let segment = &corrected[i..i + N];
        let mut sum = Cf32::ZERO;
        let mut energy = 0.0;
        for (s, r) in segment.iter().zip(&reference) {
            sum += *s * r.conj();
            energy += s.norm_sqr();
        }
        if energy > 0.0 { sum.abs() / (energy * reference_energy).sqrt() } else { 0.0 }
    };
    let single: Vec<f32> = (0..=corrected.len() - N).map(correlate).collect();
    // Two symbols 64 samples apart.
    let pair: Vec<f32> = (0..single.len() - N).map(|i| (single[i] + single[i + N]) / 2.0).collect();
    let (peak, &best) = pair.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    if best < 0.4 {
        return None;
    }
    // With several paths the strongest may not be the first: take the earliest one of comparable strength.
    let first = (peak.saturating_sub(EARLY)..=peak).find(|&i| pair[i] >= 0.75 * best).unwrap_or(peak);
    let long_start = begin + first;

    // The two symbols are identical: their phase difference is what the frequency offset turned in 64 samples.
    let at_long = Timing { long_start, cfo: detection.coarse_cfo };
    let mut sum = Cf32::ZERO;
    for n in long_start..long_start + N {
        sum += at_long.corrected(samples, n + N) * at_long.corrected(samples, n).conj();
    }
    Some(Timing { long_start, cfo: detection.coarse_cfo + sum.arg() / N as f32 })
}
// ANCHOR_END: fine
