# Radio signals as complex numbers

## A carrier and what rides on it

A transmitter radiates a real voltage near some *carrier frequency* \\( f_c \\), for Wi-Fi around 2.4 GHz. Any such
signal can be written

\\[ s(t) = \mathrm{Re}\\{ r(t)\\, e^{j 2 \pi f_c t} \\} = I(t) \cos 2\pi f_c t - Q(t) \sin 2 \pi f_c t \\]

where \\( r(t) = I(t) + jQ(t) \\) is the **complex baseband** signal. It carries all the information and changes only as
fast as the signal's bandwidth, 20 MHz here, instead of billions of times a second.

Almost all of this project works on \\( r(t) \\), sampled at 20 million complex samples per second. Moving between
\\( r(t) \\) and \\( s(t) \\) is the job of the RF data converter on the board: numerically controlled oscillators and
filters around very fast converters. A consequence worth designing for: **nothing in the signal processing needs to
know the carrier frequency.** To change channel, or band, change the oscillator.

## What a receiver sees

The received samples differ from the transmitted ones in ways we can model:

| Effect | Model | Cause |
|---|---|---|
| Attenuation | multiply by a constant | distance |
| Multipath | convolve with a short impulse response \\( h[n] \\) | reflections arriving late |
| Carrier frequency offset | multiply by \\( e^{j 2\pi \Delta f n / f_s} \\) | the two oscillators differ |
| Sample clock offset | sample at slightly different instants | the two clocks differ |
| Noise | add complex Gaussian noise | thermal noise, mostly in the first amplifier |

The standard allows each station's oscillator to be wrong by 20 parts per million (17.3.9.5). At 2.437 GHz that is
49 kHz, and two stations can differ by twice that. Hold on to the number: it is large compared with what comes in
the next chapter.

The project's channel simulator applies exactly this list:

```rust,ignore
{{#include ../../../crates/wifi-sim/src/lib.rs:apply}}
```

## Decibels and the noise floor

Radio engineers measure power in decibels: \\( 10 \log_{10} \\) of a ratio, and *dBm* for the ratio to 1 mW. Thermal
noise at room temperature is about -174 dBm in each hertz of bandwidth. In 20 MHz, which is 73 dB above 1 Hz, that
makes -101 dBm. A real receiver adds noise of its own, described by its **noise figure**; with 10 dB of it, the floor
is -91 dBm. The **signal to noise ratio** (SNR) is how far a signal stands above the floor, and it decides which data
rates can be used.

## Exercises

1. Show that multiplying \\( r(t) \\) by \\( e^{j 2 \pi \Delta f t} \\) is the same as moving the carrier by
   \\( \Delta f \\).
2. A station is 20 ppm high and the access point 20 ppm low at 5.8 GHz. What offset must the receiver handle?
3. A frame arrives at -75 dBm at a receiver with a 6 dB noise figure. What is the SNR in 20 MHz?
4. A reflection travels 45 m further than the direct path. By how many 20 MHz samples is it late?
