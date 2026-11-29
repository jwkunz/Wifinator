//! The receiver's bit processing as the FPGA does it: the exact reference for `hdl/rx`.
//!
//! Soft values are 5 bits, -15..=15, one per coded bit, in the order the subcarriers deliver them.

use super::viterbi::{self, WINDOW};
use crate::rate::{CodeRate, Rate};
use crate::scrambler::Scrambler;
use crate::{bits, conv, crc, interleave, signal};

/// Width of a soft value in the hardware.
pub const SOFT_BITS: u32 = 5;

/// Deinterleaves whole symbols, puts zeros where bits were punctured, and keeps the first `steps` pairs.
pub fn depuncture(soft: &[i8], rate: CodeRate, n_cbps: usize, steps: usize) -> Vec<i8> {
    let ordered = interleave::deinterleave(soft, n_cbps);
    let mut input = ordered.iter();
    conv::pattern(rate)
        .iter()
        .cycle()
        .map(|&sent| if sent { input.next().copied() } else { Some(0) })
        .map_while(|v| v)
        .take(2 * steps)
        .collect()
}

/// The 24 decoded bits of the SIGNAL symbol from its 48 soft values.
pub fn signal_bits(soft: &[i8]) -> Vec<u8> {
    viterbi::decode(&depuncture(soft, CodeRate::Half, 48, 24), WINDOW)
}

/// The rate and length in the SIGNAL symbol, if it is valid.
pub fn signal_field(soft: &[i8]) -> Option<(Rate, usize)> {
    signal::decode(&signal_bits(soft))
}

/// What the DATA field's symbols decode to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    pub psdu: Vec<u8>,
    pub fcs_ok: bool,
    /// Whether the first seven bits could come from a scrambler.
    pub scrambler_ok: bool,
}

/// Decodes the soft values of a DATA field of `length` octets: whole symbols, at least as many as the frame needs.
pub fn data(soft: &[i8], rate: Rate, length: usize) -> Data {
    let steps = 16 + 8 * length + 6;
    let pairs = depuncture(soft, rate.code_rate(), rate.n_cbps(), steps);
    assert_eq!(pairs.len(), 2 * steps, "too few symbols");
    let mut decoded = viterbi::decode(&pairs, WINDOW);
    let mut first = [0u8; 7];
    first.copy_from_slice(&decoded[..7]);
    let scrambler = Scrambler::from_first_bits(&first);
    let scrambler_ok = scrambler.is_some();
    decoded[..7].fill(0);
    // With no valid state the hardware's generator stays at zero and leaves the bits as they are.
    if let Some(mut s) = scrambler {
        s.apply(&mut decoded[7..]);
    }
    let psdu = bits::to_bytes(&decoded[16..16 + 8 * length]);
    // The checksum register must end at its fixed value, which needs at least the four octets of a checksum.
    let fcs_ok = crc::residue_ok(&psdu);
    Data { psdu, fcs_ok, scrambler_ok }
}
