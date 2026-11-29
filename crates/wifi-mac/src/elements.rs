//! Information elements: tagged fields of management frames (9.4.2).

pub const SSID: u8 = 0;
pub const SUPPORTED_RATES: u8 = 1;
pub const DS_PARAMETER_SET: u8 = 3;
pub const TIM: u8 = 5;
pub const ERP: u8 = 42;
pub const RSN: u8 = 48;
pub const EXTENDED_SUPPORTED_RATES: u8 = 50;

/// Appends one element.
///
/// # Panics
///
/// If the body is longer than 255 octets.
pub fn push(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    let length = u8::try_from(body.len()).expect("an element holds at most 255 octets");
    out.push(id);
    out.push(length);
    out.extend_from_slice(body);
}

/// The elements of `bytes` as (identifier, whole element including its two leading octets). Stops at the first element
/// that does not fit.
pub fn iterate(bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let (&id, &length) = (rest.first()?, rest.get(1)?);
        let whole = rest.get(..2 + usize::from(length))?;
        rest = &rest[whole.len()..];
        Some((id, whole))
    })
}

/// The body of the first element with this identifier.
pub fn find(bytes: &[u8], id: u8) -> Option<&[u8]> {
    iterate(bytes).find(|e| e.0 == id).map(|e| &e.1[2..])
}

/// The first element with this identifier, with its identifier and length.
pub fn find_whole(bytes: &[u8], id: u8) -> Option<&[u8]> {
    iterate(bytes).find(|e| e.0 == id).map(|e| e.1)
}
