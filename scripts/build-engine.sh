#!/bin/sh
# Compiles the rules for browsers into server/site/engine.wasm, which is committed. Run it after changing
# server/src/sim.rs or planner.rs, or engine/. Needs `rustup target add wasm32-unknown-unknown`.
# With --check it only says whether what's committed was built from the code as it is now.
set -eu
cd "$(dirname "$0")/.."
sum=$(cat server/src/sim.rs server/src/planner.rs engine/src/*.rs engine/Cargo.toml engine/Cargo.lock | shasum -a 256 | cut -d' ' -f1)
if [ "${1:-}" = --check ]; then
	[ "$sum" = "$(cat engine/built-from)" ] || { echo "engine.wasm is out of date. Run scripts/build-engine.sh." >&2; exit 1; }
	exit
fi
cargo build --release --locked --target wasm32-unknown-unknown --manifest-path engine/Cargo.toml
install -m 644 engine/target/wasm32-unknown-unknown/release/rally_engine.wasm server/site/engine.wasm
echo "$sum" > engine/built-from
