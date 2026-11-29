//! The access point daemon: [`wifi_mac::Ap`] between a [`Radio`] and a [`Network`] interface.
//!
//! [`Daemon`] is the whole behaviour with the clock passed in, so it can be tested with stand-ins; `main` supplies the
//! real devices and the waiting.

pub mod hwsim;
pub mod netlink;
pub mod options;
pub mod tap;

use std::io;
use std::os::fd::RawFd;
use wifi_mac::ap::TICK_US;
use wifi_mac::{Ap, Output, Random, TxFrame};

/// The kernel's random generator.
pub struct SystemRandom;

impl Random for SystemRandom {
    fn fill(&mut self, bytes: &mut [u8]) {
        // Without randomness there are no safe keys: stop rather than continue.
        getrandom::fill(bytes).expect("the system's random generator failed");
    }
}

// ANCHOR: radio
/// A radio: the thing with microsecond deadlines under the access point.
///
/// It sends frames, repeats them until acknowledged, acknowledges what is addressed to us, writes the timestamp into
/// beacons and probe responses, and appends and checks the frame check sequence.
pub trait Radio {
    /// A descriptor that becomes readable when [`Radio::receive`] has something to do.
    fn descriptor(&self) -> RawFd;

    /// The next received frame, without FCS, if one is waiting. Does not block.
    fn receive(&mut self) -> io::Result<Option<Vec<u8>>>;

    /// Sends a frame. For individually addressed frames, reports whether it was acknowledged, if that is already
    /// known.
    fn transmit(&mut self, now: u64, frame: &TxFrame) -> io::Result<Option<bool>>;
}
// ANCHOR_END: radio

/// The network interface behind the access point, carrying Ethernet frames.
pub trait Network {
    fn descriptor(&self) -> RawFd;

    /// The next frame from the host, if one is waiting. Does not block.
    fn receive(&mut self) -> io::Result<Option<Vec<u8>>>;

    fn deliver(&mut self, frame: &[u8]) -> io::Result<()>;
}

/// The most frames taken from one source before the clock is looked at again.
const BATCH: usize = 64;

/// An access point with its devices.
pub struct Daemon<A: Radio, N: Network, R: Random> {
    pub ap: Ap<R>,
    pub radio: A,
    pub network: N,
    next_beacon: u64,
    next_tick: u64,
    /// Receives a line for every event.
    pub log: Box<dyn FnMut(&str)>,
}

impl<A: Radio, N: Network, R: Random> Daemon<A, N, R> {
    pub fn new(ap: Ap<R>, radio: A, network: N, now: u64) -> Self {
        Self { ap, radio, network, next_beacon: now, next_tick: now, log: Box::new(|_| {}) }
    }

    /// When [`Daemon::step`] must run next even if no frame arrives.
    pub fn deadline(&self) -> u64 {
        self.next_beacon.min(self.next_tick)
    }

    // ANCHOR: step
    /// Handles everything that is waiting or due.
    pub fn step(&mut self, now: u64) -> io::Result<()> {
        if now >= self.next_beacon {
            let beacon = self.ap.beacon();
            let frame = TxFrame { frame: beacon.frame, rate: beacon.rate, token: None };
            self.radio.transmit(now, &frame)?;
            for frame in &beacon.following {
                self.radio.transmit(now, frame)?;
            }
            // Keep the schedule; skip beacons we are too late for.
            let interval = u64::from(self.ap.config().beacon_interval) * 1024;
            self.next_beacon += interval * ((now - self.next_beacon) / interval + 1);
        }
        if now >= self.next_tick {
            let outputs = self.ap.tick(now);
            self.perform(now, outputs)?;
            self.next_tick = now + TICK_US;
        }
        for _ in 0..BATCH {
            let Some(frame) = self.radio.receive()? else { break };
            let outputs = self.ap.receive(now, &frame);
            self.perform(now, outputs)?;
        }
        for _ in 0..BATCH {
            let Some(frame) = self.network.receive()? else { break };
            let outputs = self.ap.send(now, &frame);
            self.perform(now, outputs)?;
        }
        Ok(())
    }
    // ANCHOR_END: step

    /// Ends the network, telling the members.
    pub fn shutdown(&mut self, now: u64) -> io::Result<()> {
        let outputs = self.ap.shutdown();
        self.perform(now, outputs)
    }

    fn perform(&mut self, now: u64, outputs: Vec<Output>) -> io::Result<()> {
        for output in outputs {
            match output {
                Output::Transmit(frame) => {
                    let acknowledged = self.radio.transmit(now, &frame)?;
                    if let (Some(token), Some(acknowledged)) = (frame.token, acknowledged) {
                        self.ap.transmitted(token, acknowledged);
                    }
                }
                Output::Deliver(frame) => {
                    // The interface may be down or full: losing a frame is allowed, ending the network is not.
                    if let Err(error) = self.network.deliver(&frame) {
                        (self.log)(&format!("frame for the host lost: {error}"));
                    }
                }
                Output::Event(event) => (self.log)(&format!("{event:?}")),
            }
        }
        Ok(())
    }
}
