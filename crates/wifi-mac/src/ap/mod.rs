//! The access point: membership, keys, forwarding and power saving.
//!
//! The caller owns the radio and the network interface. It passes in
//!
//! - every received frame addressed to the network ([`Ap::receive`]),
//! - every Ethernet frame to be sent to stations ([`Ap::send`]),
//! - what became of transmitted frames ([`Ap::transmitted`]),
//! - the time, at least every [`TICK_US`] ([`Ap::tick`]), and
//! - each beacon time ([`Ap::beacon`]),
//!
//! and carries out the [`Output`]s in the order they are returned. Times are in microseconds from any fixed origin.

mod rate;
mod station;

use crate::data::{ETHERTYPE_EAPOL, Ethernet};
use crate::frame::{self, FrameControl, Header, PsPoll};
use crate::mgmt::{self, capability, reason, status};
use crate::security::authenticator::{Authenticator, GROUP_KEY_ID, GroupKey, Step};
use crate::security::kdf::Pmk;
use crate::security::{ccmp, rsn};
use crate::{MacAddr, Random, elements};
use station::{Keys, Station};
use std::collections::{BTreeMap, VecDeque};
use wifi_phy::Rate;

/// How often [`Ap::tick`] should be called at the latest.
pub const TICK_US: u64 = 25_000;
/// Frames held for a dozing station, and group frames held for the next DTIM beacon. The oldest are dropped first.
const QUEUE_LIMIT: usize = 64;
/// A station that authenticated and then did nothing is forgotten after this long.
const JOIN_TIMEOUT_US: u64 = 10_000_000;
/// The rate of management and handshake frames: the one every member can receive.
const MANAGEMENT_RATE: Rate = Rate::Mbps6;

/// How the network is protected.
#[derive(Clone)]
pub enum Security {
    /// No encryption: anyone can join and read everything.
    Open,
    /// WPA2 with a pre-shared key.
    Wpa2(Pmk),
}

/// The network's settings.
#[derive(Clone)]
pub struct Config {
    /// The network name, up to 32 octets.
    pub ssid: Vec<u8>,
    /// Our address, which is also that of the network interface behind us.
    pub bssid: MacAddr,
    /// The channel number to announce, if the frequency has one.
    pub channel: Option<u8>,
    pub security: Security,
    /// In time units of 1024 us.
    pub beacon_interval: u16,
    /// Every how many beacons group frames are delivered to dozing stations.
    pub dtim_period: u8,
    pub max_stations: usize,
    /// Silence after which a member is removed.
    pub inactivity_timeout_us: u64,
    /// Whether frames between two stations are forwarded by us, rather than passed to the network interface only.
    pub bridge: bool,
}

impl Config {
    pub fn new(ssid: impl Into<Vec<u8>>, bssid: MacAddr, security: Security) -> Self {
        Self {
            ssid: ssid.into(),
            bssid,
            channel: Some(1),
            security,
            beacon_interval: 100,
            dtim_period: 2,
            max_stations: 32,
            inactivity_timeout_us: 300_000_000,
            bridge: true,
        }
    }
}

/// Why a [`Config`] cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    SsidTooLong,
    GroupAddress,
    ZeroPeriod,
    TooManyStations,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ConfigError::SsidTooLong => "the network name is longer than 32 octets",
            ConfigError::GroupAddress => "the access point's address is a group address",
            ConfigError::ZeroPeriod => "the beacon interval and the DTIM period must not be zero",
            ConfigError::TooManyStations => "at most 2007 stations can be numbered",
        })
    }
}

impl std::error::Error for ConfigError {}

/// A frame for the radio.
#[derive(Clone, Debug)]
pub struct TxFrame {
    /// The MAC frame without FCS. The radio sets the duration field, and the retry bit when it repeats the frame.
    pub frame: Vec<u8>,
    pub rate: Rate,
    /// Pass this to [`Ap::transmitted`] when the radio knows the outcome. Absent if the outcome is of no interest.
    pub token: Option<u64>,
}

/// Something that happened, for logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Associated(MacAddr),
    /// The station may now exchange data.
    Authorized(MacAddr),
    /// The station is gone, with the reason code.
    Removed(MacAddr, u16),
    /// A protected frame failed its check or repeated an old packet number.
    Rejected(MacAddr),
}

