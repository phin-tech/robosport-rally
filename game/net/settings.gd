class_name Settings
extends RefCounted
## Small things remembered between runs.

static var path := "user://settings.json" # tests use another
const ONLINE := "wss://rally.phin.tech/ws"

static var data := {"name": "", "autopilot": {}, "server": "", "speed": 0, "mute": false, "seat": {}, "account": {}}

static func load_file() -> void:
	if FileAccess.file_exists(path):
		var d = JSON.parse_string(FileAccess.get_file_as_string(path))
		if d is Dictionary:
			for k in data:
				if d.has(k) and (typeof(d[k]) == typeof(data[k]) or data[k] is int and d[k] is float):
					data[k] = int(d[k]) if data[k] is int else d[k]

static func save() -> void:
	var f := FileAccess.open(path, FileAccess.WRITE)
	if f:
		f.store_string(JSON.stringify(data))

static func autopilot() -> Dictionary:
	return Doctrine.clean(data.autopilot) if not data.autopilot.is_empty() else Doctrine.presets()[0]

## Where to play online: --server=ws://... first, then the setting, then the page's own server.
static func server_url() -> String:
	for a in OS.get_cmdline_user_args():
		if a.begins_with("--server="):
			return a.trim_prefix("--server=")
	if data.server != "":
		return data.server
	if OS.has_feature("web"):
		var origin = JavaScriptBridge.eval("location.origin", true)
		if origin is String and origin.begins_with("http"):
			return origin.replace("http", "ws") + "/ws"
	return ONLINE
