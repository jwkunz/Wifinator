//! The receiver: baseband samples to PSDUs.
//!
//! The steps, each in its own module so that the FPGA blocks can be compared with them:
//!
//! 1. [`sync::detect`]: find the repetition of the short training field, and estimate the frequency offset.
//! 2. [`sync::fine`]: find the long training field to the sample, and refine the frequency offset.
//! 3. [`channel::estimate`]: the channel and the noise from the two long training symbols.
//! 4. [`demod::Demodulator`]: per symbol, transform, track the pilots, equalise and make soft decisions.
//! 5. Deinterleave, depuncture, Viterbi decode, descramble.

pub mod channel;
pub mod demod;
pub mod sync;

use crate::complex::Cf32;
use crate::fixed::viterbi::quantize;
use crate::ofdm::SYMBOL;
use crate::rate::Rate;
use crate::scrambler::Scrambler;
use crate::{SAMPLE_RATE, bits, conv, crc, interleave, signal, viterbi};

/// Receiver settings.
#[derive(Clone, Copy, Debug)]
pub struct RxConfig {
    pub detect: sync::DetectConfig,
    /// How many samples before the estimated symbol boundary the transform window starts, within the cyclic prefix.
    /// This keeps the next symbol out of the window when the timing estimate is late or the first path is not the
    /// strongest.
    pub timing_backoff: usize,
    /// Limit the channel estimate to this many samples of impulse response, which removes most of its noise, unless
    /// the channel is evidently longer. `None` always uses the raw estimate.
    pub channel_taps: Option<usize>,
    /// Decode as the FPGA does, with quantised soft values and a limited traceback, instead of in floating point.
    pub fixed_decoder: Option<FixedDecoder>,
}

/// Settings of the hardware-like decoder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedDecoder {
    /// Bits of a soft value, the sign included.
    pub bits: u32,
    /// Steps per half the distance between constellation points, on a subcarrier of average strength.
    pub scale: f32,
    pub window: crate::fixed::viterbi::Window,
}

impl Default for FixedDecoder {
    fn default() -> Self {
        Self { bits: 5, scale: 8.0, window: crate::fixed::viterbi::WINDOW }
    }
}

impl Default for RxConfig {
    fn default() -> Self {
        Self { detect: sync::DetectConfig::default(), timing_backoff: 4, channel_taps: Some(16), fixed_decoder: None }
    }
}

/// A received frame.
#[derive(Clone, Debug)]
pub struct RxFrame {
    /// Index of the first sample of the preamble, as estimated.
    pub start: usize,
    /// Index just past the last symbol.
    pub end: usize,
    pub rate: Rate,
    /// The PSDU, FCS included.
    pub psdu: Vec<u8>,
    pub fcs_ok: bool,
    /// The scrambler's state after the first seven bits.
    pub scrambler_state: u8,
    /// Carrier frequency offset in hertz: positive when the signal is above where we are tuned.
    pub cfo_hz: f32,
    /// Signal to noise ratio estimated from the long training field, in dB.
    pub snr_db: f32,
    /// Mean power of the long training field's samples.
    pub power: f32,
    /// Error vector magnitude of the data symbols against the nearest constellation points, in dB. It reads better
    /// than the truth when decisions are wrong.
    pub evm_db: f32,
}

/// Why a detection did not become a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RxError {
    /// No long training field followed.
    NoTraining,
    /// The SIGNAL field failed its parity or named no rate.
    Signal,
    /// The buffer ends before the frame does.
    Truncated,
    /// The first bits of the DATA field cannot come from a scrambler.
    Scrambler,
}

impl Receiver {
    /// The factor that turns the demodulator's soft values into units of half the distance between constellation
    /// points on a subcarrier of average strength: the hardware's scale, which does not depend on the noise.
    fn soft_unit(&self, estimate: &channel::Estimate, modulation: crate::mapping::Modulation) -> f32 {
        let used = estimate.channel.iter().filter(|h| h.norm_sqr() > 0.0);
        let (sum, count) = used.fold((0.0, 0), |(s, n), h| (s + h.norm_sqr(), n + 1));
        let k = modulation.scale();
        estimate.noise / (k * k * (sum / count.max(1) as f32).max(1e-20))
    }

