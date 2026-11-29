# Changelog

Versions count features on the way to 1.0.0, the first release with working Wi-Fi.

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
