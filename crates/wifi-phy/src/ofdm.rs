//! Subcarriers, pilots and the data OFDM symbol (17.3.5.9, 17.3.5.10).

use crate::complex::Cf32;
use crate::fft::{self, N};
use crate::scrambler::Scrambler;

/// Samples of the cyclic prefix of a SIGNAL or DATA symbol.
pub const CP: usize = 16;
/// Samples of a SIGNAL or DATA symbol.
pub const SYMBOL: usize = N + CP;

/// The pilot subcarriers.
pub const PILOTS: [i32; 4] = [-21, -7, 7, 21];
/// Their values before the polarity is applied (equation 17-24).
pub const PILOT_VALUES: [f32; 4] = [1.0, 1.0, 1.0, -1.0];

/// The 48 data subcarriers in increasing order: the function M(k) of equation 17-23.
pub fn data_subcarriers() -> impl Iterator<Item = i32> {
    (-26..=26).filter(|k| *k != 0 && !PILOTS.contains(k))
}

/// The FFT bin of subcarrier `k` (figure 17-3).
pub fn bin(k: i32) -> usize {
    k.rem_euclid(N as i32) as usize
}

/// The pilot polarity p_n of symbol `n`, where the SIGNAL symbol is 0 and the DATA symbols follow.
pub fn polarity(n: usize) -> f32 {
    // The sequence is the all-ones scrambler sequence with 0 as +1 and 1 as -1; it repeats every 127.
    let mut s = Scrambler::new(0x7f);
    let mut bit = 0;
    for _ in 0..=(n % 127) {
        bit = s.next_bit();
    }
    if bit == 0 { 1.0 } else { -1.0 }
}

// ANCHOR: frequency_symbol
/// The frequency-domain values of one symbol: 48 data points and the pilots.
pub fn frequency_symbol(points: &[Cf32], n: usize) -> [Cf32; N] {
    debug_assert_eq!(points.len(), 48);
    let mut x = [Cf32::ZERO; N];
    for (k, &p) in data_subcarriers().zip(points) {
        x[bin(k)] = p;
    }
    let polarity = polarity(n);
    for (k, v) in PILOTS.into_iter().zip(PILOT_VALUES) {
        x[bin(k)] = Cf32::new(v * polarity, 0.0);
    }
    x
}
// ANCHOR_END: frequency_symbol

// ANCHOR: time_symbol
/// The 80 samples of a symbol: the cyclic prefix followed by one transform period.
pub fn time_symbol(frequency: &[Cf32; N]) -> [Cf32; SYMBOL] {
    let mut t = *frequency;
    fft::ifft(&mut t);
    std::array::from_fn(|i| t[(i + N - CP) % N])
}
// ANCHOR_END: time_symbol

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subcarrier_mapping_is_equation_17_23() {
        let k: Vec<i32> = data_subcarriers().collect();
        assert_eq!(k.len(), 48);
        for (n, &got) in k.iter().enumerate() {
            let n = n as i32;
            let want = match n {
                0..=4 => n - 26,
                5..=17 => n - 25,
                18..=23 => n - 24,
                24..=29 => n - 23,
                30..=42 => n - 22,
                _ => n - 21,
            };
            assert_eq!(got, want, "data subcarrier {n}");
        }
    }

    #[test]
    fn polarity_starts_as_equation_17_25() {
        let first = [1, 1, 1, 1, -1, -1, -1, 1, -1, -1, -1, -1, 1, 1, -1, 1];
        for (n, want) in first.into_iter().enumerate() {
            assert_eq!(polarity(n), want as f32, "p{n}");
        }
        // The last seven of the period.
        for n in 120..127 {
            assert_eq!(polarity(n), -1.0);
            assert_eq!(polarity(n + 127), -1.0);
        }
    }
}
