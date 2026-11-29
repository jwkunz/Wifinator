//! The bodies of management frames an access point sends and receives (9.3.3).

use crate::elements::{self, push};
use wifi_phy::Rate;

/// Status codes (table 9-46).
pub mod status {
    pub const SUCCESS: u16 = 0;
    pub const UNSPECIFIED: u16 = 1;
    pub const UNSUPPORTED_AUTH_ALGORITHM: u16 = 13;
    pub const TOO_MANY_STATIONS: u16 = 17;
    pub const BASIC_RATES_UNSUPPORTED: u16 = 18;
    pub const INVALID_ELEMENT: u16 = 40;
    pub const INVALID_GROUP_CIPHER: u16 = 41;
    pub const INVALID_PAIRWISE_CIPHER: u16 = 42;
    pub const INVALID_AKM: u16 = 43;
    pub const UNSUPPORTED_RSN_VERSION: u16 = 44;
    pub const INVALID_RSN_CAPABILITIES: u16 = 45;
}

/// Reason codes (table 9-45).
pub mod reason {
    pub const UNSPECIFIED: u16 = 1;
    pub const PREVIOUS_AUTHENTICATION_INVALID: u16 = 2;
    pub const LEAVING: u16 = 3;
    pub const INACTIVITY: u16 = 4;
    pub const CLASS3_FROM_UNASSOCIATED: u16 = 7;
    pub const NOT_AUTHENTICATED: u16 = 9;
    pub const HANDSHAKE_TIMEOUT: u16 = 15;
    pub const HANDSHAKE_ELEMENT_DIFFERS: u16 = 17;
}

/// Capability Information bits (9.4.1.4).
pub mod capability {
    pub const ESS: u16 = 1 << 0;
    pub const PRIVACY: u16 = 1 << 4;
    pub const SHORT_SLOT_TIME: u16 = 1 << 10;
}

/// The authentication algorithm "open system".
pub const OPEN_SYSTEM: u16 = 0;

/// Rates of the network that every member must support: the mandatory OFDM rates.
pub const BASIC_RATES: [Rate; 3] = [Rate::Mbps6, Rate::Mbps12, Rate::Mbps24];

/// A rate as in the Supported Rates element: units of 500 kb/s, bit 7 marking a basic rate.
fn rate_octet(rate: Rate) -> u8 {
    let basic = if BASIC_RATES.contains(&rate) { 0x80 } else { 0 };
    (rate.mbps() * 2) as u8 | basic
}

/// The OFDM rates a station lists in its rate elements, slowest first. Other rates (802.11b) are ignored.
pub fn rates_of(elements_of_frame: &[u8]) -> Vec<Rate> {
    let listed: Vec<u8> = [elements::SUPPORTED_RATES, elements::EXTENDED_SUPPORTED_RATES]
        .iter()
        .filter_map(|&id| elements::find(elements_of_frame, id))
        .flatten()
        .map(|r| r & 0x7f)
        .collect();
    Rate::ALL.into_iter().filter(|r| listed.contains(&((r.mbps() * 2) as u8))).collect()
}

/// What beacons and probe responses describe.
#[derive(Clone, Copy, Debug)]
pub struct Network<'a> {
    pub ssid: &'a [u8],
    /// Interval between beacons in time units of 1024 us.
    pub beacon_interval: u16,
    pub capability: u16,
    /// The channel number, for frequencies that have one.
    pub channel: Option<u8>,
    /// The security element, with its identifier and length.
    pub rsn: Option<&'a [u8]>,
}

/// The traffic indication map of a beacon (9.4.2.6).
#[derive(Clone, Debug, Default)]
pub struct Tim {
    pub dtim_count: u8,
    pub dtim_period: u8,
    /// Group frames follow this beacon.
    pub group: bool,
    /// Association identifiers with buffered frames.
    pub stations: Vec<u16>,
}

impl Tim {
    // ANCHOR: tim
    pub fn body(&self) -> Vec<u8> {
        let mut bitmap = [0u8; 251];
        for &aid in &self.stations {
            if let Some(octet) = bitmap.get_mut(usize::from(aid / 8)) {
                *octet |= 1 << (aid % 8);
            }
        }
        // Only the non-zero part is sent, starting at an even octet.
        let first = bitmap.iter().position(|&b| b != 0);
        let (start, end) = match first {
            Some(first) => (first & !1, bitmap.iter().rposition(|&b| b != 0).expect("found above") + 1),
            None => (0, 1),
        };
        // The offset is start / 2 in bits 1 to 7, which is start itself.
        let control = u8::from(self.group) | start as u8;
        let mut out = vec![self.dtim_count, self.dtim_period, control];
        out.extend(&bitmap[start..end]);
        out
    }
    // ANCHOR_END: tim
}

/// The body of a beacon (with `tim`) or of a probe response (without). The timestamp is zero: the radio writes it as
/// the frame is sent.
pub fn beacon(network: &Network<'_>, tim: Option<&Tim>) -> Vec<u8> {
    let mut out = vec![0u8; 8];
    out.extend(network.beacon_interval.to_le_bytes());
    out.extend(network.capability.to_le_bytes());
    push(&mut out, elements::SSID, network.ssid);
    push(&mut out, elements::SUPPORTED_RATES, &Rate::ALL.map(rate_octet));
    if let Some(channel) = network.channel {
        push(&mut out, elements::DS_PARAMETER_SET, &[channel]);
    }
    if let Some(tim) = tim {
        push(&mut out, elements::TIM, &tim.body());
    }
    // No 802.11b stations present, no protection.
    push(&mut out, elements::ERP, &[0]);
    if let Some(rsn) = network.rsn {
        out.extend(rsn);
    }
    out
}

pub fn authentication(algorithm: u16, sequence: u16, status: u16) -> Vec<u8> {
    [algorithm, sequence, status].iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// An association or reassociation response. `association_id` is zero when refusing.
pub fn association_response(capability: u16, status: u16, association_id: u16) -> Vec<u8> {
    // The two top bits of the identifier field are set when an identifier is given.
    let aid = if status == status::SUCCESS { association_id | 0xc000 } else { 0 };
    let mut out: Vec<u8> = [capability, status, aid].iter().flat_map(|v| v.to_le_bytes()).collect();
    push(&mut out, elements::SUPPORTED_RATES, &Rate::ALL.map(rate_octet));
    out
}

/// A deauthentication or disassociation.
pub fn reason_body(reason: u16) -> Vec<u8> {
    reason.to_le_bytes().to_vec()
}

/// An association request, from its body. A reassociation request also names the previous access point.
#[derive(Clone, Copy, Debug)]
pub struct AssociationRequest<'a> {
    pub capability: u16,
    pub listen_interval: u16,
    pub elements: &'a [u8],
}

impl<'a> AssociationRequest<'a> {
    pub fn parse(body: &'a [u8], reassociation: bool) -> Option<Self> {
        let fixed = if reassociation { 10 } else { 4 };
        let elements = body.get(fixed..)?;
        Some(Self {
            capability: u16::from_le_bytes([body[0], body[1]]),
            listen_interval: u16::from_le_bytes([body[2], body[3]]),
            elements,
        })
    }
}
