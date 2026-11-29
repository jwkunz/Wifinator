#!/usr/bin/env bash
# Builds one block for the chip to check its timing and size:
#
#     scripts/synth.sh tx|rx_bits [clock period in ns, default 5]
#
# Needs Vivado and a license for the xczu48dr. Reports are left in target/hdl/synth_<block>, and on success the table
# the book shows is written to book/src/generated/synth_<block>.md.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
settings=${VIVADO_SETTINGS:-$HOME/AMD/2025.2/Vivado/settings64.sh}
case ${1:-} in
tx) top=wifi_tx sources=tx ;;
rx_bits) top=wifi_rx_bits sources=rx ;;
*)
    echo "usage: $0 tx|rx_bits [period in ns]" >&2
    exit 2
    ;;
esac
block=$1
work=$root/target/hdl/synth_$block
rm -rf "$work"
mkdir -p "$work"
cd "$work"
set +u
source "$settings"
set -u
# Vivado wants an old ncurses, which it ships for some distributions.
if [ -d "$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24" ]; then
    export LD_LIBRARY_PATH="$XILINX_VIVADO/lib/lnx64.o/Ubuntu/24:${LD_LIBRARY_PATH:-}"
fi
status=0
vivado -mode batch -notrace -nojournal -log vivado.log -source "$root/scripts/synth.tcl" \
    -tclargs "$root" "${2:-5.0}" "$top" "$sources" >/dev/null || status=$?
[ -f vivado.log ] && { grep -E '^(RESULT|ERROR|CRITICAL WARNING)' vivado.log || true; }
if [ -f utilization.rpt ]; then
    grep -E '^\| (CLB LUTs|  LUT as Logic|  LUT as Memory|CLB Registers|Block RAM Tile|DSPs|URAM) ' utilization.rpt
fi
# Vivado does not always report its own failures in its exit status.
grep -q '^RESULT timing met' vivado.log 2>/dev/null || status=1
if [ $status = 0 ]; then
    # The table the book shows: what is used, of what the chip has.
    {
        echo "| Resource | Used | In the chip |"
        echo "|---|---:|---:|"
        for name in "CLB LUTs" "CLB Registers" "DSPs" "Block RAM Tile"; do
            awk -F'|' -v name="$name" '{ k = $2; gsub(/^ +| +$/, "", k) }
                k == name { gsub(/ /, "", $3); gsub(/ /, "", $6); printf "| %s | %s | %s |\n", name, $3, $6; exit }' \
                utilization.rpt
        done
        echo
        sed -n 's/^RESULT period \(.*\) ns, worst setup slack \(.*\) ns, worst hold slack \(.*\) ns$/Clock period \1 ns: timing met, with \2 ns of setup and \3 ns of hold slack./p' vivado.log
        echo "(Vivado $(sed -n 's/^# Vivado v\([0-9.]*\).*/\1/p' vivado.log | head -1), xczu48dr speed grade -1, placed and routed out of context.)"
    } >"$root/book/src/generated/synth_$block.md"
    echo "wrote book/src/generated/synth_$block.md"
fi
exit $status
