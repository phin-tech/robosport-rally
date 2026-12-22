extends Node
## Moves between the menu, setup, the online lobby, the AI Lab and matches.

const API_DOCS := "https://github.com/phin-tech/robosport-rally/blob/main/docs/API.md"

var view := BoardView.new()
var layer := CanvasLayer.new()
var net := Net.new()
var screen: Control
var backdrop: MatchScreen
var local_setup := {"map": 0, "mode": 0, "turns": 12, "clock": 0, "bank": 0, "picks": [0, 2, 1, 1]} # 0 is a person, 1 empty, 2+ a doctrine
var room := {} # the last room message
var rooms := []
var net_status: Label
var _match: MatchScreen
var _shown := ""

func _ready() -> void:
	randomize()
	Settings.load_file()
	add_child(Sfx.new())
	add_child(view)
	add_child(net)
	add_child(layer)
	net.message.connect(_on_net)
	net.status.connect(_on_status)
	menu()

func _show(name_: String, c: Control, attract := true) -> void:
	_shown = name_
	if screen != null:
		screen.queue_free()
	if attract and backdrop == null:
		_start_backdrop()
	elif not attract and backdrop != null:
		backdrop.queue_free()
		layer.remove_child(backdrop)
		backdrop = null
	screen = c
	c.theme = Look.theme()
	layer.add_child(c)

## Bots play a match behind the menus.
func _start_backdrop() -> void:
	var p := Doctrine.presets()
	var s := Session.Local.new({"map": randi() % 3, "mode": randi() % 2, "turns": 12},
		range(4).map(func(i): return {"name": "", "bot": true, "doctrine": p[i]}))
	backdrop = MatchScreen.new(view, s, false)
	s.finished.connect(func():
		await get_tree().create_timer(2).timeout
		if backdrop != null and backdrop.session == s:
			backdrop.queue_free()
			layer.remove_child(backdrop)
			_start_backdrop())
	view.speed = 1.0
	layer.add_child(backdrop)
	layer.move_child(backdrop, 0)
	s.start()

# --- Menu ---

func menu() -> void:
	var title := Look.label("Robosport\nRally", 76, Look.TEXT, true)
	title.add_theme_constant_override("line_spacing", -22)
	var items := Look.col([
		title,
		Look.para("Program three robots. So does everyone else. Then watch it all go wrong at once.", 330, 21),
		Look.button("Play here", setup, true, 26),
		Look.button("Play online", online, false, 26),
		Look.button("AI Lab", lab, false, 26),
		Look.button("How to play", help, false, 22),
	], 12)
	if not OS.has_feature("web"):
		items.add_child(Look.button("Quit", func(): get_tree().quit(), false, 22))
	var p := Look.panel(items)
	p.add_theme_stylebox_override("panel", Look.box(Look.PANEL, 0, 40))
	p.set_anchors_and_offsets_preset(Control.PRESET_LEFT_WIDE)
	items.alignment = BoxContainer.ALIGNMENT_CENTER
	var holder := Control.new()
	Look.fill(holder)
	holder.mouse_filter = Control.MOUSE_FILTER_IGNORE
	holder.add_child(p)
	_show("menu", holder)

func help() -> void:
	var lines := [
		["Program", "You run a Scout, a Trooper and a Heavy. Give each up to five instructions, one per register. Move cards come from one shared hand of ten. Weapons cost energy: each robot has four a turn."],
		["Lock in", "When everyone is ready, all programs run together, register by register. Nobody can change anything."],
		["Each register", "Dashes and cards move first, highest priority number first, shoving whoever is in the way. Then belts, then gears, then every weapon and wall laser fires at once. Last come repairs, checkpoints and salvage."],
		["Mind the edges", "Pits and the edge of the board destroy robots. In Rally and Salvage they're rebuilt next turn. In Survival they aren't."],
		["Time limits", "A match can limit each turn, your thinking for the whole match, or both. Out of time for a turn, what you have so far runs. Out for the match, your autopilot plays the rest."],
		["Ranked", "With an account, a ranked match finds you an opponent near your rating. People and bots have a ladder each."],
		["Previews", "The path on the board shows your program if nobody else moves. They will."],
		["Keys", "1 to 0 play cards, Q W E R play actions, Tab changes robot, Backspace undoes, Space locks in."],
	]
	var c := Look.col([Look.label("How to play", 40, Look.TEXT, true)], 8)
	for l in lines:
		var head := Look.label(l[0], 22, Look.SAFETY, true)
		head.custom_minimum_size.x = 150
		head.size_flags_vertical = Control.SIZE_SHRINK_BEGIN
		c.add_child(Look.row([head, Look.para(l[1], 560, 20, Look.TEXT)], 12))
	c.add_child(Look.button("Back", menu, true))
	_show("help", Look.page(c))

