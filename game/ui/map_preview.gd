class_name MapPreview
extends Control
## A small plan of a board.

var map := 0:
	set(v):
		map = v
		queue_redraw()

func _init() -> void:
	custom_minimum_size = Vector2(Maps.W * 18, Maps.H * 18)

func _draw() -> void:
	var rows := Maps.rows(map)
	for y in Maps.H:
		for x in Maps.W:
			var c: String = rows[y][x]
			var r := Rect2(x * 18, y * 18, 17, 17)
			var fill := Color("8f9a9c")
			if c == "O":
				fill = Look.INK
			elif c in "#ewns":
				fill = Color("5f6fa0")
			elif c in "^>v<":
				fill = Color("39434a")
			elif c in "ABCD":
				fill = Look.TEAM["ABCD".find(c)]
			elif c == "x":
				fill = Color("d98a55")
			draw_rect(r, fill)
			var mid := r.get_center()
			if c in "^>v<":
				var d := Vector2(Sim.DIRS["^>v<".find(c)])
				draw_colored_polygon(PackedVector2Array([mid + d * 5, mid - d * 3 + d.orthogonal() * 5, mid - d * 3 - d.orthogonal() * 5]), Color("ffc24a"))
			elif c in "ewns":
				draw_circle(mid + Vector2(Sim.DIRS["nesw".find(c)]) * 5, 3, Look.BAD)
			elif c in "123":
				draw_string(Look.bold, r.position + Vector2(5, 15), c, HORIZONTAL_ALIGNMENT_LEFT, -1, 17, Look.INK)
			elif c == "+":
				draw_rect(Rect2(mid - Vector2(6, 2), Vector2(12, 4)), Look.GOOD.darkened(0.3))
				draw_rect(Rect2(mid - Vector2(2, 6), Vector2(4, 12)), Look.GOOD.darkened(0.3))
			elif c in "RL":
				draw_arc(mid, 5, 0, TAU, 12, Look.INK, 3)
			elif c == "$":
				draw_circle(mid, 4, Color("ffcf4d"))
