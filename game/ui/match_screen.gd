class_name MatchScreen
extends Control
## A match from first card to final whistle. Knows nothing about where orders come from.

signal left
signal rematch

var view: BoardView
var session: Session
var hud := true
var sim: Sim
var config := {}
var seats := []

var _turn := 0
var _seat := -1 # whose hands are on the controls, or -1
var _to_program := []
var _hands := {}
var _hand := []
var _orders := [] # [robot][register] for _seat
var _robot := 0
var _slot := 0
var _locked := false
var _playing := false
var _waiting_turn := [] # a turn that arrived during playback
var _movie := {}
var _replaying := false
var _here := true
var _ratings := []
var _quit_winner := -1 # who won because the other one quit

var _overlay: BoardOverlay
var _dock: PanelContainer
var _score_row: HBoxContainer
var _turn_label: Label
var _clock_label: Label
var _caption: Label
var _hint: Label
var _strip: TapeStrip
var _replay: Button
var _cover: Control
var _toast: Label

func _init(v: BoardView, s: Session, with_hud := true) -> void:
	view = v
	session = s
	hud = with_hud

func _ready() -> void:
	Look.fill(self)
	theme = Look.theme()
	mouse_filter = MOUSE_FILTER_PASS
	view.quiet = not hud
	view.dock = 0.0
	_overlay = BoardOverlay.new()
	_overlay.view = view
	add_child(Look.fill(_overlay))
	_overlay.visible = hud
	if hud:
		_build_hud()
	view.register_started.connect(_on_register)
	view.caption.connect(_on_caption)
	view.scored.connect(_refresh_scores)
	session.begun.connect(_on_begun)
	session.turn_opened.connect(_on_turn)
	session.revealed.connect(_on_reveal)
	session.seats_changed.connect(_on_seats)
	session.forfeited.connect(_on_forfeit)
	session.rated.connect(_on_rated)

func _exit_tree() -> void:
	_here = false
	view.stop()
	view.register_started.disconnect(_on_register)
	view.caption.disconnect(_on_caption)
	view.scored.disconnect(_refresh_scores)

func _build_hud() -> void:
	var top := MarginContainer.new()
	top.set_anchors_and_offsets_preset(PRESET_TOP_WIDE)
	for m in ["left", "right", "top"]:
		top.add_theme_constant_override("margin_" + m, 14)
	top.mouse_filter = MOUSE_FILTER_IGNORE
	add_child(top)
	_turn_label = Look.label("", 26, Look.TEXT, true)
	_clock_label = Look.label("", 26, Look.SAFETY, true)
	_score_row = Look.row([], 8)
	_score_row.alignment = BoxContainer.ALIGNMENT_CENTER
	_replay = Look.button("Replay", _on_replay)
	_replay.tooltip_text = "Watch the last turn again"
	var speed := Look.button("", func(): pass)
	speed.tooltip_text = "How fast turns play out"
	var show_speed := func():
		view.speed = [1.0, 2.0, 5.0][clampi(Settings.data.speed, 0, 2)]
		speed.text = ["1x", "2x", "5x"][clampi(Settings.data.speed, 0, 2)]
	speed.pressed.connect(func():
		Settings.data.speed = (Settings.data.speed + 1) % 3
		Settings.save()
		show_speed.call())
	show_speed.call()
	var sound := Look.button("", func(): pass)
	var show_sound := func(): sound.text = "Sound off" if Settings.data.mute else "Sound on"
	sound.pressed.connect(func():
		Settings.data.mute = not Settings.data.mute
		Settings.save()
		show_sound.call())
	show_sound.call()
	var bar := Look.row([Look.button("Leave", _ask_leave), _turn_label, Look.grow(_score_row), _clock_label, _replay, speed, sound], 12)
	bar.mouse_filter = MOUSE_FILTER_IGNORE
	_score_row.mouse_filter = MOUSE_FILTER_IGNORE
	top.add_child(bar)

	_dock = PanelContainer.new()
	_dock.add_theme_stylebox_override("panel", Look.box(Look.PANEL, 0, 14))
	_dock.set_anchors_and_offsets_preset(PRESET_BOTTOM_WIDE)
	_dock.grow_vertical = GROW_DIRECTION_BEGIN
	_dock.custom_minimum_size.y = 236
	add_child(_dock)

	_caption = Look.label("", 26, Look.TEXT, true)
	_caption.add_theme_stylebox_override("normal", Look.box(Look.INK, 4, 8))
	_caption.set_anchors_and_offsets_preset(PRESET_CENTER_BOTTOM)
	_caption.grow_horizontal = GROW_DIRECTION_BOTH
	_caption.grow_vertical = GROW_DIRECTION_BEGIN
	_caption.offset_bottom = -250
	_caption.offset_top = -250
	_caption.visible = false
	add_child(_caption)

	_toast = Look.label("", 22)
	_toast.add_theme_stylebox_override("normal", Look.box(Look.INK, 4, 10))
	_toast.set_anchors_and_offsets_preset(PRESET_CENTER_TOP)
	_toast.grow_horizontal = GROW_DIRECTION_BOTH
	_toast.offset_top = 70
	_toast.visible = false
	add_child(_toast)