// ANCHOR: outputs
/// What the caller must do.
#[derive(Clone, Debug)]
pub enum Output {
    Transmit(TxFrame),
    /// Hand this Ethernet frame to the network interface.
    Deliver(Vec<u8>),
    Event(Event),
}
// ANCHOR_END: outputs

/// A beacon and the group frames that must follow it.
#[derive(Clone, Debug)]
pub struct Beacon {
    pub frame: Vec<u8>,
    pub rate: Rate,
    pub following: Vec<TxFrame>,
}

/// A station as reported by [`Ap::stations`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationInfo {
    pub address: MacAddr,
    pub association_id: Option<u16>,
    pub authorized: bool,
    pub power_save: bool,
    pub rate: Rate,
    pub queued: usize,
}

/// An access point.
pub struct Ap<R: Random> {
    config: Config,
    random: R,
    stations: BTreeMap<MacAddr, Station>,
    group: GroupKey,
    group_queue: VecDeque<Ethernet>,
    /// Beacons until the next DTIM.
    dtim_count: u8,
    sequence: u16,
    next_token: u64,
    /// Who each pending token's frame went to, and how.
    pending: BTreeMap<u64, (MacAddr, Rate)>,
}

impl<R: Random> Ap<R> {
    pub fn new(config: Config, mut random: R) -> Result<Self, ConfigError> {
        if config.ssid.len() > 32 {
            return Err(ConfigError::SsidTooLong);
        }
        if config.bssid.is_group() {
            return Err(ConfigError::GroupAddress);
        }
        if config.beacon_interval == 0 || config.dtim_period == 0 {
            return Err(ConfigError::ZeroPeriod);
        }
        if config.max_stations > 2007 {
            return Err(ConfigError::TooManyStations);
        }
        let mut key = [0u8; 16];
        random.fill(&mut key);
        Ok(Self {
            config,
            random,
            stations: BTreeMap::new(),
            group: GroupKey { key, next_pn: 1 },
            group_queue: VecDeque::new(),
            dtim_count: 0,
            sequence: 0,
            next_token: 0,
            pending: BTreeMap::new(),
        })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn stations(&self) -> impl Iterator<Item = StationInfo> + '_ {
        self.stations.values().map(|s| StationInfo {
            address: s.address,
            association_id: s.aid,
            authorized: s.authorized,
            power_save: s.power_save,
            rate: s.rate.rate(),
            queued: s.queue.len(),
        })
    }

    fn protected(&self) -> bool {
        matches!(self.config.security, Security::Wpa2(_))
    }

    fn capability(&self) -> u16 {
        let privacy = if self.protected() { capability::PRIVACY } else { 0 };
        capability::ESS | capability::SHORT_SLOT_TIME | privacy
    }

    /// The body of a beacon (with `tim`) or probe response.
    fn announcement(&self, tim: Option<&mgmt::Tim>) -> Vec<u8> {
        let rsn = self.protected().then(rsn::element);
        let network = mgmt::Network {
            ssid: &self.config.ssid,
            beacon_interval: self.config.beacon_interval,
            capability: self.capability(),
            channel: self.config.channel,
            rsn: rsn.as_deref(),
        };
        mgmt::beacon(&network, tim)
    }

    fn next_sequence(&mut self) -> u16 {
        let number = self.sequence;
        self.sequence = (self.sequence + 1) & 0x0fff;
        number << 4
    }

    fn management(&mut self, subtype: u8, to: MacAddr, body: Vec<u8>) -> Vec<u8> {
        let control = FrameControl::new(frame::MANAGEMENT, subtype);
        let mut header = Header::new(control, to, self.config.bssid, self.config.bssid);
        header.sequence_control = self.next_sequence();
        let mut out = header.to_bytes();
        out.extend(body);
        out
    }

    fn send_management(&mut self, out: &mut Vec<Output>, subtype: u8, to: MacAddr, body: Vec<u8>) {
        let frame = self.management(subtype, to, body);
        out.push(Output::Transmit(TxFrame { frame, rate: MANAGEMENT_RATE, token: None }));
    }

    /// Removes a station, telling it so with a deauthentication.
    fn deauthenticate(&mut self, out: &mut Vec<Output>, address: MacAddr, code: u16) {
        self.send_management(out, frame::DEAUTHENTICATION, address, mgmt::reason_body(code));
        self.forget(out, address, code);
    }

