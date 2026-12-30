# 장면마다 두 방향의 프레임 네 장씩을 발 위치(64, 116)에 맞춰 그려 그림으로 남긴다. Rust 시험이 원래 프레임과 견준다.
extends SceneTree

func _initialize() -> void:
	for scene in ["걷기", "잘라 낸 걷기"]:
		var view := SubViewport.new()
		view.size = Vector2i(512, 256)
		view.transparent_bg = true
		view.render_target_update_mode = SubViewport.UPDATE_ALWAYS
		root.add_child(view)
		for i in 8:
			var node: AnimatedSprite2D = load("res://character/%s.tscn" % scene).instantiate()
			node.autoplay = ""
			node.position = Vector2(i % 4 * 128 + 64, i / 4 * 128 + 116)
			view.add_child(node)
			node.animation = ["walk_S", "walk_N"][i / 4]
			node.frame = i % 4
		for i in 3:
			await process_frame
		view.get_texture().get_image().save_png("res://%s-그린 것.png" % scene)
		view.free()
	quit()
