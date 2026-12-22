class_name Session
extends RefCounted
## Where a match's orders come from. The match screen works the same for all of them.

signal begun(config: Dictionary, seats: Array, history: Array)
## hand_seeds maps each seat played on this machine to its hand. left is seconds, or -1.
signal turn_opened(turn: int, hand_seeds: Dictionary, left: int, locked: bool)
## orders[seat] is null when that seat's doctrine should decide.
signal revealed(data: Dictionary)
signal seats_changed(seats: Array)
signal notice(text: String)
signal finished

var online := false

func submit(_seat: int, _turn: int, _orders: Array) -> void: pass
func take_back(_turn: int) -> void: pass
func done(_turn: int, _hash: String, _over: bool, _winner: int) -> void: pass
func leave() -> void: pass


class Local extends Session:
	## One machine: any mix of people passing the screen around and bots.
	var config: Dictionary
	var seats: Array # {name, bot, doctrine}
	var turn := 0
	var _seeds := []
	var _orders := []

	func _init(c: Dictionary, s: Array) -> void:
		config = c
		seats = s

	func start() -> void:
		begun.emit(config, seats, [])
		_next()

	func _next() -> void:
		turn += 1
		_seeds = seats.map(func(_s): return randi_range(1, 0x7ffffffe))
		_orders = seats.map(func(_s): return null)
		var mine := {}
		for i in seats.size():
			if not seats[i].bot:
				mine[i] = _seeds[i]
		if mine.is_empty():
			_reveal()
		else:
			turn_opened.emit(turn, mine, -1, false)

	func _reveal() -> void:
		revealed.emit({"turn": turn, "seed": randi_range(1, 0x7ffffffe), "hand_seeds": _seeds, "orders": _orders})

	func submit(seat: int, _turn: int, orders: Array) -> void:
		_orders[seat] = orders
		for i in seats.size():
			if not seats[i].bot and _orders[i] == null:
				return
		_reveal()

	func done(_turn: int, _hash: String, over: bool, _winner: int) -> void:
		if over:
			finished.emit()
		else:
			_next()


class Online extends Session:
	var net: Net
	var you := 0

	func _init(n: Net) -> void:
		online = true
		net = n
		net.message.connect(_on_message)

	func _on_message(m: Dictionary) -> void:
		match m.t:
			"begin":
				you = int(m.you)
				begun.emit(m.config, m.seats, m.history)
			"turn":
				turn_opened.emit(int(m.turn), {you: int(m.hand_seed)}, int(m.left), m.locked)
			"reveal":
				revealed.emit(m)
			"room":
				if not m.lobby:
					seats_changed.emit(m.seats)
			"desync":
				notice.emit("This match has gone out of step between players. Results may differ.")
			"finished":
				finished.emit()

	func submit(_seat: int, turn: int, orders: Array) -> void:
		net.send({"t": "orders", "turn": turn, "orders": orders})

	func take_back(turn: int) -> void:
		net.send({"t": "orders", "turn": turn, "orders": null})

	func done(turn: int, hash_: String, over: bool, winner: int) -> void:
		net.send({"t": "done", "turn": turn, "hash": hash_, "over": over, "winner": winner})

	func leave() -> void:
		net.message.disconnect(_on_message)
		net.quit_room()
