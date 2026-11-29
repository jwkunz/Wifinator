//! A minimal station (the other end of the protocol) for testing the access point.
//!
//! It is written by the same authors as the access point, so agreement between them is weaker evidence than agreement
//! with an independent implementation (see `scripts/hwsim-test.sh`).

use wifi_mac::data::{ETHERTYPE_EAPOL, Ethernet};
use wifi_mac::elements;
use wifi_mac::frame::{self, FrameControl, Header};
use wifi_mac::security::ccmp;
use wifi_mac::security::eapol::{self, KeyFrame, info};
use wifi_mac::security::kdf::{self, Pmk, Ptk};
use wifi_mac::security::rsn;
use wifi_mac::{Ap, Config, Event, MacAddr, Output, Random, Security, TxFrame};

pub const SSID: &[u8] = b"wifinator-test";
pub const BSSID: MacAddr = MacAddr([2, 0, 0, 0, 0, 0xaa]);
/// A host behind the access point's network interface.
pub const HOST: MacAddr = BSSID;
pub const PASSPHRASE: &str = "correct horse battery";

/// Predictable bytes, different on every call.
#[derive(Default)]
pub struct Counting(u8);

impl Random for Counting {
    fn fill(&mut self, bytes: &mut [u8]) {
        for b in bytes {
            self.0 = self.0.wrapping_mul(37).wrapping_add(11);
            *b = self.0;
        }
    }
}

pub fn pmk() -> Pmk {
    Pmk::from_passphrase(PASSPHRASE, SSID).unwrap()
}

pub fn ap(security: Security) -> Ap<Counting> {
    Ap::new(Config::new(SSID, BSSID, security), Counting::default()).unwrap()
}

pub fn transmitted(outputs: &[Output]) -> Vec<&TxFrame> {
    outputs
        .iter()
        .filter_map(|o| match o {
            Output::Transmit(t) => Some(t),
            _ => None,
        })
        .collect()
}

pub fn delivered(outputs: &[Output]) -> Vec<Ethernet> {
    outputs
        .iter()
        .filter_map(|o| match o {
            Output::Deliver(bytes) => Some(Ethernet::parse(bytes).unwrap()),
            _ => None,
        })
        .collect()
}

