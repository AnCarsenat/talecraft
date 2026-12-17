# Choosing the narrator: who, then a key if needed, then the model.
extends ScrollContainer

const Style = preload("res://ui/style.gd")
const Card = preload("res://ui/card.gd")
# Long lists are for searching, not for scrolling.
const SHOWN := 40

var main: Control
var _page := MarginContainer.new()
var _column: VBoxContainer
var _note: Label
var _options: Array = []
var _at_start := true
# What has the focus first, and a field to type in, if there is one.
var _first: Control
var _typing: LineEdit


func _ready() -> void:
	horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	follow_focus = true
	size_flags_horizontal = Control.SIZE_EXPAND_FILL
	size_flags_vertical = Control.SIZE_EXPAND_FILL
	_page.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	add_child(_page)
	resized.connect(_fit)
	_fit()
	_begin("Who tells the story?", "Looking for models on this device…")
	main.ask({"do": "narrators"})


func _fit() -> void:
	var side := maxi(16, int((size.x - 720.0) / 2.0))
	for margin: String in ["margin_left", "margin_right"]:
		_page.add_theme_constant_override(margin, side)
	for margin: String in ["margin_top", "margin_bottom"]:
		_page.add_theme_constant_override(margin, 16)


func on_event(event: Dictionary) -> void:
	match event.event:
		"narrators":
			_options = event.items
			_show_options()
		"busy":
			_note.text = event.what
		"models":
			_show_models(event)
		"error":
			_note.text = event.text
			_note.add_theme_color_override("font_color", main.colours().danger)


# Errors show beside what caused them.
func on_error() -> void:
	pass


func go_back() -> void:
	if _at_start:
		main.open(main.MenuScreen.new())
	else:
		_show_options()


func keys() -> String:
	return "↑ ↓ choose  ·  Enter take it  ·  Esc back"


func focus_first() -> void:
	main.focus(_first)


func everything() -> Array:
	return [["Back", "Esc", go_back]]


func _input(event: InputEvent) -> void:
	if not (event is InputEventKey and event.pressed) or main.overlaid():
		return
	var window := get_viewport() # what the key does can close this
	if event.keycode == KEY_ESCAPE:
		go_back()
	elif _typing != null and not _typing.has_focus() and event.unicode > 32 and not event.is_command_or_control_pressed():
		_typing.grab_focus()
		_typing.caret_column = _typing.text.length()
		return # and now it gets the letter
	else:
		return
	window.set_input_as_handled()


func _begin(title: String, note: String) -> void:
	_first = null
	_typing = null
	if _column != null:
		_column.queue_free()
	_column = VBoxContainer.new()
	_page.add_child(_column)
	var back := Button.new()
	back.text = "‹ Back"
	back.theme_type_variation = "Quiet"
	back.custom_minimum_size.y = Style.TOUCH
	back.size_flags_horizontal = Control.SIZE_SHRINK_BEGIN
	back.pressed.connect(go_back)
	_column.add_child(back)
	_column.add_child(Style.label(title, "heading", main.colours(), int(main.text_size * 1.2)))
	_note = Style.label(note, "soft", main.colours(), main.text_size)
	_column.add_child(_note)
	scroll_vertical = 0


func _show_options() -> void:
	_at_start = true
	_begin("Who tells the story?", "You can change this any time.")
	for option: Dictionary in _options:
		var facts := "needs a key" if option.needs_key else "ready"
		_add_card(option.title, option.summary, facts, func() -> void:
			if option.needs_key:
				_ask_key(option)
			else:
				_ask_models(option.provider, option.base_url, ""))
	_add_card("Another server", "Any OpenAI-compatible address, like Ollama on a computer in your network.", "your own", _ask_address)


func _ask_models(provider: String, address: String, key: String) -> void:
	main.ask({"do": "models", "provider": provider, "base_url": address, "key": key})


