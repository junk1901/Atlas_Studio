//! 타일셋. 같은 크기의 칸으로 나눈 시트이고, 칸은 왼쪽 위부터 오른쪽으로 0번에서 센다. Godot, Tiled, LDtk가 모두 같은
//! 차례로 센다.
//!
//! 맵 편집기의 파일은 Tiled 1.12와 LDtk 1.5.3이 읽는 그대로 만든다. 그림은 같은 폴더에서 찾는다.

use std::fmt::Write;

use image::RgbaImage;
use serde_json::json;
use sha2::{Digest, Sha256};
use studio_core::{Finding, Rect, Severity, SheetMeta, SheetSplit};

use crate::engine::Sprite;

/// 타일이 놓인 규칙.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
    pub tile: (u32, u32),
    /// 왼쪽과 위의 여백.
    pub margin: u32,
    pub spacing: u32,
}

/// 타일셋과, 칸마다 그림이 있는지.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tileset {
    pub grid: Grid,
    pub filled: Vec<bool>,
}

impl Grid {
    /// `(칸, 줄)`의 자리.
    fn at(&self, column: u32, row: u32) -> (u32, u32) {
        let step = |i: u32, side: u32| self.margin + i * (side + self.spacing);
        (step(column, self.tile.0), step(row, self.tile.1))
    }
}

/// 시트의 프레임이 놓인 규칙. 크기가 다르거나 고르게 놓이지 않았으면 타일셋이 아니다. 마지막 줄은 덜 차도 된다.
pub fn grid(meta: &SheetMeta) -> Option<Grid> {
    let frames = &meta.frames;
    let first = frames.first()?;
    let (r, tile) = (first.rect, (first.width, first.height));
    let columns = frames.iter().take_while(|f| f.rect.y == r.y).count();
    let gap = match (frames.get(1), frames.get(columns)) {
        (Some(f), _) if columns > 1 => f.rect.x.checked_sub(r.x + r.w)?,
        (_, Some(f)) => f.rect.y.checked_sub(r.y + r.h)?,
        _ => 0,
    };
    let grid = Grid {
        columns: columns as u32,
        rows: frames.len().div_ceil(columns) as u32,
        tile,
        margin: r.x,
        spacing: gap,
    };
    let fits = |(i, f): (usize, &studio_core::SheetFrame)| {
        let i = i as u32;
        let own = (f.width, f.height) == tile && (f.rect.w, f.rect.h) == tile;
        own && (f.rect.x, f.rect.y) == grid.at(i % grid.columns, i / grid.columns)
    };
    frames.iter().enumerate().all(fits).then_some(grid)
}

fn visible(im: &RgbaImage, r: Rect) -> bool {
    let mut at = (r.y..r.y + r.h).flat_map(|y| (r.x..r.x + r.w).map(move |x| (x, y)));
    at.any(|(x, y)| im.get_pixel(x, y).0[3] > 0)
}

/// 타일셋이면 칸마다 그림이 있는지까지 본다. `meta`는 `image`의 것이어야 한다.
pub fn read(image: &RgbaImage, meta: &SheetMeta) -> Option<Tileset> {
    let grid = grid(meta)?;
    let filled = meta.frames.iter().map(|f| visible(image, f.rect));
    let filled = filled.collect();
    Some(Tileset { grid, filled })
}

/// 타일로 나누었을 때 잘못 잡은 칸을 알아볼 수 있는 것들을 찾는다.
pub fn check(image: &RgbaImage, meta: &SheetMeta, split: &SheetSplit) -> Vec<Finding> {
    let mut found = vec![];
    let Some(set) = read(image, meta) else {
        return found;
    };
    let mut add = |rule: &str, severity, message: String, evidence| {
        found.push(Finding {
            rule_id: rule.into(),
            rule_version: 1,
            severity,
            message,
            evidence,
        });
    };
    let (w, h) = image.dimensions();
    let grid = set.grid;
    // 끝에 남은 것이 여백이나 간격만큼이면 일부러 비운 자리다.
    let rest = |side: u32, end: u32| match side - end {
        n if n <= split.margin.max(split.spacing) => 0,
        n => n - split.margin,
    };
    let (x, y) = grid.at(grid.columns - 1, grid.rows - 1);
    let (right, bottom) = (rest(w, x + grid.tile.0), rest(h, y + grid.tile.1));
    if right > 0 || bottom > 0 {
        add(
            "tile.cut",
            Severity::Warn,
            format!("타일 한 칸이 안 되는 곳을 뺐습니다: 오른쪽 {right}픽셀, 아래 {bottom}픽셀"),
            json!({ "right": right, "bottom": bottom }),
        );
    }
    let inside = |v: u32, side: u32, count: u32| {
        v.checked_sub(grid.margin)
            .map(|v| (v / (side + grid.spacing), v % (side + grid.spacing)))
            .is_some_and(|(i, at)| i >= count || at < side)
    };
    let end = (x + grid.tile.0, y + grid.tile.1);
    let mut gaps = image.enumerate_pixels().filter(|(x, y, p)| {
        let here = inside(*x, grid.tile.0, grid.columns) && inside(*y, grid.tile.1, grid.rows);
        p.0[3] > 0 && !here && *x < end.0 && *y < end.1
    });
    // 색을 늘려 둔 타일셋은 간격에도 그림이 있다. 그래서 막지 않고 알리기만 한다.
    if let Some((x, y, _)) = gaps.next() {
        add(
            "tile.gap",
            Severity::Warn,
            "여백이나 간격에 그림이 있습니다. 타일 크기와 간격이 맞는지 보세요".into(),
            json!({ "first": [x, y] }),
        );
    }
    let empty = set.filled.iter().filter(|f| !**f).count();
    if empty > 0 {
        add(
            "tile.empty",
            Severity::Info,
            format!("빈 칸 {empty}개는 타일로 쓰지 않습니다"),
            json!({ "count": empty }),
        );
    }
    found
}

