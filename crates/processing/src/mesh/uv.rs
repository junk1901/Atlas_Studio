//! 겉면을 겹치지 않게 한 장에 펼치고(UV), 펼친 것이 텍스처를 굽기에 괜찮은지 본다.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_core::{AppError, Cancel, ErrorCode, ModelUnwrapped, Result};

use super::{
    HARMLESS,
    check::Shape,
    fit::{broken, compact, edit, inside, only_uses},
    open,
    reduce::{Stream, gather, put, put_back, size},
    surface::{cross, length, normal, sub},
    xatlas,
};

/// 앱이 펼친 UV의 칸과, 같은 장에 놓인 것끼리 같은 이름을 조각의 `extras`에 적는다.
pub(super) const MARK: &str = "atlas_uv";
/// 펼치고 검사할 때의 텍스처 크기와 조각 사이의 간격. 2048이면 8칸과 같은 비율이다.
const SIDE: u32 = 1024;
pub(super) const GAP: u32 = 4;
/// 쓰는 넓이 가운데 이보다 많이 겹치면 구운 텍스처에 티가 난다.
pub(super) const OVERLAP: f64 = 0.0005;
/// 텍셀 하나를 나누는 눈금. 정수로 세야 맞닿은 두 면이 같은 텍셀을 함께 칠하지 않는다.
const STEP: i64 = 256;
/// 살펴볼 텍셀의 상한. 이만큼 보고도 끝나지 않으면 이미 여러 번 겹친 것이다.
const MOST: u64 = 1 << 28;

/// 삼각형이 이보다 많으면 몇 분씩 걸린다. 한 덩어리로 이어진 10만 개가 40초쯤이다.
const MAX_TRIANGLES: usize = 150_000;

fn mark_of(set: u32, sheet: &str) -> Value {
    json!({ MARK: { "set": set, "sheet": sheet } })
}

/// 그림을 붙이는 데 쓰지 않는 첫 칸. 입힌 그림이 없으면 0이다.
fn free_set(of: &Value) -> u64 {
    let Some(all) = of.as_object() else {
        let each = of.as_array().into_iter().flatten().map(free_set);
        return each.max().unwrap_or(0);
    };
    // 재질에서 그림을 가리키는 것은 이름이 "Texture"로 끝난다. 위치를 옮기는 확장이 칸을 바꾸기도 한다.
    let each = all.iter().map(|(name, v)| {
        let own = match name.ends_with("Texture") && v.get("index").is_some() {
            true => {
                let moved = &v["extensions"]["KHR_texture_transform"]["texCoord"];
                let set = |v: &Value| v.as_u64().unwrap_or(0);
                set(&v["texCoord"]).max(set(moved)) + 1
            }
            false => 0,
        };
        own.max(free_set(v))
    });
    each.max().unwrap_or(0)
}

