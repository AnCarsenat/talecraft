# The game. A wide window has the panels beside it; on a phone they slide in. What can be
# done here and now is there to tap, so nobody has to type commands.
extends Control

const Style = preload("res://ui/style.gd")
const Prose = preload("res://ui/prose.gd")
const PANEL_WIDTH := 280.0
# What scripts call the keys that have no letter.
const KEY_NAMES := {
	KEY_LEFT: "left", KEY_RIGHT: "right", KEY_UP: "up", KEY_DOWN: "down",
	KEY_SPACE: "space", KEY_ENTER: "enter",
}
# How tall the input box grows before it scrolls.
const ENTRY_LINES := 5
# How they are shown on buttons.
const KEY_SIGNS := {"left": "←", "right": "→", "up": "↑", "down": "↓", "space": "Space", "enter": "Enter"}
# What can be asked for at any time: what it says, the line it says, its keys.
const COMMANDS := [
	["Go on", "/continue", "Ctrl+Enter"],
	["What happened so far", "/recap", ""],
	["Tell the last turn again", "/retry", "Ctrl+R"],
	["Other version", "/alt", "Alt+→"],
	["Take it back", "/undo", "Ctrl+Z"],
	["Give me a hint", "/hint", ""],
	["Draw what just happened", "/illustrate", ""],
	["Draw this place", "/illustrate scene", ""],
	["All commands", "/help", "F1"],
]
# How the input line starts: what it says, its prefix, what it does.
const VOICES := [
	["Act", "", "Say or do something"],
	["Direct", "@ ", "Change the story or its rules"],
	["Ask", "? ", "Ask the narrator something"],
	["Narrate", "~ ", "Write a piece of the story yourself"],
]

var main: Control
var _title := ""
var _entries: Array = []
var _screen := {}
var _busy := false
var _can_stop := false
var _voice := 0
var _picked := ""
var _typed: Array[String] = []
var _recall := -1
# What was being typed before going back to earlier lines.
var _draft := ""
# The suggestion Enter takes, and the text they are for.
var _chosen := 0
var _suggested_for := ""
var _follow := true

var _scroll: ScrollContainer
var _story: VBoxContainer
var _live: RichTextLabel
# The newest picture, beside a script's screen, and the same one in the story. Only one of
# them shows.
var _scene: TextureRect
var _newest: TextureRect
# Pictures hidden (F3): each is then a line in the story. A new picture shows them again.
var _pictures_hidden := false
# What the bar, the actions and the line take of the height, once laid out.
var _rest := 0.0
var _bar_height := 56.0
var _top: HBoxContainer
var _choices: VBoxContainer
var _tray: HBoxContainer
var _tray_scroll: ScrollContainer
var _suggest: PanelContainer
var _entry: TextEdit
var _voice_button: Button
var _send: Button
var _status: Label
var _drawer: Control
var _side: VBoxContainer
var _more: PopupMenu
var _heading: Label
var _bar_row: HBoxContainer
# Shows which part of the screen the keys are in, where it has no look of its own.
var _ring: Panel
# A script's screen: its text, its keys to tap, and its clock.
var _canvas: VBoxContainer
var _canvas_panel: PanelContainer
# Its size in characters.
var _canvas_cells := Vector2i.ONE
# Whether the line was used last, and not a script's screen: it gets the focus back.
var _writing := false
var _canvas_text: RichTextLabel
var _canvas_keys: HFlowContainer
var _clock := Timer.new()
var _ticking := false


func _ready() -> void:
	size_flags_horizontal = Control.SIZE_EXPAND_FILL
	size_flags_vertical = Control.SIZE_EXPAND_FILL
	_clock.timeout.connect(_tick)
	resized.connect(_fit_top)
	add_child(_clock)
	redraw()


func on_event(event: Dictionary) -> void:
	match event.event:
		"opened":
			_entries = event.screen.entries
			_take(event.screen)
			redraw()
		"busy":
			_set_busy(true, event.can_stop, event.what)
		"live":
			_show_live(event.text)
		"said":
			_set_busy(false, false, "")
			_drop_live()
			if event.screen.fresh:
				_entries = []
				for child in _story.get_children():
					child.queue_free()
				_newest = null
			_take(event.screen)
			for line: Dictionary in event.screen.entries:
				_entries.append(line)
				_add(line)
			_show_around()
		"played":
			_ticking = false
			_screen = event.screen
			for line: Dictionary in event.screen.entries:
				_entries.append(line)
				_add(line)
			_show_canvas()
			_show_tray()
			_fill_panels(_side)
			if get_viewport().gui_get_focus_owner() == null:
				focus_first()
		"completions":
			if event.text == _entry.text:
				_show_suggestions(event.items)
		"error":
			_set_busy(false, false, "")


func _take(screen: Dictionary) -> void:
	_screen = screen
	_title = screen.get("title", _title)
	if _heading != null:
		_heading.text = _title
	_picked = ""


