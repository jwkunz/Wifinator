//! What the hardware's shortcuts in the decoder cost: soft values of a few bits and a limited traceback.
//!
//!     cargo run --release -p wifi-sim --bin decoder_study -- book/src/generated
//!
//! Costs are the extra signal to noise ratio needed for 10 % packet loss, compared with floating point.

use std::fmt::Write as _;
use wifi_phy::fixed::viterbi::{WINDOW, Window};
use wifi_phy::rx::FixedDecoder;
use wifi_phy::{Rate, Receiver};
use wifi_sim::study::snr_at_ten_percent;

const FRAMES: u64 = 1000;

/// The cases: rate, delay spread, and a signal to noise ratio just below the floating point result.
const CASES: [(Rate, Option<f32>, f32, &str); 4] = [
    (Rate::Mbps6, None, 1.0, "6 Mb/s"),
    (Rate::Mbps24, None, 8.5, "24 Mb/s"),
    (Rate::Mbps54, None, 17.5, "54 Mb/s"),
    (Rate::Mbps24, Some(100.0), 14.0, "24 Mb/s, 100 ns reflections"),
];

fn receiver(fixed_decoder: Option<FixedDecoder>) -> Receiver {
    let mut receiver = Receiver::default();
    receiver.config.fixed_decoder = fixed_decoder;
    receiver
}

fn table(title: &str, rows: &[(String, FixedDecoder)], reference: &[f32; 4]) -> String {
    let mut s = format!("| {title} |");
    for case in CASES {
        let _ = write!(s, " {} |", case.3);
    }
    s.push_str("\n|---|---:|---:|---:|---:|\n");
    for (name, decoder) in rows {
        let _ = write!(s, "| {name} |");
        for ((rate, spread, from, _), float) in CASES.into_iter().zip(reference) {
            match snr_at_ten_percent(rate, receiver(Some(*decoder)), spread, from, FRAMES) {
                Some(snr) => {
                    let _ = write!(s, " {:+.1} dB |", snr - float);
                }
                None => s.push_str(" fails |"),
            }
        }
        s.push('\n');
        eprintln!("{}", s.lines().last().unwrap_or_default());
    }
    s
}

fn main() -> std::io::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "book/src/generated".to_string());
    let reference: [f32; 4] = CASES.map(|(rate, spread, from, name)| {
        let snr = snr_at_ten_percent(rate, receiver(None), spread, from, FRAMES).expect("floating point works");
        eprintln!("floating point, {name}: {snr:.2} dB");
        snr
    });
    let base = FixedDecoder::default();

    let scales: Vec<(String, FixedDecoder)> = [3.0, 5.0, 8.0, 12.0, 20.0]
        .into_iter()
        .map(|scale| (format!("scale {scale}"), FixedDecoder { scale, ..base }))
        .collect();
    let widths: Vec<(String, FixedDecoder)> = [(3, 2.0), (4, 4.0), (5, 8.0), (6, 16.0)]
        .into_iter()
        .map(|(bits, scale)| (format!("{bits} bits (scale {scale})"), FixedDecoder { bits, scale, ..base }))
        .collect();
    let windows: Vec<(String, FixedDecoder)> = [32, 48, 64, 96]
        .into_iter()
        .flat_map(|depth| {
            [false, true].map(|from_best| {
                let window = Window { depth, from_best, ..WINDOW };
                let start = if from_best { "best state" } else { "state 0" };
                (format!("depth {depth}, from {start}"), FixedDecoder { window, ..base })
            })
        })
        .collect();

    let mut s = String::new();
    let _ = writeln!(s, "{}", table("Soft value scale (5 bits)", &scales, &reference));
    let _ = writeln!(s, "{}", table("Soft value width", &widths, &reference));
    let _ = writeln!(s, "{}", table("Traceback (5 bits)", &windows, &reference));
    let _ = writeln!(s, "{FRAMES} frames of 1000 octets per point; differences of 0.1 to 0.2 dB are within the noise.");
    std::fs::create_dir_all(&out)?;
    std::fs::write(std::path::Path::new(&out).join("decoder.md"), s)
}
