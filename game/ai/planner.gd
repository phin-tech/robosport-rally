class_name Planner
extends RefCounted
## Turns a doctrine into a program: for each robot, a beam search over the five registers, scoring
## where each one ends up and what it could shoot. Other robots are assumed to stand still, which is
## the same guess a person makes. Deterministic, so online every client plans the same turn for a bot.

const FAR := 99
const ODDS := [100, 75, 55, 40, 30] # how likely a target is still there, by register

var sim: Sim
var seat: int
var hand: Array
var beam: int
var rng: Rng
var _enemy := {} # cell -> robot
var _friend := {} # cell -> true
var _laser := {} # cell -> true
var _claimed := {} # salvage a squadmate is already going for

static func plan(s: Sim, for_seat: int, dealt: Array, doctrine: Dictionary, plan_seed: int) -> Array:
	var p := Planner.new()
	p.sim = s
	p.seat = for_seat
	p.hand = dealt
	var d := Doctrine.clean(doctrine)
	p.beam = Doctrine.CHIPS[d.chip].beam
	p.rng = Rng.new(plan_seed + for_seat * 7919)
	p._look()
	var out := [[null, null, null, null, null], [null, null, null, null, null], [null, null, null, null, null]]
	var used := 0
	var runners := 0
	for k in Sim.SQUAD:
		var r: Dictionary = s.robots[for_seat * Sim.SQUAD + k]
		if not r.alive:
			continue
		var doing := Doctrine.behaviour_for(d, s, r)
		var best := p._search(r, doing, used, runners)
		if doing == "objective":
			runners += 1
		out[k] = best.slots
		used = best.used
		p._friend.erase(r.y * Maps.W + r.x)
		p._friend[best.y * Maps.W + best.x] = true
	return out

func _look() -> void:
	for r in sim.robots:
		if r.alive:
			if r.seat == seat:
				_friend[r.y * Maps.W + r.x] = true
			else:
				_enemy[r.y * Maps.W + r.x] = r
	for i in sim.tiles.size():
		var d := "nesw".find(sim.tiles[i])
		if d >= 0:
			var x := i % Maps.W + Sim.DIRS[d].x as int
			var y := i / Maps.W + Sim.DIRS[d].y as int
			while sim.inside(x, y) and not sim.solid(x, y):
				_laser[y * Maps.W + x] = true
				x += Sim.DIRS[d].x
				y += Sim.DIRS[d].y

## Walking distance from every square to the nearest goal.
func field(goals: Array) -> PackedInt32Array:
	var out := PackedInt32Array()
	out.resize(sim.tiles.size())
	out.fill(FAR)
	var queue := []
	for g in goals:
		out[g] = 0
		queue.append(g)
	var head := 0
	while head < queue.size():
		var i: int = queue[head]
		head += 1
		for d: Vector2i in Sim.DIRS:
			var x := i % Maps.W + d.x
			var y := i / Maps.W + d.y
			if not sim.inside(x, y) or sim.solid(x, y) or sim.tile(x, y) == "O":
				continue
			var j := y * Maps.W + x
			if out[j] == FAR:
				out[j] = out[i] + 1
				queue.append(j)
	return out

func _cells(ch: String) -> Array:
	var out := []
	for i in sim.tiles.size():
		if sim.tiles[i] == ch:
			out.append(i)
	return out

## What a behaviour wants: walking goals in order, how far to stay from them, and its taste for risk.
func _aim(r: Dictionary, doing: String, runners: int) -> Dictionary:
	var aim := {"fields": [], "gap": 0, "pull": 10, "shoot": 6, "shove": 25, "guard": 2, "prize": 0}
	var foes := _enemy.values()
	if doing == "objective" and sim.mode == Sim.Mode.SURVIVAL:
		doing = "hunt"
	if doing == "repair" and (r.hp == Sim.KINDS[r.kind].hp or _cells("+").is_empty()):
		doing = "objective" if sim.mode != Sim.Mode.SURVIVAL else "hunt"
	if foes.is_empty() and doing != "repair":
		doing = "objective"
	match doing:
		"objective":
			aim.prize = 70
			if sim.mode == Sim.Mode.RALLY:
				# The first runner takes the next checkpoint, the second waits at the one after.
				for i in 3:
					aim.fields.append(field(_cells(str(sim.next_checkpoint(seat, runners + i)))))
				if runners > 0:
					aim.prize = 0
			elif sim.mode == Sim.Mode.SALVAGE and not sim.salvage.is_empty():
				var left := sim.salvage.keys()
				var from := field([r.y * Maps.W + r.x])
				var near := -1
				for c in left:
					if not _claimed.has(c) and (near < 0 or from[c] < from[near]):
						near = c
				if near < 0:
					near = left[0]
				_claimed[near] = true
				aim.fields = [field([near]), field(left.filter(func(c): return c != near))]
		"repair":
			aim.fields = [field(_cells("+"))]
			aim.shoot = 3
		"hunt", "finish", "leader", "shove":
			var target: Dictionary = foes[0]
			for q in foes:
				if _prefer(q, target, r, doing):
					target = q
			aim.fields = [field([target.y * Maps.W + target.x])]
			aim.gap = 1 if doing == "shove" else 3
			aim.shoot = 9
			aim.pull = 7
			if doing == "shove":
				aim.shove = 80
		"snipe":
			aim.fields = [field(_enemy.keys())]
			aim.gap = 6
			aim.shoot = 11
			aim.guard = 5
		"hold":
			aim.fields = [field([r.y * Maps.W + r.x])]
			aim.guard = 9
			aim.shoot = 9
		"flee":
			aim.fields = [field(_enemy.keys())]
			aim.gap = 12
			aim.shoot = 3
	return aim

