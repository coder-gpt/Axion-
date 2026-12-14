#!/usr/bin/env bash
# Builds the browser version into dist/. Run: ./build-web.sh [--serve]
set -euo pipefail
cd "$(dirname "$0")"
rustup target add wasm32-unknown-unknown 2>/dev/null || true
cargo build --release --bin blend-rust --target wasm32-unknown-unknown
version=$(cargo tree --target wasm32-unknown-unknown -i wasm-bindgen --depth 0 | sed -n 's/^wasm-bindgen v\([0-9.]*\).*/\1/p')
if ! wasm-bindgen --version 2>/dev/null | grep -q " $version\$"; then
  cargo install wasm-bindgen-cli --version "$version" --locked
fi
wasm-bindgen --target web --no-typescript --out-dir dist target/wasm32-unknown-unknown/release/blend-rust.wasm
cp web/index.html web/icon.png dist/
if [ "${1:-}" = "--serve" ]; then
  python3 -m http.server 8080 --directory dist
fi
