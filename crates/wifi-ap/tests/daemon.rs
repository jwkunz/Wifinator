//! The daemon with stand-ins for the radio and the network interface, and the simulated radio's protocol. None of this
//! needs privileges; `scripts/hwsim-test.sh` tries the daemon against real Wi-Fi software.

#[allow(dead_code)]
#[path = "../../wifi-mac/tests/station/mod.rs"]
mod station;

use station::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::os::fd::RawFd;
use std::rc::Rc;
use wifi_ap::hwsim::{Medium, TX_STATUS_ACK, attribute, command, rate_index};
use wifi_ap::netlink::{self, Message, Received};
use wifi_ap::options::Options;
use wifi_ap::{Daemon, Network, Radio};
use wifi_mac::data::Ethernet;
use wifi_mac::frame::{self, Header};
use wifi_mac::{MacAddr, Security, TxFrame};
use wifi_phy::Rate;

#[derive(Default)]
struct Queues {
    incoming: VecDeque<Vec<u8>>,
    outgoing: Vec<Vec<u8>>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Queues>>);

impl Radio for Fake {
    fn descriptor(&self) -> RawFd {
        -1
    }
    fn receive(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.0.borrow_mut().incoming.pop_front())
    }
    fn transmit(&mut self, _now: u64, frame: &TxFrame) -> io::Result<Option<bool>> {
        self.0.borrow_mut().outgoing.push(frame.frame.clone());
        Ok(Some(true))
    }
}

impl Network for Fake {
    fn descriptor(&self) -> RawFd {
        -1
    }
    fn receive(&mut self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.0.borrow_mut().incoming.pop_front())
    }
    fn deliver(&mut self, frame: &[u8]) -> io::Result<()> {
        self.0.borrow_mut().outgoing.push(frame.to_vec());
        Ok(())
    }
}

fn subtype(frame: &[u8]) -> (u8, u8) {
    let control = frame::FrameControl(u16::from_le_bytes([frame[0], frame[1]]));
    (control.kind(), control.subtype())
}

#[test]
fn beacons_keep_their_schedule() {
    let (radio, network) = (Fake::default(), Fake::default());
    let mut daemon = Daemon::new(ap(Security::Open), radio.clone(), network, 1000);
    let mut sent = Vec::new();
    let mut now = 1000;
    while now < 1000 + 10 * 102_400 {
        daemon.step(now).unwrap();
        sent.extend(radio.0.borrow_mut().outgoing.drain(..).map(|f| (now, f)));
        now = daemon.deadline();
    }
    assert_eq!(sent.len(), 10);
    for (i, (at, frame)) in sent.iter().enumerate() {
        assert_eq!(subtype(frame), (frame::MANAGEMENT, frame::BEACON));
        assert_eq!(*at, 1000 + i as u64 * 102_400);
    }
    // After a long pause, one beacon, and the schedule keeps its phase.
    daemon.step(5_000_000).unwrap();
    assert_eq!(radio.0.borrow_mut().outgoing.drain(..).filter(|f| subtype(f).1 == frame::BEACON).count(), 1);
    // The next thing due is a tick, at the latest, and the next beacon stays on its grid.
    let mut now = daemon.deadline();
    loop {
        daemon.step(now).unwrap();
        if !radio.0.borrow().outgoing.is_empty() {
            break;
        }
        now = daemon.deadline();
    }
    assert_eq!((now - 1000) % 102_400, 0);
}

