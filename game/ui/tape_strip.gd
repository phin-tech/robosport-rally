class_name TapeStrip
extends Control
## Every squad's program side by side, while the turn plays out.

const CELL := 34.0
const GAP := 4.0
var sim: Sim
var orders := []
var hands := []
var now := -1

func show_turn(s: Sim, o: Array, h: Array) -> void:
	sim = s
	orders = o
	hands = h
	now = -1
	custom_minimum_size = Vector2(o.size() * 262, 150)
	queue_redraw()

func set_register(r: int) -> void:
	now = r
	queue_redraw()

func _draw() -> void:
	if sim == null:
		return
	for seat in orders.size():
		var x0 := seat * 262.0
		draw_rect(Rect2(x0, 6, 4, 34 * 3 + 20), Look.TEAM[seat])
		for k in Sim.SQUAD:
			var y := 6 + k * (CELL + GAP)
			draw_string(Look.semi, Vector2(x0 + 11, y + 23), Sim.KINDS[k].name.left(3).to_upper(), HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Look.MUTED)
			for r in Sim.REGISTERS:
				var at := Vector2(x0 + 48 + r * (CELL + GAP), y)
				var slot = orders[seat][k][r]
				var rect := Rect2(at, Vector2(CELL, CELL))
				var a := 1.0 if r == now else (0.55 if r > now else 0.25)
				if slot == null:
					draw_rect(rect, Color(Look.INK, 0.6))
				elif slot.has("c"):
					draw_rect(rect, Color(Look.CARD, a))
					PunchCard.move_icon(self, Cards.TYPES[hands[seat][slot.c].type], at + rect.size / 2, 10, Color(Look.INK, maxf(a, 0.5)))
				else:
					draw_rect(rect, Color(Look.PANEL_UP, a))
					PunchCard.action_icon(self, slot.a, at + rect.size / 2, 10, Color(Look.TEXT, a))
				if r == now:
					draw_rect(rect, Look.SAFETY, false, 2)
