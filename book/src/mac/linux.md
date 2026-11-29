# Meeting Linux, and testing without a radio

## TAP: a network card made of software

To the board's Linux system the access point should look like a network interface. A **TAP device** is exactly that: an
Ethernet interface whose "cable" leads into a program. Whatever the system sends on it, the program reads; whatever the
program writes appears to arrive. Ordinary tools then work on top: addresses, routing, bridging to the wired port,
DHCP.

## Two trait boundaries

The daemon puts the protocol logic between two devices it knows only by their behaviour:

```rust,ignore
{{#include ../../../crates/wifi-ap/src/lib.rs:radio}}
```

```rust,ignore
{{#include ../../../crates/wifi-ap/src/lib.rs:step}}
```

Tests substitute queues for both devices and pass the time in as a number. The FPGA will be another `Radio`.

The program around this is a loop that waits with `poll` until a frame arrives or the next deadline, whichever comes
first. One thread is enough: nothing here has a hard deadline, because the radio holds those.

## A radio that is not there: mac80211_hwsim

Linux includes a module that creates *simulated* Wi-Fi devices for testing its own wireless code. A program can
register as their **medium**: every frame they transmit is handed to it, and it decides who receives what. Our daemon
registers, and plays both the air and the access point's radio:

```rust,ignore
{{#include ../../../crates/wifi-ap/src/hwsim.rs:handle}}
```

The station on the other side is the ordinary Linux Wi-Fi stack with `wpa_supplicant`, software we did not write. That
matters: our own test station shares our misunderstandings, and this one does not.

```console
$ cargo build --release -p wifi-ap
$ sudo scripts/hwsim-test.sh          # joins with WPA2, then pings both ways
$ sudo scripts/hwsim-test.sh open     # the same on an open network
```

The script keeps the simulated station in its own *network namespace*. Otherwise Linux would notice that both ends are
local and deliver the pings internally, and the test would pass without a single frame crossing the "air".

> **Status:** the daemon passes its own tests with stand-in devices. The `hwsim` test needs administrator rights and
> **has not yet been run**; the module's message numbers in the code are unconfirmed until it has.

## Running it by hand

```console
$ sudo modprobe mac80211_hwsim radios=1
$ sudo WIFINATOR_PASSPHRASE='choose your own' target/release/wifinator-ap --ssid wifinator --channel 1
```

`--open` makes an unencrypted network, and `--frequency` accepts a carrier outside the Wi-Fi channels.

## Exercises

1. Why does the test need a network namespace? Predict what `ping` would do without it, then check with `ip route get`.
2. The daemon reads at most 64 frames from one source before looking at the clock. What could go wrong without a
   limit?
3. Trace one ping from the station's `ping` command to the host's reply through every program and kernel interface
   involved.