    fn forget(&mut self, out: &mut Vec<Output>, address: MacAddr, code: u16) {
        if self.stations.remove(&address).is_some() {
            out.push(Output::Event(Event::Removed(address, code)));
            self.pending.retain(|_, v| v.0 != address);
        }
    }

    /// Removes everyone, for shutting the network down.
    pub fn shutdown(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        let everyone: Vec<MacAddr> = self.stations.keys().copied().collect();
        for address in everyone {
            self.deauthenticate(&mut out, address, reason::LEAVING);
        }
        out
    }

    /// Takes a received frame (without FCS).
    pub fn receive(&mut self, now: u64, received: &[u8]) -> Vec<Output> {
        let mut out = Vec::new();
        if let Some(poll) = PsPoll::parse(received) {
            self.ps_poll(now, &mut out, poll);
            return out;
        }
        let Some((header, body)) = Header::parse(received) else {
            return out;
        };
        let from = header.address2;
        if from.is_group() || from == self.config.bssid {
            return out;
        }
        match header.control.kind() {
            frame::MANAGEMENT => self.receive_management(now, &mut out, &header, body),
            frame::DATA => self.receive_data(now, &mut out, &header, body),
            _ => {}
        }
        out
    }

    // ANCHOR: is_repeat
    /// Whether this is a repeat of the last frame from this station (10.3.2.11). Records the frame.
    fn is_repeat(station: &mut Station, header: &Header) -> bool {
        // One memory for management frames, one for data without and one per traffic identifier.
        let slot = match (header.control.kind(), header.tid()) {
            (frame::MANAGEMENT, _) => 17,
            (_, Some(tid)) => usize::from(tid),
            (_, None) => 16,
        };
        let repeat =
            header.control.has(FrameControl::RETRY) && station.last_sequence[slot] == Some(header.sequence_control);
        station.last_sequence[slot] = Some(header.sequence_control);
        repeat
    }
    // ANCHOR_END: is_repeat

    fn receive_management(&mut self, now: u64, out: &mut Vec<Output>, header: &Header, body: &[u8]) {
        let from = header.address2;
        let ours = header.address1 == self.config.bssid;
        let subtype = header.control.subtype();
        if subtype == frame::PROBE_REQUEST {
            let to_us = ours || header.address1 == MacAddr::BROADCAST;
            let about_us = header.address3 == self.config.bssid || header.address3 == MacAddr::BROADCAST;
            let name = elements::find(body, elements::SSID);
            // An empty name asks for every network.
            if to_us && about_us && name.is_some_and(|n| n.is_empty() || n == self.config.ssid) {
                let response = self.announcement(None);
                self.send_management(out, frame::PROBE_RESPONSE, from, response);
            }
            return;
        }
        if !ours || header.address3 != self.config.bssid || header.fragment_number() != 0 {
            return;
        }
        if header.control.has(FrameControl::MORE_FRAGMENTS) || header.control.has(FrameControl::PROTECTED) {
            return;
        }
        if let Some(station) = self.stations.get_mut(&from) {
            if Self::is_repeat(station, header) {
                return;
            }
            station.last_heard = now;
        }
        match subtype {
            frame::AUTHENTICATION => self.authenticate(now, out, header, body),
            frame::ASSOCIATION_REQUEST => self.associate(now, out, from, body, false),
            frame::REASSOCIATION_REQUEST => self.associate(now, out, from, body, true),
            frame::DISASSOCIATION | frame::DEAUTHENTICATION => {
                let code = body.first_chunk::<2>().map_or(reason::UNSPECIFIED, |b| u16::from_le_bytes(*b));
                self.forget(out, from, code);
            }
            _ => {}
        }
    }

