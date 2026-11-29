//! Packet error ratio against signal to noise ratio, for each rate.
//!
//!     cargo run --release -p wifi-sim --bin per -- [options]
//!
//! Options, with defaults:
//!
//! ```text
//! --frames N           frames per point (500)
//! --length OCTETS      PSDU length (1000)
//! --cfo HZ             carrier offsets drawn uniformly within plus or minus this (100000)
//! --ppm PPM            sample clock offset (20)
//! --delay-spread NS    reflections with this delay spread (none)
//! --from DB --to DB    range of signal to noise ratios (0 to 30)
//! --step DB            (1)
//! --rate MBPS          one rate only (all)
//! --taps N|raw         length limit of the channel estimate (16)
//! ```

use wifi_phy::{Rate, Receiver};
use wifi_sim::Channel;
use wifi_sim::per::Trial;

fn main() {
    let mut frames = 500u64;
    let mut length = 1000usize;
    let mut cfo = 100e3;
    let mut ppm = 20.0;
    let mut spread = None;
    let (mut from, mut to, mut step) = (0.0f32, 30.0f32, 1.0f32);
    let mut rates = Rate::ALL.to_vec();
    let mut receiver = Receiver::default();

    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        let value = args.next().unwrap_or_else(|| panic!("{option} needs a value"));
        let number = || value.parse::<f64>().unwrap_or_else(|_| panic!("{option}: not a number: {value}"));
        match option.as_str() {
            "--frames" => frames = number() as u64,
            "--length" => length = number() as usize,
            "--cfo" => cfo = number(),
            "--ppm" => ppm = number(),
            "--delay-spread" => spread = Some(number() as f32),
            "--from" => from = number() as f32,
            "--to" => to = number() as f32,
            "--step" => step = number() as f32,
            "--rate" => rates = vec![Rate::from_mbps(number() as u32).expect("no such rate")],
            "--taps" => receiver.config.channel_taps = (value != "raw").then(|| number() as usize),
            _ => panic!("unknown option {option}"),
        }
    }

    println!(
        "{length} octets, {frames} frames per point, carrier offset +-{cfo} Hz, clock {ppm} ppm, delay spread {}",
        spread.map_or("none".to_string(), |s| format!("{s} ns"))
    );
    println!("rate  SNR(dB)  PER");
    for rate in rates {
        let mut snr = from;
        let mut clean = 0;
        while snr <= to + 1e-3 && clean < 2 {
            let channel = Channel { snr_db: Some(snr), clock_ppm: ppm, delay_spread_ns: spread, ..Channel::default() };
            let trial = Trial { random_cfo_hz: cfo, receiver, ..Trial::new(rate, length, channel) };
            let per = trial.losses(frames, 1) as f64 / frames as f64;
            if per < 0.999 {
                println!("{:>4}  {snr:>7.1}  {per:.3}", rate.mbps());
            }
            // Two points in a row without losses end the series.
            clean = if per == 0.0 { clean + 1 } else { 0 };
            snr += step;
        }
    }
}
