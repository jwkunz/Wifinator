//! The short and long training fields (17.3.3).

use crate::complex::Cf32;
use crate::fft::{self, N};
use crate::ofdm::bin;

/// Samples of the short training field: ten periods of 16.
pub const SHORT: usize = 160;
/// Samples of the long training field: a 32-sample guard and two periods of 64.
pub const LONG: usize = 160;
/// Samples before the SIGNAL symbol.
pub const PREAMBLE: usize = SHORT + LONG;

/// The twelve used short training subcarriers, as the sign of `1+j` (equation 17-6).
const SHORT_TONES: [(i32, f32); 12] = [
    (-24, 1.0),
    (-20, -1.0),
    (-16, 1.0),
    (-12, -1.0),
    (-8, -1.0),
    (-4, 1.0),
    (4, -1.0),
    (8, -1.0),
    (12, 1.0),
    (16, 1.0),
    (20, 1.0),
    (24, 1.0),
];

/// L(-26..=26) of equation 17-8.
#[rustfmt::skip]
pub const LONG_SEQUENCE: [i8; 53] = [
    1, 1, -1, -1, 1, 1, -1, 1, -1, 1, 1, 1, 1, 1, 1, -1, -1, 1, 1, -1, 1, -1, 1, 1, 1, 1, 0,
    1, -1, -1, 1, 1, -1, 1, -1, 1, -1, -1, -1, -1, -1, 1, 1, -1, -1, 1, -1, 1, -1, 1, 1, 1, 1,
];

/// The value of the long training sequence on subcarrier `k`, zero outside -26..=26.
pub fn long_value(k: i32) -> f32 {
    if (-26..=26).contains(&k) { f32::from(LONG_SEQUENCE[(k + 26) as usize]) } else { 0.0 }
}

/// The short training sequence in the frequency domain.
pub fn short_frequency() -> [Cf32; N] {
    let mut x = [Cf32::ZERO; N];
    let a = (13.0f32 / 6.0).sqrt();
    for (k, sign) in SHORT_TONES {
        x[bin(k)] = Cf32::new(a * sign, a * sign);
    }
    x
}

/// The long training sequence in the frequency domain.
pub fn long_frequency() -> [Cf32; N] {
    let mut x = [Cf32::ZERO; N];
    for k in -26..=26 {
        x[bin(k)] = Cf32::new(long_value(k), 0.0);
    }
    x
}

/// One 64-sample period of the long training symbol.
pub fn long_period() -> [Cf32; N] {
    let mut t = long_frequency();
    fft::ifft(&mut t);
    t
}

/// The 160 samples of the short training field.
pub fn short_field() -> [Cf32; SHORT] {
    let mut t = short_frequency();
    fft::ifft(&mut t);
    std::array::from_fn(|i| t[i % N])
}

/// The 160 samples of the long training field.
pub fn long_field() -> [Cf32; LONG] {
    let t = long_period();
    std::array::from_fn(|i| t[(i + N - 32) % N])
}
