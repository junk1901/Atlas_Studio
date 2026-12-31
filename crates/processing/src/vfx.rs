//! 이펙트 그림에서 반투명한 곳의 색을 바로잡는다.

use image::{Rgba, RgbaImage};

/// 색에 투명도를 미리 곱해 둔 그림이라면 되돌린 것. 어느 방식인지 그림만 보고 알 수 있거나, 어느 쪽이든 결과가
/// 같으면 없다. 있으면 사람에게 물어야 한다.
pub fn doubtful(im: &RgbaImage) -> Option<RgbaImage> {
    // 미리 곱해 둔 색은 투명도보다 밝을 수 없다.
    let plain = |p: &Rgba<u8>| p.0[..3].iter().any(|c| *c > p.0[3]);
    if im.pixels().any(plain) {
        return None;
    }
    let mut fixed = im.clone();
    fixed.pixels_mut().for_each(|p| p.0 = unmultiplied(p.0));
    (fixed != *im).then_some(fixed)
}

fn unmultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let one = |c: u8| match u32::from(a) {
        0 => 0,
        a => ((u32::from(c) * 255 + a / 2) / a).min(255) as u8,
    };
    [one(r), one(g), one(b), a]
}

/// 투명한 곳 없이 검은 바탕에 그린 그림인가. 이런 이펙트는 더해서 겹치면 바탕이 사라진다.
pub fn on_black(im: &RgbaImage) -> bool {
    let (w, h) = (im.width() - 1, im.height() - 1);
    let corners = [(0, 0), (w, 0), (0, h), (w, h)];
    let dark = |(x, y)| im.get_pixel(x, y).0[..3].iter().all(|c| *c < 16);
    corners.into_iter().all(dark) && im.pixels().all(|p| p.0[3] == 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 색에 투명도를 곱해 두는 방식의 정의.
    fn multiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
        let one = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
        [one(r), one(g), one(b), a]
    }

    /// 반투명 그라데이션에서 나올 수 있는 모든 색과 투명도를 다 해 본다.
    #[test]
    fn tc_m15_01_changing_the_alpha_and_back_moves_a_channel_by_one_at_most() {
        for a in 0..=255_u8 {
            for c in 0..=255_u8 {
                let there = multiplied([c, 0, 255, a]);
                let again = multiplied(unmultiplied(there));
                for i in 0..4 {
                    let off = there[i].abs_diff(again[i]);
                    assert!(off <= 1, "곱한 색 {there:?} → {again:?}");
                }
                // 투명할수록 곱한 값에 색이 적게 남는다. 화면에 보이는 색으로 견준다.
                let back = unmultiplied(there);
                let seen = |c: u8| f64::from(c) * f64::from(a) / 255.0;
                assert!((seen(back[0]) - seen(c)).abs() <= 1.0, "{c}, 투명도 {a}");
            }
        }
    }

    fn picture(all: &[[u8; 4]]) -> RgbaImage {
        RgbaImage::from_fn(all.len() as u32, 1, |x, _| Rgba(all[x as usize]))
    }

    #[test]
    fn tc_m15_01_it_asks_only_when_the_picture_cannot_tell() {
        let fire = [255, 120, 0];
        let faded = [255, 128, 0].map(|a| [fire[0], fire[1], fire[2], a]);
        assert_eq!(doubtful(&picture(&faded)), None, "투명도보다 밝은 색");

        let dim = faded.map(multiplied);
        let fixed = doubtful(&picture(&dim)).unwrap();
        assert_eq!(fixed.get_pixel(1, 0).0, [255, 120, 0, 128]);
        assert_eq!(fixed.get_pixel(2, 0).0, [0; 4]);

        for same in [
            &[[9, 9, 9, 255], [0; 4]][..],
            // 검은 그림자는 곱해도 검다.
            &[[0, 0, 0, 90], [0; 4]],
        ] {
            assert_eq!(doubtful(&picture(same)), None, "{same:?}");
        }
    }

    #[test]
    fn a_picture_on_black_is_found() {
        let of = |edge, middle| {
            on_black(&RgbaImage::from_fn(5, 5, |x, y| {
                Rgba(if (x, y) == (2, 2) { middle } else { edge })
            }))
        };
        let (black, fire) = ([3, 0, 8, 255], [255, 120, 0, 255]);
        assert!(of(black, fire));
        assert!(!of(fire, black));
        assert!(!of([0; 4], fire));
    }
}
