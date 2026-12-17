# A panel to press: a scenario, a save, a provider. Works with mouse, finger and keyboard.
extends PanelContainer

signal pressed

# Farther than this, a finger scrolls.
const SLIP := 12.0

var disabled := false
var _marked := false
var _normal: StyleBox
var _lit: StyleBox
var _down := Vector2.INF


func setup(normal: StyleBox, lit: StyleBox, what: String) -> void:
	_normal = normal
	# A thick edge: a thin one in the same colour only says that a card matters.
	_lit = lit.duplicate()
	_lit.set_border_width_all(3)
	add_theme_stylebox_override("panel", _normal)
	focus_mode = Control.FOCUS_ALL
	mouse_filter = Control.MOUSE_FILTER_PASS
	mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	accessibility_name = what
	size_flags_horizontal = Control.SIZE_EXPAND_FILL
	mouse_entered.connect(_light.bind(true))
	mouse_exited.connect(_light.bind(false))
	focus_entered.connect(_light.bind(true))
	focus_exited.connect(_light.bind(false))


# Shows that Enter would take this one, though something else has the focus.
func mark(on: bool) -> void:
	_marked = on
	_light(on)


func _light(on: bool) -> void:
	add_theme_stylebox_override("panel", _lit if (on or _marked) and not disabled else _normal)


func _gui_input(event: InputEvent) -> void:
	if disabled:
		return
	if event.is_action_pressed("ui_accept"):
		accept_event()
		pressed.emit()
	elif event is InputEventMouseButton and event.button_index == MOUSE_BUTTON_LEFT:
		if event.pressed:
			_down = event.global_position
		elif _down.distance_to(event.global_position) < SLIP:
			_down = Vector2.INF
			pressed.emit()
