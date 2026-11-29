//! The SIGNAL field: rate and length (17.3.4).

use crate::rate::Rate;

/// The 24 bits of the SIGNAL field, in transmit order.
///
/// # Panics
///
/// If `length` does not fit in twelve bits.
pub fn encode(rate: Rate, length: usize) -> [u8; 24] {
    assert!(length <= crate::MAX_PSDU);
    let mut bits = [0u8; 24];
    for (i, bit) in bits.iter_mut().take(4).enumerate() {
        *bit = (rate.signal_bits() >> i) & 1;
    }
    for i in 0..12 {
        bits[5 + i] = ((length >> i) & 1) as u8;
    }
    bits[17] = bits[..17].iter().sum::<u8>() & 1;
    bits
}

/// The rate and length of a decoded SIGNAL field, if its parity is even, its rate exists and its length is not
/// zero. The reserved bit is ignored.
pub fn decode(bits: &[u8]) -> Option<(Rate, usize)> {
    if bits.len() < 18 || bits[..18].iter().sum::<u8>() & 1 != 0 {
        return None;
    }
    let rate = Rate::from_signal_bits(bits[..4].iter().enumerate().fold(0, |a, (i, &b)| a | (b << i)))?;
    let length = (0..12).fold(0usize, |a, i| a | (usize::from(bits[5 + i]) << i));
    (length > 0).then_some((rate, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_parity() {
        for rate in Rate::ALL {
            for length in [1, 14, 100, 1536, 4095] {
                let mut bits = encode(rate, length);
                assert_eq!(decode(&bits), Some((rate, length)));
                bits[9] ^= 1;
                assert_eq!(decode(&bits), None, "one wrong bit breaks the parity");
            }
        }
    }
}
