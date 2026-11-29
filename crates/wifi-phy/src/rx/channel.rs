//! Channel and noise estimation from the long training field.

use super::sync::Timing;
use crate::complex::Cf32;
use crate::fft::{self, N};
use crate::ofdm::bin;
use crate::preamble;

/// What the long training field says about the channel.
#[derive(Clone, Debug)]
pub struct Estimate {
    /// The channel on each FFT bin; zero where nothing is sent.
    pub channel: [Cf32; N],
    /// Noise power per bin of one symbol's transform.
    pub noise: f32,
    pub snr_db: f32,
    /// Mean power of the training samples.
    pub power: f32,
    /// Whether the channel is the fit with a limited impulse response, rather than the raw estimate.
    pub smoothed: bool,
}

/// How many times the residual expected from noise alone the smoothed estimate may differ from the raw one before it
/// is rejected.
const SMOOTHING_LIMIT: f32 = 2.0;

/// The transform of the 64 corrected samples starting at `start`.
pub fn transform(samples: &[Cf32], timing: &Timing, start: usize) -> Option<[Cf32; N]> {
    if start + N > samples.len() {
        return None;
    }
    let mut x: [Cf32; N] = std::array::from_fn(|i| timing.corrected(samples, start + i));
    fft::fft(&mut x);
    Some(x)
}

// ANCHOR: estimate
/// The least-squares estimate averaged over both long symbols. With `taps`, it is restricted to that many samples of
/// impulse response when the data is consistent with a channel that short.
pub fn estimate(samples: &[Cf32], timing: &Timing, backoff: usize, taps: Option<usize>) -> Option<Estimate> {
    let start = timing.long_start.checked_sub(backoff)?;
    let y1 = transform(samples, timing, start)?;
    let y2 = transform(samples, timing, start + N)?;
    let mut channel = [Cf32::ZERO; N];
    let mut noise = 0.0;
    let mut used = 0;
    for k in -26..=26 {
        let l = preamble::long_value(k);
        if l != 0.0 {
            let b = bin(k);
            channel[b] = (y1[b] + y2[b]).scale(0.5 * l);
            noise += (y1[b] - y2[b]).norm_sqr() / 2.0;
            used += 1;
        }
    }
    let noise = noise / used as f32;
    let total: f32 = channel.iter().map(|h| h.norm_sqr()).sum::<f32>() / used as f32;
    // The average of two symbols still holds half the noise of one.
    let signal = (total - noise / 2.0).max(total * 1e-3);
    // A floor, so that a noiseless input does not make the soft values infinite.
    let noise = noise.max(signal * 1e-6).max(1e-20);
    let mut smoothed = false;
    if let Some(taps) = taps {
        let fit = smooth(&channel, taps);
        // A short channel differs from its fit only by noise: the part of the noise in the 52 - taps directions that
        // the fit removes. Much more than that means the channel is longer than the fit allows, and then the raw
        // estimate is the better one.
        let residual: f32 = channel.iter().zip(&fit).map(|(a, b)| (*a - *b).norm_sqr()).sum::<f32>() / used as f32;
        let from_noise = noise / 2.0 * (1.0 - taps as f32 / used as f32);
        if residual <= SMOOTHING_LIMIT * from_noise {
            channel = fit;
            smoothed = true;
        }
    }
    let power = (start..start + 2 * N).map(|n| samples[n].norm_sqr()).sum::<f32>() / (2 * N) as f32;
    Some(Estimate { channel, noise, snr_db: 10.0 * (signal / noise).log10(), power, smoothed })
}
// ANCHOR_END: estimate

/// The channel with an impulse response of at most `taps` samples that fits `raw` best on the used subcarriers.
///
/// This is a fixed linear map of the 52 values (the FPGA can hold it as a matrix); here the normal equations are
/// solved directly.
pub fn smooth(raw: &[Cf32; N], taps: usize) -> [Cf32; N] {
    let used: Vec<i32> = (-26..=26).filter(|&k| k != 0).collect();
    let phase = |k: i32, t: usize| Cf32::cis(-2.0 * std::f32::consts::PI * (k * t as i32) as f32 / N as f32);
    // Solve (F^H F + ridge) h = F^H raw.
    let mut a = vec![Cf32::ZERO; taps * taps];
    let mut b = vec![Cf32::ZERO; taps];
    for &k in &used {
        for r in 0..taps {
            let fr = phase(k, r).conj();
            b[r] += fr * raw[bin(k)];
            for c in 0..taps {
                a[r * taps + c] += fr * phase(k, c);
            }
        }
    }
    // A small ridge keeps the solution bounded: the band edges and the empty centre make the system poorly
    // conditioned.
    for r in 0..taps {
        a[r * taps + r] += Cf32::new(0.05, 0.0);
    }
    // Gaussian elimination; the matrix is Hermitian and positive definite, so no pivoting is needed.
    for col in 0..taps {
        let pivot = a[col * taps + col];
        for row in col + 1..taps {
            let factor = a[row * taps + col] / pivot;
            for c in col..taps {
                let v = factor * a[col * taps + c];
                a[row * taps + c] -= v;
            }
            let v = factor * b[col];
            b[row] -= v;
        }
    }
    let mut h = vec![Cf32::ZERO; taps];
    for row in (0..taps).rev() {
        let mut sum = b[row];
        for c in row + 1..taps {
            sum -= a[row * taps + c] * h[c];
        }
        h[row] = sum / a[row * taps + row];
    }
    let mut out = [Cf32::ZERO; N];
    for &k in &used {
        for (t, &v) in h.iter().enumerate() {
            out[bin(k)] += phase(k, t) * v;
        }
    }
    out
}
