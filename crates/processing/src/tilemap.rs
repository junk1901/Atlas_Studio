//! Tiled(TMX, TSX)와 LDtk 파일을 읽어 무엇이 들었는지 요약한다. 원본은 고치지 않는다. 이 앱이 모르는 항목도 원본에
//! 그대로 남아 있으므로, 이름만 알려 준다.

use std::collections::BTreeSet;

use resvg::usvg::roxmltree::{Document, Node};
use serde_json::Value;
use studio_core::{AppError, ErrorCode, MapInfo, MapLayer, MapLayerKind, MapTileset, Result};

fn broken(why: impl ToString) -> AppError {
    AppError::new(ErrorCode::FileTruncated).with_detail(why)
}

/// 읽을 수 있는 맵 파일인지.
pub fn reads(ext: &str) -> bool {
    matches!(ext, "tmx" | "tsx" | "ldtk")
}

pub fn read(ext: &str, bytes: &[u8]) -> Result<MapInfo> {
    match ext {
        "tmx" | "tsx" => {
            let text = std::str::from_utf8(bytes).map_err(broken)?;
            let doc = Document::parse(text.trim_start_matches('\u{feff}')).map_err(broken)?;
            tiled(ext, &doc)
        }
        "ldtk" => ldtk(&serde_json::from_slice(bytes).map_err(broken)?),
        _ => Err(broken(format!("{ext}는 맵 파일이 아닙니다"))),
    }
}

/// Tiled 1.12의 문서에 있는 이름. 요소와, 그 요소의 속성이다. 지금은 쓰지 않는 옛 속성도 넣었다.
const TILED: &[(&str, &str)] = &[
    (
        "map",
        "version tiledversion class orientation renderorder compressionlevel width height tilewidth tileheight \
         skewx skewy hexsidelength staggeraxis staggerindex parallaxoriginx parallaxoriginy backgroundcolor \
         nextlayerid nextobjectid infinite",
    ),
    ("editorsettings", ""),
    ("chunksize", "width height"),
    ("export", "target format"),
    (
        "tileset",
        "firstgid source name class tilewidth tileheight spacing margin tilecount columns objectalignment \
         tilerendersize fillmode version tiledversion backgroundcolor",
    ),
    ("tileoffset", "x y"),
    ("grid", "orientation width height"),
    ("image", "format id source trans width height"),
    ("terraintypes", ""),
    ("terrain", "name tile"),
    ("transformations", "hflip vflip rotate preferuntransformed"),
    (
        "tile",
        "id type class terrain probability x y width height gid",
    ),
    ("animation", ""),
    ("frame", "tileid duration"),
    ("wangsets", ""),
    ("wangset", "name class type tile"),
    ("wangcolor", "name class color tile probability"),
    ("wangtile", "tileid wangid hflip vflip dflip"),
    (
        "layer",
        "id name class x y width height opacity visible tintcolor offsetx offsety parallaxx parallaxy mode locked",
    ),
    ("data", "encoding compression"),
    ("chunk", "x y width height"),
    (
        "objectgroup",
        "id name class color x y width height opacity visible tintcolor offsetx offsety parallaxx parallaxy \
         draworder mode locked",
    ),
    (
        "object",
        "id name type class x y width height rotation opacity gid visible template",
    ),
    ("ellipse", ""),
    ("capsule", ""),
    ("point", ""),
    ("polygon", "points"),
    ("polyline", "points"),
    (
        "text",
        "fontfamily pixelsize wrap color bold italic underline strikeout kerning halign valign",
    ),
    (
        "imagelayer",
        "id name class x y width height offsetx offsety parallaxx parallaxy opacity visible tintcolor repeatx \
         repeaty mode locked",
    ),
    (
        "group",
        "id name class offsetx offsety parallaxx parallaxy opacity visible tintcolor mode locked",
    ),
    ("properties", ""),
    ("property", "name type propertytype value"),
    ("item", "type propertytype value"),
];

