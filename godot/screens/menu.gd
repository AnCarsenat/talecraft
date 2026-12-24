# The first screen: go on, make a new scenario, or pick one.
extends ScrollContainer

const Style = preload("res://ui/style.gd")
const Card = preload("res://ui/card.gd")

const NEW := "Say what it should be, and it is made as you talk. Any kind of game."

var main: Control
var _page := MarginContainer.new()
var _column: VBoxContainer
var _busy: Label
var _saves_open := false
var _first: Control
var _find: LineEdit
var _new: Control
# The scenarios' cards, each with the words it is found by.
var _cards: Array[Array] = []


func _ready() -> void:
	horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	follow_focus = true
	size_flags_horizontal = Control.SIZE_EXPAND_FILL
	size_flags_vertical = Control.SIZE_EXPAND_FILL
	_page.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	add_child(_page)
	resized.connect(_fit)
	redraw()


func _fit() -> void:
	# Lines longer than this are hard to read.
	var side := maxi(16, int((size.x - 1000.0) / 2.0))
	_page.add_theme_constant_override("margin_left", side)
	_page.add_theme_constant_override("margin_right", side)
	_page.add_theme_constant_override("margin_top", 16 if main.compact else Style.room(48))
	_page.add_theme_constant_override("margin_bottom", 32)


func on_event(event: Dictionary) -> void:
	match event.event:
		"menu":
			redraw()
		"busy":
			_busy.text = event.what
			_busy.show()
		"error":
			_busy.hide()


func go_back() -> void:
	get_tree().quit()


func keys() -> String:
	return "↑ ↓ ← → choose  ·  Enter open  ·  type to find  ·  Ctrl+N new scenario  ·  Ctrl+K everything"


func focus_first() -> void:
	main.focus(_first)


func everything() -> Array:
	var items := []
	if main.menu.is_empty():
		return items
	if main.menu.last != null:
		items.append(["Go on: " + main.menu.last.title, "", func() -> void: main.ask({"do": "continue"})])
	items.append(["New scenario", "Ctrl+N", _make])
	for story: Dictionary in main.menu.scenarios:
		if story.problem == "":
			items.append(["Play " + story.title, "", func() -> void: main.ask({"do": "new", "name": story.id})])
	for save: Dictionary in main.menu.saves:
		if save.problem == "":
			items.append(["Load %s (%s)" % [save.title, " · ".join(save.facts)], "", func() -> void: main.ask({"do": "load", "file": save.id})])
	items.append(["Choose the narrator", "", main.open_narrator])
	return items


# Typing anywhere looks for a scenario.
func _input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed) or main.overlaid() or _find == null:
		return
	var window := get_viewport() # what the key does can close this
	if event.keycode == KEY_N and event.is_command_or_control_pressed():
		_make()
	elif event.keycode == KEY_ESCAPE:
		_find.clear()
		_look_for("")
		focus_first()
	elif _find.has_focus():
		if event.keycode == KEY_DOWN:
			_first_found().grab_focus()
		elif event.keycode in [KEY_ENTER, KEY_KP_ENTER]:
			_first_found().pressed.emit()
		else:
			return
	elif event.unicode > 32 and not event.is_command_or_control_pressed():
		_find.grab_focus()
		_find.caret_column = _find.text.length()
		return # and now it gets the letter
	else:
		return
	window.set_input_as_handled()


func _first_found() -> Control:
	for card: Array in _cards:
		if card[0].visible and not card[0].disabled:
			return card[0]
	return _new


func _look_for(text: String) -> void:
	var words := text.to_lower().split(" ", false)
	var found := false
	for card: Array in _cards:
		var fits := true
		for word in words:
			fits = fits and card[1].contains(word)
		card[0].visible = fits
		found = found or fits
	# With nothing like it, what was typed is the idea for a new one.
	_new.visible = words.is_empty() or not found
	_new.find_child("Idea", true, false).text = NEW if found else "Make this: " + text.strip_edges()
	_mark_found()


# While searching, shows what Enter opens.
func _mark_found() -> void:
	var searching := _find.has_focus() and not _find.text.is_empty()
	var first := _first_found()
	for card: Array in _cards:
		card[0].mark(searching and card[0] == first)
	_new.mark(searching and _new == first)