# Builds everything again: after a turn of the phone, or another look.
func redraw() -> void:
	var typed := _entry.text if _entry != null else ""
	for child in get_children():
		if child != _clock:
			child.queue_free()
	_live = null
	_drawer = null
	var c: Dictionary = main.colours()

	var frame := VBoxContainer.new()
	frame.set_anchors_preset(Control.PRESET_FULL_RECT)
	frame.add_theme_constant_override("separation", 0)
	add_child(frame)
	var bar := _bar(c)
	frame.add_child(bar)
	_bar_height = bar.get_combined_minimum_size().y

	var body := HBoxContainer.new()
	body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	body.add_theme_constant_override("separation", 0)
	frame.add_child(body)
	var main_column := VBoxContainer.new()
	main_column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	body.add_child(main_column)
	_side = VBoxContainer.new()
	if not main.compact:
		var edge := MarginContainer.new()
		edge.custom_minimum_size.x = PANEL_WIDTH
		for side: String in ["margin_right", "margin_bottom"]:
			edge.add_theme_constant_override(side, 16)
		edge.add_child(_side)
		body.add_child(edge)

	_newest = null
	var top := HBoxContainer.new()
	_top = top
	top.add_theme_constant_override("separation", 16)
	var screen_box := _canvas_box()
	screen_box.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	top.add_child(screen_box)
	_scene = TextureRect.new()
	_scene.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	_scene.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	_scene.size_flags_vertical = Control.SIZE_SHRINK_BEGIN
	_scene.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	_scene.gui_input.connect(_on_picture.bind(_scene))
	_scene.focus_mode = Control.FOCUS_ALL if main.keyboard else Control.FOCUS_NONE
	_scene.hide()
	var close := Button.new()
	close.text = "×"
	close.tooltip_text = "Hide pictures (F3)"
	close.accessibility_name = "Hide pictures"
	close.theme_type_variation = "Chip"
	close.focus_mode = Control.FOCUS_NONE
	close.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
	close.set_anchors_and_offsets_preset(Control.PRESET_TOP_RIGHT, Control.PRESET_MODE_MINSIZE, 6)
	close.pressed.connect(_toggle_picture)
	_scene.add_child(close)
	top.add_child(_scene)
	main_column.add_child(_margins(top, 0))
	_scroll = ScrollContainer.new()
	_scroll.focus_mode = Control.FOCUS_ALL if main.keyboard else Control.FOCUS_NONE
	_scroll.accessibility_name = "The story"
	_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_scroll.get_v_scroll_bar().changed.connect(_stay_at_end)
	# The story's height is known after the layout: the screen above may have to give some.
	_scroll.resized.connect(_fit_top_again)
	_scroll.get_v_scroll_bar().value_changed.connect(_look_where)
	main_column.add_child(_scroll)
	_story = VBoxContainer.new()
	_story.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_story.add_theme_constant_override("separation", 18)
	var page := _margins(_story, 12)
	page.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_scroll.add_child(page)

	_choices = VBoxContainer.new()
	_choices.add_theme_constant_override("separation", 8)
	main_column.add_child(_margins(_choices, 0))
	_tray_scroll = ScrollContainer.new()
	_tray_scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_tray_scroll.follow_focus = true
	_tray_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_SHOW_NEVER
	_tray_scroll.custom_minimum_size.y = Style.TOUCH
	_tray = HBoxContainer.new()
	_tray.add_theme_constant_override("separation", 8)
	_tray_scroll.add_child(_tray)
	main_column.add_child(_margins(_tray_scroll, 0))
	_suggest = PanelContainer.new()
	_suggest.hide()
	main_column.add_child(_margins(_suggest, 0))
	main_column.add_child(_margins(_input_row(c), 8))

	for line: Dictionary in _entries:
		_add(line, true)
	_follow = true
	_show_around()
	_entry.text = typed
	_ring = Panel.new()
	var ring := Style.box(Color.TRANSPARENT, 10, c.accent)
	ring.set_border_width_all(2)
	_ring.add_theme_stylebox_override("panel", ring)
	_ring.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_ring.top_level = true
	_ring.hide()
	add_child(_ring)
	_set_busy(_busy, _can_stop, _status.text)


func _bar(c: Dictionary) -> Control:
	var bar := HBoxContainer.new()
	_bar_row = bar
	var leave := _quiet("‹ Leave", go_back)
	bar.add_child(leave)
	var title := Style.label(_title, "heading", c, main.text_size)
	title.autowrap_mode = TextServer.AUTOWRAP_OFF
	title.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	bar.add_child(title)
	_heading = title
	if main.compact:
		bar.add_child(_quiet("You", _open_drawer))
	var more := MenuButton.new()
	more.text = "More"
	more.flat = false
	more.theme_type_variation = "Quiet"
	# A menu button takes no focus of its own: with the keys, it must.
	more.focus_mode = Control.FOCUS_ALL
	more.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
	_more = more.get_popup()
	for command: Array in COMMANDS:
		_more.add_item(command[0] + ("   " + command[2] if main.keyboard and command[2] else ""))
	_more.add_item("Hide pictures" + ("   F3" if main.keyboard else ""))
	_more.add_item("Look")
	_more.index_pressed.connect(func(index: int) -> void:
		if index == COMMANDS.size():
			_toggle_picture()
		elif index == COMMANDS.size() + 1:
			main.open_look()
		else:
			_say(COMMANDS[index][1]))
	bar.add_child(more)
	return _margins(bar, 4)


func _input_row(c: Dictionary) -> Control:
	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 4)
	_status = Style.label("", "small", c, main.text_size)
	column.add_child(_status)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 8)
	column.add_child(row)
	_voice_button = Button.new()
	_voice_button.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
	_voice_button.pressed.connect(func() -> void: _set_voice((_voice + 1) % VOICES.size()))
	row.add_child(_voice_button)
	_entry = TextEdit.new()
	_entry.wrap_mode = TextEdit.LINE_WRAPPING_BOUNDARY
	_entry.custom_minimum_size.y = Style.TOUCH
	_entry.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_entry.accessibility_name = "What you say or do"
	_entry.text_changed.connect(func() -> void: _on_typed(_entry.text))
	_entry.focus_entered.connect(func() -> void: _writing = true)
	for changed: Signal in [_entry.text_changed, _entry.text_set, _entry.resized]:
		changed.connect(_fit_entry)
	row.add_child(_entry)
	_send = Button.new()
	_send.theme_type_variation = "Primary"
	_send.custom_minimum_size = Vector2(72, Style.TOUCH)
	_send.pressed.connect(func() -> void:
		if _busy:
			main.core.stop()
		else:
			_submit())
	row.add_child(_send)
	_set_voice(_voice)
	return column


func _margins(inside: Control, vertical: int) -> MarginContainer:
	var margin := MarginContainer.new()
	var side := 12 if main.compact else Style.room(24)
	for name_: String in ["margin_left", "margin_right"]:
		margin.add_theme_constant_override(name_, side)
	for name_: String in ["margin_top", "margin_bottom"]:
		margin.add_theme_constant_override(name_, Style.room(vertical))
	margin.add_child(inside)
	return margin


