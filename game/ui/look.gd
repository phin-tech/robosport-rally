class_name Look
extends RefCounted
## Colours, type and stock controls: a factory floor under work lights, and punched cards.

const INK := Color("1d252b")
const PANEL := Color("29343c")
const PANEL_UP := Color("384650")
const EDGE := Color("52636e")
const CARD := Color("f3e9d0")
const CARD_DIM := Color("cabfa6")
const TEXT := Color("f3ede0")
const MUTED := Color("a9b6bd")
const SAFETY := Color("ee6a2c")
const GOOD := Color("58b368")
const BAD := Color("e0493a")
const TEAM := [Color("e04a3a"), Color("3f86e0"), Color("efb02e"), Color("37a878")]
const TEAM_NAMES := ["Red", "Blue", "Yellow", "Green"]

static var _theme: Theme
static var bold: Font = load("res://assets/fonts/BarlowCondensed-Bold.ttf")
static var semi: Font = load("res://assets/fonts/BarlowCondensed-SemiBold.ttf")

static func box(fill: Color, radius := 6, pad := 12, border := 0, edge := EDGE) -> StyleBoxFlat:
	var b := StyleBoxFlat.new()
	b.bg_color = fill
	b.set_corner_radius_all(radius)
	b.set_content_margin_all(pad)
	b.set_border_width_all(border)
	b.border_color = edge
	return b

static func theme() -> Theme:
	if _theme:
		return _theme
	var t := Theme.new()
	t.default_font = semi
	t.default_font_size = 20
	t.set_color("font_color", "Label", TEXT)
	for c in ["Button", "OptionButton"]:
		t.set_stylebox("normal", c, _btn(PANEL_UP))
		t.set_stylebox("hover", c, _btn(PANEL_UP.lightened(0.12)))
		t.set_stylebox("pressed", c, _btn(PANEL_UP.darkened(0.2)))
		t.set_stylebox("disabled", c, _btn(Color(PANEL_UP, 0.35)))
		t.set_stylebox("focus", c, _focus())
		for k in ["font_color", "font_hover_color", "font_pressed_color", "font_focus_color", "font_hover_pressed_color"]:
			t.set_color(k, c, TEXT)
		t.set_color("font_disabled_color", c, Color(MUTED, 0.6))
	t.set_stylebox("normal", "LineEdit", _btn(INK, EDGE))
	t.set_stylebox("focus", "LineEdit", _btn(INK, SAFETY))
	t.set_color("font_color", "LineEdit", TEXT)
	t.set_color("font_placeholder_color", "LineEdit", Color(MUTED, 0.7))
	t.set_stylebox("panel", "PanelContainer", box(PANEL, 8, 18))
	t.set_stylebox("panel", "PopupMenu", box(PANEL_UP, 6, 8, 1))
	t.set_stylebox("hover", "PopupMenu", box(SAFETY, 4, 4))
	t.set_color("font_color", "PopupMenu", TEXT)
	t.set_constant("v_separation", "PopupMenu", 8)
	t.set_stylebox("panel", "TooltipPanel", box(INK, 4, 8, 1))
	t.set_color("font_color", "TooltipLabel", TEXT)
	t.set_font_size("font_size", "TooltipLabel", 18)
	t.set_constant("separation", "HBoxContainer", 10)
	t.set_constant("separation", "VBoxContainer", 10)
	_theme = t
	return t

static func _btn(fill: Color, edge := Color.TRANSPARENT) -> StyleBoxFlat:
	var b := box(fill, 6, 8, 2 if edge.a > 0 else 0, edge)
	b.content_margin_left = 14
	b.content_margin_right = 14
	return b

static func _focus() -> StyleBoxFlat:
	var b := box(Color.TRANSPARENT, 6, 0, 2, CARD)
	b.draw_center = false
	return b

static func label(text: String, size := 20, colour := TEXT, heavy := false) -> Label:
	var l := Label.new()
	l.text = text
	l.add_theme_font_size_override("font_size", size)
	l.add_theme_color_override("font_color", colour)
	if heavy:
		l.add_theme_font_override("font", bold)
	return l

static func para(text: String, width: float, size := 20, colour := MUTED) -> Label:
	var l := label(text, size, colour)
	l.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	l.custom_minimum_size.x = width
	return l

static func button(text: String, on_press: Callable, main := false, size := 20) -> Button:
	var b := Button.new()
	b.text = text
	b.add_theme_font_size_override("font_size", size)
	if main:
		b.add_theme_font_override("font", bold)
		b.add_theme_stylebox_override("normal", _btn(SAFETY))
		b.add_theme_stylebox_override("hover", _btn(SAFETY.lightened(0.12)))
		b.add_theme_stylebox_override("pressed", _btn(SAFETY.darkened(0.15)))
		for k in ["font_color", "font_hover_color", "font_pressed_color", "font_focus_color"]:
			b.add_theme_color_override(k, INK)
	b.pressed.connect(func():
		Sfx.play("click", -12)
		on_press.call())
	return b

static func options(items: Array, chosen: int, on_pick: Callable) -> OptionButton:
	var o := OptionButton.new()
	for i in items:
		o.add_item(i)
	o.selected = chosen
	o.item_selected.connect(on_pick)
	return o

static func row(children: Array, gap := 10) -> HBoxContainer:
	var h := HBoxContainer.new()
	h.add_theme_constant_override("separation", gap)
	for c in children:
		h.add_child(c)
	return h

static func col(children: Array, gap := 10) -> VBoxContainer:
	var v := VBoxContainer.new()
	v.add_theme_constant_override("separation", gap)
	for c in children:
		v.add_child(c)
	return v

static func grow(c: Control) -> Control:
	c.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return c

static func panel(child: Control) -> PanelContainer:
	var p := PanelContainer.new()
	p.add_child(child)
	return p

## A panel in the middle of the screen, scrolling if the window is short.
static func page(child: Control) -> Control:
	var c := CenterContainer.new()
	c.set_anchors_preset(Control.PRESET_FULL_RECT)
	c.add_child(panel(child))
	return c

static func fill(c: Control) -> Control:
	c.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	return c

static func clear(c: Node) -> void:
	for k in c.get_children():
		c.remove_child(k)
		k.queue_free()
