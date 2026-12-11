# Main screen: layout and input forwarding only. Every line typed goes to the Rust core
# (TalecraftCore), which decides what happens. Everything goes through the terminal.
extends Control

var core = TalecraftCore.new()

@onready var transcript: RichTextLabel = %Transcript
@onready var input: LineEdit = %Input
@onready var version_label: Label = %Version


func _ready() -> void:
	version_label.text = "core v%s · not playable yet" % core.version()
	input.text_submitted.connect(_on_input_submitted)
	input.grab_focus()


func _on_input_submitted(text: String) -> void:
	input.clear()
	if text.strip_edges().is_empty():
		return
	transcript.push_color(Color(0.6, 0.63, 0.7))
	transcript.add_text("> " + text + "\n")
	transcript.pop()
	var reply: String = core.submit(text)
	if reply.is_empty():
		get_tree().quit()
		return
	transcript.add_text(reply + "\n\n")
