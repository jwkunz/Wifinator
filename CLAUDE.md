# Wifinator

Our own 802.11 implementation for the AMD RFSoC 4x2, MIT licensed. First release: a 2.4 GHz OFDM access point
that commercial devices can join.

Start with [docs/design.md](docs/design.md), then [docs/roadmap.md](docs/roadmap.md). Decisions and their reasons
are in `docs/decisions/`. Update them when a decision changes.

## Versions and git

- The project starts at 0.0.0. Each added feature raises the version (the minor number; fixes the patch number) in
  the workspace `Cargo.toml`, with an entry in `CHANGELOG.md` and a `vX.Y.Z` tag.
- **1.0.0 is the first release with working Wi-Fi** on the board.
- Commit as you go. The remote is the **public** repository `jwkunz/Wifinator`: pushing publishes.

## The book

`book/src/` (mdBook, published to GitHub Pages by `.github/workflows/pages.yml` on every push to `main`) teaches the
project to undergraduate ECE students; it ships complete with 1.0.0. **Every feature updates its chapters in the same
change.** Quote code with `{{#include ...:anchor}}` and `// ANCHOR:` comments, never by copying. Explain the standard in
our own words and cite clauses; do not reproduce its text, figures or tables of vectors. Measured figures come from
`cargo run --release -p wifi-sim --bin book_figures` (about 10 minutes); run it again when receiver performance
changes. `scripts/build-site.sh` must pass.

## The standard

IEEE Std 802.11-2016, the maintainer's own copy, at `reference/ieee_802.11-2016.pdf`. `reference/` is ignored by git:
**the repository is public, so never commit the standard or tables copied from it.**
`scripts/extract_annex_vectors.py reference/ieee_802.11-2016.pdf` writes the test vectors to `reference/vectors/`;
the tests that use them are skipped without them.

## The FPGA

`hdl/tx`, `hdl/rx` (Verilog, `default_nettype none`). `wifi_phy::fixed` defines the arithmetic bit for bit: change
model and logic together, regenerate ROMs with `cargo run -p wifi-sim --bin hdl_data -- roms hdl/gen`, then
`scripts/sim-tx.sh`, `scripts/sim-rx.sh` and `scripts/synth.sh tx|rx_bits`. On this machine Vivado is in `~/AMD/2025.2`; the scripts set the library path its tools need.

## Rules

- Implement from the IEEE 802.11 standard. Do not read, copy or adapt openwifi (AGPL) source.
- Signal processing is our own: no AMD FFT, FIR or Viterbi IP, and no `hls::fft` or `hls::fir`. AMD IP and
  primitives are allowed for the RF data converter, clocks, resets, buses and memories.
- No carrier frequency or band-specific timing is fixed in the FPGA logic
  ([decision 0002](docs/decisions/0002-carrier-frequency.md)).
- Software is Rust. FPGA logic is Verilog, with Vitis HLS where it makes sense.
- Anything copied from a third party needs a license compatible with MIT, and its notice.
- Transmit over cables only until the maintainer says otherwise. The ADC inputs have no protection: at least 40 dB
  of attenuation between a commercial Wi-Fi device and the board.

## Related project

`../Hardroxide` generates the Rust HAL from the Vivado XSA and provides the userspace drivers (its `CLAUDE.md` has
the board cautions). Never touch the radio blocks before the clock chips are programmed.
