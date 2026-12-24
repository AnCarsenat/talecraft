# Headless tests for the Godot client. Run by the gauntlet (stage 8):
#   godot --headless --path godot -s tests/run.gd -- --folder=<an empty folder>
# Plays a game with the stand-in narrator, in a window and on a phone's screen, and
# measures the layout. Exits 0 when every check passes, 1 otherwise.
extends SceneTree

const Style = preload("res://ui/style.gd")
const PHONE := Vector2i(390, 844)
const WINDOW := Vector2i(1280, 800)
const PATIENCE := 1500

var failures := 0
var main: Control


func check(ok: bool, what: String) -> void:
	if ok:
		print("  ok    ", what)
	else:
		print("  FAIL  ", what)
		failures += 1


func until(done: Callable, what: String) -> void:
	for i in PATIENCE:
		if done.call():
			return
		await create_timer(0.01).timeout
	check(false, what + " (waited too long)")


func fit(window: Vector2i) -> void:
	root.size = window
	for i in 5:
		await process_frame


func press(code: Key, shift := false, ctrl := false) -> void:
	for down: bool in [true, false]:
		var event := InputEventKey.new()
		event.keycode = code
		event.shift_pressed = shift
		event.ctrl_pressed = ctrl
		event.pressed = down
		root.push_input(event)
	await process_frame


# Types letters, one key after the other, at whatever has the focus.
func type(text: String) -> void:
	for letter in text:
		var event := InputEventKey.new()
		event.unicode = letter.unicode_at(0)
		event.keycode = OS.find_keycode_from_string(letter.to_upper())
		event.pressed = true
		root.push_input(event)
	await process_frame
	await process_frame


func keys_said() -> String:
	return main._keys.text


func focused() -> Control:
	return root.gui_get_focus_owner()


