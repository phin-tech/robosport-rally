extends SceneTree
## Records whole games for the server's copy of the rules to be checked against.
##   godot --headless --path game -s tests/record.gd -- FILE [GAMES]
## Half the squads are bots. The rest send random orders, some of them nonsense.

func _initialize() -> void:
	var args := OS.get_cmdline_user_args()
	var f := FileAccess.open(args[0], FileAccess.WRITE)
	for g in int(args[1]) if args.size() > 1 else 9:
		f.store_line(JSON.stringify(_game(g)))
	quit()

func _game(g: int) -> Dictionary:
	var rng := Rng.new(g * 31 + 7)
	var seats := 2 + g / 2 % 3
	var s := Sim.create(g % 3, g / 3 % 3, seats, 8 + g % 5)
	var ifs := Doctrine.CONDITIONS.keys()
	var dos := Doctrine.BEHAVIOURS.keys()
	var doctrines := []
	for i in seats:
		var rules := []
		for k in rng.below(6):
			rules.append({"if": ifs[rng.below(ifs.size())], "do": dos[rng.below(dos.size())]})
		doctrines.append({"name": "D", "chip": rng.below(3), "rules": rules})
	var out := {"map": g % 3, "mode": s.mode, "seats": seats, "max_turns": s.max_turns, "doctrines": doctrines,
		"start": s.state(), "turns": []}
	while not s.over:
		var seeds := []
		var hands := []
		var sent := []
		for i in seats:
			seeds.append(1 + rng.below(0x7ffffe))
			hands.append(Cards.deal(seeds[i]))
			sent.append(null if (i + g) % 2 == 0 else _scribble(rng))
		var plan_seed := 1 + rng.below(0x7ffffe)
		var t := s.referee(sent, hands, doctrines, plan_seed)
		t.merge({"seed": plan_seed, "hand_seeds": seeds, "sent": sent})
		out.turns.append(t)
	return out

func _scribble(rng: Rng) -> Array:
	var out := []
	for k in 3:
		var tape := []
		for r in 5:
			match rng.below(10):
				0: tape.append(null)
				1: tape.append({"a": "lob", "x": rng.below(17) - 1, "y": rng.below(13) - 1})
				2: tape.append({"a": ["burst", "dash", "lob", "nuke"][rng.below(4)]})
				3, 4: tape.append({"a": ["blast", "guard", "brace"][rng.below(3)]})
				_: tape.append({"c": rng.below(12) - 1})
		out.append(tape)
	return out
