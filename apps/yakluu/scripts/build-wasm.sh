#!/usr/bin/env bash
# Builds the phone's connection code (crates/yakluu-client) for the browser into
# apps/yakluu/src/web/pkg/. Needs: rustup target add wasm32-unknown-unknown, and
# wasm-bindgen-cli at the same version as the wasm-bindgen crate in Cargo.lock.
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
want=$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/version = |"/,""); print; exit}' Cargo.lock)
have=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}' || true)
if [ "$have" != "$want" ]; then
  echo "Need wasm-bindgen-cli $want (have: ${have:-none}). Run: cargo install wasm-bindgen-cli --version $want" >&2
  exit 1
fi
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
  cargo build -p yakluu-client --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir apps/yakluu/src/web/pkg \
  target/wasm32-unknown-unknown/release/yakluu_client.wasm
ls -la apps/yakluu/src/web/pkg