    fn authenticate(&mut self, now: u64, out: &mut Vec<Output>, header: &Header, body: &[u8]) {
        let from = header.address2;
        let Some(fields) = body.first_chunk::<6>() else {
            return;
        };
        let algorithm = u16::from_le_bytes([fields[0], fields[1]]);
        let sequence = u16::from_le_bytes([fields[2], fields[3]]);
        if sequence != 1 {
            return;
        }
        let result = if algorithm != mgmt::OPEN_SYSTEM {
            status::UNSUPPORTED_AUTH_ALGORITHM
        } else if !self.stations.contains_key(&from) && self.stations.len() >= self.config.max_stations {
            status::TOO_MANY_STATIONS
        } else {
            status::SUCCESS
        };
        if result == status::SUCCESS {
            // Authenticating again starts over: any keys and membership end here.
            if self.stations.get(&from).is_some_and(|s| s.aid.is_some()) {
                self.forget(out, from, reason::PREVIOUS_AUTHENTICATION_INVALID);
            }
            let mut station = Station::new(from, now);
            Self::is_repeat(&mut station, header);
            self.stations.insert(from, station);
        }
        let response = mgmt::authentication(algorithm, 2, result);
        self.send_management(out, frame::AUTHENTICATION, from, response);
    }

    /// The lowest association identifier not in use.
    fn free_aid(&self, but_for: MacAddr) -> u16 {
        let mut used: Vec<u16> =
            self.stations.values().filter(|s| s.address != but_for).filter_map(|s| s.aid).collect();
        used.sort_unstable();
        used.iter().fold(1, |free, &aid| if aid == free { free + 1 } else { free })
    }

    fn associate(&mut self, now: u64, out: &mut Vec<Output>, from: MacAddr, body: &[u8], reassociation: bool) {
        if !self.stations.contains_key(&from) {
            self.send_management(out, frame::DEAUTHENTICATION, from, mgmt::reason_body(reason::NOT_AUTHENTICATED));
            return;
        }
        let Some(request) = mgmt::AssociationRequest::parse(body, reassociation) else {
            return;
        };
        if elements::find(request.elements, elements::SSID) != Some(self.config.ssid.as_slice()) {
            return;
        }
        let rates = mgmt::rates_of(request.elements);
        let element = elements::find_whole(request.elements, elements::RSN);
        let mut result = status::SUCCESS;
        if !mgmt::BASIC_RATES.iter().all(|r| rates.contains(r)) {
            result = status::BASIC_RATES_UNSUPPORTED;
        } else if self.protected() {
            result = match element {
                Some(element) => rsn::check(&element[2..]).err().unwrap_or(status::SUCCESS),
                None => status::INVALID_ELEMENT,
            };
        }
        let response_subtype = if reassociation { frame::REASSOCIATION_RESPONSE } else { frame::ASSOCIATION_RESPONSE };
        let capability = self.capability();
        if result != status::SUCCESS {
            let response = mgmt::association_response(capability, result, 0);
            self.send_management(out, response_subtype, from, response);
            return;
        }
        let aid = self.free_aid(from);
        let response = mgmt::association_response(capability, result, aid);
        self.send_management(out, response_subtype, from, response);

        let security = self.config.security.clone();
        let mut anonce = [0u8; 32];
        self.random.fill(&mut anonce);
        let bssid = self.config.bssid;
        let Some(station) = self.stations.get_mut(&from) else {
            return;
        };
        station.aid = Some(aid);
        station.rate = rate::RateControl::new(rates);
        station.keys = None;
        station.authorized = false;
        station.power_save = false;
        station.queue.clear();
        station.last_heard = now;
        out.push(Output::Event(Event::Associated(from)));
        match security {
            Security::Open => {
                station.authorized = true;
                out.push(Output::Event(Event::Authorized(from)));
            }
            Security::Wpa2(pmk) => {
                let element = element.expect("checked above").to_vec();
                let (handshake, message) = Authenticator::start(now, pmk, bssid, from, anonce, element);
                station.handshake = Some(handshake);
                self.send_eapol(out, from, message);
            }
        }
    }

    /// Sends a handshake message: unencrypted until the station has its keys.
    fn send_eapol(&mut self, out: &mut Vec<Output>, to: MacAddr, packet: Vec<u8>) {
        let frame = Ethernet { destination: to, source: self.config.bssid, kind: ETHERTYPE_EAPOL, payload: packet };
        self.transmit_to(out, to, &frame, false);
    }

