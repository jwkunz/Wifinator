//! The upper MAC of an IEEE 802.11 access point: everything without a microsecond deadline.
//!
//! Nothing here does input or output. Frames and the time go in, frames and events come out ([`ap::Ap`]), so the
//! whole protocol can be tested on any computer. Acknowledgements, retries, channel access, the frame check sequence,
//! the duration field and the beacon's timestamp belong to the radio underneath.
//!
//! Frames here have no FCS. Clause numbers refer to IEEE Std 802.11-2016.

pub mod addr;
pub mod ap;
pub mod data;
pub mod elements;
pub mod frame;
pub mod mgmt;
pub mod security;

pub use addr::MacAddr;
pub use ap::{Ap, Config, Event, Output, Security, TxFrame};

/// A source of unpredictable bytes, for nonces and group keys. It must be cryptographically strong outside tests.
pub trait Random {
    fn fill(&mut self, bytes: &mut [u8]);
}