/// GLB의 겉면을 새 UV로 펼친다. 이미 입힌 그림의 UV는 그대로 두고 다음 칸에 넣는다.
pub fn unwrap(glb: &[u8], cancel: &Cancel) -> Result<(Vec<u8>, ModelUnwrapped)> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let model = open("glb", glb, &|_| None, true)?;
    // 만든 크기가 달라도 놓인 크기에 맞춰 넓이를 나눈다. 놓지 않은 메시는 0이라 펼치지 않는다.
    let grown: Vec<_> = model.shapes.iter().map(Shape::grown).collect();
    let sheet: String = Sha256::digest(glb)[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let (mut at, mut pieces) = (0, 0);
    let made = edit(glb, |json, rest| {
        let set = free_set(&json["materials"]);
        at = u32::try_from(set).map_err(|_| broken())?;
        let place = format!("TEXCOORD_{set}");
        let meshes = json["meshes"].as_array_mut().into_iter().flatten();
        for p in meshes.flat_map(|m| m["primitives"].as_array_mut().into_iter().flatten()) {
            // 아무 그림도 쓰지 않는 칸은 비우고 새로 쓴다.
            if let Some(all) = p["attributes"].as_object_mut() {
                all.retain(|name, _| {
                    let own = name.strip_prefix("TEXCOORD_");
                    own.and_then(|n| n.parse::<u64>().ok())
                        .is_none_or(|n| n < set)
                });
            }
            if let Some(more) = p["extras"].as_object_mut() {
                more.remove(MARK);
            }
        }
        let data = inside(json, rest)
            .ok_or_else(|| bad("모양이 파일 밖에 있거나 나뉘어 있는 GLB는 펼칠 수 없습니다"))?;
        let mut wholes = vec![];
        let shown = json["meshes"].as_array().into_iter().flatten().zip(&grown);
        for (at, (mesh, grown)) in shown.enumerate().filter(|(_, (_, g))| **g > 0.0) {
            wholes.extend(gather(json, data, at, mesh)?.map(|w| (w, *grown)));
        }
        let faces: usize = model
            .shapes
            .iter()
            .zip(&grown)
            .map(|(s, g)| match *g > 0.0 {
                true => s.count(),
                false => 0,
            })
            .sum();
        if faces == 0 || wholes.iter().map(|(w, _)| size(w)).sum::<usize>() != faces {
            return Err(bad(
                "펼 수 없는 면이 들어 있습니다. Blender에서 모든 면을 삼각형으로 바꿔 다시 내보내 주세요",
            ));
        }
        if faces > MAX_TRIANGLES {
            return Err(AppError::new(ErrorCode::LimitExceeded).with_detail(format!(
                "삼각형이 {faces}개라 너무 많습니다. 모델 가볍게 하기로 {MAX_TRIANGLES}개 아래로 줄인 뒤에 펼쳐 주세요"
            )));
        }
        let shapes = wholes.iter().flat_map(|(w, grown)| {
            w.pieces.iter().map(move |p| {
                let points = p.floats::<3>("/attributes/POSITION").unwrap_or_default();
                let points = points.iter().map(|p| p.map(|v| v * grown)).collect();
                (points, &p.ids[..])
            })
        });
        let mut shapes: Vec<(Vec<[f32; 3]>, _)> = shapes.collect();
        let sound =
            |(points, _): &(Vec<[f32; 3]>, _)| points.iter().flatten().all(|v| v.is_finite());
        if !shapes.iter().all(sound) {
            return Err(bad(
                "자리가 잘못된 정점이 있어 펼칠 수 없습니다. 문제 없는지 보기에서 확인해 주세요",
            ));
        }
        // xatlas는 넓이가 1.2e-7보다 작은 면을 펼치지 않는다. 작은 모델의 면도 남게 면의 평균 넓이를 1로 맞춘다.
        let whole: f64 = shapes.iter().map(|(points, ids)| area(points, ids)).sum();
        let grow = (faces as f64 / whole).sqrt();
        if grow.is_normal() {
            for v in shapes.iter_mut().flat_map(|(p, _)| p.iter_mut().flatten()) {
                *v = (f64::from(*v) * grow) as f32;
            }
        }
        let (laid, count) = xatlas::lay_out(&shapes, SIDE, GAP, &|| !cancel.is_cancelled())?;
        pieces = count;
        drop(shapes);

        let mut data = data.to_vec();
        let mut laid = laid.into_iter();
        for (whole, _) in &mut wholes {
            whole.ids.clear();
            let mut first = 0;
            for (piece, new) in whole.pieces.iter_mut().zip(&mut laid) {
                // 이음매에서 나뉜 정점은 나머지 자료가 같다.
                let mut rows = Vec::with_capacity(new.from.len() * (piece.width + 8));
                for (from, uv) in new.from.iter().zip(&new.uv) {
                    let from = *from as usize * piece.width;
                    rows.extend(&piece.rows[from..from + piece.width]);
                    rows.extend(uv.iter().flat_map(|v| v.to_le_bytes()));
                }
                piece.rows = rows;
                piece.streams.push(Stream {
                    place: format!("/attributes/{place}"),
                    kind: json!({ "componentType": 5126, "type": "VEC2" }),
                    from: piece.width,
                    size: 8,
                });
                piece.width += 8;
                whole.ids.extend(new.ids.iter().map(|i| i + first));
                first += new.from.len() as u32;
                json["meshes"][whole.at]["primitives"][piece.at]["attributes"][&place] = json!(0);
            }
            put(json, &mut data, whole, &whole.ids)?;
            for piece in &whole.pieces {
                let p = &mut json["meshes"][whole.at]["primitives"][piece.at];
                let uv = p["attributes"][&place].clone();
                // 앞 칸이 비면 규격에 어긋난다. 그 칸을 쓰는 그림은 없다.
                for set in 0..set {
                    let one = &mut p["attributes"][format!("TEXCOORD_{set}")];
                    if one.is_null() {
                        *one = uv.clone();
                    }
                }
                if !p["extras"].is_object() {
                    p["extras"] = json!({});
                }
                p["extras"][MARK] = mark_of(at, &sheet)[MARK].take();
            }
        }
        *rest = put_back(json, data)?;
        let safe = [&HARMLESS[..], &["VRM"]].concat();
        if only_uses(json, &safe) {
            compact(json, rest)?;
        }
        Ok(())
    })?;
    cancel.check()?;
    let after = open("glb", &made, &|_| None, true)?;
    let seen = measure(&after.shapes).pop();
    let seen = seen.ok_or_else(|| AppError::new(ErrorCode::Internal))?;
    let made_of = ModelUnwrapped {
        set: at,
        pieces,
        used: seen.used,
        overlap: seen.overlap,
        uneven: seen.uneven,
    };
    Ok((made, made_of))
}