fn tiled(ext: &str, doc: &Document<'_>) -> Result<MapInfo> {
    let root = doc.root_element();
    let want = if ext == "tmx" { "map" } else { "tileset" };
    if !root.has_tag_name(want) {
        return Err(broken(format!("<{want}>으로 시작하지 않습니다")));
    }
    let number = |n: Node<'_, '_>, key: &str| n.attribute(key).and_then(|v| v.parse::<u32>().ok());
    let pair = |n, a, b| Some((number(n, a)?, number(n, b)?));
    let named = |n: Node<'_, '_>| n.attribute("name").unwrap_or_default().to_owned();
    let (mut layers, mut properties, mut unknown) = (vec![], BTreeSet::new(), BTreeSet::new());
    for n in doc.descendants().filter(Node::is_element) {
        let tag = n.tag_name().name();
        let kind = match tag {
            "layer" => Some(MapLayerKind::Tiles),
            "objectgroup" if !n.ancestors().any(|a| a.has_tag_name("tileset")) => {
                Some(MapLayerKind::Objects)
            }
            "imagelayer" => Some(MapLayerKind::Image),
            _ => None,
        };
        layers.extend(kind.map(|kind| MapLayer {
            name: named(n),
            kind,
        }));
        if tag == "property" {
            properties.insert(named(n));
        }
        match TILED.iter().find(|(name, _)| *name == tag) {
            Some((_, known)) => {
                let new = n.attributes().map(|a| a.name());
                let new = new.filter(|a| !known.split_whitespace().any(|k| k == *a));
                unknown.extend(new.map(|a| format!("{tag}의 {a}")));
            }
            None => {
                unknown.insert(tag.to_owned());
            }
        }
    }
    let tilesets = doc.descendants().filter(|n| n.has_tag_name("tileset"));
    let tilesets = tilesets.map(|n| MapTileset {
        name: named(n),
        // 다른 파일에 있으면 그 파일을, 안에 있으면 그림을 가리킨다.
        file: n
            .attribute("source")
            .or_else(|| {
                let image = n.children().find(|c| c.has_tag_name("image"));
                image.and_then(|c| c.attribute("source"))
            })
            .map(str::to_owned),
        tile: pair(n, "tilewidth", "tileheight"),
        count: number(n, "tilecount"),
    });
    let map = ext == "tmx";
    let infinite = root.attribute("infinite") == Some("1");
    Ok(MapInfo {
        program: "Tiled".into(),
        version: ["tiledversion", "version"]
            .iter()
            .find_map(|k| root.attribute(*k))
            .map(str::to_owned),
        // 끝없는 맵의 크기는 뜻이 없다.
        size: (map && !infinite)
            .then(|| pair(root, "width", "height"))
            .flatten(),
        tile: pair(root, "tilewidth", "tileheight"),
        levels: vec![],
        layers,
        tilesets: tilesets.collect(),
        properties: properties.into_iter().collect(),
        unknown: unknown.into_iter().collect(),
    })
}

/// LDtk 1.5.3의 JSON 규격에 있는 이름.
const LDTK_ROOT: &str = "__header__ __FORCED_REFS appBuildId backupLimit backupOnSave backupRelPath bgColor \
    customCommands defaultEntityHeight defaultEntityWidth defaultGridSize defaultLevelBgColor defaultLevelHeight \
    defaultLevelWidth defaultPivotX defaultPivotY defs dummyWorldIid exportLevelBg exportPng exportTiled \
    externalLevels flags identifierStyle iid imageExportMode jsonVersion levelNamePattern levels minifyJson nextUid \
    pngFilePattern simplifiedExport toc tutorialDesc worldGridHeight worldGridWidth worldLayout worlds";
const LDTK_DEFS: &str = "entities enums externalEnums layers levelFields tilesets";
const LDTK_TILESET: &str = "__cHei __cWid cachedPixelData customData embedAtlas enumTags identifier padding pxHei \
    pxWid relPath savedSelections spacing tags tagsSourceEnumUid tileGridSize uid";
