#!/usr/bin/env bash
# Simulates the receiver's blocks (hdl/rx) against vectors from the Rust model, with the Vivado simulator (no license
# needed). VIVADO_SETTINGS names the tools' settings64.sh (default ~/AMD/2025.2/Vivado/settings64.sh).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
settings=${VIVADO_SETTINGS:-$HOME/AMD/2025.2/Vivado/settings64.sh}
work=$root/target/hdl/sim_rx
rm -rf "$work"
mkdir -p "$work"
(cd "$root" && cargo run -q --release -p wifi-sim --bin hdl_data -- rx-vectors "$work")
cp "$root"/hdl/gen/tx_interleave.mem "$work/"
cd "$work"
set +u
source "$settings"
set -u
# The simulator wants an old ncurses, which Vivado ships for some distributions.
if [ -d "$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24" ]; then
    export LD_LIBRARY_PATH="$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24:${LD_LIBRARY_PATH:-}"
fi
xvlog "$root"/hdl/rx/*.v "$root"/hdl/tb/tb_wifi_viterbi.v "$root"/hdl/tb/tb_wifi_rx_bits.v >xvlog.log ||
    { grep -E 'ERROR|WARNING' xvlog.log; exit 1; }
status=0
for bench in tb_wifi_viterbi tb_wifi_rx_bits; do
    xelab -timescale 1ns/1ps "$bench" -s "$bench" >"xelab_$bench.log" ||
        { grep -E 'ERROR|WARNING' "xelab_$bench.log"; exit 1; }
    grep -E '^WARNING' "xelab_$bench.log" || true
    xsim "$bench" -R >"xsim_$bench.log"
    echo "$bench:"
    grep '^TB' "xsim_$bench.log" | sed 's/^/  /'
    grep -q '^TB PASS' "xsim_$bench.log" || status=1
done
exit $status