/// XML의 속성에 넣을 글자.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Tiled의 타일셋 파일(`.tsx`).
pub fn tsx(sprite: &Sprite<'_>, grid: &Grid, (w, h): (u32, u32)) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    // String에 쓰는 것은 실패하지 않는다.
    let _ = write!(
        out,
        "<tileset version=\"1.10\" name=\"{}\" tilewidth=\"{}\" tileheight=\"{}\" spacing=\"{}\" margin=\"{}\" tilecount=\"{}\" columns=\"{}\">
 <image source=\"{}\" width=\"{w}\" height=\"{h}\"/>
</tileset>
",
        escaped(sprite.name),
        grid.tile.0,
        grid.tile.1,
        grid.spacing,
        grid.margin,
        grid.columns * grid.rows,
        grid.columns,
        escaped(sprite.image),
    );
    out
}

/// LDtk는 정사각형 타일만 쓴다.
pub const fn ldtk_can(grid: &Grid) -> bool {
    grid.tile.0 == grid.tile.1
}

/// LDtk의 프로젝트 파일(`.ldtk`). LDtk에는 타일셋만 담는 파일이 없어, 타일셋과 타일을 그릴 층과 빈 레벨 하나를 넣는다.
pub fn ldtk(sprite: &Sprite<'_>, grid: &Grid, (w, h): (u32, u32), seed: &str) -> String {
    let id = |what: &str| {
        let hash = Sha256::digest(format!("{seed}{what}"));
        let hex: String = hash[..16].iter().map(|b| format!("{b:02x}")).collect();
        let parts = [
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..],
        ];
        parts.join("-")
    };
    let side = grid.tile.0;
    let (wide, high) = (side * 32, side * 18);
    let level = json!({
        "identifier": "Level_0", "iid": id("level"), "uid": 3, "worldX": 0, "worldY": 0, "worldDepth": 0,
        "pxWid": wide, "pxHei": high, "__bgColor": "#696A79", "bgColor": null, "useAutoIdentifier": true,
        "bgRelPath": null, "bgPos": null, "bgPivotX": 0.5, "bgPivotY": 0.5, "__smartColor": "#ADADB5",
        "__bgPos": null, "externalRelPath": null, "fieldInstances": [], "layerInstances": [], "__neighbours": [],
    });
    let layer = json!({
        "__type": "Tiles", "identifier": "Tiles", "type": "Tiles", "uid": 2, "doc": null, "uiColor": null,
        "gridSize": side, "guideGridWid": 0, "guideGridHei": 0, "displayOpacity": 1, "inactiveOpacity": 0.6,
        "hideInList": false, "hideFieldsWhenInactive": true, "canSelectWhenInactive": true,
        "renderInWorldView": true, "pxOffsetX": 0, "pxOffsetY": 0, "parallaxFactorX": 0, "parallaxFactorY": 0,
        "parallaxScaling": true, "requiredTags": [], "excludedTags": [], "autoTilesKilledByOtherLayerUid": null,
        "uiFilterTags": [], "useAsyncRender": false, "intGridValues": [], "intGridValuesGroups": [],
        "autoRuleGroups": [], "autoSourceLayerDefUid": null, "tilesetDefUid": 1, "tilePivotX": 0, "tilePivotY": 0,
        "biomeFieldUid": null,
    });
    // LDtk가 세는 방식이다. 끝에 남은 자리도 한 칸으로 친다.
    let cells = |side_px: u32| {
        side_px
            .saturating_sub(grid.margin * 2)
            .div_ceil(side + grid.spacing)
    };
    let tileset = json!({
        "__cWid": cells(w), "__cHei": cells(h), "identifier": "Tileset", "uid": 1, "relPath": sprite.image,
        "embedAtlas": null, "pxWid": w, "pxHei": h, "tileGridSize": side, "spacing": grid.spacing,
        "padding": grid.margin, "tags": [], "tagsSourceEnumUid": null, "enumTags": [], "customData": [],
        "savedSelections": [], "cachedPixelData": null,
    });
    let project = json!({
        "iid": id("project"), "jsonVersion": "1.5.3", "appBuildId": 473_702, "nextUid": 4,
        "identifierStyle": "Capitalize", "toc": [], "worldLayout": "Free", "worldGridWidth": wide,
        "worldGridHeight": high, "defaultLevelWidth": wide, "defaultLevelHeight": high, "defaultPivotX": 0,
        "defaultPivotY": 0, "defaultGridSize": side, "defaultEntityWidth": side, "defaultEntityHeight": side,
        "bgColor": "#40465B", "defaultLevelBgColor": "#696A79", "minifyJson": false, "externalLevels": false,
        "exportTiled": false, "simplifiedExport": false, "imageExportMode": "None", "exportLevelBg": true,
        "pngFilePattern": null, "backupOnSave": false, "backupLimit": 10, "backupRelPath": null,
        "levelNamePattern": "Level_%idx", "tutorialDesc": null, "customCommands": [], "flags": [],
        "defs": {
            "layers": [layer], "entities": [], "tilesets": [tileset], "enums": [], "externalEnums": [],
            "levelFields": [],
        },
        "levels": [level], "worlds": [], "dummyWorldIid": id("world"),
    });
    format!("{project:#}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas;
    use image::Rgba;

    /// 여백 1, 간격 2인 16×16 타일 4×3칸. 마지막 칸은 비었다. 오른쪽에 5픽셀이 남는다.
    fn town() -> (RgbaImage, SheetSplit) {
        let split = SheetSplit {
            width: 16,
            height: 16,
            margin: 1,
            spacing: 2,
            duration_ms: 0,
            rows: vec![],
            tiles: true,
        };
        let (w, h) = (1 + 4 * 18 - 2 + 1 + 5, 1 + 3 * 18 - 2 + 1);
        let im = RgbaImage::from_fn(w, h, |x, y| {
            let cell = |v: u32| v.checked_sub(1).map(|v| (v / 18, v % 18));
            match (cell(x), cell(y)) {
                (Some((c, x)), Some((r, y))) if x < 16 && y < 16 && c < 4 && (c, r) != (3, 2) => {
                    Rgba([(c * 60) as u8, (r * 80) as u8, (x * y) as u8, 255])
                }
                _ => Rgba([0; 4]),
            }
        });
        (im, split)
    }

    fn sprite<'a>(name: &'a str, image: &'a str, set: &'a Tileset) -> Sprite<'a> {
        Sprite {
            name,
            image,
            side: 16,
            sheet: None,
            anchor: None,
            looped: true,
            tiles: Some(set),
            nine: None,
            scale: 1,
        }
    }

    #[test]
    fn tc_m13_01_counts_tiles_and_tells_what_was_cut() {
        let (im, mut split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let set = read(&im, &meta).unwrap();
        let want = Grid {
            columns: 4,
            rows: 3,
            tile: (16, 16),
            margin: 1,
            spacing: 2,
        };
        assert_eq!(set.grid, want);
        assert_eq!(set.filled.iter().filter(|f| **f).count(), 11);
        let found = check(&im, &meta, &split);
        let rules: Vec<_> = found
            .iter()
            .map(|f| (f.rule_id.as_str(), f.evidence.to_string()))
            .collect();
        assert_eq!(
            rules,
            [
                ("tile.cut", r#"{"bottom":0,"right":5}"#.to_owned()),
                ("tile.empty", r#"{"count":1}"#.to_owned())
            ]
        );
        // 간격을 잘못 적으면 그림이 간격에 걸린다.
        (split.margin, split.spacing) = (0, 1);
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let found = check(&im, &meta, &split);
        assert!(found.iter().any(|f| f.rule_id == "tile.gap"), "{found:?}");
        // 타일이 한 칸도 안 나오면 나눌 수 없다.
        split.width = 200;
        assert!(atlas::split(im.dimensions(), &split).is_err());
    }

    #[test]
    fn tc_m13_01_only_even_cells_are_a_tileset() {
        let (im, split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        // 마지막 줄은 덜 차도 되고, 줄이 하나거나 칸이 하나여도 된다.
        for keep in [11, 9, 4, 1] {
            let mut some = meta.clone();
            some.frames.truncate(keep);
            assert!(grid(&some).is_some(), "{keep}칸");
        }
        let mut tall = meta.clone();
        tall.frames.retain(|f| f.rect.x == 1);
        let tall = grid(&tall).unwrap();
        assert_eq!((tall.columns, tall.rows, tall.spacing), (1, 3, 2));
        let mut uneven = meta.clone();
        uneven.frames[5].rect.x += 1;
        assert_eq!(grid(&uneven), None);
        let mut other = meta;
        other.frames[5].width += 1;
        assert_eq!(grid(&other), None);
    }

    /// 진짜 Tiled로 다시 읽고 그려 보는 시험은 `workflow::tiles`에 있다.
    #[test]
    fn tc_m13_03_tsx_reads_back_the_same() {
        let (im, split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let set = read(&im, &meta).unwrap();
        let name = "마을 <1> & \"밤\"";
        let text = tsx(&sprite(name, "밤&낮.png", &set), &set.grid, im.dimensions());
        let doc = resvg::usvg::roxmltree::Document::parse(&text).unwrap();
        let root = doc.root_element();
        let all = |keys: &str| -> Vec<_> {
            keys.split(' ')
                .map(|k| root.attribute(k).unwrap())
                .collect()
        };
        assert_eq!(root.attribute("name"), Some(name));
        assert_eq!(
            all("tilewidth tileheight margin spacing tilecount columns"),
            ["16", "16", "1", "2", "12", "4"]
        );
        let info = crate::tilemap::read("tsx", text.as_bytes()).unwrap();
        assert_eq!(info.tilesets[0].file.as_deref(), Some("밤&낮.png"));
        assert_eq!(info.unknown, Vec::<String>::new());
    }

    #[test]
    fn tc_m13_03_ldtk_has_the_tileset_a_layer_and_a_level() {
        let (im, split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let set = read(&im, &meta).unwrap();
        let sprite = sprite("마을", "마을.png", &set);
        let text = ldtk(&sprite, &set.grid, im.dimensions(), "씨앗");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let t = &v["defs"]["tilesets"][0];
        assert_eq!(
            (
                &t["relPath"],
                &t["tileGridSize"],
                &t["padding"],
                &t["spacing"]
            ),
            (&json!("마을.png"), &json!(16), &json!(1), &json!(2))
        );
        assert_eq!(v["defs"]["layers"][0]["tilesetDefUid"], t["uid"]);
        assert_eq!(v["levels"].as_array().unwrap().len(), 1);
        let iid = v["iid"].as_str().unwrap();
        assert_eq!((iid.len(), iid.matches('-').count()), (36, 4));
        assert_eq!(text, ldtk(&sprite, &set.grid, im.dimensions(), "씨앗"));
        assert_ne!(text, ldtk(&sprite, &set.grid, im.dimensions(), "다른 것"));
    }

    #[test]
    fn tc_m23_04_godot_gets_a_tileset_without_empty_cells() {
        let (im, split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let set = read(&im, &meta).unwrap();
        let text = crate::godot::tileset(&sprite("마을", "마을.png", &set), &set);
        for want in [
            "path=\"마을.png\"",
            "margins = Vector2i(1, 1)",
            "separation = Vector2i(2, 2)",
            "texture_region_size = Vector2i(16, 16)",
            "\n0:0/0 = 0\n",
            "\n2:2/0 = 0\n",
            "tile_size = Vector2i(16, 16)",
        ] {
            assert!(text.contains(want), "{want}\n{text}");
        }
        assert!(!text.contains("3:2/0"), "빈 칸은 뺀다");
        let scene = crate::godot::tile_layer(&sprite("마을", "마을.png", &set), "마을.tres");
        assert!(scene.contains("type=\"TileMapLayer\""), "{scene}");
        assert!(scene.contains("path=\"마을.tres\"") && scene.contains("texture_filter = 1"));
    }

    #[test]
    fn tc_m23_05_unity_tiles_are_one_cell_wide() {
        let (im, split) = town();
        let meta = atlas::split(im.dimensions(), &split).unwrap();
        let set = read(&im, &meta).unwrap();
        let own = Sprite {
            sheet: Some(&meta),
            ..sprite("마을", "마을.png", &set)
        };
        let text = crate::unity::file(crate::unity::PICTURE, &own, im.dimensions(), "씨앗");
        assert!(text.contains("spritePixelsToUnits: 16\n"), "{text}");
        assert_eq!(text.matches("      rect:\n").count(), 11, "빈 칸은 뺀다");
        assert_eq!(text.matches("pivot: {x: 0.5, y: 0.5}").count(), 11);
    }
}
