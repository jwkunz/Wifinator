# 0002: the carrier frequency is a setting

Status: **accepted** 2026-11-28 (the requirement is the maintainer's; the means may be revised).

## Requirement

Normal use is the standard Wi-Fi channels. Later the maintainer will run the same signal on other frequencies under
their amateur radio licence. The FPGA logic must allow the frequency to be changed.

## Rules for the design

| | Rule |
|---|---|
| Baseband | Knows nothing about the carrier. No frequency or channel number is fixed in Verilog or HLS |
| Tuning | The RF data converter's mixers (NCOs), set at run time as a frequency in hertz, not a channel number |
| Nyquist zone and mixer sign | Computed in software from the frequency and the converter rate, and written at run time |
| Unreachable frequencies | Refused with an error. Near a multiple of half the converter rate a frequency needs another rate, hence another bitstream and clock file |
| MAC timing | SIFS, slot time, signal extension, ACK timeout and contention windows are registers with per-band presets |
| Frequency error | The receiver's correction range is in hertz; check it against 20 ppm per side at the highest frequency used (the coarse estimator reaches 625 kHz) |
| RF front end | Band filters and amplifiers are the only band-specific hardware |
| Default | A standard channel. Anything else must be asked for explicitly |

## Amateur operation

Not part of the first release, but nothing may preclude it. In the United States, amateur rules generally forbid
messages encoded to obscure their meaning and require station identification; check the rules that apply. So the
daemon keeps an **open (unencrypted) network** as a first-class mode, and the network name is free enough to carry a
call sign. What is permitted on a given frequency is the operator's responsibility.

Not planned, but cheap to keep possible: the standard's half- and quarter-rate channels (10 and 5 MHz), which are the
same signal with a slower sample clock. Keep sample-rate assumptions out of the block interfaces.
