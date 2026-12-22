class_name LabScreen
extends CenterContainer
## Write a doctrine: what your robots, or a bot, should do in each situation. Saved as you go.

static var current := 0
static var rival := 0

var main
var mine := []
var _body: VBoxContainer

func _init(m) -> void:
	main = m
	Look.fill(self)

func _ready() -> void:
	mine = Doctrine.load_all()
	if mine.is_empty():
		_add(Doctrine.presets()[0], "My first doctrine")
	_body = Look.col([], 12)
	add_child(Look.panel(_body))
	_draw_all()

func _add(from: Dictionary, name_: String) -> void:
	var d := Doctrine.clean(from.duplicate(true))
	d.name = name_.left(18)
	mine.append(d)
	current = mine.size() - 1
	_save()

func _save() -> void:
	Doctrine.save_all(mine)

func _is_autopilot(d: Dictionary) -> bool:
	return Settings.data.autopilot.get("name", "") == d.name

func _draw_all() -> void:
	current = clampi(current, 0, mine.size() - 1)
	var d: Dictionary = mine[current]
	Look.clear(_body)
	var pick := Look.options(mine.map(func(x): return x.name), current, func(k):
		current = k
		_draw_all())
	pick.custom_minimum_size.x = 220
	var presets := Doctrine.presets()
	var copy := MenuButton.new()
	copy.text = "New from…"
	copy.flat = false
	for p in presets:
		copy.get_popup().add_item(p.name)
	copy.get_popup().add_item("Blank")
	copy.get_popup().index_pressed.connect(func(k):
		if k < presets.size():
			_add(presets[k], "My " + presets[k].name)
		else:
			_add({}, "Blank")
		_draw_all())
	var bin := Look.button("Delete", func():
		mine.remove_at(current)
		if mine.is_empty():
			_add(presets[0], "My first doctrine")
		_save()
		_draw_all())
	_body.add_child(Look.row([Look.label("AI Lab", 40, Look.TEXT, true), Look.grow(Control.new()), pick, copy, bin]))
	_body.add_child(Look.para("Each turn, every robot reads these rules from the top and follows the first one that's true. Use a doctrine as an opponent, as your autopilot, or as your stand-in if you drop out of an online match.", 780))

	var name_ := LineEdit.new()
	name_.text = d.name
	name_.max_length = 18
	name_.custom_minimum_size.x = 220
	name_.text_changed.connect(func(t):
		var auto := _is_autopilot(d)
		d.name = t.strip_edges() if t.strip_edges() != "" else "Unnamed"
		pick.set_item_text(current, d.name)
		if auto:
			_use_as_autopilot(d)
		_save())
	var chip := Look.options(Doctrine.CHIPS.map(func(c): return c.name), d.chip, func(k):
		d.chip = k
		_changed(d))
	chip.tooltip_text = "Better chips compare more programs before choosing one."
	_body.add_child(Look.row([Look.label("Name", 20, Look.MUTED), name_, Look.label("Chip", 20, Look.MUTED), chip]))

	var ifs := Doctrine.CONDITIONS.keys()
	var dos := Doctrine.BEHAVIOURS.keys()
	for i in d.rules.size():
		var r: Dictionary = d.rules[i]
		var n := Look.label(str(i + 1), 24, Look.SAFETY, true)
		n.custom_minimum_size.x = 20
		var a := Look.options(ifs.map(func(k): return Doctrine.CONDITIONS[k]), ifs.find(r["if"]), func(k):
			r["if"] = ifs[k]
			_changed(d))
		a.custom_minimum_size.x = 270
		var b := Look.options(dos.map(func(k): return Doctrine.BEHAVIOURS[k]), dos.find(r["do"]), func(k):
			r["do"] = dos[k]
			_changed(d))
		b.custom_minimum_size.x = 250
		var up := Look.button("Up", func():
			d.rules.remove_at(i)
			d.rules.insert(i - 1, r)
			_changed(d)
			_draw_all(), false, 17)
		up.disabled = i == 0
		_body.add_child(Look.row([n, Look.label("If", 20, Look.MUTED), a, b, up, Look.button("Remove", func():
			d.rules.remove_at(i)
			_changed(d)
			_draw_all(), false, 17)], 8))
	if d.rules.is_empty() or not d.rules.any(func(r): return r["if"] == "always"):
		_body.add_child(Look.label("If nothing matches, robots go for the objective.", 18, Look.MUTED))
	if d.rules.size() < Doctrine.MAX_RULES:
		_body.add_child(Look.row([Look.button("Add a rule", func():
			d.rules.append({"if": "enemy_near", "do": "hunt"})
			_changed(d)
			_draw_all())]))

	var others := Doctrine.choices()
	rival = mini(rival, others.size() - 1)
	var fight := func():
		main.play_local({"map": randi() % 3, "mode": randi() % 3, "turns": 12},
			[{"name": d.name, "bot": true, "doctrine": d}, {"name": others[rival].name, "bot": true, "doctrine": others[rival]}], main.lab)
	var auto_button := Look.button("This is your autopilot" if _is_autopilot(d) else "Use as my autopilot", func():
		_use_as_autopilot(d)
		_draw_all())
	auto_button.disabled = _is_autopilot(d)
	_body.add_child(Look.row([Look.button("Test it", fight, true, 22), Look.label("against", 20, Look.MUTED),
		Look.options(others.map(func(x): return x.name), rival, func(k): rival = k),
		Look.grow(Control.new()), auto_button, Look.button("Back", main.menu)]))

func _use_as_autopilot(d: Dictionary) -> void:
	Settings.data.autopilot = d.duplicate(true)
	Settings.save()

func _changed(d: Dictionary) -> void:
	if _is_autopilot(d):
		_use_as_autopilot(d)
	_save()
