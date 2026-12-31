//! 몸 그림 위에 파츠를 프레임마다 맞춰 겹친다.

use image::{RgbaImage, imageops};
use studio_core::{Direction, PartLayer, PartProblem, SheetTag};

use crate::atlas::Frame;

/// 프레임으로 펼친 그림. 시트가 아니면 프레임이 하나고 구간이 없다.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub frames: Vec<Frame>,
    pub tags: Vec<SheetTag>,
}

impl Sheet {
    fn direction(&self, frame: usize) -> Option<Direction> {
        let holds = |t: &&SheetTag| (t.from as usize..=t.to as usize).contains(&frame);
        Some(self.tags.iter().find(holds)?.facing()?.1)
    }

    /// 동작이 하나뿐이면 이름이 달라도 방향으로 맞출 수 있다.
    fn one_action(&self) -> bool {
        let mut actions = self
            .tags
            .iter()
            .map(|t| t.facing().map(|(action, _)| action));
        let first = actions.next().flatten();
        first.is_some() && actions.all(|a| a == first)
    }
}

/// 몸의 프레임마다 겹칠 파츠의 프레임. 하나라도 맞지 않으면 까닭을 모두 알린다. `layer`는 몇 번째 파츠인지다.
pub fn fit(body: &Sheet, part: &Sheet, layer: u32) -> Result<Vec<usize>, PartProblem> {
    let problem = |message: String, missing| PartProblem {
        layer,
        message,
        missing,
    };
    let (many, few) = (body.frames.len(), part.frames.len());
    let named = !body.tags.is_empty() && !part.tags.is_empty();
    let map = if named {
        match_tags(body, part).map_err(|(message, missing)| problem(message, missing))?
    } else if many == few {
        (0..many).collect()
    } else {
        let message = if many == 1 {
            format!("몸은 한 장인데 이 그림은 {few}장입니다. 몸도 프레임으로 나눠 주세요")
        } else if few == 1 {
            format!(
                "몸은 {many}장인데 이 그림은 한 장입니다. 여러 장이 든 시트면 먼저 프레임으로 나눠 주세요"
            )
        } else {
            format!("몸은 {many}장인데 이 그림은 {few}장입니다")
        };
        return Err(problem(message, vec![]));
    };
    let size = |f: &Frame| f.image.dimensions();
    let pairs = body.frames.iter().zip(&map);
    match pairs
        .map(|(b, i)| (size(b), size(&part.frames[*i])))
        .find(|(b, p)| b != p)
    {
        Some(((w, h), (pw, ph))) => Err(problem(
            format!("한 장의 크기가 다릅니다. 몸은 {w}×{h}이고 이 그림은 {pw}×{ph}입니다"),
            vec![],
        )),
        None => Ok(map),
    }
}

type Mismatch = (String, Vec<String>);

/// 이름이 같은 구간끼리 맞춘다.
fn match_tags(body: &Sheet, part: &Sheet) -> Result<Vec<usize>, Mismatch> {
    let loose = body.one_action() && part.one_action();
    let twin = |tag: &SheetTag| {
        let same = |t: &&SheetTag| t.name.to_lowercase() == tag.name.to_lowercase();
        let way = |t: &SheetTag| t.facing().map(|(_, d)| d);
        let turned = |t: &&SheetTag| loose && way(t) == way(tag);
        let mut tags = part.tags.iter();
        tags.clone().find(same).or_else(|| tags.find(turned))
    };
    let mut map = vec![None; body.frames.len()];
    let (mut missing, mut uneven) = (vec![], vec![]);
    for tag in &body.tags {
        let Some(found) = twin(tag) else {
            missing.push(tag.name.clone());
            continue;
        };
        let (want, have) = (tag.to - tag.from + 1, found.to - found.from + 1);
        if want != have {
            uneven.push(format!(
                "{}은(는) 몸이 {want}장, 이 그림이 {have}장",
                tag.name
            ));
        }
        for i in 0..want.min(have) {
            map[(tag.from + i) as usize] = Some((found.from + i) as usize);
        }
    }
    if !missing.is_empty() {
        return Err((
            "몸에 있는 방향이나 동작이 이 그림에 없습니다".into(),
            missing,
        ));
    }
    if !uneven.is_empty() {
        return Err((format!("장수가 다릅니다. {}", uneven.join(", ")), vec![]));
    }
    map.into_iter().collect::<Option<_>>().ok_or_else(|| {
        let message =
            "몸에 이름이 없는 프레임이 있습니다. 몸을 다시 나누고 줄마다 이름을 붙여 주세요";
        (message.into(), vec![])
    })
}