    /// Builds and sends a data frame to one station, encrypted if it has keys.
    fn transmit_to(&mut self, out: &mut Vec<Output>, to: MacAddr, ethernet: &Ethernet, more: bool) {
        let sequence = self.next_sequence();
        let bssid = self.config.bssid;
        let Some(station) = self.stations.get_mut(&to) else {
            return;
        };
        let mut control = FrameControl::new(frame::DATA, frame::DATA_PLAIN).with(FrameControl::FROM_DS);
        if more {
            control = control.with(FrameControl::MORE_DATA);
        }
        if station.keys.is_some() {
            control = control.with(FrameControl::PROTECTED);
        }
        let mut header = Header::new(control, to, bssid, ethernet.source);
        header.sequence_control = sequence;
        let body = ethernet.to_body();
        let mut bytes = header.to_bytes();
        match &mut station.keys {
            Some(keys) => {
                keys.tx_pn += 1;
                bytes.extend(ccmp::encrypt(&keys.tk, &header, keys.tx_pn, 0, &body));
            }
            None => bytes.extend(body),
        }
        // Handshake messages go at the most robust rate.
        let rate = if ethernet.kind == ETHERTYPE_EAPOL { MANAGEMENT_RATE } else { station.rate.rate() };
        self.next_token += 1;
        self.pending.insert(self.next_token, (to, rate));
        // Reports can be lost; do not let the table grow for ever.
        while self.pending.len() > 1024 {
            self.pending.pop_first();
        }
        out.push(Output::Transmit(TxFrame { frame: bytes, rate, token: Some(self.next_token) }));
    }

    /// Builds a group addressed data frame.
    fn group_frame(&mut self, ethernet: &Ethernet, more: bool) -> TxFrame {
        let mut control = FrameControl::new(frame::DATA, frame::DATA_PLAIN).with(FrameControl::FROM_DS);
        if more {
            control = control.with(FrameControl::MORE_DATA);
        }
        if self.protected() {
            control = control.with(FrameControl::PROTECTED);
        }
        let mut header = Header::new(control, ethernet.destination, self.config.bssid, ethernet.source);
        header.sequence_control = self.next_sequence();
        let body = ethernet.to_body();
        let mut bytes = header.to_bytes();
        if self.protected() {
            bytes.extend(ccmp::encrypt(&self.group.key, &header, self.group.next_pn, GROUP_KEY_ID, &body));
            self.group.next_pn += 1;
        } else {
            bytes.extend(body);
        }
        TxFrame { frame: bytes, rate: MANAGEMENT_RATE, token: None }
    }

    /// Sends an Ethernet frame to every member, now or after the next DTIM beacon if anyone is dozing.
    fn send_group(&mut self, out: &mut Vec<Output>, ethernet: Ethernet) {
        if !self.stations.values().any(|s| s.authorized) {
            return;
        }
        // Behind frames already held, or they would overtake them.
        if !self.group_queue.is_empty() || self.stations.values().any(|s| s.authorized && s.power_save) {
            if self.group_queue.len() >= QUEUE_LIMIT {
                self.group_queue.pop_front();
            }
            self.group_queue.push_back(ethernet);
        } else {
            let frame = self.group_frame(&ethernet, false);
            out.push(Output::Transmit(frame));
        }
    }

    /// Sends an Ethernet frame to one member, or holds it while the member dozes.
    fn send_individual(&mut self, out: &mut Vec<Output>, ethernet: Ethernet) {
        let to = ethernet.destination;
        let Some(station) = self.stations.get_mut(&to).filter(|s| s.authorized) else {
            return;
        };
        if station.power_save {
            if station.queue.len() >= QUEUE_LIMIT {
                station.queue.pop_front();
            }
            station.queue.push_back(ethernet);
        } else {
            self.transmit_to(out, to, &ethernet, false);
        }
    }

    /// Takes an Ethernet frame from the network interface.
    pub fn send(&mut self, _now: u64, ethernet: &[u8]) -> Vec<Output> {
        let mut out = Vec::new();
        let Some(ethernet) = Ethernet::parse(ethernet) else {
            return out;
        };
        // Key traffic is ours alone to send.
        if ethernet.kind == ETHERTYPE_EAPOL {
            return out;
        }
        if ethernet.destination.is_group() {
            self.send_group(&mut out, ethernet);
        } else {
            self.send_individual(&mut out, ethernet);
        }
        out
    }

