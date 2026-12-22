class_name Sim
extends RefCounted
## The whole rulebook. resolve() takes everybody's orders and returns what happened, as a list of
## events for the view to act out. Offline this referees the game. Online the server does, with its
## own copy in server/src/sim.rs, and this only draws previews. The two must agree event for event:
## change one, change the other, then run `just test`.

const REGISTERS := 5
const SQUAD := 3
const ENERGY := 4
const LAPS := 2
const DIRS := [Vector2i(0, -1), Vector2i(1, 0), Vector2i(0, 1), Vector2i(-1, 0)]
const SHOT_RANGE := 8
const BURST_RANGE := 3
const LOB_RANGE := 6

enum Mode { RALLY, SALVAGE, SURVIVAL }
const MODES := [
	{"name": "Rally", "blurb": "Touch checkpoints 1, 2, 3 in order with any robot. Two laps wins."},
	{"name": "Salvage", "blurb": "Pick up the scrap. Most when it runs out, or when time is up, wins."},
	{"name": "Survival", "blurb": "No rebuilds. The last squad running wins, or the most robots destroyed when time is up."},
]
const KINDS := [
	{"name": "Scout", "hp": 5, "dmg": 1, "special": "dash"},
	{"name": "Trooper", "hp": 7, "dmg": 2, "special": "burst"},
	{"name": "Heavy", "hp": 9, "dmg": 2, "special": "lob"},
]
const ACTIONS := {
	"blast": {"label": "Blast", "cost": 1, "help": "Shoot straight ahead after everyone has moved."},
	"guard": {"label": "Guard", "cost": 1, "help": "Shoot the first enemy that moves into your line, before the firing step."},
	"brace": {"label": "Brace", "cost": 1, "help": "Can't be pushed, and takes half damage, this register."},
	"dash": {"label": "Dash", "cost": 1, "help": "Move 1 ahead before any card moves. No card needed."},
	"burst": {"label": "Burst", "cost": 2, "help": "Hit three lanes, 3 squares ahead. Friends too."},
	"lob": {"label": "Lob", "cost": 2, "help": "Drop a shell on a square up to 6 away, over walls. 3 damage, 1 to its neighbours."},
}

var mode := 0
var turn := 1
var max_turns := 12
var seats := 2
var tiles: PackedStringArray = []
var crates := {} # cell index -> hits left
var salvage := {} # cell index -> true
var robots := [] # {id, seat, kind, x, y, dir, hp, alive, energy}
var score := []
var kills := []
var over := false
var winner := -1 # -1 is a draw, once over

var events := []
var _braced := {}
var _guards := {}
var _blame := {} # robot id -> seat that last hurt or shoved it

static func create(map: int, game_mode: int, seat_count: int, turns: int) -> Sim:
	var s := Sim.new()
	s.mode = game_mode
	s.seats = seat_count
	s.max_turns = turns
	var spawns := [[], [], [], []]
	for row: String in Maps.rows(map):
		for c in row:
			var i := s.tiles.size()
			if c in "ABCD":
				spawns["ABCD".find(c)].append(i)
				c = "."
			elif c == "x":
				s.crates[i] = 2
				c = "."
			elif c == "$":
				if game_mode == Mode.SALVAGE:
					s.salvage[i] = true
				c = "."
			elif c in "123" and game_mode != Mode.RALLY:
				c = "."
			s.tiles.append(c)
	for seat in seat_count:
		s.score.append(0)
		s.kills.append(0)
		for k in SQUAD:
			var i: int = spawns[seat][k]
			s.robots.append({"id": seat * SQUAD + k, "seat": seat, "kind": k, "x": i % Maps.W, "y": i / Maps.W,
				"dir": s.home_dir(seat), "hp": KINDS[k].hp, "alive": true, "energy": ENERGY, "home": i})
	return s

func home_dir(seat: int) -> int:
	return [1, 3, 3, 1][seat]

func clone() -> Sim:
	var s := Sim.new()
	s.mode = mode
	s.turn = turn
	s.max_turns = max_turns
	s.seats = seats
	s.tiles = tiles
	s.crates = crates.duplicate()
	s.salvage = salvage.duplicate()
	s.robots = robots.duplicate(true)
	s.score = score.duplicate()
	s.kills = kills.duplicate()
	s.over = over
	s.winner = winner
	return s

