# Channel estimation and tracking

## Estimating the channel

In the long training field every used subcarrier carries a known \\( L_k = \pm 1 \\), twice. From
\\( Y_k = H_k L_k + N_k \\):

\\[ \hat H_k = L_k\\, \frac{Y^{(1)}_k + Y^{(2)}_k}{2} \\]

The difference of the two copies contains no signal, only noise, which gives the noise power for free:
\\( \hat\sigma^2 = \text{mean}\\, |Y^{(1)}_k - Y^{(2)}_k|^2 / 2 \\).

## Using what we know about channels

Fifty-two separate estimates ignore a fact: reflections indoors arrive within a few hundred nanoseconds, so the
impulse response is short and \\( H_k \\) changes smoothly from one subcarrier to the next. If the response has at most
16 samples, there are only 16 unknowns, and the best fit of 16 unknowns to 52 noisy values (**least squares**) removes
much of the noise. In the measurements of [the last chapter](../practice/benchmarks.md) this is worth 1.0 to 1.6 dB.

### A lesson: assumptions have limits

The first version always smoothed. The simulator then showed that with heavy reflections (200 ns delay spread) the
receiver lost frames **however strong the signal was**: 8 % of frames at 24 Mb/s and 94 % at 54 Mb/s, at 40 dB SNR. An
error that does not go away with more signal is an **error floor**, and points to a wrong assumption rather than to
noise. The channel was longer than 16 samples.

The fix uses the noise estimate. If the channel really is short, the fit differs from the raw estimate only by noise,
and we know how much noise to expect. If the difference is much larger, the model is wrong and the raw estimate is
used. At 40 dB the loss fell to none at 24 Mb/s and 15 % at 54 Mb/s (such channels also exceed what the 800 ns cyclic
prefix protects against).

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/channel.rs:estimate}}
```

## Equalisation

For every data symbol, \\( \hat X_k = Y_k / \hat H_k \\). A subcarrier in a fade has a small \\( \hat H_k \\), and
dividing by it amplifies its noise. The receiver must remember that those values are unreliable: see
[soft decisions](decoding.md).

## Tracking with pilots

The estimates are good at the start of the frame. Then two things drift:

1. **Remaining frequency offset** turns all subcarriers by the same angle, more with each symbol.
2. **Sample clock offset** moves the symbol in time. A delay of \\( d \\) samples turns subcarrier \\( k \\) by
   \\( -2 \pi k d / 64 \\): a phase that grows *linearly with \\( k \\)*.

So in every symbol the phase error is modelled as a line, \\( \theta_k = a + b k \\), and measured on the four pilots,
weighted by \\( |H_k|^2 \\). Four noisy pilots per symbol are not much, so both \\( a \\) and \\( b \\) are followed by a
small second-order filter that predicts, compares and corrects, starting eager and calming down:

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/demod.rs:tracker}}
```

How much does the clock matter? At 40 ppm, a 4095-octet frame at 6 Mb/s lasts 5.5 ms, in which the clocks slip by
0.22 µs, more than four samples. When the measured slope amounts to most of a sample, the receiver moves its FFT window
by one and removes the step from \\( b \\):

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/demod.rs:symbol}}
```

## Error vector magnitude

The distance between each equalised point and the nearest ideal point, averaged, is the **error vector magnitude**.
It summarises everything that went wrong, and the standard uses it to specify how good a transmitter must be
(17.3.9.7): -5 dB at 6 Mb/s, -25 dB at 54 Mb/s.

## Exercises

1. Show that averaging the two long symbols halves the noise in \\( \hat H_k \\).
2. If the fit has 16 unknowns and there are 52 measurements, what fraction of the estimation noise remains (ignoring
   that the used subcarriers do not cover the whole band)?
3. Derive the phase \\( -2\pi k d/64 \\) of a delay from the shift property of the DFT.
4. Why are the pilot measurements weighted by \\( |H_k|^2 \\)?
5. The least squares matrix is the same for every frame. How would you use this in hardware?