func _quiet(text: String, pressed: Callable) -> Button:
	var button := Button.new()
	button.text = text
	button.theme_type_variation = "Quiet"
	button.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
	button.pressed.connect(pressed)
	return button


func keys() -> String:
	var tab := "Tab next part  ·  "
	match _region_of(get_viewport().gui_get_focus_owner()):
		Region.STORY:
			return "↑ ↓ scroll  ·  Home End start, end  ·  %sEsc back" % tab
		Region.PICTURE:
			return "Enter show it large  ·  F3 hide pictures  ·  %sEsc back" % tab
		Region.PANELS:
			return "↑ ↓ choose  ·  Enter what can be done with it  ·  %sEsc back" % tab
		Region.BAR:
			return "← → choose  ·  Enter do it  ·  %sEsc back" % tab
	if _suggest.visible:
		return "↑ ↓ choose  ·  Tab complete  ·  Enter take it  ·  Esc close"
	if get_viewport().gui_get_focus_owner() in _targets():
		return "← → choose  ·  Enter do it  ·  %sEsc or type: back to the line" % tab
	if _busy:
		return "Esc stop" if _can_stop else ""
	if _canvas.visible and _canvas_panel.has_focus():
		return "the keys above play  ·  Enter write a line  ·  %sCtrl+K everything  ·  Esc leave" % tab
	if _canvas.visible:
		return "Enter send  ·  Esc back to the game's keys  ·  %s↑ earlier lines  ·  Ctrl+K everything" % tab
	return "Enter send  ·  %s↑ earlier lines  ·  PgUp scroll  ·  / commands  ·  Ctrl+K everything  ·  Esc leave" % tab


# --- The parts of the screen, for the keys ---------------------------------------------
# Tab and F6 go from part to part, Shift with them back; the arrows move inside one.

enum Region { NONE, LINE, ACTIONS, SCREEN, PICTURE, STORY, PANELS, BAR }

const REGIONS := [Region.LINE, Region.ACTIONS, Region.SCREEN, Region.PICTURE, Region.STORY, Region.PANELS, Region.BAR]


func _region_of(control: Control) -> Region:
	if control == null:
		return Region.NONE
	if control == _entry:
		return Region.LINE
	if control in _targets():
		return Region.ACTIONS
	if control == _canvas_panel:
		return Region.SCREEN
	if control == _scene or (control is TextureRect and _story.is_ancestor_of(control)):
		return Region.PICTURE
	if control == _scroll:
		return Region.STORY
	if control.is_in_group("panel_lines"):
		return Region.PANELS
	if _bar_row != null and _bar_row.is_ancestor_of(control):
		return Region.BAR
	return Region.NONE


# Where the keys go in a part, if it is there now.
func _door(region: Region) -> Control:
	match region:
		Region.LINE:
			return _entry
		Region.ACTIONS:
			var targets := _targets()
			return null if targets.is_empty() else targets[0]
		Region.SCREEN:
			return _canvas_panel if _canvas.visible else null
		Region.PICTURE:
			if _scene.visible:
				return _scene
			return _newest if is_instance_valid(_newest) and _newest.visible else null
		Region.STORY:
			return _scroll
		Region.PANELS:
			var lines := _panel_lines()
			return null if lines.is_empty() else lines[0]
		Region.BAR:
			return _bar_row.get_child(0)
	return null


func _panel_lines() -> Array[Node]:
	var lines: Array[Node] = []
	for line in get_tree().get_nodes_in_group("panel_lines"):
		if line.is_visible_in_tree() and is_ancestor_of(line):
			lines.append(line)
	return lines


func _next_region(step: int) -> void:
	var now := _region_of(get_viewport().gui_get_focus_owner())
	var at := maxi(0, REGIONS.find(now))
	for i in range(1, REGIONS.size() + 1):
		var region: Region = REGIONS[posmod(at + step * i, REGIONS.size())]
		# On a phone-sized window the panels are in a drawer: open it to go there.
		if region == Region.PANELS and main.compact and _drawer == null and not _screen.get("panels", []).is_empty():
			_open_drawer()
			await get_tree().process_frame
		var door := _door(region)
		if door != null:
			door.grab_focus()
			return


# A key in the story, on a picture, a panel's line or the bar. Returns whether that was all.
func _region_key(event: InputEventKey, region: Region, focused: Control) -> bool:
	match region:
		Region.STORY:
			var line: float = main.text_size * 1.6
			match event.keycode:
				KEY_UP:
					_scroll.scroll_vertical -= int(line * 3)
				KEY_DOWN:
					_scroll.scroll_vertical += int(line * 3)
				KEY_HOME:
					_scroll.scroll_vertical = 0
				KEY_END:
					_scroll.scroll_vertical = int(_scroll.get_v_scroll_bar().max_value)
				_:
					return false
		Region.PICTURE:
			if event.keycode in [KEY_ENTER, KEY_KP_ENTER, KEY_SPACE]:
				_enlarge(focused as TextureRect)
			else:
				return false
		Region.PANELS:
			var lines := _panel_lines()
			var at := lines.find(focused)
			match event.keycode:
				KEY_UP:
					lines[maxi(0, at - 1)].grab_focus()
				KEY_DOWN:
					lines[mini(lines.size() - 1, at + 1)].grab_focus()
				KEY_ENTER, KEY_KP_ENTER:
					# `north: The hall` is about the hall.
					var said: String = focused.text
					main.open_palette(said.get_slice(": ", 1) if said.contains(": ") else said)
				_:
					return false
		Region.BAR:
			var buttons := _bar_row.get_children().filter(func(c: Control) -> bool: return c is BaseButton)
			var at := buttons.find(focused)
			match event.keycode:
				KEY_LEFT:
					buttons[maxi(0, at - 1)].grab_focus()
				KEY_RIGHT:
					buttons[mini(buttons.size() - 1, at + 1)].grab_focus()
				_:
					return false
		_:
			return false
	return true


