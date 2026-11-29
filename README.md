# Wifinator

An IEEE 802.11 implementation of our own for the AMD RFSoC 4x2, under the [MIT license](LICENSE), copyright Numerius
Engineering LLC. The goal of version 1.0.0 is a 2.4 GHz access point (OFDM rates, WPA2 or open) that ordinary devices
can join, with the radio logic in the FPGA and the access point itself written in Rust.

**[Read the book](https://jwkunz.github.io/Wifinator/)**: the theory and practice behind the project, for students.

**Status: under construction.** The Rust model of the radio's physical layer works in simulation, the access point
daemon passes its own tests, and the Verilog transmitter and the receiver's decoding chain match their models in
simulation. The receiver's front end is not built, the daemon has not yet met independent Wi-Fi software, and nothing
runs on the board. See the [changelog](CHANGELOG.md).

```console
$ cargo test                                      # the standard's example is checked if you have its vectors
$ cargo run --release -p wifi-sim --bin per       # packet error ratio against signal to noise ratio
$ cargo build --release -p wifi-ap && sudo scripts/hwsim-test.sh   # a real station joins, over simulated radios
$ scripts/sim-tx.sh                               # the Verilog transmitter against the model (needs Vivado)
$ scripts/sim-rx.sh                               # the Verilog receive chain against the model
```

- [Design](docs/design.md) and [roadmap](docs/roadmap.md)
- Decisions: [Linux interface](docs/decisions/0001-linux-interface.md),
  [carrier frequency](docs/decisions/0002-carrier-frequency.md)

Radio transmission is regulated. Keep the signal on cables unless you have established that you may radiate it.
