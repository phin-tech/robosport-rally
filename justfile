godot := env("GODOT", "godot")

# Play
play:
    {{godot}} --path game

# Run the match server on this machine. Play on it with `just play-local`
serve:
    scripts/get-monty-web.sh build/monty
    RALLY_DATA_DIR=server/data RALLY_SANDBOX=127.0.0.1:8789 RALLY_PYTHON_DIR=$PWD/build/monty cargo run --release --manifest-path server/Cargo.toml

# Run hosted bots for `just serve`
sandbox:
    scripts/get-monty.sh sandbox/bin/monty
    RALLY_MONTY=$PWD/sandbox/bin/monty cargo run --release --manifest-path sandbox/Cargo.toml

# Play against the server from `just serve`
play-local:
    {{godot}} --path game -- --server=ws://127.0.0.1:8788/ws

# Check everything
test:
    ./scripts/test.sh

# Build the browser version into build/web
web:
    mkdir -p build/web
    {{godot}} --headless --path game --import
    {{godot}} --headless --path game --export-release Web ../build/web/index.html

# Build the last commit for the homelab and push it
image:
    ./scripts/push-image.sh