func _process(_delta: float) -> void:
	if _ring == null:
		return
	var focused := get_viewport().gui_get_focus_owner()
	var region := _region_of(focused)
	_ring.visible = region in [Region.STORY, Region.PICTURE, Region.PANELS]
	if _ring.visible:
		var box := focused.get_global_rect().grow(4.0)
		_ring.position = box.position
		_ring.size = box.size


func focus_first() -> void:
	main.focus(_canvas_panel if _canvas.visible and not _writing else _entry)


# What the palette lists: what can be done here, then what always can.
func everything() -> Array:
	var items := []
	var choices: Array = _screen.get("choices", [])
	for i in choices.size():
		items.append([choices[i], "Alt+%d" % (i + 1), _say.bind(str(i + 1), choices[i])])
	var canvas = _screen.get("canvas")
	if canvas != null:
		for key: Array in canvas.keys:
			if key[1]:
				items.append([key[1], KEY_SIGNS.get(key[0], key[0].to_upper()), _press.bind(key[0])])
	for action: Dictionary in _screen.get("actions", []):
		for what: Array in action.what:
			var line := "/%s %s" % [action.command, what[0]]
			var about: String = " (%s)" % what[1] if what[1] else ""
			items.append(["%s %s%s" % [action.command.capitalize(), what[0], about], "", _say.bind(line)])
	for command: Array in COMMANDS:
		items.append([command[0], command[2], _say.bind(command[1])])
	items.append(["Write the story into a file", "", _say.bind("/transcript html")])
	if is_instance_valid(_newest):
		items.append(["Look at the picture", "F2", _enlarge.bind(_newest)])
		items.append(["Show pictures" if _pictures_hidden else "Hide pictures", "F3", _toggle_picture])
	if main.compact:
		items.append(["Show the panels", "", _open_drawer])
	items.append(["Leave the game", "Esc", func() -> void: main.ask({"do": "leave"})])
	return items


func go_back() -> void:
	if _drawer != null:
		_close_drawer()
	elif _busy and _can_stop:
		main.core.stop()
	else:
		main.ask({"do": "leave"})


# --- What is on screen ---------------------------------------------------------------

func _add(line: Dictionary, at_once := false) -> void:
	var entry := Prose.entry(line, main.colours(), main.text_size)
	_story.add_child(entry)
	if entry is TextureRect:
		entry.gui_input.connect(_on_picture.bind(entry))
		entry.focus_mode = Control.FOCUS_ALL if main.keyboard else Control.FOCUS_NONE
		if _newest != null:
			_newest.show()
		_newest = entry
		_scene.texture = entry.texture
		_scene.accessibility_name = line.text
		_scene.tooltip_text = line.text
		# Where it is when pictures are hidden: a line that says what it shows.
		var caption := Style.label("🖼 %s  (F3 shows pictures)" % line.text, "small", main.colours(), main.text_size)
		caption.hide()
		_story.add_child(caption)
		entry.set_meta("caption", caption)
		if not at_once:
			_pictures_hidden = false
		_fit_top()
	if main.motion and not at_once:
		entry.modulate.a = 0.0
		create_tween().tween_property(entry, "modulate:a", 1.0, 0.15)


func _show_live(text: String) -> void:
	if text.is_empty():
		return
	if _live == null:
		_live = Prose.narration("", main.colours(), main.text_size)
		_story.add_child(_live)
	_live.text = Prose.bbcode(text)


func _drop_live() -> void:
	if _live != null:
		_story.remove_child(_live)
		_live.queue_free()
		_live = null


# Follows the story as it grows, unless the reader scrolled up.
func _stay_at_end() -> void:
	if _follow:
		_scroll.scroll_vertical = int(_scroll.get_v_scroll_bar().max_value)


func _look_where(_value: float) -> void:
	var bar := _scroll.get_v_scroll_bar()
	_follow = bar.value + bar.page >= bar.max_value - 80.0


# Choices, actions and panels: what surrounds the story.
func _show_around() -> void:
	for child in _choices.get_children():
		_choices.remove_child(child)
		child.queue_free()
	var choices: Array = _screen.get("choices", [])
	for i in choices.size():
		var button := Button.new()
		button.text = "%d   %s" % [i + 1, choices[i]]
		button.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		button.alignment = HORIZONTAL_ALIGNMENT_LEFT
		button.custom_minimum_size.y = Style.TOUCH
		button.pressed.connect(_say.bind(str(i + 1), choices[i]))
		_choices.add_child(button)
	_show_canvas()
	_show_tray()
	_fill_panels(_side)


func _canvas_box() -> Control:
	_canvas = VBoxContainer.new()
	_canvas.add_theme_constant_override("separation", 8)
	_canvas_panel = PanelContainer.new()
	_canvas_panel.accessibility_name = "The game's screen"
	# With the keys, it is played while it has the focus: its keys may be letters, which
	# must not get in the way of writing.
	if main.keyboard:
		_canvas_panel.focus_mode = Control.FOCUS_ALL
		_canvas_panel.focus_entered.connect(_light_canvas.bind(true))
		_canvas_panel.focus_exited.connect(_light_canvas.bind(false))
	_light_canvas(false)
	_canvas.add_child(_canvas_panel)
	_canvas_text = RichTextLabel.new()
	_canvas_text.bbcode_enabled = true
	_canvas_text.fit_content = true
	_canvas_text.scroll_active = false
	_canvas_text.autowrap_mode = TextServer.AUTOWRAP_OFF
	_canvas_text.size_flags_horizontal = Control.SIZE_SHRINK_CENTER
	for kind: String in ["normal", "bold"]:
		_canvas_text.add_theme_font_override(kind + "_font", Style.font(Style.MONO))
	_canvas_text.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_canvas_panel.add_child(_canvas_text)
	_canvas_keys = HFlowContainer.new()
	_canvas_keys.alignment = FlowContainer.ALIGNMENT_CENTER
	if main.keyboard:
		_canvas_keys.add_theme_constant_override("h_separation", 24)
	_canvas.add_child(_canvas_keys)
	_canvas.hide()
	return _canvas


