class_name RobotView
extends Node3D
## One robot, built from simple shapes. It faces -Z, which is north on the board.

var kind: int
var seat: int
var body := Node3D.new()
var ring: MeshInstance3D
var stance := ""
var _shield: MeshInstance3D
var _t := randf() * 10.0

func _init(k: int, s: int) -> void:
	kind = k
	seat = s

func _ready() -> void:
	add_child(body)
	var team: Color = Look.TEAM[seat]
	var paint := mat(team)
	var trim := mat(team.darkened(0.35))
	var dark := mat(Color("2b3238"))
	var pale := mat(Color("e9e2d0"))
	var eye := glow(Color("fff3b8"), 1.6)
	match kind:
		0: # Scout: a low wedge on two big wheels
			_box(Vector3(0.40, 0.16, 0.52), Vector3(0, 0.24, 0), paint)
			_box(Vector3(0.30, 0.14, 0.24), Vector3(0, 0.38, 0.06), pale)
			_box(Vector3(0.24, 0.07, 0.03), Vector3(0, 0.39, -0.07), eye)
			for x in [-0.25, 0.25]:
				_wheel(0.19, 0.10, Vector3(x, 0.19, 0.08), dark)
			_wheel(0.09, 0.12, Vector3(0, 0.09, -0.22), dark)
			_box(Vector3(0.02, 0.3, 0.02), Vector3(0.11, 0.55, 0.16), dark)
			_ball(0.035, Vector3(0.11, 0.71, 0.16), glow(Look.SAFETY, 1.5))
		1: # Trooper: upright, two legs, a rifle arm
			for x in [-0.12, 0.12]:
				_box(Vector3(0.13, 0.24, 0.15), Vector3(x, 0.14, 0), dark)
				_box(Vector3(0.16, 0.07, 0.26), Vector3(x, 0.04, -0.03), trim)
			_box(Vector3(0.42, 0.32, 0.30), Vector3(0, 0.42, 0), paint)
			_box(Vector3(0.24, 0.16, 0.04), Vector3(0, 0.43, -0.16), pale)
			_box(Vector3(0.26, 0.20, 0.24), Vector3(0, 0.70, 0), pale)
			_box(Vector3(0.20, 0.06, 0.03), Vector3(0, 0.71, -0.125), eye)
			_box(Vector3(0.10, 0.12, 0.42), Vector3(0.28, 0.44, -0.12), dark)
			_box(Vector3(0.10, 0.24, 0.14), Vector3(-0.27, 0.40, 0), trim)
		2: # Heavy: tracks, a wide hull and a mortar
			for x in [-0.29, 0.29]:
				_box(Vector3(0.17, 0.22, 0.70), Vector3(x, 0.13, 0), dark)
				_box(Vector3(0.19, 0.05, 0.56), Vector3(x, 0.25, 0), trim)
			_box(Vector3(0.46, 0.24, 0.58), Vector3(0, 0.30, 0), paint)
			_box(Vector3(0.32, 0.18, 0.28), Vector3(0, 0.50, -0.10), pale)
			_box(Vector3(0.24, 0.06, 0.03), Vector3(0, 0.51, -0.245), eye)
			var tube := _tube(0.10, 0.44, Vector3(0, 0.60, 0.18), dark)
			tube.rotation_degrees.x = -40
	# A wedge on the floor shows which way it faces, whatever the camera angle.
	var nose := PrismMesh.new()
	nose.size = Vector3(0.26, 0.15, 0.02)
	var n := _mesh(nose, Vector3(0, 0.02, -0.43), glow(team.lightened(0.25), 0.5))
	n.rotation_degrees.x = -90
	var torus := TorusMesh.new()
	torus.inner_radius = 0.42
	torus.outer_radius = 0.47
	ring = _mesh(torus, Vector3(0, 0.03, 0), glow(Color.WHITE, 0.8))
	ring.scale.y = 0.3
	ring.visible = false
	var ball := SphereMesh.new()
	ball.radius = 0.56
	ball.height = 1.12
	var sm := StandardMaterial3D.new()
	sm.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	sm.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	sm.albedo_color = Color(0.6, 0.9, 1.0, 0.28)
	_shield = _mesh(ball, Vector3(0, 0.35, 0), sm)
	_shield.visible = false

func _process(dt: float) -> void:
	_t += dt
	body.position.y = 0.012 * sin(_t * 5.0)

func set_stance(s: String) -> void:
	stance = s
	_shield.visible = s == "brace"

static func mat(c: Color) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.albedo_color = c
	m.roughness = 0.75
	return m

static func glow(c: Color, energy: float) -> StandardMaterial3D:
	var m := mat(c)
	m.emission_enabled = true
	m.emission = c
	m.emission_energy_multiplier = energy
	return m

func _mesh(mesh: Mesh, at: Vector3, m: Material) -> MeshInstance3D:
	var i := MeshInstance3D.new()
	i.mesh = mesh
	i.position = at
	i.material_override = m
	body.add_child(i)
	return i

func _box(size: Vector3, at: Vector3, m: Material) -> MeshInstance3D:
	var b := BoxMesh.new()
	b.size = size
	return _mesh(b, at, m)

func _ball(r: float, at: Vector3, m: Material) -> MeshInstance3D:
	var b := SphereMesh.new()
	b.radius = r
	b.height = r * 2
	return _mesh(b, at, m)

func _tube(r: float, length: float, at: Vector3, m: Material) -> MeshInstance3D:
	var c := CylinderMesh.new()
	c.top_radius = r
	c.bottom_radius = r
	c.height = length
	c.radial_segments = 14
	return _mesh(c, at, m)

func _wheel(r: float, width: float, at: Vector3, m: Material) -> void:
	_tube(r, width, at, m).rotation_degrees.z = 90