#[test]
fn a_station_joins_through_the_daemon_and_pings_the_host() {
    let (radio, network) = (Fake::default(), Fake::default());
    let mut daemon = Daemon::new(ap(Security::Wpa2(pmk())), radio.clone(), network.clone(), 0);
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    daemon.log = Box::new(move |line| sink.borrow_mut().push(line.to_string()));
    daemon.step(0).unwrap();
    radio.0.borrow_mut().outgoing.clear();

    let mut station = Station::new(1);
    let exchange = |daemon: &mut Daemon<Fake, Fake, Counting>, frame: Vec<u8>| -> Vec<Vec<u8>> {
        radio.0.borrow_mut().incoming.push_back(frame);
        daemon.step(1).unwrap();
        std::mem::take(&mut radio.0.borrow_mut().outgoing)
    };
    exchange(&mut daemon, station.authentication());
    let frames = exchange(&mut daemon, station.association(true));
    let (message2, ptk) = station.message2(&station.eapol(&frames[1]));
    let frames = exchange(&mut daemon, message2);
    let message4 = station.message4(&station.eapol(&frames[0]), &ptk);
    exchange(&mut daemon, message4);
    station.ptk = Some(ptk);
    assert!(log.borrow().iter().any(|l| l.starts_with("Authorized")), "{log:?}");

    exchange(&mut daemon, station.data(HOST, 0x0800, b"echo request"));
    let delivered = network.0.borrow_mut().outgoing.pop().unwrap();
    assert_eq!(Ethernet::parse(&delivered).unwrap().payload, b"echo request");
    network.0.borrow_mut().incoming.push_back(from_host(station.address, b"echo reply"));
    daemon.step(2).unwrap();
    let frames = std::mem::take(&mut radio.0.borrow_mut().outgoing);
    assert_eq!(station.open(&frames[0]).unwrap().1.payload, b"echo reply");

    daemon.shutdown(3).unwrap();
    let last = radio.0.borrow_mut().outgoing.pop().unwrap();
    assert_eq!(subtype(&last), (frame::MANAGEMENT, frame::DEAUTHENTICATION));
}

const FAMILY: u16 = 0x1d;
const FREQUENCY: u32 = 2412;
const DEVICE: MacAddr = MacAddr([0x42, 0, 0, 0, 1, 0]);

/// The attributes of a frame as the module would report it.
fn from_module(frame: &[u8], frequency: u32) -> Vec<u8> {
    let message = Message::new(FAMILY, command::FRAME, false)
        .attribute(attribute::ADDR_TRANSMITTER, &DEVICE.0)
        .attribute(attribute::FRAME, frame)
        .u32(attribute::FLAGS, 1)
        .attribute(attribute::TX_INFO, &[3, 7, 2, 2])
        .attribute(attribute::COOKIE, &77u64.to_ne_bytes())
        .u32(attribute::FREQ, frequency)
        .finish();
    match netlink::messages(&message).next().unwrap() {
        Received::Message { attributes, .. } => attributes.to_vec(),
        Received::Result(_) => unreachable!(),
    }
}

fn parsed(message: &[u8]) -> (u8, Vec<(u16, Vec<u8>)>) {
    let Some(Received::Message { family: FAMILY, command, attributes }) = netlink::messages(message).next() else {
        panic!("not our family")
    };
    (command, netlink::attributes(attributes).map(|(k, v)| (k, v.to_vec())).collect())
}

fn value(attributes: &[(u16, Vec<u8>)], kind: u16) -> &[u8] {
    &attributes.iter().find(|a| a.0 == kind).unwrap_or_else(|| panic!("attribute {kind}")).1
}

