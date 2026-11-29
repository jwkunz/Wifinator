//! WPA2 with a pre-shared key (clause 12): key derivation, the CCMP cipher, the EAPOL-Key frames and the access
//! point's side of the four-way handshake.
//!
//! **This code has not been reviewed by anyone independent. Do not rely on it to protect anything.**

pub mod authenticator;
pub mod ccmp;
pub mod eapol;
pub mod kdf;
pub mod rsn;
