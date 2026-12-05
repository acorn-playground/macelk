// The WebAssembly module: ElkWasm's exports, linked as a WASI reactor (no
// main; the host calls _initialize, then the exports). See
// scripts/build-wasm.sh.

import ElkWasm

// Natively (where this is built as an ordinary executable along with the
// rest of the package) it just says what it is.
print("ElkWasm ABI \(elk_abi_version()): build with scripts/build-wasm.sh")
