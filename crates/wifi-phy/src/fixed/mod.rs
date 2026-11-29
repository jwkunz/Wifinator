//! Fixed-point arithmetic as the FPGA does it, starting with the transmitter: the exact reference for the logic.
//!
//! The Verilog in `hdl/tx` must produce these samples bit for bit, so every rounding is defined here. The
//! receiver's fixed-point blocks are in the submodules.
//!
//! Numbers are integers with 15 fraction bits ("Q15"): [`ONE`] stands for 1.0. Values are held in 18 bits, which
//! suits the FPGA's multipliers, and the output samples are saturated to 16.

pub mod rx;
pub mod viterbi;

use crate::conv;
use crate::fft::N;
use crate::mapping::Modulation;
use crate::ofdm::{self, CP, SYMBOL};
use crate::preamble;
use crate::rate::{CodeRate, Rate};
use crate::tx;
use crate::{MAX_PSDU, interleave, signal};

/// 1.0 in Q15.
pub const ONE: i32 = 1 << 15;
/// 1.0 in the twiddle factors, which have 14 fraction bits.
pub const TWIDDLE_ONE: i32 = 1 << 14;
/// The value of a used short training subcarrier on each axis: sqrt(13/6).
const SHORT_VALUE: i32 = 48233;

/// A complex value in Q15: real and imaginary part.
pub type Iq = (i32, i32);

/// The twiddle factor `e^(+j 2 pi k / 64)` of the inverse transform, for `k` below 32, with 14 fraction bits.
pub fn twiddle(k: usize) -> Iq {
    let phase = std::f64::consts::TAU * k as f64 / N as f64;
    let round = |v: f64| (v * f64::from(TWIDDLE_ONE)).round() as i32;
    (round(phase.cos()), round(phase.sin()))
}

// ANCHOR: butterfly
/// One radix-2 butterfly: `a + w b` and `a - w b`, each halved. The product is rounded once, to 15 fraction bits, and
/// each half is rounded to nearest with ties upward.
pub fn butterfly(a: Iq, b: Iq, w: Iq) -> (Iq, Iq) {
    let round = |v: i64| ((v + (1 << 13)) >> 14) as i32;
    let (br, bi, wr, wi) = (i64::from(b.0), i64::from(b.1), i64::from(w.0), i64::from(w.1));
    let t = (round(br * wr - bi * wi), round(br * wi + bi * wr));
    let half = |v: i32| (v + 1) >> 1;
    ((half(a.0 + t.0), half(a.1 + t.1)), (half(a.0 - t.0), half(a.1 - t.1)))
}
// ANCHOR_END: butterfly

/// The inverse transform, scaled by 1/64 through the halving in each of its six stages. Input and output are in
/// natural order.
pub fn ifft(x: &mut [Iq; N]) {
    for i in 0..N {
        let j = (i as u8).reverse_bits() as usize >> 2;
        if j > i {
            x.swap(i, j);
        }
    }
    for stage in 0..6 {
        let half = 1 << stage;
        // The same order of butterflies as the hardware: 32 per stage.
        for index in 0..N / 2 {
            let offset = index & (half - 1);
            let a = ((index >> stage) << (stage + 1)) | offset;
            let (p, q) = butterfly(x[a], x[a + half], twiddle(offset << (5 - stage)));
            (x[a], x[a + half]) = (p, q);
        }
    }
}

/// The constellation levels of one axis in Q15, in the order of the axis bits read with B0 most significant: the
/// values of [`Modulation::map`], rounded.
pub fn levels(modulation: Modulation) -> &'static [i32] {
    match modulation {
        Modulation::Bpsk => &[-32768, 32768],
        Modulation::Qpsk => &[-23170, 23170],
        Modulation::Qam16 => &[-31086, -10362, 31086, 10362],
        Modulation::Qam64 => &[-35393, -25281, -5056, -15169, 35393, 25281, 5056, 15169],
    }
}

/// The point for `bits`, B0 first.
pub fn map(modulation: Modulation, bits: &[u8]) -> Iq {
    let table = levels(modulation);
    let axis = |b: &[u8]| table[b.iter().fold(0usize, |a, &v| (a << 1) | usize::from(v & 1))];
    if modulation == Modulation::Bpsk {
        (axis(bits), 0)
    } else {
        let (i, q) = bits.split_at(bits.len() / 2);
        (axis(i), axis(q))
    }
}

/// One period of the short training field: 16 samples.
pub fn short_period() -> [Iq; 16] {
    let mut x = [(0, 0); N];
    let frequency = preamble::short_frequency();
    for (slot, v) in x.iter_mut().zip(frequency) {
        let value = |f: f32| {
            if f > 0.0 {
                SHORT_VALUE
            } else if f < 0.0 {
                -SHORT_VALUE
            } else {
                0
            }
        };
        *slot = (value(v.re), value(v.im));
    }
    ifft(&mut x);
    std::array::from_fn(|i| x[i])
}

/// One period of the long training symbol: 64 samples.
pub fn long_period() -> [Iq; N] {
    let mut x = [(0, 0); N];
    for k in -26..=26 {
        x[ofdm::bin(k)] = (preamble::long_value(k) as i32 * ONE, 0);
    }
    ifft(&mut x);
    x
}

