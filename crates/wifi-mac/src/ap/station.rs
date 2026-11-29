//! What the access point knows about one station.

use super::rate::RateControl;
use crate::MacAddr;
use crate::data::Ethernet;
use crate::security::authenticator::Authenticator;
use std::collections::VecDeque;

/// The pairwise key and the packet numbers that go with it.
pub(super) struct Keys {
    pub tk: [u8; 16],
    /// The packet number of the last frame we sent.
    pub tx_pn: u64,
    /// The last packet number accepted, per traffic identifier; the extra one is for frames without one.
    pub rx_pn: [u64; 17],
}

pub(super) struct Station {
    pub address: MacAddr,
    /// The association identifier, once associated.
    pub aid: Option<u16>,
    pub handshake: Option<Authenticator>,
    pub keys: Option<Keys>,
    /// Whether data traffic is allowed: after association on an open network, after the handshake on a protected one.
    pub authorized: bool,
    /// The station is dozing: hold its frames back.
    pub power_save: bool,
    /// Frames held back.
    pub queue: VecDeque<Ethernet>,
    pub last_heard: u64,
    /// The sequence control field of the last individually addressed frame, to drop repeats.
    pub last_sequence: [Option<u16>; 18],
    pub rate: RateControl,
}

impl Station {
    pub fn new(address: MacAddr, now: u64) -> Self {
        Self {
            address,
            aid: None,
            handshake: None,
            keys: None,
            authorized: false,
            power_save: false,
            queue: VecDeque::new(),
            last_heard: now,
            last_sequence: [None; 18],
            rate: RateControl::new(Vec::new()),
        }
    }
}