# From the menu into a game, through it and back, without a mouse.
func keys_only() -> void:
	await fit(WINDOW)
	var menu: Control = main.screen
	check(focused() == menu._first and menu._first != null, "the menu starts with something chosen")
	check(main._keys.is_visible_in_tree() and main._keys.text.contains("Enter open"), "the keys are shown")
	await press(KEY_DOWN)
	check(focused() != menu._first, "arrows move on")
	await type("tower")
	check(menu._find.has_focus() and menu._find.text == "tower", "typing looks for a scenario (%s)" % menu._find.text)
	var left: Array = menu._cards.filter(func(card: Array) -> bool: return card[0].visible)
	check(left.size() == 1 and not menu._new.visible, "only what fits is left")
	check(left[0][0]._marked, "and it shows that Enter opens it")
	await press(KEY_ESCAPE)
	check(menu._find.text.is_empty() and focused() == menu._first, "Esc shows all again")
	check(not left[0][0]._marked, "with nothing marked but what has the focus")
	await type("xyzzy")
	check(menu._new.visible and menu._new.find_child("Idea", true, false).text == "Make this: xyzzy", "nothing like it: a new one")
	await press(KEY_ESCAPE)

	await press(KEY_L, false, true)
	check(main.overlaid() and focused().text == "Done", "Ctrl+L opens the look")
	for i in 12:
		await press(KEY_TAB)
		if not main._overlays[0].content.is_ancestor_of(focused()):
			check(false, "the focus stays in what is open")
			break
	await press(KEY_ESCAPE)
	await process_frame
	check(not main.overlaid() and focused() == menu._first, "Esc closes it, and the focus is back")

	await type("lamp")
	await press(KEY_ENTER)
	await until(func() -> bool: return main.screen.get_script() == main.GameScreen and main.screen._title != "", "Enter opens it")
	for i in 3:
		await process_frame
	var game: Control = main.screen
	check(focused() == game._entry, "the line is ready to type in")
	await press(KEY_TAB)
	check(focused().text == "→ The hall", "Tab goes to the actions")
	await press(KEY_RIGHT)
	var second := focused()
	await press(KEY_LEFT)
	check(second != focused() and focused().text == "→ The hall", "arrows go along them")
	await type("/ta")
	check(focused() == game._entry and game._entry.text == "/ta", "typing goes back to the line (%s)" % game._entry.text)
	await until(func() -> bool: return game._suggest.visible and game._suggested_for == "/ta", "suggestions")
	var rows: Array = game._suggestions()
	await press(KEY_UP)
	check(game._chosen == rows.size() - 1 and rows[-1].theme_type_variation == "Chosen", "arrows choose a suggestion")
	await press(KEY_DOWN)
	await press(KEY_ENTER)
	check(game._entry.text == "/take " and not game._busy, "Enter fills in what needs more")
	await until(func() -> bool: return game._suggest.visible and game._suggested_for == "/take ", "things to take")
	await press(KEY_ENTER)
	await until(func() -> bool: return not game._busy and story().contains("Taken:"), "Enter runs what is complete")
	await type("wait")
	await press(KEY_UP)
	check(game._entry.text.begins_with("/take "), "up: the line before")
	await press(KEY_DOWN)
	check(game._entry.text == "wait", "down: back to what was being typed")
	await press(KEY_ESCAPE)
	check(game._entry.text.is_empty() and main.screen == game, "Esc clears the line first")

	await press(KEY_K, false, true)
	check(main.overlaid(), "Ctrl+K opens the palette")
	check_layout("the palette")
	await type("hall")
	await press(KEY_ENTER)
	await until(func() -> bool: return not game._busy and story().contains("The hall"), "it does what was found")
	check(not main.overlaid(), "and closes")
	await process_frame
	check(focused() == game._entry, "the line is ready again")

	# Tab goes from part to part, and back with Shift; each part has its own keys.
	var parts := []
	for i in 5:
		await press(KEY_TAB)
		parts.append(game.Region.keys()[game._region_of(focused())])
	check(parts == ["ACTIONS", "STORY", "PANELS", "BAR", "LINE"], "Tab goes round the parts %s" % [parts])
	await press(KEY_TAB, true)
	check(game._region_of(focused()) == game.Region.BAR, "Shift+Tab goes back")
	await press(KEY_RIGHT)
	check(focused().text == "More", "arrows move along the bar (%s)" % focused().text)
	await press(KEY_ENTER)
	check(game._more.visible, "Enter opens More")
	game._more.hide()
	focused().grab_focus()
	await press(KEY_TAB, true)
	check(game._region_of(focused()) == game.Region.PANELS and game._ring.visible, "the panels, with a ring around")
	var first: String = focused().text
	await press(KEY_DOWN)
	check(focused().text != first and focused().is_in_group("panel_lines"), "arrows go from line to line")
	var lines: Array = game._panel_lines()
	lines.filter(func(l: Label) -> bool: return l.text.contains("brass lamp"))[0].grab_focus()
	await press(KEY_ENTER)
	check(main.overlaid() and main._overlays[0].content._find.text == "brass lamp", "Enter lists what can be done with it")
	await press(KEY_ESCAPE)
	await process_frame
	game._scroll.grab_focus()
	game._scroll.scroll_vertical = 0
	await press(KEY_END)
	check(game._scroll.scroll_vertical >= 0 and keys_said().contains("scroll"), "the story scrolls with the keys")
	await press(KEY_ESCAPE)
	check(focused() == game._entry, "Esc: back to the line")
	await press(KEY_ESCAPE)
	await until(func() -> bool: return main.screen.get_script() == main.MenuScreen and main.menu.last != null, "Esc leaves")
	for i in 3:
		await process_frame
	check(focused() == main.screen._first and main.screen._first.accessibility_name.begins_with("Go on"), "and Enter would go on")
	main.open_narrator()
	await until(func() -> bool: return not main.screen._options.is_empty(), "the narrators")
	for i in 3:
		await process_frame
	check(main.screen.is_ancestor_of(focused()), "choosing the narrator starts with one chosen")
	await press(KEY_ESCAPE)
	check(main.screen.get_script() == main.MenuScreen, "Esc goes back to the menu")


func say(line: String) -> void:
	main.screen._say(line)
	await until(func() -> bool: return not main.screen._busy, "an answer to " + line)
	for i in 3:
		await process_frame


func story() -> String:
	var text := ""
	for line: Dictionary in main.screen._entries:
		text += line.text + "\n"
	return text


# Every control inside `node` that is shown, with its place in the window.
func shown(node: Node) -> Array[Control]:
	var found: Array[Control] = []
	for child in node.get_children():
		if child is Control and child.is_visible_in_tree():
			found.append(child)
			found.append_array(shown(child))
	return found


