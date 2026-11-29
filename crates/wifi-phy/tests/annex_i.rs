//! The standard's worked encoding example (IEEE Std 802.11-2016, Annex I): 100 octets at 36 Mb/s, from the bits to
//! all 881 samples.
//!
//! The vectors are not part of this repository. `scripts/extract_annex_vectors.py <pdf>` makes them; without them
//! these tests pass without checking anything, and say so. `WIFINATOR_REQUIRE_VECTORS=1` makes absence a failure.

use std::path::PathBuf;
use wifi_phy::rate::CodeRate;
use wifi_phy::scrambler::Scrambler;
use wifi_phy::{Cf32, Rate, Receiver, TxOptions, bits, conv, crc, signal, transmit, tx};

const RATE: Rate = Rate::Mbps36;
/// The scrambler state of the example, 1011101.
const SEED: u8 = 0b101_1101;

fn read(file: &str) -> Option<String> {
    let directory = std::env::var_os("WIFINATOR_VECTORS")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/vectors"), PathBuf::from);
    match std::fs::read_to_string(directory.join(file)) {
        Ok(text) => Some(text),
        Err(error) => {
            assert!(std::env::var_os("WIFINATOR_REQUIRE_VECTORS").is_none(), "{file}: {error}");
            eprintln!("SKIPPED: no {file} in {}: {error}", directory.display());
            None
        }
    }
}

fn bit_vector(file: &str) -> Option<Vec<u8>> {
    Some(read(file)?.lines().map(|l| l.parse().unwrap()).collect())
}

fn psdu() -> Option<Vec<u8>> {
    Some(read("psdu.hex")?.lines().map(|l| u8::from_str_radix(l, 16).unwrap()).collect())
}

fn packet() -> Option<Vec<Cf32>> {
    let samples = read("packet.txt")?;
    Some(
        samples
            .lines()
            .map(|l| {
                let mut parts = l.split(' ').map(|v| v.parse().unwrap());
                Cf32::new(parts.next().unwrap(), parts.next().unwrap())
            })
            .collect(),
    )
}

/// Compares bit strings and reports where they first part.
fn assert_bits(got: &[u8], want: &[u8], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: length");
    let wrong: Vec<usize> = (0..got.len()).filter(|&i| got[i] != want[i]).collect();
    assert!(wrong.is_empty(), "{what}: {} wrong bits, first at {:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
}

#[test]
fn psdu_ends_in_its_fcs() {
    let Some(psdu) = psdu() else { return };
    assert!(crc::check_fcs(&psdu));
}

#[test]
fn signal_field() {
    let (Some(plain), Some(coded), Some(interleaved)) =
        (bit_vector("signal_bits.txt"), bit_vector("signal_coded.txt"), bit_vector("signal_interleaved.txt"))
    else {
        return;
    };
    let bits = signal::encode(RATE, 100);
    assert_bits(&bits, &plain, "table I-7");
    assert_bits(&conv::encode(&bits), &coded, "table I-8");
    assert_bits(&tx::code_and_interleave(&bits, CodeRate::Half, 48), &interleaved, "table I-9");
}

#[test]
fn data_field() {
    let (Some(psdu), Some(plain), Some(scrambled), Some(coded), Some(first)) = (
        psdu(),
        bit_vector("data_bits.txt"),
        bit_vector("scrambled_bits.txt"),
        bit_vector("coded_bits.txt"),
        bit_vector("interleaved_symbol1.txt"),
    ) else {
        return;
    };
    let mut data = tx::data_bits(&psdu, RATE);
    assert_bits(&data, &plain, "table I-13");
    // Table I-15 is after the tail has been zeroed again.
    tx::scramble(&mut data, psdu.len(), SEED);
    assert_bits(&data, &scrambled, "table I-15");
    assert_bits(&conv::puncture(&conv::encode(&data), RATE.code_rate()), &coded, "table I-16");
    let interleaved = tx::code_and_interleave(&data, RATE.code_rate(), RATE.n_cbps());
    assert_bits(&interleaved[..RATE.n_cbps()], &first, "table I-19");
}

// ANCHOR: samples
#[test]
fn every_transmitted_sample() {
    let (Some(psdu), Some(want)) = (psdu(), packet()) else { return };
    let got = transmit(&psdu, RATE, TxOptions { scrambler_seed: SEED, window: true });
    assert_eq!(got.len(), want.len());
    // The table is rounded to three decimals.
    let worst = got
        .iter()
        .zip(&want)
        .enumerate()
        .map(|(n, (g, w))| ((g.re - w.re).abs().max((g.im - w.im).abs()), n))
        .fold((0.0f32, 0), |a, b| if b.0 > a.0 { b } else { a });
    assert!(worst.0 <= 0.00101, "tables I-22 to I-30: sample {} is off by {}", worst.1, worst.0);
}
// ANCHOR_END: samples

/// The fixed-point model, which the FPGA logic reproduces bit for bit, also matches the standard's samples.
#[test]
fn fixed_point_samples() {
    let (Some(psdu), Some(want)) = (psdu(), packet()) else { return };
    let got = wifi_phy::fixed::transmit(&psdu, RATE, SEED);
    assert_eq!(got.len(), want.len());
    for (n, (g, w)) in got.iter().zip(&want).enumerate() {
        let g = Cf32::new(f32::from(g[0]), f32::from(g[1])).scale(1.0 / wifi_phy::fixed::ONE as f32);
        // Half of the table's last decimal, and a little for our own rounding.
        assert!((g.re - w.re).abs() <= 0.0011 && (g.im - w.im).abs() <= 0.0011, "sample {n}: {g:?}, {w:?}");
    }
}

#[test]
fn receives_the_standards_samples() {
    let (Some(psdu), Some(packet)) = (psdu(), packet()) else { return };
    let mut samples = vec![Cf32::ZERO; 200];
    samples.extend(&packet);
    samples.extend([Cf32::ZERO; 200]);
    let frames = Receiver::default().receive(&samples);
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    let mut scrambler = Scrambler::new(SEED);
    let after_seven = (0..7).fold(0u8, |state, _| (state << 1) | scrambler.next_bit());
    assert_eq!((frame.rate, frame.fcs_ok, frame.scrambler_state), (RATE, true, after_seven));
    assert_eq!(frame.psdu, psdu);
    assert_eq!(frame.start, 200);
    assert!(frame.cfo_hz.abs() < 500.0, "{}", frame.cfo_hz);
    // Bit helpers agree with the order of the standard's tables.
    assert_eq!(bits::to_bytes(&bits::from_bytes(&psdu)), psdu);
}