## Everything needed to show the game as it stands, in the form the server sends it.
func state() -> Dictionary:
	var bots := []
	for r in robots:
		bots.append({"id": r.id, "seat": r.seat, "kind": r.kind, "x": r.x, "y": r.y, "dir": r.dir, "hp": r.hp, "alive": r.alive})
	var boxes := []
	for i in tiles.size():
		if crates.has(i):
			boxes.append([i, crates[i]])
	return {"turn": turn, "score": score.duplicate(), "kills": kills.duplicate(), "over": over, "winner": winner,
		"robots": bots, "crates": boxes, "salvage": salvage.keys()}

func load_state(d: Dictionary) -> void:
	turn = d.turn
	score = d.score.duplicate()
	kills = d.kills.duplicate()
	over = d.over
	winner = d.winner
	for r in d.robots:
		robots[r.id].merge(r, true)
	crates = {}
	for c in d.crates:
		crates[c[0]] = c[1]
	salvage = {}
	for i in d.salvage:
		salvage[i] = true

## Fill in for bots (null orders), play the turn, and report it the way the server does.
func referee(sent: Array, hands: Array, doctrines: Array, plan_seed: int) -> Dictionary:
	var orders := []
	for seat in seats:
		var o = sent[seat]
		if o == null:
			o = Planner.plan(self, seat, hands[seat], doctrines[seat], plan_seed)
		orders.append(clean_orders(o, hands[seat], seat))
	var at := turn
	var happened := resolve(orders, hands)
	return {"turn": at, "orders": orders, "hands": hands, "events": happened, "state": state()}

# --- Looking at the board ---

func inside(x: int, y: int) -> bool:
	return x >= 0 and y >= 0 and x < Maps.W and y < Maps.H

func tile(x: int, y: int) -> String:
	return tiles[y * Maps.W + x] if inside(x, y) else "O" # the edge of the board is a drop

func solid(x: int, y: int) -> bool:
	return inside(x, y) and (tile(x, y) in "#ewns" or crates.has(y * Maps.W + x))

func robot_at(x: int, y: int) -> int:
	for r in robots:
		if r.alive and r.x == x and r.y == y:
			return r.id
	return -1

func checkpoint_goal() -> int:
	return 3 * LAPS

## The next checkpoint number for a seat, `ahead` checkpoints on.
func next_checkpoint(seat: int, ahead := 0) -> int:
	return (score[seat] + ahead) % 3 + 1

## Follow a shot from the square after (x, y).
func trace(x: int, y: int, dir: int, reach: int) -> Dictionary:
	var d: Vector2i = DIRS[dir]
	for i in reach:
		x += d.x
		y += d.y
		if not inside(x, y):
			return {"x": x, "y": y, "id": -1, "crate": -1}
		if solid(x, y):
			var c := y * Maps.W + x
			return {"x": x, "y": y, "id": -1, "crate": c if crates.has(c) else -1}
		var id := robot_at(x, y)
		if id >= 0:
			return {"x": x, "y": y, "id": id, "crate": -1}
	return {"x": x, "y": y, "id": -1, "crate": -1}

static func cost_of(slot) -> int:
	if slot is Dictionary and slot.has("a") and ACTIONS.has(slot.a):
		return ACTIONS[slot.a].cost
	return 0

## Drop anything illegal from one squad's orders. Orders arrive from other people's machines.
func clean_orders(orders, hand: Array, seat: int) -> Array:
	var out := []
	var used := {}
	for k in SQUAD:
		var tape := []
		var energy := ENERGY
		var src = orders[k] if orders is Array and orders.size() > k else []
		for i in REGISTERS:
			var slot = src[i] if src is Array and src.size() > i else null
			var keep = null
			if slot is Dictionary and slot.has("c") and (slot.c is int or slot.c is float):
				var c := int(slot.c)
				if c >= 0 and c < hand.size() and not used.has(c):
					used[c] = true
					keep = {"c": c}
			elif slot is Dictionary and slot.get("a") is String and ACTIONS.has(slot.a):
				var a: String = slot.a
				var allowed: bool = a in ["blast", "guard", "brace"] or KINDS[k].special == a
				if allowed and energy >= ACTIONS[a].cost:
					keep = {"a": a}
					if a == "lob":
						if (slot.get("x") is int or slot.get("x") is float) and (slot.get("y") is int or slot.get("y") is float) \
								and inside(int(slot.x), int(slot.y)):
							keep.x = int(slot.x)
							keep.y = int(slot.y)
						else:
							keep = null
					if keep != null:
						energy -= ACTIONS[a].cost
			tape.append(keep)
		out.append(tape)
	return out

