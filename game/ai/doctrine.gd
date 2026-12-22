class_name Doctrine
extends RefCounted
## A computer player's standing orders, written before the match. Each turn every robot reads the
## rules from the top and follows the first one whose condition is true.
## Stored and sent as {name, chip, rules: [{if, do}]}.

const MAX_RULES := 8
const CONDITIONS := {
	"always": "Always",
	"hurt": "I'm at half health or less",
	"healthy": "I'm at full health",
	"enemy_near": "An enemy is within 4 squares",
	"enemy_far": "No enemy is within 6 squares",
	"enemy_ahead": "An enemy is in my sights",
	"winning": "We're ahead",
	"losing": "We're behind",
	"late": "It's the last 3 turns",
	"is_scout": "I'm the Scout",
	"is_trooper": "I'm the Trooper",
	"is_heavy": "I'm the Heavy",
	"ally_down": "One of us is down",
}
const BEHAVIOURS := {
	"objective": "Go for the objective",
	"hunt": "Attack the nearest enemy",
	"finish": "Attack the weakest enemy",
	"leader": "Attack whoever is winning",
	"shove": "Shove enemies into pits",
	"snipe": "Keep back and shoot",
	"hold": "Hold position on guard",
	"repair": "Go and get repaired",
	"flee": "Stay away from enemies",
}
## How many possible programs the planner keeps in mind.
const CHIPS := [
	{"name": "Bargain chip", "beam": 2},
	{"name": "Standard chip", "beam": 8},
	{"name": "Overclocked", "beam": 24},
]
const PATH := "user://doctrines.json"

static func presets() -> Array:
	return [
		{"name": "Racer", "chip": 1, "rules": [
			{"if": "hurt", "do": "repair"}, {"if": "is_heavy", "do": "hunt"}, {"if": "always", "do": "objective"}]},
		{"name": "Bruiser", "chip": 1, "rules": [
			{"if": "is_scout", "do": "objective"}, {"if": "enemy_near", "do": "shove"}, {"if": "always", "do": "hunt"}]},
		{"name": "Turtle", "chip": 1, "rules": [
			{"if": "hurt", "do": "repair"}, {"if": "losing", "do": "objective"}, {"if": "enemy_ahead", "do": "hold"},
			{"if": "is_heavy", "do": "snipe"}, {"if": "always", "do": "objective"}]},
		{"name": "Champion", "chip": 2, "rules": [
			{"if": "is_scout", "do": "objective"}, {"if": "hurt", "do": "repair"}, {"if": "losing", "do": "objective"},
			{"if": "enemy_near", "do": "finish"}, {"if": "always", "do": "objective"}]},
	]

## Doctrines come from other players online, so take only what is recognised.
static func clean(d) -> Dictionary:
	var out := {"name": "Unnamed", "chip": 1, "rules": []}
	if d is Dictionary:
		if d.get("name") is String:
			out.name = d.name.strip_edges().left(18) if d.name.strip_edges() != "" else "Unnamed"
		if d.get("chip") is int or d.get("chip") is float:
			out.chip = clampi(int(d.chip), 0, CHIPS.size() - 1)
		if d.get("rules") is Array:
			for r in d.rules.slice(0, MAX_RULES):
				if r is Dictionary and r.get("if") is String and r.get("do") is String \
						and CONDITIONS.has(r["if"]) and BEHAVIOURS.has(r["do"]):
					out.rules.append({"if": r["if"], "do": r["do"]})
	return out

static func behaviour_for(d: Dictionary, s: Sim, r: Dictionary) -> String:
	for rule in d.rules:
		if _true_for(rule["if"], s, r):
			return rule["do"]
	return "objective"

static func _true_for(cond: String, s: Sim, r: Dictionary) -> bool:
	var nearest := 99
	var down := false
	var best_other := -1
	for q in s.robots:
		if q.seat != r.seat:
			if q.alive:
				nearest = mini(nearest, absi(q.x - r.x) + absi(q.y - r.y))
		elif not q.alive:
			down = true
	for seat in s.seats:
		if seat != r.seat:
			best_other = maxi(best_other, s.score[seat])
	match cond:
		"always": return true
		"hurt": return r.hp * 2 <= Sim.KINDS[r.kind].hp
		"healthy": return r.hp == Sim.KINDS[r.kind].hp
		"enemy_near": return nearest <= 4
		"enemy_far": return nearest > 6
		"enemy_ahead":
			var hit := s.trace(r.x, r.y, r.dir, Sim.SHOT_RANGE)
			return hit.id >= 0 and s.robots[hit.id].seat != r.seat
		"winning": return s.score[r.seat] > best_other
		"losing": return s.score[r.seat] < best_other
		"late": return s.turn > s.max_turns - 3
		"is_scout": return r.kind == 0
		"is_trooper": return r.kind == 1
		"is_heavy": return r.kind == 2
		"ally_down": return down
	return false

# --- The player's own collection ---

static func load_all() -> Array:
	var mine := []
	if FileAccess.file_exists(PATH):
		var data = JSON.parse_string(FileAccess.get_file_as_string(PATH))
		if data is Array:
			for d in data:
				mine.append(clean(d))
	return mine

static func save_all(list: Array) -> void:
	var f := FileAccess.open(PATH, FileAccess.WRITE)
	if f:
		f.store_string(JSON.stringify(list, "  "))

## Everything that can be picked as an opponent: the player's own first.
static func choices() -> Array:
	return load_all() + presets()
