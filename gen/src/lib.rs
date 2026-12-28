//! Generates the 6502 core's state machine: `generate_rust` gives core/src/cpu/m6502_generated.rs, which `cargo run -p
//! m6502-gen` writes. A test in the core checks that the file is up to date.

mod emitter;
mod instructions;
mod sequences;

pub use emitter::generate_rust;
