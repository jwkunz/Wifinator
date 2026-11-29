//! Key derivation: the pass-phrase mapping (J.4), the pseudorandom function and the pairwise keys (12.7.1).

use crate::MacAddr;
use hmac::{Hmac, Mac};
use sha1::Sha1;

/// The pairwise master key, which with a pre-shared key is that key.
#[derive(Clone)]
pub struct Pmk(pub [u8; 32]);

impl Pmk {
    // ANCHOR: from_passphrase
    /// The key for a pass-phrase on a network: PBKDF2 with HMAC-SHA-1, the network name as salt, 4096 rounds.
    /// `None` unless the pass-phrase has 8 to 63 printable ASCII characters.
    pub fn from_passphrase(passphrase: &str, ssid: &[u8]) -> Option<Pmk> {
        if !(8..=63).contains(&passphrase.len()) || !passphrase.bytes().all(|b| (32..=126).contains(&b)) {
            return None;
        }
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<Sha1>(passphrase.as_bytes(), ssid, 4096, &mut key);
        Some(Pmk(key))
    }
    // ANCHOR_END: from_passphrase
}

/// HMAC-SHA-1 over the concatenation of `parts`.
pub(crate) fn hmac_sha1(key: &[u8], parts: &[&[u8]]) -> [u8; 20] {
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("HMAC takes keys of any length");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

// ANCHOR: prf
/// The pseudorandom function of 12.7.1.2: as many octets as `out` holds.
pub fn prf(key: &[u8], label: &[u8], data: &[u8], out: &mut [u8]) {
    for (i, chunk) in out.chunks_mut(20).enumerate() {
        let block = hmac_sha1(key, &[label, &[0], data, &[i as u8]]);
        chunk.copy_from_slice(&block[..chunk.len()]);
    }
}
// ANCHOR_END: prf

/// The pairwise transient key, split into its three parts.
#[derive(Clone)]
pub struct Ptk {
    /// Confirms handshake messages.
    pub kck: [u8; 16],
    /// Encrypts the group key inside the handshake.
    pub kek: [u8; 16],
    /// Encrypts data.
    pub tk: [u8; 16],
}

// ANCHOR: pairwise
/// Derives the pairwise keys from the master key, both addresses and both nonces (12.7.1.3).
pub fn pairwise(pmk: &Pmk, authenticator: MacAddr, supplicant: MacAddr, anonce: &[u8; 32], snonce: &[u8; 32]) -> Ptk {
    // Smaller first, so that both ends build the same input.
    let (a1, a2) = (authenticator.min(supplicant), authenticator.max(supplicant));
    let (n1, n2) = if anonce <= snonce { (anonce, snonce) } else { (snonce, anonce) };
    let data = [a1.0.as_slice(), &a2.0, n1, n2].concat();
    let mut out = [0u8; 48];
    prf(&pmk.0, b"Pairwise key expansion", &data, &mut out);
    let part = |at: usize| -> [u8; 16] { std::array::from_fn(|i| out[at + i]) };
    Ptk { kck: part(0), kek: part(16), tk: part(32) }
}
// ANCHOR_END: pairwise