func _light_canvas(on: bool) -> void:
	var c: Dictionary = main.colours()
	_canvas_panel.add_theme_stylebox_override("panel", Style.box(c.raised, 16, c.accent if on else c.edge))
	if on:
		_writing = false


# Gives a script's screen and the pictures their sizes. The newest picture goes beside
# the screen if that stays large enough to read, and else into the story like all others.
func _fit_top() -> void:
	if _canvas == null or size.x < 1.0:
		return
	var room: float = size.x - (72.0 if main.compact else 112.0 + PANEL_WIDTH)
	for child in _story.get_children():
		if child is TextureRect and child.texture != null:
			_fit_picture(child, Vector2(room, size.y * 0.42))
			child.visible = not _pictures_hidden
			child.get_meta("caption").visible = _pictures_hidden
	var above := _room_above()
	var beside := false
	if _canvas.visible and _newest != null and is_instance_valid(_newest) and not main.compact and not _pictures_hidden:
		_fit_picture(_scene, Vector2(room * 0.45, minf(clampf(size.y * 0.36, 160.0, 460.0), above)))
		var left := room - _scene.custom_minimum_size.x - 16.0
		# Only where the screen's text stays as large as it would be without.
		var alone := _points(room, above)
		beside = left >= _canvas_width(main.text_size) and _points(left, above) >= mini(alone, main.text_size)
		if beside:
			room = left
	_scene.visible = beside
	if is_instance_valid(_newest):
		_newest.visible = not beside and not _pictures_hidden
	if _more != null:
		_more.set_item_text(COMMANDS.size(), ("Show pictures" if _pictures_hidden else "Hide pictures") + ("   F3" if main.keyboard else ""))
	if _canvas.visible:
		_fit_canvas(room, above)


# When what is around the story changed height (choices, actions, a longer line), the room
# above it changed too.
func _fit_top_again() -> void:
	if absf(_around() - _rest) > 1.0:
		_fit_top.call_deferred()


# How high the bar, the choices, the actions and the line are: their least height, which
# doesn't depend on what is above the story.
func _around() -> float:
	if _top == null:
		return 200.0
	var column := _scroll.get_parent() as VBoxContainer
	var gap := float(column.get_theme_constant("separation"))
	var high := 0.0
	for part: Control in column.get_children():
		if part.visible and part != _scroll and part != _top.get_parent():
			high += part.get_combined_minimum_size().y + gap
	return high + gap + _bar_height


# How high what goes above the story may be: the story keeps a third.
func _room_above() -> float:
	_rest = _around()
	return maxf(0.0, size.y - _rest - maxf(size.y / 3.0, 120.0))


# How high the key buttons under a script's screen are, `wide` wide.
func _keys_height(wide: float) -> float:
	var gap := float(_canvas_keys.get_theme_constant("h_separation"))
	var rows := 0
	var line := INF
	var high := 0.0
	for button: Control in _canvas_keys.get_children():
		var least := button.get_combined_minimum_size()
		high = maxf(high, least.y)
		if line + gap + least.x > wide:
			rows += 1
			line = least.x
		else:
			line += gap + least.x
	return rows * (high + gap)


# As large as fits into `most`, whole.
func _fit_picture(view: TextureRect, most: Vector2) -> void:
	var picture := view.texture.get_size()
	var scale := minf(most.x / picture.x, most.y / picture.y)
	view.custom_minimum_size = (picture * scale).floor()


func _canvas_width(points: int) -> float:
	var font := _canvas_text.get_theme_font("normal_font")
	return font.get_string_size("M".repeat(_canvas_cells.x), HORIZONTAL_ALIGNMENT_LEFT, -1, points).x


func _on_picture(event: InputEvent, view: TextureRect) -> void:
	if event is InputEventMouseButton and event.button_index == MOUSE_BUTTON_LEFT and event.pressed and main.keyboard:
		_enlarge(view)


# The picture alone, as large as the window allows.
func _enlarge(view: TextureRect) -> void:
	var large := TextureRect.new()
	large.texture = view.texture
	large.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	large.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	large.mouse_filter = Control.MOUSE_FILTER_IGNORE
	large.accessibility_name = view.accessibility_name
	main.overlay(large, size.x)
	_fit_picture(large, main.size * 0.88)


# F3: hides the pictures, or shows them again.
func _toggle_picture() -> void:
	_pictures_hidden = not _pictures_hidden
	var focused := get_viewport().gui_get_focus_owner()
	if _pictures_hidden and focused is TextureRect:
		focus_first()
	_fit_top()


# As large as fits: the whole width if need be, and of the height what leaves room for
# the story. A tall one gets more, so that it can still be read.
func _fit_canvas(room: float, above: float) -> void:
	var points := _points(room, above)
	for kind: String in ["normal", "bold"]:
		_canvas_text.add_theme_font_size_override(kind + "_font_size", points)
	_canvas_text.custom_minimum_size.x = minf(room, ceilf(_canvas_width(points)) + 4.0)


# How large the text of a script's screen is in `room` wide, under `above` high.
func _points(room: float, above: float) -> int:
	var font := _canvas_text.get_theme_font("normal_font")
	var tall := font.get_height(100) / 100.0 * _canvas_cells.y
	var points := int(size.y * 0.34 / tall)
	if points < main.text_size:
		points = mini(main.text_size, int(size.y * 0.55 / tall))
	# Without what goes around the text: its keys and its frame. But it must stay readable:
	# then the story gives a little more.
	var frame := _canvas_panel.get_theme_stylebox("panel").get_minimum_size().y
	var left := above - _keys_height(room) - frame - 8.0
	points = mini(points, maxi(int(left / tall), int(main.text_size * 0.75)))
	points = clampi(points, 6, main.text_size * 2)
	while points > 6 and _canvas_width(points) > room:
		points -= 1
	return points