func toast(text: String, stay := 4.0) -> void:
	if not hud:
		return
	_toast.text = text
	_toast.visible = text != ""
	if text != "" and stay > 0:
		await get_tree().create_timer(stay).timeout
		if _here and _toast.text == text:
			_toast.visible = false

func _process(dt: float) -> void:
	if hud:
		view.dock = lerpf(view.dock, _dock.size.y / maxf(1, size.y), minf(1, dt * 8))
		_tick()

## Shows the time left, and sends in whatever is there when it runs out.
func _tick() -> void:
	var left_ := session.time_left(_seat) if _seat >= 0 and not _locked else -1.0
	_clock_label.text = ""
	if left_ < 0:
		return
	var all := session.match_time_left(_seat)
	_clock_label.text = "%.1f" % left_ if left_ < 10 else _minutes(left_)
	if all >= 0 and all > left_:
		_clock_label.text += " (match %s)" % _minutes(all)
	_clock_label.modulate = Look.BAD.lightened(0.3) if left_ < 5 else Color.WHITE
	# Online, leave time for it to reach the server.
	if left_ <= (0.3 if session.online else 0.0):
		if _replaying:
			view.stop()
			_end_movie()
			_playing = false
			_replaying = false
		toast("Time! Running what you had.")
		_send()

func _minutes(secs: float) -> String:
	return "%d:%02d" % [int(ceil(secs)) / 60, int(ceil(secs)) % 60]

# --- What the session tells us ---

func _on_begun(c: Dictionary, s: Array, state: Dictionary) -> void:
	config = c
	seats = s
	_playing = false
	_waiting_turn = []
	_movie = {}
	_close_cover()
	sim = Sim.create(int(c.map), int(c.mode), s.size(), int(c.turns))
	sim.load_state(state)
	_turn = sim.turn
	view.setup(sim)
	_overlay.sim = sim
	_refresh_scores()
	if hud:
		_show_waiting("Getting ready…")
	if sim.over:
		Sfx.play("win")
		_show_result()

func _on_turn(turn: int, hands: Dictionary, locked: bool) -> void:
	if _replaying and session.time_left(hands.keys()[0]) >= 0: # don't let a replay eat into their time
		view.stop()
		_end_movie()
		_playing = false
	if _playing:
		_waiting_turn = [turn, hands, locked]
		return
	_replaying = false
	_turn = turn
	_hands = hands
	_to_program = hands.keys()
	_locked = locked
	_refresh_scores()
	if locked:
		_seat = _to_program[0]
		_show_waiting("Your program is in. Waiting for the others…")
		return
	var first: int = _to_program[0]
	if session.time_left(first) == 0:
		_seat = -1
		_show_waiting("You're out of time. Your autopilot is playing.")
		return
	_next_programmer()

func _on_seats(s: Array) -> void:
	for i in mini(s.size(), seats.size()):
		seats[i].locked = s[i].get("locked", false)
		seats[i].away = s[i].kind == "human" and not s[i].online
		seats[i].bot = s[i].kind == "bot"
		seats[i].out_of_time = s[i].get("out_of_time", false)
	_refresh_scores()

func _on_reveal(data: Dictionary) -> void:
	_seat = -1
	_waiting_turn = []
	_replaying = false
	_playing = true
	_overlay.paths = {}
	_overlay.aiming = false
	view.select(-1)
	_close_cover()
	_movie = data
	_movie.before = sim.clone()
	sim.load_state(data.state)
	if not await _show_movie():
		return
	_playing = false
	session.done(data.turn)
	if sim.over:
		Sfx.play("win")
		_show_result()
	elif not _waiting_turn.is_empty():
		var t := _waiting_turn
		_waiting_turn = []
		_on_turn(t[0], t[1], t[2])

