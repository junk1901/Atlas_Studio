//! Godot 4의 장면 파일(`.tscn`). 그림 옆에 두면 끌어다 넣어 바로 쓸 수 있다.
//!
//! 형식은 Godot 4.8의 `resource_format_text.cpp`와 `sprite_frames.cpp`가 읽는 그대로다. 그림의 경로는 장면
//! 파일을 기준으로 적으므로 게임 폴더 어디에 두어도 된다.

use std::{collections::HashSet, fmt::Write};

use studio_core::{SheetMeta, TagDirection};

/// 이보다 작은 그림은 도트로 보고, 키워도 흐려지지 않게 한다. 화면의 미리보기와 같은 기준이다.
const PIXEL_ART: u32 = 256;

/// 장면 하나로 쓸 그림.
pub struct Sprite<'a> {
    /// 장면에서 보이는 이름.
    pub name: &'a str,
    /// 장면 파일과 같은 폴더에 있는 그림 파일의 이름.
    pub image: &'a str,
    /// 프레임 하나의 크기.
    pub size: (u32, u32),
    /// 여러 장이면 프레임이 놓인 자리.
    pub sheet: Option<&'a SheetMeta>,
    /// 프레임 안의 기준점. 장면의 원점이 된다. 없으면 그림의 가운데다.
    pub anchor: Option<(u32, u32)>,
    /// 끝나면 처음부터 되풀이한다.
    pub looped: bool,
}

/// 따옴표로 묶은 글자.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Godot가 이름에 쓰지 못하는 글자를 바꾼다.
fn clean(name: &str, banned: &[char], empty: &str) -> String {
    let name = name.replace(|c: char| c.is_control() || banned.contains(&c), "_");
    match name.trim() {
        "" => empty.into(),
        name => name.into(),
    }
}

/// 재생하는 차례대로 늘어놓은 프레임 번호. 왕복은 돌아오는 길까지 적는다. 양 끝은 한 번만 나온다.
fn order(from: u32, to: u32, direction: TagDirection) -> Vec<u32> {
    let there = from..=to;
    let back = (from + 1..to).rev();
    match direction {
        TagDirection::Forward => there.collect(),
        TagDirection::Reverse => there.rev().collect(),
        TagDirection::PingPong => there.chain(back).collect(),
        TagDirection::PingPongReverse => there.rev().chain(from + 1..to).collect(),
    }
}

/// 이름이 겹치지 않는 동작들. 구간이 없으면 전체가 동작 하나다.
fn animations(meta: &SheetMeta) -> Vec<(String, Vec<u32>)> {
    if meta.tags.is_empty() {
        let last = meta.frames.len() as u32 - 1;
        return vec![("default".into(), order(0, last, TagDirection::Forward))];
    }
    let mut taken = HashSet::new();
    let one = |tag: &studio_core::SheetTag| {
        let base = clean(&tag.name, &['/', ','], "default");
        let numbered = (2..).map(|n| format!("{base}_{n}"));
        let mut names = std::iter::once(base.clone()).chain(numbered);
        let name = names.find(|n| taken.insert(n.clone())).unwrap_or_default();
        (name, order(tag.from, tag.to, tag.direction))
    };
    meta.tags.iter().map(one).collect()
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
        let all = animations(meta);
        writeln!(
            out,
            "\n[sub_resource type=\"SpriteFrames\" id=\"animations\"]"
        )?;
        let ms = |i: u32| {
            f64::from(match meta.frames[i as usize].duration_ms {
                0 => 100,
                ms => ms,
            })
        };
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
    let name = clean(sprite.name, &['.', ':', '@', '/', '"', '%'], "그림");
    writeln!(out, "\n[node name={} type=\"{kind}\"]", quoted(&name))?;
    if sprite.size.0.max(sprite.size.1) <= PIXEL_ART {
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
    use studio_core::{Rect, SheetFrame, SheetTag};

    use super::*;

    #[test]
    fn tc_m23_04_frames_play_in_the_order_of_the_tag() {
        use TagDirection::*;
        for (direction, want) in [
            (Forward, vec![2, 3, 4, 5]),
            (Reverse, vec![5, 4, 3, 2]),
            (PingPong, vec![2, 3, 4, 5, 4, 3]),
            (PingPongReverse, vec![5, 4, 3, 2, 3, 4]),
        ] {
            assert_eq!(order(2, 5, direction), want);
            assert_eq!(order(3, 3, direction), [3], "한 장이면 한 번만 나온다");
        }
        assert_eq!(order(3, 4, PingPong), [3, 4]);
    }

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
        };
        let made = |meta: &SheetMeta| {
            scene(&Sprite {
                name: "기사 1.5",
                image: "기사 1.5.png",
                size: (32, 48),
                sheet: Some(meta),
                anchor: Some((16, 44)),
                looped: false,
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
            size: (1024, 512),
            sheet: None,
            anchor: None,
            looped: true,
        });
        let end = "\n[node name=\"성\" type=\"Sprite2D\"]\ntexture = ExtResource(\"1\")\n";
        assert!(text.ends_with(end), "큰 그림은 부드럽게 둔다: {text}");
    }
}
