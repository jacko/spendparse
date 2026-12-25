#!/bin/bash
# Builds web/spendparse.wasm for the demo page. Needs: rustup target add wasm32-unknown-unknown
# Try the page: python3 -m http.server from the root of the repository, then http://localhost:8000/web/
set -euo pipefail
cd "$(dirname "$0")/wasm"
# no paths of this computer in the file
export RUSTFLAGS="-C target-feature=+simd128 --remap-path-prefix=$HOME=~ --remap-path-prefix=$(cd ../.. && pwd)=spendparse"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/spendparse_web.wasm ../spendparse.wasm
ls -l ../spendparse.wasm
