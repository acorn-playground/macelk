//! What's outside the core sees of it: the C API (include/elk.h) that the Swift package's ElkCore is written on, and for
//! WebAssembly, the module's exports.

#[cfg(not(target_family = "wasm"))]
mod debug;
#[cfg(not(target_family = "wasm"))]
mod machine;
#[cfg(not(target_family = "wasm"))]
mod media;
#[cfg(not(target_family = "wasm"))]
mod output;
#[cfg(not(target_family = "wasm"))]
mod state;
#[cfg(not(target_family = "wasm"))]
mod support;
#[cfg(not(target_family = "wasm"))]
mod wire;

#[cfg(any(target_family = "wasm", test))]
#[cfg_attr(test, allow(dead_code))]
mod wasm;
