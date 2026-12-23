#!/usr/bin/env bash
# Measures simulated time per wall-clock second for the shipped examples, native
# and wasm (in Node), and writes docs/BENCHMARKS.md. Usage: scripts/bench.sh [seconds]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
secs="${1:-2}"
pkg="$(mktemp -d)"
cargo build --release -p it-cli
"$root/scripts/build-wasm.sh" nodejs "$pkg"
tdir="${CARGO_TARGET_DIR:-$root/target}"
cpu="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || grep -m1 'model name' /proc/cpuinfo | cut -d: -f2 | xargs)"
{
  echo "# Benchmarks"
  echo
  echo "Simulated time advanced per second of wall-clock time while stepping a circuit live (open-ended transient, no output). Higher is faster; the interactive editor needs 1 s per second to run in real time. The last column counts sparse LU factorizations during the timed run: full (new pivot order), numeric (pivot order reused) and re-pivot (a numeric refactor rejected for a small pivot, then redone in full)."
  echo
  echo "Measured with \`scripts/bench.sh $secs\` on: $cpu, $(rustc --version), node $(node --version). Each circuit is warmed up for 0.2 s, then timed for $secs s. Numbers depend on the machine; rerun the script to reproduce."
  echo
  echo "## Native (release build)"
  echo
  "$tdir/release/ionic" bench examples/*.cir --seconds "$secs"
  echo
  echo "## WebAssembly (release build, Node)"
  echo
  node crates/it-wasm/bench/bench.mjs "$pkg/it_wasm.js" "$secs" examples/*.cir
} > docs/BENCHMARKS.md
rm -rf "$pkg"
echo "wrote docs/BENCHMARKS.md"
