#!/usr/bin/env bash
# Builds it-wasm and runs wasm-bindgen. Usage: scripts/build-wasm.sh <web|nodejs|bundler> <out-dir>
set -euo pipefail
target="${1:?target: web, nodejs or bundler}"
out="${2:?output directory}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
cargo build -p it-wasm --target wasm32-unknown-unknown --release
tdir="${CARGO_TARGET_DIR:-$root/target}"
wasm-bindgen --target "$target" --out-dir "$out" "$tdir/wasm32-unknown-unknown/release/it_wasm.wasm"
# The nodejs output is CommonJS; mark it so a parent "type": "module" does not apply.
if [ "$target" = "nodejs" ]; then
  printf '{"type":"commonjs"}\n' > "$out/package.json"
fi