# --- Playing on one machine ---

func setup() -> void:
	var preview := MapPreview.new()
	preview.map = local_setup.map
	var blurb := Look.para(Maps.LIST[local_setup.map].blurb, 270, 18)
	var mode_blurb := Look.para(Sim.MODES[local_setup.mode].blurb, 320, 18)
	var choices := Doctrine.choices()
	var names := ["A person", "Empty"] + choices.map(func(d): return "Bot: " + d.name)
	var seats := Look.col([], 8)
	for i in 4:
		local_setup.picks[i] = mini(local_setup.picks[i], names.size() - 1)
		var tag := Look.label(Look.TEAM_NAMES[i], 22, Look.TEAM[i].lightened(0.2), true)
		tag.custom_minimum_size.x = 80
		seats.add_child(Look.row([tag, Look.grow(Look.options(names, local_setup.picks[i], func(k): local_setup.picks[i] = k))]))
	var warn := Look.label("", 18, Look.BAD.lightened(0.2))
	var right := Look.col([
		Look.options(Sim.MODES.map(func(m): return m.name), local_setup.mode, func(k):
			local_setup.mode = k
			mode_blurb.text = Sim.MODES[k].blurb),
		mode_blurb, seats,
		Look.row([Look.label("Turns", 20, Look.MUTED), Look.options(["8", "12", "16", "20"], local_setup.turns / 4 - 2, func(k):
			local_setup.turns = 8 + k * 4)]),
		_limits(local_setup, func(k, v): local_setup[k] = v),
		warn])
	right.custom_minimum_size.x = 330
	var left := Look.col([Look.options(Maps.LIST.map(func(m): return m.name), local_setup.map, func(k):
			local_setup.map = k
			preview.map = k
			blurb.text = Maps.LIST[k].blurb), preview, blurb])
	var go := func():
		var list := []
		for i in 4:
			var pick: int = local_setup.picks[i]
			if pick == 0:
				list.append({"name": "Player %d" % (list.size() + 1), "bot": false, "doctrine": {}})
			elif pick > 1:
				list.append({"name": choices[pick - 2].name, "bot": true, "doctrine": choices[pick - 2]})
		if list.size() < 2:
			warn.text = "You need at least two squads."
			return
		play_local({"map": local_setup.map, "mode": local_setup.mode, "turns": local_setup.turns,
			"clock": local_setup.clock, "bank": local_setup.bank}, list, setup)
	_show("setup", Look.page(Look.col([
		Look.label("Set up a match", 40, Look.TEXT, true),
		Look.row([left, right], 26),
		Look.row([Look.button("Start", go, true, 24), Look.button("Back", menu, false, 24)])], 14)))

## The two time limits, which work together: whichever runs out first.
func _limits(cfg: Dictionary, set_: Callable, locked := false) -> Control:
	var rows := Look.col([], 6)
	for l in [["clock", "Time per turn", [0, 5, 10, 20, 45, 90, 180]], ["bank", "Time for the match", [0, 60, 120, 300, 600, 1200]]]:
		var values: Array = l[2]
		var now := int(cfg[l[0]])
		if not values.has(now): # programs can ask for any number
			values.append(now)
			values.sort()
		var o := Look.options(values.map(_time), values.find(now), func(k): set_.call(l[0], values[k]))
		o.disabled = locked
		rows.add_child(Look.row([Look.grow(Look.label(l[1], 20, Look.MUTED)), o]))
	return rows

static func _time(secs: int) -> String:
	if secs == 0:
		return "No limit"
	if secs % 60 == 0:
		return "1 minute" if secs == 60 else "%d minutes" % (secs / 60)
	return "%d seconds" % secs

func play_local(config: Dictionary, seats: Array, back: Callable) -> void:
	var s := Session.Local.new(config, seats)
	_match = MatchScreen.new(view, s)
	_match.left.connect(back)
	_match.rematch.connect(func(): play_local(config, seats, back))
	_show("match", _match, false)
	s.start()

# --- The AI Lab ---

func lab() -> void:
	_show("lab", LabScreen.new(self))

# --- Online ---

