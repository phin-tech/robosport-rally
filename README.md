# Robosport Rally

A Godot game that crosses Robo Rally with RoboSport. You program a squad of three robots, everyone
else programs theirs, and then it all runs at once.

- From Robo Rally: a dealt hand of move cards, five registers, priorities, shoving, belts, gears, pits, wall lasers and checkpoints.
- From RoboSport: squads with different robots, weapons, guarding a line of fire, lobbed shells, and replaying the turn.

Play with `just play`, or in a browser at <https://rally.phin.tech>. One to four squads, any mix of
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
| `server/` | The match server, in Rust |

The server doesn't know the rules. It deals each squad a secret hand, holds everyone's orders until
all are in, then sends the same orders to every client, and each client works out the same turn. So:

- `game/sim` and `game/ai` must stay deterministic: whole numbers only, and no `randi()`.
- Clients send a fingerprint of the board after each turn, and the server warns the room if they differ.
- A rules change means everyone in a match needs the same version of the game.

## Accounts

Playing doesn't need an account; having one keeps your name yours. They're a username and a password,
in a SQLite file in the server's `RALLY_DATA_DIR`. The HTTP calls are listed at the top of
`server/src/main.rs`, and a program can use the same ones. There's no email, so whoever runs the
server resets lost passwords with `rally-server set-password NAME`.

## Working on it

`just test` runs everything, including a whole online match. `just serve` and `just play-local` run it
all on this machine. `just image` builds the server and browser version for the homelab; the release
itself is the image tag in the homelab repo's `k8s/apps/rally/values.yaml`.

Third-party art and sound: `game/assets/CREDITS.md`.
