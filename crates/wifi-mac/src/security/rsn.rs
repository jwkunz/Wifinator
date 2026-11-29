//! The security element (RSNE, 9.4.2.25): what the network offers and what a station chooses.

use crate::elements;
use crate::mgmt::status;

/// Cipher suite CCMP-128 and key management "pre-shared key", both of the IEEE's organisation code.
const CCMP: [u8; 4] = [0x00, 0x0f, 0xac, 0x04];
const PSK: [u8; 4] = [0x00, 0x0f, 0xac, 0x02];
/// Capability bit: management frame protection required.
const MFP_REQUIRED: u16 = 1 << 6;

/// Our network's element, with identifier and length: CCMP for everything, pre-shared key, no options.
pub fn element() -> Vec<u8> {
    let mut body = vec![1, 0];
    body.extend(CCMP);
    body.extend([1, 0]);
    body.extend(CCMP);
    body.extend([1, 0]);
    body.extend(PSK);
    body.extend([0, 0]);
    let mut out = Vec::new();
    elements::push(&mut out, elements::RSN, &body);
    out
}

fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, tail) = rest.split_at_checked(n)?;
    *rest = tail;
    Some(head)
}

fn count(rest: &mut &[u8]) -> Option<usize> {
    take(rest, 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

/// Checks the element body of a station's association request: it must choose exactly what we offer. The error is the
/// status code to refuse with.
pub fn check(body: &[u8]) -> Result<(), u16> {
    let mut rest = body;
    let version = take(&mut rest, 2).ok_or(status::INVALID_ELEMENT)?;
    if version != [1, 0] {
        return Err(status::UNSUPPORTED_RSN_VERSION);
    }
    // Absent suites would default to CCMP and to 802.1X authentication, which we do not offer.
    if take(&mut rest, 4).ok_or(status::INVALID_GROUP_CIPHER)? != CCMP {
        return Err(status::INVALID_GROUP_CIPHER);
    }
    if count(&mut rest) != Some(1) || take(&mut rest, 4) != Some(&CCMP) {
        return Err(status::INVALID_PAIRWISE_CIPHER);
    }
    if count(&mut rest) != Some(1) || take(&mut rest, 4) != Some(&PSK) {
        return Err(status::INVALID_AKM);
    }
    if let Some(capabilities) = count(&mut rest)
        && capabilities as u16 & MFP_REQUIRED != 0
    {
        return Err(status::INVALID_RSN_CAPABILITIES);
    }
    Ok(())
}
