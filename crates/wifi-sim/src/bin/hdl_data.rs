//! Writes the data the FPGA logic takes from the model.
//!
//!     cargo run -p wifi-sim --bin hdl_data -- roms hdl/gen
//!     cargo run -p wifi-sim --bin hdl_data -- tx-vectors target/hdl/tx_vectors.txt
//!     cargo run -p wifi-sim --bin hdl_data -- rx-vectors target/hdl/rx       (a directory)

use std::path::Path;
use wifi_sim::hdl;

fn main() -> std::io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["roms", directory] => {
            std::fs::create_dir_all(directory)?;
            for (name, contents) in hdl::tx_roms() {
                std::fs::write(Path::new(directory).join(name), contents)?;
            }
        }
        ["tx-vectors", file] => {
            if let Some(directory) = Path::new(file).parent() {
                std::fs::create_dir_all(directory)?;
            }
            std::fs::write(file, hdl::tx_vectors(1))?;
        }
        ["rx-vectors", directory] => {
            std::fs::create_dir_all(directory)?;
            let directory = Path::new(directory);
            std::fs::write(directory.join("viterbi_vectors.txt"), hdl::viterbi_vectors(2))?;
            std::fs::write(directory.join("rx_vectors.txt"), hdl::rx_vectors(3))?;
        }
        _ => {
            eprintln!("usage: hdl_data roms DIRECTORY | tx-vectors FILE | rx-vectors DIRECTORY");
            std::process::exit(2);
        }
    }
    Ok(())
}
