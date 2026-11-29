//! EAPOL-Key frames (12.7.2), as carried with protocol number 0x888E.

use super::kdf::hmac_sha1;

/// Octets before the key data, counted from the EAPOL header.
const FIXED: usize = 99;
const MIC_AT: usize = 81;
/// EAPOL packet type "key".
const TYPE_KEY: u8 = 3;
/// The descriptor type of IEEE 802.11.
const DESCRIPTOR_RSN: u8 = 2;

/// Key Information bits (figure 12-33).
pub mod info {
    /// Descriptor version 2: HMAC-SHA-1 check and AES key wrap.
    pub const VERSION_AES: u16 = 2;
    pub const VERSION_MASK: u16 = 7;
    pub const PAIRWISE: u16 = 1 << 3;
    pub const INSTALL: u16 = 1 << 6;
    pub const ACK: u16 = 1 << 7;
    pub const MIC: u16 = 1 << 8;
    pub const SECURE: u16 = 1 << 9;
    pub const ERROR: u16 = 1 << 10;
    pub const REQUEST: u16 = 1 << 11;
    pub const ENCRYPTED_KEY_DATA: u16 = 1 << 12;
}

/// An EAPOL-Key frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFrame {
    pub info: u16,
    pub key_length: u16,
    pub replay_counter: u64,
    pub nonce: [u8; 32],
    /// Sequence counter of the group key: the first packet number to accept.
    pub rsc: u64,
    pub mic: [u8; 16],
    pub key_data: Vec<u8>,
}

impl KeyFrame {
    pub fn new(info: u16, replay_counter: u64) -> Self {
        Self { info, key_length: 0, replay_counter, nonce: [0; 32], rsc: 0, mic: [0; 16], key_data: Vec::new() }
    }

    /// Parses an EAPOL packet carrying a key frame, and returns it with the octets its check covers (the packet
    /// without any padding after it).
    pub fn parse(packet: &[u8]) -> Option<(KeyFrame, &[u8])> {
        let header = packet.get(..4)?;
        if header[1] != TYPE_KEY {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
        let packet = packet.get(..4 + length)?;
        if packet.len() < FIXED || packet[4] != DESCRIPTOR_RSN {
            return None;
        }
        let be16 = |at: usize| u16::from_be_bytes([packet[at], packet[at + 1]]);
        let key_data = packet.get(FIXED..FIXED + usize::from(be16(97)))?;
        let frame = KeyFrame {
            info: be16(5),
            key_length: be16(7),
            replay_counter: u64::from_be_bytes(packet[9..17].try_into().ok()?),
            nonce: packet[17..49].try_into().ok()?,
            rsc: u64::from_le_bytes(packet[65..73].try_into().ok()?),
            mic: packet[MIC_AT..MIC_AT + 16].try_into().ok()?,
            key_data: key_data.to_vec(),
        };
        Some((frame, packet))
    }

    /// The packet, with the MIC field as it is.
    pub fn to_bytes(&self) -> Vec<u8> {
        let body = FIXED - 4 + self.key_data.len();
        let mut out = vec![2, TYPE_KEY];
        out.extend((body as u16).to_be_bytes());
        out.push(DESCRIPTOR_RSN);
        out.extend(self.info.to_be_bytes());
        out.extend(self.key_length.to_be_bytes());
        out.extend(self.replay_counter.to_be_bytes());
        out.extend(self.nonce);
        out.extend([0; 16]);
        out.extend(self.rsc.to_le_bytes());
        out.extend([0; 8]);
        out.extend(self.mic);
        out.extend((self.key_data.len() as u16).to_be_bytes());
        out.extend(&self.key_data);
        out
    }

    /// The packet with its MIC computed under the key confirmation key.
    pub fn signed(mut self, kck: &[u8; 16]) -> Vec<u8> {
        self.mic = [0; 16];
        let mut out = self.to_bytes();
        let mic = hmac_sha1(kck, &[&out]);
        out[MIC_AT..MIC_AT + 16].copy_from_slice(&mic[..16]);
        out
    }
}

// ANCHOR: verify
/// Whether a received packet's MIC is right. The comparison takes the same time wherever it differs.
pub fn verify(packet: &[u8], kck: &[u8; 16]) -> bool {
    if packet.len() < FIXED {
        return false;
    }
    let mut zeroed = packet.to_vec();
    zeroed[MIC_AT..MIC_AT + 16].fill(0);
    let want = hmac_sha1(kck, &[&zeroed]);
    let difference = packet[MIC_AT..MIC_AT + 16].iter().zip(&want[..16]).fold(0u8, |d, (a, b)| d | (a ^ b));
    std::hint::black_box(difference) == 0
}
// ANCHOR_END: verify

/// Encrypts key data with the AES key wrap of RFC 3394, padding it first (12.7.2).
pub fn wrap(kek: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut padded = data.to_vec();
    if padded.len() < 16 || !padded.len().is_multiple_of(8) {
        padded.push(0xdd);
        while padded.len() < 16 || !padded.len().is_multiple_of(8) {
            padded.push(0);
        }
    }
    let mut out = vec![0; padded.len() + 8];
    aes_kw::KekAes128::from(*kek).wrap(&padded, &mut out).expect("the length is a multiple of eight");
    out
}

/// Decrypts wrapped key data. `None` if its integrity check fails.
pub fn unwrap(kek: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 24 || !data.len().is_multiple_of(8) {
        return None;
    }
    let mut out = vec![0; data.len() - 8];
    aes_kw::KekAes128::from(*kek).unwrap(data, &mut out).ok()?;
    Some(out)
}

/// The key data element that carries the group key (figure 12-35).
pub fn group_key_element(key_id: u8, key: &[u8; 16]) -> Vec<u8> {
    let mut out = vec![0xdd, 22, 0x00, 0x0f, 0xac, 1, key_id & 3, 0];
    out.extend_from_slice(key);
    out
}
