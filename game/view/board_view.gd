class_name BoardView
extends Node3D
## Draws a Sim and acts out the events it produces.

signal register_started(r: int)
signal caption(text: String, seat: int)
signal floated(text: String, at: Vector3, colour: Color)
signal scored

const MODELS := "res://assets/models/"
const SIZE := 1.18 # robots are a little larger than life, to read from up here
const SKY := Color("22303a")

var camera := Camera3D.new()
var robots := {} # id -> RobotView
var hp := {} # id -> hits left as shown, which trails the sim during playback
var speed := 1.0
var quiet := false
## Screen space the interface covers at the bottom, as a fraction of the height.
var dock := 0.0
var _board := Node3D.new()
var _fx := Node3D.new()
var _crates := {}
var _salvage := {}
var _chevrons := []
var _cogs := [] # [node, direction]
var _t := 0.0
var _shake := 0.0
var _cam_home := Vector3.ZERO
var _run := 0 # goes up to abandon a playback

static func spot(x: int, y: int) -> Vector3:
	return Vector3(x - (Maps.W - 1) / 2.0, 0, y - (Maps.H - 1) / 2.0)

func _ready() -> void:
	add_child(_board)
	add_child(_fx)
	add_child(camera)
	camera.fov = 32
	camera.current = true
	var sun := DirectionalLight3D.new()
	sun.rotation_degrees = Vector3(-58, 38, 0)
	sun.light_color = Color("fff0d8")
	sun.light_energy = 0.8
	sun.shadow_enabled = true
	sun.directional_shadow_mode = DirectionalLight3D.SHADOW_ORTHOGONAL
	sun.directional_shadow_max_distance = 50
	add_child(sun)
	var env := Environment.new()
	env.background_mode = Environment.BG_COLOR
	env.background_color = SKY
	env.ambient_light_source = Environment.AMBIENT_SOURCE_COLOR
	env.ambient_light_color = Color("b9cbe0")
	env.ambient_light_energy = 0.42
	env.glow_enabled = true
	env.glow_intensity = 0.5
	env.glow_hdr_threshold = 1.1
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)
	_scenery()

func _process(dt: float) -> void:
	_t += dt
	var slide := fposmod(_t * 0.8, 0.5)
	for c in _chevrons:
		c[0].position = c[1] + c[2] * (slide + c[3])
	for c in _cogs:
		c[0].rotation.y -= c[1] * dt * 1.2
	for i in _salvage:
		_salvage[i].rotation.y = _t * 1.5
		_salvage[i].position.y = 0.28 + 0.05 * sin(_t * 3 + i)
	_aim_camera()
	_shake = maxf(0, _shake - dt * 1.6)
	camera.position = _cam_home + Vector3(randf_range(-1, 1), randf_range(-1, 1), 0) * _shake * 0.12

## Fit the whole board into the part of the screen the interface leaves free.
func _aim_camera() -> void:
	var size := get_viewport().get_visible_rect().size
	var free := 1.0 - dock
	var pitch := deg_to_rad(57)
	var tall := Maps.H * sin(pitch) + 2.3
	var wide := Maps.W + 2.6
	var half := tan(deg_to_rad(camera.fov) / 2)
	var d := maxf(tall / free / (2 * half), wide / (2 * half * size.x / size.y)) + 2.0
	var look := Vector3(0, 0, dock * d * half / sin(pitch))
	camera.rotation = Vector3(-pitch, 0, 0)
	_cam_home = look + Vector3(0, sin(pitch), cos(pitch)) * d

## The square under a point on screen, or (-1, -1).
func cell_at(screen: Vector2) -> Vector2i:
	var from := camera.project_ray_origin(screen)
	var dir := camera.project_ray_normal(screen)
	if dir.y >= 0:
		return Vector2i(-1, -1)
	var p := from - dir * (from.y / dir.y)
	var c := Vector2i(roundi(p.x + (Maps.W - 1) / 2.0), roundi(p.z + (Maps.H - 1) / 2.0))
	return c if c.x >= 0 and c.y >= 0 and c.x < Maps.W and c.y < Maps.H else Vector2i(-1, -1)

func on_screen(p: Vector3) -> Vector2:
	return camera.unproject_position(p)

# --- Building ---

