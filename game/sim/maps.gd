class_name Maps
extends RefCounted
## Boards are 15x11. Only the top half and the middle row are written out: the bottom half is the
## top turned 180 degrees, so opposite corners always get an equal game.
##   . floor   # wall   x crate   O pit   > < ^ v belts   R L gears   + repair   $ salvage
##   e w n s wall with a laser facing that way   1-3 checkpoints   A-D starting squares

const W := 15
const H := 11
const LIST := [
	{"name": "Assembly Line", "blurb": "Two express belts and a tight middle.", "rows": [
		"AA...#...#...CC",
		"A..>>>>>>>>v..C",
		"..$..O...+.v.$.",
		".#.x$..1..$v.#.",
		"3.....x.x..v...",
		"...^..R2R..v..."]},
	{"name": "Crossfire", "blurb": "Lasers sweep the lanes every register.", "rows": [
		"AA..#.....#..CC",
		"A...e.....#...C",
		"..+..x.1.x...$.",
		"3.$#.......#...",
		"....O.$.$.O....",
		".....L.2.L....."]},
	{"name": "The Carousel", "blurb": "A belt loop around a ring of pits.", "rows": [
		"AA.....$.....CC",
		"A.x....+....x.C",
		"....>>>>>>v....",
		"3.$.^.O.O.v.$..",
		"#...^.O1O.v...#",
		"....^..2..v...."]},
]

const FLIP := {">": "<", "<": ">", "^": "v", "v": "^", "e": "w", "w": "e", "n": "s", "s": "n",
	"A": "B", "B": "A", "C": "D", "D": "C"}

static func rows(index: int) -> Array:
	var top: Array = LIST[index].rows
	var out := top.duplicate()
	for y in range(4, -1, -1):
		var row := ""
		for x in range(W - 1, -1, -1):
			var c: String = top[y][x]
			row += FLIP.get(c, c)
		out.append(row)
	return out
