//! Godot 4의 장면 파일(`.tscn`). 그림 옆에 두면 끌어다 넣어 바로 쓸 수 있다.
//!
//! 형식은 Godot 4.8의 `resource_format_text.cpp`와 `sprite_frames.cpp`가 읽는 그대로다. 그림의 경로는 장면
//! 파일을 기준으로 적으므로 게임 폴더 어디에 두어도 된다.

use std::fmt::Write;

use studio_core::NineSlice;

use crate::{
    engine::{PIXEL_ART, Sprite, animations, clean, shown_ms},
    tiles::Tileset,
};

/// 따옴표로 묶은 글자.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// 장면의 물체 이름.
fn node(sprite: &Sprite<'_>) -> String {
    let banned = ['.', ':', '@', '/', '"', '%'];
    quoted(&clean(sprite.name, &banned, "그림"))
}

/// 소리를 반복해 틀라고 Godot에 알리는 설정. `now`는 이미 있는 설정이고, 벌써 반복하면 바꿀 것이 없다.
/// Godot이 그 안에 적어 둔 것은 지킨다.
pub fn looping(now: Option<&str>) -> Option<String> {
    let has = |line: &str| now.is_some_and(|n| n.lines().any(|l| l.trim() == line));
    if has("loop=true") {
        return None;
    }
    Some(match now {
        Some(now) if has("loop=false") => now.replace("loop=false", "loop=true"),
        _ => "[remap]\n\nimporter=\"oggvorbisstr\"\ntype=\"AudioStreamOggVorbis\"\n\n[params]\n\nloop=true\n".into(),
    })
}

