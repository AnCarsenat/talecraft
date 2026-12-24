# Colours, fonts and shapes, in one place. Two looks: dusk (dark) and parchment (light).
extends RefCounted

const LOOKS := {
	"dusk": {
		"ground": Color("14121f"), "deep": Color("0d0c16"), "raised": Color("211d33"),
		"lifted": Color("2d2745"), "edge": Color("3b3459"), "text": Color("ece5d6"),
		"soft": Color("a59fb8"), "accent": Color("e6a94a"), "on_accent": Color("1b1408"),
		"player": Color("8fc7d6"), "danger": Color("e2746a"),
	},
	"parchment": {
		"ground": Color("f1e8d6"), "deep": Color("e6dac2"), "raised": Color("faf4e6"),
		"lifted": Color("fffaf0"), "edge": Color("cdbd9c"), "text": Color("2f2618"),
		"soft": Color("6f614a"), "accent": Color("96511a"), "on_accent": Color("fff8ea"),
		"player": Color("1f5f73"), "danger": Color("a3322a"),
	},
}

# Fonts every system has some of; the last name is the system's own choice.
const SERIF := ["Literata", "Source Serif 4", "Georgia", "Noto Serif", "Droid Serif", "serif"]
const SANS := ["Inter", "Noto Sans", "Roboto", "Segoe UI", "Helvetica Neue", "sans-serif"]
const MONO := ["JetBrains Mono", "DejaVu Sans Mono", "Noto Sans Mono", "Menlo", "Consolas", "monospace"]
# What can be pressed is never smaller than this: 48 for a finger, less where there is a
# mouse and a keyboard (see `dense`).
static var TOUCH := 48
# How much room goes around and between things.
static var ROOM := 1.0


# A computer's screen: a mouse is more exact than a finger, and the window shows more.
static func dense(on: bool) -> void:
	TOUCH = 34 if on else 48
	ROOM = 0.6 if on else 1.0


static func room(points: float) -> int:
	return roundi(points * ROOM)


static func font(names: Array, weight := 400, italic := false) -> SystemFont:
	var font := SystemFont.new()
	# Android answers an unknown name with its usual font, so the search would end there.
	font.font_names = PackedStringArray([names[-1]] if OS.has_feature("android") else names)
	font.font_weight = weight
	font.font_italic = italic
	return font


static func box(color: Color, radius := 12, edge := Color.TRANSPARENT, pad := Vector2(16, 12)) -> StyleBoxFlat:
	var box := StyleBoxFlat.new()
	box.bg_color = color
	box.set_corner_radius_all(radius)
	pad *= ROOM
	box.content_margin_left = pad.x
	box.content_margin_right = pad.x
	box.content_margin_top = pad.y
	box.content_margin_bottom = pad.y
	if edge.a > 0:
		box.set_border_width_all(1)
		box.border_color = edge
	return box


