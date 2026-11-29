//! The access point against the test station.

mod station;

use station::*;
use wifi_mac::ap::TICK_US;
use wifi_mac::data::{ETHERTYPE_EAPOL, Ethernet};
use wifi_mac::frame::{self, FrameControl, Header};
use wifi_mac::mgmt::{reason, status};
use wifi_mac::security::eapol::{KeyFrame, info};
use wifi_mac::security::kdf::Pmk;
use wifi_mac::{Event, MacAddr, Output, Security, elements};

fn wpa2() -> Security {
    Security::Wpa2(pmk())
}

#[test]
fn probes_are_answered_for_our_name_or_any() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    for name in [SSID, b""] {
        let outputs = ap.receive(0, &station.probe(name));
        let (header, body) = management(&outputs, frame::PROBE_RESPONSE);
        assert_eq!((header.address1, header.address2), (station.address, BSSID));
        // Timestamp, interval, capability (ESS, privacy, short slot), then the elements.
        assert_eq!(le16(&body, 8), 100);
        assert_eq!(le16(&body, 10), 0x0411);
        assert_eq!(elements::find(&body[12..], elements::SSID), Some(SSID));
        assert!(elements::find(&body[12..], elements::RSN).is_some());
        assert_eq!(elements::find(&body[12..], elements::DS_PARAMETER_SET), Some(&[1u8][..]));
    }
    assert!(ap.receive(0, &station.probe(b"someone else")).is_empty());
}

#[test]
fn a_station_joins_a_protected_network_and_exchanges_data() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.join(&mut ap, 0);
    let info = ap.stations().next().unwrap();
    assert!(info.authorized && info.association_id == Some(1));

    // Station to host.
    let outputs = ap.receive(1, &station.data(HOST, 0x0800, b"ping"));
    let got = delivered(&outputs);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].destination, got[0].source, got[0].kind), (HOST, station.address, 0x0800));
    assert_eq!(got[0].payload, b"ping");
    assert!(transmitted(&outputs).is_empty());

    // Host to station.
    let outputs = ap.send(2, &from_host(station.address, b"pong"));
    let frames = transmitted(&outputs);
    assert_eq!(frames.len(), 1);
    assert!(frames[0].token.is_some());
    assert!(!frames[0].frame.windows(4).any(|w| w == b"pong"), "encrypted");
    let (header, ethernet) = station.open(&frames[0].frame).unwrap();
    assert!(header.control.has(FrameControl::PROTECTED));
    assert_eq!(ethernet.payload, b"pong");

    // Host to everyone, under the group key.
    let outputs = ap.send(3, &from_host(MacAddr::BROADCAST, b"all"));
    let (header, ethernet) = station.open(&transmitted(&outputs)[0].frame).unwrap();
    assert_eq!((header.address1, ethernet.payload.as_slice()), (MacAddr::BROADCAST, &b"all"[..]));

    // Station to everyone: to the host, and repeated into the network.
    let outputs = ap.receive(4, &station.data(MacAddr::BROADCAST, 0x0806, b"who has"));
    assert_eq!(delivered(&outputs).len(), 1);
    let (header, ethernet) = station.open(&transmitted(&outputs)[0].frame).unwrap();
    assert_eq!(header.address3, station.address);
    assert_eq!(ethernet.payload, b"who has");
}

#[test]
fn a_station_joins_an_open_network() {
    let mut ap = ap(Security::Open);
    let mut station = Station::new(2);
    station.join(&mut ap, 0);
    let outputs = ap.receive(1, &station.data(HOST, 0x0800, b"hello"));
    assert_eq!(delivered(&outputs)[0].payload, b"hello");
    let outputs = ap.send(2, &from_host(station.address, b"welcome"));
    let (header, ethernet) = station.open(&transmitted(&outputs)[0].frame).unwrap();
    assert!(!header.control.has(FrameControl::PROTECTED));
    assert_eq!(ethernet.payload, b"welcome");
    // Open networks announce no privacy.
    let outputs = ap.receive(3, &station.probe(SSID));
    let (_, body) = management(&outputs, frame::PROBE_RESPONSE);
    assert_eq!(le16(&body, 10), 0x0401);
    assert!(elements::find(&body[12..], elements::RSN).is_none());
}

