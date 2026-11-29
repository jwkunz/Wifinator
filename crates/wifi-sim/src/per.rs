//! Packet error ratio: send many random frames through a channel and count the ones that do not come back.

use crate::{Channel, Rng};
use wifi_phy::{Rate, Receiver, TxOptions, crc, transmit};

/// One measurement point.
#[derive(Clone, Copy, Debug)]
pub struct Trial {
    pub rate: Rate,
    /// PSDU length in octets, FCS included.
    pub length: usize,
    pub channel: Channel,
    /// Carrier offsets are drawn uniformly from plus or minus this, added to the channel's own.
    pub random_cfo_hz: f64,
    pub receiver: Receiver,
}

impl Trial {
    pub fn new(rate: Rate, length: usize, channel: Channel) -> Self {
        Self { rate, length, channel, random_cfo_hz: 0.0, receiver: Receiver::default() }
    }

    // ANCHOR: frame
    /// Whether frame number `n` of the series with this seed arrives intact.
    pub fn frame(&self, seed: u64, n: u64) -> bool {
        let mut rng = Rng::new(seed ^ n.wrapping_mul(0xa076_1d64_78bd_642f));
        let mut psdu = rng.bytes(self.length - 4);
        crc::append_fcs(&mut psdu);
        let options = TxOptions { scrambler_seed: 1 + (rng.next_u64() % 127) as u8, window: true };
        let samples = transmit(&psdu, self.rate, options);
        let mut channel = self.channel;
        channel.cfo_hz += self.random_cfo_hz * f64::from(2.0 * rng.uniform() - 1.0);
        let received = channel.apply(&samples, &mut rng);
        self.receiver.receive(&received).iter().any(|f| f.fcs_ok && f.psdu == psdu)
    }
    // ANCHOR_END: frame

    /// How many of `frames` are lost, using all processor cores.
    pub fn losses(&self, frames: u64, seed: u64) -> u64 {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|t| {
                    scope.spawn(move || {
                        (t..frames).step_by(threads as usize).filter(|&n| !self.frame(seed, n)).count() as u64
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().expect("a trial panicked")).sum()
        })
    }
}