func _ask_key(option: Dictionary) -> void:
	_at_start = false
	var kept := "in this app's own storage" if OS.has_feature("mobile") else "in your system's keyring"
	_begin(option.title, "It needs an API key. The key is checked, then kept %s." % kept)
	var key := _field("Paste your key", true)
	var row := HBoxContainer.new()
	_column.add_child(row)
	if option.key_url != "":
		var get_key := Button.new()
		get_key.text = "Get a key"
		get_key.custom_minimum_size.y = Style.TOUCH
		get_key.pressed.connect(func() -> void: OS.shell_open(option.key_url))
		row.add_child(get_key)
	var next := _primary("Next")
	row.add_child(next)
	var go := func() -> void:
		if not key.text.strip_edges().is_empty():
			_ask_models(option.provider, option.base_url, key.text.strip_edges())
	next.pressed.connect(go)
	key.text_submitted.connect(func(_text: String) -> void: go.call())


func _ask_address() -> void:
	_at_start = false
	_begin("Another server", "Its address, with /v1 at the end for most. For Ollama on your computer, start it with OLLAMA_HOST=0.0.0.0 and use the computer's address.")
	var address := _field("http://192.168.1.20:11434/v1", false)
	var next := _primary("Next")
	_column.add_child(next)
	var go := func() -> void:
		if not address.text.strip_edges().is_empty():
			_ask_models("openai_compat", address.text.strip_edges(), "")
	next.pressed.connect(go)
	address.text_submitted.connect(func(_text: String) -> void: go.call())


func _show_models(event: Dictionary) -> void:
	_at_start = false
	_begin("Which model?", "%d to choose from." % event.items.size())
	var list := VBoxContainer.new()
	var fill := func(search: String) -> void:
		for child in list.get_children():
			child.queue_free()
		var shown := 0
		for model: Array in event.items:
			if shown < SHOWN and (search.is_empty() or model[0].to_lower().contains(search.to_lower())):
				shown += 1
				_add_card(model[0], "", model[1], func() -> void:
					main.ask({"do": "set_narrator", "provider": event.provider, "model": model[0], "base_url": event.base_url}), list)
	if event.items.size() > 12:
		var search := _field("Search", false)
		search.text_changed.connect(fill)
		search.text_submitted.connect(func(_text: String) -> void:
			for card in list.get_children():
				if not card.is_queued_for_deletion():
					card.pressed.emit()
					return)
	_column.add_child(list)
	fill.call("")


func _field(hint: String, hidden: bool) -> LineEdit:
	var field := LineEdit.new()
	field.placeholder_text = hint
	field.secret = hidden
	if hidden:
		field.virtual_keyboard_type = LineEdit.KEYBOARD_TYPE_PASSWORD
	field.custom_minimum_size.y = Style.TOUCH
	_column.add_child(field)
	_first = field
	_typing = field
	if main.keyboard:
		focus_first()
	else:
		field.grab_focus.call_deferred()
	return field


func _primary(text: String) -> Button:
	var button := Button.new()
	button.text = text
	button.theme_type_variation = "Primary"
	button.custom_minimum_size.y = Style.TOUCH
	button.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	return button


func _add_card(title: String, about: String, fact: String, chosen: Callable, into: Control = null) -> void:
	var c: Dictionary = main.colours()
	var card := Card.new()
	card.setup(Style.box(c.raised, 14, c.edge), Style.box(c.lifted, 14, c.accent), title)
	var column := VBoxContainer.new()
	column.mouse_filter = Control.MOUSE_FILTER_IGNORE
	column.add_theme_constant_override("separation", 4)
	card.add_child(column)
	column.add_child(Style.label(title, "body", c, main.text_size))
	if not about.is_empty():
		column.add_child(Style.label(about, "soft", c, main.text_size))
	if not fact.is_empty():
		column.add_child(Style.label(fact, "small", c, main.text_size))
	card.pressed.connect(chosen)
	(into if into != null else _column).add_child(card)
	if _first == null:
		_first = card
		focus_first()
