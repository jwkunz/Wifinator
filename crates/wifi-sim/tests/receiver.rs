//! How the reference receiver behaves on a simulated channel. The signal to noise ratios are regression guards set a
//! little above the measured 10 % packet error points (book/src/practice/benchmarks.md).

use wifi_phy::{Cf32, Rate, Receiver, TxOptions, crc, transmit};
use wifi_sim::per::Trial;
use wifi_sim::{Channel, Rng};

fn frame(rate: Rate, length: usize, rng: &mut Rng) -> (Vec<u8>, Vec<Cf32>) {
    let mut psdu = rng.bytes(length - 4);
    crc::append_fcs(&mut psdu);
    let samples = transmit(&psdu, rate, TxOptions::default());
    (psdu, samples)
}

#[test]
fn every_rate_and_many_lengths_over_an_ideal_channel() {
    let mut rng = Rng::new(7);
    for rate in Rate::ALL {
        for length in [5, 14, 37, 100, 1536, 4095] {
            let (psdu, samples) = frame(rate, length, &mut rng);
            for window in [false, true] {
                let samples = if window {
                    samples.clone()
                } else {
                    transmit(&psdu, rate, TxOptions { window, ..TxOptions::default() })
                };
                let received = Channel::default().apply(&samples, &mut rng);
                let frames = Receiver::default().receive(&received);
                assert_eq!(frames.len(), 1, "{rate:?} {length}");
                assert!(frames[0].fcs_ok && frames[0].psdu == psdu, "{rate:?} {length}");
                assert_eq!(frames[0].rate, rate);
                assert_eq!(frames[0].start, 300);
            }
        }
    }
}

#[test]
fn packet_error_ratio_near_sensitivity() {
    // 1000 octets, carrier offsets up to 100 kHz, 20 ppm of clock error: at most 10 % lost.
    let points = [3.0, 5.0, 6.0, 9.0, 11.0, 14.5, 19.0, 20.5];
    for (rate, snr) in Rate::ALL.into_iter().zip(points) {
        let channel = Channel { snr_db: Some(snr), clock_ppm: 20.0, ..Channel::default() };
        let trial = Trial { random_cfo_hz: 100e3, ..Trial::new(rate, 1000, channel) };
        let lost = trial.losses(200, 11);
        assert!(lost <= 20, "{rate:?} at {snr} dB: {lost} of 200 lost");
    }
}

#[test]
fn the_longest_frames_survive_clock_and_carrier_error() {
    // The standard allows each side 20 ppm. At 2.4 GHz that is a carrier error of about 100 kHz.
    for rate in [Rate::Mbps6, Rate::Mbps54] {
        for sign in [-1.0, 1.0] {
            let channel =
                Channel { snr_db: Some(28.0), clock_ppm: 40.0 * sign, cfo_hz: 100e3 * sign, ..Channel::default() };
            let lost = Trial::new(rate, 4095, channel).losses(20, 3);
            assert_eq!(lost, 0, "{rate:?}, sign {sign}");
        }
    }
}

#[test]
fn indoor_reflections() {
    for (rate, snr) in [(Rate::Mbps6, 15.0), (Rate::Mbps24, 25.0), (Rate::Mbps54, 35.0)] {
        for spread in [50.0, 100.0] {
            let channel =
                Channel { snr_db: Some(snr), delay_spread_ns: Some(spread), clock_ppm: 20.0, ..Channel::default() };
            let trial = Trial { random_cfo_hz: 100e3, ..Trial::new(rate, 1000, channel) };
            let lost = trial.losses(200, 5);
            assert!(lost <= 10, "{rate:?}, {spread} ns: {lost} of 200 lost");
        }
    }
}

#[test]
fn reflections_longer_than_the_smoothing_allows() {
    // With 200 ns of delay spread the impulse response outlasts the 16 samples the channel estimate is normally
    // limited to; the receiver has to notice and use the raw estimate.
    for (rate, snr, limit) in [(Rate::Mbps6, 20.0, 4), (Rate::Mbps24, 30.0, 12)] {
        let channel = Channel { snr_db: Some(snr), delay_spread_ns: Some(200.0), ..Channel::default() };
        let lost = Trial::new(rate, 1000, channel).losses(300, 17);
        assert!(lost <= limit, "{rate:?}: {lost} of 300 lost");
    }
}

#[test]
fn a_stream_of_frames_at_different_levels() {
    // Frames a short interframe space apart, at very different amplitudes, in one buffer.
    let mut rng = Rng::new(21);
    let mut stream = vec![Cf32::ZERO; 400];
    let mut sent = Vec::new();
    for (i, rate) in Rate::ALL.into_iter().cycle().take(24).enumerate() {
        let (psdu, samples) = frame(rate, 14 + 61 * (i % 9), &mut rng);
        let gain = [1.0, 0.05, 0.4][i % 3];
        stream.extend(samples.iter().map(|v| v.scale(gain)));
        stream.extend([Cf32::ZERO; 320]);
        sent.push(psdu);
    }
    for v in &mut stream {
        // Noise 25 dB below the weakest frames.
        *v += rng.complex_gaussian(wifi_sim::power(&frame(Rate::Mbps6, 100, &mut Rng::new(1)).1) * 0.0025 / 316.0);
    }
    let got = Receiver::default().receive(&stream);
    let good: Vec<&Vec<u8>> = got.iter().filter(|f| f.fcs_ok).map(|f| &f.psdu).collect();
    assert_eq!(good.len(), sent.len());
    assert!(good.iter().zip(&sent).all(|(a, b)| **a == *b));
}

// ANCHOR: nonsense
#[test]
fn noise_and_nonsense_produce_no_frames() {
    let mut rng = Rng::new(99);
    let receiver = Receiver::default();
    // A tenth of a second of noise.
    let noise: Vec<Cf32> = (0..2_000_000).map(|_| rng.complex_gaussian(1.0)).collect();
    assert!(receiver.receive(&noise).iter().all(|f| !f.fcs_ok));
    // A constant and a tone repeat with period 16, so the detector fires; the training check must reject them.
    let constant = vec![Cf32::new(0.3, -0.2); 20_000];
    assert!(receiver.receive(&constant).is_empty());
    let tone: Vec<Cf32> = (0..20_000).map(|n| Cf32::cis(std::f32::consts::TAU * n as f32 / 16.0)).collect();
    assert!(receiver.receive(&tone).is_empty());
    // Values no converter produces must not crash it.
    let broken: Vec<Cf32> =
        (0..4_000).map(|n| Cf32::new(f32::NAN, if n % 7 == 0 { f32::INFINITY } else { 1e30 })).collect();
    receiver.receive(&broken);
    for length in [0, 1, 63, 64, 100, 400, 481] {
        receiver.receive(&noise[..length]);
    }
}
// ANCHOR_END: nonsense

#[test]
fn a_frame_cut_off_anywhere_is_harmless() {
    let mut rng = Rng::new(5);
    let (_, samples) = frame(Rate::Mbps24, 300, &mut rng);
    let received = Channel { snr_db: Some(30.0), ..Channel::default() }.apply(&samples, &mut rng);
    for cut in (0..received.len()).step_by(7) {
        let frames = Receiver::default().receive(&received[..cut]);
        assert!(frames.len() <= 1);
        // Nothing is reported before all of the frame is there.
        if cut < 300 + samples.len() - 20 {
            assert!(frames.is_empty(), "cut at {cut}");
        }
    }
}
