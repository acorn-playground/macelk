#!/bin/sh
# Builds the Rust core as build/lib/libelk.a, for the Swift package to link.
#   scripts/build-core.sh                this Mac's architecture
#   PROFILE=quick scripts/build-core.sh  the same, in seconds, and a little slower to run
#   UNIVERSAL=1 scripts/build-core.sh    Apple silicon and Intel
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=26.0
mkdir -p build/lib
if [ -n "$UNIVERSAL" ]; then
    for t in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --target $t -p elk-ffi; done
    lipo -create target/aarch64-apple-darwin/release/libelk.a target/x86_64-apple-darwin/release/libelk.a -output build/lib/libelk.new
else
    PROFILE=${PROFILE:-release}
    cargo build --profile "$PROFILE" -p elk-ffi
    cp "target/$PROFILE/libelk.a" build/lib/libelk.new
fi
# SwiftPM doesn't notice when a library it links changes, so make it link again.
if cmp -s build/lib/libelk.new build/lib/libelk.a; then
    rm build/lib/libelk.new
else
    mv build/lib/libelk.new build/lib/libelk.a
    for name in MacElk elk macelk-mcp; do
        rm -f .build/out/Products/*/$name .build/*/debug/$name .build/*/release/$name
    done
    rm -rf .build/out/Products/*/*.xctest .build/*/debug/*.xctest
fi
