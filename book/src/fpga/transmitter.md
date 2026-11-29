# The transmitter in logic

The first part of the radio to move into the FPGA is the transmitter: it is completely specified by the standard, so
there is a right answer to compare with. The source is in `hdl/tx/`.

## Step one: decide the arithmetic

The model of the earlier chapters uses floating point. The FPGA uses integers. Rather than compare the two with a
tolerance, which would let real errors hide inside it, the project writes a **second model in integers** that defines
every width and every rounding:

- values have 15 fraction bits and are held in 18 bits, which suits the FPGA's 18 × 25 multipliers,
- twiddle factors have 14 fraction bits,
- each of the six FFT stages halves its results, which gives the factor 1/64 and prevents overflow,
- every rounding is to nearest, ties upward.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/fixed/mod.rs:butterfly}}
```

Two comparisons follow, each of a different kind:

| Comparison | Criterion |
|---|---|
| integer model against floating-point model and the standard's example | close: within a few units of the last place |
| Verilog against integer model | **identical**, every bit of every sample |

The rounding noise of the integer model is more than 55 dB below the signal; the standard's strictest requirement on
the transmitter is -25 dB.

## The architecture

```text
 octets → bit processing → mapping, pilots → 64-point IFFT → bank 0 ┐
          scramble, encode,                                  bank 1 ┴→ output: preamble ROM,
          puncture, interleave                                          then the banks, smoothed
```

A **producer** builds one symbol at a time while a **consumer** sends the one before it. Two sample banks separate
them: one being filled while the other is read.

**The budget.** At 20 million samples per second a symbol of 80 samples lasts 4 µs, which is 800 clocks at 200 MHz.
The producer's worst case, for 54 Mb/s:

| Step | Clocks |
|---|---:|
| bit processing, one data bit per clock | 216 |
| mapping 48 data subcarriers and 4 pilots | about 55 |
| IFFT: 6 stages × (32 butterflies + pipeline) | about 220 |
| copy to a bank | 64 |
| **total** | **about 560** |

That fits with room, so each step can be simple and run one after another: no parallel butterflies, no multi-bit
scrambler. Doing the least that meets the deadline is a design skill.

The preamble comes from small ROMs and starts at once, giving the producer 16 µs to prepare the first symbol. A
receiver that must answer within 16 µs cannot afford a transmitter that thinks first.

## Handshakes

Both streams use the **valid/ready** convention of AXI4-Stream: data moves in a clock where both are high. The
transmitter therefore tolerates a source or sink that pauses. A converter cannot pause, so in the radio the samples
will be drawn at a fixed pace, and the test bench checks that the transmitter is never late at that pace.

## The IFFT

The working memory is 64 registers, so that two values can be read and two written in every clock. The pipeline reads,
multiplies, rounds the product and writes back. A stage may only start when the previous stage's last result has been
written, hence the short wait between stages.

## Verification

```console
$ scripts/sim-tx.sh
TB PASS: 29 frames
```

The script has the Rust model generate frames of every rate and many lengths, with their expected samples, and runs a
test bench that:

- compares every sample, and the end-of-frame flag,
- on half of the frames, stalls both streams at random,
- on the other half, takes one sample every tenth clock and fails if one is ever missing,
- sends frames back to back without reset.

**Test the test.** The first run passed, which proves little until the bench is known to fail when it should. Changing
one bit of one expected sample, of one input octet, or of one twiddle factor each made it report errors.

The ROM contents come from the Rust model (`hdl_data -- roms hdl/gen`), and a test fails if the committed files fall
out of step with it.

## Does it fit, and is it fast enough?

Simulation says nothing about timing. `scripts/synth.sh tx` synthesises, places and routes the transmitter for the
board's chip, assuming the slower speed grade:

{{#include ../generated/synth_tx.md}}

This is the block on its own. Placed in the full design, next to the receiver and the converter interfaces, timing must
be checked again.

## Exercises

1. Why halve in every stage instead of once, by 64, at the end? Consider both overflow and rounding noise.
2. The butterfly rounds `(v + 8192) >> 14`. What bias would plain truncation introduce, and where would it appear in
   the spectrum?
3. Redesign the IFFT memory with two block RAMs. Which addresses go in which memory so that a butterfly never needs two
   from the same one?
4. What is the slowest clock at which the transmitter can send 54 Mb/s frames? Check your answer by changing the pace
   in the test bench.
5. Where would you cut a pipeline stage if timing failed at 250 MHz?