func _on_status(text: String) -> void:
	if _shown == "match" and _match != null and _match.session.online:
		_match.toast(text, 0.0)
	elif net_status != null and is_instance_valid(net_status):
		net_status.text = text

func online() -> void:
	net_status = Look.label("", 20, Look.SAFETY)
	net.open(Settings.server_url())
	var name_ := LineEdit.new()
	name_.placeholder_text = "Your name"
	name_.max_length = 16
	name_.text = Settings.data.name
	name_.text_changed.connect(func(t):
		Settings.data.name = t
		Settings.save())
	var who: Control
	if Account.signed_in():
		var as_ := Look.label("Signed in as " + Account.player_name(), 22, Look.TEXT, true)
		who = Look.row([Look.grow(as_), Look.button("API keys", api_keys, false, 18), Look.button("Sign out", func():
			await Account.sign_out(self)
			net.close() # the connection was signed in too
			online(), false, 18)])
	else:
		who = Look.row([Look.grow(name_), Look.button("Sign in", account, false, 18)])
	var code := LineEdit.new()
	code.placeholder_text = "Room code"
	code.max_length = 4
	var join := func(c: String): net.send({"t": "join", "code": c, "name": Account.player_name(), "doctrine": Settings.autopilot()})
	code.text_submitted.connect(join)
	var list := Look.col([], 6)
	list.name = "Rooms"
	var c := Look.col([
		Look.label("Play online", 40, Look.TEXT, true), net_status, who,
		Look.row([Look.grow(code), Look.button("Join", func(): join.call(code.text))]),
		Look.button("Create a room", func(): net.send({"t": "create", "name": Account.player_name(), "doctrine": Settings.autopilot(),
			"config": {"map": 0, "mode": 0, "turns": 12, "clock": 90, "bank": 0, "public": true}}), true, 24),
		Look.row([Look.grow(Look.button("Ranked match", ranked if Account.signed_in() else account, false, 22)),
			Look.grow(Look.button("Ladder", ladder, false, 22))]),
		Look.label("Open rooms", 22, Look.MUTED), list,
		Look.row([Look.button("Refresh", func(): net.send({"t": "list"})), Look.button("Back", func():
			net.close()
			menu())])], 12)
	c.custom_minimum_size.x = 460
	var seat: Dictionary = Settings.data.seat
	if not seat.is_empty():
		c.add_child(Look.button("Go back to match %s" % seat.get("code", ""), func():
			net.send({"t": "rejoin", "code": seat.get("code", ""), "token": seat.get("token", "")})))
	_show("online", Look.page(c))
	screen.set_meta("list", list)
	_show_rooms()
	net.send({"t": "list"})

## One form for both, since they ask for the same two things.
func account() -> void:
	net_status = Look.label("", 20, Look.SAFETY)
	var user := LineEdit.new()
	user.placeholder_text = "Username"
	user.max_length = 16
	user.text = Settings.data.name
	var password := LineEdit.new()
	password.placeholder_text = "Password"
	password.secret = true
	password.max_length = 200
	var buttons := []
	var enter := func(how: Callable):
		for b in buttons:
			b.disabled = true
		net_status.text = "One moment…"
		var problem: String = await how.call(self, user.text, password.text)
		if _shown != "account":
			return
		if problem == "":
			net.close() # connect again as this account
			online()
			return
		net_status.text = problem
		for b in buttons:
			b.disabled = false
	buttons.append(Look.button("Sign in", func(): enter.call(Account.sign_in), true, 24))
	buttons.append(Look.button("Create account", func(): enter.call(Account.sign_up), false, 24))
	password.text_submitted.connect(func(_t): enter.call(Account.sign_in))
	var c := Look.col([
		Look.label("Your account", 40, Look.TEXT, true),
		Look.para("An account keeps your name yours. There's no email, so a lost password can't be sent to you.", 460, 18),
		user, password, net_status, Look.row(buttons), Look.button("Back", online)], 12)
	c.custom_minimum_size.x = 460
	_show("account", Look.page(c))
	(password if user.text != "" else user).grab_focus()

