//! Data the FPGA logic and its test benches take from the Rust model: ROM contents and test vectors.

use crate::Rng;
use std::fmt::Write as _;
use wifi_phy::fixed::{self, Iq};
use wifi_phy::{Rate, crc, interleave};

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
