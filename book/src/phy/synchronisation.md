# Finding frames: synchronisation

A receiver does not know when a frame will arrive, or how far off the sender's frequency is. It finds out from the
training fields, in stages.

## Detection: look for repetition

The short training field repeats every 16 samples, whatever the channel did to it. So compare the signal with itself
16 samples earlier, over a window of \\( W \\) samples:

\\[ P(n) = \sum_{m=n}^{n+W-1} r[m+16]\\, r^*[m], \qquad M(n) = \frac{|P(n)|}{\sqrt{E_0(n)\\,E_1(n)}} \\]

where \\( E_0 \\) and \\( E_1 \\) are the energies of the two windows. \\( M \\) lies between 0 and 1. On noise it is
small; on a repeating signal in noise it is about \\( S/(S+N) \\). The model declares a frame when \\( M > 0.55 \\) for
24 samples in a row. Both sums can be updated with one addition and one subtraction per sample, which suits hardware.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/sync.rs:detect}}
```

## Coarse frequency offset: the angle of the same sum

With a frequency offset \\( \Delta f \\), samples 16 apart differ by a phase \\( 2 \pi \Delta f \cdot 16 / f_s \\). That
is the angle of \\( P(n) \\), already computed. Angles are only known modulo \\( 2\pi \\), so the estimate works for

\\[ |\Delta f| < \frac{f_s}{2 \cdot 16} = 625 \text{ kHz}. \\]

## Fine timing: correlate with what you know

The long training symbol \\( t[n] \\) is known. After removing the coarse offset, correlate the signal with it:

\\[ c(n) = \frac{\left| \sum_{m=0}^{63} r'[n+m]\\, t^*[m] \right|}{\sqrt{\sum |r'|^2 \sum |t|^2}} \\]

The symbol is sent twice, so the model adds \\( c(n) + c(n+64) \\) and looks for the peak. With reflections the
strongest path need not be the first, so it takes the earliest peak that is nearly as strong, and then starts each FFT
window a few samples early, inside the cyclic prefix, where a small timing error does no harm.

This stage also rejects false alarms: a constant or a tone "repeats" perfectly but does not correlate with the training
symbol.

## Fine frequency offset

The two long symbols are identical when sent, and 64 samples apart. The phase between them gives a second estimate,
four times finer, covering ±156 kHz, which is plenty for what the coarse estimate left.

```rust,ignore
{{#include ../../../crates/wifi-phy/src/rx/sync.rs:fine}}
```

## Exercises

1. Why is the normalised metric about \\( S/(S+N) \\) for a repeating signal in noise?
2. Write the recursion that updates \\( P(n) \\) from \\( P(n-1) \\). How many complex multiplications per sample does
   the detector need? What memory?
3. Why can the coarse estimator handle a larger offset than the fine one, and why is the fine one more accurate?
4. What would an interferer that repeats every 16 samples do to this receiver? Which stage saves it?
