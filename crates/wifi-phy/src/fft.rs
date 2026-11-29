//! A radix-2 FFT for power-of-two sizes, written for clarity rather than speed.

use crate::complex::Cf32;
use std::f64::consts::PI;
use std::sync::LazyLock;

/// The OFDM transform size.
pub const N: usize = 64;

/// `e^(-j 2 pi k / 64)` for the first half circle, computed in double precision.
static TWIDDLES: LazyLock<[Cf32; N / 2]> = LazyLock::new(|| {
    std::array::from_fn(|k| {
        let phase = -2.0 * PI * k as f64 / N as f64;
        Cf32::new(phase.cos() as f32, phase.sin() as f32)
    })
});

fn transform(x: &mut [Cf32; N], inverse: bool) {
    // Bit-reversed order, then butterflies of growing size (decimation in time).
    for i in 0..N {
        let j = (i as u32).reverse_bits() as usize >> (32 - N.trailing_zeros());
        if j > i {
            x.swap(i, j);
        }
    }
    let mut half = 1;
    while half < N {
        let stride = N / (2 * half);
        for start in (0..N).step_by(2 * half) {
            for k in 0..half {
                let w = TWIDDLES[k * stride];
                let w = if inverse { w.conj() } else { w };
                let a = x[start + k];
                let b = x[start + k + half] * w;
                x[start + k] = a + b;
                x[start + k + half] = a - b;
            }
        }
        half *= 2;
    }
}

/// `X[k] = sum x[n] e^(-j 2 pi k n / 64)`.
pub fn fft(x: &mut [Cf32; N]) {
    transform(x, false);
}

/// `x[n] = (1/64) sum X[k] e^(+j 2 pi k n / 64)`: the scaling of the standard's worked example.
pub fn ifft(x: &mut [Cf32; N]) {
    transform(x, true);
    for v in x.iter_mut() {
        *v = v.scale(1.0 / N as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_direct_sum() {
        let input: [Cf32; N] = std::array::from_fn(|n| Cf32::new((n as f32 * 0.37).sin(), (n as f32 * 1.1).cos()));
        let mut out = input;
        fft(&mut out);
        for (k, got) in out.iter().enumerate() {
            let mut want = Cf32::ZERO;
            for (n, v) in input.iter().enumerate() {
                want += *v * Cf32::cis(-2.0 * std::f32::consts::PI * (k * n % N) as f32 / N as f32);
            }
            assert!((*got - want).abs() < 1e-3, "bin {k}: {got:?} != {want:?}");
        }
    }

    #[test]
    fn inverse_undoes_forward() {
        let input: [Cf32; N] = std::array::from_fn(|n| Cf32::new(n as f32, -(n as f32) / 3.0));
        let mut x = input;
        fft(&mut x);
        ifft(&mut x);
        for (a, b) in x.iter().zip(input) {
            assert!((*a - b).abs() < 1e-3);
        }
    }
}
