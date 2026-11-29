# Measuring the receiver

The standard specifies the transmitted signal exactly and the receiver only by its performance. This chapter measures
that performance in simulation. The numbers are the target for the FPGA implementation.

## The experiment

The figure of merit is the **packet error ratio** (PER): the fraction of frames not received intact. One trial:

1. make a random 1000-octet frame, with its check sequence,
2. transmit it with a random scrambler state,
3. pass it through the simulated channel with a random carrier offset,
4. receive; it counts only if every octet is right.

```rust,ignore
{{#include ../../../crates/wifi-sim/src/per.rs:frame}}
```

Each trial's random numbers come from a seed, so any run can be repeated exactly, on any number of processor cores. A
failure can then be examined alone.

**How many trials?** A ratio \\( p \\) estimated from \\( n \\) independent trials has a standard error of about
\\( \sqrt{p(1-p)/n} \\). At \\( p = 0.1 \\) and \\( n = 2000 \\) that is 0.007. Ratios near 0.001 would need far more
frames than we use, so the plot stops at 1 %.

## Packet errors against noise

Conditions: noise only (no reflections), carrier offsets uniform within ±100 kHz, sample clock 20 ppm fast, 2000 frames
per point. Hover over a point for its value.

{{#include ../generated/per_awgn.svg}}

Faster rates need more signal. At each step the curve falls within a few decibels from losing everything to losing
almost nothing, which is why a link works well or not at all.

## Against the standard's requirement

The standard requires at most 10 % loss for 1000-octet frames at a stated input level for each rate (table 17-18),
assuming a noise figure of 10 dB and 5 dB of margin for imperfections. The last column below is the SNR that leaves a
receiver with a 10 dB noise figure at that level.

{{#include ../generated/sensitivity.md}}

The model has 7 to 8 dB in hand. A real receiver will use some of it: this simulation has perfect converters, no phase
noise, no interference, no gain control, and 32-bit floating-point arithmetic.

The "raw" column switches off the [smoothing of the channel estimate](../phy/equalisation.md).

## Reflections

A frame can also fail because of *where* it fades, not only how strong it is. The simulator draws random reflections
whose power decays exponentially with delay (each frame gets a new channel). Try:

```console
$ cargo run --release -p wifi-sim --bin per -- --delay-spread 50 --rate 24 --from 10 --to 30 --step 2
$ cargo run --release -p wifi-sim --bin per -- --delay-spread 200 --rate 54 --from 20 --to 45 --step 5
```

Compare the shapes of the curves with the noise-only ones. With fading the average SNR must be much higher, because
some frames meet a deep fade.

## Speed, and why there is an FPGA

How long does the model take compared with the time the frame occupies the air? Measured on one core of an Intel
i9-12900H laptop processor with 1000-octet frames; your numbers will differ.

{{#include ../generated/speed.md}}

The receiver is slower than the radio, and worse the faster the rate. Its time hardly depends on the rate, because the
Viterbi decoder dominates and its work grows with the number of data bits, which is the same in every row. Even a much
faster program would miss the real deadline: a station expects an acknowledgement to begin 16 µs after its frame ends,
so decoding must keep up *while the frame arrives*. That is what the FPGA is for.

## Reproducing everything

```console
$ cargo test                                                   # includes regression limits near these points
$ cargo run --release -p wifi-sim --bin per -- --frames 2000 --rate 36 --from 11 --to 15 --step 0.5
$ cargo run --release -p wifi-sim --bin book_figures -- book/src/generated    # this page's figure and tables, ~10 minutes
```

The options of `per` are listed at the top of `crates/wifi-sim/src/bin/per.rs`.

## Exercises

1. Reproduce one point of the plot with 200 frames and with 20000. How much do they differ, compared with the standard
   error?
2. Plot PER for 14-octet frames. Why is the curve different from the 1000-octet one?
3. Set the carrier offset to 600 kHz, then 700 kHz. Explain what happens.
4. Remove the pilot tracking (set both gain floors to zero and skip the correction). Which frames suffer most?
5. Estimate the number of add-compare-select operations per second a 54 Mb/s decoder must perform.
