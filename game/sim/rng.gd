class_name Rng
extends RefCounted
## Small integer generator. Every client must get the same numbers from a seed.

var state: int

func _init(s: int) -> void:
	state = (s ^ 0x5DEECE6) & 0x7fffffff
	for i in 4:
		next()

func next() -> int:
	state = (state * 1103515245 + 12345) & 0x7fffffff
	return state >> 8

func below(n: int) -> int:
	return next() % n
