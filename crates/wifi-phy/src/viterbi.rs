//! Soft-decision Viterbi decoding with traceback over the whole block.
//!
//! Soft values are positive for a coded one and negative for a coded zero, larger meaning more certain; zero means
//! nothing is known (a punctured bit).

use crate::conv;

const STATES: usize = 64;

// ANCHOR: decode
/// Decodes `soft` (two values per data bit, A then B) from the zero state.
///
/// With `terminated`, the encoder is known to end in the zero state (the tail bits were included); otherwise the
/// best final state is taken.
pub fn decode(soft: &[f32], terminated: bool) -> Vec<u8> {
    let steps = soft.len() / 2;
    // The state holds the last six inputs, the newest in bit 5. Branch outputs for (state, input):
    let branch: [[(u8, u8); 2]; STATES] =
        std::array::from_fn(|s| std::array::from_fn(|bit| conv::outputs(s as u8 | ((bit as u8) << 6))));

    let mut metric = [f32::NEG_INFINITY; STATES];
    metric[0] = 0.0;
    // For each step, one bit per new state: which of its two predecessors survived.
    let mut survivors = Vec::with_capacity(steps);
    for pair in soft.as_chunks::<2>().0 {
        let (la, lb) = (pair[0], pair[1]);
        let gain = |(a, b): (u8, u8)| (if a == 1 { la } else { -la }) + (if b == 1 { lb } else { -lb });
        let mut next = [f32::NEG_INFINITY; STATES];
        let mut word = 0u64;
        for (new, slot) in next.iter_mut().enumerate() {
            // new = (bit << 5) | (old >> 1), so the two predecessors differ only in their lowest bit.
            let bit = new >> 5;
            let low = (new << 1) & (STATES - 1);
            let m0 = metric[low] + gain(branch[low][bit]);
            let m1 = metric[low | 1] + gain(branch[low | 1][bit]);
            if m1 > m0 {
                *slot = m1;
                word |= 1 << new;
            } else {
                *slot = m0;
            }
        }
        // Keep the numbers near zero over long blocks.
        let top = next.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for v in &mut next {
            *v -= top;
        }
        metric = next;
        survivors.push(word);
    }

    let mut state =
        if terminated { 0 } else { (0..STATES).max_by(|&a, &b| metric[a].total_cmp(&metric[b])).unwrap_or(0) };
    let mut bits = vec![0u8; steps];
    for step in (0..steps).rev() {
        bits[step] = (state >> 5) as u8;
        let low = ((survivors[step] >> state) & 1) as usize;
        state = ((state << 1) & (STATES - 1)) | low;
    }
    bits
}
// ANCHOR_END: decode

#[cfg(test)]
mod tests {
    use super::*;

    fn soft_of(coded: &[u8]) -> Vec<f32> {
        coded.iter().map(|&b| if b == 1 { 1.0 } else { -1.0 }).collect()
    }

    fn message(len: usize) -> Vec<u8> {
        let mut x = 0x2545_f491u32;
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
    fn decodes_a_clean_block() {
        let bits = message(500);
        assert_eq!(decode(&soft_of(&conv::encode(&bits)), true), bits);
        assert_eq!(decode(&soft_of(&conv::encode(&bits)), false), bits);
    }

    #[test]
    fn corrects_scattered_errors() {
        let bits = message(500);
        let mut soft = soft_of(&conv::encode(&bits));
        // Free distance 10: four wrong bits far enough apart are always corrected.
        for i in (7..soft.len()).step_by(41) {
            soft[i] = -soft[i];
        }
        assert_eq!(decode(&soft, true), bits);
    }
}