#[test]
fn nothing_passes_before_the_handshake_ends() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.associate(&mut ap, 0);
    assert!(ap.receive(0, &station.data(HOST, 0x0800, b"early")).is_empty());
    assert!(ap.send(0, &from_host(station.address, b"early")).is_empty());
    assert!(ap.send(0, &from_host(MacAddr::BROADCAST, b"early")).is_empty());
}

#[test]
fn a_wrong_passphrase_times_out() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.pmk = Pmk::from_passphrase("not the right one", SSID).unwrap();
    let outputs = station.associate(&mut ap, 0);
    let message1 = station.eapol(&transmitted(&outputs)[1].frame);
    let (message2, _) = station.message2(&message1);
    assert!(ap.receive(0, &message2).is_empty(), "a bad check is ignored");
    let (mut repeats, mut gone) = (0, None);
    for now in (0..1_000_000).step_by(TICK_US as usize) {
        let outputs = ap.tick(now);
        for t in transmitted(&outputs) {
            let (header, _) = Header::parse(&t.frame).unwrap();
            if header.control.kind() == frame::DATA {
                repeats += 1;
            } else {
                assert_eq!(header.control.subtype(), frame::DEAUTHENTICATION);
            }
        }
        if let Some(Event::Removed(_, code)) = events(&outputs).first() {
            gone = Some((now, *code));
        }
    }
    assert_eq!(repeats, 3, "four transmissions of message 1 in all");
    assert_eq!(gone, Some((400_000, reason::HANDSHAKE_TIMEOUT)));
    assert_eq!(ap.stations().count(), 0);
}

#[test]
fn a_lost_message_4_is_recovered_without_reusing_packet_numbers() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    let outputs = station.associate(&mut ap, 0);
    let message1 = station.eapol(&transmitted(&outputs)[1].frame);
    let (message2, ptk) = station.message2(&message1);
    let outputs = ap.receive(0, &message2);
    let first = station.eapol(&transmitted(&outputs)[0].frame);
    let _lost = station.message4(&first, &ptk);
    // The old message 2 again must not restart anything.
    assert!(ap.receive(1, &message2).is_empty());
    let outputs = ap.tick(200_000);
    let again = station.eapol(&transmitted(&outputs)[0].frame);
    let (a, _) = KeyFrame::parse(&first).unwrap();
    let (b, _) = KeyFrame::parse(&again).unwrap();
    assert!(b.replay_counter > a.replay_counter);
    let message4 = station.message4(&again, &ptk);
    let outputs = ap.receive(200_001, &message4);
    assert_eq!(events(&outputs), [Event::Authorized(station.address)]);
    // A late duplicate changes nothing: keys are installed once, so packet numbers run on.
    station.ptk = Some(ptk);
    let first_data = ap.send(200_002, &from_host(station.address, b"1"));
    assert!(ap.receive(200_003, &message4).iter().all(|o| !matches!(o, Output::Event(Event::Authorized(_)))));
    let second_data = ap.send(200_004, &from_host(station.address, b"2"));
    let number = |o: &[Output]| {
        let frame = &transmitted(o)[0].frame;
        u64::from_le_bytes([frame[24], frame[25], frame[28], frame[29], frame[30], frame[31], 0, 0])
    };
    assert_eq!((number(&first_data), number(&second_data)), (1, 2));
}

#[test]
fn a_repeated_message_4_may_come_encrypted() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    let outputs = station.associate(&mut ap, 0);
    let message1 = station.eapol(&transmitted(&outputs)[1].frame);
    let (message2, ptk) = station.message2(&message1);
    let outputs = ap.receive(0, &message2);
    let first = station.eapol(&transmitted(&outputs)[0].frame);
    let _lost = station.message4(&first, &ptk);
    // The station believes it is done: it has its keys, and protects everything from now on.
    station.ptk = Some(ptk.clone());
    assert!(delivered(&ap.receive(1, &station.data(HOST, 0x0800, b"too soon"))).is_empty());
    let outputs = ap.tick(200_000);
    let (_, ethernet) = {
        // Message 3 again is still sent in the clear.
        let (header, body) = Header::parse(&transmitted(&outputs)[0].frame).unwrap();
        assert!(!header.control.has(FrameControl::PROTECTED));
        (header, Ethernet::from_body(header.address1, header.address3, body).unwrap())
    };
    let (third, _) = KeyFrame::parse(&ethernet.payload).unwrap();
    let bits = info::VERSION_AES | info::PAIRWISE | info::MIC | info::SECURE;
    let reply = KeyFrame::new(bits, third.replay_counter).signed(&ptk.kck);
    let message4 = station.protected_data(BSSID, ETHERTYPE_EAPOL, &reply);
    let outputs = ap.receive(200_001, &message4);
    assert_eq!(events(&outputs), [Event::Authorized(station.address)]);
    // Its packet number is spent; later ones work.
    assert_eq!(events(&ap.receive(200_002, &message4)), [Event::Rejected(station.address)]);
    assert_eq!(delivered(&ap.receive(200_003, &station.data(HOST, 0x0800, b"now"))).len(), 1);
}

