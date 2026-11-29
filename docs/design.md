# Design

Draft of 2026-11-28. The Rust model of the PHY, the access point software and the FPGA transmitter (in simulation)
exist; nothing has run on the board.

## Scope of the first release

In: access point, 2.4 GHz, 20 MHz, one spatial stream, OFDM rates 6 to 54 Mb/s, WPA2-PSK with CCMP, a few
stations.

Out: DSSS/CCK (802.11b rates), 802.11n and later, station mode, WPA3, QoS, 5 GHz.

The carrier frequency is a run-time setting, so that the same signal can later be used on other frequencies
([decision 0002](decisions/0002-carrier-frequency.md)). The converter rates below are the choice for 2.4 GHz.

Without DSSS/CCK this is **not fully 802.11g compliant**: the standard requires those rates of a 2.4 GHz device.
Legacy 802.11b devices cannot join, and we cannot send protection frames they understand.

## Who does what

| FPGA (hard deadlines) | Rust daemon (everything else) |
|---|---|
| Sample rate conversion, gain control | Beacon contents, probe responses |
| Receiver and transmitter | Authentication, association, station table |
| Checksum (FCS), address filter | WPA2 handshake, group keys, CCMP |
| ACK and CTS replies | Power-save buffering and the TIM |
| Channel sensing, NAV, backoff | Rate selection |
| Retries, TX status | 802.11 to Ethernet conversion, duplicates |
| Timestamp counter (TSF), beacon timing | TAP device |

## Converters and clocks (proposed, not checked in Vivado)

| | Rate | In the FPGA |
|---|---|---|
| ADC | 4.0 GS/s, 2.4 GHz in the second Nyquist zone, decimate by 40 | 100 to 20 MS/s |
| DAC | 8.0 GS/s, first Nyquist zone, interpolate by 40 | 20 to 200 MS/s |

Needs new LMX2594 register files. The board's parts list gives a speed grade -1 chip, whose DAC limit is
8.92 GS/s.

## Timing

A reply must start 16 us after a received frame ends (10 us SIFS plus the 6 us signal extension of OFDM at
2.4 GHz; check the exact tolerances in the standard). This covers converter delay, filters, the Viterbi traceback
and transmitter start, so each block gets a latency budget before it is written. Proposed processing clock:
200 MHz.

## Hardware and software interface

AXI4-Lite registers (carrier-dependent timing included), one interrupt, and packet rings in UltraRAM copied over MMIO (Hardroxide's DMA is
direct-register only, and MMIO is fast enough for these rates).

- TX descriptor: length, rates and retry limits, wants ACK, insert timestamp.
- TX status: acknowledged or not, tries, rate used.
- RX descriptor: length, rate, signal level, timestamp, checksum result, frequency offset.

The daemon sees these through one Rust trait with two backends: the FPGA, and `mac80211_hwsim` for development on a
PC ([decision 0001](decisions/0001-linux-interface.md)).

## FPGA languages

| Verilog | Vitis HLS candidates |
|---|---|
| Converter interface, filters, detection and synchronisation, FFT, Viterbi, transmitter, low MAC, buses | Channel estimation, equaliser, pilot tracking |

HLS code uses fixed point, so that no floating-point cores are pulled in. A block moves to HLS only if it meets its
latency budget.

## Software

| Crate | Contents |
|---|---|
| `wifi-phy` | reference model of the OFDM PHY |
| `wifi-sim` | channel simulator, packet error measurements, the book's figures |
| `wifi-mac` | the access point's protocol logic, without I/O; WPA2 with RustCrypto primitives (MIT or Apache-2.0) |
| `wifi-ap` | the daemon: TAP, event loop, `hwsim` radio |

## The FPGA transmitter

`hdl/tx/wifi_tx.v`: a start handshake (rate, length, scrambler seed), an octet stream in, a sample stream out. It needs
a clock of at least 7 times the sample rate. Its arithmetic is `wifi_phy::fixed`; ROM files in `hdl/gen` are generated
by `hdl_data`.

## The FPGA receiver

Built from the back. `hdl/rx/wifi_rx_bits.v` takes 5-bit soft values and gives the decoded SIGNAL field or the
checked PSDU. Still to do, in front of it: packet detection, frequency and timing synchronisation, FFT, channel
estimation, equaliser with pilot tracking, and the soft demapper, whose output is scaled to about 8 steps per half
point spacing on a subcarrier of average strength.

| Choice | Value | Measured cost against floating point |
|---|---|---|
| Soft value width | 5 bits | about 0.1 dB |
| Traceback | depth 96, 64 bits at a time, from state 0 | about 0.1 dB |

## Verification

A Rust model of the transmitter and receiver comes first. It produces the test vectors for the Verilog and HLS test
benches and decodes recordings from the board. It is checked against the standard's worked OFDM encoding example
and against commercial devices.

## Open

- Gain control design.
- RF front end: LNA, PA, band filter, switch or two antennas.
- Whether the board's Linux image has TUN enabled.
- Group key renewal and fragment reception (the standard requires both).
- The copyright holder to name in `LICENSE`.
