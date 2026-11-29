//! Reference model of the IEEE 802.11 OFDM PHY (IEEE Std 802.11-2016 clause 17, and its use at 2.4 GHz in clause 18):
//! 20 MHz channels, 6 to 54 Mb/s.
//!
//! This model is floating point and processes whole buffers. It is what the FPGA logic is checked against, so each
//! step of the encoding and decoding is a public function whose output can be compared.
//!
//! Samples are complex baseband at [`SAMPLE_RATE`]. Nothing here depends on the carrier frequency.

pub mod bits;
pub mod complex;
pub mod conv;
pub mod crc;
pub mod fft;
pub mod fixed;
pub mod interleave;
pub mod mapping;
pub mod ofdm;
pub mod preamble;
pub mod rate;
pub mod rx;
pub mod scrambler;
pub mod signal;
pub mod tx;
pub mod viterbi;

pub use complex::Cf32;
pub use rate::Rate;
pub use rx::{Receiver, RxError, RxFrame};
pub use tx::{TxOptions, transmit};

/// Complex samples per second of a 20 MHz channel.
pub const SAMPLE_RATE: f32 = 20.0e6;

/// The longest PSDU the 12-bit LENGTH field can announce, in octets.
pub const MAX_PSDU: usize = 4095;