func _prefer(a: Dictionary, b: Dictionary, r: Dictionary, doing: String) -> bool:
	var ka := _rank(a, r, doing)
	var kb := _rank(b, r, doing)
	return ka < kb or (ka == kb and a.id < b.id)

func _rank(q: Dictionary, r: Dictionary, doing: String) -> int:
	var dist: int = absi(q.x - r.x) + absi(q.y - r.y)
	match doing:
		"finish": return q.hp * 3 + dist
		"leader": return dist - sim.score[q.seat] * 100
		"shove": return dist + (0 if _by_a_drop(q) else 5)
	return dist

func _by_a_drop(q: Dictionary) -> bool:
	return Sim.DIRS.any(func(d): return sim.tile(q.x + d.x, q.y + d.y) == "O")

func _search(r: Dictionary, doing: String, used: int, runners: int) -> Dictionary:
	var aim := _aim(r, doing, runners)
	_friend.erase(r.y * Maps.W + r.x)
	var start := {"x": r.x, "y": r.y, "dir": r.dir, "gain": 0, "used": used, "energy": Sim.ENERGY, "slots": [],
		"stage": 0, "value": 0, "order": 0}
	var nodes := [start]
	for reg in Sim.REGISTERS:
		var next := []
		for n in nodes:
			_grow(n, r, reg, aim, next)
		for i in next.size():
			next[i].order = i
			next[i].value = next[i].gain + _worth(next[i], aim) + rng.below(4)
		next.sort_custom(func(a, b): return a.value > b.value or (a.value == b.value and a.order < b.order))
		nodes = []
		var seen := {}
		for n in next:
			var key := [n.x, n.y, n.dir, n.used, n.energy]
			if not seen.has(key):
				seen[key] = true
				nodes.append(n)
				if nodes.size() >= beam:
					break
	return nodes[0]

func _grow(n: Dictionary, r: Dictionary, reg: int, aim: Dictionary, out: Array) -> void:
	_settle(n, r, reg, aim, null, null, out)
	var tried := {}
	for c in hand.size():
		if n.used & (1 << c) or tried.has(hand[c].type):
			continue
		tried[hand[c].type] = true
		_settle(n, r, reg, aim, {"c": c}, Cards.TYPES[hand[c].type], out)
	if n.energy >= 1:
		_settle(n, r, reg, aim, {"a": "blast"}, null, out)
		_settle(n, r, reg, aim, {"a": "guard"}, null, out)
		if r.kind == 0:
			_settle(n, r, reg, aim, {"a": "dash"}, {"move": 1, "side": 0, "turn": 0}, out)
	if n.energy >= 2:
		if r.kind == 1:
			_settle(n, r, reg, aim, {"a": "burst"}, null, out)
		elif r.kind == 2:
			for c in _enemy:
				if absi(c % Maps.W - n.x) + absi(c / Maps.W - n.y) <= Sim.LOB_RANGE:
					_settle(n, r, reg, aim, {"a": "lob", "x": c % Maps.W, "y": c / Maps.W}, null, out)

