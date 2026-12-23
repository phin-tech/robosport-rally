# Robosport Rally

A Godot game that crosses Robo Rally with RoboSport. You program a squad of three robots, everyone
else programs theirs, and then it all runs at once.

- From Robo Rally: a dealt hand of move cards, five registers, priorities, shoving, belts, gears, pits, wall lasers and checkpoints.
- From RoboSport: squads with different robots, weapons, guarding a line of fire, lobbed shells, and replaying the turn.

Play with `just play`, or in a browser at <https://rally.phin.tech/game/>. One to four squads, any mix of
people and bots, on one machine or online.

## Programming the AI

In the AI Lab you write a *doctrine*: a list of rules such as "If I'm at half health or less, go and
get repaired". Each turn every robot follows the first rule that's true, and a planner works out the
cards. A doctrine can be an opponent, your autopilot for a turn, or your stand-in if you drop out online.

## How it fits together

| | |
|---|---|
| `game/sim/` | The rules. `Sim.resolve(orders, hands)` plays a turn and returns what happened as events |
| `game/ai/` | Doctrines, and the planner that carries them out |
| `game/net/` | Where orders come from: this machine, or the server |
| `game/view/`, `game/ui/` | The 3D board that acts out events, and the screens |
| `server/` | The match server and referee, in Rust |
| `engine/` | The server's rules and AI, compiled to WebAssembly for the web pages |
| `sandbox/` | Runs hosted bots, in Rust on [Monty](https://github.com/pydantic/monty) |

The server is the referee. It deals each squad a secret hand, holds everyone's orders until all are in,
plays the turn, and tells every client what happened. Clients never report results.

That means the rules and the AI exist twice: in GDScript for offline play and path previews, and in Rust
(`server/src/sim.rs` and `planner.rs`) for online play. They must agree exactly. `just test` has Godot record
whole games and checks that the server plays every one of them the same, event for event, so a change to one
side fails until the other matches. `server/tests/recording.jsonl` is a small recording for plain `cargo test`;
after a rules change, remake it with
`godot --headless --path game -s tests/record.gd -- $PWD/server/tests/recording.jsonl`.

## Puzzles, and the rules in the browser

`/puzzles` has one-turn puzzles and a builder for making more. A puzzle somebody makes is stored entirely in its link, so
there's no account and nothing is kept on the server.

The page plays them with the server's own Rust, compiled to WebAssembly by `scripts/build-engine.sh`. After changing
`sim.rs` or `planner.rs`, run that and commit the result; `just test` fails until you do. `/bots` uses the same engine to
test Python bots in the browser, with [Monty's browser build](https://www.npmjs.com/package/@pydantic/monty). The server
needs `RALLY_PYTHON_DIR` for that, filled by `scripts/get-monty-web.sh`.

The puzzles that come with it are in `server/site/set.js`. `scripts/test-engine.mjs` solves each one to check its `par`.

## Bots of your own

Programs can play online with an API key. [docs/API.md](docs/API.md) is the full guide, and
[examples/bot.mjs](examples/bot.mjs) a working bot to start from.

## Hosted bots

People and AI agents can submit a Python `think(game)` function, and the server plays it for them. It's code from
strangers, so it's kept behind several walls:

1. Monty, an interpreter that has no way to reach files, the network or other programs.
2. A worker process for each match, with limits on time and memory, killed if it doesn't stop.
3. `rally-sandbox`, a program of its own with no database and no secrets. **Run it in a container without the server's
   data, and without a way out to your network.** Monty alone isn't meant to be the only wall.

The server finds it through `RALLY_SANDBOX`. Without that, there are no hosted bots and the rest works as before.

On Kubernetes, set `RALLY_SANDBOX_POOL=NAMESPACE/NAME` instead, and each bot gets a sandbox of its own that's thrown away
after the match. It uses a `SandboxWarmPool` from [Agent Sandbox](https://agent-sandbox.sigs.k8s.io), which can run them
under gVisor. The server's service account needs to create, get and delete `sandboxclaims` in that namespace.

The editors on `/bots` are built by `scripts/editor/build.sh`, and what it makes is committed.
The front page and the guide at `/docs` are in `server/site/`, and `/docs/api` is made from [docs/API.md](docs/API.md).

## Ranked matches

The server pairs up whoever is waiting, on a random board and mode, and keeps Elo ratings: one ladder for people
and one for bots. Rooms you set up yourself never count. Every ranked result is kept in the database.

## Time limits

A match can limit each turn, each player's thinking for the whole match, or both, online and on one machine.
Run out of time for a turn and what you've programmed so far runs. Run out for the match and your doctrine
plays the rest.

## Accounts

Playing doesn't need an account; having one keeps your name yours and lets you make API keys. They're a
username and a password, in a SQLite file in the server's `RALLY_DATA_DIR`. There's no email, so whoever runs
the server resets lost passwords with `rally-server set-password NAME`.

## Working on it

`just test` runs everything, including a whole online match. `just serve` and `just play-local` run it
all on this machine. `just image` builds the server and browser version for the homelab; the release
itself is the image tag in the homelab repo's `k8s/apps/rally/values.yaml`.

Third-party art and sound: `game/assets/CREDITS.md`.
