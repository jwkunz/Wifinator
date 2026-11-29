# From bytes to subcarriers

The transmitter turns octets into constellation points in four steps. Octets are sent least significant bit first.

```text
bits → scrambler → convolutional code and puncturing → interleaver → constellation mapping → OFDM
```

## Scrambling

Data is often repetitive: long runs of zeros, for instance. Repetition produces strong spectral lines and large signal
peaks. The **scrambler** XORs the bits with a pseudorandom sequence from a 7-bit linear feedback shift register,
\\( x^7 + x^4 + 1 \\), whose period is the maximum possible, 127.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/scrambler.rs:next_bit}}
```

The transmitter starts the register in a random nonzero state and never says which. It does not need to: the first
seven data bits are zeros, so the receiver reads the first seven bits of the sequence directly, and those *are* the
register's state.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/scrambler.rs:recover}}
```

## Convolutional coding

The **encoder** produces two output bits for each input bit, each the parity of a different selection of the current
bit and the six before it. The selections are written in octal, \\( g_0 = 133_8 \\) and \\( g_1 = 171_8 \\).

```rust,ignore
{{#include ../../../crates/wifi-phy/src/conv.rs:outputs}}

{{#include ../../../crates/wifi-phy/src/conv.rs:encode}}
```

Because each input influences fourteen output bits, the decoder can recover from errors. The measure of a code's
strength is its **free distance**, the fewest output bits in which two different messages can differ: here, 10.

Six zero *tail* bits end the message, bringing the encoder back to the all-zero state, so the decoder knows where the
path ends.

### Puncturing

Rates 2/3 and 3/4 are made by not sending some of the coded bits, in a fixed pattern. The receiver puts "no
information" in their places. One encoder and one decoder serve all rates.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/conv.rs:pattern}}
```

## Interleaving

Reflections make some subcarriers fade, and neighbouring subcarriers fade together. A convolutional decoder copes
well with scattered errors and badly with bursts. The **interleaver** reorders the coded bits of each symbol so that

- neighbouring coded bits go to subcarriers far apart, and
- they alternate between the more and less reliable bits of the constellation.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/interleave.rs:permutation}}
```

## Constellation mapping

Groups of 1, 2, 4 or 6 bits choose a point in the complex plane: BPSK, QPSK, 16-QAM or 64-QAM. Each constellation is
scaled to the same average power, so more bits mean points closer together, and so more SNR needed. In each direction
the bits are **Gray coded**: neighbouring levels differ in one bit, so the most likely mistake costs one bit.

| 16-QAM bits (one axis) | Level |
|---|---:|
| 00 | -3 |
| 01 | -1 |
| 11 | +1 |
| 10 | +3 |

## Pilots

Four subcarriers carry known values, with a sign that changes from symbol to symbol following the scrambler's sequence
(so that they too make no spectral lines). The receiver uses them to follow small errors, as described in
[channel estimation and tracking](equalisation.md).

## All together

```rust,ignore
{{#include ../../../crates/wifi-phy/src/tx.rs:symbols}}
```

## Exercises

1. Draw the scrambler as flip-flops and XOR gates. How would you generate 8 bits per clock?
2. Encode the bits `1 0 1 1` by hand from the zero state.
3. Why does puncturing 3/4 lower the free distance, and what is gained for that price?
4. Where do the first eight coded bits of a 192-bit symbol go after interleaving? Which subcarriers are they on?
5. Show that 16-QAM with levels ±1, ±3 on both axes has average power 10.
