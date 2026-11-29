# Wifinator

An IEEE 802.11 implementation of our own for the AMD RFSoC 4x2, under the MIT license. The goal of version 1.0.0 is a
2.4 GHz access point (OFDM rates, WPA2 or open) that ordinary devices can join, with the radio logic in the FPGA and
the access point itself written in Rust.

**Status: under construction.** Nothing runs on the board yet. See the [changelog](CHANGELOG.md).

- [Design](docs/design.md) and [roadmap](docs/roadmap.md)
- Decisions: [Linux interface](docs/decisions/0001-linux-interface.md),
  [carrier frequency](docs/decisions/0002-carrier-frequency.md)

Radio transmission is regulated. Keep the signal on cables unless you have established that you may radiate it.