# --- Playing a turn ---

## orders[seat][robot][register], hands[seat] as dealt. Moves the game on one turn.
func resolve(orders: Array, hands: Array) -> Array:
	events = []
	_blame = {}
	var clean := []
	for seat in seats:
		clean.append(clean_orders(orders[seat], hands[seat], seat))
	for reg in REGISTERS:
		_register(reg, clean, hands)
		if over:
			break
	if not over:
		_end_turn()
	return events

func _register(reg: int, orders: Array, hands: Array) -> void:
	events.append({"t": "reg", "r": reg})
	_braced = {}
	_guards = {}
	var movers := []
	var shooters := []
	for r in robots:
		if not r.alive:
			continue
		var slot = orders[r.seat][r.kind][reg]
		if slot == null:
			continue
		if slot.has("c"):
			var card: Dictionary = hands[r.seat][slot.c]
			movers.append({"id": r.id, "pri": card.pri, "card": card.type, "tie": (r.seat + turn) % seats})
		else:
			match slot.a:
				"dash":
					movers.append({"id": r.id, "pri": 2000, "card": -1, "tie": (r.seat + turn) % seats})
				"brace":
					_braced[r.id] = true
					events.append({"t": "stance", "id": r.id, "a": "brace"})
				"guard":
					_guards[r.id] = true
					events.append({"t": "stance", "id": r.id, "a": "guard"})
				_:
					shooters.append({"id": r.id, "slot": slot})
	movers.sort_custom(func(a, b):
		if a.pri != b.pri:
			return a.pri > b.pri
		if a.tie != b.tie:
			return a.tie < b.tie
		return a.id < b.id)
	for m in movers:
		_play_move(m)
	_belts()
	_gears()
	_fire(shooters)
	_touch()
	_check_over()

func _play_move(m: Dictionary) -> void:
	var r: Dictionary = robots[m.id]
	if not r.alive:
		return
	events.append({"t": "play", "id": r.id, "label": "Dash" if m.card < 0 else Cards.TYPES[m.card].label})
	if m.card < 0:
		_step(r, r.dir)
		return
	var c: Dictionary = Cards.TYPES[m.card]
	if c.turn != 0:
		r.dir = (r.dir + c.turn) % 4
		events.append({"t": "turn", "id": r.id, "dir": r.dir})
	var dir: int = (r.dir + c.side + (2 if c.move < 0 else 0)) % 4
	for i in absi(c.move):
		if not r.alive or not _step(r, dir):
			break

## One square, shoving whoever is in the way. False if nothing could move.
func _step(r: Dictionary, dir: int) -> bool:
	var d: Vector2i = DIRS[dir]
	var line := [r]
	var x: int = r.x + d.x
	var y: int = r.y + d.y
	while true:
		if solid(x, y):
			events.append({"t": "bump", "id": r.id, "dir": dir})
			return false
		var other := robot_at(x, y)
		if other < 0:
			break
		if _braced.has(other):
			events.append({"t": "bump", "id": r.id, "dir": dir})
			return false
		line.append(robots[other])
		x += d.x
		y += d.y
	var moves := []
	for q in line:
		q.x += d.x
		q.y += d.y
		if q.id != r.id and q.seat != r.seat:
			_blame[q.id] = r.seat
		moves.append([q.id, q.x, q.y])
	events.append({"t": "move", "m": moves})
	_falls(line)
	_overwatch(line)
	return true

func _falls(who: Array) -> void:
	for q in who:
		if q.alive and tile(q.x, q.y) == "O":
			events.append({"t": "fall", "id": q.id, "x": q.x, "y": q.y})
			_destroy(q)

func _destroy(q: Dictionary) -> void:
	q.alive = false
	q.hp = 0
	_guards.erase(q.id)
	var by: int = _blame.get(q.id, -1)
	if by >= 0 and by != q.seat:
		kills[by] += 1
		if mode == Mode.SURVIVAL:
			score[by] += 1
	events.append({"t": "die", "id": q.id, "by": by})

func _overwatch(moved: Array) -> void:
	for g in robots:
		if not _guards.has(g.id) or not g.alive:
			continue
		var hit := trace(g.x, g.y, g.dir, SHOT_RANGE)
		if hit.id < 0 or robots[hit.id].seat == g.seat:
			continue
		if not moved.any(func(q): return q.id == hit.id):
			continue
		_guards.erase(g.id)
		var hurt := {}
		_add_hurt(hurt, hit.id, KINDS[g.kind].dmg, g.seat)
		_apply([_shot("guard", g.id, g.x, g.y, hit.x, hit.y)], hurt, {})

