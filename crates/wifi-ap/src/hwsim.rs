//! A radio simulated by the Linux module `mac80211_hwsim`.
//!
//! The module creates virtual Wi-Fi devices. A program that registers as their "medium" receives every frame they send
//! and decides who receives what. We register, behave as the air and as our access point's radio at once, and so let
//! real Wi-Fi software (a station run by `wpa_supplicant`) join our network on one computer.
//!
//! The command and attribute numbers below are the module's interface to user programs. Registering needs the
//! `CAP_NET_ADMIN` capability.

use crate::Radio;
use crate::netlink::{self, Message, Received, Socket};
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::os::fd::RawFd;
use wifi_mac::{MacAddr, TxFrame};
use wifi_phy::Rate;

pub const FAMILY: &str = "MAC80211_HWSIM";

pub mod command {
    pub const REGISTER: u8 = 1;
    pub const FRAME: u8 = 2;
    pub const TX_INFO_FRAME: u8 = 3;
}

pub mod attribute {
    pub const ADDR_RECEIVER: u16 = 1;
    pub const ADDR_TRANSMITTER: u16 = 2;
    pub const FRAME: u16 = 3;
    pub const FLAGS: u16 = 4;
    pub const RX_RATE: u16 = 5;
    pub const SIGNAL: u16 = 6;
    pub const TX_INFO: u16 = 7;
    pub const COOKIE: u16 = 8;
    pub const FREQ: u16 = 19;
}

/// Flag in a transmit report: the frame was acknowledged.
pub const TX_STATUS_ACK: u32 = 4;

/// The signal level reported for every frame, in dBm.
const SIGNAL_DBM: i32 = -40;
/// How many rate attempts a transmit report lists.
const RATE_ATTEMPTS: usize = 4;

/// The position of a rate among the module's 2.4 GHz rates, where four 802.11b rates come first.
pub fn rate_index(rate: Rate, frequency_mhz: u32) -> u32 {
    let ofdm = Rate::ALL.iter().position(|&r| r == rate).expect("every rate is listed") as u32;
    if frequency_mhz < 3000 { ofdm + 4 } else { ofdm }
}

/// The protocol, apart from the socket.
#[derive(Debug)]
pub struct Medium {
    family: u16,
    bssid: MacAddr,
    frequency_mhz: u32,
    /// For each station's address, the address of the simulated device it sends from.
    devices: BTreeMap<MacAddr, MacAddr>,
}

/// What a received message leads to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// A message to send back.
    pub reply: Option<Vec<u8>>,
    /// A frame for the access point.
    pub frame: Option<Vec<u8>>,
}

impl Medium {
    pub fn new(family: u16, bssid: MacAddr, frequency_mhz: u32) -> Self {
        Self { family, bssid, frequency_mhz, devices: BTreeMap::new() }
    }

    // ANCHOR: handle
    /// Handles a message from the module: a frame some device sent.
    pub fn handle(&mut self, command: u8, attributes: &[u8]) -> Outcome {
        use attribute as a;
        let find = |kind| netlink::find(attributes, kind);
        let u32_of = |kind| find(kind).and_then(|v| v.first_chunk::<4>()).map(|b| u32::from_ne_bytes(*b));
        if command != command::FRAME {
            return Outcome::default();
        }
        let (Some(device), Some(frame), Some(flags), Some(cookie), Some(attempts)) = (
            find(a::ADDR_TRANSMITTER).and_then(MacAddr::read),
            find(a::FRAME),
            u32_of(a::FLAGS),
            find(a::COOKIE),
            find(a::TX_INFO),
        ) else {
            return Outcome::default();
        };
        // A device on another frequency does not hear us, nor we it.
        let on_channel = u32_of(a::FREQ).is_none_or(|f| f == self.frequency_mhz);
        let to = frame.get(4..).and_then(MacAddr::read);
        let from = frame.get(10..).and_then(MacAddr::read);
        let to_us = on_channel && to == Some(self.bssid);
        let heard = on_channel && to.is_some_and(|t| t == self.bssid || t.is_group());
        if on_channel && let Some(from) = from.filter(|f| !f.is_group()) {
            // Bounded, whatever addresses are made up.
            if self.devices.len() < 64 || self.devices.contains_key(&from) {
                self.devices.insert(from, device);
            }
        }
        // Every frame needs a report, or the sender's queue stalls. One attempt at the first rate was used.
        let mut report_attempts = attempts.to_vec();
        report_attempts.resize(2 * RATE_ATTEMPTS, 0);
        for (i, pair) in report_attempts.chunks_mut(2).enumerate() {
            if i == 0 {
                pair[1] = 1;
            } else {
                // Index -1: not used.
                (pair[0], pair[1]) = (0xff, 0);
            }
        }
        let flags = if to_us { flags | TX_STATUS_ACK } else { flags & !TX_STATUS_ACK };
        let reply = Message::new(self.family, command::TX_INFO_FRAME, false)
            .attribute(a::ADDR_TRANSMITTER, &device.0)
            .u32(a::FLAGS, flags)
            .u32(a::SIGNAL, SIGNAL_DBM as u32)
            .attribute(a::TX_INFO, &report_attempts)
            .attribute(a::COOKIE, cookie)
            .finish();
        Outcome { reply: Some(reply), frame: heard.then(|| frame.to_vec()) }
    }
    // ANCHOR_END: handle

