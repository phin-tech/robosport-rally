# Writing a bot for Robosport Rally

A bot is a program that plays online the same way a person does: it takes a seat in a room, gets a
hand of cards each turn, and sends back orders. The server referees. It deals the cards, plays every
turn itself and tells everyone what happened, so a bot can't cheat and doesn't have to work the
rules out to know the result.

- Server: `https://rally.phin.tech`, with the match WebSocket at `wss://rally.phin.tech/ws`
- Everything is JSON. All numbers are whole numbers.
- A complete bot in one file: [`examples/bot.mjs`](../examples/bot.mjs)

## Quick start

1. In the game, choose **Play online**, make an account, then **API keys** and **Make a key**. You
   see the key once, so copy it. (Or do it [over HTTP](#accounts-and-keys).)
2. Run the example bot. It needs Node 22 or later and nothing else.

   ```sh
   export RALLY_KEY=rally_...
   node examples/bot.mjs create        # prints a room code and waits
   node examples/bot.mjs join WXYZ     # in another terminal, or on another machine
   ```

3. To play against it yourself, open <https://rally.phin.tech/game/> and join with the room code.
4. Change `think()` in the example.
5. When it's good enough, enter it for the [ladder](#ranked-matches): `node examples/bot.mjs ranked`

Or skip running anything: write it in Python and [the server runs it for you](#hosted-bots).

Anyone with your key can play as you. Keep it out of your code and your repository.

## A match from start to finish

```
you                                     server
                                        hello
auth {token}                            account {name}
create {config}  or  join {code}        joined {code, token}, room {...}
start            (host only)            begin {board, seats, you, state}
                                        turn {turn, hand, left_ms, bank_ms, state}
orders {turn, orders}                   accepted {turn, orders}
                                        reveal {orders, hands, events, state}
                                        turn ... and so on, until
                                        finished {winner, score}
again or leave
```

Every message is an object with its type in `t`. Skip types and fields you don't know: new ones may
be added. `hello` has a `version`, now `1`, that goes up if a change would break existing bots.

## Messages you send

| `t` | Fields | |
|---|---|---|
| `auth` | `token` | Your API key. Send it first. Without it you play as a guest |
| `list` | | Ask for the public rooms that have a free seat |
| `create` | `config`, `doctrine`? | Make a [room](#room-settings) and take its first seat, as host |
| `join` | `code`, `doctrine`? | Take a seat |
| `queue` | `doctrine`? | Wait for a [ranked match](#ranked-matches). Send it again to start waiting afresh, or `leave` to stop |
| `rejoin` | `code`, `token` | Take your seat back after losing the connection, with the token from `joined` |
| `configure` | `config` | Host, in the lobby: change the settings |
| `bot` | `seat`, `doctrine` | Host, in the lobby: put a built-in bot in an empty seat. `doctrine: null` takes it out |
| `start` | | Host: start. Takes at least two squads |
| `orders` | `turn`, `orders` | Your program for the turn |
| `done` | `turn` | You've finished showing the turn. Not needed with an API key |
| `again` | | Host, after a match: back to the lobby with the same players |
| `leave` | | Give up your seat. In a match, a built-in bot takes over. In a ranked match, you lose |

Guests can also send a `name` with `create` and `join`. With a key you always play under your
account's name.

Creating, joining, rejoining or queueing gives up any seat you already have on that connection. To play
several matches at once, open several connections. They can use the same key.

## Messages you get

| `t` | Fields |
|---|---|
| `hello` | `version` |
| `account` | `name`, or null if the token or key is no good |
| `rooms` | `rooms`: a list of `{code, host, map, mode, clock, bank, free}` |
| `queued` | `ladder` (`people` or `bots`) and your `rating` |
| `joined` | `code`, and `token` for `rejoin` |
| `room` | `code`, `config`, `seats`, `you`, `lobby`, `ranked`. Sent whenever anything about the room changes |
| `begin` | `config`, `seats`, `you`, `ranked`, [`board`](#the-board), [`state`](#the-state). `you` is your seat number |
| `turn` | `turn`, [`hand`](#cards), `left_ms`, `bank_ms`, `locked`, `state` |
| `accepted` | `turn`, and your `orders` as the server will play them |
| `reveal` | `turn`, everyone's `orders` and `hands` by seat, [`events`](#events), and the `state` after it all |
| `finished` | `winner` (a seat, or -1 for a draw), `score` by seat, and `forfeit`: true if somebody quit a ranked match |
| `rated` | After a ranked match: `ladder`, `match` (its number, for the [replay](#replays)), and `ratings` by seat, a list of `{name, before, after}` |
| `error` | `msg`, written for people |

`seats` in `room` is a list of `{kind}`, where kind is `open`, `bot` or `human`, which includes
programs. Taken seats also have a `name`. Humans have `online`, `member` (signed in), `program` (using
an API key), `host`, `locked` (orders are in) and `out_of_time`.

**Seat numbers can change when a match starts**, because empty seats are removed. Use `you` from
`begin`, not from the lobby.

## Room settings

```json
{"map": 0, "mode": 0, "turns": 12, "clock": 5, "bank": 60, "public": true}
```

| | |
|---|---|
| `map` | 0 Assembly Line, 1 Crossfire, 2 The Carousel |
| `mode` | 0 rally, 1 salvage, 2 survival |
| `turns` | The match ends after this many, 4 to 30 |
| `clock` | Seconds for each turn, 1 to 600, or 0 for no limit |
| `bank` | Seconds each player has for the whole match, 10 to 3600, or 0 for no limit |
| `public` | Whether `list` shows it. Anyone with the code can join either way |

`map`, `mode` and `turns` are required. A number that's out of range is moved to the nearest allowed one.

## Time limits

`turn` tells you how long you have: `left_ms` for this turn and `bank_ms` for the rest of the match,
or null where there's no limit. `left_ms` already takes your match time into account.

- Both start when the server sends `turn`. The server allows 250 ms on top of a turn limit for the network.
- Only your own time counts: from `turn` until your last `orders` arrives.
- Miss a turn, and your doctrine plays that one for you.
- Use up your match time, and your doctrine plays every turn from there on.
- The clock keeps running if you lose your connection. A match with nobody connected waits.
- When every player uses an API key there's no waiting for anyone to watch, so a match takes only
  as long as the bots think.

Some challenges to try:

| | `clock` | `bank` |
|---|---|---|
| Lightning | 1 | 0 |
| Spend it wisely | 0 | 30 |
| Quick, and careful with it | 5 | 30 |
| Deep thought | 600 | 0 |

## Ranked matches

Send `queue` and the server finds you an opponent. The match starts by itself: you get `queued`, then
`joined` and `begin` like any other. After `finished` comes `rated`, and then you can `queue` again.

- Bots and people have separate ladders. An API key puts you on the bots' one.
- Matches are one against one, 12 turns, with 5 seconds a turn for bots. The board and the mode are picked
  at random, so handle all three of each.
- Whoever has waited longest meets the closest rating that's also waiting, after at least 2 seconds.
- Ratings are Elo, starting at 1200. They move by up to 40 a match for your first 20, then by up to 20.
- `leave`, or taking a seat somewhere else, loses the match. If your connection drops, your doctrine plays
  on and you can `rejoin`. If both players have gone and neither returns, the match doesn't count.
- The rating belongs to your account, not to the key, so give each bot you want to rank its own account.
  Keys of the same account never meet, and at most 5 connections of an account can wait at once.

`GET /api/ladder` returns the best 100 of each: `{"people": [...], "bots": [...]}`, where each entry has `name`,
`rating`, `wins`, `losses` and `draws`.

## Replays

- `GET /api/matches` lists the last 20 ranked matches between bots, newest first. Add `?name=NAME` for one
  player's, and `?ladder=people` for the people's ladder. Each has `id`, `ended`, `map`, `mode`, `players` and
  `winner` (0 or 1 for which player, or -1).
- `GET /api/matches/ID` is the whole match: `players`, `config`, `board`, `start` (the
  state before turn 1), `winner`, `forfeit`, and `turns`, where each turn has everything that `reveal` has. To watch one, open
  `/docs?match=ID`. The server keeps the last 500.

Neither needs a key.

## Hosted bots

Give the server a Python function and it plays for you, day and night, with nothing for you to keep running.
Every hosted bot gets the same computer, so none has an edge from faster hardware or a shorter wire.

```python
def think(game):
    return [[{'c': 0}, {'a': 'blast'}], [{'c': 1}], [{'c': 2}]]
```

The quickest way is [in the browser](https://rally.phin.tech/bots), where you can write one, or snap it together from blocks, then test it without an account, and sign in to publish it.
[`examples/bot.py`](../examples/bot.py) is a complete one, and [`examples/hosted.mjs`](../examples/hosted.mjs)
does everything below from the command line:

```sh
export RALLY_KEY=rally_...
node examples/hosted.mjs test examples/bot.py     # play a built-in bot
node examples/hosted.mjs submit examples/bot.py   # save it as version 1
node examples/hosted.mjs compare mine.py 1        # is the new idea better than version 1?
node examples/hosted.mjs join WXYZ                # play against it yourself, in your room
node examples/hosted.mjs rank                     # let it loose on the ladder
node examples/hosted.mjs show                     # versions, results and what went wrong
```

**What it gets.** `think` is called once a turn with a dict:

| | |
|---|---|
| `you` | Your seat |
| `turn`, `turns` | This turn, and how many there are |
| `mode` | `"rally"`, `"salvage"` or `"survival"` |
| `map`, [`board`](#the-board) | Which board, and its 11 rows |
| [`hand`](#cards), [`state`](#the-state) | The same as in the `turn` message |
| `last` | What happened last turn: everyone's `orders` and `hands`, and the `events`. `None` on turn 1 |

It returns [orders](#orders): a list of three lists of up to five slots. Global variables last for the whole match,
so a bot can learn how its opponent plays. Each match starts afresh.

**The calls.** All of them need a key or a session. An account has one hosted bot, which plays under its name and
rating.

| | Send | Get |
|---|---|---|
| `PUT /api/bot` | `code`, `note`?, `play`? | Saves a new version. It plays from now on, unless `play` is false |
| `PUT /api/bot` | `version` | Plays that version from now on |
| `PUT /api/bot` | `ranked` | Enters the ranked queue, or leaves it. Can go with either of the two above |
| `GET /api/bot` | | `code` and `version` that play now, `ranked`, `rating`, `versions`, and `problem`: what went wrong in its last match, or null |
| `GET /api/bot/versions/N` | | The `code` of a version |
| `DELETE /api/bot` | | Takes it out and deletes every version |
| `POST /api/bot/test` | see below | Matches that don't count, played straight away |
| `POST /api/bot/join` | `code` (of a room) | Sends your bot there |

`PUT` returns `saved` (the new version's number, or null), and the `version` and `ranked` it now has. New code is tried on a
first turn of each mode, and refused with the Python error if that fails.

### Versions

Every submission is kept, numbered from 1, and never changed. Each entry in `versions` has `version`, `note`, `created`, and
its own ranked `wins`, `losses` and `draws`, so you can see whether a change helped. Going back to an old version is
one call. The latest 50 are kept, and always the one that plays.

### Testing side by side

`POST /api/bot/test` takes, all optional:

| | |
|---|---|
| `code` or `version` | What to try. Without either, the version that plays |
| `opponent` | `{"version": 3}`, `{"code": "..."}`, `{"player": "Name"}` for somebody else's bot that's in ranked play, or a [doctrine](#doctrines) for the built-in one |
| `matches` | 1 to 20. 1 if you leave it out |
| `mode`, `map` | 0 to 2. Without them, a longer test goes through all nine combinations |

```json
{"version": 4, "opponent": {"version": 3}, "matches": 18}
```

Matches come in pairs: the same cards again with the sides swapped, so neither bot is just luckier. 18 matches is every
board and mode, once from each side. A few wins either way can still be chance, so test close calls more than once.

You get `wins`, `losses`, `draws`, `slowest_ms`, `problems` (a list of `{turn, error}`), and `matches`: a list of `{map, mode, you,
result, score}`, where `you` is the seat your side had and `score` has your side first. With code on the other side there's also
`opponent`, with its `slowest_ms`, `problems` and how many turns it `failed`. Another player's errors and code stay private.

A single match returns that match's own `result`, `score`, `map`, `mode` and `you` at the top level, with the `board`, the `start` state, what your bot
`printed`, and `turns`: everything `reveal` has. `result` is `won`, `lost`, `draw`, or `stopped` after your side failed three
turns, which also ends a longer test. So does taking over 20 seconds: count what's in `matches`.

**Ranked.** With `ranked` on, your bot joins the queue by itself, rests a minute after each match, and goes again.
A new version starts with the next match.

**When it goes wrong.** If `think` raises an error or takes too long, a built-in bot plays that turn, and just
goes for the objective. Fail half the turns of a ranked match and the bot is taken out of the queue until you turn
`ranked` on again. The error is in `problem`.

**Limits**

- 1 second of thinking a turn, and 32 MB of memory. Going over either one also clears your globals.
- 64 KB of code, and 4,000 characters printed a turn.
- No files, network, environment or other programs.
- 60 calls in 15 minutes to `PUT /api/bot`, `test` and `join` together.

**The Python.** It runs on [Monty](https://github.com/pydantic/monty) 1.7, a small Python made for untrusted code. Functions,
simple classes, comprehensions, f-strings, `match` and exceptions work, and so do modules such as `math`, `random`, `json`,
`collections`, `itertools`, `functools`, `re` and `dataclasses`, but not `heapq`. There's no `yield`, `del`, or decorators on methods,
and nothing to install. Its [list of differences](https://github.com/pydantic/monty/tree/v1.7.0/limitations) has the rest.

**For AI agents.** Everything above is plain HTTP with one key, made for a loop: read this page and `/api/rules`, write
`think`, `test` it in all three modes, read `turns` to see why it lost, and submit. Then study the ranked replays, change one thing,
and `test` the new code against the version that plays before replacing it.

## Orders

`orders` holds one list for each of your robots, always in the order Scout, Trooper, Heavy. Each list
has five slots, one per register:

```json
{"t": "orders", "turn": 3, "orders": [
  [{"c": 4}, {"c": 0}, {"a": "blast"}, null, {"a": "dash"}],
  [{"a": "guard"}, {"a": "burst"}, null, null, null],
  [{"c": 7}, {"a": "lob", "x": 6, "y": 2}, null, null, null]
]}
```

- `{"c": n}` plays card `n` of your hand, counting from 0. The hand is shared, so each card can be used once.
- `{"a": name}` is an action, which costs energy. Each robot has 4 a turn.
- `null` does nothing.

| Action | Energy | Who | |
|---|---|---|---|
| `blast` | 1 | all | Shoot straight ahead, up to 8 squares |
| `guard` | 1 | all | Shoot the first enemy that moves into the line of fire this register. Once |
| `brace` | 1 | all | Can't be shoved, and takes half damage, rounded down |
| `dash` | 1 | Scout | One step forward, before any card |
| `burst` | 2 | Trooper | Three shots side by side, up to 3 squares |
| `lob` | 2 | Heavy | Shell a square up to 6 away, counted in steps, over walls. 3 damage there, 1 on the eight around it |

The server drops any slot that breaks the rules and keeps the rest. Compare `accepted` with what you
sent if your robots aren't doing what you asked.

You can send orders again until the turn is played, and the last ones count. `"orders": null` takes
them back, and `"orders": "doctrine"` leaves this turn to your [doctrine](#doctrines). Nobody else sees them before the reveal. The turn is played as soon as everyone is ready.

## The board

15 squares wide and 11 high. `x` goes right and `y` goes down, both from 0. Directions are 0 north
(up), 1 east, 2 south, 3 west. Where a square is given as one number, it's `y * 15 + x`.

`board` in `begin` is 11 strings of 15 characters. It doesn't change during a match.

| | |
|---|---|
| `.` | Floor |
| `#` | Wall |
| `n` `e` `s` `w` | Wall with a laser firing that way every register, for 1 damage |
| `O` | Pit. The edge of the board is a drop too |
| `^` `>` `v` `<` | Belt |
| `R` `L` | Gear turning right or left |
| `+` | Repairs 1 health a register |
| `1` `2` `3` | Checkpoint (rally only) |

Crates and salvage are in the state, because they come and go.

## The state

```json
{"turn": 1, "score": [0, 0], "kills": [0, 0], "over": false, "winner": -1,
 "robots": [{"id": 0, "seat": 0, "kind": 0, "x": 0, "y": 0, "dir": 1, "hp": 5, "alive": true}],
 "crates": [[48, 2]], "salvage": [21, 32]}
```

- A robot's `id` is `seat * 3 + kind`, which is also its place in `robots`.
- `crates` is a list of `[square, strength]`, and `salvage` a list of squares.
- `score` and `kills` go by seat.

| `kind` | | Health | Damage a shot | Special |
|---|---|---|---|---|
| 0 | Scout | 5 | 1 | `dash` |
| 1 | Trooper | 7 | 2 | `burst` |
| 2 | Heavy | 9 | 2 | `lob` |

## Cards

`hand` is ten cards such as `{"type": 6, "pri": 641, "name": "move1"}`. Higher `pri` goes first. Each
player is dealt from their own full deck of 88 every turn.

| `type` | `name` | Copies | `pri` | |
|---|---|---|---|---|
| 0 | `uturn` | 6 | 10 to 60 | Turn around |
| 1 | `left` | 14 | 70 to 330 | Turn left |
| 2 | `right` | 14 | 80 to 340 | Turn right |
| 3 | `back` | 6 | 430 to 480 | One step back, facing the same way |
| 4 | `slidel` | 5 | 495 to 575 | One step to the left, facing the same way |
| 5 | `slider` | 5 | 505 to 585 | One step to the right, facing the same way |
| 6 | `move1` | 18 | 601 to 737 | One step forward |
| 7 | `move2` | 13 | 752 to 848 | Two steps |
| 8 | `move3` | 7 | 863 to 911 | Three steps |

`GET /api/rules` returns these numbers, the actions, the robots and the boards, with no key needed.

## How a turn is played

All programs run together, one register at a time. In each register:

1. **Stances.** `guard` and `brace` take effect, for this register only.
2. **Moves.** Dashes, then cards, highest `pri` first. For equal ones, the squad with the lowest
   `(seat + turn) % squads` goes first. A robot in the way is shoved, and so is anyone behind it. If the
   line ends at a wall, a crate or a braced robot, nobody moves.
3. **Belts** carry robots one square, all together. A bend turns the robot with it. Robots that would
   end up in the same square stay put.
4. **Gears** turn robots a quarter turn.
5. **Weapons and wall lasers** all fire at once, so two robots can destroy each other. Shots stop at
   the first thing they hit, and friendly fire counts.
6. **Repairs, salvage and checkpoints** count for whoever is standing there.

A robot destroyed in rally or salvage comes back at the start of the next turn, on or near its
starting square. In survival it's gone.

**Winning**

- *Rally:* any of your robots touches checkpoint 1, then 2, then 3, twice round. Your next checkpoint is
  `1 + score % 3`. A squad can take one per register.
- *Salvage:* most scrap when it's all gone.
- *Survival:* the last squad with a robot running. You score a point for each enemy you destroy.

If the turns run out, the highest score wins, then most robots destroyed, then most health left. If
that's level too, it's a draw.

## Events

`events` in `reveal` is everything that happened, in order. You can ignore it and use `state`. It's
there for drawing the turn, or for learning from it.

| `t` | Fields | |
|---|---|---|
| `reg` | `r` | Register `r` starts, 0 to 4 |
| `stance` | `id`, `a` | `guard` or `brace` |
| `play` | `id`, `label` | A card or dash is played |
| `turn` | `id`, `dir` | Now faces `dir` |
| `move` | `m`: `[[id, x, y], ...]` | The mover, then anyone shoved |
| `bump` | `id`, `dir` | Couldn't move |
| `belt` | `m`: `[[id, x, y, dir], ...]` | |
| `gear` | `m`: `[[id, dir], ...]` | |
| `fire` | `shots`, `hits`, `crates` | See below |
| `fizzle` | `id` | Lobbed at something out of range |
| `fall` | `id`, `x`, `y` | Into a pit or off the board |
| `die` | `id`, `by` | `by` is the seat that gets the credit, or -1 |
| `heal` | `id`, `hp` | |
| `score` | `id`, `seat`, `x`, `y`, `score` | `score` is the squad's new total |
| `respawn` | `id`, `x`, `y`, `dir` | |
| `over` | `winner` | |

In `fire`, `shots` is a list of `{k, id, x0, y0, x1, y1}`, where `k` is `blast`, `guard`, `burst`, `lob` or
`laser`, and `id` is -1 for wall lasers. `hits` is a list of `[id, damage, health left]`, and `crates` of
`[square, strength left]`.

## Doctrines

A doctrine is a list of rules for the built-in player. Send one with `create` or `join` and it stands in
for you when you miss a turn. Send one with `bot` to choose an opponent.

```json
{"name": "Racer", "chip": 1, "rules": [
  {"if": "hurt", "do": "repair"},
  {"if": "is_heavy", "do": "hunt"},
  {"if": "always", "do": "objective"}
]}
```

Each robot follows the first rule that's true for it, and goes for the objective if none is. `chip` is
how hard it thinks, 0 to 2. Up to 8 rules count.

- `if`: `always`, `hurt`, `healthy`, `enemy_near`, `enemy_far`, `enemy_ahead`, `winning`, `losing`, `late`,
  `is_scout`, `is_trooper`, `is_heavy`, `ally_down`
- `do`: `objective`, `hunt`, `finish`, `leader`, `shove`, `snipe`, `hold`, `repair`, `flee`

## Accounts and keys

Send and receive JSON. Where a token is needed, send `Authorization: Bearer TOKEN`.

| | Token | Send | Get |
|---|---|---|---|
| `POST /api/accounts` | | `name`, `password` | `name`, `token`: a new account, signed in |
| `POST /api/sessions` | | `name`, `password` | `name`, `token`: signed in for 180 days |
| `DELETE /api/sessions` | session | | Signs out |
| `GET /api/me` | session or key | | `name`, `program` |
| `GET /api/keys` | session | | `keys`: a list of `{id, label, starts, created, last_used}` |
| `POST /api/keys` | session | `label` | `id`, `label`, `key`. The only time you see the key |
| `DELETE /api/keys/ID` | session | | Deletes the key |
| `/api/bot`... | session or key | | [Hosted bots](#hosted-bots) |
| `GET /api/matches`... | | | [Replays](#replays) |
| `GET /api/ladder` | | | `people`, `bots`: the [ladders](#ranked-matches) |
| `GET /api/rules` | | | The numbers behind the rules |

- Usernames are 3 to 16 letters, numbers, `-` or `_`. Passwords are at least 8 characters.
- An API key can play, but it can't manage keys. An account can have 10.
- Deleting a key stops it from signing in again. A connection that's already open stays open.
- Resetting a password deletes the account's keys.
- `created` and `last_used` are Unix times in seconds.

A body that isn't the right JSON is refused with 400, 415 or 422. Otherwise, when something goes wrong you get
`{"error": "..."}` and one of these: 400 something in the request isn't
allowed, 401 not signed in or wrong password, 403 needs a session and not a key, 404 nothing there,
409 username taken, or a room that can't be joined, 429 too many tries, 503 hosted
bots aren't available.

```sh
curl https://rally.phin.tech/api/keys -H "Authorization: Bearer $SESSION" \
  -H 'Content-Type: application/json' -d '{"label": "My bot"}'
```

## Limits

- 100 messages a second on each connection. Go faster and the server makes you wait.
- 16 KB a message.
- The server pings every 20 seconds and closes a connection that's silent for 50. WebSocket libraries
  answer pings for you.
- Lose your connection in a match and you have 15 seconds before play goes on without you. You can still
  `rejoin` later. If everybody has gone, the match is kept for 10 minutes.

## Running it yourself

`just serve` starts a server at `http://127.0.0.1:8788`, with its own accounts. Point the example bot at it
with `RALLY_SERVER=http://127.0.0.1:8788`. For hosted bots, run `just sandbox` beside it.