func _belts() -> void:
	var want := {} # id -> [x, y]
	for r in robots:
		if r.alive:
			var b := "^>v<".find(tile(r.x, r.y))
			if b >= 0:
				want[r.id] = [r.x + DIRS[b].x, r.y + DIRS[b].y]
	# Take out anyone who is blocked, until what is left can all move together.
	var changed := true
	while changed:
		changed = false
		for id in want.keys():
			var to: Array = want[id]
			var other := robot_at(to[0], to[1])
			var blocked: bool = solid(to[0], to[1]) or (other >= 0 and not want.has(other))
			if other >= 0 and want.has(other) and want[other][0] == robots[id].x and want[other][1] == robots[id].y:
				blocked = true
			var clash := []
			for id2 in want:
				if id2 != id and want[id2][0] == to[0] and want[id2][1] == to[1]:
					clash.append(id2)
			if blocked or not clash.is_empty():
				want.erase(id)
				for id2 in clash:
					want.erase(id2)
				changed = true
				break
	if want.is_empty():
		return
	var moves := []
	var moved := []
	for id in want:
		var r: Dictionary = robots[id]
		var from := "^>v<".find(tile(r.x, r.y))
		r.x = want[id][0]
		r.y = want[id][1]
		var to := "^>v<".find(tile(r.x, r.y))
		if to >= 0 and (to - from + 4) % 4 in [1, 3]: # a bend in the belt turns its passengers
			r.dir = (r.dir + to - from + 4) % 4
		moves.append([id, r.x, r.y, r.dir])
		moved.append(r)
	events.append({"t": "belt", "m": moves})
	_falls(moved)
	_overwatch(moved)

func _gears() -> void:
	var turns := []
	for r in robots:
		if r.alive and tile(r.x, r.y) in "RL":
			r.dir = (r.dir + (1 if tile(r.x, r.y) == "R" else 3)) % 4
			turns.append([r.id, r.dir])
	if not turns.is_empty():
		events.append({"t": "gear", "m": turns})

func _shot(kind: String, id: int, x0: int, y0: int, x1: int, y1: int) -> Dictionary:
	return {"k": kind, "id": id, "x0": x0, "y0": y0, "x1": x1, "y1": y1}

func _add_hurt(hurt: Dictionary, id: int, dmg: int, seat: int) -> void:
	if not hurt.has(id):
		hurt[id] = {"dmg": 0, "by": seat}
	hurt[id].dmg += dmg
	if seat >= 0 and seat != robots[id].seat:
		hurt[id].by = seat

## All shots land together, so two robots can destroy each other.
func _fire(shooters: Array) -> void:
	var shots := []
	var hurt := {}
	var broke := {}
	for s in shooters:
		var r: Dictionary = robots[s.id]
		if not r.alive:
			continue
		var dmg: int = KINDS[r.kind].dmg
		match s.slot.a:
			"blast":
				var hit := trace(r.x, r.y, r.dir, SHOT_RANGE)
				shots.append(_shot("blast", r.id, r.x, r.y, hit.x, hit.y))
				_land(hit, dmg, r.seat, hurt, broke)
			"burst":
				var side: Vector2i = DIRS[(r.dir + 1) % 4]
				for lane in [-1, 0, 1]:
					var sx: int = r.x + side.x * lane
					var sy: int = r.y + side.y * lane
					if lane != 0 and solid(sx, sy):
						continue
					var hit := trace(sx, sy, r.dir, BURST_RANGE)
					shots.append(_shot("burst", r.id, sx, sy, hit.x, hit.y))
					_land(hit, dmg, r.seat, hurt, broke)
			"lob":
				var x: int = s.slot.x
				var y: int = s.slot.y
				if absi(x - r.x) + absi(y - r.y) > LOB_RANGE:
					events.append({"t": "fizzle", "id": r.id})
					continue
				shots.append(_shot("lob", r.id, r.x, r.y, x, y))
				for dy in [-1, 0, 1]:
					for dx in [-1, 0, 1]:
						var c: int = (y + dy) * Maps.W + x + dx
						var id := robot_at(x + dx, y + dy)
						var power := 3 if dx == 0 and dy == 0 else 1
						if inside(x + dx, y + dy) and crates.has(c):
							broke[c] = broke.get(c, 0) + power
						if id >= 0:
							_add_hurt(hurt, id, power, r.seat)
	for i in tiles.size():
		var d := "nesw".find(tiles[i])
		if d >= 0:
			var x := i % Maps.W
			var y := i / Maps.W
			var hit := trace(x, y, d, Maps.W)
			shots.append(_shot("laser", -1, x, y, hit.x, hit.y))
			if hit.id >= 0:
				_add_hurt(hurt, hit.id, 1, -1)
	_apply(shots, hurt, broke)

