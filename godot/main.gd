# The window: runs the core, passes its events to the screen that is open, and looks after
# what every screen shares (colours, text size, notches, the keyboard of a phone). All
# logic is in the Rust core; nothing here decides what happens in the game.
extends Control

const Style = preload("res://ui/style.gd")
const MenuScreen = preload("res://screens/menu.gd")
const GameScreen = preload("res://screens/game.gd")
const NarratorScreen = preload("res://screens/narrator.gd")
const Backdrop = preload("res://ui/backdrop.gdshader")
# Narrower than this (in points, not pixels), the layout is a phone's.
const COMPACT_BELOW := 760.0

var core = TalecraftCore.new()
var look := "dusk"
var text_size := 18
var motion := true
var compact := false
var menu := {}
# Whether the player was about to make a scenario when they had to choose a narrator.
var make_after_setup := false
var screen: Control
var _safe := MarginContainer.new()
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
	_safe.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(_safe)

	var folder := _folder()
	if not folder.is_empty():
		_look_file = folder.path_join("look.cfg")
	var saved := ConfigFile.new()
	if saved.load(_look_file) == OK:
		look = saved.get_value("look", "colours", look)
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
	if what == NOTIFICATION_WM_GO_BACK_REQUEST and screen != null:
		screen.go_back()


# The look settings, over whatever is open.
func open_look() -> void:
	var c := colours()
	var shade := ColorRect.new()
	shade.color = Color(c.deep, 0.7)
	shade.set_anchors_preset(Control.PRESET_FULL_RECT)
	add_child(shade)
	var centre := CenterContainer.new()
	centre.set_anchors_preset(Control.PRESET_FULL_RECT)
	shade.add_child(centre)
	var panel := PanelContainer.new()
	panel.custom_minimum_size.x = minf(size.x - 48.0, 420.0)
	centre.add_child(panel)
	var column := VBoxContainer.new()
	panel.add_child(column)
	column.add_child(Style.label("Look", "heading", c, text_size))

	var row := HBoxContainer.new()
	column.add_child(row)
	for step in [["A−", -2], ["A+", 2]]:
		var button := Button.new()
		button.text = step[0]
		button.accessibility_name = "Smaller text" if step[1] < 0 else "Larger text"
		button.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
		button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		button.pressed.connect(func() -> void:
			set_look(look, text_size + step[1], motion)
			shade.queue_free()
			open_look())
		row.add_child(button)
	var colours_button := Button.new()
	colours_button.text = "Light: parchment" if look == "dusk" else "Dark: dusk"
	colours_button.custom_minimum_size.y = Style.TOUCH
	colours_button.pressed.connect(func() -> void:
		set_look("parchment" if look == "dusk" else "dusk", text_size, motion)
		shade.queue_free()
		open_look())
	column.add_child(colours_button)
	var motion_button := Button.new()
	motion_button.text = "Turn motion off" if motion else "Turn motion on"
	motion_button.custom_minimum_size.y = Style.TOUCH
	motion_button.pressed.connect(func() -> void:
		set_look(look, text_size, not motion)
		shade.queue_free()
		open_look())
	column.add_child(motion_button)
	var done := Button.new()
	done.text = "Done"
	done.theme_type_variation = "Primary"
	done.custom_minimum_size.y = Style.TOUCH
	done.pressed.connect(shade.queue_free)
	column.add_child(done)
	done.grab_focus.call_deferred()