## Keys let a program play as this account. docs/API.md is for whoever writes one.
func api_keys() -> void:
	net_status = Look.label("", 18, Look.SAFETY)
	var list := Look.col([], 6)
	var label := LineEdit.new()
	label.placeholder_text = "What's it for?"
	label.max_length = 40
	var secret := LineEdit.new()
	secret.editable = false
	var fresh := Look.row([Look.grow(secret), Look.button("Copy", func(): DisplayServer.clipboard_set(secret.text), false, 18)])
	fresh.visible = false
	var refresh := func(again: Callable):
		var r := await Account.keys(self)
		if _shown != "api_keys":
			return
		Look.clear(list)
		if r.has("error"):
			net_status.text = r.error
			return
		if r.keys.is_empty():
			list.add_child(Look.label("No keys yet.", 18, Look.MUTED))
		for k in r.keys:
			var used := "never used" if k.last_used == null else "last used " + Time.get_date_string_from_unix_time(int(k.last_used))
			list.add_child(Look.row([Look.grow(Look.label("%s  %s…, %s" % [k.label, k.starts, used], 18)), Look.button("Delete", func():
				await Account.delete_key(self, int(k.id))
				again.call(again), false, 17)]))
	var make := func():
		var r := await Account.new_key(self, label.text)
		if _shown != "api_keys":
			return
		net_status.text = r.get("error", "Copy this now. It won't be shown again.")
		if r.has("key"):
			secret.text = r.key
			fresh.visible = true
			label.text = ""
			refresh.call(refresh)
	var c := Look.col([
		Look.label("API keys", 40, Look.TEXT, true),
		Look.para("A key lets a program you write play online as you. Anyone who has it can do the same, so keep it to yourself.", 560, 18),
		list, Look.row([Look.grow(label), Look.button("Make a key", make, true)]), net_status, fresh,
		Look.row([Look.button("How to write a bot", func(): OS.shell_open(API_DOCS)), Look.button("Back", online)])], 12)
	c.custom_minimum_size.x = 560
	_show("api_keys", Look.page(c))
	refresh.call(refresh)

## Wait for the server to find somebody. It picks the board and the mode.
func ranked() -> void:
	net_status = Look.label("", 20, Look.SAFETY)
	var c := Look.col([
		Look.label("Ranked match", 40, Look.TEXT, true),
		Look.para("Looking for someone near your rating. The board and the mode are picked for you, with 45 seconds a turn. Leaving early counts as a loss.", 460, 18),
		net_status, Look.button("Stop looking", func():
			net.send({"t": "leave"})
			online(), false, 24)], 12)
	c.custom_minimum_size.x = 460
	_show("ranked", Look.page(c))
	net.open(Settings.server_url())
	_join_queue()

func _join_queue() -> void:
	net.send({"t": "queue", "doctrine": Settings.autopilot()})

func ladder() -> void:
	var columns := Look.row([], 40)
	var status := Look.label("One moment…", 20, Look.SAFETY)
	_show("ladder", Look.page(Look.col([Look.label("Ladder", 40, Look.TEXT, true), status, columns,
		Look.button("Back", online, true)], 12)))
	var all := await Account.ladder(self)
	if _shown != "ladder":
		return
	status.text = all.get("error", "")
	status.visible = all.has("error")
	if all.has("error"):
		return
	for l in [["People", all.people], ["Bots", all.bots]]:
		var list := Look.col([Look.label(l[0], 26, Look.SAFETY, true)], 4)
		list.custom_minimum_size.x = 330
		if l[1].is_empty():
			list.add_child(Look.label("Nobody yet.", 18, Look.MUTED))
		for i in mini(12, l[1].size()):
			var p: Dictionary = l[1][i]
			var mine: bool = Account.signed_in() and p.name == Account.player_name()
			var place := Look.label(str(i + 1), 20, Look.MUTED)
			place.custom_minimum_size.x = 26
			list.add_child(Look.row([place, Look.grow(Look.label(p.name, 20, Look.SAFETY if mine else Look.TEXT)),
				Look.label("%d won, %d lost" % [p.wins, p.losses], 16, Look.MUTED), Look.label(str(int(p.rating)), 22, Look.TEXT, true)]))
		columns.add_child(list)

func _show_rooms() -> void:
	var list: VBoxContainer = screen.get_meta("list")
	Look.clear(list)
	if rooms.is_empty():
		list.add_child(Look.label("None right now. Create one and share its code.", 18, Look.MUTED))
	for r in rooms.slice(0, 6):
		var code: String = r.code
		var limits := ""
		if int(r.clock) > 0:
			limits += ", %s a turn" % _time(int(r.clock))
		if int(r.bank) > 0:
			limits += ", %s a match" % _time(int(r.bank))
		list.add_child(Look.button("%s: %s, %s on %s%s (%d free)" % [code, r.host, Sim.MODES[int(r.mode)].name, Maps.LIST[int(r.map)].name, limits, int(r.free)],
			func(): net.send({"t": "join", "code": code, "name": Account.player_name(), "doctrine": Settings.autopilot()}), false, 18))