func setup(s: Sim) -> void:
	stop()
	Look.clear(_board)
	robots = {}
	_crates = {}
	_salvage = {}
	_chevrons = []
	_cogs = []
	var pale := RobotView.mat(Color("8f9a9c"))
	var dark := RobotView.mat(Color("828d90"))
	var belt := RobotView.mat(Color("39434a"))
	var wall := RobotView.mat(Color("5f6fa0"))
	var cap := RobotView.mat(Color("8a98c4"))
	var arrow := RobotView.glow(Color("ffc24a"), 0.35)
	var slab := BoxMesh.new()
	slab.size = Vector3(0.97, 0.5, 0.97)
	for i in s.tiles.size():
		var x := i % Maps.W
		var y := i / Maps.W
		var c := s.tiles[i]
		var at := spot(x, y)
		if c == "O":
			_block(Vector3(1, 0.04, 1), at + Vector3(0, -0.5, 0), RobotView.mat(Color("0b1013")))
			for d in 4: # hazard kerb
				var v: Vector2i = Sim.DIRS[d]
				if s.tile(x + v.x, y + v.y) != "O":
					var kerb := Vector3(0.98, 0.03, 0.07) if v.x == 0 else Vector3(0.07, 0.03, 0.98)
					_block(kerb, at + Vector3(v.x * 0.53, 0.015, v.y * 0.53), RobotView.mat(Look.SAFETY))
			continue
		var floor_ := MeshInstance3D.new()
		floor_.mesh = slab
		floor_.position = at + Vector3(0, -0.25, 0)
		floor_.material_override = belt if c in "^>v<" else (pale if (x + y) % 2 == 0 else dark)
		_board.add_child(floor_)
		if c in "^>v<":
			var dir: Vector2i = Sim.DIRS["^>v<".find(c)]
			var way := Vector3(dir.x, 0, dir.y)
			for k in 2:
				var tri := PrismMesh.new()
				tri.size = Vector3(0.42, 0.17, 0.012)
				var m := MeshInstance3D.new()
				m.mesh = tri
				m.material_override = arrow
				m.basis = Basis(way.cross(Vector3.UP), way, Vector3.UP)
				_board.add_child(m)
				_chevrons.append([m, at + Vector3(0, 0.01, 0) - way * 0.42, way, k * 0.5])
		elif c in "RL":
			var cog := _model("cog-b", at + Vector3(0, 0.05, 0), 0.9)
			_tint(cog, Color("59c17a") if c == "R" else Color("ef8f4b"))
			_cogs.append([cog, 1.0 if c == "R" else -1.0])
		elif c == "+":
			var g := RobotView.glow(Look.GOOD, 0.5)
			_block(Vector3(0.62, 0.03, 0.2), at + Vector3(0, 0.015, 0), g)
			_block(Vector3(0.2, 0.031, 0.62), at + Vector3(0, 0.015, 0), g)
		elif c in "123":
			_disc(0.44, at, RobotView.mat(Look.CARD))
			_disc(0.36, at + Vector3(0, 0.01, 0), RobotView.mat(Look.INK))
			_text(c, at + Vector3(0, 0.05, 0), Look.CARD, 150)
		elif c in "#ewns":
			_block(Vector3(0.97, 0.55, 0.97), at + Vector3(0, 0.275, 0), wall)
			_block(Vector3(0.82, 0.06, 0.82), at + Vector3(0, 0.57, 0), cap)
			var d := "nesw".find(c)
			if d >= 0:
				var way := Vector3(Sim.DIRS[d].x, 0, Sim.DIRS[d].y)
				_block(Vector3(0.2, 0.2, 0.2), at + way * 0.5 + Vector3(0, 0.32, 0), RobotView.glow(Look.BAD, 1.4))
				var end := s.trace(x, y, d, Maps.W)
				var a := at + way * 0.5
				var b := spot(end.x, end.y) - way * 0.5
				_block(Vector3(absf(b.x - a.x) + 0.05, 0.012, absf(b.z - a.z) + 0.05), (a + b) / 2 + Vector3(0, 0.008, 0),
					RobotView.glow(Look.BAD, 0.5))
	for r in s.robots: # starting squares
		var corner := RobotView.mat(Look.TEAM[r.seat].darkened(0.15))
		_block(Vector3(0.9, 0.015, 0.9), spot(r.home % Maps.W, r.home / Maps.W) + Vector3(0, 0.005, 0), corner)
		var v := RobotView.new(r.kind, r.seat)
		_board.add_child(v)
		robots[r.id] = v
	sync(s)

