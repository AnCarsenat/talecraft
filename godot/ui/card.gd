# A panel to press: a scenario, a save, a provider. Works with mouse, finger and keyboard.
extends PanelContainer

signal pressed

# Farther than this, a finger scrolls.
const SLIP := 12.0

var disabled := false
var _normal: StyleBox
var _lit: StyleBox
var _down := Vector2.INF


func setup(normal: StyleBox, lit: StyleBox, what: String) -> void:
	_normal = normal
	_lit = lit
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


func _light(on: bool) -> void:
	add_theme_stylebox_override("panel", _lit if on and not disabled else _normal)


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
