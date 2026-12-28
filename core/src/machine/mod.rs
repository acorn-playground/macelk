//! The Acorn Electron: the machine itself, its ULA and keyboard, and what a front end does with them.

pub mod configuration;
pub mod electron;
pub mod elk_key;
pub mod input;
pub mod screen_text;
pub mod ula;

pub use configuration::Configuration;
pub use electron::Electron;
pub use elk_key::ElkKey;
pub use ula::ElectronULA;

#[cfg(test)]
mod tests;