## Jump straight to a position.
func sync(s: Sim) -> void:
	stop()
	for r in s.robots:
		var v: RobotView = robots[r.id]
		v.visible = r.alive
		v.position = spot(r.x, r.y)
		v.rotation = Vector3(0, -r.dir * PI / 2, 0)
		v.scale = Vector3.ONE * SIZE
		v.set_stance("")
		hp[r.id] = r.hp
	for i in _crates.keys():
		if not s.crates.has(i):
			_crates[i].queue_free()
			_crates.erase(i)
	for i in s.crates:
		if not _crates.has(i):
			_crates[i] = _model("box-large", spot(i % Maps.W, i / Maps.W), 0.8)
		_crates[i].scale = Vector3.ONE * (0.8 if s.crates[i] > 1 else 0.62)
	for i in _salvage.keys():
		if not s.salvage.has(i):
			_salvage[i].queue_free()
			_salvage.erase(i)
	for i in s.salvage:
		if not _salvage.has(i):
			_salvage[i] = _model("cog-a", spot(i % Maps.W, i / Maps.W) + Vector3(0, 0.28, 0), 0.5)
			_tint(_salvage[i], Color("ffcf4d"), 0.5)

func select(id: int) -> void:
	for i in robots:
		robots[i].ring.visible = i == id

func _block(size: Vector3, at: Vector3, m: Material) -> MeshInstance3D:
	var b := BoxMesh.new()
	b.size = size
	return _add(b, at, m, _board)

func _disc(r: float, at: Vector3, m: Material) -> void:
	var c := CylinderMesh.new()
	c.top_radius = r
	c.bottom_radius = r
	c.height = 0.03
	_add(c, at + Vector3(0, 0.015, 0), m, _board)

func _add(mesh: Mesh, at: Vector3, m: Material, to: Node3D) -> MeshInstance3D:
	var i := MeshInstance3D.new()
	i.mesh = mesh
	i.material_override = m
	i.position = at
	to.add_child(i)
	return i

func _text(t: String, at: Vector3, c: Color, size: int) -> void:
	var l := Label3D.new()
	l.text = t
	l.font = Look.bold
	l.font_size = size
	l.pixel_size = 0.005
	l.modulate = c
	l.outline_size = 0
	l.position = at
	l.rotation_degrees.x = -90
	_board.add_child(l)

func _model(name_: String, at: Vector3, size: float, to: Node3D = null) -> Node3D:
	var n: Node3D = load(MODELS + name_ + ".glb").instantiate()
	n.position = at
	n.scale = Vector3.ONE * size
	(to if to else _board).add_child(n)
	return n

func _tint(n: Node3D, c: Color, glow := 0.0) -> void:
	for m in n.find_children("*", "MeshInstance3D", true, false):
		m.material_override = RobotView.glow(c, glow) if glow > 0 else RobotView.mat(c)

## The factory around the board. Only decoration, so it's built once.
func _scenery() -> void:
	var s := Node3D.new()
	add_child(s)
	_add(_plane(90), Vector3(0, -2.6, 0), RobotView.mat(Color("2c3b46")), s)
	_add(_slab(Vector3(15.5, 0.7, 11.5)), Vector3(0, -0.88, 0), RobotView.mat(Color("46545d")), s)
	for x in [-6, -2, 2, 6]:
		_add(_slab(Vector3(0.5, 1.6, 0.5)), Vector3(x, -1.9, 5.2), RobotView.mat(Color("ee6a2c")), s)
	for m in [["machine", -10.5, -4, 90], ["machine-window", -10.5, -1.2, 90], ["machine-fortified", -10.5, 1.8, 90],
			["hopper-round", -10.3, 4.6, 0], ["machine", 10.5, 3.5, -90], ["machine-window", 10.5, 0.6, -90],
			["robot-arm-a", 10.2, -2.0, -90], ["hopper-square", 10.4, -4.4, 0], ["robot-arm-b", -4, -8.2, 0],
			["machine", 0, -8.6, 0], ["robot-arm-a", 4, -8.2, 0], ["cone", -8.7, 6.4, 0], ["cone", 8.8, 6.2, 0],
			["box-large", 9.4, 6.0, 20], ["box-large", -9.6, 6.6, -14], ["warning-orange", -8.6, -6, 0],
			["warning-orange", 8.6, -6, 0]]:
		var n := _model(m[0], Vector3(m[1], -2.6, m[2]), 1.9, s)
		n.rotation_degrees.y = m[3]

func _plane(size: float) -> PlaneMesh:
	var p := PlaneMesh.new()
	p.size = Vector2(size, size)
	return p

func _slab(size: Vector3) -> BoxMesh:
	var b := BoxMesh.new()
	b.size = size
	return b

# --- Acting out a turn ---

func stop() -> void:
	_run += 1
	Look.clear(_fx)

