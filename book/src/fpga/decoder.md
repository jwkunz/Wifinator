# The receiver in logic: from soft bits to octets

The receiver is built from the back, starting with its largest block. This chapter covers the chain that turns soft
values into a checked frame:

```text
 soft values → deinterleave, depuncture → Viterbi decoder → descramble → octets, checksum
```

The source is in `hdl/rx/`, and its integer model in `crates/wifi-phy/src/fixed/`. The front of the receiver
(detection, synchronisation, FFT and equaliser) is not built in logic yet.

## Choose the numbers by measuring

Hardware forces two approximations on the [decoder](../phy/decoding.md): soft values of a few bits, and survivor
paths remembered for only a limited number of steps. How few, how many? Guessing is unnecessary, because the model can
do both approximations and the simulator can measure what they cost: the extra signal to noise ratio needed to lose
10 % of frames, compared with floating point.

```console
$ cargo run --release -p wifi-sim --bin decoder_study -- book/src/generated
```

{{#include ../generated/decoder.md}}

What to read from this:

- **The scale matters as much as the width.** Too large a scale clips the strong values; too small wastes the range.
  Scales near 5 to 8 steps per half point spacing are as good as floating point.
- **Three bits cost up to 0.8 dB; five cost almost nothing.** The design uses five.
- **Traceback depth bites punctured codes first.** At 32 steps, 54 Mb/s fails outright when traceback starts from
  state zero, because the paths have not merged. Starting from the best state rescues short windows, but finding the
  best of 64 states takes a tree of comparators. A depth of 96 from state zero needs no tree, only memory, which an
  FPGA has plenty of. That is the choice.

## 64 states at once

```text
          soft pair → four branch gains ─┬─→ add, compare, select  (state 0)  → decision bit 0
                                         ├─→ add, compare, select  (state 1)  → decision bit 1
                                         ⋮
                                         └─→ add, compare, select  (state 63) → decision bit 63
```

Each clock, every state takes the better of two predecessors. The four possible branch gains are computed once and
shared. The encoder outputs that select among them are constants, fixed when the logic is built:

```verilog
{{#include ../../../hdl/rx/wifi_viterbi.v:acs}}
```

### Metrics that wrap around

Path metrics grow without limit. Subtracting the smallest each step would cost a 64-input minimum. Instead the
counters are simply allowed to **overflow**. What the decoder needs is only which of two metrics is larger, and their
true difference stays small (bounded by six steps' worth of branch gains plus the starting penalty). If the difference
always lies within half the counter's range, the sign of the wrapped subtraction is correct. Eleven bits suffice. A
test in the model drives it with worst-case input and checks the bound.

## Traceback while decoding continues

Decisions go into a memory of 256 words of 64 bits, used circularly. When 160 steps are undecided, the newest is the
starting point for a walk backwards, one step per clock; the walk's first 96 steps only let the path settle, and the
last 64 give output bits. They emerge newest first, so they are collected in a buffer and sent in order.

Meanwhile new input keeps arriving, into addresses the walk has already passed. The input is stalled only if it would
catch up. At the end of a block, which the tail bits force into state zero, one last walk decides everything that is
left.

| | Measured in simulation |
|---|---:|
| clocks per decoded bit, input never waiting | 2.43 |
| data rate at 200 MHz | 82 Mb/s |
| clocks from the last input to the last bit | 421 (2.1 µs) |

The fastest rate needs 54 Mb/s, and the 2 µs after the frame ends come out of the 16 µs allowed for a reply.

## The blocks around it

- The **deinterleaver** writes each symbol's values into one bank of memory in arrival order and reads the other in
  coded order, using the same position table as the transmitter. Where the transmitter punctured a bit, it hands the
  decoder a zero.
- The **descrambler** takes the first seven decoded bits as the scrambler's state.
- The **checksum** runs one bit per clock. Rather than compare with the received check value, the logic lets the
  register run over the whole frame, check value included; a correct frame always leaves the same constant in it.

## Verification

```console
$ scripts/sim-rx.sh
```

The decoder's bench runs 42 blocks of awkward lengths, among them every length around the points where traceback
changes behaviour. The chain's bench runs 57 SIGNAL and DATA fields of all rates. Many carry so much noise that the
model itself decodes them wrongly, and the logic must make **exactly the same mistakes**: the strongest form of
bit-exactness, since every metric comparison and tie has to agree.

One failure during development was the test bench's own: its buffer was too small for the longest field.

## Size and speed

{{#include ../generated/synth_rx_bits.md}}

## Exercises

1. How many bits of memory does the survivor store use? Compare with remembering the whole frame.
2. Derive the bound on the difference between two path metrics, and the smallest metric width that is safe.
3. Why may the traceback start from an arbitrary state once the depth is large enough? Sketch merging paths.
4. Radix-4 decoders process two trellis steps per clock. What changes in the add-compare-select unit, and when would
   it be worth it?
5. The checksum could process eight bits per clock. Derive the logic for one octet at a time.
6. Rerun the study with `bits: 2`. Explain the result.