/// 면들의 넓이.
fn area(points: &[[f32; 3]], ids: &[u32]) -> f64 {
    let at = |i: u32| points.get(i as usize).copied().unwrap_or_default();
    let faces = ids.as_chunks::<3>().0.iter();
    faces.map(|f| length(normal(&f.map(at))) / 2.0).sum()
}

/// 놓은 자리와 UV를 아는 면.
type Face = ([[f32; 3]; 3], [[f32; 2]; 3]);

/// 앱이 펼쳐 텍스처 한 장에 놓은 면. 함께 펼친 것끼리 `sheet`가 같다.
pub(super) struct Layer {
    pub sheet: String,
    /// 메시의 정점 번호와 UV.
    pub faces: Vec<([u32; 3], [[f32; 2]; 3])>,
}

/// 텍스처 한 장을 칠해 본 결과. 뜻은 `ModelUnwrapped`와 같다.
pub(super) struct Seen {
    pub used: f64,
    pub overlap: f64,
    pub uneven: f64,
    /// 겹친 면의 가운데.
    pub spots: Vec<[f32; 3]>,
}

pub(super) fn measure(shapes: &[Shape]) -> Vec<Seen> {
    let mut sheets: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for shape in shapes {
        for layer in &shape.layers {
            let place = |i: u32| shape.placed.get(i as usize).copied().unwrap_or_default();
            let faces = layer.faces.iter().map(|(ids, uv)| (ids.map(place), *uv));
            sheets.entry(&layer.sheet).or_default().extend(faces);
        }
    }
    let each = sheets.into_values().map(|faces| {
        let (covered, twice, over) = paint(faces.iter().map(|f| f.1));
        let middle = |i: usize| {
            let [a, b, c] = faces[i].0;
            std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0)
        };
        Seen {
            used: covered as f64 / f64::from(SIDE * SIDE),
            overlap: twice as f64 / covered.max(1) as f64,
            uneven: uneven(&faces),
            spots: over.into_iter().map(middle).collect(),
        }
    });
    each.collect()
}

