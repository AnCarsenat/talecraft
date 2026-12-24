# Everything that can be done, in one list: type to find it, Enter does it. Each line
# shows its own keys, so this is also where to look them up.
extends PanelContainer

const Style = preload("res://ui/style.gd")
# Long lists are for searching, not for scrolling.
const SHOWN := 60

var main: Control
# What it does, its keys (may be empty), and how.
var _items: Array = []
var _shown: Array = []
var _at := 0
var _find := LineEdit.new()
var _scroll := ScrollContainer.new()
var _list := VBoxContainer.new()


func setup(main_: Control, items: Array) -> void:
	main = main_
	_items = items
	var column := VBoxContainer.new()
	add_child(column)
	_find.placeholder_text = "What do you want to do?"
	_find.accessibility_name = _find.placeholder_text
	_find.custom_minimum_size.y = Style.TOUCH
	_find.text_changed.connect(func(_text: String) -> void: _fill())
	column.add_child(_find)
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_scroll.custom_minimum_size.y = clampf(main.size.y - 220.0, 120.0, 460.0)
	column.add_child(_scroll)
	_list.add_theme_constant_override("separation", 2)
	_list.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_scroll.add_child(_list)
	_fill()


# Starts with this typed, as if it had been.
func look_for(text: String) -> void:
	_find.text = text
	_find.caret_column = text.length()
	_fill()


func keys() -> String:
	return "↑ ↓ choose  ·  Enter do it  ·  type to find  ·  Esc close"


func focus_first() -> void:
	_find.grab_focus()


func _fill() -> void:
	for child in _list.get_children():
		_list.remove_child(child)
		child.queue_free()
	var words := _find.text.to_lower().split(" ", false)
	_shown = _items.filter(func(item: Array) -> bool:
		for word in words:
			if not item[0].to_lower().contains(word):
				return false
		return true).slice(0, SHOWN)
	for item: Array in _shown:
		var row := Button.new()
		row.text = item[0]
		row.alignment = HORIZONTAL_ALIGNMENT_LEFT
		row.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		row.focus_mode = Control.FOCUS_NONE
		row.custom_minimum_size.y = Style.TOUCH
		row.pressed.connect(_do.bind(item))
		_list.add_child(row)
		var shortcut := Style.label(item[1], "small", main.colours(), main.text_size)
		shortcut.autowrap_mode = TextServer.AUTOWRAP_OFF
		shortcut.mouse_filter = Control.MOUSE_FILTER_IGNORE
		shortcut.horizontal_alignment = HORIZONTAL_ALIGNMENT_RIGHT
		shortcut.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
		shortcut.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		shortcut.offset_right = -12
		row.add_child(shortcut)
	if _shown.is_empty():
		_list.add_child(Style.label("Nothing like that.", "soft", main.colours(), main.text_size))
	_choose(0)


func _choose(which: int) -> void:
	_at = clampi(which, 0, maxi(0, _shown.size() - 1))
	for i in _shown.size():
		var row: Button = _list.get_child(i)
		row.theme_type_variation = "Chosen" if i == _at else "Quiet"
		if i == _at:
			_scroll.ensure_control_visible.call_deferred(row)


func _do(item: Array) -> void:
	main.close_overlay()
	item[2].call()


func _input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed):
		return
	var window := get_viewport() # what the key does can close this
	match event.keycode:
		KEY_UP:
			_choose(_at - 1 if _at > 0 else _shown.size() - 1)
		KEY_DOWN:
			_choose(_at + 1 if _at + 1 < _shown.size() else 0)
		KEY_PAGEUP:
			_choose(_at - 8)
		KEY_PAGEDOWN:
			_choose(_at + 8)
		KEY_TAB:
			pass
		KEY_ENTER, KEY_KP_ENTER:
			if not _shown.is_empty() and not event.echo:
				_do(_shown[_at])
		_:
			return
	window.set_input_as_handled()
