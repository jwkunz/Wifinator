//! Data frames carry Ethernet traffic. An 802.11 frame body begins with an LLC/SNAP header naming the protocol, as in
//! RFC 1042 (with the IEEE 802.1H exception for two old protocols).

use crate::MacAddr;

/// The protocol number of EAPOL, which carries the key handshake.
pub const ETHERTYPE_EAPOL: u16 = 0x888e;

/// LLC and the SNAP organisation code of RFC 1042.
const RFC1042: [u8; 6] = [0xaa, 0xaa, 0x03, 0x00, 0x00, 0x00];
/// The code of 802.1H "bridge tunnelling", used for AppleTalk ARP and IPX.
const BRIDGE_TUNNEL: [u8; 6] = [0xaa, 0xaa, 0x03, 0x00, 0x00, 0xf8];
const TUNNELLED: [u16; 2] = [0x80f3, 0x8137];
/// Type fields below this are lengths (802.3).
const FIRST_ETHERTYPE: u16 = 0x0600;
/// The longest Ethernet payload we accept.
pub const MAX_PAYLOAD: usize = 1500;

/// An Ethernet frame taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ethernet {
    pub destination: MacAddr,
    pub source: MacAddr,
    /// The type, or the length for an 802.3 frame.
    pub kind: u16,
    pub payload: Vec<u8>,
}

impl Ethernet {
    /// Parses a frame without its Ethernet checksum.
    pub fn parse(frame: &[u8]) -> Option<Ethernet> {
        if frame.len() < 14 || frame.len() > 14 + MAX_PAYLOAD {
            return None;
        }
        let kind = u16::from_be_bytes([frame[12], frame[13]]);
        let mut payload = frame[14..].to_vec();
        if kind < FIRST_ETHERTYPE {
            // Short 802.3 frames are padded: the length field says where the data ends.
            if usize::from(kind) > payload.len() {
                return None;
            }
            payload.truncate(usize::from(kind));
        }
        Some(Ethernet { destination: MacAddr::read(frame)?, source: MacAddr::read(&frame[6..])?, kind, payload })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(14 + self.payload.len());
        out.extend(self.destination.0);
        out.extend(self.source.0);
        out.extend(self.kind.to_be_bytes());
        out.extend(&self.payload);
        out
    }

    // ANCHOR: to_body
    /// The 802.11 frame body carrying this.
    pub fn to_body(&self) -> Vec<u8> {
        if self.kind < FIRST_ETHERTYPE {
            return self.payload.clone();
        }
        let snap = if TUNNELLED.contains(&self.kind) { BRIDGE_TUNNEL } else { RFC1042 };
        let mut out = Vec::with_capacity(8 + self.payload.len());
        out.extend(snap);
        out.extend(self.kind.to_be_bytes());
        out.extend(&self.payload);
        out
    }
    // ANCHOR_END: to_body

    /// The Ethernet frame for a received 802.11 body.
    pub fn from_body(destination: MacAddr, source: MacAddr, body: &[u8]) -> Option<Ethernet> {
        let tagged = body.len() >= 8 && {
            let kind = u16::from_be_bytes([body[6], body[7]]);
            kind >= FIRST_ETHERTYPE
                && (body[..6] == BRIDGE_TUNNEL || (body[..6] == RFC1042 && !TUNNELLED.contains(&kind)))
        };
        let (kind, payload) = if tagged {
            (u16::from_be_bytes([body[6], body[7]]), body[8..].to_vec())
        } else {
            (u16::try_from(body.len()).ok()?, body.to_vec())
        };
        (payload.len() <= MAX_PAYLOAD).then_some(Ethernet { destination, source, kind, payload })
    }
}