pub fn events(outputs: &[Output]) -> Vec<Event> {
    outputs
        .iter()
        .filter_map(|o| match o {
            Output::Event(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

/// The one management frame among the outputs with this subtype: its header and body.
pub fn management(outputs: &[Output], subtype: u8) -> (Header, Vec<u8>) {
    let found: Vec<(Header, Vec<u8>)> = transmitted(outputs)
        .iter()
        .filter_map(|t| Header::parse(&t.frame))
        .filter(|(h, _)| h.control.kind() == frame::MANAGEMENT && h.control.subtype() == subtype)
        .map(|(h, b)| (h, b.to_vec()))
        .collect();
    assert_eq!(found.len(), 1, "management subtype {subtype} in {outputs:?}");
    found[0].clone()
}

pub fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

/// The station.
pub struct Station {
    pub address: MacAddr,
    pub pmk: Pmk,
    /// The security element it asks for.
    pub element: Vec<u8>,
    pub rates: Vec<u8>,
    pub ptk: Option<Ptk>,
    pub group_key: Option<[u8; 16]>,
    pub tx_pn: u64,
    pub sequence: u16,
    /// The power management bit it sends.
    pub dozing: bool,
}

impl Station {
    pub fn new(last: u8) -> Self {
        Self {
            address: MacAddr([2, 0, 0, 0, 1, last]),
            pmk: pmk(),
            element: rsn::element(),
            rates: [6u8, 9, 12, 18, 24, 36, 48, 54].iter().map(|r| r * 2).collect(),
            ptk: None,
            group_key: None,
            tx_pn: 0,
            sequence: 0,
            dozing: false,
        }
    }

    fn header(&mut self, control: FrameControl, address1: MacAddr, address3: MacAddr) -> Header {
        let mut control = control;
        if self.dozing {
            control = control.with(FrameControl::POWER_MANAGEMENT);
        }
        let mut header = Header::new(control, address1, self.address, address3);
        self.sequence = (self.sequence + 1) & 0x0fff;
        header.sequence_control = self.sequence << 4;
        header
    }

    pub fn management(&mut self, subtype: u8, body: Vec<u8>) -> Vec<u8> {
        let mut bytes = self.header(FrameControl::new(frame::MANAGEMENT, subtype), BSSID, BSSID).to_bytes();
        bytes.extend(body);
        bytes
    }

    pub fn probe(&mut self, name: &[u8]) -> Vec<u8> {
        let control = FrameControl::new(frame::MANAGEMENT, frame::PROBE_REQUEST);
        let mut bytes = self.header(control, MacAddr::BROADCAST, MacAddr::BROADCAST).to_bytes();
        elements::push(&mut bytes, elements::SSID, name);
        bytes
    }

    pub fn authentication(&mut self) -> Vec<u8> {
        self.management(frame::AUTHENTICATION, vec![0, 0, 1, 0, 0, 0])
    }

    pub fn association(&mut self, protected: bool) -> Vec<u8> {
        let mut body = vec![0x11, 0x04, 10, 0];
        elements::push(&mut body, elements::SSID, SSID);
        elements::push(&mut body, elements::SUPPORTED_RATES, &self.rates);
        if protected {
            body.extend(&self.element);
        }
        self.management(frame::ASSOCIATION_REQUEST, body)
    }

    /// A data frame to `destination` through the access point, encrypted if the station has its key.
    pub fn data(&mut self, destination: MacAddr, kind: u16, payload: &[u8]) -> Vec<u8> {
        // Handshake messages are sent in the clear until the keys are in use.
        let key = self.ptk.clone().filter(|_| kind != ETHERTYPE_EAPOL);
        self.data_with(destination, kind, payload, key)
    }

    /// The same, encrypted whatever it carries.
    pub fn protected_data(&mut self, destination: MacAddr, kind: u16, payload: &[u8]) -> Vec<u8> {
        let key = Some(self.ptk.clone().expect("keys"));
        self.data_with(destination, kind, payload, key)
    }

    fn data_with(&mut self, destination: MacAddr, kind: u16, payload: &[u8], key: Option<Ptk>) -> Vec<u8> {
        let ethernet = Ethernet { destination, source: self.address, kind, payload: payload.to_vec() };
        let mut control = FrameControl::new(frame::DATA, frame::DATA_PLAIN).with(FrameControl::TO_DS);
        if key.is_some() {
            control = control.with(FrameControl::PROTECTED);
        }
        let header = self.header(control, BSSID, destination);
        let mut bytes = header.to_bytes();
        match key {
            Some(ptk) => {
                self.tx_pn += 1;
                bytes.extend(ccmp::encrypt(&ptk.tk, &header, self.tx_pn, 0, &ethernet.to_body()));
            }
            None => bytes.extend(ethernet.to_body()),
        }
        bytes
    }

    /// A frame with no data, to announce the power state.
    pub fn null(&mut self) -> Vec<u8> {
        let control = FrameControl::new(frame::DATA, frame::DATA_NULL).with(FrameControl::TO_DS);
        self.header(control, BSSID, BSSID).to_bytes()
    }

    /// Opens a data frame from the access point: its header and content.
    pub fn open(&self, bytes: &[u8]) -> Option<(Header, Ethernet)> {
        let (header, body) = Header::parse(bytes)?;
        assert!(header.control.has(FrameControl::FROM_DS) && header.address2 == BSSID);
        let body = if header.control.has(FrameControl::PROTECTED) {
            let key = if header.address1.is_group() { self.group_key? } else { self.ptk.as_ref()?.tk };
            ccmp::decrypt(&key, &header, body)?.plaintext
        } else {
            body.to_vec()
        };
        let ethernet = Ethernet::from_body(header.address1, header.address3, &body)?;
        Some((header, ethernet))
    }

    /// The handshake message in a frame from the access point.
    pub fn eapol(&self, bytes: &[u8]) -> Vec<u8> {
        let (_, ethernet) = self.open(bytes).expect("a data frame");
        assert_eq!(ethernet.kind, ETHERTYPE_EAPOL);
        ethernet.payload
    }

    /// Answers message 1 with message 2, and returns the keys derived.
    pub fn message2(&mut self, message1: &[u8]) -> (Vec<u8>, Ptk) {
        let (first, _) = KeyFrame::parse(message1).unwrap();
        assert_eq!(first.info, info::VERSION_AES | info::PAIRWISE | info::ACK);
        let snonce = [self.address.0[5] ^ 0x5a; 32];
        let ptk = kdf::pairwise(&self.pmk, BSSID, self.address, &first.nonce, &snonce);
        let mut reply = KeyFrame::new(info::VERSION_AES | info::PAIRWISE | info::MIC, first.replay_counter);
        reply.nonce = snonce;
        reply.key_data = self.element.clone();
        let packet = reply.signed(&ptk.kck);
        (self.data(BSSID, ETHERTYPE_EAPOL, &packet), ptk)
    }

    /// Checks message 3, takes the group key from it, and returns message 4.
    pub fn message4(&mut self, message3: &[u8], ptk: &Ptk) -> Vec<u8> {
        let (third, covered) = KeyFrame::parse(message3).unwrap();
        assert!(eapol::verify(covered, &ptk.kck), "message 3's check");
        let want = info::PAIRWISE | info::INSTALL | info::ACK | info::MIC | info::SECURE | info::ENCRYPTED_KEY_DATA;
        assert_eq!(third.info, info::VERSION_AES | want);
        let data = eapol::unwrap(&ptk.kek, &third.key_data).expect("the key data unwraps");
        assert_eq!(elements::find_whole(&data, elements::RSN), Some(rsn::element().as_slice()));
        let key = elements::find(&data, 0xdd).expect("a group key element");
        assert_eq!(&key[..6], &[0x00, 0x0f, 0xac, 1, 1, 0]);
        self.group_key = Some(key[6..22].try_into().unwrap());
        let bits = info::VERSION_AES | info::PAIRWISE | info::MIC | info::SECURE;
        let reply = KeyFrame::new(bits, third.replay_counter).signed(&ptk.kck);
        self.data(BSSID, ETHERTYPE_EAPOL, &reply)
    }

    /// Authenticates and associates; returns what the access point did on association.
    pub fn associate(&mut self, ap: &mut Ap<Counting>, now: u64) -> Vec<Output> {
        let protected = matches!(ap.config().security, Security::Wpa2(_));
        let outputs = ap.receive(now, &self.authentication());
        let (_, body) = management(&outputs, frame::AUTHENTICATION);
        assert_eq!(body, [0, 0, 2, 0, 0, 0]);
        let outputs = ap.receive(now, &self.association(protected));
        let (_, body) = management(&outputs, frame::ASSOCIATION_RESPONSE);
        assert_eq!(le16(&body, 2), 0, "association status");
        outputs
    }

    /// Joins completely.
    pub fn join(&mut self, ap: &mut Ap<Counting>, now: u64) {
        let outputs = self.associate(ap, now);
        if matches!(ap.config().security, Security::Open) {
            return;
        }
        let message1 = self.eapol(&transmitted(&outputs)[1].frame);
        let (message2, ptk) = self.message2(&message1);
        let outputs = ap.receive(now, &message2);
        let message3 = self.eapol(&transmitted(&outputs)[0].frame);
        let message4 = self.message4(&message3, &ptk);
        let outputs = ap.receive(now, &message4);
        assert_eq!(events(&outputs), [Event::Authorized(self.address)]);
        self.ptk = Some(ptk);
    }
}

/// An Ethernet frame from the host to `destination`.
pub fn from_host(destination: MacAddr, payload: &[u8]) -> Vec<u8> {
    Ethernet { destination, source: HOST, kind: 0x0800, payload: payload.to_vec() }.to_bytes()
}
