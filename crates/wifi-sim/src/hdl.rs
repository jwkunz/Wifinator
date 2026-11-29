//! Data the FPGA logic and its test benches take from the Rust model: ROM contents and test vectors.

use crate::Rng;
use std::fmt::Write as _;
use wifi_phy::fixed::viterbi::{WINDOW, quantize};
use wifi_phy::fixed::{self, Iq, rx};
use wifi_phy::rate::CodeRate;
use wifi_phy::{Rate, crc, interleave, signal, tx};

/// An 18-bit two's complement field.
fn field(v: i32) -> u64 {
    assert!((-(1 << 17)..1 << 17).contains(&v), "{v} does not fit in 18 bits");
    (v as u64) & 0x3_ffff
}

/// One complex value per line as 36 bits in hexadecimal, the real part above the imaginary.
fn complex_memory(values: &[Iq]) -> String {
    values.iter().fold(String::new(), |mut s, v| {
        let _ = writeln!(s, "{:09x}", (field(v.0) << 18) | field(v.1));
        s
    })
}

/// The interleaver's table: for each rate's N_CBPS in turn (48, 96, 192, 288), the position of coded bit k.
fn interleaver_memory() -> String {
    [48, 96, 192, 288].into_iter().flat_map(interleave::permutation).fold(String::new(), |mut s, p| {
        let _ = writeln!(s, "{p:03x}");
        s
    })
}

/// The ROM files of the transmitter as (name, contents), for `$readmemh`.
pub fn tx_roms() -> Vec<(&'static str, String)> {
    let twiddles: Vec<Iq> = (0..32).map(fixed::twiddle).collect();
    vec![
        ("tx_twiddle.mem", complex_memory(&twiddles)),
        ("tx_short.mem", complex_memory(&fixed::short_period())),
        ("tx_long.mem", complex_memory(&fixed::long_period())),
        ("tx_interleave.mem", interleaver_memory()),
    ]
}

/// Frames for the transmitter's test bench: for each, a line `rate_bits length seed samples`, then the PSDU's octets
/// in hexadecimal, then the expected samples as 32 bits (I above Q).
pub fn tx_vectors(seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut cases = Vec::new();
    // Every rate at a short and a medium length; lengths that fill symbols exactly or leave one bit over; the
    // smallest and the largest.
    for rate in Rate::ALL {
        for length in [1, 14, 100 + (rng.next_u64() % 64) as usize] {
            cases.push((rate, length));
        }
    }
    cases.extend([(Rate::Mbps36, 100), (Rate::Mbps54, 24), (Rate::Mbps54, 25), (Rate::Mbps6, 1536)]);
    cases.push((Rate::Mbps54, 4095));
    let mut out = String::new();
    let _ = writeln!(out, "{}", cases.len());
    for (rate, length) in cases {
        let mut psdu = rng.bytes(length);
        if length > 4 {
            psdu.truncate(length - 4);
            crc::append_fcs(&mut psdu);
        }
        let scrambler = 1 + (rng.next_u64() % 127) as u8;
        let samples = fixed::transmit(&psdu, rate, scrambler);
        let _ = writeln!(out, "{} {} {} {}", rate.signal_bits(), length, scrambler, samples.len());
        for byte in &psdu {
            let _ = writeln!(out, "{byte:02x}");
        }
        for [i, q] in samples {
            let _ = writeln!(out, "{:04x}{:04x}", i as u16, q as u16);
        }
    }
    out
}

/// Soft values for coded bits: plus or minus `amplitude`, with Gaussian noise of `sigma` times that.
fn noisy_soft(bits: &[u8], amplitude: f32, sigma: f32, rng: &mut Rng) -> Vec<i8> {
    bits.iter()
        .map(|&b| {
            let noise = rng.complex_gaussian(2.0).re * sigma;
            let clean = if b == 1 { 1.0 } else { -1.0 };
            quantize(amplitude * (clean + noise), rx::SOFT_BITS)
        })
        .collect()
}

fn random_bits(count: usize, rng: &mut Rng) -> Vec<u8> {
    (0..count).map(|_| (rng.next_u64() >> 63) as u8).collect()
}

