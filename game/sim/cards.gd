class_name Cards
extends RefCounted
## The movement deck. A squad is dealt a fresh hand from a seed every turn.

const HAND := 10
## name, copies, lowest priority, steps, sideways, turn (quarter turns clockwise)
const TYPES := [
	{"key": "uturn", "label": "U-Turn", "n": 6, "pri": 10, "gap": 10, "move": 0, "side": 0, "turn": 2},
	{"key": "left", "label": "Left", "n": 14, "pri": 70, "gap": 20, "move": 0, "side": 0, "turn": 3},
	{"key": "right", "label": "Right", "n": 14, "pri": 80, "gap": 20, "move": 0, "side": 0, "turn": 1},
	{"key": "back", "label": "Back up", "n": 6, "pri": 430, "gap": 10, "move": -1, "side": 0, "turn": 0},
	{"key": "slidel", "label": "Slide L", "n": 5, "pri": 495, "gap": 20, "move": 1, "side": 3, "turn": 0},
	{"key": "slider", "label": "Slide R", "n": 5, "pri": 505, "gap": 20, "move": 1, "side": 1, "turn": 0},
	{"key": "move1", "label": "Move 1", "n": 18, "pri": 601, "gap": 8, "move": 1, "side": 0, "turn": 0},
	{"key": "move2", "label": "Move 2", "n": 13, "pri": 752, "gap": 8, "move": 2, "side": 0, "turn": 0},
	{"key": "move3", "label": "Move 3", "n": 7, "pri": 863, "gap": 8, "move": 3, "side": 0, "turn": 0},
]

## Returns an Array of {type: int, pri: int}.
static func deal(hand_seed: int) -> Array:
	var deck := []
	for t in TYPES.size():
		for i in TYPES[t].n:
			deck.append({"type": t, "pri": TYPES[t].pri + i * TYPES[t].gap})
	var rng := Rng.new(hand_seed)
	var hand := []
	for i in HAND:
		var k: int = i + rng.below(deck.size() - i)
		var tmp = deck[i]
		deck[i] = deck[k]
		deck[k] = tmp
		hand.append(deck[i])
	return hand
