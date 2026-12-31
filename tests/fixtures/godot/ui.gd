# 내보낸 단추를 원래보다 크게 늘려 그림으로 남기고, 폰트를 읽은 대로 적는다. Rust 시험이 원래 단추와 견준다.
extends SceneTree

func _initialize() -> void:
	for n in [1, 2]:
		var name: String = "단추" if n == 1 else "단추@%dx" % n
		var patch: NinePatchRect = load("res://ui/%s.tscn" % name).instantiate()
		var panel := Panel.new()
		panel.add_theme_stylebox_override("panel", load("res://ui/%s.tres" % name))
		panel.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
		for pair in [["scene", patch], ["style", panel]]:
			var view := SubViewport.new()
			view.size = Vector2i(60, 40) * n
			view.transparent_bg = true
			view.render_target_update_mode = SubViewport.UPDATE_ALWAYS
			root.add_child(view)
			view.add_child(pair[1])
			pair[1].size = Vector2(60, 40) * n
			for i in 3:
				await process_frame
			view.get_texture().get_image().save_png("res://%s-%d.png" % [pair[0], n])
			view.free()
	var font: FontFile = load("res://font/글꼴.ttf")
	var said := FileAccess.open("res://read.txt", FileAccess.WRITE)
	said.store_string("%s %s %s" % [font.get_font_name(), font.has_char(0xAC00), font.has_char(0xD7A3)])
	said.close()
	quit()