# A script's screen, as it is now, and its keys as buttons.
func _show_canvas() -> void:
	var canvas = _screen.get("canvas")
	_canvas.visible = canvas != null
	if canvas == null:
		_clock.stop()
		_fit_top()
		return
	var widest := 1
	var text := PackedStringArray()
	for line: Array in canvas.lines:
		var shown := ""
		var length := 0
		for piece: Array in line:
			length += piece[0].length()
			var safe: String = piece[0].replace("[", "[lb]")
			shown += "[color=#%s]%s[/color]" % [Style.ink(piece[1], main.colours()).to_html(false), safe] if piece[1] else safe
		widest = maxi(widest, length)
		text.append(shown)
	_canvas_text.text = "\n".join(text)
	_canvas_cells = Vector2i(widest, maxi(1, canvas.lines.size()))
	_fit_top()
	var keys: Array = canvas.keys
	if keys != _canvas_keys.get_meta("keys", []):
		_canvas_keys.set_meta("keys", keys)
		for child in _canvas_keys.get_children():
			_canvas_keys.remove_child(child)
			child.queue_free()
		for key: Array in keys:
			_canvas_keys.add_child(_key_button(key))
	if canvas.every > 0.0:
		if _clock.is_stopped() or not is_equal_approx(_clock.wait_time, canvas.every):
			_clock.start(canvas.every)
	else:
		_clock.stop()


# A key of a script's screen. On a phone, a button for a finger; with a keyboard, a line
# that says the key and can be clicked, so that it doesn't take the room of the screen.
func _key_button(key: Array) -> BaseButton:
	var sign: String = KEY_SIGNS.get(key[0], key[0].to_upper())
	var button: BaseButton
	if main.keyboard:
		var link := LinkButton.new()
		link.text = "%s  %s" % [sign, key[1]] if key[1] else sign
		link.underline = LinkButton.UNDERLINE_MODE_ON_HOVER
		var c: Dictionary = main.colours()
		link.add_theme_color_override("font_color", c.soft)
		link.add_theme_color_override("font_hover_color", c.accent)
		link.add_theme_font_size_override("font_size", int(main.text_size * 0.9))
		button = link
	else:
		var chip := Button.new()
		chip.text = key[1] if key[1] else key[0]
		chip.theme_type_variation = "Chip"
		chip.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
		button = chip
	button.tooltip_text = key[0]
	button.focus_mode = Control.FOCUS_NONE
	button.pressed.connect(_press.bind(key[0]))
	return button


func _press(key: String) -> void:
	if not _busy:
		main.ask({"do": "key", "key": key})


# One tick at a time, and none while something is being typed or told.
func _tick() -> void:
	var writing: bool = main.keyboard and _entry.has_focus()
	if not _ticking and not _busy and not writing and not main.overlaid() and _entry.text.is_empty():
		_ticking = true
		main.ask({"do": "tick"})


func _show_tray() -> void:
	for child in _tray.get_children():
		_tray.remove_child(child)
		child.queue_free()
	var all: Array = _screen.get("actions", [])
	# Ways out first: they are what is tapped most.
	var actions := all.filter(func(a: Dictionary) -> bool: return a.moves)
	actions.append_array(all.filter(func(a: Dictionary) -> bool: return not a.moves))
	_tray_scroll.get_parent().visible = not actions.is_empty()
	_tray_scroll.scroll_horizontal = 0
	for action: Dictionary in actions:
		if _picked == action.command:
			_chip("‹", _pick.bind(""))
			for what: Array in action.what:
				_chip(what[0], _say.bind("/%s %s" % [action.command, what[0]]), what[1])
			return
	for action: Dictionary in actions:
		var verb: String = action.command.capitalize()
		if action.moves:
			for what: Array in action.what:
				_chip("→ " + (what[1] if what[1] else what[0]), _say.bind("/%s %s" % [action.command, what[0]]), what[0])
		elif action.what.size() == 1:
			_chip("%s %s" % [verb, action.what[0][0]], _say.bind("/%s %s" % [action.command, action.what[0][0]]), action.help)
		else:
			_chip(verb + "…", _pick.bind(action.command), action.help)


# Opens a command's things (`""`: closes them). With the keys, the focus goes along.
func _pick(command: String) -> void:
	var by_key := get_viewport().gui_get_focus_owner() in _targets()
	var before := _picked
	_picked = command
	_show_tray()
	if not by_key:
		return
	for chip: Button in _tray.get_children():
		if chip.text == before.capitalize() + "…" or (command and chip.text != "‹"):
			main.focus(chip)
			return


func _chip(text: String, pressed: Callable, about := "") -> void:
	var chip := Button.new()
	chip.text = text
	chip.tooltip_text = about
	chip.theme_type_variation = "Chip"
	chip.custom_minimum_size = Vector2(Style.TOUCH, Style.TOUCH)
	chip.mouse_filter = Control.MOUSE_FILTER_PASS
	chip.disabled = _busy
	chip.pressed.connect(pressed)
	_tray.add_child(chip)


func _fill_panels(into: VBoxContainer) -> void:
	for child in into.get_children():
		child.queue_free()
	var c: Dictionary = main.colours()
	for panel: Array in _screen.get("panels", []):
		var card := PanelContainer.new()
		var column := VBoxContainer.new()
		column.add_theme_constant_override("separation", 4)
		card.add_child(column)
		column.add_child(Style.label(panel[0], "small", c, main.text_size))
		for text: String in panel[1]:
			var line := Style.label(text, "body", c, main.text_size)
			# With the keys, each line can be gone to: Enter lists what can be done with it.
			if main.keyboard:
				line.focus_mode = Control.FOCUS_ALL
				line.add_to_group("panel_lines")
			column.add_child(line)
		into.add_child(card)
	if _screen.get("narrator", "") != "":
		into.add_child(Style.label("Narrated by " + _screen.narrator, "small", c, main.text_size))


