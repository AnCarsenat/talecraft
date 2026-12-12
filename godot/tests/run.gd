# Headless tests for the Godot client. Run by the gauntlet (stage 8):
#   godot --headless --path godot -s tests/run.gd
# Exits 0 when every check passes, 1 otherwise.
extends SceneTree

var failures := 0


func check(ok: bool, what: String) -> void:
	if ok:
		print("  ok    ", what)
	else:
		print("  FAIL  ", what)
		failures += 1


func _initialize() -> void:
	print("Godot client tests")

	check(ClassDB.class_exists("TalecraftCore"), "the Rust extension registers TalecraftCore")
	if not ClassDB.class_exists("TalecraftCore"):
		quit(1)
		return

	var core = ClassDB.instantiate("TalecraftCore")
	var version: String = core.version()
	check(version.split(".").size() == 3, "core version looks like x.y.z (got %s)" % version)

	var reply: String = core.submit("hello")
	check(reply.contains("not playable yet"), "plain input gets the not-playable-yet reply")
	check(core.submit("/quit") == "", "/quit returns an empty reply (the client quits)")

	var main: Node = load("res://main.tscn").instantiate()
	root.add_child(main)
	await process_frame
	var version_label: Label = main.get_node("%Version")
	check(version_label.text.contains(version), "main screen shows the core version")
	var input: LineEdit = main.get_node("%Input")
	check(input.has_focus(), "the input line has focus")

	main.queue_free()
	print("%d failure(s)" % failures)
	quit(1 if failures > 0 else 0)
