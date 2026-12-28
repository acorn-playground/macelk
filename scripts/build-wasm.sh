#!/bin/bash
# Builds the emulation core as a WebAssembly module (ffi/src/wasm.rs: the
# ElkWasm ABI, a WASI reactor) into .build-wasm/elk.wasm, for web/ (the
# Electron in a browser). As MacBeeb's.
#
#   scripts/build-wasm.sh [--debug] [--names]
#
# --debug builds unoptimised; --names keeps function names (for profiling
# and stack traces). Otherwise it's optimised and stripped.
#
# It needs Rust's WebAssembly target: rustup target add wasm32-wasip1

set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE=release
STRIP=symbols
for arg in "$@"; do
    case "$arg" in
        --debug) PROFILE=dev; STRIP=none ;;
        --names) STRIP=debuginfo ;;
        *) echo "usage: $0 [--debug] [--names]" >&2; exit 2 ;;
    esac
done

export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=$STRIP CARGO_PROFILE_DEV_OPT_LEVEL=0
export RUSTFLAGS="-C target-feature=+simd128,+bulk-memory"
cargo rustc -p elk-ffi --lib --profile "$PROFILE" --target wasm32-wasip1 --crate-type cdylib

DIRECTORY=release
[ "$PROFILE" = dev ] && DIRECTORY=debug
OUT=.build-wasm/elk.wasm
mkdir -p .build-wasm
cp "target/wasm32-wasip1/$DIRECTORY/elk.wasm" "$OUT"
echo "$OUT: $(wc -c < "$OUT" | tr -d ' ') bytes"
