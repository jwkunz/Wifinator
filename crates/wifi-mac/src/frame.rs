//! The MAC header (9.2, 9.3).

use crate::MacAddr;

/// Length of the header of a management or three-address data frame.
pub const HEADER: usize = 24;

/// Frame types (table 9-1).
pub const MANAGEMENT: u8 = 0;
pub const CONTROL: u8 = 1;
pub const DATA: u8 = 2;

/// Management subtypes.
pub const ASSOCIATION_REQUEST: u8 = 0;
pub const ASSOCIATION_RESPONSE: u8 = 1;
pub const REASSOCIATION_REQUEST: u8 = 2;
pub const REASSOCIATION_RESPONSE: u8 = 3;
pub const PROBE_REQUEST: u8 = 4;
pub const PROBE_RESPONSE: u8 = 5;
pub const BEACON: u8 = 8;
pub const DISASSOCIATION: u8 = 10;
pub const AUTHENTICATION: u8 = 11;
pub const DEAUTHENTICATION: u8 = 12;

/// Control subtype.
pub const PS_POLL: u8 = 10;

/// Data subtypes are bit fields: bit 2 means no data, bit 3 means a QoS control field.
pub const DATA_PLAIN: u8 = 0;
pub const DATA_NULL: u8 = 4;
pub const DATA_QOS_BIT: u8 = 8;

/// The Frame Control field (9.2.4.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameControl(pub u16);

impl FrameControl {
    pub const TO_DS: u16 = 1 << 8;
    pub const FROM_DS: u16 = 1 << 9;
    pub const MORE_FRAGMENTS: u16 = 1 << 10;
    pub const RETRY: u16 = 1 << 11;
    pub const POWER_MANAGEMENT: u16 = 1 << 12;
    pub const MORE_DATA: u16 = 1 << 13;
    pub const PROTECTED: u16 = 1 << 14;
    pub const ORDER: u16 = 1 << 15;

    pub fn new(kind: u8, subtype: u8) -> Self {
        Self((u16::from(kind) << 2) | (u16::from(subtype) << 4))
    }

    pub fn version(self) -> u8 {
        (self.0 & 3) as u8
    }

    pub fn kind(self) -> u8 {
        ((self.0 >> 2) & 3) as u8
    }

    pub fn subtype(self) -> u8 {
        ((self.0 >> 4) & 15) as u8
    }

    pub fn has(self, flag: u16) -> bool {
        self.0 & flag != 0
    }

    pub fn with(self, flag: u16) -> Self {
        Self(self.0 | flag)
    }

    pub fn is_qos_data(self) -> bool {
        self.kind() == DATA && self.subtype() & DATA_QOS_BIT != 0
    }
}

// ANCHOR: header
/// The header of a management frame or of a data frame with three addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub control: FrameControl,
    pub duration: u16,
    /// The receiver.
    pub address1: MacAddr,
    /// The transmitter.
    pub address2: MacAddr,
    pub address3: MacAddr,
    /// Fragment number in the low four bits, sequence number above.
    pub sequence_control: u16,
    pub qos: Option<u16>,
}
// ANCHOR_END: header

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

impl Header {
    pub fn new(control: FrameControl, address1: MacAddr, address2: MacAddr, address3: MacAddr) -> Self {
        Self { control, duration: 0, address1, address2, address3, sequence_control: 0, qos: None }
    }

    /// Splits a management or data frame into its header and body. `None` for anything else: other versions, control
    /// frames, four addresses, an HT control field, or too few octets.
    pub fn parse(frame: &[u8]) -> Option<(Header, &[u8])> {
        let control = FrameControl(u16_at(frame, 0)?);
        if control.version() != 0 || !matches!(control.kind(), MANAGEMENT | DATA) {
            return None;
        }
        if control.has(FrameControl::TO_DS) && control.has(FrameControl::FROM_DS) {
            return None;
        }
        // In management and QoS data frames this bit announces four more header octets.
        if control.has(FrameControl::ORDER) && (control.kind() == MANAGEMENT || control.is_qos_data()) {
            return None;
        }
        let mut header = Header {
            control,
            duration: u16_at(frame, 2)?,
            address1: MacAddr::read(frame.get(4..)?)?,
            address2: MacAddr::read(frame.get(10..)?)?,
            address3: MacAddr::read(frame.get(16..)?)?,
            sequence_control: u16_at(frame, 22)?,
            qos: None,
        };
        let mut length = HEADER;
        if control.is_qos_data() {
            header.qos = Some(u16_at(frame, HEADER)?);
            length += 2;
        }
        Some((header, &frame[length..]))
    }

    /// The header's octets.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + 2);
        out.extend(self.control.0.to_le_bytes());
        out.extend(self.duration.to_le_bytes());
        out.extend(self.address1.0);
        out.extend(self.address2.0);
        out.extend(self.address3.0);
        out.extend(self.sequence_control.to_le_bytes());
        if let Some(qos) = self.qos {
            out.extend(qos.to_le_bytes());
        }
        out
    }

    pub fn fragment_number(&self) -> u8 {
        (self.sequence_control & 15) as u8
    }

    /// The traffic identifier of a QoS data frame.
    pub fn tid(&self) -> Option<u8> {
        self.qos.map(|q| (q & 15) as u8)
    }
}

/// A PS-Poll control frame (9.3.1.5): a dozing station asks for one buffered frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsPoll {
    pub association_id: u16,
    pub bssid: MacAddr,
    pub transmitter: MacAddr,
}

impl PsPoll {
    pub fn parse(frame: &[u8]) -> Option<PsPoll> {
        let control = FrameControl(u16_at(frame, 0)?);
        if control.version() != 0 || control.kind() != CONTROL || control.subtype() != PS_POLL {
            return None;
        }
        Some(PsPoll {
            association_id: u16_at(frame, 2)? & 0x3fff,
            bssid: MacAddr::read(frame.get(4..)?)?,
            transmitter: MacAddr::read(frame.get(10..)?)?,
        })
    }
}
