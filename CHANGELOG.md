# Changelog

Versions count features on the way to 1.0.0, the first release with working Wi-Fi.

## 0.6.0 (2026-11-29)

The receiver's decoding chain in Verilog (part of milestone M4).

- `hdl/rx`: deinterleaver and depuncturer, a soft-input Viterbi decoder (64 states in parallel, traceback depth 96),
  descrambler and frame checksum; SIGNAL field decoding.
- `wifi_phy::fixed::{viterbi, rx}` define it; `scripts/sim-rx.sh` matches them bit for bit, noisy input included.
- Measured in simulation: with 5-bit soft values and this traceback the loss against floating point is about 0.1 dB.
- 82 Mb/s at 200 MHz; meets timing on the xczu48dr (-1).
- `scripts/synth-tx.sh` became `scripts/synth.sh tx|rx_bits`.
- **No front end** (detection, synchronisation, FFT, equaliser) and never run on a board.

## 0.5.0 (2026-11-28)

The transmitter in Verilog (part of milestone M5).

- `hdl/tx`: 6 to 54 Mb/s, PSDU octets in, 20 MS/s samples out; own IFFT, no vendor signal processing blocks.
- `wifi_phy::fixed`: the integer model that defines its arithmetic; it matches the standard's example within the
  table's rounding.
- The simulation (`scripts/sim-tx.sh`) matches the model bit for bit on 29 frames of all rates, with random stalls and
  at the real sample pace. Timing and size from `scripts/synth-tx.sh` are in the book.
- Not connected to a converter and **never run on a board**. No low-level MAC.

## 0.4.0 (2026-11-28)

The access point daemon, `wifinator-ap`.

- Runs `wifi-mac` between a TAP interface and a radio; open or WPA2 networks, on a Wi-Fi channel or any frequency.
- The first radio is the Linux simulation `mac80211_hwsim`; `scripts/hwsim-test.sh` joins `wpa_supplicant` to it.
- Tested with stand-in devices. **The `hwsim` test needs root and has not been run**, so the module's message numbers
  and the whole join with independent software are unconfirmed (milestone M0 is not yet met).

## 0.3.0 (2026-11-28)

The access point's protocol logic (`wifi-mac`), with no input or output of its own.

- Beacons, probes, authentication, association, data forwarding to and between stations, power saving, a simple rate
  control, and open or WPA2-PSK (CCMP) networks.
- Key derivation, the four-way handshake and CCMP match the test vectors of IEEE Std 802.11-2016 Annex J; the key wrap
  matches RFC 3394. **Not independently reviewed.**
- Tested against a test station written for the purpose, not yet against independent Wi-Fi software.
- Not supported, deliberately or not yet: fragmentation (required by the standard; refused here), group key renewal,
  protected management frames, QoS, 802.11b stations.

## 0.2.0 (2026-11-28)

The book, published at <https://jwkunz.github.io/Wifinator/>.

- Chapters on complex baseband, OFDM, the frame, coding and mapping, synchronisation, channel estimation, soft
  decisions and Viterbi decoding, verification and measurement, with excerpts taken from the source and exercises.
- `book_figures` generates the measured chart and tables.

## 0.1.0 (2026-11-28)

The reference model of the OFDM PHY in Rust (milestone M1).

- `wifi-phy`: transmitter and receiver for 6 to 54 Mb/s. The transmitter reproduces the standard's encoding example
  (IEEE Std 802.11-2016 Annex I) bit for bit and all 881 samples to the table's rounding.
- `wifi-sim`: a channel simulator (noise, reflections, carrier and sample clock errors) and packet error
  measurements. 1000-octet frames reach 10 % loss between about 2 dB (6 Mb/s) and 18.5 dB (54 Mb/s) in noise alone,
  with 100 kHz of carrier offset and 20 ppm of clock error.

## 0.0.0 (2026-11-28)

The starting point: design, roadmap, the first two decisions, and the script that extracts the standard's test
vectors from a local copy.
