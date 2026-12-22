class_name BoardOverlay
extends Control
## Drawn flat over the 3D board: health, the path your program would take, and floating numbers.

var view: BoardView
var sim: Sim
var paths := {} # robot id -> {points: [{x, y, r}], falls: bool, shots: [...]}
var selected := -1
var aiming := false
var aim_from := Vector2i.ZERO
var _floats := []

func _ready() -> void:
	mouse_filter = MOUSE_FILTER_IGNORE
	view.floated.connect(func(t, at, c): _floats.append({"t": t, "at": at, "c": c, "age": 0.0}))

func _process(dt: float) -> void:
	for f in _floats:
		f.age += dt
	_floats = _floats.filter(func(f): return f.age < 1.1)
	queue_redraw()

func _draw() -> void:
	if sim == null:
		return
	for id in paths:
		if id != selected:
			_path(id, 0.6)
	if paths.has(selected):
		_path(selected, 1.0)
	if aiming:
		_aim()
	for id in view.robots:
		var v: RobotView = view.robots[id]
		if v.visible and v.position.y > -0.5:
			_health(v, id)
	for f in _floats:
		var p := view.on_screen(f.at + Vector3(0, 0.9 + f.age * 0.7, 0))
		var w := Look.bold.get_string_size(f.t, HORIZONTAL_ALIGNMENT_LEFT, -1, 30).x
		var a := clampf(2.2 - f.age * 2, 0, 1)
		draw_string_outline(Look.bold, p - Vector2(w / 2, 0), f.t, HORIZONTAL_ALIGNMENT_LEFT, -1, 30, 8, Color(Look.INK, a))
		draw_string(Look.bold, p - Vector2(w / 2, 0), f.t, HORIZONTAL_ALIGNMENT_LEFT, -1, 30, Color(f.c, a))

func _health(v: RobotView, id: int) -> void:
	var most: int = Sim.KINDS[v.kind].hp
	var p := view.on_screen(v.position + Vector3(0, 1.05, 0))
	var w := 5.0
	var x := p.x - most * w / 2
	draw_rect(Rect2(x - 2, p.y - 2, most * w + 3, 10), Look.INK)
	for i in most:
		draw_rect(Rect2(x + i * w, p.y, w - 1, 6), Look.TEAM[v.seat].lightened(0.15) if i < view.hp[id] else Look.EDGE.darkened(0.3))

func _flat(x: int, y: int) -> Vector2:
	return view.on_screen(BoardView.spot(x, y) + Vector3(0, 0.06, 0))

func _path(id: int, a: float) -> void:
	var c := Color(Look.TEAM[sim.robots[id].seat].lightened(0.35), a)
	var path: Dictionary = paths[id]
	for s in path.shots:
		var from := _flat(s.x0, s.y0)
		var to := _flat(s.x1, s.y1)
		if s.k == "lob":
			draw_arc(to, 22, 0, TAU, 24, Color(Look.SAFETY, a), 3)
		else:
			draw_dashed_line(from, to, Color(Look.SAFETY, a), 3, 9)
	var pts: Array = path.points
	for i in range(1, pts.size()):
		var from := _flat(pts[i - 1].x, pts[i - 1].y)
		var to := _flat(pts[i].x, pts[i].y)
		draw_line(from, to, Color(Look.INK, a * 0.7), 8)
		draw_line(from, to, c, 4)
	var stacked := {}
	for i in range(1, pts.size()):
		if i == pts.size() - 1 or pts[i + 1].r != pts[i].r:
			var at := _flat(pts[i].x, pts[i].y)
			var n: int = stacked.get(at, 0)
			stacked[at] = n + 1
			at.x += n * 20
			draw_circle(at, 11, Color(Look.INK, a))
			draw_circle(at, 9, c)
			draw_string(Look.bold, at + Vector2(-4, 6), str(pts[i].r + 1), HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Color(Look.INK, a))
	if path.falls:
		var at := _flat(pts[-1].x, pts[-1].y)
		for d in [Vector2(12, 12), Vector2(12, -12)]:
			draw_line(at - d, at + d, Color(Look.INK, a), 10)
			draw_line(at - d, at + d, Color(Look.BAD, a), 5)

func _aim() -> void:
	for y in Maps.H:
		for x in Maps.W:
			if absi(x - aim_from.x) + absi(y - aim_from.y) <= Sim.LOB_RANGE:
				draw_circle(_flat(x, y), 4, Color(Look.SAFETY, 0.8))
	var c := view.cell_at(get_local_mouse_position())
	if c.x >= 0 and absi(c.x - aim_from.x) + absi(c.y - aim_from.y) <= Sim.LOB_RANGE:
		var s := BoardView.spot(c.x, c.y)
		for half in [0.5, 1.5]:
			var q := PackedVector2Array()
			for k in [Vector2(-1, -1), Vector2(1, -1), Vector2(1, 1), Vector2(-1, 1), Vector2(-1, -1)]:
				q.append(view.on_screen(s + Vector3(k.x * half, 0.06, k.y * half)))
			draw_polyline(q, Look.SAFETY, 4 if half < 1 else 2)