/// The 64 samples (one period) of data symbol `n` carrying 48 x N_BPSC interleaved bits.
pub fn symbol_period(bits: &[u8], modulation: Modulation, n: usize) -> [Iq; N] {
    let mut x = [(0, 0); N];
    for (k, b) in ofdm::data_subcarriers().zip(bits.chunks_exact(modulation.bits())) {
        x[ofdm::bin(k)] = map(modulation, b);
    }
    let polarity = ofdm::polarity(n) as i32;
    for (k, v) in ofdm::PILOTS.into_iter().zip(ofdm::PILOT_VALUES) {
        x[ofdm::bin(k)] = (v as i32 * polarity * ONE, 0);
    }
    ifft(&mut x);
    x
}

// ANCHOR: window
/// Appends a section of `length` samples taken from a period, starting `lead` samples before the period's start. The
/// first sample is halved and added to the halved continuation of the section before, which is always the period's
/// sample 0 of that section.
fn append(out: &mut Vec<[i16; 2]>, period: &[Iq], lead: usize, length: usize, pending: &mut Iq) {
    let half = |v: i32| (v + 1) >> 1;
    let saturate = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    for n in 0..length {
        let mut v = period[(n + period.len() - lead % period.len()) % period.len()];
        if n == 0 {
            v = (half(v.0) + pending.0, half(v.1) + pending.1);
        }
        out.push([saturate(v.0), saturate(v.1)]);
    }
    *pending = (half(period[0].0), half(period[0].1));
}
// ANCHOR_END: window

/// The samples of a PPDU, as [`crate::transmit`] with windowing, in Q15.
///
/// # Panics
///
/// If the PSDU is empty or too long, or the seed is zero.
pub fn transmit(psdu: &[u8], rate: Rate, scrambler_seed: u8) -> Vec<[i16; 2]> {
    assert!(!psdu.is_empty() && psdu.len() <= MAX_PSDU);
    assert!(scrambler_seed & 0x7f != 0);
    let mut out = Vec::new();
    let mut pending = (0, 0);
    // The short field starts at the period's start; the long field begins half a period before.
    append(&mut out, &short_period(), 0, preamble::SHORT, &mut pending);
    append(&mut out, &long_period(), 32, preamble::LONG, &mut pending);

    let signal_bits = tx::code_and_interleave(&signal::encode(rate, psdu.len()), CodeRate::Half, 48);
    append(&mut out, &symbol_period(&signal_bits, Modulation::Bpsk, 0), CP, SYMBOL, &mut pending);

    let mut data = tx::data_bits(psdu, rate);
    tx::scramble(&mut data, psdu.len(), scrambler_seed);
    let coded = interleave::interleave(&conv::puncture(&conv::encode(&data), rate.code_rate()), rate.n_cbps());
    for (n, bits) in coded.chunks_exact(rate.n_cbps()).enumerate() {
        append(&mut out, &symbol_period(bits, rate.modulation(), n + 1), CP, SYMBOL, &mut pending);
    }
    out.push([pending.0 as i16, pending.1 as i16]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complex::Cf32;
    use crate::{TxOptions, crc};

    #[test]
    fn levels_are_the_rounded_constellations() {
        for m in [Modulation::Bpsk, Modulation::Qpsk, Modulation::Qam16, Modulation::Qam64] {
            for v in 0..1usize << m.bits() {
                let bits: Vec<u8> = (0..m.bits()).map(|i| ((v >> (m.bits() - 1 - i)) & 1) as u8).collect();
                let float = m.map(&bits);
                let want = ((float.re * ONE as f32).round() as i32, (float.im * ONE as f32).round() as i32);
                assert_eq!(map(m, &bits), want, "{m:?} {v}");
            }
        }
        assert_eq!(SHORT_VALUE, (f64::sqrt(13.0 / 6.0) * f64::from(ONE)).round() as i32);
    }

    #[test]
    fn close_to_floating_point_and_within_eighteen_bits() {
        let mut x = 0x1234_5678u32;
        for rate in Rate::ALL {
            let mut psdu: Vec<u8> = (0..300)
                .map(|_| {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (x >> 24) as u8
                })
                .collect();
            crc::append_fcs(&mut psdu);
            let fixed = transmit(&psdu, rate, 0x5d);
            let float = crate::transmit(&psdu, rate, TxOptions { scrambler_seed: 0x5d, window: true });
            assert_eq!(fixed.len(), float.len());
            let (mut error, mut signal) = (0f64, 0f64);
            for (a, b) in fixed.iter().zip(&float) {
                let a = Cf32::new(f32::from(a[0]), f32::from(a[1])).scale(1.0 / ONE as f32);
                assert!((a - *b).abs() < 4.0 / ONE as f32, "{rate:?}");
                error += f64::from((a - *b).norm_sqr());
                signal += f64::from(b.norm_sqr());
            }
            // The standard asks for -25 dB at the fastest rate (table 17-17); rounding leaves far more than that.
            assert!(10.0 * (error / signal).log10() < -55.0, "{rate:?}: {} dB", 10.0 * (error / signal).log10());
        }
    }

    /// The largest constellation points on every subcarrier at once, in every sign pattern tried, must not overflow.
    #[test]
    fn no_overflow() {
        let mut x = 7u32;
        for _ in 0..2000 {
            let mut v = [(0i32, 0i32); N];
            for slot in &mut v {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let level = |bit: u32| if x & bit == 0 { -SHORT_VALUE } else { SHORT_VALUE };
                *slot = (level(1), level(2));
            }
            ifft(&mut v);
            assert!(v.iter().all(|s| s.0.abs() < 1 << 17 && s.1.abs() < 1 << 17));
        }
    }
}
