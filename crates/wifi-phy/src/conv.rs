//! The convolutional code (constraint length 7, generators 133 and 171 octal) and its puncturing (17.3.5.6).

use crate::rate::CodeRate;

/// Generator of output A, bit 6 taking the current input and bit 0 the input six steps ago.
pub const G0: u8 = 0o133;
/// Generator of output B.
pub const G1: u8 = 0o171;

// ANCHOR: outputs
/// The two outputs (A, B) for a seven-bit window whose bit 6 is the current input.
pub fn outputs(window: u8) -> (u8, u8) {
    (((window & G0).count_ones() & 1) as u8, ((window & G1).count_ones() & 1) as u8)
}
// ANCHOR_END: outputs

// ANCHOR: encode
/// Encodes from the zero state at rate 1/2: A then B for each input bit.
pub fn encode(bits: &[u8]) -> Vec<u8> {
    let mut window = 0u8;
    let mut out = Vec::with_capacity(bits.len() * 2);
    for &bit in bits {
        window = (window >> 1) | ((bit & 1) << 6);
        let (a, b) = outputs(window);
        out.push(a);
        out.push(b);
    }
    out
}
// ANCHOR_END: encode

// ANCHOR: pattern
/// Which bits of a rate-1/2 stream are sent, as a repeating pattern (figure 17-9).
pub fn pattern(rate: CodeRate) -> &'static [bool] {
    match rate {
        CodeRate::Half => &[true, true],
        // A0 B0 A1 (B1 stolen)
        CodeRate::TwoThirds => &[true, true, true, false],
        // A0 B0 A1 B2 (B1 and A2 stolen)
        CodeRate::ThreeQuarters => &[true, true, true, false, false, true],
    }
}
// ANCHOR_END: pattern

/// Removes the stolen bits.
pub fn puncture(coded: &[u8], rate: CodeRate) -> Vec<u8> {
    coded.iter().zip(pattern(rate).iter().cycle()).filter_map(|(&b, &keep)| keep.then_some(b)).collect()
}

/// Puts a zero soft value (no information) wherever a bit was stolen, giving back a rate-1/2 stream.
pub fn depuncture(soft: &[f32], rate: CodeRate) -> Vec<f32> {
    let pattern = pattern(rate);
    let mut out = Vec::with_capacity(soft.len() * 2);
    let mut input = soft.iter();
    'outer: loop {
        for &keep in pattern {
            if keep {
                match input.next() {
                    Some(&v) => out.push(v),
                    None => break 'outer,
                }
            } else {
                out.push(0.0);
            }
        }
    }
    // The pattern may end in stolen bits after the last input; the stream always holds whole pairs.
    out.truncate(out.len() & !1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // ANCHOR: free_distance
    /// A wrong generator would most likely lower the code's free distance, which is 10.
    #[test]
    fn free_distance_is_ten() {
        // Shortest path (in output weight) that leaves the zero state and returns to it.
        let mut best = [u32::MAX; 64];
        let weight = |state: usize, bit: u8| {
            let window = (state as u8) | (bit << 6);
            let (a, b) = outputs(window);
            (usize::from(window >> 1), u32::from(a + b))
        };
        let (start, w) = weight(0, 1);
        best[start] = w;
        let mut free = u32::MAX;
        for _ in 0..200 {
            for state in 1..64 {
                if best[state] == u32::MAX {
                    continue;
                }
                for bit in 0..2 {
                    let (next, w) = weight(state, bit);
                    let total = best[state] + w;
                    if next == 0 {
                        free = free.min(total);
                    } else if total < best[next] {
                        best[next] = total;
                    }
                }
            }
        }
        assert_eq!(free, 10);
    }
    // ANCHOR_END: free_distance

    #[test]
    fn depuncture_restores_positions() {
        for rate in [CodeRate::Half, CodeRate::TwoThirds, CodeRate::ThreeQuarters] {
            // 24 inputs are a whole number of every pattern.
            let coded: Vec<u8> = (0..48).map(|i| ((i * 7 + 3) % 5 < 2) as u8).collect();
            let sent = puncture(&coded, rate);
            let soft: Vec<f32> = sent.iter().map(|&b| if b == 1 { 1.0 } else { -1.0 }).collect();
            let back = depuncture(&soft, rate);
            assert_eq!(back.len(), coded.len(), "{rate:?}");
            for (i, (&s, &c)) in back.iter().zip(&coded).enumerate() {
                assert!(s == 0.0 || (s > 0.0) == (c == 1), "{rate:?} bit {i}");
            }
            assert_eq!(back.iter().filter(|&&s| s != 0.0).count(), sent.len());
        }
    }
}