## False if something else took over the board before the end.
func _show_movie() -> bool:
	view.sync(_movie.before)
	_overlay.sim = _movie.before
	_shown_score = _movie.before.score.duplicate()
	if hud:
		_show_strip()
		_replay.disabled = true
	if not await view.play(_movie.events) or not _here:
		return false
	_end_movie()
	return true

func _end_movie() -> void:
	_shown_score = []
	_overlay.sim = sim
	view.sync(sim)
	if hud:
		_caption.visible = false
		_replay.disabled = false
		_refresh_scores()

func _on_replay() -> void:
	if _playing or _movie.is_empty():
		return
	_playing = true
	_replaying = true
	_overlay.paths = {}
	_overlay.aiming = false
	view.select(-1)
	var cover_was := _cover != null and _cover.visible
	if cover_was:
		_cover.visible = false
	if not await _show_movie():
		return
	_playing = false
	_replaying = false
	if cover_was and _cover != null:
		_cover.visible = true
	if not _waiting_turn.is_empty():
		var t := _waiting_turn
		_waiting_turn = []
		_on_turn(t[0], t[1], t[2])
	elif sim.over:
		_show_waiting("Full time.")
	elif _seat >= 0 and not _locked and not cover_was:
		_show_program()
	else:
		_show_waiting("Waiting for the others…")

func _on_register(r: int) -> void:
	if hud and _strip != null and is_instance_valid(_strip):
		_strip.set_register(r)

func _on_caption(text: String, seat: int) -> void:
	if hud:
		_caption.text = text
		_caption.add_theme_color_override("font_color", Look.TEAM[seat].lightened(0.35))
		_caption.visible = true

# --- The top bar ---

var _shown_score := [] # during playback the board trails the sim

func _refresh_scores() -> void:
	if not hud or sim == null:
		return
	_turn_label.text = "%s, turn %d of %d" % [Sim.MODES[sim.mode].name, mini(maxi(_turn, 1), sim.max_turns), sim.max_turns]
	if not _shown_score.is_empty(): # called because somebody just scored
		_shown_score = _score_so_far()
	var score: Array = sim.score if _shown_score.is_empty() else _shown_score
	Look.clear(_score_row)
	for i in seats.size():
		var chip := PanelContainer.new()
		chip.mouse_filter = MOUSE_FILTER_IGNORE
		var b := Look.box(Look.PANEL, 6, 6, 0)
		b.border_width_left = 6
		b.border_color = Look.TEAM[i]
		b.content_margin_left = 14
		b.content_margin_right = 12
		chip.add_theme_stylebox_override("panel", b)
		var text: String = seats[i].name
		var state := ""
		if seats[i].get("away", false):
			state = "away"
		elif seats[i].get("out_of_time", false):
			state = "out of time"
		elif session.online and not seats[i].get("bot", false) and seats[i].get("locked", false):
			state = "ready"
		var value := str(score[i])
		if sim.mode == Sim.Mode.RALLY:
			value += "/%d" % sim.checkpoint_goal()
		var parts := [Look.label(text, 20), Look.label(value, 26, Look.TEAM[i].lightened(0.3), true)]
		if state != "":
			parts.append(Look.label(state, 17, Look.MUTED))
		chip.add_child(Look.row(parts, 8))
		_score_row.add_child(chip)

var _scores_seen := 0

func _score_so_far() -> Array:
	# The view announces each point as it shows it. Replay that many from the event list.
	_scores_seen += 1
	var out: Array = _movie.before.score.duplicate()
	var n := 0
	for e in _movie.events:
		if e.t == "score":
			n += 1
			if n <= _scores_seen:
				out[e.seat] = e.score
	return out

# --- Programming ---

func _next_programmer() -> void:
	if _to_program.is_empty():
		_seat = -1
		return
	_seat = _to_program.pop_front()
	_hand = _hands[_seat]
	_orders = [[null, null, null, null, null], [null, null, null, null, null], [null, null, null, null, null]]
	_robot = 0
	_slot = 0
	while _robot < 2 and not _bot(_robot).alive:
		_robot += 1
	if not _alive_any():
		_send()
		return
	if _hands.size() > 1:
		_overlay.paths = {}
		view.select(-1)
		_show_waiting("")
		_show_cover("%s, you're up" % seats[_seat].name, "Everyone else, look away.", [
			["Show my cards", func():
				_close_cover()
				session.start_clock(_seat)
				_show_program()]], Look.TEAM[_seat])
	else:
		session.start_clock(_seat)
		_show_program()

func _alive_any() -> bool:
	return range(3).any(func(k): return _bot(k).alive)

