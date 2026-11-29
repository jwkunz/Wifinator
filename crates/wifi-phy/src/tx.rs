//! The transmitter: PSDU to baseband samples (17.3.2.2).

use crate::complex::Cf32;
use crate::ofdm::{self, SYMBOL};
use crate::rate::{CodeRate, Rate};
use crate::scrambler::Scrambler;
use crate::{MAX_PSDU, bits, conv, interleave, preamble, signal};

/// How to build a PPDU.
#[derive(Clone, Copy, Debug)]
pub struct TxOptions {
    /// Initial scrambler state, 1..=127 (x7 in bit 6). The standard asks for a pseudorandom value per frame.
    pub scrambler_seed: u8,
    /// Smooth the section boundaries as in the standard's example (17.3.2.5): each section starts and ends with a
    /// half-weighted sample that overlaps its neighbour. The output is then one sample longer.
    pub window: bool,
}

impl Default for TxOptions {
    fn default() -> Self {
        Self { scrambler_seed: 0x5d, window: true }
    }
}

/// The scrambled DATA field: SERVICE, PSDU, tail and pad bits (17.3.5).
pub fn data_bits(psdu: &[u8], rate: Rate) -> Vec<u8> {
    let n = rate.data_symbols(psdu.len()) * rate.n_dbps();
    let mut data = Vec::with_capacity(n);
    data.extend([0u8; 16]);
    bits::push_bytes(&mut data, psdu);
    data.resize(n, 0);
    data
}

/// Scrambles a DATA field and zeroes the six tail bits again (17.3.5.3).
pub fn scramble(data: &mut [u8], psdu_len: usize, seed: u8) {
    Scrambler::new(seed).apply(data);
    let tail = 16 + 8 * psdu_len;
    data[tail..tail + 6].fill(0);
}

/// Convolutional code, puncturing and interleaving of a whole field.
pub fn code_and_interleave(data: &[u8], code_rate: CodeRate, n_cbps: usize) -> Vec<u8> {
    interleave::interleave(&conv::puncture(&conv::encode(data), code_rate), n_cbps)
}

// ANCHOR: symbols
/// The frequency-domain symbols of a PPDU after the preamble: SIGNAL first, then DATA.
pub fn symbols(psdu: &[u8], rate: Rate, scrambler_seed: u8) -> Vec<[Cf32; 64]> {
    let signal_bits = code_and_interleave(&signal::encode(rate, psdu.len()), CodeRate::Half, 48);
    let mut data = data_bits(psdu, rate);
    scramble(&mut data, psdu.len(), scrambler_seed);
    let coded = code_and_interleave(&data, rate.code_rate(), rate.n_cbps());

    let bpsk = crate::mapping::Modulation::Bpsk;
    let signal_points: Vec<Cf32> = signal_bits.iter().map(|b| bpsk.map(std::slice::from_ref(b))).collect();
    let mut out = vec![ofdm::frequency_symbol(&signal_points, 0)];
    for (n, block) in coded.chunks_exact(rate.n_cbps()).enumerate() {
        let points: Vec<Cf32> = block.chunks_exact(rate.n_bpsc()).map(|b| rate.modulation().map(b)).collect();
        out.push(ofdm::frequency_symbol(&points, n + 1));
    }
    out
}
// ANCHOR_END: symbols

/// Appends a section whose first sample coincides with the sample after the last one appended so far.
fn append_section(out: &mut Vec<Cf32>, section: &[Cf32], after: Cf32, window: bool) {
    if !window {
        out.extend_from_slice(section);
        return;
    }
    // `after` is the section's periodic continuation, the extra sample that overlaps the next section.
    match out.last_mut() {
        Some(last) => *last += section[0].scale(0.5),
        None => out.push(section[0].scale(0.5)),
    }
    out.extend_from_slice(&section[1..]);
    out.push(after.scale(0.5));
}

// ANCHOR: transmit
/// The samples of a PPDU carrying `psdu`, which includes the FCS.
///
/// The average power of the result is about 52/4096 (the transform is scaled by 1/64, as in the standard's example).
///
/// # Panics
///
/// If the PSDU is empty or longer than [`MAX_PSDU`], or the seed is zero.
pub fn transmit(psdu: &[u8], rate: Rate, options: TxOptions) -> Vec<Cf32> {
    assert!(!psdu.is_empty() && psdu.len() <= MAX_PSDU, "PSDU of {} octets", psdu.len());
    assert!(options.scrambler_seed & 0x7f != 0, "the scrambler seed must not be zero");
    let symbols = symbols(psdu, rate, options.scrambler_seed);
    let mut out = Vec::with_capacity(preamble::PREAMBLE + symbols.len() * SYMBOL + 1);

    let short = preamble::short_field();
    append_section(&mut out, &short, short[preamble::SHORT % 64], options.window);
    let long = preamble::long_field();
    // The long field is a 32-sample guard and two periods; it continues with the start of a third.
    append_section(&mut out, &long, long[32], options.window);
    for symbol in &symbols {
        let t = ofdm::time_symbol(symbol);
        append_section(&mut out, &t, t[ofdm::CP], options.window);
    }
    out
}
// ANCHOR_END: transmit