    /// The messages that put a frame on the air, and whether its addressee could hear it.
    pub fn transmit(&self, now: u64, frame: &TxFrame) -> (Vec<Vec<u8>>, bool) {
        use attribute as a;
        let mut bytes = frame.frame.clone();
        let Some(to) = bytes.get(4..).and_then(MacAddr::read) else {
            return (Vec::new(), false);
        };
        // The radio's job: the timestamp of beacons (0x80) and probe responses (0x50).
        if matches!(bytes.first(), Some(0x80 | 0x50)) && bytes.len() >= 32 {
            bytes[24..32].copy_from_slice(&now.to_le_bytes());
        }
        let receivers: Vec<MacAddr> = if to.is_group() {
            let mut all: Vec<MacAddr> = self.devices.values().copied().collect();
            all.sort_unstable();
            all.dedup();
            all
        } else {
            self.devices.get(&to).copied().into_iter().collect()
        };
        let messages = receivers
            .iter()
            .map(|device| {
                Message::new(self.family, command::FRAME, false)
                    .attribute(a::ADDR_RECEIVER, &device.0)
                    .attribute(a::FRAME, &bytes)
                    .u32(a::RX_RATE, rate_index(frame.rate, self.frequency_mhz))
                    .u32(a::SIGNAL, SIGNAL_DBM as u32)
                    .u32(a::FREQ, self.frequency_mhz)
                    .finish()
            })
            .collect();
        let heard = !receivers.is_empty();
        (messages, heard)
    }
}

/// The simulated radio.
pub struct Hwsim {
    socket: Socket,
    medium: Medium,
    waiting: VecDeque<Vec<u8>>,
    buffer: Box<[u8]>,
}

impl Hwsim {
    /// Registers as the medium of the module's devices.
    pub fn open(bssid: MacAddr, frequency_mhz: u32) -> io::Result<Self> {
        let socket = Socket::open()?;
        let family = socket
            .family(FAMILY)
            .map_err(|e| io::Error::new(e.kind(), format!("no {FAMILY} (is mac80211_hwsim loaded?): {e}")))?;
        socket
            .request(Message::new(family, command::REGISTER, true))
            .map_err(|e| io::Error::new(e.kind(), format!("cannot register as the medium (are you root?): {e}")))?;
        Ok(Self {
            socket,
            medium: Medium::new(family, bssid, frequency_mhz),
            waiting: VecDeque::new(),
            buffer: vec![0; 16384].into_boxed_slice(),
        })
    }

    /// Reads what the module has sent and answers it.
    fn pump(&mut self) -> io::Result<()> {
        let Some(datagram) = self.socket.receive(&mut self.buffer, false)? else {
            return Ok(());
        };
        for received in netlink::messages(datagram) {
            if let Received::Message { command, attributes, .. } = received {
                let outcome = self.medium.handle(command, attributes);
                if let Some(reply) = outcome.reply {
                    self.socket.send(&reply)?;
                }
                self.waiting.extend(outcome.frame);
            }
        }
        Ok(())
    }
}

impl Radio for Hwsim {
    fn descriptor(&self) -> RawFd {
        self.socket.descriptor()
    }

    fn receive(&mut self) -> io::Result<Option<Vec<u8>>> {
        if self.waiting.is_empty() {
            self.pump()?;
        }
        Ok(self.waiting.pop_front())
    }

    fn transmit(&mut self, now: u64, frame: &TxFrame) -> io::Result<Option<bool>> {
        let (messages, heard) = self.medium.transmit(now, frame);
        for message in messages {
            self.socket.send(&message)?;
        }
        Ok(Some(heard))
    }
}
