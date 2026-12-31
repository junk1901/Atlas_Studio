//! 게임 엔진마다 다르게 쓰는 그림의 공통 내용. 파일은 `godot`과 `unity`가 만든다.

use std::collections::HashSet;

use studio_core::{BlendMode, NineSlice, SheetFrame, SheetMeta, SheetTag, TagDirection};

use crate::tiles::Tileset;

/// 이보다 작은 그림은 도트로 보고, 키워도 흐려지지 않게 한다. 화면의 미리보기와 같은 값이다.
pub const PIXEL_ART: u32 = 256;

/// 게임에서 하나로 쓸 그림.
pub struct Sprite<'a> {
    /// 엔진에서 보이는 이름.
    pub name: &'a str,
    /// 만드는 파일과 같은 폴더에 있는 그림 파일의 이름.
    pub image: &'a str,
    /// 가장 큰 프레임의 긴 쪽.
    pub side: u32,
    /// 여러 장이면 프레임이 놓인 자리.
    pub sheet: Option<&'a SheetMeta>,
    /// 프레임 안의 기준점. 물체의 원점이 된다. 없으면 그림의 가운데다.
    pub anchor: Option<(u32, u32)>,
    /// 끝나면 처음부터 되풀이한다.
    pub looped: bool,
    /// 타일셋이면 칸이 놓인 규칙. 그때 `sheet`는 움직임이 아니라 타일이다.
    pub tiles: Option<&'a Tileset>,
    /// 늘려 쓰는 그림이면 그대로 둘 테두리.
    pub nine: Option<NineSlice>,
    /// 원래 크기의 몇 배로 키운 그림인지.
    pub scale: u32,
}

impl Sprite<'_> {
    /// 뒤의 색에 더해 빛나게 겹치는 이펙트.
    pub(crate) fn glows(&self) -> bool {
        let effect = self.sheet.and_then(|s| s.effect);
        effect.is_some_and(|e| e.blend == BlendMode::Add)
    }
}

/// 엔진이 이름에 쓰지 못하는 글자를 바꾼다.
pub(crate) fn clean(name: &str, banned: &[char], empty: &str) -> String {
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

/// 이름이 겹치지 않는 동작들. `banned`는 엔진이 동작 이름에 쓰지 못하는 글자다. 구간이 없으면 전체가 동작 하나다.
pub(crate) fn animations(meta: &SheetMeta, banned: &[char]) -> Vec<(String, Vec<u32>)> {
    if meta.tags.is_empty() {
        let last = meta.frames.len() as u32 - 1;
        return vec![("default".into(), order(0, last, TagDirection::Forward))];
    }
    let mut taken = HashSet::new();
    let one = |tag: &SheetTag| {
        let base = clean(&tag.name, banned, "default");
        let numbered = (2..).map(|n| format!("{base}_{n}"));
        let mut names = std::iter::once(base.clone()).chain(numbered);
        let name = names.find(|n| taken.insert(n.clone())).unwrap_or_default();
        (name, order(tag.from, tag.to, tag.direction))
    };
    meta.tags.iter().map(one).collect()
}

/// 프레임을 보여 줄 시간. 적혀 있지 않으면 0.1초다.
pub(crate) fn shown_ms(f: &SheetFrame) -> u32 {
    if f.duration_ms == 0 {
        100
    } else {
        f.duration_ms
    }
}

#[cfg(test)]
mod tests {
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
}
