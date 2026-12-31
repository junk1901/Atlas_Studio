//! 스프라이트 시트에서 프레임이 놓인 자리.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{AppError, BlendMode, Direction, ErrorCode, Result, TagDirection};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// 비어 있지 않고 `w`×`h` 안에 들어간다.
    pub fn fits(&self, w: u32, h: u32) -> bool {
        let inside = |start: u32, len: u32, max: u32| {
            len > 0 && start.checked_add(len).is_some_and(|end| end <= max)
        };
        inside(self.x, self.w, w) && inside(self.y, self.h, h)
    }
}

/// 시트 이미지와 함께 저장하는 정보.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SheetMeta {
    pub schema_version: u32,
    /// 재생 순서대로다.
    pub frames: Vec<SheetFrame>,
    pub tags: Vec<SheetTag>,
    /// 이펙트로 쓸 시트에만 있다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub effect: Option<EffectMeta>,
}

/// 게임에서 이펙트를 보여 주는 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct EffectMeta {
    pub blend: BlendMode,
    /// 끝나면 처음부터 되풀이한다.
    pub looped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SheetFrame {
    pub name: String,
    /// 시트 안의 자리.
    pub rect: Rect,
    /// 원래 프레임 안에서 잘라 낸 자리. 크기는 `rect`와 같다.
    pub source: Rect,
    /// 원래 프레임의 크기.
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
}

/// 이어서 재생할 프레임 구간. 양 끝을 포함한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SheetTag {
    pub name: String,
    pub from: u32,
    pub to: u32,
    /// 이 항목이 생기기 전에 저장한 시트에는 없다.
    #[serde(default)]
    pub direction: TagDirection,
}

impl SheetTag {
    /// `걷기_NE`처럼 방향으로 끝나는 이름을 동작과 방향으로 나눈다. 방향만 적혀 있으면 동작은 비어 있다.
    pub fn facing(&self) -> Option<(&str, Direction)> {
        let (action, end) = self.name.rsplit_once('_').unwrap_or(("", &self.name));
        Some((action, end.parse().ok()?))
    }
}

impl SheetMeta {
    /// 모든 자리가 `w`×`h` 시트 안에 있는지 확인한다.
    pub fn validate(&self, w: u32, h: u32) -> Result<()> {
        let bad = |detail: String| Err(AppError::new(ErrorCode::InvalidInput).with_detail(detail));
        if self.schema_version != 1 {
            return bad(format!(
                "시트 형식 {}은 읽을 수 없습니다",
                self.schema_version
            ));
        }
        if self.frames.is_empty() {
            return bad("시트에 프레임이 없습니다".into());
        }
        for f in &self.frames {
            let same = (f.rect.w, f.rect.h) == (f.source.w, f.source.h);
            if !same || !f.rect.fits(w, h) || !f.source.fits(f.width, f.height) {
                return bad(format!("{}: 자리 정보가 맞지 않습니다", f.name));
            }
        }
        let last = self.frames.len() as u32 - 1;
        match self.tags.iter().find(|t| t.from > t.to || t.to > last) {
            Some(t) => bad(format!("{}: 없는 프레임을 가리킵니다", t.name)),
            None => Ok(()),
        }
    }
}
