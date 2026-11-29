#!/usr/bin/env bash
# Simulates the transmitter (hdl/tx) against vectors from the Rust model, with the Vivado simulator (no license
# needed). VIVADO_SETTINGS names the tools' settings64.sh (default ~/AMD/2025.2/Vivado/settings64.sh).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
settings=${VIVADO_SETTINGS:-$HOME/AMD/2025.2/Vivado/settings64.sh}
work=$root/target/hdl/sim_tx
rm -rf "$work"
mkdir -p "$work"
(cd "$root" && cargo run -q --release -p wifi-sim --bin hdl_data -- tx-vectors "$work/tx_vectors.txt")
cp "$root"/hdl/gen/tx_*.mem "$work/"
cd "$work"
set +u
source "$settings"
set -u
# The simulator wants an old ncurses, which Vivado ships for some distributions.
if [ -d "$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24" ]; then
    export LD_LIBRARY_PATH="$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24:${LD_LIBRARY_PATH:-}"
fi
xvlog "$root"/hdl/tx/*.v "$root"/hdl/tb/tb_wifi_tx.v >xvlog.log || { grep -E 'ERROR|WARNING' xvlog.log; exit 1; }
xelab -timescale 1ns/1ps tb_wifi_tx -s tb >xelab.log || { grep -E 'ERROR|WARNING' xelab.log; exit 1; }
grep -E '^WARNING' xvlog.log xelab.log || true
xsim tb -R >xsim.log
grep '^TB' xsim.log
grep -q '^TB PASS' xsim.log
