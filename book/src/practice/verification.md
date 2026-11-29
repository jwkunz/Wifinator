# Knowing that it is right

A radio that sends its own frames to itself and receives them proves little. If the transmitter swaps two bits and the
receiver swaps them back, every test passes and no other radio understands a word. This chapter is about evidence, from
weak to strong.

## Tests that can catch a mistake

A good test checks a property the code was not built from:

| Piece | Property | What it catches |
|---|---|---|
| FFT | equals the direct sum of the definition | indexing and sign errors |
| Convolutional code | free distance is 10 | wrong generator taps |
| Constellations | average power 1; neighbours differ in one bit | wrong tables |
| Interleaver | is a permutation, and the inverse undoes it | wrong formulas |
| Scrambler | produces the 127 bits printed in the standard | wrong taps or order |

The free distance test is a nice example: it searches the trellis for the cheapest way to leave the zero state and
return.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/conv.rs:free_distance}}
```

## The standard's worked example

Annex I of the standard encodes a 100-octet message at 36 Mb/s and prints every intermediate result: the bits after
each step, and finally all 881 samples of the transmission. It was computed by someone else, which makes it far
stronger evidence than any test we invent.

```rust,ignore
{{#include ../../../crates/wifi-phy/tests/annex_i.rs:samples}}
```

The model passes all of it: every bit, and every sample within the rounding of the printed three decimals. The receiver
also decodes the standard's samples.

On the first run two of these tests failed. Both times the *test* was wrong: one table shows the scrambled bits after
the tail has been zeroed, not before, and the receiver reports the scrambler's state after seven bits rather than the
initial seed. A failing test means the code and the test disagree; find out which is mistaken before changing either.

The tables are IEEE's text, so the repository does not contain them. With your own copy of the standard:

```console
$ scripts/extract_annex_vectors.py path/to/802.11-2016.pdf
$ WIFINATOR_REQUIRE_VECTORS=1 cargo test -p wifi-phy --test annex_i
```

Without the vectors these tests are skipped, and say so. A test that silently checks nothing is worse than none, hence
the environment variable that turns absence into failure.

## Behaviour on bad input

A receiver processes whatever arrives. It must not crash, or invent frames, on noise, interference, truncated frames or
values no converter produces:

```rust,ignore
{{#include ../../../crates/wifi-sim/tests/receiver.rs:nonsense}}
```

## What is still unproven

The example covers one rate and one length, and no impairments. The simulator ([next chapter](benchmarks.md)) covers
impairments, but only those we thought of. The final proof is another vendor's radio understanding ours, and ours
understanding it. That step is ahead.

## Writing from the standard

This project implements the standard directly and does not copy other implementations. That keeps its MIT license
clean, and it forces an understanding that copying does not. Where the standard leaves a choice open, as it does for
nearly all of the receiver, the choice and its measurement are ours.

## Exercises

1. Change one generator of the convolutional code and run the tests. Which fail, and why do some still pass?
2. Reverse the bit order of octets in both transmitter and receiver. Which tests notice?
3. Why is a tolerance of 0.00101 used when comparing samples?
4. Propose a test for the pilot polarity that does not use the code's own scrambler.
