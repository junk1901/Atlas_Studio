//! 늘려 쓰는 버튼과 창의 테두리(9-slice). 네 모서리는 그대로 두고 가운데만 늘린다.

use image::{Rgba, RgbaImage};
use studio_core::{AppError, ErrorCode, NineSlice, Result};

/// 늘어나는 가운데가 한 픽셀이라도 있어야 한다.
pub fn check((w, h): (u32, u32), s: &NineSlice) -> Result<()> {
    let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
    let fits = |a: u32, b: u32, size: u32| u64::from(a) + u64::from(b) < u64::from(size);
    if !fits(s.left, s.right, w) || !fits(s.top, s.bottom, h) {
        return bad("늘어나는 가운데가 없습니다. 테두리를 줄여 주세요");
    }
    if [s.left, s.right, s.top, s.bottom] == [0; 4] {
        return bad("테두리를 한 곳은 정해 주세요");
    }
    Ok(())
}

/// 테두리를 짐작한다. 늘려도 달라지지 않는, 같은 줄이 가장 길게 이어지는 곳을 가운데로 본다.
pub fn guess(im: &RgbaImage) -> NineSlice {
    let (w, h) = im.dimensions();
    let column = |x| (0..h).map(move |y| im.get_pixel(x, y));
    let row = |y| (0..w).map(move |x| im.get_pixel(x, y));
    let (left, right) = plain(w, |a, b| column(a).eq(column(b)), |x| column(x).all(clear));
    let (top, bottom) = plain(h, |a, b| row(a).eq(row(b)), |y| row(y).all(clear));
    NineSlice {
        left,
        top,
        right,
        bottom,
    }
}

fn clear(p: &Rgba<u8>) -> bool {
    p.0[3] == 0
}

/// 같은 줄이 가장 길게 이어지는 곳의 앞과 뒤에 남는 길이. 그런 곳이 없으면 삼등분한다.
fn plain(size: u32, same: impl Fn(u32, u32) -> bool, empty: impl Fn(u32) -> bool) -> (u32, u32) {
    let (mut best, mut from) = (0..0, 0);
    for at in 1..=size {
        if at < size && same(at - 1, at) {
            continue;
        }
        // 그림 둘레의 빈 곳도 같은 줄이 이어지지만 가운데는 아니다.
        if at - from > best.end - best.start && !empty(from) {
            best = from..at;
        }
        from = at;
    }
    match best.end - best.start {
        0 | 1 => (size / 3, size / 3),
        _ => (best.start, size - best.end),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn slice(left: u32, top: u32, right: u32, bottom: u32) -> NineSlice {
        NineSlice {
            left,
            top,
            right,
            bottom,
        }
    }

    /// 둘레에 빈 줄이 `gap`만큼 있고, 테두리가 왼쪽 3, 위 2, 오른쪽 5, 아래 4인 단추. 모서리는 칸마다 색이 다르다.
    fn button(gap: u32) -> RgbaImage {
        let edge = |v: u32, size: u32, a: u32, b: u32| match v {
            v if v < a => v + 1,
            v if v >= size - b => v + 100 - size,
            _ => 50,
        };
        RgbaImage::from_fn(24 + 2 * gap, 16 + 2 * gap, |x, y| {
            match (x.checked_sub(gap), y.checked_sub(gap)) {
                (Some(x), Some(y)) if x < 24 && y < 16 => {
                    Rgba([edge(x, 24, 3, 5) as u8, edge(y, 16, 2, 4) as u8, 9, 255])
                }
                _ => Rgba([0; 4]),
            }
        })
    }

    #[test]
    fn tc_m14_01_the_part_that_repeats_is_taken_as_the_middle() {
        assert_eq!(guess(&button(0)), slice(3, 2, 5, 4));
        // 둘레의 빈 곳이 가운데보다 길어도 속지 않는다.
        assert_eq!(guess(&button(20)), slice(23, 22, 25, 24));
        // 같은 줄이 없으면 삼등분한다.
        let noisy = RgbaImage::from_fn(30, 12, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        assert_eq!(guess(&noisy), slice(10, 4, 10, 4));
        // 어떤 크기든 저장할 수 있는 값이거나 테두리가 없다는 뜻이다.
        for (w, h) in [(1, 1), (2, 5), (3, 3)] {
            let g = guess(&RgbaImage::new(w, h));
            assert!(
                g == slice(0, 0, 0, 0) || check((w, h), &g).is_ok(),
                "{w}×{h}"
            );
        }
    }

    #[test]
    fn tc_m14_01_a_middle_must_remain() {
        assert!(check((24, 16), &slice(3, 2, 5, 4)).is_ok());
        assert!(check((24, 16), &slice(12, 0, 11, 0)).is_ok());
        for bad in [
            slice(12, 0, 12, 0),
            slice(0, 8, 0, 8),
            slice(u32::MAX, 0, 2, 0),
            slice(0, 0, 0, 0),
        ] {
            let e = check((24, 16), &bad).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput);
        }
    }
}
