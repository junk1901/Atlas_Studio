//! 한 장으로 구운 텍스처를 게임 엔진이 읽는 묶음으로 나눈다.

use std::io::Cursor;

#[cfg(test)]
use image::Rgb;
use image::{DynamicImage, GrayImage, ImageFormat, RgbImage, Rgba, RgbaImage};
use serde_json::Value;
use studio_core::{ExportEngine, Result};

use super::{
    bake::picture,
    fit::{broken, inside, parse},
};

/// 엔진에 따로 넣는 그림 한 장의 규격. 모델의 이름 뒤에 `suffix`를 붙여 부른다.
pub struct Map {
    pub suffix: &'static str,
    pub color_space: &'static str,
    /// 빨강, 초록, 파랑, 투명도에 담은 것.
    pub channels: &'static [&'static str],
    /// `sheets`의 몇째 그림으로 만드는지.
    from: usize,
    draw: fn(&RgbaImage) -> DynamicImage,
}

const COLOR: &[&str] = &["red", "green", "blue"];
const CLEAR: &[&str] = &["red", "green", "blue", "alpha"];

const fn map(
    suffix: &'static str,
    color_space: &'static str,
    channels: &'static [&'static str],
    from: usize,
    draw: fn(&RgbaImage) -> DynamicImage,
) -> Map {
    Map {
        suffix,
        color_space,
        channels,
        from,
        draw,
    }
}

/// Unity URP의 Lit 재질은 금속을 색에, 매끄러움을 투명도에 읽는다. 굴곡의 위쪽은 glTF와 같다.
const UNITY: [Map; 5] = [
    map("_BaseMap", "srgb", CLEAR, 0, |i| i.clone().into()),
    map(
        "_MetallicSmoothness",
        "linear",
        &["metallic", "metallic", "metallic", "smoothness"],
        1,
        smooth,
    ),
    map("_Occlusion", "linear", &["ao"], 1, |i| {
        let [ao, ..] = split(&rgb(i));
        ao.into()
    }),
    map("_Normal", "linear", &["x", "y_opengl", "z"], 2, |i| {
        rgb(i).into()
    }),
    map("_Emission", "srgb", COLOR, 3, |i| rgb(i).into()),
];
/// Unreal은 그늘, 거칠기, 금속을 한 장에 읽고, 굴곡의 위쪽이 glTF와 반대다.
const UNREAL: [Map; 4] = [
    map("_BaseColor", "srgb", CLEAR, 0, |i| i.clone().into()),
    map("_ORM", "linear", &["ao", "roughness", "metallic"], 1, |i| {
        rgb(i).into()
    }),
    map("_Normal", "linear", &["x", "y_directx", "z"], 2, |i| {
        let mut normal = rgb(i);
        flip_green(&mut normal);
        normal.into()
    }),
    map("_Emission", "srgb", COLOR, 3, |i| rgb(i).into()),
];

fn rgb(image: &RgbaImage) -> RgbImage {
    DynamicImage::ImageRgba8(image.clone()).to_rgb8()
}

fn smooth(orm: &RgbaImage) -> DynamicImage {
    let one = |x, y| {
        let [_, rough, metal, _] = orm.get_pixel(x, y).0;
        Rgba([metal, metal, metal, 255 - rough])
    };
    RgbaImage::from_fn(orm.width(), orm.height(), one).into()
}

/// glTF 규격대로 그늘, 거칠기, 금속을 빨강, 초록, 파랑에 담는다.
#[cfg(test)]
fn join([ao, rough, metal]: &[GrayImage; 3]) -> RgbImage {
    RgbImage::from_fn(ao.width(), ao.height(), |x, y| {
        Rgb([ao, rough, metal].map(|c| c.get_pixel(x, y).0[0]))
    })
}

fn split(orm: &RgbImage) -> [GrayImage; 3] {
    [0, 1, 2].map(|i| {
        let one = |x, y| image::Luma([orm.get_pixel(x, y).0[i]]);
        GrayImage::from_fn(orm.width(), orm.height(), one)
    })
}

/// 굴곡 그림의 위아래 방향을 OpenGL과 DirectX 사이에서 바꾼다.
fn flip_green(normal: &mut RgbImage) {
    normal.pixels_mut().for_each(|p| p.0[1] = 255 - p.0[1]);
}

/// 모든 재질이 함께 쓰는 텍스처 한 벌. 색, 그늘과 거칠기와 금속, 굴곡, 빛의 차례다.
fn sheets(json: &Value) -> Option<[Option<u64>; 4]> {
    let set = |m: &Value| {
        let pbr = &m["pbrMetallicRoughness"];
        // 재질이 색을 따로 곱하면 그림만으로는 같은 색이 나오지 않는다.
        let factors = ["baseColorFactor", "metallicFactor", "roughnessFactor"];
        let plain = factors.iter().all(|name| pbr[*name].is_null());
        let of = |v: &Value| v["index"].as_u64();
        let [orm, ao] = [&pbr["metallicRoughnessTexture"], &m["occlusionTexture"]].map(of);
        (plain && orm == ao).then(|| {
            [
                of(&pbr["baseColorTexture"]),
                orm,
                of(&m["normalTexture"]),
                of(&m["emissiveTexture"]),
            ]
        })
    };
    let all = json["materials"].as_array()?;
    let first = set(all.first()?)?;
    let same = all.iter().all(|m| set(m) == Some(first));
    (same && first[0].is_some() && first[1].is_some()).then_some(first)
}

