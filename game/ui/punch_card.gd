class_name PunchCard
extends BaseButton
## A program card, a weapon chip or a slot on a robot's tape, depending on what it's given.
## Move cards are cream with their priority punched in binary along the bottom edge.

var card = null # {type, pri} from the hand
var action := ""
var number := 0 # shown in an empty slot
var spent := false
var chosen := false
var team := Color.WHITE

func _init(size_: Vector2) -> void:
	custom_minimum_size = size_
	focus_mode = Control.FOCUS_NONE
	mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	mouse_entered.connect(queue_redraw)
	mouse_exited.connect(queue_redraw)

func _draw() -> void:
	var s := size
	var hot := is_hovered() and not disabled
	if card == null and action == "":
		draw_style_box(Look.box(Look.INK, 5, 0, 2, Look.CARD if chosen else (Look.MUTED if hot else Look.EDGE)), Rect2(Vector2.ZERO, s))
		_centred(str(number), s / 2 + Vector2(0, 8), 24, Look.CARD if chosen else Look.EDGE)
		return
	var paper: Color = Look.CARD if card != null else Look.PANEL_UP
	var ink: Color = Look.INK if card != null else Look.TEXT
	if hot and not spent:
		paper = paper.lightened(0.1)
	var cut := s.x * 0.18
	var shape := PackedVector2Array([Vector2(0, 0), Vector2(s.x - cut, 0), Vector2(s.x, cut), s, Vector2(0, s.y)])
	if spent:
		modulate.a = 0.22
	else:
		modulate.a = 0.45 if disabled else 1.0
	draw_colored_polygon(shape, paper)
	if chosen:
		var edge := shape.duplicate()
		edge.append(shape[0])
		draw_polyline(edge, Look.SAFETY, 3)
	var tall := s.y > s.x * 1.15
	var mid := Vector2(s.x / 2, s.y * (0.44 if tall else 0.42))
	var r := minf(s.x, s.y) * 0.27
	if card != null:
		_move_icon(Cards.TYPES[card.type], mid, r, ink)
		if tall:
			_centred(Cards.TYPES[card.type].label, Vector2(s.x / 2, s.y * 0.80), 17, ink)
			draw_string(Look.semi, Vector2(6, 17), str(card.pri), HORIZONTAL_ALIGNMENT_LEFT, -1, 15, Color(ink, 0.65))
			for b in 10:
				if card.pri >> (9 - b) & 1:
					draw_rect(Rect2(6 + b * (s.x - 12) / 10.0, s.y - 10, (s.x - 12) / 10.0 - 2, 6), Look.INK)
		else:
			_centred(str(card.pri), Vector2(s.x / 2, s.y - 5), 14, Color(ink, 0.65))
	else:
		action_icon(self, action, mid, r, ink)
		_centred(Sim.ACTIONS[action].label, Vector2(s.x / 2, s.y - (8 if tall else 5)), 17 if tall else 14, ink)
		for i in Sim.ACTIONS[action].cost:
			draw_circle(Vector2(8 + i * 9, 9), 3.2, Look.SAFETY)

func _centred(t: String, at: Vector2, px: int, c: Color) -> void:
	var w := Look.semi.get_string_size(t, HORIZONTAL_ALIGNMENT_LEFT, -1, px).x
	draw_string(Look.semi, at - Vector2(w / 2, 0), t, HORIZONTAL_ALIGNMENT_LEFT, -1, px, c)

func _move_icon(t: Dictionary, c: Vector2, r: float, ink: Color) -> void:
	PunchCard.move_icon(self, t, c, r, ink)

static func _arrow(on: CanvasItem, a: Vector2, b: Vector2, w: float, ink: Color) -> void:
	var d := (b - a).normalized()
	var n := d.orthogonal()
	on.draw_line(a, b - d * w * 1.6, ink, w)
	on.draw_colored_polygon(PackedVector2Array([b, b - d * w * 2 + n * w * 1.5, b - d * w * 2 - n * w * 1.5]), ink)

static func move_icon(on: CanvasItem, t: Dictionary, c: Vector2, r: float, ink: Color) -> void:
	var w := r * 0.32
	match t.key:
		"left", "right":
			var k := -1.0 if t.key == "left" else 1.0
			on.draw_polyline(PackedVector2Array([c + Vector2(-k * r * 0.5, r), c + Vector2(-k * r * 0.5, -r * 0.35)]), ink, w)
			_arrow(on, c + Vector2(-k * r * 0.65, -r * 0.35), c + Vector2(k * r, -r * 0.35), w, ink)
		"uturn":
			on.draw_arc(c + Vector2(0, -r * 0.2), r * 0.55, PI, TAU, 16, ink, w)
			on.draw_line(c + Vector2(-r * 0.55, -r * 0.25), c + Vector2(-r * 0.55, r), ink, w)
			_arrow(on, c + Vector2(r * 0.55, -r * 0.25), c + Vector2(r * 0.55, r), w, ink)
		"back":
			_arrow(on, c + Vector2(0, -r), c + Vector2(0, r), w, ink)
		"slidel":
			_arrow(on, c + Vector2(r, 0), c + Vector2(-r, 0), w, ink)
		"slider":
			_arrow(on, c + Vector2(-r, 0), c + Vector2(r, 0), w, ink)
		_:
			_arrow(on, c + Vector2(-r * 0.25, r), c + Vector2(-r * 0.25, -r), w, ink)
			var px := int(r * 1.25)
			on.draw_string(Look.bold, c + Vector2(r * 0.35, r * 0.75), str(t.move), HORIZONTAL_ALIGNMENT_LEFT, -1, px, ink)

static func action_icon(on: CanvasItem, a: String, c: Vector2, r: float, ink: Color) -> void:
	var w := r * 0.24
	match a:
		"blast":
			on.draw_line(c + Vector2(0, r), c + Vector2(0, -r), Look.SAFETY, w * 1.4)
			on.draw_line(c + Vector2(-r * 0.6, -r), c + Vector2(r * 0.6, -r), ink, w)
		"guard":
			on.draw_arc(c, r * 0.75, 0, TAU, 24, ink, w)
			on.draw_circle(c, r * 0.25, Look.SAFETY)
		"brace":
			on.draw_colored_polygon(PackedVector2Array([c + Vector2(-r * 0.8, -r * 0.8), c + Vector2(r * 0.8, -r * 0.8),
				c + Vector2(r * 0.8, r * 0.1), c + Vector2(0, r), c + Vector2(-r * 0.8, r * 0.1)]), Color("8fd0e8"))
		"dash":
			for k in [-0.5, 0.35]:
				on.draw_polyline(PackedVector2Array([c + Vector2(-r * 0.7, r * (k + 0.6)), c + Vector2(0, r * k), c + Vector2(r * 0.7, r * (k + 0.6))]), Look.SAFETY, w * 1.3)
		"burst":
			for k in [-0.7, 0.0, 0.7]:
				on.draw_line(c + Vector2(k * r * 0.4, r), c + Vector2(k * r, -r), Look.SAFETY, w)
		"lob":
			on.draw_arc(c + Vector2(0, r * 0.7), r * 0.95, PI, TAU, 20, ink, w * 0.8)
			on.draw_circle(c + Vector2(r * 0.95, r * 0.7), r * 0.32, Look.SAFETY)