/// 타일셋(`.tres`). 빈 칸은 넣지 않는다.
pub fn tileset(sprite: &Sprite<'_>, set: &Tileset) -> String {
    let g = set.grid;
    let (w, h) = g.tile;
    let cells = set
        .filled
        .iter()
        .zip(0_u32..)
        .filter(|(filled, _)| **filled);
    let cells: String = cells
        .map(|(_, i)| format!("{}:{}/0 = 0\n", i % g.columns, i / g.columns))
        .collect();
    format!(
        "[gd_resource type=\"TileSet\" format=3]

[ext_resource type=\"Texture2D\" path={image} id=\"1\"]

[sub_resource type=\"TileSetAtlasSource\" id=\"tiles\"]
texture = ExtResource(\"1\")
margins = Vector2i({m}, {m})
separation = Vector2i({s}, {s})
texture_region_size = Vector2i({w}, {h})
{cells}
[resource]
tile_size = Vector2i({w}, {h})
sources/0 = SubResource(\"tiles\")
",
        image = quoted(sprite.image),
        m = g.margin,
        s = g.spacing,
    )
}

/// 타일셋을 골라 둔 `TileMapLayer`. 끌어다 놓고 바로 칠할 수 있다. `file`은 옆에 있는 타일셋의 이름이다.
pub fn tile_layer(sprite: &Sprite<'_>, file: &str) -> String {
    let sharp = match sprite.side <= PIXEL_ART {
        true => "texture_filter = 1\n",
        false => "",
    };
    format!(
        "[gd_scene format=3]

[ext_resource type=\"TileSet\" path={} id=\"1\"]

[node name={} type=\"TileMapLayer\"]
{sharp}tile_set = ExtResource(\"1\")
",
        quoted(file),
        node(sprite)
    )
}

/// 테두리는 그대로 두고 가운데만 늘리는 모양(`.tres`). 버튼이나 패널의 스타일 칸에 끌어다 놓는다.
pub fn style_box(sprite: &Sprite<'_>, s: &NineSlice) -> String {
    format!(
        "[gd_resource type=\"StyleBoxTexture\" format=3]

[ext_resource type=\"Texture2D\" path={} id=\"1\"]

[resource]
texture = ExtResource(\"1\")
texture_margin_left = {:?}
texture_margin_top = {:?}
texture_margin_right = {:?}
texture_margin_bottom = {:?}
",
        quoted(sprite.image),
        f64::from(s.left),
        f64::from(s.top),
        f64::from(s.right),
        f64::from(s.bottom),
    )
}

/// 크기를 바꿔도 테두리가 뭉개지지 않는 그림. `(w, h)`는 처음 크기다.
pub fn nine_patch(sprite: &Sprite<'_>, s: &NineSlice, (w, h): (u32, u32)) -> String {
    let sharp = match sprite.side <= PIXEL_ART {
        true => "texture_filter = 1\n",
        false => "",
    };
    format!(
        "[gd_scene format=3]

[ext_resource type=\"Texture2D\" path={} id=\"1\"]

[node name={} type=\"NinePatchRect\"]
{sharp}offset_right = {:?}
offset_bottom = {:?}
texture = ExtResource(\"1\")
patch_margin_left = {}
patch_margin_top = {}
patch_margin_right = {}
patch_margin_bottom = {}
",
        quoted(sprite.image),
        node(sprite),
        f64::from(w),
        f64::from(h),
        s.left,
        s.top,
        s.right,
        s.bottom,
    )
}

/// 여러 장이면 `AnimatedSprite2D`, 한 장이면 `Sprite2D`인 장면을 만든다.
pub fn scene(sprite: &Sprite<'_>) -> String {
    let mut out = format!(
        "[gd_scene format=3]\n\n[ext_resource type=\"Texture2D\" path={} id=\"1\"]\n",
        quoted(sprite.image)
    );
    // String에 쓰는 것은 실패하지 않는다.
    let _ = write_scene(&mut out, sprite);
    out
}

fn write_scene(out: &mut String, sprite: &Sprite<'_>) -> std::fmt::Result {
    let mut first = None;
    if let Some(meta) = sprite.sheet {
        for (i, f) in meta.frames.iter().enumerate() {
            let (r, s) = (f.rect, f.source);
            writeln!(
                out,
                "\n[sub_resource type=\"AtlasTexture\" id=\"frame_{i}\"]"
            )?;
            writeln!(out, "atlas = ExtResource(\"1\")")?;
            writeln!(out, "region = Rect2({}, {}, {}, {})", r.x, r.y, r.w, r.h)?;
            let (w, h) = (f.width - s.w, f.height - s.h);
            if w > 0 || h > 0 {
                // 잘라 낸 여백을 되살린다. 앞의 둘은 그림의 자리, 뒤의 둘은 더하는 크기다.
                writeln!(out, "margin = Rect2({}, {}, {w}, {h})", s.x, s.y)?;
            }
        }
        let all = animations(meta, &['/', ',']);
        writeln!(
            out,
            "\n[sub_resource type=\"SpriteFrames\" id=\"animations\"]"
        )?;
        let ms = |i: u32| f64::from(shown_ms(&meta.frames[i as usize]));
        let list: Vec<_> = all
            .iter()
            .map(|(name, frames)| {
                // 첫 장의 시간이 1이다. 다른 장은 그 몇 배인지 적는다.
                let one = ms(frames[0]);
                let shown: Vec<_> = frames
                    .iter()
                    .map(|&i| {
                        format!(
                            "{{\n\"duration\": {:?},\n\"texture\": SubResource(\"frame_{i}\")\n}}",
                            ms(i) / one
                        )
                    })
                    .collect();
                format!(
                    "{{\n\"frames\": [{}],\n\"loop\": {},\n\"name\": &{},\n\"speed\": {:?}\n}}",
                    shown.join(", "),
                    sprite.looped,
                    quoted(name),
                    1000.0 / one
                )
            })
            .collect();
        writeln!(out, "animations = [{}]", list.join(", "))?;
        first = all.into_iter().next().map(|a| a.0);
    }
    let kind = match first {
        Some(_) => "AnimatedSprite2D",
        None => "Sprite2D",
    };
    if sprite.glows() {
        writeln!(
            out,
            "\n[sub_resource type=\"CanvasItemMaterial\" id=\"glow\"]\nblend_mode = 1"
        )?;
    }
    writeln!(out, "\n[node name={} type=\"{kind}\"]", node(sprite))?;
    if sprite.glows() {
        writeln!(out, "material = SubResource(\"glow\")")?;
    }
    if sprite.side <= PIXEL_ART {
        writeln!(out, "texture_filter = 1")?;
    }
    match first {
        Some(name) => {
            writeln!(out, "sprite_frames = SubResource(\"animations\")")?;
            writeln!(out, "animation = &{}", quoted(&name))?;
            writeln!(out, "autoplay = {}", quoted(&name))?;
        }
        None => writeln!(out, "texture = ExtResource(\"1\")")?,
    }
    if let Some((x, y)) = sprite.anchor {
        writeln!(out, "centered = false")?;
        writeln!(
            out,
            "offset = Vector2({}, {})",
            -i64::from(x),
            -i64::from(y)
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use studio_core::{Rect, SheetFrame, SheetMeta, SheetTag, TagDirection};

    use super::*;

    #[test]
    fn tc_m23_04_a_sheet_becomes_a_scene_with_its_feet_at_the_origin() {
        let frame = |x, ms| SheetFrame {
            name: String::new(),
            rect: Rect {
                x,
                y: 0,
                w: 10,
                h: 20,
            },
            source: Rect {
                x: 3,
                y: 4,
                w: 10,
                h: 20,
            },
            width: 32,
            height: 48,
            duration_ms: ms,
        };
        let tag = |name: &str, from, to| SheetTag {
            name: name.into(),
            from,
            to,
            direction: TagDirection::Forward,
        };
        let mut meta = SheetMeta {
            schema_version: 1,
            frames: vec![frame(0, 80), frame(10, 160), frame(20, 0)],
            tags: vec![tag("걷기/\"S\"", 0, 1), tag("", 2, 2), tag("default", 2, 2)],
            effect: None,
        };
        let made = |meta: &SheetMeta| {
            scene(&Sprite {
                name: "기사 1.5",
                image: "기사 1.5.png",
                side: 48,
                sheet: Some(meta),
                anchor: Some((16, 44)),
                looped: false,
                tiles: None,
                nine: None,
                scale: 1,
            })
        };
        let text = made(&meta);
        for want in [
            "path=\"기사 1.5.png\"",
            "region = Rect2(10, 0, 10, 20)\nmargin = Rect2(3, 4, 22, 28)\n",
            "\"duration\": 2.0,\n\"texture\": SubResource(\"frame_1\")",
            "\"loop\": false,\n\"name\": &\"걷기_\\\"S\\\"\",\n\"speed\": 12.5\n",
            "\"name\": &\"default\",\n\"speed\": 10.0\n",
            "\"name\": &\"default_2\"",
            "[node name=\"기사 1_5\" type=\"AnimatedSprite2D\"]\ntexture_filter = 1\n",
            "autoplay = \"걷기_\\\"S\\\"\"\ncentered = false\noffset = Vector2(-16, -44)\n",
        ] {
            assert!(text.contains(want), "{want}\n---\n{text}");
        }
        meta.tags.clear();
        assert_eq!(made(&meta).matches("SubResource(\"frame_").count(), 3);
    }

    #[test]
    fn tc_m23_04_one_picture_becomes_a_plain_sprite() {
        let text = scene(&Sprite {
            name: "성",
            image: "성.png",
            side: 1024,
            sheet: None,
            anchor: None,
            looped: true,
            tiles: None,
            nine: None,
            scale: 1,
        });
        let end = "\n[node name=\"성\" type=\"Sprite2D\"]\ntexture = ExtResource(\"1\")\n";
        assert!(text.ends_with(end), "큰 그림은 부드럽게 둔다: {text}");
    }
}
