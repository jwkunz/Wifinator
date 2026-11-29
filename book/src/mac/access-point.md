# The access point's duties

## A protocol with no input or output

The access point is written as a pure state machine. It never reads a clock, a socket or a random device by itself:
the caller passes frames and the time in, and gets a list of things to do back.

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/mod.rs:outputs}}
```

This shape pays for itself:

- a test can play an entire conversation, including timeouts of minutes, in microseconds and without privileges,
- the same code serves a simulated radio today and the FPGA later,
- every behaviour can be provoked deterministically.

## Forwarding, and distrust

Every received data frame passes a series of questions before anything else sees it. Is it for us? Is the sender a
member? Is it a repeat? Is it protected as it must be, and genuine? Is the sender authorised yet?

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/mod.rs:receive_data}}
```

Two features of the standard are deliberately **not** accepted: fragments and aggregated frames. We never offer them,
and mistakes in reassembling them have been a source of real attacks on many implementations (published in 2021 as
"FragAttacks"). Refusing fragments is a departure from full compliance that this project records rather than hides.

## Power saving

A phone's radio sleeps most of the time. Before sleeping it sets the *power management* bit in a frame; the access
point must then hold that station's frames.

- Each beacon carries a **traffic indication map** (TIM): one bit per station saying "I have something for you".
- A woken station either announces that it is awake, or asks for one frame at a time with a short *PS-Poll*.
- Group frames cannot be asked for individually. If anyone sleeps, they are held and sent after every
  *DTIM* beacon (here, every second one), which all stations wake for.

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/mod.rs:power_state}}
```

```rust,ignore
{{#include ../../../crates/wifi-mac/src/mgmt.rs:tim}}
```

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/mod.rs:beacon}}
```

A subtle point found in review: once group frames are being held, new ones must queue behind them even if the last
sleeper has just woken, or they overtake each other.

## Choosing a rate

Faster rates need more signal ([measured here](../practice/benchmarks.md)), and nobody tells the access point how
good a station's link is. It has to learn from what gets acknowledged. The standard leaves the method open; the
simplest reasonable one:

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/rate.rs:report}}
```

## Exercises

1. A station sleeps and wakes every third beacon. What is the worst-case delay added to a frame for it? To a group
   frame, with a DTIM period of 2?
2. An attacker sends frames with random source addresses. Which tables could grow, and what bounds them?
3. Design a better rate control. How would you decide whether it is better?
4. The access point forwards frames between stations. Give a reason to switch that off.
