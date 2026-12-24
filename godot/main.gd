# The window: runs the core, passes its events to the screen that is open, and looks after
# what every screen shares (colours, text size, notches, the keyboard of a phone). All
# logic is in the Rust core; nothing here decides what happens in the game.
extends Control

const Style = preload("res://ui/style.gd")
const MenuScreen = preload("res://screens/menu.gd")
const GameScreen = preload("res://screens/game.gd")
const NarratorScreen = preload("res://screens/narrator.gd")
const Palette = preload("res://ui/palette.gd")
const Backdrop = preload("res://ui/backdrop.gdshader")
# Narrower than this (in points, not pixels), the layout is a phone's.
const COMPACT_BELOW := 760.0

var core = TalecraftCore.new()
var look := "dusk"
# The usual size of text: smaller on a computer, whose window shows more.
var text_size := 18 if OS.has_feature("mobile") else 16
var motion := true
var compact := false
# On a computer everything is done with the keys, and the bottom line says which.
var keyboard := not OS.has_feature("mobile")
var menu := {}
# Whether the player was about to make a scenario when they had to choose a narrator.
var make_after_setup := false
var screen: Control
var _safe := MarginContainer.new()
var _keys: Label
# What lies over the screen: each with what had the focus before.
var _overlays: Array[Dictionary] = []
var _backdrop := ColorRect.new()
var _toast: PanelContainer
var _look_file := "user://look.cfg"


func _ready() -> void:
	get_tree().quit_on_go_back = false
	_backdrop.set_anchors_preset(Control.PRESET_FULL_RECT)
	_backdrop.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_backdrop.material = ShaderMaterial.new()
	_backdrop.material.shader = Backdrop
	add_child(_backdrop)
	var frame := VBoxContainer.new()
	frame.set_anchors_preset(Control.PRESET_FULL_RECT)
	frame.add_theme_constant_override("separation", 0)
	add_child(frame)
	_safe.size_flags_vertical = Control.SIZE_EXPAND_FILL
	frame.add_child(_safe)
	var bottom := MarginContainer.new()
	for side: String in ["margin_left", "margin_right"]:
		bottom.add_theme_constant_override(side, 16)
	bottom.add_theme_constant_override("margin_bottom", 6)
	bottom.visible = keyboard
	bottom.z_index = 1 # also over what lies over the screen: it has its keys too
	frame.add_child(bottom)
	_keys = Label.new()
	_keys.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	_keys.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	bottom.add_child(_keys)
	get_viewport().gui_focus_changed.connect(func(_control: Control) -> void: show_keys())

	var folder := _folder()
	if not folder.is_empty():
		_look_file = folder.path_join("look.cfg")
	Style.dense(keyboard)
	var saved := ConfigFile.new()
	if saved.load(_look_file) == OK:
		look = saved.get_value("look", "colours", look)
		# Before version 2, every look kept 18, the usual size then, whatever was chosen.
		if saved.get_value("look", "version", 1) >= 2 or saved.get_value("look", "text_size", 18) != 18:
			text_size = saved.get_value("look", "text_size", text_size)
		motion = saved.get_value("look", "motion", motion)
	if not Style.LOOKS.has(look):
		look = "dusk"
	get_window().content_scale_factor = _scale()
	apply_look()
	resized.connect(_fit)
	_fit()

	var trouble: String = core.start(folder)
	open(MenuScreen.new())
	if not trouble.is_empty():
		toast(trouble)


# Where the core keeps everything: on a phone, in the app's own storage. `--folder=<dir>`
# (after `--`) is for tests.
func _folder() -> String:
	for argument in OS.get_cmdline_user_args():
		if argument.begins_with("--folder="):
			return argument.trim_prefix("--folder=")
	return OS.get_user_data_dir().path_join("talecraft") if OS.has_feature("mobile") else ""


# Phones pack three or four pixels into a point.
func _scale() -> float:
	if OS.has_feature("mobile"):
		return clampf(DisplayServer.screen_get_dpi() / 160.0, 1.0, 4.0)
	return maxf(1.0, DisplayServer.screen_get_scale())


func _process(_delta: float) -> void:
	while true:
		var json: String = core.poll()
		if json.is_empty():
			break
		_on_event(JSON.parse_string(json))
	if OS.has_feature("mobile"):
		_keep_clear()


func ask(what: Dictionary) -> void:
	var trouble: String = core.ask(JSON.stringify(what))
	if not trouble.is_empty():
		toast(trouble)


