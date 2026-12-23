#!/bin/sh
# Runs everything: the rules on both sides, the AI, the sandbox, a whole online match and the bot API,
# the last two against a throwaway server. Parts that don't need each other run at the same time.
set -eu
cd "$(dirname "$0")/.."
godot=${GODOT:-godot}
data=$(mktemp -d)
server=
trap '[ -z "$server" ] || kill $server; rm -rf "$data"' EXIT

scripts/build-engine.sh --check
$godot --headless --path game --import &
import=$!
scripts/get-monty.sh sandbox/bin/monty
cargo build --manifest-path sandbox/Cargo.toml
cargo build --manifest-path server/Cargo.toml
cargo test --no-run --manifest-path server/Cargo.toml
wait $import

for port in 8797 8798; do # one to attack, and one for the server to use
	RALLY_MONTY=$PWD/sandbox/bin/monty RALLY_SANDBOX_ADDR=127.0.0.1:$port sandbox/target/debug/rally-sandbox &
	server="$server $!"
done
RALLY_DATA_DIR=$data RALLY_ADDR=127.0.0.1:8799 RALLY_SANDBOX=127.0.0.1:8798 RALLY_BOT_REST=1 server/target/debug/rally-server &
server="$server $!"
sleep 1

rules() {
	# Fresh games from Godot, for the server's copy of the rules to be checked against.
	$godot --headless --path game -s tests/record.gd -- "$data/recording.jsonl" 36
	RALLY_RECORDING=$data/recording.jsonl cargo test --manifest-path server/Cargo.toml
}
rules > "$data/rules.log" 2>&1 & a=$!
$godot --headless --path game -s tests/test_sim.gd > "$data/sim.log" 2>&1 & b=$!
$godot --headless --path game -s tests/test_online.gd -- --server=ws://127.0.0.1:8799/ws --accounts > "$data/online.log" 2>&1 & c=$!
node scripts/test-api.mjs http://127.0.0.1:8799 > "$data/api.log" 2>&1 & d=$!
node scripts/test-sandbox.mjs 127.0.0.1:8797 > "$data/sandbox.log" 2>&1 & e=$!

node scripts/test-engine.mjs http://127.0.0.1:8799 > "$data/engine.log" 2>&1 & f=$!

failed=
wait $a || failed="$failed rules"
wait $b || failed="$failed sim"
wait $c || failed="$failed online"
wait $d || failed="$failed api"
wait $e || failed="$failed sandbox"
wait $f || failed="$failed engine"
cat "$data"/*.log
[ -z "$failed" ] || { echo "FAILED:$failed"; exit 1; }
echo "All passed"