func _open_drawer() -> void:
	if _drawer != null:
		return
	var c: Dictionary = main.colours()
	_drawer = ColorRect.new()
	_drawer.color = Color(c.deep, 0.65)
	_drawer.set_anchors_preset(Control.PRESET_FULL_RECT)
	_drawer.gui_input.connect(func(event: InputEvent) -> void:
		if event is InputEventMouseButton and event.pressed:
			_close_drawer())
	add_child(_drawer)
	var sheet := PanelContainer.new()
	sheet.add_theme_stylebox_override("panel", Style.box(c.ground, 0, c.edge))
	var width := minf(size.x * 0.82, 340.0)
	sheet.set_anchors_preset(Control.PRESET_RIGHT_WIDE)
	sheet.offset_left = -width
	_drawer.add_child(sheet)
	var scroll := ScrollContainer.new()
	scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	sheet.add_child(scroll)
	var column := VBoxContainer.new()
	column.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.add_child(column)
	_fill_panels(column)
	if main.motion:
		_drawer.modulate.a = 0.0
		create_tween().tween_property(_drawer, "modulate:a", 1.0, 0.12)


func _close_drawer() -> void:
	_drawer.queue_free()
	_drawer = null


# --- Typing --------------------------------------------------------------------------

func _set_voice(which: int) -> void:
	_voice = which
	_voice_button.text = VOICES[which][0]
	_voice_button.tooltip_text = "Tap to change: " + ", ".join(VOICES.map(func(v: Array) -> String: return v[0]))
	_entry.placeholder_text = VOICES[which][2]


func _set_busy(busy: bool, can_stop: bool, what: String) -> void:
	_busy = busy
	_can_stop = can_stop
	_status.text = what
	_status.visible = not what.is_empty()
	_send.text = "Stop" if busy else "Send"
	_send.disabled = busy and not can_stop
	for group: Node in [_choices, _tray]:
		for button: Button in group.get_children():
			button.disabled = busy
	focus_first()
	main.show_keys()


func _submit() -> void:
	var text := _entry.text.strip_edges()
	if text.is_empty() or _busy:
		return
	# A line that brings its own prefix keeps it.
	var plain := not (text[0] in "/@?~!#")
	_say(VOICES[_voice][1] + text if plain else text)
	_entry.clear()
	_suggest.hide()


# Says a line. `shown` is what it looks like, if not the line itself.
func _say(line: String, shown := "") -> void:
	if _busy:
		return
	var said := {"kind": "player", "text": shown if shown else line}
	_entries.append(said)
	_follow = true
	_add(said)
	if shown.is_empty() and (_typed.is_empty() or _typed[-1] != line):
		_typed.append(line)
	_recall = -1
	_set_busy(true, false, "")
	main.ask({"do": "say", "line": line})


# The box grows with what is written in it, up to a few lines.
func _fit_entry() -> void:
	var lines := 0
	for i in _entry.get_line_count():
		lines += 1 + _entry.get_line_wrap_count(i)
	var around := _entry.get_theme_stylebox("normal").get_minimum_size().y
	var height := mini(lines, ENTRY_LINES) * _entry.get_line_height() + around
	_entry.custom_minimum_size.y = maxf(Style.TOUCH, height)


# Writes `text` in the box, with the caret after it.
func _write(text: String) -> void:
	_entry.text = text
	_entry.set_caret_line(_entry.get_line_count() - 1)
	_entry.set_caret_column(_entry.get_line(_entry.get_caret_line()).length())


func _on_typed(text: String) -> void:
	_recall = -1
	_chosen = 0
	if text.begins_with("/") or text.begins_with("!"):
		main.ask({"do": "complete", "text": text})
	else:
		_suggest.hide()
	main.show_keys()


func _show_suggestions(items: Array) -> void:
	for child in _suggest.get_children():
		_suggest.remove_child(child)
		child.queue_free()
	_suggest.visible = not items.is_empty()
	_suggested_for = _entry.text
	var column := VBoxContainer.new()
	column.add_theme_constant_override("separation", 2)
	_suggest.add_child(column)
	for item: Dictionary in items.slice(0, 4 if main.compact else 8):
		var button := _quiet(item.label + ("   " + item.detail if item.detail else ""), func() -> void:
			_take_suggestion(item.text))
		button.alignment = HORIZONTAL_ALIGNMENT_LEFT
		button.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		button.focus_mode = Control.FOCUS_NONE
		button.set_meta("text", item.text)
		column.add_child(button)
	_choose(0)
	main.show_keys()


# The suggestions there are, if any are open.
func _suggestions() -> Array[Node]:
	var none: Array[Node] = []
	return _suggest.get_child(0).get_children() if _suggest.visible else none


func _choose(which: int) -> void:
	var rows := _suggestions()
	_chosen = posmod(which, maxi(1, rows.size()))
	for i in rows.size():
		rows[i].theme_type_variation = "Chosen" if main.keyboard and i == _chosen else "Quiet"


func _take_suggestion(text: String) -> void:
	_write(text)
	_entry.grab_focus()
	_on_typed(text)


# Enter: takes the suggestion, if it says more than the line. One that still needs
# something more is only filled in.
func _enter() -> void:
	var rows := _suggestions()
	if not rows.is_empty() and _suggested_for == _entry.text:
		var text: String = rows[_chosen].get_meta("text")
		if text.strip_edges() != _entry.text.strip_edges():
			_take_suggestion(text)
			if text.ends_with(" "):
				return
	_submit()


# What can be pressed instead of typed, in order.
func _targets() -> Array:
	return (_choices.get_children() + _tray.get_children()).filter(func(b: Button) -> bool: return not b.disabled)


func _scroll_by(pages: float) -> void:
	_scroll.scroll_vertical += int(pages * _scroll.size.y * 0.8)