func _bot(k: int) -> Dictionary:
	return sim.robots[_seat * Sim.SQUAD + k]

func _energy_left(k: int) -> int:
	var e := Sim.ENERGY
	for s in _orders[k]:
		e -= Sim.cost_of(s)
	return e

func _card_used(c: int) -> bool:
	return _orders.any(func(tape): return tape.any(func(s): return s != null and s.get("c", -1) == c))

func _show_program() -> void:
	var tapes := Look.col([], 6)
	for k in Sim.SQUAD:
		var r := _bot(k)
		var picked := k == _robot
		var name_ := Look.label(Sim.KINDS[k].name, 22, Look.TEAM[_seat].lightened(0.3) if picked else Look.TEXT, true)
		var info := "out of action" if not r.alive else "%d/%d health, %d energy" % [r.hp, Sim.KINDS[k].hp, _energy_left(k)]
		var who := Look.col([name_, Look.label(info, 16, Look.MUTED)], -4)
		who.custom_minimum_size.x = 146
		who.mouse_default_cursor_shape = CURSOR_POINTING_HAND
		who.mouse_filter = MOUSE_FILTER_STOP
		who.gui_input.connect(func(ev):
			if ev is InputEventMouseButton and ev.pressed:
				_pick(k, _first_empty(k)))
		var line := Look.row([who], 5)
		for i in Sim.REGISTERS:
			var p := PunchCard.new(Vector2(56, 60))
			p.number = i + 1
			p.disabled = not r.alive
			p.chosen = picked and i == _slot and r.alive
			var s = _orders[k][i]
			if s != null:
				if s.has("c"):
					p.card = _hand[s.c]
				else:
					p.action = s.a
				p.tooltip_text = "Click to take it out"
			p.pressed.connect(_on_slot.bind(k, i))
			line.add_child(p)
		tapes.add_child(line)

	var cards := Look.row([], 5)
	for c in _hand.size():
		var p := PunchCard.new(Vector2(59, 106))
		p.card = _hand[c]
		p.spent = _card_used(c)
		p.disabled = p.spent
		p.tooltip_text = "" if p.spent else "Priority %d. Higher goes first." % _hand[c].pri
		p.pressed.connect(_put.bind({"c": c}))
		cards.add_child(p)

	var acts := Look.row([], 5)
	for a in ["blast", "guard", "brace", Sim.KINDS[_robot].special]:
		var p := PunchCard.new(Vector2(72, 66))
		p.action = a
		p.disabled = _energy_left(_robot) < Sim.ACTIONS[a].cost
		p.tooltip_text = "%s Costs %d energy." % [Sim.ACTIONS[a].help, Sim.ACTIONS[a].cost]
		p.pressed.connect(_put.bind({"a": a}))
		acts.add_child(p)
	_hint = Look.para("", 200, 17)
	_hint.size_flags_vertical = SIZE_SHRINK_CENTER
	_hint.text = "Click a square to land the shell on." if _overlay.aiming else \
		"Pick a card or an action for register %d. They play left to right." % (_slot + 1)
	acts.add_child(Look.grow(_hint))

	var auto := Look.button("Autopilot", _on_auto, false, 18)
	auto.tooltip_text = "Let your saved doctrine (%s) fill in the whole squad. You can still change it." % Settings.autopilot().name
	var wipe := Look.button("Clear", func():
		for k in 3:
			_orders[k] = [null, null, null, null, null]
		_pick(_robot, 0), false, 18)
	var go := Look.button("Lock in", _send, true, 26)
	go.size_flags_vertical = SIZE_EXPAND_FILL
	go.tooltip_text = "Space"
	var side := Look.col([auto, wipe, go], 6)
	side.custom_minimum_size.x = 118
	var hand_side := Look.col([cards, acts], 10)
	var all := Look.row([tapes, hand_side, side], 18)
	all.alignment = BoxContainer.ALIGNMENT_CENTER
	_fill_dock(all)
	view.select(_bot(_robot).id if _bot(_robot).alive else -1)
	_preview()

func _fill_dock(c: Control) -> void:
	_strip = null
	Look.clear(_dock)
	_dock.add_child(c)

func _first_empty(k: int) -> int:
	var i: int = _orders[k].find(null)
	return i if i >= 0 else Sim.REGISTERS - 1

func _pick(k: int, slot: int) -> void:
	if not _bot(k).alive:
		return
	_robot = k
	_slot = slot
	_overlay.aiming = false
	_show_program()