#[test]
fn a_changed_security_element_ends_the_handshake() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    let outputs = station.associate(&mut ap, 0);
    let message1 = station.eapol(&transmitted(&outputs)[1].frame);
    // Message 2 carries something else than the association request did.
    station.element = vec![48, 2, 1, 0];
    let (message2, _) = station.message2(&message1);
    let outputs = ap.receive(0, &message2);
    assert_eq!(events(&outputs), [Event::Removed(station.address, reason::HANDSHAKE_ELEMENT_DIFFERS)]);
}

#[test]
fn replayed_and_tampered_frames_are_rejected() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.join(&mut ap, 0);
    let first = station.data(HOST, 0x0800, b"one");
    assert_eq!(delivered(&ap.receive(1, &first)).len(), 1);
    // The radio's own repeat (retry bit, same sequence number) is dropped quietly.
    let mut retry = first.clone();
    retry[1] |= 0x08;
    assert!(ap.receive(2, &retry).is_empty());
    // A replay later, with an old packet number, is rejected.
    let second = station.data(HOST, 0x0800, b"two");
    assert_eq!(delivered(&ap.receive(3, &second)).len(), 1);
    let outputs = ap.receive(4, &first);
    assert_eq!(events(&outputs), [Event::Rejected(station.address)]);
    assert!(delivered(&outputs).is_empty());
    // So is any change to the body or the protected header fields.
    for at in [4 + 12, 24, 34, 40] {
        let mut bad = station.data(HOST, 0x0800, b"three");
        bad[at] ^= 1;
        assert!(delivered(&ap.receive(5, &bad)).is_empty(), "octet {at}");
    }
    // Clear text from an authorised station is refused.
    let key = station.ptk.take();
    assert!(delivered(&ap.receive(6, &station.data(HOST, 0x0800, b"clear"))).is_empty());
    station.ptk = key;
    assert_eq!(delivered(&ap.receive(7, &station.data(HOST, 0x0800, b"four"))).len(), 1);
}

#[test]
fn strangers_are_told_they_are_not_members() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(9);
    let outputs = ap.receive(0, &station.data(HOST, 0x0800, b"hi"));
    let (_, body) = management(&outputs, frame::DEAUTHENTICATION);
    assert_eq!(le16(&body, 0), reason::CLASS3_FROM_UNASSOCIATED);
    // Association without authentication.
    let outputs = ap.receive(0, &station.association(true));
    let (_, body) = management(&outputs, frame::DEAUTHENTICATION);
    assert_eq!(le16(&body, 0), reason::NOT_AUTHENTICATED);
}

/// A way a station can be unsuitable.
type Change = Box<dyn Fn(&mut Station)>;

#[test]
fn unsuitable_stations_are_refused() {
    let tkip = vec![48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 1, 0, 0, 15, 172, 2, 0, 0];
    let enterprise = vec![48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 1, 0, 0];
    let cases: [(Change, u16); 4] = [
        // Only 802.11b rates.
        (Box::new(|s| s.rates = vec![0x82, 0x84, 0x8b, 0x96]), status::BASIC_RATES_UNSUPPORTED),
        (Box::new(move |s| s.element = tkip.clone()), status::INVALID_PAIRWISE_CIPHER),
        (Box::new(move |s| s.element = enterprise.clone()), status::INVALID_AKM),
        (Box::new(|s| s.element.clear()), status::INVALID_ELEMENT),
    ];
    for (change, want) in cases {
        let mut ap = ap(wpa2());
        let mut station = Station::new(1);
        change(&mut station);
        ap.receive(0, &station.authentication());
        let outputs = ap.receive(0, &station.association(true));
        let (_, body) = management(&outputs, frame::ASSOCIATION_RESPONSE);
        assert_eq!(le16(&body, 2), want);
        assert_eq!(ap.stations().next().unwrap().association_id, None);
    }
}

