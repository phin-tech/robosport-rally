extends SceneTree
## godot --headless --path game -s tests/test_sim.gd

var failed := 0
var checks := 0

func check(ok: bool, what: String) -> void:
	checks += 1
	if not ok:
		failed += 1
		print("FAIL: ", what)

## Two people at one machine, each with 10 seconds a turn and 15 for the match.
func clocks() -> void:
	var s := Session.Local.new({"map": 0, "mode": 0, "turns": 12, "clock": 10, "bank": 15},
		range(2).map(func(i): return {"name": str(i), "bot": false, "doctrine": {}}))
	var asked := []
	var played := []
	s.turn_opened.connect(func(_t, hands, _l): asked.append(hands.keys()))
	s.revealed.connect(func(d): played.append(d.turn))
	s.start()
	check(s.time_left(0) == -1.0, "no clock until they see their cards")
	s.start_clock(0)
	s._opened[0] -= 9000
	check(absf(s.time_left(0) - 1) < 0.1, "the turn runs out first")
	s.submit(0, 1, [[], [], []])
	s.start_clock(1)
	check(s.time_left(1) > 9.9 and played.is_empty(), "each has their own clock")
	s.submit(1, 1, [[], [], []])
	s.done(1)
	s.start_clock(0)
	check(absf(s.time_left(0) - 6) < 0.1, "then the match")
	s._opened[0] -= 7000
	s.submit(0, 2, [[], [], []])
	s.start_clock(1)
	s.submit(1, 2, [[], [], []])
	s.done(2)
	check(asked == [[0, 1], [0, 1], [1]] and played == [1, 2] and s.seats[0].out_of_time, "out of time, the autopilot plays")
	s.start_clock(1)
	s.submit(1, 3, [[], [], []])
	check(played == [1, 2, 3], "and nobody waits for them")

func _initialize() -> void:
	_run()
	clocks()
	print("%d checks, %d failed" % [checks, failed])
	quit(1 if failed else 0)

## An empty floor with robots where the test wants them. Others wait out of the way.
func arena(mode := Sim.Mode.SURVIVAL) -> Sim:
	var s := Sim.create(0, mode, 2, 12)
	for i in s.tiles.size():
		s.tiles[i] = "."
	s.crates = {}
	for r in s.robots:
		r.x = r.id
		r.y = 10
		r.dir = 0
	return s

func put(s: Sim, id: int, x: int, y: int, dir: int) -> void:
	s.robots[id].x = x
	s.robots[id].y = y
	s.robots[id].dir = dir

func at(s: Sim, id: int) -> Array:
	return [s.robots[id].x, s.robots[id].y]

func card(key: String, pri := 500) -> Dictionary:
	for i in Cards.TYPES.size():
		if Cards.TYPES[i].key == key:
			return {"type": i, "pri": pri}
	return {}

## prog: {robot id: [slot...]} where a slot is a card key or an action dictionary.
func play(s: Sim, prog: Dictionary, pris := {}) -> Array:
	var orders := []
	var hands := []
	for seat in s.seats:
		orders.append([[], [], []])
		hands.append([])
	for id in prog:
		var seat: int = s.robots[id].seat
		for slot in prog[id]:
			if slot is String:
				hands[seat].append(card(slot, pris.get(id, 500)))
				slot = {"c": hands[seat].size() - 1}
			orders[seat][id % 3].append(slot)
	return s.resolve(orders, hands)

