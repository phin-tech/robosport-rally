extends SceneTree
## Two clients play a whole match through a running server, one of them dropping out and returning.
##   godot --headless --path game -s tests/test_online.gd -- --server=ws://127.0.0.1:8788/ws

class Client extends Node:
	var net := Net.new()
	var who: String
	var sim: Sim
	var seats := []
	var you := 0
	var boards := {} # turn -> the state we were told
	var drawn := true # our own rules agree with the referee
	var over := false
	var errors := []
	var room := {}
	var drop_on := -1
	var returned := false

	func _ready() -> void:
		add_child(net)
		net.message.connect(_on)

	## Plays the same turn with the game's own rules, to see that previews can be trusted.
	func work(d: Dictionary) -> void:
		var events := sim.resolve(d.orders, d.hands)
		if events != d.events or sim.state() != d.state:
			drawn = false
		boards[d.turn] = d.state

	func _on(m: Dictionary) -> void:
		match m.t:
			"room":
				room = m
			"error":
				errors.append(m.msg)
			"begin":
				returned = sim != null
				you = m.you
				seats = m.seats
				sim = Sim.create(m.config.map, m.config.mode, seats.size(), m.config.turns)
				sim.load_state(m.state)
			"turn":
				if m.turn == drop_on:
					drop_on = -1
					net._ws.close()
					return
				var o := Planner.plan(sim, you, m.hand, Doctrine.presets()[you], 5)
				net.send({"t": "orders", "turn": m.turn, "orders": o})
			"reveal":
				work(m)
				net.send({"t": "done", "turn": m.turn})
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
	a.net.send({"t": "create", "name": "Ann", "config": {"map": 1, "mode": 1, "turns": 8, "clock": 60, "bank": 600}, "doctrine": Doctrine.presets()[0]})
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
	var same := a.boards.size() > 3 and a.sim.state() == b.sim.state() and a.sim.over
	print("finished %s, %d turns, both ended on the same board %s, the game's rules agree with the referee %s, dropped and returned %s, errors %s" % [
		ok, a.boards.size(), same, a.drawn and b.drawn, b.returned, a.errors + b.errors])
	quit(0 if ok and same and b.returned and a.drawn and b.drawn and a.errors.is_empty() else 1)