func redraw() -> void:
	_fit()
	if _column != null:
		_column.queue_free()
	_first = null
	_find = null
	_cards = []
	_column = VBoxContainer.new()
	_column.add_theme_constant_override("separation", 20)
	_page.add_child(_column)
	var c: Dictionary = main.colours()
	var base: int = main.text_size

	var title := Style.label("Talecraft", "title", c, int(base * (1.2 if main.compact else 1.6)))
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_column.add_child(title)
	var tagline := Style.label("The story is free. The rules are real.", "soft", c, base)
	tagline.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_column.add_child(tagline)
	_busy = Style.label("", "body", c, base)
	_busy.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_busy.add_theme_color_override("font_color", c.accent)
	_busy.hide()
	_column.add_child(_busy)
	if main.menu.is_empty():
		_busy.text = "Opening the library…"
		_busy.show()
		return

	if main.menu.needs_setup:
		var setup := _card("Choose a narrator first", "An AI tells the story. Pick one that runs on your own computer, or an online one. Without it, only /commands work.", [], true)
		setup.pressed.connect(main.open_narrator)
		_column.add_child(setup)
		_first = setup
	if main.menu.last != null:
		var last: Dictionary = main.menu.last
		var go_on := _card("Go on: " + last.title, _short(last.summary), last.facts.slice(1), true)
		go_on.pressed.connect(func() -> void: main.ask({"do": "continue"}))
		_column.add_child(go_on)
		if _first == null:
			_first = go_on

	_column.add_child(Style.label("Scenarios", "heading", c, base))
	if main.keyboard:
		_find = LineEdit.new()
		_find.placeholder_text = "Type to find one, or to describe a new one"
		_find.accessibility_name = _find.placeholder_text
		_find.custom_minimum_size.y = Style.TOUCH
		_find.text_changed.connect(_look_for)
		_find.focus_exited.connect(_mark_found)
		_find.focus_entered.connect(_mark_found)
		_column.add_child(_find)
	var grid := GridContainer.new()
	grid.columns = 1 if main.compact else 2
	_column.add_child(grid)
	# Made in the game screen: there the player says what it should be.
	var new := _card("+ New scenario", NEW, [], true)
	new.name = "New"
	new.size_flags_vertical = Control.SIZE_EXPAND_FILL
	new.pressed.connect(_make)
	grid.add_child(new)
	_new = new
	if _first == null:
		_first = new
	for story: Dictionary in main.menu.scenarios:
		var card := _card(story.title, story.problem if story.problem else story.summary, story.facts, false)
		card.disabled = story.problem != ""
		card.size_flags_vertical = Control.SIZE_EXPAND_FILL
		card.pressed.connect(func() -> void: main.ask({"do": "new", "name": story.id}))
		grid.add_child(card)
		_cards.append([card, " ".join([story.title, story.summary] + story.facts).to_lower()])

	if not main.menu.saves.is_empty():
		var toggle := Button.new()
		toggle.text = "Saved games (%d)" % main.menu.saves.size()
		toggle.theme_type_variation = "Quiet"
		toggle.custom_minimum_size.y = Style.TOUCH
		toggle.mouse_filter = Control.MOUSE_FILTER_PASS
		_column.add_child(toggle)
		var list := VBoxContainer.new()
		list.visible = _saves_open
		_column.add_child(list)
		toggle.pressed.connect(func() -> void:
			_saves_open = not _saves_open
			list.visible = _saves_open)
		for save: Dictionary in main.menu.saves:
			var card := _card(save.title, save.problem if save.problem else _short(save.summary), save.facts, false)
			card.disabled = save.problem != ""
			card.pressed.connect(func() -> void: main.ask({"do": "load", "file": save.id}))
			list.add_child(card)

	var foot := HFlowContainer.new()
	foot.alignment = FlowContainer.ALIGNMENT_CENTER
	_column.add_child(foot)
	for button: Array in [["Narrator: " + _clip(main.menu.narrator, 24 if main.compact else 60), main.open_narrator], ["Look", main.open_look]]:
		var quiet := Button.new()
		quiet.text = button[0]
		quiet.theme_type_variation = "Quiet"
		quiet.custom_minimum_size.y = Style.TOUCH
		quiet.mouse_filter = Control.MOUSE_FILTER_PASS
		quiet.pressed.connect(button[1])
		foot.add_child(quiet)
	var version := Style.label("Talecraft " + main.core.version(), "small", c, base)
	version.name = "Version"
	version.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_column.add_child(version)
	focus_first()


func _make() -> void:
	var idea := _find.text.strip_edges() if _find != null else ""
	if main.menu.get("needs_setup", false):
		main.make_after_setup = true
		main.open_narrator()
	else:
		main.ask({"do": "new_scenario", "line": idea})


func _card(title: String, about: String, facts: Array, bright: bool) -> PanelContainer:
	var c: Dictionary = main.colours()
	var base: int = main.text_size
	var card := Card.new()
	var pad := Vector2(20, 16)
	card.setup(
		Style.box(c.raised, 16, c.accent if bright else c.edge, pad),
		Style.box(c.lifted, 16, c.accent, pad),
		title
	)
	var column := VBoxContainer.new()
	column.mouse_filter = Control.MOUSE_FILTER_IGNORE
	column.add_theme_constant_override("separation", 6)
	card.add_child(column)
	column.add_child(Style.label(title, "heading", c, base))
	if not about.is_empty():
		var label := Style.label(about, "soft", c, base)
		label.name = "Idea"
		column.add_child(label)
	if not facts.is_empty():
		column.add_child(Style.label(" · ".join(facts), "small", c, base))
	return card


func _short(text: String) -> String:
	var line := text.strip_edges().replace("\n", " ")
	return _clip(line, 160)


func _clip(text: String, length: int) -> String:
	return text if text.length() <= length else text.left(length - 1) + "…"