func _on_event(event: Dictionary) -> void:
	match event.event:
		"menu":
			menu = event
		"opened":
			open(GameScreen.new())
		"left":
			open(MenuScreen.new())
		"narrator_set":
			toast("Narrator: " + event.narrator)
			ask({"do": "menu"})
			open(MenuScreen.new())
			if make_after_setup:
				make_after_setup = false
				ask({"do": "new_scenario"})
	if event.event == "error" and not screen.has_method("on_error"):
		toast(event.text)
	screen.on_event(event)


func open(next: Control) -> void:
	if screen != null:
		_safe.remove_child(screen)
		screen.queue_free()
	screen = next
	screen.main = self
	_safe.add_child(screen)
	show_keys()
	if motion:
		screen.modulate.a = 0.0
		create_tween().tween_property(screen, "modulate:a", 1.0, 0.15)


func open_narrator() -> void:
	open(NarratorScreen.new())


func colours() -> Dictionary:
	return Style.LOOKS[look]


func apply_look() -> void:
	theme = Style.theme(look, text_size)
	var c := colours()
	RenderingServer.set_default_clear_color(c.ground)
	_keys.add_theme_color_override("font_color", c.soft)
	_keys.add_theme_font_size_override("font_size", int(text_size * 0.8))
	_backdrop.material.set_shader_parameter("ground", c.ground)
	_backdrop.material.set_shader_parameter("deep", c.deep)
	_backdrop.material.set_shader_parameter("glow", c.accent)
	_backdrop.material.set_shader_parameter("stars", 1.0 if look == "dusk" else 0.0)


# Changes the look, remembers it, and draws the open screen again.
func set_look(colours_name: String, size: int, with_motion: bool) -> void:
	look = colours_name
	text_size = clampi(size, 14, 30)
	motion = with_motion
	var saved := ConfigFile.new()
	saved.set_value("look", "colours", look)
	saved.set_value("look", "text_size", text_size)
	saved.set_value("look", "motion", motion)
	saved.set_value("look", "version", 2)
	saved.save(_look_file)
	apply_look()
	if screen.has_method("redraw"):
		screen.redraw()


func _fit() -> void:
	_backdrop.material.set_shader_parameter("area", size)
	var narrow := size.x < COMPACT_BELOW
	if narrow != compact:
		compact = narrow
		if screen != null and screen.has_method("redraw"):
			screen.redraw()


# Keeps clear of notches, rounded corners and the keyboard.
func _keep_clear() -> void:
	var window := Vector2(DisplayServer.window_get_size())
	var safe := Rect2(DisplayServer.get_display_safe_area())
	var per_point := get_window().content_scale_factor
	var keyboard := float(DisplayServer.virtual_keyboard_get_height())
	var margins := {
		"margin_left": safe.position.x,
		"margin_top": safe.position.y,
		"margin_right": maxf(0.0, window.x - safe.end.x),
		"margin_bottom": maxf(keyboard, window.y - safe.end.y),
	}
	for side: String in margins:
		var points := int(margins[side] / per_point)
		if _safe.get_theme_constant(side) != points:
			_safe.add_theme_constant_override(side, points)


func toast(text: String) -> void:
	if is_instance_valid(_toast):
		_toast.queue_free()
	var c := colours()
	_toast = PanelContainer.new()
	_toast.add_theme_stylebox_override("panel", Style.box(c.lifted, 12, c.accent))
	_toast.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_toast.add_child(Style.label(text, "body", c, text_size))
	_toast.custom_minimum_size.x = minf(size.x - 32.0, 520.0)
	add_child(_toast)
	_toast.set_anchors_and_offsets_preset(Control.PRESET_CENTER_TOP, Control.PRESET_MODE_MINSIZE, 24)
	var shown := _toast
	var tween := create_tween()
	tween.tween_interval(clampf(text.length() * 0.06, 3.0, 9.0))
	tween.tween_property(shown, "modulate:a", 0.0, 0.3)
	tween.tween_callback(shown.queue_free)


func _notification(what: int) -> void:
	# The game ends and is saved before the program does: its thread must not outlive it.
	if what == NOTIFICATION_WM_CLOSE_REQUEST or what == NOTIFICATION_PREDELETE:
		core.close()
	if what == NOTIFICATION_WM_GO_BACK_REQUEST and screen != null:
		if overlaid():
			close_overlay()
		else:
			screen.go_back()


# --- The keyboard ----------------------------------------------------------------------

func show_keys() -> void:
	if not keyboard or _keys == null or screen == null:
		return
	var top: Control = _overlays[-1].content if overlaid() else screen
	_keys.text = top.keys() if top.has_method("keys") else "↑ ↓ choose  ·  Enter do it  ·  Esc close"


