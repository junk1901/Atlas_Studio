# 내보낸 장면을 Godot가 실제로 읽은 대로 적는다. Rust 시험이 이 값을 견준다.
extends SceneTree

func _init() -> void:
	var node: Node = load("res://character/걷기.tscn").instantiate()
	var made := {
		"type": node.get_class(),
		"name": str(node.name),
		"offset": [node.offset.x, node.offset.y],
		"centered": node.centered,
		"nearest": node.texture_filter == CanvasItem.TEXTURE_FILTER_NEAREST,
		"autoplay": str(node.autoplay),
		"animations": {},
	}
	var frames: SpriteFrames = node.sprite_frames
	for anim in frames.get_animation_names():
		var list := []
		for i in frames.get_frame_count(anim):
			var picture: AtlasTexture = frames.get_frame_texture(anim, i)
			var region := picture.region
			list.append({
				"size": [picture.get_width(), picture.get_height()],
				"region": [region.position.x, region.position.y],
				"seconds": frames.get_frame_duration(anim, i) / frames.get_animation_speed(anim),
				# 그림이 정말 들어왔는지, 빈 칸이 아닌지 본다.
				"empty": picture.atlas.get_image().get_region(Rect2i(region)).is_invisible(),
			})
		made["animations"][str(anim)] = {"frames": list, "loop": int(frames.get_animation_loop(anim)) if frames.has_method("get_animation_loop") else -1}
	node.free()
	print("STUDIO " + JSON.stringify(made))
	quit()
