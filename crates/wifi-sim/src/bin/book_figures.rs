//! Makes the measured figures and tables of the book.
//!
//!     cargo run --release -p wifi-sim --bin book_figures -- book/src/generated
//!
//! The error measurements are seeded, so a run on any machine gives the same numbers (the speed table does not).

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;
use wifi_phy::mapping::Modulation;
use wifi_phy::rate::CodeRate;
use wifi_phy::{Rate, Receiver, TxOptions, crc, transmit};
use wifi_sim::per::Trial;
use wifi_sim::{Channel, Rng};

const FRAMES: u64 = 2000;
const LENGTH: usize = 1000;
const STEP: f32 = 0.5;

// The plot area, in SVG units.
const WIDTH: f32 = 720.0;
const HEIGHT: f32 = 440.0;
const LEFT: f32 = 64.0;
const RIGHT: f32 = 704.0;
const TOP: f32 = 56.0;
const BOTTOM: f32 = 388.0;
const SNR_MAX: f32 = 22.0;
const PER_MIN: f32 = 0.01;

fn x(snr: f32) -> f32 {
    LEFT + (RIGHT - LEFT) * snr / SNR_MAX
}

/// Logarithmic, from 1 at the top to `PER_MIN` at the bottom.
fn y(per: f32) -> f32 {
    TOP + (BOTTOM - TOP) * per.log10() / PER_MIN.log10()
}

fn trial(rate: Rate, snr: f32, taps: Option<usize>) -> Trial {
    let channel = Channel { snr_db: Some(snr), clock_ppm: 20.0, ..Channel::default() };
    let mut receiver = Receiver::default();
    receiver.config.channel_taps = taps;
    Trial { random_cfo_hz: 100e3, receiver, ..Trial::new(rate, LENGTH, channel) }
}

/// Packet error ratios against signal to noise ratio, until the ratio falls below the plot.
fn curve(rate: Rate, taps: Option<usize>) -> Vec<(f32, f32)> {
    let mut points = Vec::new();
    let mut snr = 0.0;
    while snr <= SNR_MAX {
        let per = trial(rate, snr, taps).losses(FRAMES, 1) as f32 / FRAMES as f32;
        if per < PER_MIN {
            break;
        }
        points.push((snr, per));
        snr += STEP;
    }
    points
}

/// The signal to noise ratio at which a curve crosses 10 %, interpolated on the logarithmic scale.
fn at_ten_percent(points: &[(f32, f32)]) -> Option<f32> {
    points.windows(2).find(|w| w[0].1 >= 0.1 && w[1].1 < 0.1).map(|w| {
        let (a, b) = (w[0], w[1]);
        a.0 + (b.0 - a.0) * (a.1.log10() - (-1.0)) / (a.1.log10() - b.1.log10())
    })
}

fn modulation_class(rate: Rate) -> (&'static str, &'static str) {
    match rate.modulation() {
        Modulation::Bpsk => ("s1", "BPSK"),
        Modulation::Qpsk => ("s2", "QPSK"),
        Modulation::Qam16 => ("s3", "16-QAM"),
        Modulation::Qam64 => ("s4", "64-QAM"),
    }
}

fn dash(rate: CodeRate) -> &'static str {
    match rate {
        CodeRate::Half => "",
        CodeRate::TwoThirds => " stroke-dasharray=\"2 4\"",
        CodeRate::ThreeQuarters => " stroke-dasharray=\"8 5\"",
    }
}

