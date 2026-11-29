//! Finding the signal to noise ratio a receiver needs.

use crate::Channel;
use crate::per::Trial;
use wifi_phy::{Rate, Receiver};

/// The signal to noise ratio at which 10 % of 1000-octet frames are lost, found by stepping upward from `from` in
/// half decibels and interpolating on the logarithm of the ratio. `None` if it is not reached within 15 dB.
pub fn snr_at_ten_percent(
    rate: Rate,
    receiver: Receiver,
    delay_spread_ns: Option<f32>,
    from: f32,
    frames: u64,
) -> Option<f32> {
    let loss = |snr: f32| {
        let channel = Channel { snr_db: Some(snr), clock_ppm: 20.0, delay_spread_ns, ..Channel::default() };
        let trial = Trial { random_cfo_hz: 100e3, receiver, ..Trial::new(rate, 1000, channel) };
        trial.losses(frames, 1) as f32 / frames as f32
    };
    let (mut snr, mut per) = (from, loss(from));
    // Start below the point.
    while per < 0.1 && snr > from - 6.0 {
        snr -= 1.0;
        per = loss(snr);
    }
    for _ in 0..30 {
        let next = loss(snr + 0.5);
        if per >= 0.1 && next < 0.1 {
            let fraction = (per.log10() + 1.0) / (per.log10() - next.max(0.5 / frames as f32).log10());
            return Some(snr + 0.5 * fraction);
        }
        (snr, per) = (snr + 0.5, next);
    }
    None
}
