class_name Net
extends Node
## The connection to the match server. If it drops, it reconnects and takes its seat back.

signal message(m: Dictionary)
signal status(text: String) # "" once connected

const VERSION := 1 # of the messages. The server says its own in "hello".

var url := ""
var in_room := false
var _ws: WebSocketPeer
var _open := false
var _waiting := [] # sent once connected
var _retry_in := -1.0
var _tries := 0

func open(to: String) -> void:
	if _ws != null and url == to:
		return
	url = to
	_tries = 0
	_dial()

func _dial() -> void:
	_ws = WebSocketPeer.new()
	_ws.inbound_buffer_size = 1 << 20
	_ws.max_queued_packets = 4096
	_open = false
	_retry_in = -1.0
	status.emit("Connecting…")
	if _ws.connect_to_url(url) != OK:
		_lost()

## JSON makes every number a float. Everything we send or receive is a whole number.
static func whole(v):
	if v is float and v == floorf(v):
		return int(v)
	if v is Array:
		return v.map(whole)
	if v is Dictionary:
		var out := {}
		for k in v:
			out[k] = whole(v[k])
		return out
	return v

func send(m: Dictionary) -> void:
	m = whole(m)
	if _open:
		_ws.send_text(JSON.stringify(m))
	elif not in_room: # in a room, rejoining brings everything back up to date
		_waiting.append(m)

func quit_room() -> void:
	send({"t": "leave"})
	in_room = false
	Settings.data.seat = {}
	Settings.save()

func close() -> void:
	in_room = false
	_waiting.clear()
	_retry_in = -1.0
	if _ws != null:
		_ws.close()
		_ws = null
	_open = false

func _lost() -> void:
	_open = false
	_ws = null
	_tries += 1
	if in_room or _tries <= 2:
		_retry_in = minf(1.0 * _tries, 5.0)
		status.emit("Connection lost. Reconnecting…" if in_room else "Connecting…")
	else:
		_waiting.clear()
		status.emit("Can't reach the server.")

func _process(dt: float) -> void:
	if _retry_in >= 0.0:
		_retry_in -= dt
		if _retry_in < 0.0:
			_dial()
	if _ws == null:
		return
	_ws.poll()
	match _ws.get_ready_state():
		WebSocketPeer.STATE_OPEN:
			if not _open:
				_open = true
				_tries = 0
				status.emit("")
				if Account.signed_in(): # before anything that takes a seat
					send({"t": "auth", "token": Account.here().token})
				if in_room:
					send({"t": "rejoin", "code": Settings.data.seat.code, "token": Settings.data.seat.token})
				for m in _waiting:
					send(m)
				_waiting.clear()
			while _ws != null and _ws.get_available_packet_count() > 0:
				var m = JSON.parse_string(_ws.get_packet().get_string_from_utf8())
				if m is Dictionary and m.get("t") is String:
					m = whole(m)
					if m.t == "hello" and m.version != VERSION:
						m = {"t": "error", "msg": "This version of the game is out of date. Get the new one to play online."}
					if m.t == "joined":
						in_room = true
						Settings.data.seat = {"code": m.code, "token": m.token}
						Settings.save()
					elif m.t == "account" and m.name == null and Account.signed_in():
						Account.forget() # signed out from somewhere else, or expired
					message.emit(m)
		WebSocketPeer.STATE_CLOSED:
			_lost()