func _land(hit: Dictionary, dmg: int, seat: int, hurt: Dictionary, broke: Dictionary) -> void:
	if hit.id >= 0:
		_add_hurt(hurt, hit.id, dmg, seat)
	elif hit.crate >= 0:
		broke[hit.crate] = broke.get(hit.crate, 0) + 1

func _apply(shots: Array, hurt: Dictionary, broke: Dictionary) -> void:
	if shots.is_empty():
		return
	var hits := []
	var dead := []
	for id in hurt:
		var q: Dictionary = robots[id]
		var dmg: int = hurt[id].dmg
		if _braced.has(id):
			dmg = dmg / 2
		if hurt[id].by >= 0 and hurt[id].by != q.seat:
			_blame[id] = hurt[id].by
		q.hp = maxi(0, q.hp - dmg)
		hits.append([id, dmg, q.hp])
		if q.hp == 0:
			dead.append(q)
	var smashed := []
	for c in broke:
		crates[c] -= broke[c]
		smashed.append([c, maxi(0, crates[c])])
		if crates[c] <= 0:
			crates.erase(c)
	events.append({"t": "fire", "shots": shots, "hits": hits, "crates": smashed})
	for q in dead:
		_destroy(q)

## Whatever a robot is standing on when the smoke clears.
func _touch() -> void:
	for r in robots:
		if not r.alive:
			continue
		var i: int = r.y * Maps.W + r.x
		var c := tiles[i]
		if c == "+" and r.hp < KINDS[r.kind].hp:
			r.hp += 1
			events.append({"t": "heal", "id": r.id, "hp": r.hp})
		if salvage.has(i):
			salvage.erase(i)
			score[r.seat] += 1
			events.append({"t": "score", "id": r.id, "seat": r.seat, "x": r.x, "y": r.y, "score": score[r.seat]})
	if mode == Mode.RALLY:
		for seat in seats: # one checkpoint per squad per register
			for r in robots:
				if r.alive and r.seat == seat and tile(r.x, r.y) == str(next_checkpoint(seat)):
					score[seat] += 1
					events.append({"t": "score", "id": r.id, "seat": seat, "x": r.x, "y": r.y, "score": score[seat]})
					break

func _check_over() -> void:
	match mode:
		Mode.RALLY:
			if score.max() >= checkpoint_goal():
				_finish()
		Mode.SALVAGE:
			if salvage.is_empty():
				_finish()
		Mode.SURVIVAL:
			var alive := {}
			for r in robots:
				if r.alive:
					alive[r.seat] = true
			if alive.size() <= 1:
				over = true
				winner = alive.keys()[0] if alive.size() == 1 else -1
				events.append({"t": "over", "winner": winner})

func _finish() -> void:
	over = true
	# Score, then robots destroyed, then health left. Still level is a draw.
	var best := -1
	winner = -1
	for seat in seats:
		var hp := 0
		for r in robots:
			if r.seat == seat:
				hp += r.hp
		var rank: int = score[seat] * 10000 + kills[seat] * 100 + hp
		if rank > best:
			best = rank
			winner = seat
		elif rank == best:
			winner = -1
	events.append({"t": "over", "winner": winner})

func _end_turn() -> void:
	if turn >= max_turns:
		_finish()
		return
	turn += 1
	if mode == Mode.SURVIVAL:
		return
	for r in robots:
		if not r.alive:
			var i := _free_near(r.home)
			r.x = i % Maps.W
			r.y = i / Maps.W
			r.dir = home_dir(r.seat)
			r.hp = KINDS[r.kind].hp
			r.alive = true
			events.append({"t": "respawn", "id": r.id, "x": r.x, "y": r.y, "dir": r.dir})

func _free_near(home: int) -> int:
	var best := home
	var best_d := 999
	for i in tiles.size():
		var x := i % Maps.W
		var y := i / Maps.W
		if tiles[i] == "." and not crates.has(i) and robot_at(x, y) < 0:
			var d := absi(x - home % Maps.W) + absi(y - home / Maps.W)
			if d < best_d:
				best_d = d
				best = i
	return best