func _on_slot(k: int, i: int) -> void:
	if _orders[k][i] != null:
		_orders[k][i] = null
		Sfx.play("remove", -14)
	_pick(k, i)

func _put(what: Dictionary) -> void:
	if _seat < 0 or _locked or _playing:
		return
	if what.get("a", "") == "lob" and not what.has("x"):
		_overlay.aiming = true
		_overlay.aim_from = _where_at(_slot)
		_show_program()
		return
	var had = _orders[_robot][_slot]
	_orders[_robot][_slot] = null
	if Sim.cost_of(what) > _energy_left(_robot):
		_orders[_robot][_slot] = had
		Sfx.play("error", -12)
		return
	_orders[_robot][_slot] = what
	_overlay.aiming = false
	Sfx.play("card", -10)
	# On to the next gap in this tape, or the next robot with one.
	for step in range(1, Sim.REGISTERS):
		var i := (_slot + step) % Sim.REGISTERS
		if _orders[_robot][i] == null:
			_slot = i
			_show_program()
			return
	for step in range(1, 3):
		var k := (_robot + step) % 3
		if _bot(k).alive and _orders[k].has(null):
			_pick(k, _first_empty(k))
			return
	_show_program()

## Where the selected robot expects to be by a register, going by the preview.
func _where_at(reg: int) -> Vector2i:
	var r := _bot(_robot)
	var at := Vector2i(r.x, r.y)
	if _overlay.paths.has(r.id):
		for p in _overlay.paths[r.id].points:
			if p.r < reg:
				at = Vector2i(p.x, p.y)
	return at

## Run the real rules on a copy with only our orders in it, and trace what our robots do.
func _preview() -> void:
	var trial := sim.clone()
	var none := []
	var hands := []
	for i in sim.seats:
		none.append([[], [], []])
		hands.append([])
	none[_seat] = _orders
	hands[_seat] = _hand
	var paths := {}
	for k in 3:
		var r := _bot(k)
		if r.alive:
			paths[r.id] = {"points": [{"x": r.x, "y": r.y, "r": -1}], "falls": false, "shots": []}
	var reg := 0
	var gone := {}
	for e in trial.resolve(none, hands):
		match e.t:
			"reg":
				reg = e.r
			"move", "belt":
				for m in e.m:
					if paths.has(m[0]) and not gone.has(m[0]):
						paths[m[0]].points.append({"x": m[1], "y": m[2], "r": reg})
			"fall":
				if paths.has(e.id):
					paths[e.id].falls = true
			"die":
				gone[e.id] = true
			"fire":
				for s in e.shots:
					if paths.has(s.id):
						paths[s.id].shots.append(s)
	_overlay.paths = paths
	_overlay.selected = _bot(_robot).id

func _on_auto() -> void:
	_orders = Planner.plan(sim, _seat, _hand, Settings.autopilot(), randi() % 100000)
	Sfx.play("boot", -12)
	_pick(_robot, _slot)

func _send() -> void:
	if _seat < 0 or _locked or _playing:
		return
	Sfx.play("commit", -8)
	_overlay.paths = {}
	_overlay.aiming = false
	view.select(-1)
	var seat := _seat
	if _to_program.is_empty():
		_locked = true
		if session.online:
			_show_waiting("Your program is in. Waiting for the others…", true)
		else:
			_seat = -1
			_show_waiting("")
		session.submit(seat, _turn, _orders)
	else:
		session.submit(seat, _turn, _orders)
		_next_programmer()

func _take_back() -> void:
	if _playing or _seat < 0 or not _locked:
		return
	session.take_back(_turn)
	_locked = false
	_show_program()

func _show_waiting(text: String, can_change := false) -> void:
	if not hud:
		return
	var parts: Array = [Look.label(text, 26, Look.MUTED)]
	if can_change:
		parts.append(Look.button("Change my program", _take_back))
	var c := Look.col(parts)
	c.alignment = BoxContainer.ALIGNMENT_CENTER
	for p in parts:
		p.size_flags_horizontal = SIZE_SHRINK_CENTER
	_fill_dock(c)

func _show_strip() -> void:
	_scores_seen = 0
	var s := TapeStrip.new()
	s.show_turn(_movie.before, _movie.orders, _movie.hands)
	var c := CenterContainer.new()
	c.add_child(s)
	_fill_dock(c)
	_strip = s

