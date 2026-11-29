# Synthesises, places and routes one block on its own (out of context) for the RFSoC 4x2's chip at speed grade -1, and
# reports timing and resources. Run by scripts/synth.sh.
set root [lindex $argv 0]
set period [lindex $argv 1]
set top [lindex $argv 2]
set sources [lindex $argv 3]
read_verilog [glob $root/hdl/$sources/*.v]
read_mem [glob $root/hdl/gen/*.mem]
synth_design -top $top -part xczu48dr-ffvg1517-1-e -mode out_of_context
create_clock -period $period -name clk [get_ports clk]
# Neighbours are assumed to register their signals and to sit nearby.
set_input_delay -clock clk 0.5 [get_ports -filter {DIRECTION == IN && NAME != clk}]
set_output_delay -clock clk 0.5 [get_ports -filter {DIRECTION == OUT}]
opt_design
place_design
phys_opt_design
route_design
report_utilization -file utilization.rpt
report_timing_summary -max_paths 5 -file timing.rpt
report_drc -file drc.rpt
set setup [get_property SLACK [get_timing_paths -setup -max_paths 1]]
set hold [get_property SLACK [get_timing_paths -hold -max_paths 1]]
puts "RESULT period $period ns, worst setup slack $setup ns, worst hold slack $hold ns"
if {$setup < 0 || $hold < 0} { puts "RESULT timing NOT met"; exit 1 }
puts "RESULT timing met"
