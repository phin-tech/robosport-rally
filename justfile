godot := env("GODOT", "godot")

# Play
play:
    {{godot}} --path game

# Run the match server on this machine. Play on it with `just play-local`
serve:
    RALLY_DATA_DIR=server/data cargo run --release --manifest-path server/Cargo.toml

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