func _run() -> void:
	# Maps: every start can reach everything worth reaching.
	for m in Maps.LIST.size():
		var rows := Maps.rows(m)
		check(rows.size() == Maps.H, "map height %d" % m)
		for row in rows:
			check(row.length() == Maps.W, "map %d row '%s'" % [m, row])
		for y in Maps.H:
			for x in Maps.W:
				var c: String = rows[y][x]
				check(Maps.FLIP.get(c, c) == rows[Maps.H - 1 - y][Maps.W - 1 - x], "map %d symmetric at %d,%d" % [m, x, y])
		for mode in 3:
			var s := Sim.create(m, mode, 4, 12)
			check(s.robots.size() == 12, "spawns")
			var p := Planner.new()
			p.sim = s
			for r in s.robots:
				var f := p.field([r.home])
				for i in s.tiles.size():
					if s.tiles[i] in "123+" or s.salvage.has(i):
						check(f[i] < Planner.FAR, "map %d: %d reachable from %d" % [m, i, r.home])

	var s := arena()
	put(s, 0, 5, 5, 1)
	play(s, {0: ["move2", "right", "back", "slidel"]})
	check(at(s, 0) == [8, 4], "move, turn, back, slide: %s" % [at(s, 0)])
	check(s.robots[0].dir == 2, "turned to face south")

	s = arena()
	put(s, 0, 5, 5, 1); put(s, 3, 6, 5, 0); put(s, 4, 7, 5, 0)
	play(s, {0: ["move1"]})
	check([at(s, 0), at(s, 3), at(s, 4)] == [[6, 5], [7, 5], [8, 5]], "pushes a line")

	s = arena()
	put(s, 0, 5, 5, 1); put(s, 3, 6, 5, 0)
	play(s, {0: ["move1"], 3: [{"a": "brace"}]})
	check(at(s, 0) == [5, 5] and at(s, 3) == [6, 5], "a braced robot doesn't move")

	s = arena()
	s.tiles[5 * 15 + 7] = "O"
	put(s, 0, 5, 5, 1); put(s, 3, 6, 5, 0)
	play(s, {0: ["move1"]})
	check(not s.robots[3].alive and s.kills[0] == 1 and s.score[0] == 1, "shoved into a pit, credited")

	s = arena()
	put(s, 0, 0, 5, 3)
	play(s, {0: ["move1"]})
	check(not s.robots[0].alive and s.kills == [0, 0], "walks off the edge, nobody credited")

	s = arena()
	put(s, 0, 5, 5, 1); put(s, 3, 7, 5, 3)
	play(s, {0: ["move1"], 3: ["move1"]}, {0: 600, 3: 700})
	# The other way round, robot 3 would do the shoving and they'd end on 5 and 6.
	check(at(s, 0) == [6, 5] and at(s, 3) == [7, 5], "higher priority first: %s %s" % [at(s, 0), at(s, 3)])

	s = arena()
	put(s, 1, 5, 5, 1); put(s, 4, 9, 5, 3)
	s.robots[1].hp = 2; s.robots[4].hp = 2
	play(s, {1: [{"a": "blast"}], 4: [{"a": "blast"}]})
	check(not s.robots[1].alive and not s.robots[4].alive, "shots land together")

	s = arena()
	put(s, 1, 5, 5, 1); put(s, 3, 9, 4, 2)
	play(s, {1: [{"a": "guard"}], 3: ["move3"]})
	check(s.robots[3].hp == 3, "guard shoots a robot crossing its line")

	s = arena()
	put(s, 2, 5, 5, 1); put(s, 3, 8, 6, 0); put(s, 4, 9, 6, 0)
	s.tiles[5 * 15 + 6] = "#"
	play(s, {2: [{"a": "lob", "x": 8, "y": 6}]})
	check(s.robots[3].hp == 2 and s.robots[4].hp == 6, "lob goes over walls and splashes")

	s = arena()
	put(s, 0, 5, 5, 0)
	play(s, {0: [{"a": "dash"}, {"a": "dash"}, {"a": "dash"}, {"a": "dash"}, {"a": "dash"}]})
	check(at(s, 0) == [5, 1], "energy limits actions")
	check(s.clean_orders([[{"a": "lob", "x": 1, "y": 1}, {"c": 0}, {"c": 0}, {"c": 99}, "junk"]], [card("move1")], 0)[0]
		== [null, {"c": 0}, null, null, null], "illegal orders are dropped")
	check(s.clean_orders("junk", [], 0).size() == 3, "junk orders become empty ones")

	s = arena()
	for i in 4:
		s.tiles[5 * 15 + 4 + i] = ">"
	put(s, 0, 4, 5, 0); put(s, 3, 5, 5, 0)
	play(s, {})
	check(at(s, 0)[0] == 7 and at(s, 3)[0] == 8, "belts carry robots nose to tail: %s %s" % [at(s, 0), at(s, 3)])

	s = arena()
	s.tiles[5 * 15 + 4] = ">"; s.tiles[5 * 15 + 6] = "<"
	put(s, 0, 4, 5, 0); put(s, 3, 6, 5, 0)
	play(s, {})
	check(at(s, 0) == [4, 5] and at(s, 3) == [6, 5], "belts don't stack two robots on a square")

	s = arena(Sim.Mode.RALLY)
	s.tiles[5 * 15 + 5] = "1"; s.tiles[5 * 15 + 6] = "2"
	put(s, 0, 4, 5, 1)
	play(s, {0: ["move1", "move1"]})
	check(s.score[0] == 2, "checkpoints in order")

	# Whole games: they finish, nobody shares a square, and a replay matches.
	var t0 := Time.get_ticks_msec()
	var plans := 0
	var slowest := 0
	var games := 12
	var tally := {}
	var lineups := [Doctrine.presets()]
	for g in games:
		var mode := g % 3
		var seats := 2 + (g / 3) % 3
		var a := Sim.create((g / 3) % 3, mode, seats, 12)
		var b := a.clone()
		while not a.over:
			var hands := []
			var orders := []
			for seat in seats:
				hands.append(Cards.deal(g * 1000 + a.turn * 10 + seat))
				var t := Time.get_ticks_msec()
				orders.append(Planner.plan(a, seat, hands[seat], lineups[0][(seat + g) % 4], g * 77 + a.turn))
				slowest = maxi(slowest, Time.get_ticks_msec() - t)
				plans += 1
				check(a.clean_orders(orders[seat], hands[seat], seat) == orders[seat], "bot orders are legal")
			a.resolve(orders, hands)
			b.resolve(JSON.parse_string(JSON.stringify(orders)), hands)
			check(a.state() == b.state(), "same result after JSON")
			var c := Sim.create((g / 3) % 3, mode, seats, 12)
			c.load_state(Net.whole(JSON.parse_string(JSON.stringify(a.state()))))
			check(c.state() == a.state(), "a state survives being sent")
			var where := {}
			for r in a.robots:
				if r.alive:
					check(not where.has([r.x, r.y]) and not a.solid(r.x, r.y), "one robot to a square")
					where[[r.x, r.y]] = true
		print("game %d %s on %s, %d squads: turn %d, score %s, destroyed %s, winner %d" % [g, Sim.MODES[mode].name,
			Maps.LIST[(g / 3) % 3].name, seats, a.turn, a.score, a.kills, a.winner])
	print("%d plans, slowest %d ms, %d ms in all" % [plans, slowest, Time.get_ticks_msec() - t0])
