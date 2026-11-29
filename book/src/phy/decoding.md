# Soft decisions and the Viterbi decoder

## Do not decide too early

A demapper could output the most likely bits and be done. That throws away something valuable: how *sure* it is. A
received point in the middle between two constellation points says little; a point on top of one says a lot; a point on
a faded subcarrier says little wherever it lies.

So the demapper outputs a **soft value** for each bit, ideally the log-likelihood ratio

\\[ \Lambda(b) = \ln \frac{P(b = 1 \mid y)}{P(b = 0 \mid y)} \approx
\frac{|H_k|^2}{\sigma^2} \left( \min_{x: b=0} |\hat x - x|^2 - \min_{x: b=1} |\hat x - x|^2 \right) \\]

positive meaning "one", the size meaning confidence. The factor \\( |H_k|^2/\sigma^2 \\) is the subcarrier's own SNR.
For Gray-coded constellations simple piecewise-linear expressions come close. With \\( v \\) the coordinate in units
of half the point spacing, 16-QAM uses \\( v \\) for the first bit and \\( 2 - |v| \\) for the second.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/mapping.rs:soft_demap}}
```

Deinterleaving moves soft values back into order, and *depuncturing* inserts zeros (no opinion) for the bits that were
never sent.

## The trellis

The encoder is a state machine whose state is its last six input bits: 64 states. Each input bit moves it to one of two
next states and produces two output bits. Drawn over time this is the **trellis**, and each message is one path through
it.

Decoding means finding the path whose outputs agree best with the soft values: the sum of \\( \pm \Lambda \\) along it
is largest. There are \\( 2^{N} \\) paths, but the **Viterbi algorithm** finds the best one in work proportional to
\\( N \\). Two paths that meet in a state have the same future, so the worse of them can be discarded for ever. For each
state and each step:

1. **add** the branch's agreement to each predecessor's total,
2. **compare** the two,
3. **select** the larger, and remember which it was.

At the end, follow the remembered choices backwards (**traceback**).

```rust,ignore
{{#include ../../../crates/wifi-phy/src/viterbi.rs:decode}}
```

## Toward hardware

The model keeps every choice for the whole frame and traces back once. Hardware cannot wait: an acknowledgement is due
16 µs after the frame ends. A hardware decoder computes the 64 add-compare-selects in parallel, each clock, and traces
back over a window of limited depth while the frame is still arriving, because surviving paths agree with each other
once you go back far enough.

## Putting the receiver together

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/mod.rs:decode_at}}
```

## Exercises

1. Derive \\( \Lambda = 4 |H|^2 \mathrm{Re}(\hat x) / \sigma^2 \\) for BPSK.
2. Why can the branch gains be \\( \pm\Lambda \\), without any squares?
3. How many bits of survivor memory does decoding 1000 octets with full traceback need?
4. Two states and a code of your own: draw the trellis and decode a short sequence by hand.
5. The 64 add-compare-select units read the old totals and write new ones. Sketch the wiring between them (the
   "butterfly").
