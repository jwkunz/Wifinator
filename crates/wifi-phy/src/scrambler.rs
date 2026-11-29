//! The length-127 scrambler, x^7 + x^4 + 1 (17.3.5.5, figure 17-7).

/// The scrambler's seven-bit state: bit 0 is x1, bit 6 is x7.
#[derive(Clone, Copy, Debug)]
pub struct Scrambler {
    state: u8,
}

impl Scrambler {
    /// A scrambler in the given initial state (x7..x1 as bits 6..0). The state must not be zero, which would
    /// produce only zeros.
    pub fn new(state: u8) -> Self {
        debug_assert!(state & 0x7f != 0);
        Self { state: state & 0x7f }
    }

    // ANCHOR: next_bit
    /// The next bit of the scrambling sequence.
    pub fn next_bit(&mut self) -> u8 {
        let bit = ((self.state >> 6) ^ (self.state >> 3)) & 1;
        self.state = ((self.state << 1) | bit) & 0x7f;
        bit
    }
    // ANCHOR_END: next_bit

    /// Scrambles (or descrambles) bits in place.
    pub fn apply(&mut self, bits: &mut [u8]) {
        for b in bits {
            *b ^= self.next_bit();
        }
    }

    // ANCHOR: recover
    /// The scrambler as it is after the first seven bits of a received DATA field. Those bits were sent as zeros
    /// (17.3.5.2), so they are the first seven bits of the sequence, which are also its state. `None` if they are
    /// all zero, which no scrambler produces.
    pub fn from_first_bits(first: &[u8; 7]) -> Option<Self> {
        let state = first.iter().fold(0u8, |acc, b| (acc << 1) | (b & 1));
        (state != 0).then_some(Self { state })
    }
    // ANCHOR_END: recover
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_ones_sequence_is_the_standards() {
        // 17.3.5.5, leftmost used first.
        let want = "00001110 11110010 11001001 00000010 00100110 00101110 10110110 00001100 11010100 11100111 \
                    10110100 00101010 11111010 01010001 10111000 1111111";
        let want: Vec<u8> = want.chars().filter(|c| !c.is_whitespace()).map(|c| u8::from(c == '1')).collect();
        assert_eq!(want.len(), 127);
        let mut s = Scrambler::new(0x7f);
        let got: Vec<u8> = (0..254).map(|_| s.next_bit()).collect();
        assert_eq!(&got[..127], &want[..]);
        assert_eq!(&got[127..], &want[..], "the period is 127");
    }

    #[test]
    fn state_is_recovered_from_the_first_seven_bits() {
        for seed in 1..128u8 {
            let mut tx = Scrambler::new(seed);
            let first: [u8; 7] = std::array::from_fn(|_| tx.next_bit());
            let mut rx = Scrambler::from_first_bits(&first).unwrap();
            for _ in 0..200 {
                assert_eq!(tx.next_bit(), rx.next_bit(), "seed {seed}");
            }
        }
        assert!(Scrambler::from_first_bits(&[0; 7]).is_none());
    }
}
