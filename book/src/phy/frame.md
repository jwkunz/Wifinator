# Anatomy of a frame

A **PPDU** is what goes on air. At 20 MHz it is (clause 17.3.2):

| Part | Duration | Samples | Purpose |
|---|---|---|---|
| Short training field | 8 µs | 160 | detect the frame, set the gain, coarse frequency |
| Long training field | 8 µs | 160 | timing, fine frequency, channel estimate |
| SIGNAL | 4 µs | 80 | the rate and length of what follows |
| DATA | 4 µs per symbol | 80 each | the payload |

## The training fields

The **short training field** uses only every fourth subcarrier (12 of them). A signal with energy only at multiples of
four subcarrier spacings repeats every 64/4 = 16 samples, so the field is one 16-sample pattern sent ten times. A
receiver can find a repeating signal without knowing anything else about the channel.

The **long training field** sends a known ±1 on all 52 subcarriers: a 32-sample guard, then the same 64-sample symbol
twice. Two copies let the receiver average (better channel estimate) and compare (frequency error, noise level).

Both sequences were chosen to have a low peak-to-average power ratio, which is kind to amplifiers.

## SIGNAL

24 bits: four for the rate, one reserved, twelve for the length in octets (least significant first), an even parity bit
and six zeros. It is always sent at the most robust setting (BPSK, rate 1/2) so that every station can read it, even
stations that cannot decode the data that follows. They then know how long to stay quiet.

## The eight rates

| Mb/s | Modulation | Code rate | Coded bits per symbol | Data bits per symbol |
|---:|---|---|---:|---:|
| 6 | BPSK | 1/2 | 48 | 24 |
| 9 | BPSK | 3/4 | 48 | 36 |
| 12 | QPSK | 1/2 | 96 | 48 |
| 18 | QPSK | 3/4 | 96 | 72 |
| 24 | 16-QAM | 1/2 | 192 | 96 |
| 36 | 16-QAM | 3/4 | 192 | 144 |
| 48 | 64-QAM | 2/3 | 288 | 192 |
| 54 | 64-QAM | 3/4 | 288 | 216 |

## DATA

The data field holds 16 zero bits (the SERVICE field), the octets of the frame, six zero *tail* bits and enough zero
*pad* bits to fill a whole number of symbols:

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rate.rs:data_symbols}}
```

The last four octets of the frame are its **frame check sequence**, a CRC-32. A receiver that computes a different
value discards the frame.

## Joining the pieces

Switching abruptly between symbols spreads energy into neighbouring channels. The standard's example smooths each
boundary by letting adjacent sections overlap in one half-weighted sample; this is informative, and a transmitter may
filter instead, as long as it meets the spectral mask.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/tx.rs:transmit}}
```

## Exercises

1. How long on air is a 1500-octet frame at 6 Mb/s, and at 54 Mb/s?
2. For that frame, what fraction of the 54 Mb/s transmission is preamble and SIGNAL? What does this say about the
   throughput of short frames?
3. Why must the SIGNAL field use the most robust rate?
4. Explain from the Fourier series why using every fourth subcarrier gives a period of 16 samples.
