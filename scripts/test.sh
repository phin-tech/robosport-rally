#!/bin/sh
# Runs everything: server tests, the rules and AI, and a whole online match against a real server.
set -eu
cd "$(dirname "$0")/.."
godot=${GODOT:-godot}
cargo test --manifest-path server/Cargo.toml
cargo build --manifest-path server/Cargo.toml
$godot --headless --path game --import
$godot --headless --path game -s tests/test_sim.gd
data=$(mktemp -d)
RALLY_DATA_DIR=$data RALLY_ADDR=127.0.0.1:8799 server/target/debug/rally-server &
server=$!
trap 'kill $server; rm -rf "$data"' EXIT
sleep 1
$godot --headless --path game -s tests/test_online.gd -- --server=ws://127.0.0.1:8799/ws --accounts