#[test]
fn identifiers_are_numbered_reused_and_limited() {
    let mut config = wifi_mac::Config::new(SSID, BSSID, Security::Open);
    config.max_stations = 3;
    let mut ap = wifi_mac::Ap::new(config, Counting::default()).unwrap();
    let mut stations: Vec<Station> = (1..=4).map(Station::new).collect();
    for station in &mut stations[..3] {
        station.join(&mut ap, 0);
    }
    let outputs = ap.receive(0, &stations[3].authentication());
    let (_, body) = management(&outputs, frame::AUTHENTICATION);
    assert_eq!(le16(&body, 4), status::TOO_MANY_STATIONS);
    // The second leaves; the next to come takes its number.
    let leave = stations[1].management(frame::DEAUTHENTICATION, vec![3, 0]);
    assert_eq!(events(&ap.receive(0, &leave)), [Event::Removed(stations[1].address, 3)]);
    stations[3].join(&mut ap, 0);
    let aid = ap.stations().find(|s| s.address == stations[3].address).unwrap().association_id;
    assert_eq!(aid, Some(2));
}

#[test]
fn stations_reach_each_other_through_us() {
    let mut ap = ap(wpa2());
    let mut a = Station::new(1);
    let mut b = Station::new(2);
    a.join(&mut ap, 0);
    b.join(&mut ap, 0);
    let outputs = ap.receive(1, &a.data(b.address, 0x0800, b"to b"));
    assert!(delivered(&outputs).is_empty());
    let (header, ethernet) = b.open(&transmitted(&outputs)[0].frame).unwrap();
    assert_eq!((header.address1, header.address3), (b.address, a.address));
    assert_eq!(ethernet.payload, b"to b");
    // With bridging off, the host decides.
    let mut config = ap.config().clone();
    config.bridge = false;
    let mut ap = wifi_mac::Ap::new(config, Counting::default()).unwrap();
    let mut a = Station::new(1);
    let mut b = Station::new(2);
    a.join(&mut ap, 0);
    b.join(&mut ap, 0);
    let outputs = ap.receive(1, &a.data(b.address, 0x0800, b"to b"));
    assert_eq!(delivered(&outputs).len(), 1);
    assert!(transmitted(&outputs).is_empty());
}

/// The TIM element of a beacon.
fn tim(beacon: &[u8]) -> Vec<u8> {
    let (_, body) = Header::parse(beacon).unwrap();
    elements::find(&body[12..], elements::TIM).unwrap().to_vec()
}

#[test]
fn frames_wait_for_a_dozing_station() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.join(&mut ap, 0);
    // Clear the beacon schedule up to just after a DTIM (period 2).
    assert_eq!(tim(&ap.beacon().frame), [0, 2, 0, 0]);
    station.dozing = true;
    assert!(ap.receive(1, &station.null()).is_empty());
    for text in [&b"one"[..], b"two", b"three"] {
        assert!(ap.send(2, &from_host(station.address, text)).is_empty(), "held");
    }
    assert!(ap.send(2, &from_host(MacAddr::BROADCAST, b"group")).is_empty(), "held for the DTIM");
    // Not a DTIM: the station's bit (identifier 1) is set, the group bit not yet.
    let beacon = ap.beacon();
    assert_eq!(tim(&beacon.frame), [1, 2, 0, 0b10]);
    assert!(beacon.following.is_empty());
    // The DTIM: group bit set and the group frame follows.
    let beacon = ap.beacon();
    assert_eq!(tim(&beacon.frame), [0, 2, 1, 0b10]);
    assert_eq!(beacon.following.len(), 1);
    assert_eq!(station.open(&beacon.following[0].frame).unwrap().1.payload, b"group");
    // PS-Poll fetches one frame.
    let mut poll = vec![0xa4, 0x10, 1, 0xc0];
    poll.extend(BSSID.0);
    poll.extend(station.address.0);
    let outputs = ap.receive(3, &poll);
    let (header, ethernet) = station.open(&transmitted(&outputs)[0].frame).unwrap();
    assert_eq!(ethernet.payload, b"one");
    assert!(header.control.has(FrameControl::MORE_DATA));
    // Waking releases the rest, in order.
    station.dozing = false;
    let outputs = ap.receive(4, &station.null());
    let got: Vec<(bool, Vec<u8>)> = transmitted(&outputs)
        .iter()
        .map(|t| {
            let (h, e) = station.open(&t.frame).unwrap();
            (h.control.has(FrameControl::MORE_DATA), e.payload)
        })
        .collect();
    assert_eq!(got, [(true, b"two".to_vec()), (false, b"three".to_vec())]);
    // The DTIM bitmap is empty again.
    ap.beacon();
    assert_eq!(tim(&ap.beacon().frame), [0, 2, 0, 0]);
}