/// 칠한 텍셀과 두 번 넘게 칠한 텍셀의 수, 남이 칠한 곳을 또 칠한 면.
fn paint(faces: impl Iterator<Item = [[f32; 2]; 3]>) -> (usize, usize, Vec<usize>) {
    let side = i64::from(SIDE);
    let mut dots = vec![0_u8; (side * side) as usize];
    let (mut over, mut looked) = (vec![], 0);
    for (at, uv) in faces.enumerate() {
        let [a, mut b, mut c] =
            uv.map(|p| p.map(|v| (f64::from(v) * (side * STEP) as f64).round() as i64));
        let edge = |a: [i64; 2], b: [i64; 2], p: [i64; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        if edge(a, b, c) < 0 {
            (b, c) = (c, b);
        }
        // 변 위의 텍셀은 맞닿은 두 면 가운데 한쪽만 갖는다.
        let owns =
            |a: [i64; 2], b: [i64; 2]| i64::from(!(b[1] > a[1] || (b[1] == a[1] && b[0] < a[0])));
        let sides = [(a, b), (b, c), (c, a)].map(|(a, b)| (a, b, owns(a, b)));
        let span = |i: usize| {
            let (lo, hi) = (a[i].min(b[i]).min(c[i]), a[i].max(b[i]).max(c[i]));
            (lo / STEP).clamp(0, side)..(hi / STEP + 1).clamp(0, side)
        };
        let (across, down) = (span(0), span(1));
        looked += ((across.end - across.start) * (down.end - down.start)) as u64;
        if looked > MOST {
            break;
        }
        let mut again = false;
        for y in down {
            for x in across.clone() {
                let p = [x, y].map(|v| v * STEP + STEP / 2);
                if sides.iter().all(|(a, b, least)| edge(*a, *b, p) >= *least) {
                    let dot = &mut dots[(y * side + x) as usize];
                    again |= *dot > 0;
                    *dot = dot.saturating_add(1);
                }
            }
        }
        if again {
            over.push(at);
        }
    }
    let count = |least: u8| dots.iter().filter(|n| **n >= least).count();
    (count(1), count(2), over)
}

/// 같은 넓이에 그림이 가장 촘촘한 곳이 가장 성긴 곳의 몇 배인가. 넓이로 따져 양 끝 5%는 뺀다.
fn uneven(faces: &[Face]) -> f64 {
    let area = |[a, b, c]: [[f32; 3]; 3]| length(cross(sub(b, a), sub(c, a)));
    let each = faces.iter().filter_map(|(at, uv)| {
        let (real, flat) = (area(*at), area(uv.map(|[u, v]| [u, v, 0.0])));
        (real > 0.0 && flat > 0.0).then(|| (flat / real, real))
    });
    let mut each: Vec<_> = each.collect();
    each.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let all: f64 = each.iter().map(|e| e.1).sum();
    let at = |share: f64| {
        let mut left = all * share;
        let found = each.iter().find(|e| {
            left -= e.1;
            left <= 0.0
        });
        found.or(each.last()).map_or(1.0, |e| e.0)
    };
    (at(0.95) / at(0.05)).sqrt()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::fit::parse;
    use studio_core::{Category, Finding, ModelAttach, Severity, recipe::AttachSlot};

    use super::*;
    use crate::mesh::{
        attach, compare, probe, reduce,
        reduce::tests::{ball, column, model, smooth},
        validate,
    };

    fn robot(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn found(glb: &[u8]) -> Vec<Finding> {
        validate("glb", glb, &|_| None, Category::Prop, None).unwrap()
    }

    fn rule<'a>(all: &'a [Finding], id: &str) -> Option<&'a Finding> {
        all.iter().find(|f| f.rule_id == id)
    }

    fn json(glb: &[u8]) -> Value {
        parse(glb).unwrap().0
    }

    #[test]
    fn tc_m08_03_a_model_is_laid_out_without_overlap() {
        let ball = smooth(24);
        let (glb, made) = unwrap(&ball, &Cancel::default()).unwrap();
        assert_eq!(made.set, 0);
        assert!(made.pieces > 1 && made.overlap <= 0.0005, "{made:?}");
        assert!(made.used > 0.4 && made.uneven < 2.0, "{made:?}");
        // 모양은 그대로다. 이음매에서 정점만 나뉜다.
        let (old, new) = (
            probe("glb", &ball, &|_| None).unwrap(),
            probe("glb", &glb, &|_| None).unwrap(),
        );
        assert_eq!((old.triangles, old.size), (new.triangles, new.size));
        assert!(new.vertices > old.vertices);
        let same = compare(&ball, &glb).unwrap().unwrap();
        assert!(same.max < 1e-6 && same.outline > 0.999, "{same:?}");
        let all = found(&glb);
        assert!(rule(&all, "mesh.uv_overlap").is_none());
        assert!(rule(&all, "mesh.uv_range").is_none(), "{all:?}");
        assert_eq!(
            rule(&all, "mesh.uv_layout").unwrap().severity,
            Severity::Info
        );
        // 같은 모델은 늘 똑같이 펼친다.
        assert_eq!(unwrap(&ball, &Cancel::default()).unwrap().0, glb);
    }

    #[test]
    fn the_uv_of_a_picture_already_on_the_model_is_kept() {
        let robot = robot("robot.glb");
        let (glb, made) = unwrap(&robot, &Cancel::default()).unwrap();
        assert_eq!(made.set, 1);
        let json = json(&glb);
        for p in json["meshes"].as_array().unwrap() {
            let p = &p["primitives"][0]["attributes"];
            // 칸은 0번부터 빠짐없이 있어야 규격에 맞는다.
            assert!(p["TEXCOORD_0"].is_u64() && p["TEXCOORD_1"].is_u64(), "{p}");
        }
        let was = |glb: &[u8]| {
            let mut all = probe("glb", glb, &|_| None).unwrap();
            all.vertices = 0;
            all
        };
        assert_eq!(was(&robot), was(&glb), "뼈, 동작, 그림이 그대로다");
        assert!(found(&glb).iter().all(|f| f.severity != Severity::Error));
        // 다시 펼쳐도 칸이 늘지 않는다.
        assert_eq!(unwrap(&glb, &Cancel::default()).unwrap().1.set, 1);
    }

    #[test]
    fn everything_shares_one_sheet_evenly() {
        // 같은 공인데 하나는 열 배로 만들고 노드에서 줄여 놓았다. 놓인 크기가 같으면 같은 넓이를 써야 한다.
        let (points, _, ids) = ball(12);
        let big: Vec<_> = points.iter().map(|p| p.map(|v| v * 10.0)).collect();
        let piece = |p: &[[f32; 3]]| (vec![column("POSITION", p)], ids.clone());
        let glb = model(vec![piece(&points), piece(&big)], json!({}));
        let glb = edit(&glb, |json, _| {
            let both = json["meshes"][0]["primitives"].take();
            json["meshes"] = json!([{ "primitives": [both[0]] }, { "primitives": [both[1]] }]);
            json["nodes"] = json!([{ "mesh": 0 }, { "mesh": 1, "scale": [0.1, 0.1, 0.1] }]);
            json["scenes"][0]["nodes"] = json!([0, 1]);
            Ok(())
        })
        .unwrap();
        let (_, made) = unwrap(&glb, &Cancel::default()).unwrap();
        assert!(made.uneven < 2.0 && made.overlap <= 0.0005, "{made:?}");
    }

    #[test]
    fn a_tiny_model_is_laid_out_like_a_big_one() {
        // 2mm인 공. 면 하나가 xatlas가 넓이 0으로 보는 값(1.2e-7㎡)보다 작다.
        let (points, _, ids) = ball(24);
        let tiny: Vec<_> = points.iter().map(|p| p.map(|v| v * 0.001)).collect();
        let lay = |points: &[[f32; 3]]| {
            let glb = model(
                vec![(vec![column("POSITION", points)], ids.clone())],
                json!({}),
            );
            unwrap(&glb, &Cancel::default()).unwrap().1
        };
        let (big, small) = (lay(&points), lay(&tiny));
        assert!(small.used > 0.4 && small.uneven < 2.0, "{small:?} {big:?}");
        assert!(small.overlap <= 0.0005, "{small:?}");
    }

    /// 사각형 두 장의 UV가 `share`만큼 겹친다. `mark`면 앱이 펼친 것으로 적는다.
    fn two(share: f32, mark: bool) -> Vec<u8> {
        let square = |x: f32, u: f32| {
            let at = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            let points = at.map(|[a, b]| [x + a, b, 0.0]);
            let uv = at.map(|[a, b]| [u + a * 0.25, b * 0.25]);
            (points.to_vec(), uv.to_vec())
        };
        let (mut points, mut uv) = square(0.0, 0.0);
        let (p, u) = square(2.0, 0.25 * (1.0 - share));
        points.extend(p);
        uv.extend(u);
        let ids = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
        let columns = vec![column("POSITION", &points), column("TEXCOORD_0", &uv)];
        let glb = model(vec![(columns, ids)], json!({}));
        edit(&glb, |json, _| {
            if mark {
                json["meshes"][0]["primitives"][0]["extras"] = mark_of(0, "a");
            } else {
                json["images"] = json!([{ "uri": "data:image/png;base64," }]);
                json["textures"] = json!([{ "source": 0 }]);
                json["materials"][0]["pbrMetallicRoughness"] =
                    json!({ "baseColorTexture": { "index": 0 } });
            }
            Ok(())
        })
        .unwrap()
    }

    #[test]
    fn tc_m08_03_overlapping_uv_is_found() {
        let all = found(&two(0.5, true));
        let bad = rule(&all, "mesh.uv_overlap").unwrap();
        assert_eq!(bad.severity, Severity::Error);
        let share = bad.evidence["share"].as_f64().unwrap();
        assert!((share - 1.0 / 3.0).abs() < 0.01, "{share}");
        assert!(!bad.evidence["spots"].as_array().unwrap().is_empty());
        // 맞닿기만 한 것은 겹친 것이 아니다.
        assert!(rule(&found(&two(0.0, true)), "mesh.uv_overlap").is_none());
        // 받은 모델에서는 좌우 대칭처럼 일부러 겹친 것이 흔하고, 새 텍스처는 새로 펼친 UV에 만든다.
        let all = found(&two(1.0, false));
        assert!(all.iter().all(|f| !f.rule_id.starts_with("mesh.uv")));
    }

    #[test]
    fn it_stops_while_cutting_one_piece() {
        // 한 덩어리를 나누는 동안에도 묻는지 센다. 걸린 시간으로 재면 바쁜 PC에서 틀린다.
        let (points, _, ids) = ball(24);
        let asks = |stop_at: usize| {
            let asked = AtomicUsize::new(0);
            let going = || asked.fetch_add(1, Ordering::Relaxed) + 1 < stop_at;
            let made = xatlas::lay_out(&[(points.clone(), &ids[..])], SIDE, GAP, &going);
            (made.map(drop).map_err(|e| e.code), asked.into_inner())
        };
        let (made, all) = asks(usize::MAX);
        assert!(
            made.is_ok() && all > ids.len() / 6,
            "{all} {}",
            ids.len() / 3
        );
        let (made, few) = asks(500);
        assert_eq!(made, Err(ErrorCode::Cancelled));
        assert!(few < 600, "{few}");
        // 너무 크면 시작하기 전에 알린다.
        let e = unwrap(&smooth(200), &Cancel::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::LimitExceeded);
    }

    #[test]
    fn it_stops_when_asked_and_refuses_what_it_cannot_lay_out() {
        let cancel = Cancel::default();
        cancel.cancel();
        let e = unwrap(&smooth(24), &cancel).unwrap_err();
        assert_eq!(e.code, ErrorCode::Cancelled);
        let strip = edit(&smooth(8), |json, _| {
            json["meshes"][0]["primitives"][0]["mode"] = json!(5);
            Ok(())
        });
        let e = unwrap(&strip.unwrap(), &Cancel::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn broken_faces_and_marks_do_not_get_in_the_way() {
        // 넓이가 없는 면과 똑같이 겹친 면이 있어도 면의 수는 그대로다.
        let (points, _, mut ids) = ball(12);
        let more = [ids[0], ids[0], ids[1], ids[0], ids[1], ids[2]];
        ids.extend(more);
        let glb = model(vec![(vec![column("POSITION", &points)], ids)], json!({}));
        let (made, _) = unwrap(&glb, &Cancel::default()).unwrap();
        let count = |glb: &[u8]| probe("glb", glb, &|_| None).unwrap().triangles;
        assert_eq!(count(&made), count(&glb));
        // 다른 프로그램이 UV만 지우고 표시를 남기면 펼치지 않은 것으로 본다.
        let left = edit(&made, |json, _| {
            let p = &mut json["meshes"][0]["primitives"][0];
            p["attributes"]
                .as_object_mut()
                .unwrap()
                .remove("TEXCOORD_0");
            Ok(())
        });
        let all = found(&left.unwrap());
        assert!(
            all.iter().all(|f| !f.rule_id.starts_with("mesh.uv")),
            "{all:?}"
        );
        for wrong in [f32::NAN, f32::INFINITY, 1e30] {
            let mut points = points.clone();
            points[5][0] = wrong;
            let glb = model(
                vec![(vec![column("POSITION", &points)], vec![0, 1, 2, 3, 4, 5])],
                json!({}),
            );
            let made = unwrap(&glb, &Cancel::default());
            assert!(made.is_err() || wrong == 1e30, "{wrong}");
        }
        let flat = model(
            vec![(vec![column("POSITION", &[[1.0; 3]; 3])], vec![0, 1, 2])],
            json!({}),
        );
        let e = unwrap(&flat, &Cancel::default()).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput);
    }

    #[test]
    fn things_laid_out_apart_do_not_overlap_when_put_together() {
        let lay = |name| unwrap(&robot(name), &Cancel::default()).unwrap().0;
        let to = ModelAttach {
            item: String::new(),
            name: "hat".into(),
            slot: AttachSlot::Head,
            nudge_m: [0.0; 3],
            turn_deg: [0.0; 3],
            size: 1.0,
            hide: false,
            made: None,
        };
        let (glb, _) = attach(&lay("person.glb"), &lay("hat.glb"), &to).unwrap();
        let all = found(&glb);
        let sheets = all.iter().filter(|f| f.rule_id == "mesh.uv_layout");
        assert_eq!(sheets.count(), 2);
        assert!(rule(&all, "mesh.uv_overlap").is_none());
        // 다시 펼치면 한 장에 모인다.
        let (glb, _) = unwrap(&glb, &Cancel::default()).unwrap();
        let all = found(&glb);
        let sheets = all.iter().filter(|f| f.rule_id == "mesh.uv_layout");
        assert_eq!(sheets.count(), 1);
    }

    #[test]
    fn a_laid_out_model_can_be_made_lighter() {
        let (glb, _) = unwrap(&smooth(24), &Cancel::default()).unwrap();
        let light = reduce(&glb, 1000, &Cancel::default()).unwrap();
        let all = found(&light);
        assert!(rule(&all, "mesh.uv_layout").is_some());
    }
}