# Earlier lines (-1) and back again (1), ending at what was being typed.
func _walk(step: int) -> void:
	if _recall < 0:
		if step > 0:
			return
		_draft = _entry.text
		_recall = _typed.size()
	_recall = maxi(0, _recall + step)
	if _recall >= _typed.size():
		_recall = -1
		_write(_draft)
	else:
		_write(_typed[_recall])


func _input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed) or main.overlaid():
		return
	var ctrl: bool = event.is_command_or_control_pressed()
	var alt: bool = event.alt_pressed and not ctrl
	var focused := get_viewport().gui_get_focus_owner()
	var targets := _targets()
	var handled := true
	# A script's screen takes its keys while it has the focus.
	var canvas = _screen.get("canvas")
	var playing: bool = canvas != null and (focused == _canvas_panel or focused == null)
	if playing and not ctrl and not alt:
		var key: String = KEY_NAMES.get(event.keycode, String.chr(event.unicode).to_lower() if event.unicode else "")
		if canvas.keys.any(func(k: Array) -> bool: return k[0] == key):
			_press(key)
			get_viewport().set_input_as_handled()
			return
	# The same everywhere. The number row's keys are told by place: not every layout has
	# the digits on them.
	var region := _region_of(focused)
	var completing: bool = focused == _entry and _suggest.visible
	if event.keycode in [KEY_TAB, KEY_F6] and not ctrl and not alt and not completing:
		_next_region(-1 if event.shift_pressed else 1)
	elif event.keycode == KEY_ESCAPE and region in [Region.STORY, Region.PICTURE, Region.PANELS, Region.BAR]:
		if _drawer != null:
			_close_drawer()
		focus_first()
	elif region in [Region.STORY, Region.PICTURE, Region.PANELS, Region.BAR] and _region_key(event, region, focused):
		pass
	elif region in [Region.STORY, Region.PICTURE, Region.PANELS] and event.unicode > 32 and not ctrl:
		_entry.grab_focus()
		handled = false # and now it gets the letter
	elif event.keycode == KEY_PAGEUP:
		_scroll_by(-1.0)
	elif event.keycode == KEY_PAGEDOWN:
		_scroll_by(1.0)
	elif event.keycode == KEY_ESCAPE:
		_escape(focused in targets)
	elif event.keycode == KEY_F2 and is_instance_valid(_newest):
		_enlarge(_newest)
	elif event.keycode == KEY_F3:
		_toggle_picture()
	elif event.keycode == KEY_F1:
		_say("/help")
	elif ctrl and event.keycode == KEY_R:
		_say("/retry")
	elif alt and event.keycode == KEY_RIGHT:
		_say("/alt")
	elif alt and event.physical_keycode > KEY_0 and event.physical_keycode <= KEY_9:
		var choice: int = event.physical_keycode - KEY_1
		var choices: Array = _screen.get("choices", [])
		if choice < choices.size():
			_say(str(choice + 1), choices[choice])
	elif focused == _entry:
		handled = _entry_key(event, ctrl, targets)
	elif focused in targets:
		handled = _target_key(event, focused, targets)
	elif playing and event.keycode in [KEY_ENTER, KEY_KP_ENTER]:
		_entry.grab_focus()
	elif (playing or focused == null) and event.unicode > 32 and not ctrl:
		_entry.grab_focus()
		handled = false # and now it gets the letter
	else:
		handled = false
	if handled:
		get_viewport().set_input_as_handled()


# A key while the line is being typed. Returns whether that was all.
func _entry_key(event: InputEventKey, ctrl: bool, targets: Array) -> bool:
	var rows := _suggestions()
	var line := _entry.get_caret_line()
	var at_top := line == 0 and _entry.get_caret_wrap_index() == 0
	var at_bottom := line == _entry.get_line_count() - 1 and _entry.get_caret_wrap_index() == _entry.get_line_wrap_count(line)
	match event.keycode:
		KEY_TAB:
			# Only with suggestions open: else Tab goes to the next part of the screen.
			_take_suggestion(rows[_chosen].get_meta("text"))
		KEY_ENTER, KEY_KP_ENTER:
			# On a phone, Enter is a new line and the button sends. So pasted lines stay
			# together there: they come in as keys.
			if ctrl and _entry.text.is_empty():
				_say("/continue")
			elif event.shift_pressed or event.alt_pressed or not main.keyboard:
				_entry.insert_text_at_caret("\n")
			else:
				_enter()
		KEY_UP:
			if not rows.is_empty():
				_choose(_chosen - 1)
			elif at_top and not _typed.is_empty():
				_walk(-1)
			else:
				return false
		KEY_DOWN:
			if not rows.is_empty():
				_choose(_chosen + 1)
			elif at_bottom and _recall >= 0:
				_walk(1)
			else:
				return false
		KEY_Z:
			if not (ctrl and _entry.text.is_empty()):
				return false
			_say("/undo")
		_:
			return false
	return true


# A key while a choice or an action has the focus.
func _target_key(event: InputEventKey, focused: Control, targets: Array) -> bool:
	var at := targets.find(focused)
	match event.keycode:
		KEY_LEFT, KEY_UP:
			targets[posmod(at - 1, targets.size())].grab_focus()
		KEY_RIGHT, KEY_DOWN:
			targets[(at + 1) % targets.size()].grab_focus()
		_:
			if event.unicode > 32 and not event.is_command_or_control_pressed():
				_entry.grab_focus()
			return false
	return true


# Esc goes back one step: what is open, then what is typed, then the game.
func _escape(from_targets: bool) -> void:
	if _suggest.visible:
		_suggest.hide()
		main.show_keys()
	elif from_targets and _picked:
		_pick("")
	elif from_targets:
		_entry.grab_focus()
	elif _drawer == null and not _busy and not _entry.text.is_empty():
		_entry.clear()
	elif _canvas.visible and _entry.has_focus() and not _busy and _drawer == null:
		_canvas_panel.grab_focus()
	else:
		go_back()
