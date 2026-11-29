//! The Viterbi decoder as the FPGA does it: the exact reference for `hdl/rx/wifi_viterbi.v`.
//!
//! It differs from [`crate::viterbi`] in two ways that hardware imposes: the soft values are small integers, and the
//! survivors are remembered only for a limited number of steps. Decisions are traced back block by block while more
//! input arrives.

use crate::conv;

pub const STATES: usize = 64;

/// How far behind the newest step a bit must be before it is decided, and how many bits are decided at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// Steps traced back before the first bit is trusted.
    pub depth: usize,
    /// Bits decided by each traceback.
    pub block: usize,
    /// Start tracing at the state with the best metric, rather than at state zero.
    pub from_best: bool,
}

/// The window of the hardware.
pub const WINDOW: Window = Window { depth: 96, block: 64, from_best: false };

/// The metric that states other than zero start with: more than six steps can make up.
pub const START_PENALTY: i32 = 400;

/// One add-compare-select step: updates the metrics with a pair of soft values and returns one decision bit per new
/// state, naming which of its two predecessors survived. Ties go to the predecessor with the lower number.
pub fn step(metric: &mut [i32; STATES], a: i32, b: i32) -> u64 {
    let old = *metric;
    let mut decisions = 0u64;
    for (new, slot) in metric.iter_mut().enumerate() {
        // new = (input << 5) | (previous >> 1).
        let input = (new >> 5) as u8;
        let low = (new << 1) & (STATES - 1);
        let gain = |previous: usize| {
            let (x, y) = conv::outputs(previous as u8 | (input << 6));
            (if x == 1 { a } else { -a }) + (if y == 1 { b } else { -b })
        };
        let first = old[low] + gain(low);
        let second = old[low | 1] + gain(low | 1);
        *slot = first.max(second);
        if second > first {
            decisions |= 1 << new;
        }
    }
    decisions
}

/// Follows decisions from `state` after step `newest` back to step `oldest`, giving the input bit of each step from
/// `oldest` to `newest`.
fn trace_back(decisions: &[u64], mut state: usize, oldest: usize, newest: usize) -> Vec<u8> {
    let mut bits = vec![0u8; newest + 1 - oldest];
    for t in (oldest..=newest).rev() {
        bits[t - oldest] = (state >> 5) as u8;
        let low = ((decisions[t] >> state) & 1) as usize;
        state = ((state << 1) & (STATES - 1)) | low;
    }
    bits
}

/// Decodes a terminated block: `soft` holds two values per data bit, positive meaning one, and the encoder ends in
/// state zero.
pub fn decode(soft: &[i8], window: Window) -> Vec<u8> {
    let steps = soft.len() / 2;
    let mut metric = [-START_PENALTY; STATES];
    metric[0] = 0;
    let mut decisions = Vec::with_capacity(steps);
    let mut out = Vec::with_capacity(steps);
    for (t, pair) in soft.as_chunks::<2>().0.iter().enumerate() {
        decisions.push(step(&mut metric, i32::from(pair[0]), i32::from(pair[1])));
        // The last step is left to the final traceback, which knows the end state.
        if t + 1 - out.len() == window.depth + window.block && t + 1 < steps {
            let start = if window.from_best {
                // The lowest numbered of the best states.
                (0..STATES).rev().max_by_key(|&s| metric[s]).unwrap_or(0)
            } else {
                0
            };
            let bits = trace_back(&decisions, start, out.len(), t);
            out.extend_from_slice(&bits[..window.block]);
        }
    }
    if out.len() < steps {
        let bits = trace_back(&decisions, 0, out.len(), steps - 1);
        out.extend(bits);
    }
    out
}

/// Rounds a soft value to `bits` bits, symmetric: plus or minus `2^(bits-1) - 1`.
pub fn quantize(value: f32, bits: u32) -> i8 {
    let limit = ((1i32 << (bits - 1)) - 1) as f32;
    value.round().clamp(-limit, limit) as i8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(len: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        let mut bits: Vec<u8> = (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x & 1) as u8
            })
            .collect();
        bits.extend([0; 6]);
        bits
    }

    #[test]
    fn decodes_clean_blocks_of_every_length_around_the_window() {
        for length in (1..400).chain([1000, 5000]) {
            let bits = message(length, 99 + length as u32);
            let soft: Vec<i8> = conv::encode(&bits).iter().map(|&b| if b == 1 { 12 } else { -12 }).collect();
            for from_best in [false, true] {
                assert_eq!(decode(&soft, Window { from_best, ..WINDOW }), bits, "{length}");
            }
        }
    }

    /// With a window longer than the block this is the whole-block decoder, so it must agree with the floating point
    /// one on integer inputs, noisy ones included.
    #[test]
    fn agrees_with_the_full_decoder_when_the_window_is_large() {
        let mut x = 5u32;
        for trial in 0..50 {
            let bits = message(200 + trial, 1000 + trial as u32);
            let soft: Vec<i8> = conv::encode(&bits)
                .iter()
                .map(|&b| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    let noise = (x % 33) as i32 - 16;
                    ((if b == 1 { 6 } else { -6 }) + noise).clamp(-15, 15) as i8
                })
                .collect();
            let float: Vec<f32> = soft.iter().map(|&v| f32::from(v)).collect();
            let huge = Window { depth: 10_000, block: 1, from_best: false };
            assert_eq!(decode(&soft, huge), crate::viterbi::decode(&float, true), "trial {trial}");
        }
    }

    /// The differences between metrics stay small, so the hardware can let them wrap around.
    #[test]
    fn metric_spread_is_bounded() {
        let mut metric = [-START_PENALTY; STATES];
        metric[0] = 0;
        let mut x = 3u32;
        let mut widest = 0;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            // The extremes of five bits, the worst case.
            let value = |bit: u32| if x & bit == 0 { -15 } else { 15 };
            step(&mut metric, value(1), value(2));
            let spread = metric.iter().max().unwrap() - metric.iter().min().unwrap();
            widest = widest.max(spread);
        }
        // Eleven bits compare correctly up to a difference of 1023.
        assert!(widest <= START_PENALTY + 6 * 60, "{widest}");
    }
}
