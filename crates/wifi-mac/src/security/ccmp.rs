//! CCMP: AES in CCM mode protecting data frames (12.5.3).

use crate::frame::{FrameControl, Header};
use aes::Aes128;
use ccm::aead::generic_array::GenericArray;
use ccm::aead::{AeadInPlace, KeyInit};
use ccm::consts::{U8, U13};

type Cipher = ccm::Ccm<Aes128, U8, U13>;

/// Octets of the CCMP header before the encrypted data.
pub const HEADER: usize = 8;
/// Octets of the integrity check after it.
pub const MIC: usize = 8;
/// The largest packet number.
pub const MAX_PN: u64 = (1 << 48) - 1;

// ANCHOR: additional_data
/// The parts of the MAC header that the integrity check covers (12.5.3.3.3), with everything that may change in a
/// retransmission masked.
pub fn additional_data(header: &Header) -> Vec<u8> {
    let mut control = header.control.0;
    // Subtype bits 4 to 6 of data frames, retry, power management and more data are masked; protected is set.
    control &= !(0x0070 | FrameControl::RETRY | FrameControl::POWER_MANAGEMENT | FrameControl::MORE_DATA);
    control |= FrameControl::PROTECTED;
    if header.qos.is_some() {
        control &= !FrameControl::ORDER;
    }
    let mut out = Vec::with_capacity(24);
    out.extend(control.to_le_bytes());
    out.extend(header.address1.0);
    out.extend(header.address2.0);
    out.extend(header.address3.0);
    // The sequence number is masked, the fragment number is not.
    out.extend((header.sequence_control & 0x000f).to_le_bytes());
    if let Some(tid) = header.tid() {
        out.extend(u16::from(tid).to_le_bytes());
    }
    out
}
// ANCHOR_END: additional_data

/// Priority, transmitter address and packet number (12.5.3.3.4).
fn nonce(header: &Header, pn: u64) -> [u8; 13] {
    let mut out = [0u8; 13];
    out[0] = header.tid().unwrap_or(0);
    out[1..7].copy_from_slice(&header.address2.0);
    out[7..].copy_from_slice(&pn.to_be_bytes()[2..]);
    out
}

// ANCHOR: encrypt
/// The frame body of a protected frame: CCMP header, encrypted `plaintext` and check. The header must be the one sent,
/// except for the fields that [`additional_data`] masks. A packet number must never be used twice with one key.
///
/// # Panics
///
/// If the packet number exceeds 48 bits or the plaintext 65535 octets.
pub fn encrypt(key: &[u8; 16], header: &Header, pn: u64, key_id: u8, plaintext: &[u8]) -> Vec<u8> {
    assert!(pn <= MAX_PN);
    let p = pn.to_le_bytes();
    // PN0 PN1, reserved, key identifier with the extended-IV bit, PN2 to PN5.
    let mut body = vec![p[0], p[1], 0, 0x20 | (key_id << 6), p[2], p[3], p[4], p[5]];
    body.extend_from_slice(plaintext);
    let cipher = Cipher::new(GenericArray::from_slice(key));
    let tag = cipher
        .encrypt_in_place_detached(
            GenericArray::from_slice(&nonce(header, pn)),
            &additional_data(header),
            &mut body[HEADER..],
        )
        .expect("the plaintext is far below CCM's limit");
    body.extend_from_slice(&tag);
    body
}
// ANCHOR_END: encrypt

/// A decrypted frame.
#[derive(Debug, PartialEq, Eq)]
pub struct Decrypted {
    /// The packet number, which the caller must compare with the last one accepted to reject replays.
    pub pn: u64,
    pub key_id: u8,
    pub plaintext: Vec<u8>,
}

/// Decrypts the body of a protected frame. `None` if it is malformed or fails the integrity check.
pub fn decrypt(key: &[u8; 16], header: &Header, body: &[u8]) -> Option<Decrypted> {
    if body.len() < HEADER + MIC || body.len() > 4096 || body[3] & 0x20 == 0 {
        return None;
    }
    let pn = u64::from_le_bytes([body[0], body[1], body[4], body[5], body[6], body[7], 0, 0]);
    let (data, tag) = body[HEADER..].split_at(body.len() - HEADER - MIC);
    let mut plaintext = data.to_vec();
    let cipher = Cipher::new(GenericArray::from_slice(key));
    cipher
        .decrypt_in_place_detached(
            GenericArray::from_slice(&nonce(header, pn)),
            &additional_data(header),
            &mut plaintext,
            GenericArray::from_slice(tag),
        )
        .ok()?;
    Some(Decrypted { pn, key_id: body[3] >> 6, plaintext })
}
