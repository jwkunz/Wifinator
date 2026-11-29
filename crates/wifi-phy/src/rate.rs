//! The eight rates and their parameters (tables 17-4 and 17-6).

use crate::mapping::Modulation;

/// Coding rate of the convolutional code after puncturing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeRate {
    Half,
    TwoThirds,
    ThreeQuarters,
}

/// A data rate of a 20 MHz channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rate {
    Mbps6,
    Mbps9,
    Mbps12,
    Mbps18,
    Mbps24,
    Mbps36,
    Mbps48,
    Mbps54,
}

impl Rate {
    /// All rates, slowest first.
    pub const ALL: [Rate; 8] =
        [Rate::Mbps6, Rate::Mbps9, Rate::Mbps12, Rate::Mbps18, Rate::Mbps24, Rate::Mbps36, Rate::Mbps48, Rate::Mbps54];

    pub fn mbps(self) -> u32 {
        match self {
            Rate::Mbps6 => 6,
            Rate::Mbps9 => 9,
            Rate::Mbps12 => 12,
            Rate::Mbps18 => 18,
            Rate::Mbps24 => 24,
            Rate::Mbps36 => 36,
            Rate::Mbps48 => 48,
            Rate::Mbps54 => 54,
        }
    }

    pub fn from_mbps(mbps: u32) -> Option<Rate> {
        Rate::ALL.into_iter().find(|r| r.mbps() == mbps)
    }

    pub fn modulation(self) -> Modulation {
        match self {
            Rate::Mbps6 | Rate::Mbps9 => Modulation::Bpsk,
            Rate::Mbps12 | Rate::Mbps18 => Modulation::Qpsk,
            Rate::Mbps24 | Rate::Mbps36 => Modulation::Qam16,
            Rate::Mbps48 | Rate::Mbps54 => Modulation::Qam64,
        }
    }

    pub fn code_rate(self) -> CodeRate {
        match self {
            Rate::Mbps6 | Rate::Mbps12 | Rate::Mbps24 => CodeRate::Half,
            Rate::Mbps48 => CodeRate::TwoThirds,
            Rate::Mbps9 | Rate::Mbps18 | Rate::Mbps36 | Rate::Mbps54 => CodeRate::ThreeQuarters,
        }
    }

    /// Coded bits per subcarrier, N_BPSC.
    pub fn n_bpsc(self) -> usize {
        self.modulation().bits()
    }

    /// Coded bits per OFDM symbol, N_CBPS.
    pub fn n_cbps(self) -> usize {
        48 * self.n_bpsc()
    }

    /// Data bits per OFDM symbol, N_DBPS.
    pub fn n_dbps(self) -> usize {
        self.mbps() as usize * 4
    }

    /// The RATE field of the SIGNAL symbol: R1 in bit 0 to R4 in bit 3, so that bit 0 is sent first.
    pub fn signal_bits(self) -> u8 {
        // Written as in table 17-6, R1 first.
        let r1_to_r4: [u8; 4] = match self {
            Rate::Mbps6 => [1, 1, 0, 1],
            Rate::Mbps9 => [1, 1, 1, 1],
            Rate::Mbps12 => [0, 1, 0, 1],
            Rate::Mbps18 => [0, 1, 1, 1],
            Rate::Mbps24 => [1, 0, 0, 1],
            Rate::Mbps36 => [1, 0, 1, 1],
            Rate::Mbps48 => [0, 0, 0, 1],
            Rate::Mbps54 => [0, 0, 1, 1],
        };
        r1_to_r4.iter().enumerate().fold(0, |acc, (i, b)| acc | (b << i))
    }

    pub fn from_signal_bits(bits: u8) -> Option<Rate> {
        Rate::ALL.into_iter().find(|r| r.signal_bits() == bits)
    }

    // ANCHOR: data_symbols
    /// OFDM data symbols needed for a PSDU of `length` octets (equation 17-11).
    pub fn data_symbols(self, length: usize) -> usize {
        (16 + 8 * length + 6).div_ceil(self.n_dbps())
    }
    // ANCHOR_END: data_symbols

    /// Duration of a whole PPDU in microseconds, without the 6 us signal extension used at 2.4 GHz.
    pub fn duration_us(self, length: usize) -> u32 {
        20 + 4 * self.data_symbols(length) as u32
    }
}