# Gives a control the focus once the layout is done, if it is still there and nothing
# lies over it. Phones have no use for that: their keyboard would pop up.
func focus(control: Control) -> void:
	if keyboard and control != null:
		_focus_now.call_deferred(control.get_instance_id())


func _focus_now(id: int) -> void:
	var control := instance_from_id(id) as Control
	if control != null and control.is_inside_tree() and not overlaid():
		control.grab_focus()


func overlaid() -> bool:
	return not _overlays.is_empty()


# Puts something over the screen. Until it is closed, the focus can't leave it.
func overlay(content: Control, widest: float) -> void:
	var before := get_viewport().gui_get_focus_owner()
	_safe.focus_behavior_recursive = Control.FOCUS_BEHAVIOR_DISABLED
	var shade := ColorRect.new()
	shade.color = Color(colours().deep, 0.7)
	shade.set_anchors_preset(Control.PRESET_FULL_RECT)
	shade.gui_input.connect(func(event: InputEvent) -> void:
		if event is InputEventMouseButton and event.pressed:
			close_overlay())
	add_child(shade)
	var centre := CenterContainer.new()
	centre.mouse_filter = Control.MOUSE_FILTER_IGNORE
	centre.set_anchors_preset(Control.PRESET_FULL_RECT)
	shade.add_child(centre)
	content.custom_minimum_size.x = minf(size.x - 48.0, widest)
	centre.add_child(content)
	_overlays.append({"shade": shade, "content": content, "before": before})
	show_keys()


func close_overlay() -> void:
	if not overlaid():
		return
	var top: Dictionary = _overlays.pop_back()
	remove_child(top.shade)
	top.shade.queue_free()
	if overlaid():
		return
	_safe.focus_behavior_recursive = Control.FOCUS_BEHAVIOR_INHERITED
	if is_instance_valid(top.before) and top.before.is_inside_tree():
		focus(top.before)
	else:
		screen.focus_first()
	show_keys()


# Ctrl+K: all that can be done now, from the screen that is open.
func open_palette(looking_for := "") -> void:
	var items: Array = screen.everything()
	items.append(["Look: text size, colours, motion", "Ctrl+L", open_look])
	items.append(["Quit Talecraft", "Ctrl+Q", get_tree().quit])
	var palette := Palette.new()
	overlay(palette, 560.0)
	palette.setup(self, items)
	palette.look_for(looking_for)
	palette.focus_first()


func _input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed) or screen == null:
		return
	var ctrl: bool = event.is_command_or_control_pressed() and not event.alt_pressed
	if overlaid():
		if event.keycode != KEY_ESCAPE and not (ctrl and event.keycode in [KEY_K, KEY_L]):
			return
		close_overlay()
	elif ctrl and event.keycode == KEY_K:
		open_palette()
	elif ctrl and event.keycode == KEY_L:
		open_look()
	elif ctrl and event.keycode == KEY_Q:
		get_tree().quit()
	else:
		return
	get_viewport().set_input_as_handled()


# The look settings, over whatever is open.
func open_look() -> void:
	var panel := PanelContainer.new()
	overlay(panel, 420.0)
	_fill_look(panel, 4)


# Its buttons, with the focus on one of them.
func _fill_look(panel: PanelContainer, at: int) -> void:
	for child in panel.get_children():
		panel.remove_child(child)
		child.queue_free()
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_child(Style.label("Look", "heading", colours(), text_size))
	var row := HBoxContainer.new()
	column.add_child(row)
	var other := "parchment" if look == "dusk" else "dusk"
	var buttons: Array[Button] = []
	for choice: Array in [
		["A−", func() -> void: set_look(look, text_size - 2, motion)],
		["A+", func() -> void: set_look(look, text_size + 2, motion)],
		["Light: parchment" if look == "dusk" else "Dark: dusk", func() -> void: set_look(other, text_size, motion)],
		["Turn motion off" if motion else "Turn motion on", func() -> void: set_look(look, text_size, not motion)],
		["Done", close_overlay],
	]:
		var button := Button.new()
		var which := buttons.size()
		button.text = choice[0]
		button.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		button.pressed.connect(func() -> void:
			choice[1].call()
			if choice[0] != "Done":
				_fill_look(panel, which))
		(row if which < 2 else column).add_child(button)
		buttons.append(button)
	buttons[0].accessibility_name = "Smaller text"
	buttons[1].accessibility_name = "Larger text"
	buttons[4].theme_type_variation = "Primary"
	buttons[at].grab_focus()
