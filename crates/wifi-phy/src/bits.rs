//! Bit order: a stream is a slice of `0` and `1` values, and octets are sent least significant bit first
//! (17.3.5.5).

/// Appends the bits of `bytes` to `out`.
pub fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    for byte in bytes {
        out.extend((0..8).map(|i| (byte >> i) & 1));
    }
}

/// The bits of `bytes`.
pub fn from_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() * 8);
    push_bytes(&mut out, bytes);
    out
}

/// Packs bits into octets; a trailing partial octet is dropped.
pub fn to_bytes(bits: &[u8]) -> Vec<u8> {
    bits.as_chunks::<8>().0.iter().map(|c| c.iter().enumerate().fold(0, |acc, (i, b)| acc | ((b & 1) << i))).collect()
}
