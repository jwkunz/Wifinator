//! The ROM files committed for the FPGA logic are the ones the model generates.

use std::path::Path;

#[test]
fn committed_roms_are_current() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../hdl/gen");
    for (name, want) in wifi_sim::hdl::tx_roms() {
        let got = std::fs::read_to_string(directory.join(name)).unwrap_or_default();
        assert!(got == want, "{name} is stale: run `cargo run -p wifi-sim --bin hdl_data -- roms hdl/gen`");
    }
}
