extends SceneTree
## Two clients play a whole match through a running server, one of them dropping out and returning.
##   godot --headless --path game -s tests/test_online.gd -- --server=ws://127.0.0.1:8788/ws

class Client extends Node:
	var net := Net.new()
	var who: String
	var sim: Sim
	var seats := []
	var you := 0
	var prints := {} # turn -> fingerprint
	var over := false
	var desync := false
	var errors := []
	var room := {}
	var drop_on := -1
	var returned := false

	func _ready() -> void:
		add_child(net)
		net.message.connect(_on)

	func work(d: Dictionary) -> void:
		var hands := []
		var orders := []
		for i in sim.seats:
			hands.append(Cards.deal(int(d.hand_seeds[i])))
			var o = d.orders[i]
			if o == null:
				var doc = seats[i].doctrine
				o = Planner.plan(sim, i, hands[i], doc if doc is Dictionary else {}, int(d.seed))
			orders.append(o)
		sim.resolve(orders, hands)
		prints[int(d.turn)] = sim.fingerprint()

	func _on(m: Dictionary) -> void:
		match m.t:
			"room":
				room = m
			"error":
				errors.append(m.msg)
			"begin":
				returned = not m.history.is_empty()
				you = int(m.you)
				seats = m.seats
				sim = Sim.create(int(m.config.map), int(m.config.mode), seats.size(), int(m.config.turns))
				for h in m.history:
					work(h)
				if returned:
					net.send({"t": "done", "turn": m.history[-1].turn, "hash": sim.fingerprint(), "over": sim.over, "winner": sim.winner})
			"turn":
				if int(m.turn) == drop_on:
					drop_on = -1
					net._ws.close()
					return
				var o := Planner.plan(sim, you, Cards.deal(int(m.hand_seed)), Doctrine.presets()[you], 5)
				net.send({"t": "orders", "turn": m.turn, "orders": o})
			"reveal":
				work(m)
				net.send({"t": "done", "turn": m.turn, "hash": sim.fingerprint(), "over": sim.over, "winner": sim.winner})
			"desync":
				desync = true
			"finished":
				over = true

func _initialize() -> void:
	Settings.path = "user://test_settings.json"
	_go()

func until(f: Callable) -> bool:
	for i in 1500:
		if f.call():
			return true
		await create_timer(0.02).timeout
	return false

func _go() -> void:
	var a := Client.new()
	var b := Client.new()
	b.drop_on = 3
	root.add_child(a)
	root.add_child(b)
	await process_frame
	# Ann has an account. Only try this against a throwaway server: it makes one.
	Settings.data.account = {}
	var user := "t%d" % (Time.get_unix_time_from_system() * 10)
	var made := ""
	if "--accounts" in OS.get_cmdline_user_args():
		var refused := await Account.sign_up(a, user, "short")
		made = await Account.sign_up(a, user, "correct horse")
		await Account.sign_out(a)
		var wrong := await Account.sign_in(a, user, "wrong horse")
		var right := await Account.sign_in(a, user.to_upper(), "correct horse")
		if refused == "" or made != "" or wrong == "" or right != "" or Account.player_name() != user:
			print("accounts are broken: ", [refused, made, wrong, right, Settings.data.account])
			quit(1)
			return
	a.net.open(Settings.server_url())
	await until(func(): return a.net._open)
	Settings.data.account = {} # Bob is a guest
	b.net.open(Settings.server_url())
	a.net.send({"t": "create", "name": "Ann", "config": {"map": 1, "mode": 1, "turns": 8, "clock": 60}, "doctrine": Doctrine.presets()[0]})
	var ok := await until(func(): return not a.room.is_empty())
	if ok:
		if "--accounts" in OS.get_cmdline_user_args():
			b.net.send({"t": "join", "code": a.room.code, "name": user})
			await until(func(): return not b.errors.is_empty())
			var kept: bool = a.room.seats[0].name == user and a.room.seats[0].member and b.room.is_empty() and b.errors.size() == 1
			print("plays under the account's name, and a guest can't take it: ", kept)
			if not kept:
				quit(1)
				return
			b.errors.clear()
		b.net.send({"t": "join", "code": a.room.code, "name": "Bob", "doctrine": Doctrine.presets()[1]})
		ok = await until(func(): return not b.room.is_empty())
		a.net.send({"t": "bot", "seat": 2, "doctrine": Doctrine.presets()[3]})
		a.net.send({"t": "start"})
		var done := await until(func(): return a.over and b.over)
		ok = ok and done
	var same := not a.prints.is_empty() and a.prints == b.prints
	
	print("finished %s, %d turns, same result every turn %s, desync %s, dropped and returned %s, errors %s" % [ok, a.prints.size(),
		same, a.desync or b.desync, b.returned, a.errors + b.errors])
	quit(0 if ok and same and b.returned and not a.desync and a.errors.is_empty() else 1)
