class_name Sfx
extends Node

static var it: Sfx
var _sounds := {}
var _players: Array[AudioStreamPlayer] = []
var _next := 0

func _ready() -> void:
	it = self
	for n in ["blast.ogg", "guard.ogg", "burst.ogg", "board_laser.ogg", "die.ogg", "lob.ogg", "bump.ogg", "hit.ogg",
			"brace.ogg", "fall.ogg", "belt.ogg", "boot.ogg", "step.wav", "turn.wav", "click.wav", "card.wav", "remove.wav",
			"score.wav", "win.wav", "error.wav", "register.wav", "heal.wav", "commit.wav"]:
		_sounds[n.get_basename()] = load("res://assets/audio/" + n)
	for i in 12:
		var p := AudioStreamPlayer.new()
		add_child(p)
		_players.append(p)

static func play(sound: String, db := -6.0) -> void:
	if it == null or Settings.data.mute:
		return
	var p := it._players[it._next]
	it._next = (it._next + 1) % it._players.size()
	p.stream = it._sounds[sound]
	p.volume_db = db
	p.pitch_scale = randf_range(0.94, 1.06)
	p.play()