/// 몸의 프레임마다 파츠를 아래에서 위로 겹친 그림. `fit`이 맞춘 파츠만 준다.
pub fn stack(body: &Sheet, layers: &[(&PartLayer, &Sheet, Vec<usize>)]) -> Vec<RgbaImage> {
    let one = |(i, base): (usize, &Frame)| {
        let way = body.direction(i);
        let mut image = RgbaImage::new(base.image.width(), base.image.height());
        let put = |image: &mut RgbaImage, behind: bool| {
            for (layer, part, map) in layers.iter().filter(|l| l.0.behind(way) == behind) {
                let (x, y) = (layer.x.into(), layer.y.into());
                imageops::overlay(image, &part.frames[map[i]].image, x, y);
            }
        };
        put(&mut image, true);
        imageops::overlay(&mut image, &base.image, 0, 0);
        put(&mut image, false);
        image
    };
    body.frames.iter().enumerate().map(one).collect()
}

/// 옮긴 파츠의 보이는 픽셀이 그림 밖으로 나가는가.
pub fn cut(layer: &PartLayer, part: &Sheet, map: &[usize]) -> bool {
    map.iter().any(|i| {
        let image = &part.frames[*i].image;
        let (w, h) = (i64::from(image.width()), i64::from(image.height()));
        image.enumerate_pixels().any(|(x, y, p)| {
            let (x, y) = (
                i64::from(x) + i64::from(layer.x),
                i64::from(y) + i64::from(layer.y),
            );
            p.0[3] > 0 && !((0..w).contains(&x) && (0..h).contains(&y))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use studio_core::{PartDepth, PartSlot, TagDirection};

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);
    const GREEN: Rgba<u8> = Rgba([0, 200, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 200, 255]);
    const NONE: Rgba<u8> = Rgba([0; 4]);

    /// 구간마다 `each`장이고, 장마다 `at`에서 시작하는 2×2 사각형이 있는 6×6 그림.
    fn sheet(names: &[&str], each: u32, color: Rgba<u8>, at: (u32, u32)) -> Sheet {
        let image = RgbaImage::from_fn(6, 6, |x, y| {
            let inside = (at.0..at.0 + 2).contains(&x) && (at.1..at.1 + 2).contains(&y);
            if inside { color } else { NONE }
        });
        let count = each * (names.len() as u32).max(1);
        Sheet {
            frames: (0..count)
                .map(|i| Frame {
                    name: i.to_string(),
                    image: image.clone(),
                    duration_ms: 80,
                })
                .collect(),
            tags: (0..)
                .zip(names)
                .map(|(i, name)| SheetTag {
                    name: (*name).into(),
                    from: i * each,
                    to: i * each + each - 1,
                    direction: TagDirection::Forward,
                })
                .collect(),
        }
    }

    fn layer(slot: PartSlot, x: i32, y: i32) -> PartLayer {
        PartLayer {
            item: "a".into(),
            slot,
            depth: PartDepth::Auto,
            x,
            y,
        }
    }

    #[test]
    fn tc_m11_01_parts_cover_each_other_in_order_and_by_direction() {
        let ways = ["walk_S", "walk_N", "walk_E"];
        let body = sheet(&ways, 2, RED, (2, 2));
        let cape = sheet(&ways, 2, GREEN, (2, 3));
        let sword = sheet(&ways, 2, BLUE, (3, 2));
        let all = [
            (
                &layer(PartSlot::Back, 0, 0),
                &cape,
                fit(&body, &cape, 0).unwrap(),
            ),
            (
                &layer(PartSlot::RightHand, 0, 0),
                &sword,
                fit(&body, &sword, 1).unwrap(),
            ),
        ];
        let made = stack(&body, &all);
        assert_eq!(made.len(), 6);
        // 몸, 망토, 칼이 모두 겹치는 곳과 둘씩 겹치는 곳을 본다.
        let look = |i: usize| {
            [(3, 3), (2, 3), (3, 2), (4, 2), (2, 4), (0, 0)].map(|(x, y)| *made[i].get_pixel(x, y))
        };
        // 앞을 보면 망토는 몸 뒤, 칼은 맨 앞이다.
        assert_eq!(look(0), [BLUE, RED, BLUE, BLUE, GREEN, NONE]);
        assert_eq!(look(1), look(0));
        // 뒤를 보면 망토가 몸을 가리고 칼은 몸 뒤로 간다.
        assert_eq!(look(2), [GREEN, GREEN, RED, BLUE, GREEN, NONE]);
        // 오른쪽을 보면 오른손이 이쪽에 있다.
        assert_eq!(look(4), [BLUE, RED, BLUE, BLUE, GREEN, NONE]);
    }

    #[test]
    fn tc_m11_01_a_moved_part_lands_where_asked_and_says_when_it_is_cut() {
        let body = sheet(&[], 1, RED, (2, 2));
        let hat = sheet(&[], 1, BLUE, (0, 0));
        let map = fit(&body, &hat, 0).unwrap();
        let moved = layer(PartSlot::Hat, 2, 1);
        let made = stack(&body, &[(&moved, &hat, map.clone())]);
        assert_eq!(*made[0].get_pixel(2, 1), BLUE);
        assert_eq!(*made[0].get_pixel(3, 2), BLUE);
        assert_eq!(*made[0].get_pixel(3, 3), RED);
        assert_eq!(*made[0].get_pixel(0, 0), NONE);
        assert!(!cut(&moved, &hat, &map));
        assert!(cut(&layer(PartSlot::Hat, -1, 0), &hat, &map));
        assert!(cut(&layer(PartSlot::Hat, 0, 5), &hat, &map));
        assert!(!cut(&layer(PartSlot::Hat, 4, 4), &hat, &map));
    }

    #[test]
    fn tc_m11_02_everything_that_does_not_fit_is_listed() {
        let body = sheet(&["walk_S", "walk_E", "walk_N", "walk_W"], 2, RED, (2, 2));
        let of = |names: &[&str], each| fit(&body, &sheet(names, each, BLUE, (0, 0)), 3);
        let lacking = of(&["walk_S", "walk_E"], 2).unwrap_err();
        assert_eq!(lacking.layer, 3);
        assert_eq!(lacking.missing, ["walk_N", "walk_W"]);
        let uneven = of(&["walk_S", "walk_E", "walk_N", "walk_W"], 3).unwrap_err();
        assert!(uneven.missing.is_empty());
        assert!(uneven.message.contains("walk_S") && uneven.message.contains("walk_W"));
        assert!(of(&[], 1).unwrap_err().message.contains("한 장입니다"));
        assert!(of(&[], 5).unwrap_err().message.contains("5장"));
        let mut large = sheet(&["walk_S", "walk_E", "walk_N", "walk_W"], 2, BLUE, (0, 0));
        large.frames[7].image = RgbaImage::new(8, 6);
        let size = fit(&body, &large, 0).unwrap_err().message;
        assert!(size.contains("6×6") && size.contains("8×6"), "{size}");
        // 이름이 없는 프레임이 있으면 짐작하지 않는다.
        let mut loose = body.clone();
        loose.tags.pop();
        assert!(fit(&loose, &body, 0).is_err());
    }

    #[test]
    fn parts_are_matched_by_name_and_then_by_direction() {
        let body = sheet(&["walk_S", "walk_N"], 2, RED, (2, 2));
        let of = |body: &Sheet, names: &[&str]| fit(body, &sheet(names, 2, BLUE, (0, 0)), 0);
        // 차례가 달라도, 몸에 없는 것이 더 있어도 맞춘다.
        assert_eq!(
            of(&body, &["run_S", "Walk_N", "walk_S"]).unwrap(),
            [4, 5, 2, 3]
        );
        // 동작이 하나면 이름이 달라도 방향으로 맞춘다.
        assert_eq!(of(&body, &["머리_N", "머리_S"]).unwrap(), [2, 3, 0, 1]);
        assert_eq!(of(&body, &["N", "S"]).unwrap(), [2, 3, 0, 1]);
        // 동작이 여럿이면 짐작하지 않는다.
        let two = sheet(&["walk_S", "run_S"], 2, RED, (2, 2));
        assert_eq!(
            of(&two, &["머리_S"]).unwrap_err().missing,
            ["walk_S", "run_S"]
        );
        // 이름이 없어도 장수가 같으면 차례대로 맞춘다.
        assert_eq!(
            fit(&body, &sheet(&[], 4, BLUE, (0, 0)), 0).unwrap(),
            [0, 1, 2, 3]
        );
    }
}
