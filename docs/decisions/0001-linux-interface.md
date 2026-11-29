# 0001: how Linux sees the radio

Status: **accepted** 2026-11-28.

## Context

The maintainer wants their own implementation of the standard, MIT licensed, in Rust if possible. The first release
is an access point.

## Options

| | Rust AP daemon on TAP | Daemon behind `mac80211_hwsim` | mac80211 kernel driver |
|---|---|---|---|
| Upper MAC | ours | Linux and hostapd | Linux and hostapd |
| Language | Rust | Rust daemon | C; no Rust bindings for mac80211 or cfg80211 found |
| License of our code | MIT | MIT | Dual MIT/GPL |
| Linux sees | an Ethernet interface | a wlan interface | a wlan interface |
| Main cost | writing and securing the AP and WPA2 | a simulator interface used for real hardware | kernel work |

## Decision

The Rust AP daemon on TAP. It is the only option in which the upper MAC is ours and in Rust, and an access point
needs much less of it than a general device (no scanning, no roaming).

`mac80211_hwsim` is still used, on the development PC: the daemon registers as its radio medium and talks to a
simulated station run by `wpa_supplicant`. The whole upper MAC can then be developed without the FPGA. Declare only
the netlink constants needed; do not copy the kernel's GPL header.

The protocol logic does no I/O of its own (frames and time go in, frames and actions come out), so it can be tested
on the host and reused if a kernel driver is ever wanted.

## Consequences

- No `hostapd` features, and no standard wireless tools on the board.
- The WPA2 code is new and unaudited. Do not treat the network as secure until it is reviewed.