/// 엔진에 따로 넣을 그림들. GLB를 그대로 읽는 엔진이거나, 텍스처를 한 벌로 굽지 않은 모델이면 없다.
pub fn maps(glb: &[u8], engine: ExportEngine) -> Result<Vec<&'static Map>> {
    let all: &[Map] = match engine {
        ExportEngine::Generic | ExportEngine::Godot => &[],
        ExportEngine::Unity => &UNITY,
        ExportEngine::Unreal => &UNREAL,
    };
    let own = sheets(&parse(glb)?.0).unwrap_or_default();
    Ok(all.iter().filter(|m| own[m.from].is_some()).collect())
}

impl Map {
    /// `maps`에 준 모델에서 그림을 PNG로 만든다.
    pub fn png(&self, glb: &[u8]) -> Result<Vec<u8>> {
        let (json, rest) = parse(glb)?;
        let at = sheets(&json).and_then(|own| own[self.from]);
        let data = inside(&json, rest);
        let (at, data) = at.zip(data).ok_or_else(broken)?;
        let mut png = Cursor::new(vec![]);
        let image = (self.draw)(&picture(&json, data, at)?);
        image.write_to(&mut png, ImageFormat::Png)?;
        Ok(png.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use studio_core::Cancel;

    use super::*;
    use crate::mesh::{texture, unwrap};

    fn noise(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            Rgb([x, y, x * 7 + y * 13].map(|v| (v * 37 % 256) as u8))
        })
    }

    #[test]
    fn tc_m08_01_channels_come_apart_and_back() {
        let orm = noise(64, 32);
        let apart = split(&orm);
        assert_eq!(join(&apart), orm);
        assert_eq!(apart[1].get_pixel(3, 5).0[0], orm.get_pixel(3, 5).0[1]);
    }

    #[test]
    fn tc_m08_02_turning_a_normal_map_twice_changes_nothing() {
        let first = noise(64, 32);
        let mut turned = first.clone();
        flip_green(&mut turned);
        assert_eq!(
            turned.get_pixel(3, 5).0[1],
            255 - first.get_pixel(3, 5).0[1]
        );
        assert_ne!(turned, first);
        flip_green(&mut turned);
        assert_eq!(turned, first);
    }

    /// 엔진마다 파일의 이름, 채널, 색 공간이 규격표와 같다.
    #[test]
    fn tc_m08_06_each_engine_gets_what_it_reads() {
        let file =
            |name: &str| std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap();
        let never = Cancel::default();
        let shirt = file("shirt.glb");
        let laid = unwrap(&shirt, &never).unwrap().0;
        let glb = texture(&laid, &shirt, 1024, &never).unwrap().0;
        let table = |engine| {
            let all = maps(&glb, engine).unwrap().into_iter();
            all.map(|m| format!("{} {} {}", m.suffix, m.color_space, m.channels.join(",")))
                .collect::<Vec<_>>()
        };
        assert!(table(ExportEngine::Generic).is_empty());
        assert_eq!(
            table(ExportEngine::Unity),
            [
                "_BaseMap srgb red,green,blue,alpha",
                "_MetallicSmoothness linear metallic,metallic,metallic,smoothness",
                "_Occlusion linear ao",
            ]
        );
        assert_eq!(
            table(ExportEngine::Unreal),
            [
                "_BaseColor srgb red,green,blue,alpha",
                "_ORM linear ao,roughness,metallic",
            ]
        );
        let open = |engine, at: usize| {
            let png = maps(&glb, engine).unwrap()[at].png(&glb).unwrap();
            image::load_from_memory(&png).unwrap()
        };
        let orm = open(ExportEngine::Unreal, 1).to_rgb8();
        let unity = open(ExportEngine::Unity, 1).to_rgba8();
        let ao = open(ExportEngine::Unity, 2).to_luma8();
        for (x, y) in [(10, 10), (300, 500), (1000, 20)] {
            let [shade, rough, metal] = orm.get_pixel(x, y).0;
            assert_eq!(unity.get_pixel(x, y).0, [metal, metal, metal, 255 - rough]);
            assert_eq!(ao.get_pixel(x, y).0, [shade]);
        }
        // 굽지 않은 모델에는 따로 줄 것이 없다.
        assert!(
            maps(&file("robot.glb"), ExportEngine::Unity)
                .unwrap()
                .is_empty()
        );
    }
}