#[test]
fn the_traffic_map_reaches_high_identifiers() {
    use wifi_mac::mgmt::Tim;
    let map = Tim { dtim_count: 0, dtim_period: 3, group: true, stations: vec![17, 40] };
    // Octets 2 to 5 of the bitmap; the control octet holds the even offset 2 and the group bit.
    assert_eq!(map.body(), [0, 3, 0b11, 0b10, 0, 0, 1]);
}

#[test]
fn silent_stations_are_removed() {
    let mut ap = ap(wpa2());
    let mut member = Station::new(1);
    member.join(&mut ap, 0);
    let mut half = Station::new(2);
    ap.receive(0, &half.authentication());
    assert!(ap.tick(9_000_000).is_empty());
    let outputs = ap.tick(10_000_000);
    assert_eq!(events(&outputs), [Event::Removed(half.address, reason::PREVIOUS_AUTHENTICATION_INVALID)]);
    assert!(ap.tick(299_000_000).is_empty());
    let outputs = ap.tick(300_000_000);
    assert_eq!(events(&outputs), [Event::Removed(member.address, reason::INACTIVITY)]);
}

#[test]
fn delivery_reports_steer_the_rate() {
    let mut ap = ap(Security::Open);
    let mut station = Station::new(1);
    station.join(&mut ap, 0);
    for _ in 0..200 {
        let outputs = ap.send(1, &from_host(station.address, b"x"));
        let frame = transmitted(&outputs)[0];
        ap.transmitted(frame.token.unwrap(), true);
    }
    assert_eq!(ap.stations().next().unwrap().rate.mbps(), 54);
    for _ in 0..30 {
        let outputs = ap.send(2, &from_host(station.address, b"x"));
        ap.transmitted(transmitted(&outputs)[0].token.unwrap(), false);
    }
    assert_eq!(ap.stations().next().unwrap().rate.mbps(), 6);
}

/// Whatever arrives, the access point must neither crash nor let it through.
#[test]
fn damaged_and_random_frames_are_harmless() {
    let mut ap = ap(wpa2());
    let mut station = Station::new(1);
    station.join(&mut ap, 0);
    let mut other = Station::new(2);
    let outputs = other.associate(&mut ap, 0);
    let message1 = other.eapol(&transmitted(&outputs)[1].frame);
    let (message2, _) = other.message2(&message1);
    let mut poll = vec![0xa4, 0x10, 1, 0xc0];
    poll.extend(BSSID.0);
    poll.extend(station.address.0);
    let samples = [
        station.probe(SSID),
        station.data(HOST, 0x0800, b"payload"),
        other.authentication(),
        other.association(true),
        other.data(BSSID, ETHERTYPE_EAPOL, &KeyFrame::new(info::MIC, 1).to_bytes()),
        message2,
        station.null(),
        poll,
    ];
    let mut x = 0x1234_5678_9abc_def0u64;
    let mut random = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for sample in &samples {
        for length in 0..sample.len() {
            ap.receive(1, &sample[..length]);
        }
        for _ in 0..3000 {
            let mut bad = sample.clone();
            for _ in 0..1 + random() % 4 {
                let at = random() as usize % bad.len();
                bad[at] = random() as u8;
            }
            if random() % 4 == 0 {
                bad.truncate(random() as usize % bad.len());
            }
            for output in ap.receive(1, &bad) {
                // Damaged protected data never gets through.
                if let Output::Deliver(bytes) = output {
                    assert!(Ethernet::parse(&bytes).is_some());
                }
            }
        }
    }
    for _ in 0..20_000 {
        let length = random() as usize % 200;
        let bytes: Vec<u8> = (0..length).map(|_| random() as u8).collect();
        ap.receive(2, &bytes);
        ap.send(2, &bytes);
    }
    ap.tick(10_000_000);
    ap.beacon();
    ap.shutdown();
    assert_eq!(ap.stations().count(), 0);
}