## Returns when the last event has been shown, or false if something else took over the board.
func play(events: Array) -> bool:
	stop()
	var run := _run
	for e in events:
		var wait := _show(e)
		if wait > 0:
			await get_tree().create_timer(wait / speed).timeout
			if run != _run:
				return false
	return true

func _sound(n: String, db := -8.0) -> void:
	if not quiet:
		Sfx.play(n, db)

func _slide(n: Node3D, to: Vector3, secs: float) -> void:
	var t := create_tween()
	t.tween_property(n, "position", to, secs / speed).set_trans(Tween.TRANS_SINE)

func _turn(id: int, dir: int, secs: float) -> void:
	var v: RobotView = robots[id]
	var by := wrapf(-dir * PI / 2 - v.rotation.y, -PI, PI)
	var t := create_tween()
	t.tween_property(v, "rotation:y", v.rotation.y + by, secs / speed).set_trans(Tween.TRANS_BACK).set_ease(Tween.EASE_OUT)

func _say(id: int, what: String) -> void:
	var v: RobotView = robots[id]
	caption.emit("%s %s: %s" % [Look.TEAM_NAMES[v.seat], Sim.KINDS[v.kind].name, what], v.seat)

## Start showing one event. Returns how long to wait before the next.
func _show(e: Dictionary) -> float:
	match e.t:
		"reg":
			for id in robots:
				robots[id].set_stance("")
			register_started.emit(e.r)
			_sound("register", -14)
			return 0.3
		"stance":
			robots[e.id].set_stance(e.a)
			_say(e.id, Sim.ACTIONS[e.a].label)
			_sound("brace" if e.a == "brace" else "turn", -12)
			return 0.15
		"play":
			_say(e.id, e.label)
			return 0.08
		"turn":
			_turn(e.id, e.dir, 0.2)
			_sound("turn", -14)
			return 0.24
		"move":
			for m in e.m:
				_slide(robots[m[0]], spot(m[1], m[2]), 0.2)
			_sound("step" if e.m.size() == 1 else "bump", -12)
			return 0.22
		"bump":
			var v: RobotView = robots[e.id]
			var d: Vector2i = Sim.DIRS[e.dir]
			var home := v.position
			var t := create_tween()
			t.tween_property(v, "position", home + Vector3(d.x, 0, d.y) * 0.15, 0.07 / speed)
			t.tween_property(v, "position", home, 0.1 / speed)
			_sound("bump", -10)
			return 0.2
		"fall":
			var v: RobotView = robots[e.id]
			var t := create_tween().set_parallel()
			t.tween_property(v, "position:y", -3.0, 0.45 / speed).set_trans(Tween.TRANS_QUAD).set_ease(Tween.EASE_IN)
			t.tween_property(v, "rotation:x", 1.2, 0.45 / speed)
			_say(e.id, "falls")
			_sound("fall")
			return 0.45
		"belt":
			for m in e.m:
				_slide(robots[m[0]], spot(m[1], m[2]), 0.26)
				_turn(m[0], m[3], 0.26)
			_sound("belt", -16)
			return 0.3
		"gear":
			for m in e.m:
				_turn(m[0], m[1], 0.26)
			_sound("turn", -12)
			return 0.3
		"fire":
			return _show_fire(e)
		"fizzle":
			_say(e.id, "out of range")
			_sound("error", -12)
			return 0.3
		"die":
			var v: RobotView = robots[e.id]
			if v.position.y > -1:
				_blast_at(v.position + Vector3(0, 0.3, 0), 1.2, Look.SAFETY)
				_shake = 0.8
				_sound("die", -5)
			v.visible = false
			hp[e.id] = 0
			return 0.35
		"heal":
			hp[e.id] = e.hp
			floated.emit("+1", robots[e.id].position, Look.GOOD)
			_sound("heal", -14)
			return 0.12
		"score":
			var i: int = e.y * Maps.W + e.x
			if _salvage.has(i):
				_salvage[i].queue_free()
				_salvage.erase(i)
			floated.emit("+1 point", robots[e.id].position, Look.TEAM[e.seat].lightened(0.3))
			scored.emit()
			_sound("score", -6)
			return 0.45
		"respawn":
			var v: RobotView = robots[e.id]
			v.position = spot(e.x, e.y)
			v.rotation = Vector3(0, -e.dir * PI / 2, 0)
			v.set_stance("")
			v.visible = true
			v.scale = Vector3.ONE * 0.05
			hp[e.id] = Sim.KINDS[v.kind].hp
			create_tween().tween_property(v, "scale", Vector3.ONE * SIZE, 0.3 / speed).set_trans(Tween.TRANS_BACK).set_ease(Tween.EASE_OUT)
			_sound("boot", -14)
			return 0.25
	return 0.0

