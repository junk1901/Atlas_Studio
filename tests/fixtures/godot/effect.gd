# 푸른 바탕 위에 이펙트 둘의 첫 장을 나란히 그려 그림으로 남긴다. Rust 시험이 색을 견준다.
extends SceneTree

func _initialize() -> void:
	var view := SubViewport.new()
	view.size = Vector2i(32, 16)
	view.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	root.add_child(view)
	var sky := ColorRect.new()
	sky.color = Color8(40, 60, 80)
	sky.size = Vector2(32, 16)
	view.add_child(sky)
	for i in 2:
		var node: AnimatedSprite2D = load("res://character/%s.tscn" % ["타격", "횃불"][i]).instantiate()
		node.autoplay = ""
		node.position = Vector2(8 + i * 16, 8)
		view.add_child(node)
	for i in 3:
		await process_frame
	view.get_texture().get_image().save_png("res://이펙트.png")
	view.free()
	quit()