    // ANCHOR: power_state
    /// Follows the station's power management bit, and releases held frames when it wakes.
    fn power_state(&mut self, out: &mut Vec<Output>, address: MacAddr, dozing: bool) {
        let Some(station) = self.stations.get_mut(&address) else {
            return;
        };
        station.power_save = dozing;
        if !dozing && !station.queue.is_empty() {
            let held: Vec<Ethernet> = station.queue.drain(..).collect();
            for (i, ethernet) in held.iter().enumerate() {
                self.transmit_to(out, address, ethernet, i + 1 < held.len());
            }
        }
    }
    // ANCHOR_END: power_state

    fn ps_poll(&mut self, now: u64, out: &mut Vec<Output>, poll: PsPoll) {
        if poll.bssid != self.config.bssid {
            return;
        }
        let Some(station) = self.stations.get_mut(&poll.transmitter) else {
            return;
        };
        if station.aid != Some(poll.association_id) {
            return;
        }
        station.last_heard = now;
        if let Some(ethernet) = station.queue.pop_front() {
            let more = !station.queue.is_empty();
            self.transmit_to(out, poll.transmitter, &ethernet, more);
        }
    }

    // ANCHOR: receive_data
    fn receive_data(&mut self, now: u64, out: &mut Vec<Output>, header: &Header, body: &[u8]) {
        let from = header.address2;
        let control = header.control;
        // Only frames on their way to us from a member.
        if header.address1 != self.config.bssid
            || !control.has(FrameControl::TO_DS)
            || control.has(FrameControl::FROM_DS)
        {
            return;
        }
        let protected = self.protected();
        let bssid = self.config.bssid;
        let Some(station) = self.stations.get_mut(&from).filter(|s| s.aid.is_some()) else {
            // Tell a station that believes it is a member that it is not.
            let body = mgmt::reason_body(reason::CLASS3_FROM_UNASSOCIATED);
            self.send_management(out, frame::DEAUTHENTICATION, from, body);
            return;
        };
        station.last_heard = now;
        let repeat = Self::is_repeat(station, header);
        let dozing = control.has(FrameControl::POWER_MANAGEMENT);
        if repeat {
            self.power_state(out, from, dozing);
            return;
        }
        // Fragments and aggregates are not supported: we announce neither, and accepting pieces of frames is a known
        // source of attacks.
        let aggregated = header.qos.is_some_and(|q| q & 0x80 != 0);
        if control.has(FrameControl::MORE_FRAGMENTS) || header.fragment_number() != 0 || aggregated {
            return;
        }
        if control.subtype() & frame::DATA_NULL != 0 {
            self.power_state(out, from, dozing);
            return;
        }

        let plaintext;
        let body = if control.has(FrameControl::PROTECTED) {
            let pending = station.handshake.as_ref().and_then(Authenticator::pending_key);
            if let (None, Some(tk)) = (&station.keys, pending) {
                // Before the keys are installed, the only protected frame of any use is a repeated message 4.
                if let Some(d) = ccmp::decrypt(&tk, header, body)
                    && let Some(ethernet) = Ethernet::from_body(header.address3, from, &d.plaintext)
                    && ethernet.kind == ETHERTYPE_EAPOL
                    && ethernet.destination == bssid
                {
                    self.handshake(now, out, from, &ethernet.payload);
                    // The station has used this packet number.
                    if let Some(keys) = self.stations.get_mut(&from).and_then(|s| s.keys.as_mut()) {
                        keys.rx_pn[header.tid().map_or(16, usize::from)] = d.pn;
                    }
                }
                return;
            }
            let slot = header.tid().map_or(16, usize::from);
            let decrypted = station.keys.as_mut().and_then(|keys| {
                let d = ccmp::decrypt(&keys.tk, header, body)?;
                // Replays repeat a packet number.
                (d.key_id == 0 && d.pn > keys.rx_pn[slot]).then(|| {
                    keys.rx_pn[slot] = d.pn;
                    d.plaintext
                })
            });
            let Some(decrypted) = decrypted else {
                out.push(Output::Event(Event::Rejected(from)));
                return;
            };
            plaintext = decrypted;
            plaintext.as_slice()
        } else {
            body
        };
        // Only now, from a frame we accept, learn the power state.
        self.power_state(out, from, dozing);

        let Some(ethernet) = Ethernet::from_body(header.address3, from, body) else {
            return;
        };
        let encrypted = control.has(FrameControl::PROTECTED);
        if ethernet.kind == ETHERTYPE_EAPOL {
            if ethernet.destination == self.config.bssid {
                self.handshake(now, out, from, &ethernet.payload);
            }
            return;
        }
        let Some(station) = self.stations.get(&from) else {
            return;
        };
        // On a protected network, data counts only if it came protected from an authorised station.
        if !station.authorized || (protected && !encrypted) {
            return;
        }
        let to = ethernet.destination;
        if to.is_group() {
            out.push(Output::Deliver(ethernet.to_bytes()));
            if self.config.bridge {
                self.send_group(out, ethernet);
            }
        } else if self.config.bridge && self.stations.get(&to).is_some_and(|s| s.authorized) {
            self.send_individual(out, ethernet);
        } else {
            out.push(Output::Deliver(ethernet.to_bytes()));
        }
    }
    // ANCHOR_END: receive_data