## Play one slot for a lone robot and add where it ends up. Programs that fall off are dropped.
func _settle(n: Dictionary, r: Dictionary, reg: int, aim: Dictionary, slot, card, out: Array) -> void:
	var x: int = n.x
	var y: int = n.y
	var dir: int = n.dir
	var gain: int = n.gain
	if card != null:
		dir = (dir + card.turn) % 4
		var way: Vector2i = Sim.DIRS[(dir + card.side + (2 if card.move < 0 else 0)) % 4]
		for i in absi(card.move):
			var tx := x + way.x
			var ty := y + way.y
			if sim.solid(tx, ty) or _friend.has(ty * Maps.W + tx):
				gain -= 2
				break
			if sim.tile(tx, ty) == "O":
				return
			if _enemy.has(ty * Maps.W + tx):
				var bx := tx + way.x
				var by := ty + way.y
				if sim.solid(bx, by) or _enemy.has(by * Maps.W + bx):
					break
				gain += (aim.shove if sim.tile(bx, by) == "O" else 1) * ODDS[reg] / 100
			x = tx
			y = ty
	var belt := "^>v<".find(sim.tile(x, y))
	if belt >= 0:
		var tx: int = x + Sim.DIRS[belt].x
		var ty: int = y + Sim.DIRS[belt].y
		if not sim.solid(tx, ty) and not _friend.has(ty * Maps.W + tx) and not _enemy.has(ty * Maps.W + tx):
			if sim.tile(tx, ty) == "O":
				return
			x = tx
			y = ty
			var bend := "^>v<".find(sim.tile(x, y))
			if bend >= 0 and (bend - belt + 4) % 4 in [1, 3]:
				dir = (dir + bend - belt + 4) % 4
	match sim.tile(x, y):
		"R": dir = (dir + 1) % 4
		"L": dir = (dir + 3) % 4
	if _laser.has(y * Maps.W + x):
		gain -= 7
	var energy: int = n.energy
	var used: int = n.used
	if slot != null and slot.has("c"):
		used |= 1 << slot.c
	elif slot != null:
		energy -= Sim.ACTIONS[slot.a].cost
		gain += _shot_value(slot, r, x, y, dir, aim) * ODDS[reg] / 100
	var stage: int = n.stage
	if stage < aim.fields.size() and aim.gap == 0 and aim.fields[stage][y * Maps.W + x] == 0:
		if aim.prize > 0:
			gain += aim.prize - reg * 3
			stage += 1
	out.append({"x": x, "y": y, "dir": dir, "gain": gain, "used": used, "energy": energy,
		"slots": n.slots + [slot], "stage": stage, "value": 0, "order": 0})

func _shot_value(slot: Dictionary, r: Dictionary, x: int, y: int, dir: int, aim: Dictionary) -> int:
	var dmg: int = Sim.KINDS[r.kind].dmg
	match slot.a:
		"blast":
			return _lane(x, y, dir, Sim.SHOT_RANGE, dmg, aim)
		"guard":
			return aim.guard + _lane(x, y, dir, Sim.SHOT_RANGE, dmg, aim) / 3
		"burst":
			var total := 0
			var side: Vector2i = Sim.DIRS[(dir + 1) % 4]
			for lane in [-1, 0, 1]:
				if lane == 0 or not sim.solid(x + side.x * lane, y + side.y * lane):
					total += _lane(x + side.x * lane, y + side.y * lane, dir, Sim.BURST_RANGE, dmg, aim)
			return total
		"lob":
			var total := 0
			for dy in [-1, 0, 1]:
				for dx in [-1, 0, 1]:
					var tx: int = slot.x + dx
					var ty: int = slot.y + dy
					if not sim.inside(tx, ty):
						continue
					var power := 3 if dx == 0 and dy == 0 else 1
					var c := ty * Maps.W + tx
					if _enemy.has(c):
						total += power * aim.shoot + (15 if _enemy[c].hp <= power else 0)
					if _friend.has(c) or (tx == x and ty == y):
						total -= power * 12
			return total
	return 0

func _lane(x: int, y: int, dir: int, reach: int, dmg: int, aim: Dictionary) -> int:
	var d: Vector2i = Sim.DIRS[dir]
	for i in reach:
		x += d.x
		y += d.y
		if not sim.inside(x, y) or sim.solid(x, y):
			return -1
		var c := y * Maps.W + x
		if _friend.has(c):
			return -dmg * 12
		if _enemy.has(c):
			return dmg * aim.shoot + (15 if _enemy[c].hp <= dmg else 0)
	return -1

## How good it is to finish the turn here.
func _worth(n: Dictionary, aim: Dictionary) -> int:
	if n.stage >= aim.fields.size():
		return 0
	var f: PackedInt32Array = aim.fields[n.stage]
	var here := f[n.y * Maps.W + n.x]
	if here == FAR:
		return -400
	var v: int = -absi(here - aim.gap) * aim.pull
	var ahead: Vector2i = Vector2i(n.x, n.y) + Sim.DIRS[n.dir]
	if sim.inside(ahead.x, ahead.y) and f[ahead.y * Maps.W + ahead.x] < here:
		v += aim.pull / 2
	for d: Vector2i in Sim.DIRS: # standing beside a drop invites a shove
		if sim.tile(n.x + d.x, n.y + d.y) == "O":
			v -= 2
	return v