const LDTK_LAYER: &str = "__type autoRuleGroups autoSourceLayerDefUid autoTilesKilledByOtherLayerUid \
    autoTilesetDefUid biomeFieldUid canSelectWhenInactive displayOpacity doc excludedTags gridSize guideGridHei \
    guideGridWid hideFieldsWhenInactive hideInList identifier inactiveOpacity intGridValues intGridValuesGroups \
    parallaxFactorX parallaxFactorY parallaxScaling pxOffsetX pxOffsetY renderInWorldView requiredTags tilePivotX \
    tilePivotY tilesetDefUid type uiColor uiFilterTags uid useAsyncRender";
const LDTK_LEVEL: &str = "__bgColor __bgPos __neighbours __smartColor bgColor bgPivotX bgPivotY bgPos bgRelPath \
    externalRelPath fieldInstances identifier iid layerInstances pxHei pxWid uid useAutoIdentifier worldDepth worldX \
    worldY";

fn ldtk(root: &Value) -> Result<MapInfo> {
    let version = root["jsonVersion"].as_str();
    if version.is_none() || !root["defs"].is_object() {
        return Err(broken("LDtk 프로젝트가 아닙니다"));
    }
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let named = |v: &Value| v["identifier"].as_str().unwrap_or_default().to_owned();
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let defs = &root["defs"];
    let (tilesets, layers) = (list(&defs["tilesets"]), list(&defs["layers"]));
    // 세계가 여럿이면 레벨이 그 안에 있다.
    let mut levels = list(&root["levels"]);
    levels.extend(
        list(&root["worlds"])
            .iter()
            .flat_map(|w| list(&w["levels"])),
    );
    let mut unknown = BTreeSet::new();
    let mut look = |what: &str, v: &Value, known: &str| {
        let keys = v.as_object().into_iter().flat_map(|o| o.keys());
        let new = keys.filter(|k| !known.split_whitespace().any(|n| n == k.as_str()));
        unknown.extend(new.map(|k| format!("{what}의 {k}")));
    };
    look("프로젝트", root, LDTK_ROOT);
    look("정의", defs, LDTK_DEFS);
    tilesets
        .iter()
        .for_each(|v| look("타일셋", v, LDTK_TILESET));
    layers.iter().for_each(|v| look("층", v, LDTK_LAYER));
    levels.iter().for_each(|v| look("레벨", v, LDTK_LEVEL));
    let layers = layers.iter().map(|v| MapLayer {
        name: named(v),
        kind: match v["__type"].as_str().or(v["type"].as_str()) {
            Some("Entities") => MapLayerKind::Objects,
            _ => MapLayerKind::Tiles,
        },
    });
    let tilesets = tilesets.iter().map(|v| {
        let side = number(&v["tileGridSize"]);
        MapTileset {
            name: named(v),
            file: v["relPath"].as_str().map(str::to_owned),
            tile: side.map(|n| (n, n)),
            count: number(&v["__cWid"])
                .zip(number(&v["__cHei"]))
                .map(|(w, h)| w.saturating_mul(h)),
        }
    });
    let fields = list(&defs["levelFields"]);
    let entities = list(&defs["entities"]);
    let fields = fields
        .iter()
        .cloned()
        .chain(entities.iter().flat_map(|e| list(&e["fieldDefs"])));
    let properties: BTreeSet<_> = fields.map(|f| named(&f)).collect();
    Ok(MapInfo {
        program: "LDtk".into(),
        version: version.map(str::to_owned),
        size: None,
        tile: number(&root["defaultGridSize"]).map(|n| (n, n)),
        levels: levels.iter().map(named).collect(),
        layers: layers.collect(),
        tilesets: tilesets.collect(),
        properties: properties.into_iter().collect(),
        unknown: unknown.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tc_m13_02_reads_a_tiled_map_and_names_what_it_does_not_know() {
        let tmx = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.12.2" orientation="orthogonal" width="30" height="20" tilewidth="16" tileheight="16" infinite="0" weather="비">
 <properties><property name="배경음" value="town.ogg"/></properties>
 <tileset firstgid="1" source="town.tsx"/>
 <tileset firstgid="65" name="안쪽" tilewidth="16" tileheight="32" tilecount="8" columns="4"><image source="in.png" width="64" height="64"/>
  <tile id="0"><objectgroup draworder="index"><object id="1" x="0" y="0"/></objectgroup></tile></tileset>
 <layer id="1" name="바닥" width="30" height="20"><data encoding="csv">1,2</data></layer>
 <group name="위"><imagelayer name="하늘"/><objectgroup name="사람"/></group>
 <future kind="1"/>
</map>"#;
        let info = read("tmx", tmx.as_bytes()).unwrap();
        assert_eq!(info.version.as_deref(), Some("1.12.2"));
        assert_eq!((info.size, info.tile), (Some((30, 20)), Some((16, 16))));
        let layers: Vec<_> = info.layers.iter().map(|l| (&*l.name, l.kind)).collect();
        assert_eq!(
            layers,
            [
                ("바닥", MapLayerKind::Tiles),
                ("하늘", MapLayerKind::Image),
                ("사람", MapLayerKind::Objects)
            ]
        );
        let sets: Vec<_> = info
            .tilesets
            .iter()
            .map(|t| (&*t.name, t.file.as_deref(), t.tile, t.count))
            .collect();
        assert_eq!(
            sets,
            [
                ("", Some("town.tsx"), None, None),
                ("안쪽", Some("in.png"), Some((16, 32)), Some(8))
            ]
        );
        assert_eq!(info.properties, ["배경음"]);
        assert_eq!(info.unknown, ["future", "map의 weather"]);
        let endless = tmx.replace("infinite=\"0\"", "infinite=\"1\"");
        assert_eq!(read("tmx", endless.as_bytes()).unwrap().size, None);
    }

    #[test]
    fn tc_m13_02_reads_a_tileset_and_an_ldtk_project() {
        let tsx = r#"<tileset name="마을" tilewidth="16" tileheight="16" tilecount="12" columns="4"><image source="마을.png"/></tileset>"#;
        let info = read("tsx", tsx.as_bytes()).unwrap();
        assert_eq!((info.size, info.tilesets[0].count), (None, Some(12)));
        assert!(info.unknown.is_empty());

        let level = |name: &str| json!({ "identifier": name, "iid": "1" });
        let v = json!({
            "jsonVersion": "1.5.3", "defaultGridSize": 16, "mood": 1,
            "defs": {
                "layers": [{ "identifier": "Ground", "__type": "Tiles" }, { "identifier": "People", "__type": "Entities" }],
                "tilesets": [{ "identifier": "Town", "relPath": "town.png", "tileGridSize": 16, "__cWid": 4, "__cHei": 3, "glow": 2 }],
                "entities": [{ "identifier": "Hero", "fieldDefs": [{ "identifier": "hp" }] }],
            },
            "levels": [level("Level_0")], "worlds": [{ "levels": [level("Cave")] }],
        });
        let info = read("ldtk", v.to_string().as_bytes()).unwrap();
        assert_eq!(info.levels, ["Level_0", "Cave"]);
        assert_eq!(info.layers[1].kind, MapLayerKind::Objects);
        assert_eq!(info.tilesets[0].count, Some(12));
        assert_eq!(info.properties, ["hp"]);
        assert_eq!(info.unknown, ["타일셋의 glow", "프로젝트의 mood"]);
    }

    #[test]
    fn tc_m13_02_broken_files_are_told_apart() {
        for (ext, bytes) in [
            ("tmx", &b"<map"[..]),
            ("tmx", b"<tileset/>"),
            ("tsx", b"\xff\xfe"),
            ("ldtk", b"{}"),
            ("ldtk", b"[1"),
            // 안에서 이름을 불려 메모리를 채우는 XML은 읽지 않는다.
            ("tmx", b"<!DOCTYPE m [<!ENTITY a \"b\">]><map>&a;</map>"),
        ] {
            let e = read(ext, bytes).unwrap_err();
            assert_eq!(e.code, ErrorCode::FileTruncated, "{ext}");
        }
    }
}
