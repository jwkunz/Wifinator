# Frames and joining a network

The physical layer delivers octets. The **medium access control** (MAC) layer says what they mean: who they are from,
who they are for, and what to do about them. This part of the project is split in two by deadline:

| In the FPGA (microseconds) | In software (milliseconds) |
|---|---|
| acknowledgements, retries, channel access, checksum, timestamps | everything in these three chapters |

## The header

```rust,ignore
{{#include ../../../crates/wifi-mac/src/frame.rs:header}}
```

A frame has up to three addresses here. *Address 1* is who should receive this transmission, *address 2* who
transmits it. When a station sends through the access point, *address 3* names the final destination; in the other
direction, the original source. The two flags *To DS* and *From DS* say which case applies.

The **sequence control** field numbers frames. If an acknowledgement is lost, the sender repeats a frame that did
arrive; the receiver recognises the repeat by the number and the *retry* flag.

```rust,ignore
{{#include ../../../crates/wifi-mac/src/ap/mod.rs:is_repeat}}
```

## Management frames: how a station joins

```text
access point                                station
     |  ---------------- Beacon (every 102.4 ms) -------------->  |
     |  <--------------- Probe request --------------------------  |
     |  ---------------- Probe response ------------------------>  |
     |  <--------------- Authentication --------------------------  |
     |  ---------------- Authentication (success) -------------->  |
     |  <--------------- Association request --------------------  |
     |  ---------------- Association response (an identifier) -->  |
     |  <=============== four-way handshake (WPA2) =============>  |
     |  <=============== data ==================================>  |
```

**Beacons** announce the network: its name, rates, security and time. Their body is a few fixed fields followed by
**information elements**, each a type octet, a length and a value, so that new kinds can be added and old receivers
skip what they do not know.

The "authentication" step authenticates nothing on a WPA2 network: it is a relic of the standard's first security
scheme. The real proof of the pass-phrase is the handshake after association, described under
[security](security.md).

## Data frames are Ethernet in disguise

An access point is a bridge between Wi-Fi and Ethernet. The Ethernet *type* field moves into a small header at the
start of the 802.11 body:

```rust,ignore
{{#include ../../../crates/wifi-mac/src/data.rs:to_body}}
```

## Exercises

1. Station A sends to station B through the access point. Write down the three addresses and two DS flags of both
   transmissions.
2. Why must the retry flag be checked as well as the sequence number?
3. At 6 Mb/s, what fraction of the air time does a 150-octet beacon use at the usual interval?
4. Which information elements can a passive listener learn from your home network's beacons? Look with any Wi-Fi
   analyser.
