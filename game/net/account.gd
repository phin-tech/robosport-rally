class_name Account
extends RefCounted
## Signing in to the match server. The token is kept with the server it came from and only ever sent
## there. The password is never stored.

static func here() -> Dictionary:
	var a: Dictionary = Settings.data.account
	return a if a.get("server", "") == Settings.server_url() else {}

static func signed_in() -> bool:
	return here().has("token")

static func player_name() -> String:
	return here().name if signed_in() else Settings.data.name

## Returns "" if it worked, or what went wrong.
static func sign_in(on: Node, name_: String, password: String) -> String:
	return await _enter(on, "/api/sessions", name_, password)

static func sign_up(on: Node, name_: String, password: String) -> String:
	return await _enter(on, "/api/accounts", name_, password)

static func sign_out(on: Node) -> void:
	if signed_in():
		var token: String = here().token
		forget()
		await _ask(on, HTTPClient.METHOD_DELETE, "/api/sessions", {}, token)

## {keys: [...]} or {error}.
static func keys(on: Node) -> Dictionary:
	return _or_error(await _ask(on, HTTPClient.METHOD_GET, "/api/keys", {}, here().get("token", "")))

## {key, ...} or {error}.
static func new_key(on: Node, label: String) -> Dictionary:
	return _or_error(await _ask(on, HTTPClient.METHOD_POST, "/api/keys", {"label": label}, here().get("token", "")))

## {people: [...], bots: [...]} or {error}.
static func ladder(on: Node) -> Dictionary:
	return _or_error(await _ask(on, HTTPClient.METHOD_GET, "/api/ladder", {}))

static func delete_key(on: Node, id: int) -> void:
	await _ask(on, HTTPClient.METHOD_DELETE, "/api/keys/%d" % id, {}, here().get("token", ""))

static func _or_error(r: Dictionary) -> Dictionary:
	return r if not r.is_empty() else {"error": "Can't reach the server."}

static func forget() -> void:
	Settings.data.account = {}
	Settings.save()

static func _enter(on: Node, path: String, name_: String, password: String) -> String:
	var server := Settings.server_url()
	var r := await _ask(on, HTTPClient.METHOD_POST, path, {"name": name_.strip_edges(), "password": password})
	if r.has("token"):
		Settings.data.account = {"name": r.name, "token": r.token, "server": server}
		Settings.save()
		return ""
	return r.get("error", "Can't reach the server.")

static func _ask(on: Node, method: int, path: String, body: Dictionary, token := "") -> Dictionary:
	var http := HTTPRequest.new()
	http.timeout = 15
	on.add_child(http)
	var headers := ["Content-Type: application/json"]
	if token != "":
		headers.append("Authorization: Bearer " + token)
	var base := Settings.server_url().trim_suffix("/ws").replace("ws://", "http://").replace("wss://", "https://")
	var out := {}
	if http.request(base + path, headers, method, "" if method == HTTPClient.METHOD_GET else JSON.stringify(body)) == OK:
		var reply: Array = await http.request_completed
		var data = JSON.parse_string(reply[3].get_string_from_utf8())
		if data is Dictionary:
			out = data
	http.queue_free()
	return out
