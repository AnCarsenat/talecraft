# The transcript's entries.
extends RefCounted

const Style = preload("res://ui/style.gd")


# The little markdown narrators write (**bold**, *italic*), as BBCode. Everything else in
# the text is shown as it is.
static func bbcode(text: String) -> String:
	var out := text.replace("[", "[lb]")
	var bold := RegEx.create_from_string("\\*\\*(?=\\S)(.+?)(?<=\\S)\\*\\*")
	out = bold.sub(out, "[b]$1[/b]", true)
	var italic := RegEx.create_from_string("(?<![\\w*])\\*(?=[^\\s*])(.+?)(?<=[^\\s*])\\*(?![\\w*])")
	return italic.sub(out, "[i]$1[/i]", true)


static func label(size: int, names: Array, color: Color) -> RichTextLabel:
	var text := RichTextLabel.new()
	text.bbcode_enabled = true
	text.fit_content = true
	text.scroll_active = false
	text.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	text.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	# A finger on the text scrolls the story; with a mouse, text can be selected.
	var touch := DisplayServer.is_touchscreen_available()
	text.selection_enabled = not touch
	text.mouse_filter = Control.MOUSE_FILTER_PASS
	text.add_theme_font_override("normal_font", Style.font(names))
	text.add_theme_font_override("bold_font", Style.font(names, 700))
	text.add_theme_font_override("italics_font", Style.font(names, 400, true))
	text.add_theme_color_override("default_color", color)
	for kind: String in ["normal", "bold", "italics"]:
		text.add_theme_font_size_override(kind + "_font_size", size)
	text.add_theme_constant_override("line_separation", int(size * 0.35))
	return text


static func narration(text: String, c: Dictionary, base: int) -> RichTextLabel:
	var label := label(int(base * 1.15), Style.SERIF, c.text)
	label.text = bbcode(text)
	return label


# One entry: {"kind", "text", "picture"?}.
static func entry(line: Dictionary, c: Dictionary, base: int) -> Control:
	var text: String = line.text
	match line.kind:
		"narration":
			return narration(text, c, base)
		"player":
			var said := label(base, Style.SANS, c.player)
			said.text = "[i]%s[/i]" % text.replace("[", "[lb]")
			var row := MarginContainer.new()
			row.add_theme_constant_override("margin_left", base)
			var bar := PanelContainer.new()
			var look := StyleBoxFlat.new()
			look.bg_color = Color.TRANSPARENT
			look.border_color = c.player
			look.border_width_left = 2
			look.content_margin_left = 12
			bar.add_theme_stylebox_override("panel", look)
			bar.mouse_filter = Control.MOUSE_FILTER_PASS
			bar.add_child(said)
			row.add_child(bar)
			return row
		"image":
			return picture(line, c, base)
		_:
			var note := label(int(base * 0.95), Style.SANS, c.soft if line.kind == "tool" else c.text)
			note.text = text.replace("[", "[lb]")
			var panel := PanelContainer.new()
			panel.add_theme_stylebox_override("panel", Style.box(Color(c.raised, 0.7), 12, Color.TRANSPARENT))
			panel.mouse_filter = Control.MOUSE_FILTER_PASS
			panel.add_child(note)
			return panel


static func picture(line: Dictionary, c: Dictionary, base: int) -> Control:
	var texture := load_picture(line.get("picture", ""))
	if texture == null:
		return Style.label("(A picture: %s)" % line.text, "soft", c, base)
	var view := TextureRect.new()
	view.texture = texture
	# Whole, never cropped. The game screen says how large (it knows the window).
	view.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	view.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	view.mouse_filter = Control.MOUSE_FILTER_PASS
	view.mouse_default_cursor_shape = Control.CURSOR_POINTING_HAND
	view.accessibility_name = line.text
	view.tooltip_text = line.text
	view.size_flags_horizontal = Control.SIZE_SHRINK_CENTER
	return view


static func load_picture(path: String) -> Texture2D:
	if path.is_empty() or not FileAccess.file_exists(path):
		return null
	# By what is in the file: generators don't always name it right.
	var bytes := FileAccess.get_file_as_bytes(path)
	var image := Image.new()
	var error := ERR_FILE_UNRECOGNIZED
	if bytes.size() > 12:
		if bytes[0] == 0xFF and bytes[1] == 0xD8:
			error = image.load_jpg_from_buffer(bytes)
		elif bytes[0] == 0x89:
			error = image.load_png_from_buffer(bytes)
		elif bytes.slice(0, 4).get_string_from_ascii() == "RIFF":
			error = image.load_webp_from_buffer(bytes)
	return ImageTexture.create_from_image(image) if error == OK else null
