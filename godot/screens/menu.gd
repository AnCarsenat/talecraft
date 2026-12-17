# The first screen: go on, make a new scenario, or pick one.
extends ScrollContainer

const Style = preload("res://ui/style.gd")
const Card = preload("res://ui/card.gd")

var main: Control
var _page := MarginContainer.new()
var _column: VBoxContainer
var _busy: Label
var _saves_open := false


func _ready() -> void:
	horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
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
	_page.add_theme_constant_override("margin_top", 16 if main.compact else 48)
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


func redraw() -> void:
	_fit()
	if _column != null:
		_column.queue_free()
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
	if main.menu.last != null:
		var last: Dictionary = main.menu.last
		var go_on := _card("Go on: " + last.title, _short(last.summary), last.facts.slice(1), true)
		go_on.pressed.connect(func() -> void: main.ask({"do": "continue"}))
		_column.add_child(go_on)

	_column.add_child(Style.label("Scenarios", "heading", c, base))
	var grid := GridContainer.new()
	grid.columns = 1 if main.compact else 2
	_column.add_child(grid)
	# Made in the game screen: there the player says what it should be.
	var new := _card("+ New scenario", "Say what it should be, and it is made as you talk. Any kind of game.", [], true)
	new.name = "New"
	new.size_flags_vertical = Control.SIZE_EXPAND_FILL
	new.pressed.connect(_make)
	grid.add_child(new)
	for story: Dictionary in main.menu.scenarios:
		var card := _card(story.title, story.problem if story.problem else story.summary, story.facts, false)
		card.disabled = story.problem != ""
		card.size_flags_vertical = Control.SIZE_EXPAND_FILL
		card.pressed.connect(func() -> void: main.ask({"do": "new", "name": story.id}))
		grid.add_child(card)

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


func _make() -> void:
	if main.menu.get("needs_setup", false):
		main.make_after_setup = true
		main.open_narrator()
	else:
		main.ask({"do": "new_scenario"})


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
		column.add_child(Style.label(about, "soft", c, base))
	if not facts.is_empty():
		column.add_child(Style.label(" · ".join(facts), "small", c, base))
	return card


func _short(text: String) -> String:
	var line := text.strip_edges().replace("\n", " ")
	return _clip(line, 160)


func _clip(text: String, length: int) -> String:
	return text if text.length() <= length else text.left(length - 1) + "…"