func _show_fire(e: Dictionary) -> float:
	var up := Vector3(0, 0.42, 0)
	var loud := false
	var lobbed := false
	for s in e.shots:
		var a := spot(s.x0, s.y0) + up
		var b := spot(s.x1, s.y1) + up
		match s.k:
			"lob":
				lobbed = true
				_say(s.id, "Lob")
				_shell(a, b)
			"laser":
				_beam(a, b, Look.BAD, 0.05)
			_:
				if s.k != "burst" or not loud:
					_say(s.id, Sim.ACTIONS[s.k].label)
					_sound(s.k, -8)
				loud = true
				var c: Color = Look.TEAM[robots[s.id].seat]
				_beam(a, b, c.lightened(0.35), 0.08 if s.k == "blast" else 0.06)
	if not loud and not lobbed and not e.hits.is_empty():
		_sound("board_laser", -14)
	var land := func():
		if lobbed:
			_sound("lob", -4)
			_shake = maxf(_shake, 0.6)
		for h in e.hits:
			var v: RobotView = robots[h[0]]
			hp[h[0]] = h[2]
			floated.emit("-%d" % h[1] if h[1] > 0 else "blocked", v.position, Look.BAD if h[1] > 0 else Look.CARD)
			_blast_at(v.position + up, 0.35, Color("ffd27a"))
			_sound("hit" if h[1] > 0 else "brace", -10)
		for c in e.crates:
			if _crates.has(c[0]):
				_blast_at(spot(c[0] % Maps.W, c[0] / Maps.W) + up, 0.5, Color("d98a55"))
				if c[1] == 0:
					_crates[c[0]].queue_free()
					_crates.erase(c[0])
				else:
					_crates[c[0]].scale = Vector3.ONE * 0.62
	if lobbed:
		var run := _run
		get_tree().create_timer(0.45 / speed).timeout.connect(func():
			if run == _run:
				land.call())
		return 0.85
	land.call()
	return 0.45 if loud or not e.hits.is_empty() else 0.12

func _beam(a: Vector3, b: Vector3, c: Color, width: float) -> void:
	if a.distance_to(b) < 0.1:
		return
	var m := BoxMesh.new()
	m.size = Vector3(width, width, a.distance_to(b))
	var i := _add(m, (a + b) / 2, RobotView.glow(c, 2.5), _fx)
	i.look_at_from_position(i.position, b, Vector3.UP)
	i.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
	var t := i.create_tween()
	t.tween_interval(0.12 / speed)
	t.tween_property(i, "scale", Vector3(0.01, 0.01, 1), 0.2 / speed)
	t.tween_callback(i.queue_free)

func _shell(a: Vector3, b: Vector3) -> void:
	var ball := SphereMesh.new()
	ball.radius = 0.12
	ball.height = 0.24
	var i := _add(ball, a, RobotView.glow(Look.SAFETY, 1.5), _fx)
	var t := i.create_tween()
	t.tween_method(func(k: float): i.position = a.lerp(b, k) + Vector3(0, sin(k * PI) * 2.4, 0), 0.0, 1.0, 0.45 / speed)
	t.tween_callback(func():
		_blast_at(b, 1.4, Look.SAFETY)
		i.queue_free())

func _blast_at(at: Vector3, size: float, c: Color) -> void:
	for k in int(6 + size * 8):
		var b := BoxMesh.new()
		b.size = Vector3.ONE * randf_range(0.05, 0.13) * (0.7 + size * 0.5)
		var i := _add(b, at, RobotView.glow(c.lerp(Color("5a4b43"), randf() * 0.6), 1.2), _fx)
		i.cast_shadow = GeometryInstance3D.SHADOW_CASTING_SETTING_OFF
		var to := at + Vector3(randf_range(-1, 1), randf_range(0.1, 1.2), randf_range(-1, 1)).normalized() * size * randf_range(0.4, 0.9)
		var t := i.create_tween().set_parallel()
		t.tween_property(i, "position", to, 0.4 / speed).set_trans(Tween.TRANS_QUAD).set_ease(Tween.EASE_OUT)
		t.tween_property(i, "rotation", Vector3(randf() * 6, randf() * 6, 0), 0.4 / speed)
		t.tween_property(i, "scale", Vector3.ONE * 0.05, 0.4 / speed).set_ease(Tween.EASE_IN)
		t.chain().tween_callback(i.queue_free)
