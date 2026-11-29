//! The frame check sequence: CRC-32 as in 9.2.4.8, sent least significant octet first.

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// The CRC-32 of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

/// Whether the CRC register, run over `data` including any FCS, ends at the value a correct frame leaves: how
/// hardware checks the FCS without knowing where it starts. Agrees with [`check_fcs`] for four octets or more.
pub fn residue_ok(data: &[u8]) -> bool {
    !crc32(data) == 0xdebb_20e3
}

/// Appends the FCS to a frame, making it a PSDU.
pub fn append_fcs(frame: &mut Vec<u8>) {
    let fcs = crc32(frame);
    frame.extend_from_slice(&fcs.to_le_bytes());
}

/// Whether the last four octets of a PSDU are the FCS of the rest.
pub fn check_fcs(psdu: &[u8]) -> bool {
    match psdu.split_last_chunk::<4>() {
        Some((body, fcs)) => crc32(body) == u32::from_le_bytes(*fcs),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value() {
        // The usual check value of this CRC.
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn detects_a_change() {
        let mut psdu = b"a frame".to_vec();
        append_fcs(&mut psdu);
        assert!(check_fcs(&psdu));
        assert!(residue_ok(&psdu));
        psdu[2] ^= 4;
        assert!(!check_fcs(&psdu));
        assert!(!residue_ok(&psdu));
        assert!(!check_fcs(&psdu[..3]));
    }
}
