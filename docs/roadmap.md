# Roadmap

M0 and M1 need no board and can run side by side. Versions follow features; **1.0.0 is working Wi-Fi** (M6 or M7), with the book complete.

| | Milestone | Done when |
|---|---|---|
| M0 | AP daemon on a PC over `mac80211_hwsim` (built; test not yet run) | a `wpa_supplicant` station joins with WPA2 and pings through TAP |
| M1 | **Done (0.1.0).** Rust model of the OFDM transmitter and receiver | it matches the standard's encoding example and decodes its own frames with added noise and frequency offset |
| M2 | A beacon from the board, over a cable | a USB adapter in monitor mode shows it |
| M3 | Recording on the board | the model decodes frames recorded from a commercial device |
| M4 | Receiver in the FPGA (decoding chain **simulated, 0.6.0**; front end to do) | it matches the model on the test vectors and receives live frames |
| M5 | Transmitter (**simulated, 0.5.0**) and low MAC in the FPGA | a commercial device accepts our ACKs, with the reply time measured |
| M6 | Daemon on the board | a phone joins and passes traffic, over cables |
| M7 | Over the air | RF front end built and local transmission rules checked |

M2 uses Hardroxide's `rf_loopback` design rebuilt with interpolation 40: its waveform memory then holds about
266 us instead of 13 us. It keeps the 4915.2 MS/s converter rate and sends on channel 1 (2412 MHz).
