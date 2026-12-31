# 내보낸 타일 장면에 타일을 원래 자리대로 칠해 그림으로 남긴다. Rust 시험이 원래 타일과 견준다.
extends SceneTree

func _initialize() -> void:
	var view := SubViewport.new()
	view.size = Vector2i(64, 48)
	view.transparent_bg = true
	view.render_target_update_mode = SubViewport.UPDATE_ALWAYS
	root.add_child(view)
	var map: TileMapLayer = load("res://tile/마을.tscn").instantiate()
	view.add_child(map)
	var source: TileSetAtlasSource = map.tile_set.get_source(0)
	for i in source.get_tiles_count():
		var at := source.get_tile_id(i)
		map.set_cell(at, 0, at)
	for i in 3:
		await process_frame
	view.get_texture().get_image().save_png("res://drawn.png")
	var said := FileAccess.open("res://read.txt", FileAccess.WRITE)
	said.store_string("%s %s %d %s %d" % [map.get_class(), map.name, source.get_tiles_count(), map.tile_set.tile_size, map.texture_filter])
	said.close()
	quit()