func _unhandled_input(ev: InputEvent) -> void:
	if not hud or _playing or _seat < 0 or _locked or (_cover != null and _cover.visible):
		return
	if ev is InputEventMouseButton and ev.pressed and ev.button_index == MOUSE_BUTTON_LEFT:
		var c := view.cell_at(ev.position)
		if c.x < 0:
			return
		if _overlay.aiming:
			var from := _overlay.aim_from
			if absi(c.x - from.x) + absi(c.y - from.y) <= Sim.LOB_RANGE:
				_put({"a": "lob", "x": c.x, "y": c.y})
			else:
				Sfx.play("error", -12)
		else:
			var id := sim.robot_at(c.x, c.y)
			if id >= 0 and sim.robots[id].seat == _seat:
				_pick(id % 3, _first_empty(id % 3))
	elif ev is InputEventMouseButton and ev.pressed and ev.button_index == MOUSE_BUTTON_RIGHT and _overlay.aiming:
		_pick(_robot, _slot)
	elif ev is InputEventKey and ev.pressed and not ev.echo:
		var key: int = ev.keycode
		if key >= KEY_0 and key <= KEY_9:
			var c := 9 if key == KEY_0 else key - KEY_1
			if not _card_used(c):
				_put({"c": c})
		elif key in [KEY_Q, KEY_W, KEY_E, KEY_R]:
			_put({"a": ["blast", "guard", "brace", Sim.KINDS[_robot].special][[KEY_Q, KEY_W, KEY_E, KEY_R].find(key)]})
		elif key == KEY_TAB:
			for step in [1, 2]:
				if _bot((_robot + step) % 3).alive:
					_pick((_robot + step) % 3, _first_empty((_robot + step) % 3))
					break
		elif key == KEY_BACKSPACE:
			if _orders[_robot][_slot] == null and _slot > 0:
				_slot -= 1
			_on_slot(_robot, _slot)
		elif key == KEY_SPACE:
			_send()
		elif key == KEY_ESCAPE and _overlay.aiming:
			_pick(_robot, _slot)
		else:
			return
		get_viewport().set_input_as_handled()

# --- Covers ---

func _close_cover() -> void:
	if _cover != null:
		_cover.queue_free()
		_cover = null

func _show_cover(title: String, text: String, buttons: Array, colour := Look.TEXT) -> void:
	if not hud:
		return
	_close_cover()
	var row := Look.row([])
	for i in buttons.size():
		row.add_child(Look.button(buttons[i][0], buttons[i][1], i == 0, 22))
	var kids: Array = [Look.label(title, 46, colour.lightened(0.2), true)]
	if text != "":
		kids.append(Look.para(text, 420))
	kids.append(row)
	_cover = Look.page(Look.col(kids, 14))
	_cover.mouse_filter = MOUSE_FILTER_STOP
	add_child(_cover)

func _show_result() -> void:
	if not hud:
		return
	var lines := []
	for i in seats.size():
		lines.append("%s: %d points, %d robots destroyed" % [seats[i].name, sim.score[i], sim.kills[i]])
	var winner := sim.winner if _quit_winner < 0 else _quit_winner
	var title := "A draw" if winner < 0 else "%s wins" % seats[winner].name
	if _quit_winner >= 0:
		lines.push_front("%s left the match." % seats[1 - winner].name)
	for r in _ratings:
		lines.append("%s's rating: %d, %s%d" % [r.name, r.after, "+" if r.after >= r.before else "", r.after - r.before])
	_show_waiting("Full time.")
	_show_cover(title, "\n".join(lines), [["Find another match" if session.ranked else "Play again", func(): rematch.emit()], ["Leave", func(): left.emit()]],
		Look.TEXT if winner < 0 else Look.TEAM[winner])

func _on_forfeit(winner: int) -> void:
	_quit_winner = winner
	view.stop()
	_end_movie()
	_playing = false
	_replaying = false
	_waiting_turn = []
	_seat = -1
	_overlay.paths = {}
	view.select(-1)
	Sfx.play("win")
	_show_result()

func _on_rated(ratings: Array) -> void:
	_ratings = ratings
	if (sim.over or _quit_winner >= 0) and not _playing:
		_show_result() # again, with the ratings

func _ask_leave() -> void:
	if sim == null or sim.over or _quit_winner >= 0:
		left.emit()
		return
	var again := _cover != null
	_show_cover("Leave this match?", "It will count as a loss." if session.ranked else "Your doctrine will play on without you." if session.online else "The match will be lost.",
		[["Keep playing", func():
			_close_cover()
			if again and _seat >= 0 and not _locked and not _playing:
				_show_program()],
		["Leave", func(): left.emit()]])
