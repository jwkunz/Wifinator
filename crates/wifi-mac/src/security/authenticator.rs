//! The access point's side of the four-way handshake (12.7.6).
//!
//! 1. We send our nonce.
//! 2. The station answers with its nonce, its security element and a check made with the keys both can now derive.
//! 3. We prove we derived the same keys, repeat our security element and send the group key, encrypted.
//! 4. The station confirms; only now do both ends use the keys.

use super::eapol::{self, KeyFrame, info};
use super::kdf::{self, Pmk, Ptk};
use super::rsn;
use crate::MacAddr;
use crate::mgmt::reason;

/// Time to wait for an answer before sending again (12.7.6.6).
pub const TIMEOUT_US: u64 = 100_000;
/// Transmissions of one message before giving up.
const ATTEMPTS: u32 = 4;
/// The group key's identifier.
pub const GROUP_KEY_ID: u8 = 1;

/// The group key as the handshake delivers it.
#[derive(Clone, Copy)]
pub struct GroupKey {
    pub key: [u8; 16],
    /// The next packet number we will use with it.
    pub next_pn: u64,
}

#[derive(Clone)]
enum State {
    AwaitingMessage2,
    /// The keys derived from message 2.
    AwaitingMessage4(Ptk),
    Done,
}

/// What a received message or a timeout leads to.
pub enum Step {
    /// Nothing to do (the message was ignored).
    Nothing,
    /// Send this EAPOL packet.
    Send(Vec<u8>),
    /// The handshake succeeded: protect traffic with this temporal key.
    Complete([u8; 16]),
    /// Give up and deauthenticate with this reason code.
    Fail(u16),
}

/// One handshake with one station.
pub struct Authenticator {
    pmk: Pmk,
    own: MacAddr,
    station: MacAddr,
    anonce: [u8; 32],
    /// The security element of the station's association request.
    station_element: Vec<u8>,
    state: State,
    replay_counter: u64,
    /// The first counter used for the message now awaiting an answer.
    first_counter: u64,
    attempts: u32,
    deadline: u64,
}

impl Authenticator {
    /// Starts a handshake and returns message 1.
    pub fn start(
        now: u64,
        pmk: Pmk,
        own: MacAddr,
        station: MacAddr,
        anonce: [u8; 32],
        station_element: Vec<u8>,
    ) -> (Self, Vec<u8>) {
        let mut this = Self {
            pmk,
            own,
            station,
            anonce,
            station_element,
            state: State::AwaitingMessage2,
            replay_counter: 0,
            first_counter: 1,
            attempts: 0,
            deadline: 0,
        };
        let message = this.message1(now);
        (this, message)
    }

    /// The temporal key we have derived but not yet put to use. If message 4 is lost, the station has already
    /// installed the key, and may answer our repeated message 3 under its protection.
    pub fn pending_key(&self) -> Option<[u8; 16]> {
        match &self.state {
            State::AwaitingMessage4(ptk) => Some(ptk.tk),
            _ => None,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.state, State::Done)
    }

    /// When [`Authenticator::timeout`] should next be called.
    pub fn deadline(&self) -> Option<u64> {
        (!self.is_done()).then_some(self.deadline)
    }

    fn sent(&mut self, now: u64) {
        self.attempts += 1;
        self.deadline = now + TIMEOUT_US;
    }

    fn message1(&mut self, now: u64) -> Vec<u8> {
        self.replay_counter += 1;
        let mut frame = KeyFrame::new(info::VERSION_AES | info::PAIRWISE | info::ACK, self.replay_counter);
        frame.key_length = 16;
        frame.nonce = self.anonce;
        self.sent(now);
        frame.to_bytes()
    }

    fn message3(&mut self, now: u64, ptk: &Ptk, group: &GroupKey) -> Vec<u8> {
        self.replay_counter += 1;
        let bits = info::VERSION_AES
            | info::PAIRWISE
            | info::INSTALL
            | info::ACK
            | info::MIC
            | info::SECURE
            | info::ENCRYPTED_KEY_DATA;
        let mut frame = KeyFrame::new(bits, self.replay_counter);
        frame.key_length = 16;
        frame.nonce = self.anonce;
        // The station accepts group frames from this number on.
        frame.rsc = group.next_pn.saturating_sub(1);
        let mut data = rsn::element();
        data.extend(eapol::group_key_element(GROUP_KEY_ID, &group.key));
        frame.key_data = eapol::wrap(&ptk.kek, &data);
        self.sent(now);
        frame.signed(&ptk.kck)
    }

    // ANCHOR: receive
    /// Takes an EAPOL packet from the station.
    pub fn receive(&mut self, now: u64, packet: &[u8], group: &GroupKey) -> Step {
        let Some((frame, covered)) = KeyFrame::parse(packet) else {
            return Step::Nothing;
        };
        // A station's answer: pairwise, with a check, not asking for an acknowledgement, not an error report or a
        // request, and answering a message we are waiting on.
        let bits = frame.info;
        let expected = info::PAIRWISE | info::MIC;
        if bits & info::VERSION_MASK != info::VERSION_AES
            || bits & expected != expected
            || bits & (info::ACK | info::ERROR | info::REQUEST) != 0
            || !(self.first_counter..=self.replay_counter).contains(&frame.replay_counter)
        {
            return Step::Nothing;
        }
        match self.state.clone() {
            State::AwaitingMessage2 => {
                let ptk = kdf::pairwise(&self.pmk, self.own, self.station, &self.anonce, &frame.nonce);
                // A wrong check usually means a wrong pass-phrase. Say nothing: the timeout ends it.
                if !eapol::verify(covered, &ptk.kck) {
                    return Step::Nothing;
                }
                // The element must be the one of the association request, or someone changed what we negotiated.
                let element = crate::elements::find_whole(&frame.key_data, crate::elements::RSN);
                if element != Some(self.station_element.as_slice()) {
                    return Step::Fail(reason::HANDSHAKE_ELEMENT_DIFFERS);
                }
                self.attempts = 0;
                self.first_counter = self.replay_counter + 1;
                let message = self.message3(now, &ptk, group);
                self.state = State::AwaitingMessage4(ptk);
                Step::Send(message)
            }
            State::AwaitingMessage4(ptk) => {
                if !eapol::verify(covered, &ptk.kck) {
                    return Step::Nothing;
                }
                self.state = State::Done;
                Step::Complete(ptk.tk)
            }
            State::Done => Step::Nothing,
        }
    }
    // ANCHOR_END: receive

    /// Sends the current message again, or gives up.
    pub fn timeout(&mut self, now: u64, group: &GroupKey) -> Step {
        if self.is_done() || now < self.deadline {
            return Step::Nothing;
        }
        if self.attempts >= ATTEMPTS {
            return Step::Fail(reason::HANDSHAKE_TIMEOUT);
        }
        match self.state.clone() {
            State::AwaitingMessage2 => Step::Send(self.message1(now)),
            State::AwaitingMessage4(ptk) => Step::Send(self.message3(now, &ptk, group)),
            State::Done => Step::Nothing,
        }
    }
}
