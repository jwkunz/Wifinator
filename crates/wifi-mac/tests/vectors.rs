//! The cryptography against published test vectors: those of IEEE Std 802.11-2016 Annex J, extracted from a local
//! copy by `scripts/extract_annex_vectors.py` (the tests are skipped without them), and of RFC 3394.

use std::path::PathBuf;
use wifi_mac::MacAddr;
use wifi_mac::frame::Header;
use wifi_mac::security::kdf::{self, Pmk};
use wifi_mac::security::{ccmp, eapol};

fn read(file: &str) -> Option<String> {
    let directory = std::env::var_os("WIFINATOR_VECTORS")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/vectors"), PathBuf::from);
    match std::fs::read_to_string(directory.join(file)) {
        Ok(text) => Some(text),
        Err(error) => {
            assert!(std::env::var_os("WIFINATOR_REQUIRE_VECTORS").is_none(), "{file}: {error}");
            eprintln!("SKIPPED: no {file} in {}: {error}", directory.display());
            None
        }
    }
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

/// A file of `name value` lines.
fn named(file: &str) -> Option<impl Fn(&str) -> Vec<u8>> {
    let text = read(file)?;
    Some(move |name: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
        hex(line.unwrap_or_else(|| panic!("no {name}")))
    })
}

#[test]
fn pseudorandom_function() {
    let Some(text) = read("prf.txt") else { return };
    assert_eq!(text.lines().count(), 3);
    for line in text.lines() {
        let parts: Vec<Vec<u8>> = line.split(' ').map(hex).collect();
        assert_eq!(parts[3].len(), 64);
        let mut out = [0u8; 64];
        kdf::prf(&parts[0], &parts[1], &parts[2], &mut out);
        assert_eq!(out.as_slice(), parts[3]);
    }
}

#[test]
fn passphrase_to_key() {
    let Some(text) = read("psk.txt") else { return };
    assert_eq!(text.lines().count(), 3);
    for line in text.lines() {
        let mut parts = line.split(' ');
        let (phrase, ssid, key) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
        assert_eq!(Pmk::from_passphrase(phrase, ssid.as_bytes()).unwrap().0.as_slice(), hex(key));
    }
    assert!(Pmk::from_passphrase("short", b"x").is_none());
    assert!(Pmk::from_passphrase(&"x".repeat(64), b"x").is_none());
    assert!(Pmk::from_passphrase("not printable\n", b"x").is_none());
}

#[test]
fn pairwise_keys() {
    let Some(v) = named("ptk.txt") else { return };
    let address = |name: &str| MacAddr::read(&v(name)).unwrap();
    let pmk = Pmk(v("pmk").try_into().unwrap());
    let (anonce, snonce) = (v("anonce").try_into().unwrap(), v("snonce").try_into().unwrap());
    let ptk = kdf::pairwise(&pmk, address("aa"), address("spa"), &anonce, &snonce);
    assert_eq!(ptk.tk.as_slice(), v("tk"));
    assert_eq!(ptk.kck.as_slice(), v("kck"));
    assert_eq!(ptk.kek.as_slice(), v("kek"));
}

#[test]
fn ccmp_frame() {
    let Some(v) = named("ccmp.txt") else { return };
    let key: [u8; 16] = v("tk").try_into().unwrap();
    let pn = v("pn").iter().fold(0u64, |a, &b| (a << 8) | u64::from(b));
    let (header_bytes, plaintext, mut encrypted) = (v("header"), v("plaintext"), v("encrypted"));
    // The vector ends with the frame check sequence.
    assert!(wifi_phy::crc::check_fcs(&encrypted));
    encrypted.truncate(encrypted.len() - 4);
    let (header, rest) = Header::parse(&header_bytes).unwrap();
    assert!(rest.is_empty());
    let body = ccmp::encrypt(&key, &header, pn, 0, &plaintext);
    assert_eq!([header_bytes.as_slice(), &body].concat(), encrypted);
    let decrypted = ccmp::decrypt(&key, &header, &body).unwrap();
    assert_eq!((decrypted.pn, decrypted.key_id, decrypted.plaintext), (pn, 0, plaintext));
}

/// RFC 3394, 4.1: 128 bits of key data under a 128-bit key.
#[test]
fn key_wrap() {
    let kek: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    let data = hex("00112233445566778899aabbccddeeff");
    let wrapped = eapol::wrap(&kek, &data);
    assert_eq!(wrapped, hex("1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5"));
    assert_eq!(eapol::unwrap(&kek, &wrapped), Some(data));
    let mut bad = wrapped;
    bad[3] ^= 1;
    assert_eq!(eapol::unwrap(&kek, &bad), None);
    // Short data is padded with 0xdd and zeros to sixteen octets.
    assert_eq!(eapol::unwrap(&kek, &eapol::wrap(&kek, b"abc")).unwrap(), [b"abc\xdd".as_slice(), &[0; 12]].concat());
}