/// The chart as SVG without blank lines, so that it can be included in a Markdown page. Colours come from the book's
/// style sheet, which has a light and a dark set.
fn chart(curves: &[(Rate, Vec<(f32, f32)>)]) -> String {
    let mut s = String::new();
    let w = &mut s;
    let _ = writeln!(
        w,
        "<svg class=\"per-chart\" viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\" aria-label=\"Packet error ratio against signal to noise ratio for the eight rates\">"
    );
    let _ = writeln!(w, "<rect class=\"surface\" width=\"{WIDTH}\" height=\"{HEIGHT}\" rx=\"6\"/>");
    for snr in (0..=SNR_MAX as u32).step_by(2) {
        let px = x(snr as f32);
        let _ = writeln!(w, "<line class=\"grid\" x1=\"{px:.1}\" y1=\"{TOP}\" x2=\"{px:.1}\" y2=\"{BOTTOM}\"/>");
        let _ = writeln!(
            w,
            "<text class=\"tick\" x=\"{px:.1}\" y=\"{}\" text-anchor=\"middle\">{snr}</text>",
            BOTTOM + 18.0
        );
    }
    for (per, label) in [(1.0, "100 %"), (0.3, "30 %"), (0.1, "10 %"), (0.03, "3 %"), (0.01, "1 %")] {
        let py = y(per);
        let class = if per == 0.1 { "criterion" } else { "grid" };
        let _ = writeln!(w, "<line class=\"{class}\" x1=\"{LEFT}\" y1=\"{py:.1}\" x2=\"{RIGHT}\" y2=\"{py:.1}\"/>");
        let _ = writeln!(
            w,
            "<text class=\"tick\" x=\"{}\" y=\"{:.1}\" text-anchor=\"end\">{label}</text>",
            LEFT - 8.0,
            py + 4.0
        );
    }
    let _ = writeln!(
        w,
        "<text class=\"title\" x=\"{}\" y=\"{}\" text-anchor=\"middle\">Signal to noise ratio in 20 MHz (dB)</text>",
        (LEFT + RIGHT) / 2.0,
        HEIGHT - 12.0
    );
    let _ = writeln!(w, "<text class=\"title\" x=\"12\" y=\"22\">Packet error ratio, 1000-octet frames</text>");
    // Legend: colour is the modulation, the line style is the code rate.
    let mut lx = LEFT;
    for rate in [Rate::Mbps6, Rate::Mbps12, Rate::Mbps24, Rate::Mbps48] {
        let (class, name) = modulation_class(rate);
        let _ = writeln!(w, "<line class=\"{class}\" x1=\"{lx}\" y1=\"40\" x2=\"{}\" y2=\"40\"/>", lx + 22.0);
        let _ = writeln!(w, "<text class=\"tick\" x=\"{}\" y=\"44\">{name}</text>", lx + 28.0);
        lx += 96.0;
    }
    lx += 24.0;
    for (rate, name) in [(CodeRate::Half, "rate 1/2"), (CodeRate::TwoThirds, "2/3"), (CodeRate::ThreeQuarters, "3/4")] {
        let _ = writeln!(w, "<line class=\"key\" x1=\"{lx}\" y1=\"40\" x2=\"{}\" y2=\"40\"{}/>", lx + 26.0, dash(rate));
        let _ = writeln!(w, "<text class=\"tick\" x=\"{}\" y=\"44\">{name}</text>", lx + 32.0);
        lx += if rate == CodeRate::Half { 100.0 } else { 70.0 };
    }
    for (rate, points) in curves {
        // Where every frame is lost the curves lie on top of each other: start each at its last such point.
        let lost_all = points.iter().take_while(|p| p.1 >= 0.999).count();
        let points = &points[lost_all.saturating_sub(1)..];
        let (class, name) = modulation_class(*rate);
        let path: Vec<String> = points.iter().map(|&(s, p)| format!("{:.1},{:.1}", x(s), y(p))).collect();
        let _ = writeln!(w, "<polyline class=\"{class}\" points=\"{}\"{}/>", path.join(" "), dash(rate.code_rate()));
        for &(snr, per) in points {
            let _ = writeln!(
                w,
                "<g class=\"point\"><title>{} Mb/s ({name}): {snr} dB, {:.1} % lost</title><circle class=\"hit\" cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"7\"/><circle class=\"{class} dot\" cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"2.5\"/></g>",
                rate.mbps(),
                per * 100.0,
                px = x(snr),
                py = y(per),
            );
        }
        if let Some(&(snr, per)) = points.last() {
            let _ = writeln!(
                w,
                "<text class=\"label\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                x(snr) + 5.0,
                (y(per) + 4.0).min(BOTTOM - 4.0),
                rate.mbps()
            );
        }
    }
    s.push_str("</svg>\n");
    s
}

