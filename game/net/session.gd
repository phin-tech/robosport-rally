class_name Session
extends RefCounted
## Where a match comes from, and who referees it. The match screen works the same for all of them:
## it sends in orders, and shows what it's told happened.

## state is the board as it stands (Sim.state), which matters when coming back to a match.
signal begun(config: Dictionary, seats: Array, state: Dictionary)
## hands maps each seat played on this machine to its cards.
signal turn_opened(turn: int, hands: Dictionary, locked: bool)
## {turn, orders, hands, events, state}, as Sim.referee returns it.
signal revealed(data: Dictionary)
signal seats_changed(seats: Array)
signal finished
## Somebody quit a ranked match, so it ended early.
signal forfeited(winner: int)
## What a ranked match did to ratings, by seat: {name, before, after}.
signal rated(ratings: Array)

var online := false
var ranked := false

func submit(_seat: int, _turn: int, _orders: Array) -> void: pass
func take_back(_turn: int) -> void: pass
## This player can see their cards, so their time is running.
func start_clock(_seat: int) -> void: pass
## Seconds left to send orders for this turn, or -1 if there's no limit.
func time_left(_seat: int) -> float: return -1.0
## The same for the whole match.
func match_time_left(_seat: int) -> float: return -1.0
## The turn has been shown.
func done(_turn: int) -> void: pass
func leave() -> void: pass


class Local extends Session:
	## One machine: any mix of people passing the screen around and bots. This referees.
	var config: Dictionary
	var seats: Array # {name, bot, doctrine}
	var sim: Sim
	var _hands := []
	var _orders := []
	var _banks := [] # seconds left on each match clock
	var _opened := {} # seat -> when it saw its cards

	func _init(c: Dictionary, s: Array) -> void:
		config = c
		seats = s

	func start() -> void:
		sim = Sim.create(config.map, config.mode, seats.size(), config.turns)
		for s in seats:
			s.out_of_time = false
		_banks = seats.map(func(_s): return float(config.get("bank", 0)))
		begun.emit(config, seats, sim.state())
		_next()

	func _next() -> void:
		_hands = seats.map(func(_s): return Cards.deal(randi_range(1, 0x7ffffffe)))
		_orders = seats.map(func(_s): return null)
		var mine := {}
		_opened = {}
		for i in seats.size():
			if _plays(i):
				mine[i] = _hands[i]
		if mine.is_empty():
			_reveal()
		else:
			turn_opened.emit(sim.turn, mine, false)

	## Whether somebody here programs this seat. Out of time, its doctrine does.
	func _plays(seat: int) -> bool:
		return not seats[seat].bot and not seats[seat].out_of_time

	func start_clock(seat: int) -> void:
		_opened[seat] = Time.get_ticks_msec()

	func _used(seat: int) -> float:
		return (Time.get_ticks_msec() - _opened[seat]) / 1000.0

	func time_left(seat: int) -> float:
		var clock: float = config.get("clock", 0)
		if not _opened.has(seat) or (clock == 0 and config.get("bank", 0) == 0):
			return -1.0
		var bank := match_time_left(seat)
		return bank if clock == 0 else maxf(0, clock - _used(seat)) if bank < 0 else clampf(clock - _used(seat), 0, bank)

	func match_time_left(seat: int) -> float:
		return maxf(0, _banks[seat] - _used(seat)) if config.get("bank", 0) > 0 and _opened.has(seat) else -1.0

	func _reveal() -> void:
		var doctrines := seats.map(func(s): return s.doctrine)
		revealed.emit(sim.referee(_orders, _hands, doctrines, randi_range(1, 0x7ffffffe)))

	func submit(seat: int, _turn: int, orders: Array) -> void:
		if config.get("bank", 0) > 0 and _opened.has(seat):
			_banks[seat] = match_time_left(seat)
		_orders[seat] = orders
		for i in seats.size():
			if _plays(i) and _orders[i] == null:
				return
		for i in seats.size():
			seats[i].out_of_time = config.get("bank", 0) > 0 and not seats[i].bot and _banks[i] <= 0
		_reveal()

	func done(_turn: int) -> void:
		if sim.over:
			finished.emit()
		else:
			_next()


class Online extends Session:
	var net: Net
	var you := 0
	var _turn := {} # the last turn message
	var _heard := 0 # and when it came

	func _init(n: Net) -> void:
		online = true
		net = n
		net.message.connect(_on_message)

	func _on_message(m: Dictionary) -> void:
		match m.t:
			"begin":
				you = m.you
				ranked = m.ranked
				begun.emit(m.config, m.seats, m.state)
			"turn":
				_turn = m
				_heard = Time.get_ticks_msec()
				turn_opened.emit(m.turn, {you: m.hand}, m.locked)
			"reveal":
				revealed.emit(m)
			"room":
				if not m.lobby:
					seats_changed.emit(m.seats)
			"finished":
				if m.forfeit:
					forfeited.emit(m.winner)
				finished.emit()
			"rated":
				rated.emit(m.ratings)

	func _count_down(what: String) -> float:
		var ms = _turn.get(what)
		return -1.0 if ms == null else maxf(0, ms - (Time.get_ticks_msec() - _heard)) / 1000.0

	func time_left(_seat: int) -> float:
		return _count_down("left_ms")

	func match_time_left(_seat: int) -> float:
		return _count_down("bank_ms")

	func submit(_seat: int, turn: int, orders: Array) -> void:
		net.send({"t": "orders", "turn": turn, "orders": orders})

	func take_back(turn: int) -> void:
		net.send({"t": "orders", "turn": turn, "orders": null})

	func done(turn: int) -> void:
		net.send({"t": "done", "turn": turn})

	func leave() -> void:
		net.message.disconnect(_on_message)
		net.quit_room()
