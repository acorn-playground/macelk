//! MacElk's emulator: an Acorn Electron with its peripherals, and what goes with it (discs, tapes, save states, a
//! debugger). It has no user interface, clock or threads: the host runs it, shows its picture and plays its sound.

pub mod audio;
pub mod cpu;
pub mod debug;
pub mod devices;
pub mod discs;
pub mod expansions;
pub mod machine;
pub mod portability;
pub mod state;
pub mod tape;
#[cfg(test)]
mod test_support;
pub mod video;