/// The input level the standard requires a receiver to manage (table 17-18), and the signal to noise ratio left over
/// for the receiver after thermal noise in 20 MHz (-101 dBm) and the 10 dB noise figure the table assumes.
fn standard_sensitivity(rate: Rate) -> (i32, i32) {
    let dbm = match rate {
        Rate::Mbps6 => -82,
        Rate::Mbps9 => -81,
        Rate::Mbps12 => -79,
        Rate::Mbps18 => -77,
        Rate::Mbps24 => -74,
        Rate::Mbps36 => -70,
        Rate::Mbps48 => -66,
        Rate::Mbps54 => -65,
    };
    (dbm, dbm - (-101 + 10))
}

fn sensitivity_table(curves: &[(Rate, Vec<(f32, f32)>)]) -> String {
    let mut s = String::from(
        "| Rate (Mb/s) | Measured SNR for 10 % loss (dB) | Raw channel estimate (dB) | Gain from smoothing (dB) | SNR the standard's level leaves (dB) |\n|---:|---:|---:|---:|---:|\n",
    );
    for (rate, points) in curves {
        let smoothed = at_ten_percent(points).expect("the curve crosses 10 %");
        let raw = at_ten_percent(&curve(*rate, None)).expect("the curve crosses 10 %");
        let _ = writeln!(
            s,
            "| {} | {smoothed:.1} | {raw:.1} | {:.1} | {} |",
            rate.mbps(),
            raw - smoothed,
            standard_sensitivity(*rate).1
        );
    }
    s
}

/// How long the model takes compared with the time the frames occupy the air. One thread.
fn speed_table() -> String {
    let mut s = String::from(
        "| Rate (Mb/s) | Time on air (us) | Transmit (us) | Receive (us) | Receive time / air time |\n|---:|---:|---:|---:|---:|\n",
    );
    let mut rng = Rng::new(4);
    for rate in Rate::ALL {
        let mut psdu = rng.bytes(LENGTH - 4);
        crc::append_fcs(&mut psdu);
        const RUNS: u32 = 200;
        let start = Instant::now();
        let mut samples = Vec::new();
        for _ in 0..RUNS {
            samples = transmit(std::hint::black_box(&psdu), rate, TxOptions::default());
        }
        let tx = start.elapsed().as_secs_f64() * 1e6 / f64::from(RUNS);
        let received = Channel { snr_db: Some(35.0), ..Channel::default() }.apply(&samples, &mut rng);
        let start = Instant::now();
        for _ in 0..RUNS {
            assert_eq!(Receiver::default().receive(std::hint::black_box(&received)).len(), 1);
        }
        let rx = start.elapsed().as_secs_f64() * 1e6 / f64::from(RUNS);
        let air = rate.duration_us(LENGTH);
        let _ = writeln!(s, "| {} | {air} | {tx:.0} | {rx:.0} | {:.1} |", rate.mbps(), rx / f64::from(air));
    }
    s
}

fn main() -> std::io::Result<()> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "book/src/generated".to_string());
    let out = Path::new(&out);
    std::fs::create_dir_all(out)?;
    let curves: Vec<(Rate, Vec<(f32, f32)>)> =
        Rate::ALL.into_iter().map(|r| (r, curve(r, Receiver::default().config.channel_taps))).collect();
    std::fs::write(out.join("per_awgn.svg"), chart(&curves))?;
    std::fs::write(out.join("sensitivity.md"), sensitivity_table(&curves))?;
    std::fs::write(out.join("speed.md"), speed_table())?;
    println!("wrote {}", out.display());
    Ok(())
}