#[test]
fn the_medium_reports_and_forwards() {
    let mut medium = Medium::new(FAMILY, BSSID, FREQUENCY);
    let mut station = Station::new(1);
    // Nobody is known yet: a broadcast reaches no device.
    let beacon = ap(Security::Open).beacon();
    let beacon = TxFrame { frame: beacon.frame, rate: beacon.rate, token: None };
    assert_eq!(medium.transmit(5, &beacon), (Vec::new(), false));

    // To us on our channel: forwarded, and reported as acknowledged.
    let frame = station.authentication();
    let outcome = medium.handle(command::FRAME, &from_module(&frame, FREQUENCY));
    assert_eq!(outcome.frame.as_deref(), Some(frame.as_slice()));
    let (cmd, a) = parsed(&outcome.reply.unwrap());
    assert_eq!(cmd, command::TX_INFO_FRAME);
    assert_eq!(value(&a, attribute::ADDR_TRANSMITTER), DEVICE.0);
    assert_eq!(value(&a, attribute::FLAGS), (1 | TX_STATUS_ACK).to_ne_bytes());
    assert_eq!(value(&a, attribute::COOKIE), 77u64.to_ne_bytes());
    assert_eq!(value(&a, attribute::TX_INFO), [3, 1, 0xff, 0, 0xff, 0, 0xff, 0]);

    // A probe is a broadcast: forwarded, but there is no acknowledgement.
    let outcome = medium.handle(command::FRAME, &from_module(&station.probe(SSID), FREQUENCY));
    assert!(outcome.frame.is_some());
    assert_eq!(value(&parsed(&outcome.reply.unwrap()).1, attribute::FLAGS), 1u32.to_ne_bytes());
    // On another channel: reported, not forwarded.
    let outcome = medium.handle(command::FRAME, &from_module(&frame, 2437));
    assert!(outcome.frame.is_none() && outcome.reply.is_some());
    // To someone else.
    let mut elsewhere = frame.clone();
    elsewhere[4..10].copy_from_slice(&[2, 9, 9, 9, 9, 9]);
    assert!(medium.handle(command::FRAME, &from_module(&elsewhere, FREQUENCY)).frame.is_none());

    // Now the station's device is known, and the beacon goes to it with a timestamp.
    let (messages, heard) = medium.transmit(0x0102_0304, &beacon);
    assert!(heard && messages.len() == 1);
    let (cmd, a) = parsed(&messages[0]);
    assert_eq!(cmd, command::FRAME);
    assert_eq!(value(&a, attribute::ADDR_RECEIVER), DEVICE.0);
    assert_eq!(&value(&a, attribute::FRAME)[24..32], 0x0102_0304u64.to_le_bytes());
    assert_eq!(value(&a, attribute::RX_RATE), 4u32.to_ne_bytes());
    assert_eq!(value(&a, attribute::FREQ), FREQUENCY.to_ne_bytes());

    // To the station itself, and to a stranger.
    let (header, _) = Header::parse(&frame).unwrap();
    let mut reply = beacon.clone();
    reply.frame[4..10].copy_from_slice(&header.address2.0);
    assert!(medium.transmit(0, &reply).1);
    reply.frame[4..10].copy_from_slice(&[2, 9, 9, 9, 9, 9]);
    assert!(!medium.transmit(0, &reply).1);

    // Nonsense does nothing.
    assert_eq!(medium.handle(command::FRAME, &[1, 2, 3]), Default::default());
    assert_eq!(medium.handle(9, &from_module(&frame, FREQUENCY)), Default::default());
}

#[test]
fn rates_are_numbered_per_band() {
    assert_eq!((rate_index(Rate::Mbps6, 2412), rate_index(Rate::Mbps54, 2412)), (4, 11));
    assert_eq!((rate_index(Rate::Mbps6, 5180), rate_index(Rate::Mbps54, 5180)), (0, 7));
}

fn options(arguments: &str, passphrase: Option<&str>) -> Result<Options, String> {
    Options::parse(
        arguments.split_whitespace().map(String::from),
        |name| (name == "WIFINATOR_PASSPHRASE").then(|| passphrase.map(String::from)).flatten(),
        |path| match path {
            "secret" => Ok("from a file\nignored".to_string()),
            _ => Err(io::Error::from(io::ErrorKind::NotFound)),
        },
        BSSID,
    )
}

#[test]
fn the_command_line() {
    let got = options("--ssid home --passphrase-file secret --channel 6", None).unwrap();
    assert_eq!((got.frequency_mhz, got.config.channel, got.tap.as_str()), (2437, Some(6), "wifi0"));
    assert!(matches!(got.config.security, Security::Wpa2(_)));
    assert!(!got.summary().contains("from a file"), "no secrets in the summary");

    let got = options("--ssid N0CALL --open --frequency 3410 --bssid 02:00:00:00:00:05 --no-bridge", None).unwrap();
    assert_eq!((got.frequency_mhz, got.config.channel, got.config.bridge), (3410, None, false));
    assert!(matches!(got.config.security, Security::Open));
    assert!(got.summary().contains("OPEN"));
    assert!(options("--ssid home", Some("environment phrase")).is_ok());

    for (arguments, passphrase) in [
        ("--open", None),
        ("--ssid home", None),
        ("--ssid home", Some("short")),
        ("--ssid home --passphrase-file missing", None),
        ("--ssid home --open --passphrase-file secret", None),
        ("--ssid home --open --channel 14", None),
        ("--ssid home --open --channel 1 --frequency 2412", None),
        ("--ssid home --open --bssid nonsense", None),
        ("--ssid home --open --bogus", None),
        ("--ssid", None),
    ] {
        assert!(options(arguments, passphrase).is_err(), "{arguments}");
    }
}
