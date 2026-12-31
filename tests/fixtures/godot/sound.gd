# 내보낸 소리를 두 바퀴 넘게 틀어 표본을 그대로 적는다. Rust 시험이 이음매를 본다.
extends SceneTree

func _initialize() -> void:
	var said := FileAccess.open("res://heard.txt", FileAccess.WRITE)
	for name in ["바람", "종"]:
		var stream: AudioStreamOggVorbis = load("res://audio/%s.ogg" % name)
		said.store_line("%s %s %d" % [name, stream.loop, roundi(stream.get_length() * 44100)])
	var playback: AudioStreamPlayback = load("res://audio/바람.ogg").instantiate_playback()
	playback.start(0.0)
	for frame in playback.mix_audio(1.0, 100000):
		said.store_line("%f" % frame.x)
	said.close()
	quit()