# Nothing may stick out sideways (but what scrolls sideways), and what is pressed must be
# big enough for a finger.
func check_layout(where: String) -> void:
	var wide: Array[String] = []
	var small: Array[String] = []
	for control in shown(main):
		var parent := control.get_parent()
		var scrolls := false
		while parent is Control:
			scrolls = scrolls or (parent is ScrollContainer and parent.horizontal_scroll_mode != ScrollContainer.SCROLL_MODE_DISABLED)
			parent = parent.get_parent()
		var box := control.get_global_rect()
		if not scrolls and (box.position.x < -1 or box.end.x > root.size.x + 1):
			wide.append("%s %s" % [control.get_class(), box])
		if control is Button and (box.size.y < Style.TOUCH - 1 or box.size.x < Style.TOUCH - 1):
			small.append("%s %s" % [control.text, box.size])
	check(wide.is_empty(), "%s: everything fits the width %s" % [where, wide.slice(0, 3)])
	check(small.is_empty(), "%s: buttons are big enough to touch %s" % [where, small.slice(0, 3)])


func _initialize() -> void:
	print("Godot client tests")
	var folder := ""
	for argument in OS.get_cmdline_user_args():
		if argument.begins_with("--folder="):
			folder = argument.trim_prefix("--folder=")
	check(ClassDB.class_exists("TalecraftCore"), "the Rust extension registers TalecraftCore")
	check(not folder.is_empty(), "tests get a folder of their own (-- --folder=...)")
	if failures > 0:
		quit(1)
		return
	DirAccess.make_dir_recursive_absolute(folder)
	var config := FileAccess.open(folder.path_join("config.toml"), FileAccess.WRITE)
	config.store_string("[text.demo]\nprovider = \"mock\"\nmodel = \"stand-in\"\n")
	config.close()

	main = load("res://main.tscn").instantiate()
	root.add_child(main)
	check(main.core.version().split(".").size() == 3, "the core has a version")
	check(main.core.ask("{\"do\":\"dance\"}") != "", "a request that makes no sense is refused")
	await until(func() -> bool: return not main.menu.is_empty(), "the menu")

	for size: Array in [["window", WINDOW], ["phone", PHONE]]:
		await fit(size[1])
		check(main.compact == (size[0] == "phone"), "menu on a %s: the right layout" % size[0])
		check_layout("menu on a " + size[0])

	await keys_only()
	await fit(PHONE)

	# A game, on a phone, by tapping.
	main.ask({"do": "new", "name": "lamp-and-key"})
	await until(func() -> bool: return main.screen.get_script() == main.GameScreen and main.screen._title != "", "the game")
	for i in 3:
		await process_frame
	check(story().contains("Cave mouth"), "the story opens")
	check_layout("game on a phone")
	var chips := []
	for chip: Button in main.screen._tray.get_children():
		chips.append(chip.text)
	check("→ The hall" in chips, "ways out are there to tap %s" % [chips])
	var take: Button = main.screen._tray.get_children().filter(func(b: Button) -> bool: return b.text == "Take brass lamp")[0]
	take.pressed.emit()
	await until(func() -> bool: return not main.screen._busy, "the lamp")
	check(story().contains("Taken: brass lamp."), "a tap takes the lamp")

	main.screen._open_drawer()
	for i in 3:
		await process_frame
	check_layout("panels on a phone")
	main.screen.go_back()
	check(main.screen._drawer == null, "back closes the panels, not the game")

	# The narrator, and the prefix of the voice that is chosen.
	main.screen._entry.text = "I hum"
	main.screen._submit()
	await until(func() -> bool: return not main.screen._busy, "the narrator")
	check(story().contains("(mock narrator)"), "the narrator answers")
	check(main.screen._live == null, "the live text makes way for the final one")
	main.screen._set_voice(2)
	main.screen._entry.text = "who am I"
	main.screen._submit()
	await until(func() -> bool: return not main.screen._busy, "an answer")
	check(story().contains("? who am I"), "Ask puts a ? before the line")
	main.screen._set_voice(0)

	# Several lines, typed or pasted, are one message, in a box that grows with them.
	var entry: TextEdit = main.screen._entry
	var low := entry.size.y
	entry.grab_focus()
	entry.insert_text_at_caret("a farm\ncows\nand hens")
	for i in 3:
		await process_frame
	check(entry.size.y > low and not main.screen._busy, "the box grows, and nothing is sent")
	check_layout("several lines on a phone")
	entry.insert_text_at_caret("\nmore".repeat(30))
	for i in 3:
		await process_frame
	check(entry.size.y < low * 5, "but only so far (%d)" % entry.size.y)
	check_layout("many lines on a phone")
	main.screen._write("a farm\nand hens")
	await press(KEY_ENTER)
	await until(func() -> bool: return not main.screen._busy and entry.text.is_empty(), "Enter sends")
	check(story().contains("a farm\nand hens"), "Enter sends all the lines")
	await press(KEY_UP)
	check(entry.text == "a farm\nand hens", "up brings them back")
	await press(KEY_ENTER, true)
	check(entry.text == "a farm\nand hens\n", "Shift+Enter is a new line")
	entry.clear()
	main.screen._more.index_pressed.emit(0)
	await until(func() -> bool: return not main.screen._busy, "going on")
	check(story().contains("/continue"), "the story goes on by itself")

	# Turning the phone, and another look, keep the story.
	var before := story()
	await fit(WINDOW)
	check(not main.compact and story() == before, "a wider window keeps the story")
	check_layout("game in a window")
	check(main.screen._side.get_child_count() >= 2, "the panels are beside the story")
	main.set_look("parchment", 30, false)
	await fit(PHONE)
	check_layout("large text on a phone")
	check(story() == before, "another look keeps the story")

	main.screen._entry.text = "/dr"
	main.screen._on_typed("/dr")
	await until(func() -> bool: return main.screen._suggest.visible, "suggestions")
	main.screen._suggest.get_child(0).get_child(0).pressed.emit()
	check(main.screen._entry.text == "/drop ", "a suggestion fills the line (%s)" % main.screen._entry.text)

	await say("/undo")
	main.screen.go_back()
	await until(func() -> bool: return main.screen.get_script() == main.MenuScreen and main.menu.last != null, "the menu again")
	check(main.menu.last != null and main.menu.last.title == "The Lamp and the Key", "the game can go on")
	check_layout("menu with large text")

	# A new scenario is made in the game screen: say what it should be.
	main.screen.find_child("New", true, false).pressed.emit()
	await until(func() -> bool: return main.screen.get_script() == main.GameScreen and not main.screen._entries.is_empty(), "a new scenario")
	check(main.screen._entries[0].text.begins_with("What should it be?"), "it asks what it should be")
	check(main.screen._screen.actions.is_empty() and main.screen._screen.panels.is_empty(), "nothing is given: no rooms, no things")
	await say("a dating sim where everyone is a lighthouse")
	check(main.screen._entries[-1].kind == "narration", "and the narrator answers")
	check_layout("a new scenario")
	main.screen.go_back()
	await until(func() -> bool: return main.screen.get_script() == main.MenuScreen, "the menu after it")

	# A script's screen: drawn, with keys to tap and to press, and a clock.
	var scene := folder.path_join("scenarios/catch")
	DirAccess.make_dir_recursive_absolute(scene.path_join("scripts"))
	var script := FileAccess.open(scene.path_join("scripts/catch.lua"), FileAccess.WRITE)
	script.store_string("""
local function n(ctx, k) return ctx.get("/world/flags/" .. k) or 0 end
tc.screen { draw = function(ctx) return { "{red}#{/}[b]" .. n(ctx, "x"), "time " .. n(ctx, "t") } end,
  keys = { { "a", "Strike" }, { "left", "Back" } },
  key = function(ctx, key) ctx.set("/world/flags/x", n(ctx, "x") + 1) end,
  every = 0.05, tick = function(ctx) ctx.set("/world/flags/t", n(ctx, "t") + 1) end }
""")
	script.close()
	FileAccess.open(scene.path_join("story.md"), FileAccess.WRITE).store_string("# Catch")
	main.ask({"do": "menu"})
	main.ask({"do": "new", "name": "catch"})
	await until(func() -> bool: return main.screen.get_script() == main.GameScreen and main.screen._canvas.visible, "the script's screen")
	for i in 3:
		await process_frame
	check(main.screen._canvas_text.get_parsed_text().begins_with("#[b]0"), "the screen is drawn as it is")
	check(main.screen._canvas_keys.get_child(0).text == "A  Strike", "its keys are there, in order")
	await fit(WINDOW)
	check(main.screen._canvas_text.get_theme_font_size("normal_font_size") >= main.text_size, "the screen is large enough to read at once")
	main.screen._canvas_cells = Vector2i(60, 24) # as if it were a big one
	main.screen._fit_top()
	var letters: int = main.screen._canvas_text.get_theme_font_size("normal_font_size")
	await fit(WINDOW * 2)
	var larger: int = main.screen._canvas_text.get_theme_font_size("normal_font_size")
	check(larger > letters, "and grows with the window (%d, %d)" % [letters, larger])
	await fit(PHONE)
	check_layout("a script's screen on a phone")
	main.screen._canvas_keys.get_child(0).pressed.emit()
	await until(func() -> bool: return main.screen._canvas_text.get_parsed_text().begins_with("#[b]1"), "a tapped key")
	var strike := InputEventKey.new()
	strike.keycode = KEY_A
	strike.unicode = 97
	strike.pressed = true
	check(focused() == main.screen._canvas_panel, "the screen is ready to play")
	main.screen._input(strike)
	await until(func() -> bool: return main.screen._canvas_text.get_parsed_text().begins_with("#[b]2"), "a pressed key")
	await until(func() -> bool: return not main.screen._canvas_text.get_parsed_text().ends_with("time 0"), "time")
	check(main.screen._entries.all(func(l: Dictionary) -> bool: return l.kind != "player"), "keys leave no lines in the story")
	# A picture: beside the screen where there is room, else in the story; never cropped,
	# never in both places.
	var file := folder.path_join("picture.png")
	Image.create(768, 512, false, Image.FORMAT_RGB8).save_png(file)
	var game: Control = main.screen
	var drawn := {"kind": "image", "text": "a fighter", "picture": file}
	game._entries.append(drawn)
	game._add(drawn)
	await fit(WINDOW)
	check(game._scene.is_visible_in_tree() and not game._newest.visible, "a picture goes beside the screen")
	check(is_equal_approx(snappedf(game._scene.size.x / game._scene.size.y, 0.1), 1.5), "whole, not cropped %s" % game._scene.size)
	check(game._scene.global_position.x >= game._canvas.get_global_rect().end.x, "next to it, not over it")
	check(game._scroll.size.y > 200, "the story keeps its room (%d)" % game._scroll.size.y)
	check_layout("a picture beside a script's screen")
	await press(KEY_F2)
	check(main.overlaid() and main._overlays[0].content.custom_minimum_size.x > game._scene.size.x, "F2 shows it large")
	await press(KEY_ESCAPE)
	await press(KEY_F3)
	var caption: Label = game._newest.get_meta("caption")
	check(not game._scene.visible and not game._newest.visible and caption.visible, "F3 hides it: a line says what it showed")
	await press(KEY_F3)
	check(game._scene.visible and not caption.visible, "F3 shows it again")
	game._scene.get_child(0).pressed.emit()
	check(not game._scene.visible and caption.visible, "so does the × on it")
	game._add(drawn)
	game._entries.append(drawn)
	check(game._scene.visible, "a new picture shows pictures again")
	await fit(PHONE)
	check(not game._scene.visible and game._newest.is_visible_in_tree(), "on a phone it is in the story")
	check(game._newest.size.y <= PHONE.y * 0.43, "and not taller than there is room %s" % game._newest.size)
	check_layout("a picture on a phone")
	game.focus_first()
	for i in 3:
		await process_frame
	await press(KEY_TAB)
	await type("at last")
	check(main.screen._entry.text == "at last", "in the line, its keys are letters (%s)" % main.screen._entry.text)
	await press(KEY_ENTER)
	await until(func() -> bool: return not main.screen._busy and story().contains("at last"), "an answer beside the screen")
	await process_frame
	check(focused() == main.screen._entry, "the talk goes on in the line")
	await press(KEY_ESCAPE)
	check(focused() == main.screen._canvas_panel, "Esc goes back to playing")
	main.screen.go_back()
	await until(func() -> bool: return main.screen.get_script() == main.MenuScreen, "the menu after it")

	main.open_narrator()
	await until(func() -> bool: return not main.screen._options.is_empty(), "the narrators")
	for i in 3:
		await process_frame
	check_layout("narrators with large text")

	var prose = load("res://ui/prose.gd")
	check(prose.bbcode("**Run**, *now* [b]") == "[b]Run[/b], [i]now[/i] [lb]b]", "markdown becomes BBCode, BBCode doesn't")
	check(prose.bbcode("2 * 3 * 4") == "2 * 3 * 4", "a lone star is a star")

	main.queue_free()
	await process_frame
	print("%d failure(s)" % failures)
	quit(1 if failures > 0 else 0)