static func theme(look: String, text_size: int) -> Theme:
	var c: Dictionary = LOOKS[look]
	var theme := Theme.new()
	theme.default_font = font(SANS)
	theme.default_font_size = text_size
	var none := StyleBoxEmpty.new()
	var ring := box(Color.TRANSPARENT, 12, c.accent)
	ring.set_border_width_all(2)

	theme.set_color("font_color", "Label", c.text)
	theme.set_color("default_color", "RichTextLabel", c.text)
	theme.set_color("selection_color", "RichTextLabel", Color(c.accent, 0.35))

	for state: String in ["normal", "hover", "pressed", "disabled"]:
		var fill: Color = {"normal": c.raised, "hover": c.lifted, "pressed": c.edge, "disabled": c.raised}[state]
		theme.set_stylebox(state, "Button", box(fill, 12, c.edge))
	theme.set_stylebox("focus", "Button", ring)
	theme.set_color("font_color", "Button", c.text)
	theme.set_color("font_hover_color", "Button", c.text)
	theme.set_color("font_focus_color", "Button", c.text)
	theme.set_color("font_pressed_color", "Button", c.accent)
	theme.set_color("font_disabled_color", "Button", Color(c.soft, 0.6))

	# The one thing to do next.
	theme.set_type_variation("Primary", "Button")
	for state: String in ["normal", "hover", "pressed"]:
		var fill: Color = {"normal": c.accent, "hover": c.accent.lightened(0.1), "pressed": c.accent.darkened(0.15)}[state]
		theme.set_stylebox(state, "Primary", box(fill))
	for state: String in ["font_color", "font_hover_color", "font_pressed_color", "font_focus_color"]:
		theme.set_color(state, "Primary", c.on_accent)
	theme.set_stylebox("disabled", "Primary", box(c.edge))

	# Quiet buttons, as in the top bar.
	theme.set_type_variation("Quiet", "Button")
	theme.set_stylebox("normal", "Quiet", box(Color.TRANSPARENT, 12, Color.TRANSPARENT, Vector2(12, 8)))
	theme.set_stylebox("hover", "Quiet", box(c.raised, 12, Color.TRANSPARENT, Vector2(12, 8)))
	theme.set_stylebox("pressed", "Quiet", box(c.lifted, 12, Color.TRANSPARENT, Vector2(12, 8)))
	theme.set_color("font_color", "Quiet", c.soft)

	# The line of a list that Enter would take.
	theme.set_type_variation("Chosen", "Button")
	for state: String in ["normal", "hover", "pressed"]:
		theme.set_stylebox(state, "Chosen", box(c.lifted, 12, c.accent, Vector2(12, 8)))

	# Things to tap instead of typing.
	theme.set_type_variation("Chip", "Button")
	for state: String in ["normal", "hover", "pressed"]:
		var fill: Color = {"normal": c.raised, "hover": c.lifted, "pressed": c.edge}[state]
		theme.set_stylebox(state, "Chip", box(fill, 22, c.edge, Vector2(16, 8)))

	for field: String in ["LineEdit", "TextEdit"]:
		theme.set_stylebox("normal", field, box(c.raised, 12, c.edge))
		theme.set_stylebox("focus", field, ring)
		theme.set_stylebox("read_only", field, box(c.deep, 12, c.edge))
		theme.set_color("font_color", field, c.text)
		theme.set_color("font_placeholder_color", field, c.soft)
		theme.set_color("caret_color", field, c.accent)
		theme.set_color("selection_color", field, Color(c.accent, 0.35))

	theme.set_stylebox("panel", "PanelContainer", box(c.raised, 16, c.edge))
	theme.set_stylebox("panel", "PopupMenu", box(c.raised, 12, c.edge, Vector2(8, 8)))
	theme.set_stylebox("hover", "PopupMenu", box(c.lifted, 8))
	theme.set_color("font_color", "PopupMenu", c.text)
	theme.set_color("font_hover_color", "PopupMenu", c.accent)
	theme.set_constant("v_separation", "PopupMenu", room(16))

	theme.set_stylebox("panel", "ScrollContainer", none)
	theme.set_stylebox("focus", "ScrollContainer", none)
	var grab := box(Color(c.soft, 0.35), 4, Color.TRANSPARENT, Vector2(3, 3))
	for bar: String in ["VScrollBar", "HScrollBar"]:
		theme.set_stylebox("scroll", bar, box(Color.TRANSPARENT, 4, Color.TRANSPARENT, Vector2(3, 3)))
		theme.set_stylebox("grabber", bar, grab)
		theme.set_stylebox("grabber_highlight", bar, grab)
		theme.set_stylebox("grabber_pressed", bar, grab)
	for kind: String in ["VBoxContainer", "HBoxContainer"]:
		theme.set_constant("separation", kind, room(12))
	for kind: String in ["h_separation", "v_separation"]:
		theme.set_constant(kind, "GridContainer", room(12))
		theme.set_constant(kind, "HFlowContainer", room(8))
	return theme


# The colours scripts can write in, so that they suit the look.
static func ink(colour: String, c: Dictionary) -> Color:
	var dark: bool = c.ground.get_luminance() < 0.5
	var inks := {
		"red": Color("e2746a"), "green": Color("8ccf7e"), "yellow": Color("e6c95a"),
		"blue": Color("7aa7e8"), "magenta": Color("d08ad8"), "cyan": Color("78c9cf"),
	}
	if inks.has(colour):
		return inks[colour] if dark else inks[colour].darkened(0.45)
	return c.soft if colour == "dim" else c.text


# A label. `kind` is "title", "heading", "body", "soft" or "small".
static func label(text: String, kind: String, c: Dictionary, base: int) -> Label:
	var label := Label.new()
	label.text = text
	label.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	match kind:
		"title":
			label.add_theme_font_override("font", font(SERIF, 600))
			label.add_theme_font_size_override("font_size", base * 2)
			label.add_theme_color_override("font_color", c.accent)
		"heading":
			label.add_theme_font_override("font", font(SERIF, 600))
			label.add_theme_font_size_override("font_size", int(base * 1.25))
		"soft":
			label.add_theme_color_override("font_color", c.soft)
		"small":
			label.add_theme_color_override("font_color", c.soft)
			label.add_theme_font_size_override("font_size", int(base * 0.8))
	return label
