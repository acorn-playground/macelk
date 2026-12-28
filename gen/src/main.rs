//! Regenerates core/src/cpu/m6502_generated.rs.
//!
//! Usage: cargo run -p m6502-gen [output-path]

use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let default = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/src/cpu/m6502_generated.rs");
    let output = std::env::args_os().nth(1).map_or_else(|| PathBuf::from(default), PathBuf::from);
    std::fs::write(&output, m6502_gen::generate_rust())?;
    println!("Wrote {}", output.display());
    Ok(())
}
