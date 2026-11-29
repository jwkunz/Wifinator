# OFDM

## The problem with going fast

Sending symbols one after another at 20 million per second gives each 50 ns. Indoors, reflections arrive tens to
hundreds of nanoseconds late, so each symbol would be smeared over several of its successors (*intersymbol
interference*). Undoing that needs an adaptive filter that is hard to train and to run.

## Many slow carriers

**Orthogonal frequency division multiplexing** sends many slow symbols at once, side by side in frequency. The 20 MHz
channel is divided into 64 *subcarriers* spaced \\( \Delta f = 20\\,\text{MHz}/64 = 312.5 \\) kHz. One OFDM symbol is

\\[ x[n] = \frac{1}{64} \sum_{k} X_k\\, e^{j 2 \pi k n / 64}, \qquad n = 0, \ldots, 63 \\]

which is an inverse discrete Fourier transform: the transmitter picks the values \\( X_k \\), an inverse FFT produces
the samples, and the receiver's FFT gives the \\( X_k \\) back. The subcarriers do not disturb each other because the
complex exponentials are **orthogonal** over the 64 samples:

\\[ \sum_{n=0}^{63} e^{j 2\pi k n/64}\\, e^{-j 2\pi m n/64} = \begin{cases} 64 & k = m \\\\ 0 & k \ne m \end{cases} \\]

802.11 uses 52 of the 64:

| Subcarriers | Use |
|---|---|
| 48 | data |
| 4: \\(k = -21, -7, 7, 21\\) | **pilots**, known to the receiver |
| \\(k = 0\\) | empty: converters have offsets there |
| \\(\|k\| > 26\\) | empty: room for filters to fall off |

## The cyclic prefix

Orthogonality needs the receiver's 64-sample window to hold one symbol, undisturbed. So the transmitter copies the
last 16 samples (800 ns) of each symbol in front of it. This **cyclic prefix** absorbs the tail of the previous
symbol. It also turns the channel's convolution into a *circular* one within the window, and circular convolution
becomes multiplication after the DFT:

\\[ Y_k = H_k X_k + N_k \\]

A channel that would need a complicated equaliser has become one complex number per subcarrier. Dividing by an estimate
of \\( H_k \\) undoes it. This single line is why OFDM is everywhere.

A symbol is then 80 samples, 4 µs. The price of the prefix is 20 % of the time.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/ofdm.rs:frequency_symbol}}

{{#include ../../../crates/wifi-phy/src/ofdm.rs:time_symbol}}
```

## The weak point

Orthogonality also needs the right frequency. With an offset \\( \Delta f \\) the receiver's exponentials no longer
match, and each subcarrier leaks into the others. The offsets of the previous chapter, up to about 100 kHz at
2.4 GHz, are a third of the subcarrier spacing: hopeless unless estimated and removed before the FFT. How that is done
is the subject of [synchronisation](../phy/synchronisation.md).

## Exercises

1. Prove the orthogonality relation using the sum of a geometric series.
2. Why does the cyclic prefix make linear convolution look circular? What is the longest impulse response for which
   this holds?
3. Compute the raw data rate with 48 data subcarriers, 6 bits each, a code rate of 3/4 and 4 µs symbols.
4. The occupied bandwidth is less than 20 MHz. How much is it?
5. A frequency offset of one tenth of the spacing is left uncorrected. Evaluate
   \\( \frac{1}{64}\sum_n e^{j 2\pi (0.1) n / 64} \\): how much of a subcarrier's amplitude stays on it?