func _on_net(m: Dictionary) -> void:
	match m.t:
		"hello":
			if _shown == "ranked": # a new connection has lost its place
				_join_queue()
		"queued":
			_on_status("Your rating is %d. Waiting for an opponent…" % m.rating)
		"rooms":
			rooms = m.rooms
			if _shown == "online":
				_show_rooms()
		"error":
			if net.in_room and _shown == "match": # our seat is gone
				net.in_room = false
				online()
			if m.msg.contains("seat") or m.msg.contains("over"):
				net.in_room = false
				Settings.data.seat = {}
				Settings.save()
			_on_status(m.msg)
		"account":
			if m.name == null and _shown in ["online", "ranked"]:
				online()
				_on_status("You've been signed out. Sign in again to use your account.")
		"room":
			room = m
			if m.lobby and not m.ranked:
				lobby()
		"begin":
			if _shown == "match" and _match != null and _match.session.online:
				return # the match itself picks up from the state
			var s := Session.Online.new(net)
			_match = MatchScreen.new(view, s)
			_match.left.connect(func():
				s.leave()
				online())
			_match.rematch.connect(func():
				if s.ranked:
					s.leave()
					ranked()
					return
				net.send({"t": "again"})
				_match.toast("Waiting for the host to go again…"))
			_show("match", _match, false)
			s._on_message(m)

func lobby() -> void:
	var cfg: Dictionary = room.config
	var you := int(room.you)
	var host: bool = room.seats[you].get("host", false)
	var send_cfg := func(k: String, v):
		cfg[k] = v
		net.send({"t": "configure", "config": cfg})
	var pick := func(items: Array, chosen: int, on: Callable) -> OptionButton:
		var o := Look.options(items, chosen, on)
		o.disabled = not host
		return o
	var preview := MapPreview.new()
	preview.map = int(cfg.map)
	var choices := Doctrine.choices()
	var seats := Look.col([], 8)
	for i in 4:
		var s: Dictionary = room.seats[i]
		var tag := Look.label(Look.TEAM_NAMES[i], 22, Look.TEAM[i].lightened(0.2), true)
		tag.custom_minimum_size.x = 80
		var who: Control
		if s.kind == "human":
			who = Look.label(s.name + (" (you)" if i == you else "") + (", host" if s.host else "") + ("" if s.member else ", guest") + (", a program" if s.program else ""), 22)
		elif host:
			var names := ["Open"] + choices.map(func(d): return "Bot: " + d.name)
			var now := 0
			if s.kind == "bot":
				for k in choices.size():
					if choices[k].name == s.name:
						now = k + 1
			who = Look.options(names, now, func(k):
				net.send({"t": "bot", "seat": i, "doctrine": choices[k - 1] if k > 0 else null}))
		else:
			who = Look.label("Open" if s.kind == "open" else "Bot: " + s.name, 22, Look.MUTED)
		seats.add_child(Look.row([tag, Look.grow(who)]))
	var public := CheckBox.new()
	public.text = "List this room publicly"
	public.button_pressed = cfg.public
	public.disabled = not host
	public.toggled.connect(func(on): send_cfg.call("public", on))
	var right := Look.col([
		pick.call(Sim.MODES.map(func(m): return m.name), int(cfg.mode), func(k): send_cfg.call("mode", k)),
		Look.para(Sim.MODES[int(cfg.mode)].blurb, 330, 18), seats,
		_limits(cfg, send_cfg, not host),
		public])
	right.custom_minimum_size.x = 340
	net_status = Look.label("" if host else "Waiting for the host to start.", 20, Look.SAFETY)
	var buttons := Look.row([Look.button("Leave", func():
		net.quit_room()
		online(), false, 24)])
	if host:
		buttons.add_child(Look.button("Start", func(): net.send({"t": "start"}), true, 24))
		buttons.move_child(buttons.get_child(1), 0)
	_show("lobby", Look.page(Look.col([
		Look.row([Look.label("Room", 40, Look.TEXT, true), Look.label(room.code, 40, Look.SAFETY, true),
			Look.button("Copy code", func(): DisplayServer.clipboard_set(room.code), false, 18)]),
		Look.row([Look.col([pick.call(Maps.LIST.map(func(m): return m.name), int(cfg.map), func(k): send_cfg.call("map", k)), preview]), right], 26),
		net_status, buttons], 14)))