    /// Viterbi decoding of a terminated block.
    fn decode(&self, soft: &[f32], unit: f32) -> Vec<u8> {
        match self.config.fixed_decoder {
            None => viterbi::decode(soft, true),
            Some(fixed) => {
                let soft: Vec<i8> = soft.iter().map(|&v| quantize(v * unit * fixed.scale, fixed.bits)).collect();
                crate::fixed::viterbi::decode(&soft, fixed.window)
            }
        }
    }
}

/// The reference receiver.
#[derive(Clone, Copy, Debug, Default)]
pub struct Receiver {
    pub config: RxConfig,
}

impl Receiver {
    pub fn new(config: RxConfig) -> Self {
        Self { config }
    }

    /// All frames found in `samples`, in order. Frames with a wrong FCS are included and marked.
    pub fn receive(&self, samples: &[Cf32]) -> Vec<RxFrame> {
        let mut frames = Vec::new();
        let mut from = 0;
        while let Some(detection) = sync::detect(samples, from, &self.config.detect) {
            match self.decode_at(samples, &detection) {
                Ok(frame) => {
                    from = frame.end.max(detection.at + SYMBOL);
                    frames.push(frame);
                }
                Err(_) => from = detection.at + SYMBOL,
            }
        }
        frames
    }

    // ANCHOR: decode_at
    /// Decodes the frame whose short training field was detected.
    pub fn decode_at(&self, samples: &[Cf32], detection: &sync::Detection) -> Result<RxFrame, RxError> {
        let timing = sync::fine(samples, detection).ok_or(RxError::NoTraining)?;
        let estimate = channel::estimate(samples, &timing, self.config.timing_backoff, self.config.channel_taps)
            .ok_or(RxError::Truncated)?;
        let mut demod = demod::Demodulator::new(&timing, &estimate, self.config.timing_backoff);

        let bpsk = crate::mapping::Modulation::Bpsk;
        let soft = demod.symbol(samples, bpsk).ok_or(RxError::Truncated)?;
        let deinterleaved = interleave::deinterleave(&soft, 48);
        let signal_bits = self.decode(&deinterleaved, self.soft_unit(&estimate, bpsk));
        let (rate, length) = signal::decode(&signal_bits).ok_or(RxError::Signal)?;

        let symbols = rate.data_symbols(length);
        let mut soft = Vec::with_capacity(symbols * rate.n_cbps());
        demod.reset_error();
        for _ in 0..symbols {
            soft.extend(demod.symbol(samples, rate.modulation()).ok_or(RxError::Truncated)?);
        }
        let soft = interleave::deinterleave(&soft, rate.n_cbps());
        let unit = self.soft_unit(&estimate, rate.modulation());
        let soft = conv::depuncture(&soft, rate.code_rate());
        // The encoder returns to zero after the tail; the pad bits behind it carry nothing.
        let used = 16 + 8 * length + 6;
        let (psdu, scrambler_state) = descramble(self.decode(&soft[..2 * used], unit), length)?;

        let fcs_ok = crc::check_fcs(&psdu);
        Ok(RxFrame {
            start: timing.long_start.saturating_sub(sync::PREAMBLE_TO_LONG),
            end: demod.next_symbol_start(),
            rate,
            psdu,
            fcs_ok,
            scrambler_state,
            cfo_hz: timing.cfo * SAMPLE_RATE / (2.0 * std::f32::consts::PI),
            snr_db: estimate.snr_db,
            power: estimate.power,
            evm_db: demod.evm_db(),
        })
    }
    // ANCHOR_END: decode_at
}

/// Undoes the scrambling of decoded DATA bits and returns the PSDU with the scrambler's state.
pub fn descramble(mut data: Vec<u8>, length: usize) -> Result<(Vec<u8>, u8), RxError> {
    let mut first = [0u8; 7];
    first.copy_from_slice(&data[..7]);
    let mut scrambler = Scrambler::from_first_bits(&first).ok_or(RxError::Scrambler)?;
    data[..7].fill(0);
    scrambler.apply(&mut data[7..]);
    let state = first.iter().fold(0u8, |a, &b| (a << 1) | b);
    Ok((bits::to_bytes(&data[16..16 + 8 * length]), state))
}