/// Blocks for the Viterbi decoder's test bench: for each, the number of steps, the soft pairs as `a b`, then the
/// expected bits.
pub fn viterbi_vectors(seed: u64) -> String {
    let mut rng = Rng::new(seed);
    // Lengths on both sides of each point where the traceback behaves differently.
    let mut lengths =
        vec![1, 7, 24, 95, 96, 97, 159, 160, 161, 162, 223, 224, 225, 288, 289, 1000, 8214, 16, 160, 224, 2, 3000];
    lengths.extend((0..20).map(|_| 1 + (rng.next_u64() % 700) as usize));
    let mut out = String::new();
    let _ = writeln!(out, "{}", lengths.len());
    for (case, steps) in lengths.into_iter().enumerate() {
        // A terminated message when long enough for its tail, with more or less noise; every seventh is pure noise.
        let mut message = random_bits(steps, &mut rng);
        let tail = steps.min(6);
        message[steps - tail..].fill(0);
        let sigma = [0.0, 0.5, 0.8, 1.1, 0.6][case % 5];
        let soft = if case % 7 == 6 {
            (0..2 * steps).map(|_| (rng.next_u64() % 31) as i8 - 15).collect()
        } else {
            noisy_soft(&wifi_phy::conv::encode(&message), 8.0, sigma, &mut rng)
        };
        let decoded = fixed::viterbi::decode(&soft, WINDOW);
        let _ = writeln!(out, "{steps}");
        for pair in soft.chunks(2) {
            let _ = writeln!(out, "{} {}", pair[0], pair[1]);
        }
        for bit in decoded {
            let _ = writeln!(out, "{bit}");
        }
    }
    out
}

/// Fields for the receive chain's test bench. For each, `is_signal rate_bits length count`, then `count` soft values,
/// then for SIGNAL `ok rate_bits length` or for DATA `scrambler_ok fcs_ok` and the PSDU's octets in hexadecimal.
pub fn rx_vectors(seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut cases: Vec<(Option<(Rate, usize)>, f32)> = Vec::new();
    for (i, rate) in Rate::ALL.into_iter().enumerate() {
        for (j, length) in [1, 14, 100 + 7 * i].into_iter().enumerate() {
            // Clean, noisy but mostly correctable, and too noisy.
            cases.push((None, 0.0));
            cases.push((Some((rate, length)), [0.0, 0.5, 0.9][(i + j) % 3]));
        }
    }
    cases.extend([
        (Some((Rate::Mbps54, 1536)), 0.35),
        (Some((Rate::Mbps6, 400)), 0.8),
        (Some((Rate::Mbps48, 4095)), 0.3),
    ]);
    cases.extend((0..6).map(|i| (None, [0.7, 1.5, 3.0][i % 3])));

    let mut out = String::new();
    let _ = writeln!(out, "{}", cases.len());
    for (field, sigma) in cases {
        match field {
            None => {
                let rate = Rate::ALL[(rng.next_u64() % 8) as usize];
                let length = 1 + (rng.next_u64() % 4095) as usize;
                let coded = tx::code_and_interleave(&signal::encode(rate, length), CodeRate::Half, 48);
                let soft = noisy_soft(&coded, 8.0, sigma, &mut rng);
                let bits = rx::signal_bits(&soft);
                let number =
                    |range: std::ops::Range<usize>| range.rev().fold(0u32, |a, i| (a << 1) | u32::from(bits[i]));
                let _ = writeln!(out, "1 0 0 {}", soft.len());
                for v in &soft {
                    let _ = writeln!(out, "{v}");
                }
                let ok = signal::decode(&bits).is_some();
                let _ = writeln!(out, "{} {} {}", u8::from(ok), number(0..4), number(5..17));
            }
            Some((rate, length)) => {
                let mut psdu = rng.bytes(length);
                if length > 4 {
                    psdu.truncate(length - 4);
                    crc::append_fcs(&mut psdu);
                }
                let mut data = tx::data_bits(&psdu, rate);
                tx::scramble(&mut data, length, 1 + (rng.next_u64() % 127) as u8);
                let coded = tx::code_and_interleave(&data, rate.code_rate(), rate.n_cbps());
                let soft = noisy_soft(&coded, 8.0, sigma, &mut rng);
                let got = rx::data(&soft, rate, length);
                let _ = writeln!(out, "0 {} {length} {}", rate.signal_bits(), soft.len());
                for v in &soft {
                    let _ = writeln!(out, "{v}");
                }
                let _ = writeln!(out, "{} {}", u8::from(got.scrambler_ok), u8::from(got.fcs_ok));
                for byte in got.psdu {
                    let _ = writeln!(out, "{byte:02x}");
                }
            }
        }
    }
    out
}
