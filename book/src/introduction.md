# About this book

Wifinator is an implementation of the IEEE 802.11 wireless LAN standard ("Wi-Fi"), written from the standard, for the
AMD RFSoC 4x2 board. This book explains how it works and how it was built. It is written for undergraduate students
of electrical and computer engineering.

> **Work in progress.** The project is on its way to version 1.0.0, the first release with working Wi-Fi. So far the
> *model* of the radio's physical layer and the access point software run on a computer, and in the FPGA the
> *transmitter* and the receiver's *decoding* half pass simulation. The receiver's front end, the low-level MAC and
> operation on the board are not built yet; their chapters will appear as they are.

## The goal

A small access point that a phone or laptop can join:

| | |
|---|---|
| Band | 2.4 GHz, with the carrier frequency adjustable |
| Signal | 20 MHz OFDM, 6 to 54 Mb/s (the 802.11a/g rates) |
| FPGA | everything with a hard deadline: the radio, acknowledgements, channel access |
| Software (Rust) | everything else: beacons, association, security, networking |

## The order of work

An engineer rarely starts such a system in hardware. This one is built in the order this book follows:

1. A **model** in Rust of the signal processing, in floating point, easy to read and to test.
2. Proof that the model is **right**, against the worked example printed in the standard.
3. **Measurements** of the model in a simulated radio channel, which set the target for the hardware.
4. The access point software, tried against real Wi-Fi software on a PC.
5. The FPGA logic, checked block by block against the model.
6. The board, first over cables.

## What you should know already

- Signals and systems: convolution, the Fourier transform, sampling.
- Probability: Gaussian noise, averages.
- Digital logic, for the FPGA chapters.
- Enough programming to read Rust. The excerpts in the book are taken from the project's source files, so they are the
  code that actually runs.

## Following along

```console
$ git clone https://github.com/jwkunz/Wifinator
$ cd Wifinator
$ cargo test
$ cargo run --release -p wifi-sim --bin per -- --rate 24 --frames 200
```

You need only a Rust toolchain for most of what is described so far; no board and no vendor tools. (One test of the
access point uses Linux's simulated radios and administrator rights.)

The standard itself is **IEEE Std 802.11**; this project works from the 2016 edition, and clause numbers in this book
refer to it. IEEE makes many 802 standards available at no charge through its GET program, and university libraries
usually have it. The book explains the ideas in its own words and does not reproduce the standard.

## Ground rules

- The project is under the MIT license (copyright Numerius Engineering LLC), and is written from the standard. It does
  not copy other implementations.
- **Radio transmission is regulated.** Everything here is meant to run over coaxial cables until you have established
  what you are allowed to radiate where you are.