    fn handshake(&mut self, now: u64, out: &mut Vec<Output>, from: MacAddr, packet: &[u8]) {
        let group = self.group;
        let Some(handshake) = self.stations.get_mut(&from).and_then(|s| s.handshake.as_mut()) else {
            return;
        };
        let step = handshake.receive(now, packet, &group);
        self.follow(out, from, step);
    }

    fn follow(&mut self, out: &mut Vec<Output>, address: MacAddr, step: Step) {
        match step {
            Step::Nothing => {}
            Step::Send(message) => self.send_eapol(out, address, message),
            Step::Complete(tk) => {
                if let Some(station) = self.stations.get_mut(&address) {
                    // Installed once per handshake, so packet numbers never restart under the same key.
                    station.keys = Some(Keys { tk, tx_pn: 0, rx_pn: [0; 17] });
                    station.authorized = true;
                    station.handshake = None;
                    out.push(Output::Event(Event::Authorized(address)));
                }
            }
            Step::Fail(code) => self.deauthenticate(out, address, code),
        }
    }

    /// Learns what became of a transmitted frame: whether any attempt was acknowledged.
    pub fn transmitted(&mut self, token: u64, acknowledged: bool) {
        if let Some((address, rate)) = self.pending.remove(&token)
            && let Some(station) = self.stations.get_mut(&address)
        {
            station.rate.report(rate, acknowledged);
        }
    }

    /// Does what the passing of time requires: handshake repeats and the removal of silent stations.
    pub fn tick(&mut self, now: u64) -> Vec<Output> {
        let mut out = Vec::new();
        let group = self.group;
        let mut steps = Vec::new();
        for station in self.stations.values_mut() {
            let silent = now.saturating_sub(station.last_heard);
            if station.aid.is_none() && silent >= JOIN_TIMEOUT_US {
                steps.push((station.address, Step::Fail(reason::PREVIOUS_AUTHENTICATION_INVALID)));
            } else if silent >= self.config.inactivity_timeout_us {
                steps.push((station.address, Step::Fail(reason::INACTIVITY)));
            } else if let Some(handshake) = &mut station.handshake {
                steps.push((station.address, handshake.timeout(now, &group)));
            }
        }
        for (address, step) in steps {
            self.follow(&mut out, address, step);
        }
        out
    }

    // ANCHOR: beacon
    /// The beacon to send now. Call this at every beacon interval.
    pub fn beacon(&mut self) -> Beacon {
        let dtim = self.dtim_count == 0;
        let tim = mgmt::Tim {
            dtim_count: self.dtim_count,
            dtim_period: self.config.dtim_period,
            group: dtim && !self.group_queue.is_empty(),
            stations: self.stations.values().filter(|s| !s.queue.is_empty()).filter_map(|s| s.aid).collect(),
        };
        let body = self.announcement(Some(&tim));
        let frame = self.management(frame::BEACON, MacAddr::BROADCAST, body);
        let mut following = Vec::new();
        if dtim {
            let held: Vec<Ethernet> = self.group_queue.drain(..).collect();
            for (i, ethernet) in held.iter().enumerate() {
                following.push(self.group_frame(ethernet, i + 1 < held.len()));
            }
            self.dtim_count = self.config.dtim_period;
        }
        self.dtim_count -= 1;
        Beacon { frame, rate: MANAGEMENT_RATE, following }
    }
    // ANCHOR_END: beacon
}
