//! 메시의 면을 새로 짠 것으로 바꾼다(리토폴로지). 짜는 일은 Blender가 하고, 여기서는 보낼 모양을 다듬고, 새 면에
//! 재질, 방향, 뼈의 가중치, 표정, 색을 원래 겉면에서 옮긴다. 뼈대와 동작은 건드리지 않는다.

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use serde_json::{Value, json};
use studio_core::{AppError, Cancel, ErrorCode, Result};

use super::{
    HARMLESS,
    bake::{Paint, plain_vrm},
    fit::{broken, compact, edit, inside, keep_used, only_uses, refs},
    open,
    reduce::{Piece, SIMPLE, Stream, Whole, gather, put, put_back, size},
    surface::{Near, Point, Tree, Triangle, dot, length, normal},
    uv,
};

/// 점과, 점의 번호 셋으로 적은 면.
pub type Net = (Vec<Point>, Vec<[u32; 3]>);

/// 새로 짤 수 있는 면의 수. 이보다 많으면 너무 오래 걸린다.
pub const MOST: u32 = 100_000;
/// 이보다 적으면 모양이 남지 않는다.
pub const FEWEST: u32 = 200;

/// 새로 짤 메시들. 단순한 물체는 다시 짜면 모양만 상하므로 그대로 둔다.
fn heavy(json: &Value, data: &[u8]) -> Result<Vec<Whole>> {
    let mut wholes = vec![];
    for (at, mesh) in json["meshes"].as_array().into_iter().flatten().enumerate() {
        wholes.extend(gather(json, data, at, mesh)?.filter(|w| size(w) > SIMPLE));
    }
    Ok(wholes)
}

fn bad(why: &str) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(why)
}

const OUTSIDE: &str = "모양이 파일 밖에 있거나 나뉘어 있는 GLB는 면을 다시 짤 수 없습니다";

/// 새로 짤 메시마다 Blender에 보낼 모양과, 모두 합쳐 `triangles`개쯤이 되게 나눈 삼각형의 수.
pub fn nets(glb: &[u8], triangles: u32) -> Result<Vec<(Net, u32)>> {
    if !(FEWEST..=MOST).contains(&triangles) {
        return Err(bad(&format!(
            "면의 수는 {FEWEST}부터 {MOST}까지 적을 수 있습니다"
        )));
    }
    let before = open("glb", glb, &|_| None, false)?.info.triangles as usize;
    let mut out = vec![];
    edit(glb, |json, rest| {
        let wholes = heavy(json, inside(json, rest).ok_or_else(|| bad(OUTSIDE))?)?;
        let all: usize = wholes.iter().map(size).sum();
        let left = (triangles as usize).saturating_sub(before.saturating_sub(all));
        for whole in &wholes {
            let goal = left as f64 * size(whole) as f64 / all as f64;
            out.push((clean(whole), (goal.round() as u32).max(SIMPLE as u32)));
        }
        Ok(())
    })?;
    if out.is_empty() {
        return Err(bad("이미 아주 단순한 모델이라 면을 다시 짤 것이 없습니다"));
    }
    Ok(out)
}

/// 같은 자리의 점을 합치고 넓이가 없는 면을 뺀다. 면이 셋 이상 만나거나 이웃과 앞뒤가 반대인 곳은 떼어 놓는다.
/// 그런 곳이 있으면 Blender가 짜지 않는다.
fn clean(whole: &Whole) -> Net {
    let mut points: Vec<Point> = vec![];
    let mut seen = HashMap::new();
    let mut used = HashSet::new();
    let mut faces = vec![];
    for t in triangles(whole) {
        if length(normal(&t)) == 0.0 {
            continue;
        }
        let mut add = |p: Point| {
            points.push(p);
            points.len() as u32 - 1
        };
        // 0과 -0은 같은 자리다.
        let mut ids = t.map(|p| {
            let place = p.map(|v| (v + 0.0).to_bits());
            *seen.entry(place).or_insert_with(|| add(p))
        });
        let edges = |[a, b, c]: [u32; 3]| [(a, b), (b, c), (c, a)];
        if edges(ids).iter().any(|e| used.contains(e)) {
            ids = t.map(add);
        }
        used.extend(edges(ids));
        faces.push(ids);
    }
    (points, faces)
}

fn triangles(whole: &Whole) -> Vec<Triangle> {
    let each = whole.pieces.iter().flat_map(|p| {
        let points = p.floats::<3>("/attributes/POSITION").unwrap_or_default();
        let faces = p.ids.as_chunks::<3>().0.iter();
        let own = faces.map(move |f| f.map(|i| points[i as usize]));
        own.collect::<Vec<_>>()
    });
    each.collect()
}

/// `nets`가 준 차례대로 새로 짠 면을 파일에 넣는다. 없는 것은 원래 면을 그대로 둔다.
pub fn retopo(glb: &[u8], made: &[Option<Net>], cancel: &Cancel) -> Result<Vec<u8>> {
    if made.iter().all(Option::is_none) {
        return Err(bad("이 모델은 면을 다시 짜지 못했습니다"));
    }
    let paint = Paint::read(glb)?;
    edit(glb, |json, rest| {
        let mut data = inside(json, rest).ok_or_else(|| bad(OUTSIDE))?.to_vec();
        let wholes = heavy(json, &data)?;
        if wholes.len() != made.len() {
            return Err(AppError::new(ErrorCode::Internal));
        }
        let mut changed = vec![];
        for (whole, net) in wholes.iter().zip(made) {
            cancel.check()?;
            let Some(net) = net else { continue };
            let new = carry(whole, net, &paint)?;
            for piece in &new.pieces {
                changed.push((whole.at, piece.at));
                let p = &mut json["meshes"][whole.at]["primitives"][piece.at];
                strip(p)?;
                let colored = piece.streams.iter().any(|s| s.place == COLOR);
                if colored {
                    p["attributes"]["COLOR_0"] = Value::Null;
                }
            }
            put(json, &mut data, &new, &new.ids)?;
        }
        unpaint(json, &changed)?;
        *rest = put_back(json, data)?;
        let safe = [&HARMLESS[..], &["VRM"]].concat();
        if only_uses(json, &safe) {
            for name in ["textures", "samplers", "images"] {
                keep_used(json, name, |json, visit| refs(json, name, visit));
            }
            compact(json, rest)?;
        }
        Ok(())
    })
}

const COLOR: &str = "/attributes/COLOR_0";

/// 새 면에는 맞지 않는 자료.
fn stale(place: &str) -> bool {
    let name = place.rsplit('/').next().unwrap_or_default();
    ["TEXCOORD_", "TANGENT", "COLOR_"]
        .iter()
        .any(|s| name.starts_with(s))
}

fn strip(p: &mut Value) -> Result<()> {
    let own = p["attributes"].as_object_mut().ok_or_else(broken)?;
    own.retain(|name, _| !stale(name));
    for target in p["targets"].as_array_mut().into_iter().flatten() {
        let own = target.as_object_mut().ok_or_else(broken)?;
        own.retain(|name, _| !stale(name));
    }
    if let Some(extras) = p["extras"].as_object_mut() {
        extras.remove(uv::MARK);
    }
    Ok(())
}

/// 새 면마다 가까운 원래 면의 재질을 고르고, 점마다의 자료를 원래 겉면에서 옮긴다.
fn carry(whole: &Whole, (points, faces): &Net, paint: &Paint) -> Result<Whole> {
    let sound = faces.iter().flatten().all(|i| (*i as usize) < points.len());
    if faces.is_empty() || !sound || points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(AppError::new(ErrorCode::ToolFailed)
            .with_detail("Blender가 다시 짠 모양을 읽을 수 없습니다"));
    }
    let old = triangles(whole);
    let piece_of: Vec<usize> = (0..)
        .zip(&whole.pieces)
        .flat_map(|(at, p)| std::iter::repeat_n(at, p.ids.len() / 3))
        .collect();
    let new = |f: &[u32; 3]| f.map(|i| points[i as usize]);
    let mut ups = vec![[0.0; 3]; points.len()];
    for f in faces {
        let up = normal(&new(f));
        for i in f {
            let sum: &mut [f64; 3] = &mut ups[*i as usize];
            *sum = std::array::from_fn(|k| sum[k] + up[k]);
        }
    }
    let tree = Tree::new(old.clone());
    let choose = |f: &[u32; 3]| {
        let t = new(f);
        let middle = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        near(&tree, middle, normal(&t)).map_or(0, |n| piece_of[n.face as usize])
    };
    let chosen: Vec<_> = faces.par_iter().map(choose).collect();

    let (mut pieces, mut ids, mut first) = (vec![], vec![], 0);
    let mut from = 0;
    for (at, piece) in whole.pieces.iter().enumerate() {
        let count = piece.ids.len() / 3;
        let own = &old[from..from + count];
        from += count;
        let mine = faces.iter().zip(&chosen).filter(|(_, c)| **c == at);
        let mut corners: Vec<_> = mine.flat_map(|(f, _)| *f).collect();
        let (mut spots, mut to) = (vec![], HashMap::new());
        for i in &mut corners {
            *i = *to.entry(*i).or_insert_with(|| {
                spots.push((points[*i as usize], ups[*i as usize]));
                spots.len() as u32 - 1
            });
        }
        // 재질이 통째로 사라지면 색이 달라 보인다. 그 재질의 면은 처음 것을 그대로 쓴다.
        if corners.is_empty() {
            corners = (0..count as u32 * 3).collect();
            spots = own.iter().flat_map(|t| t.map(|p| (p, normal(t)))).collect();
        }
        let tree = Tree::new(own.to_vec());
        let made = rebuild(piece, whole.at, &tree, &spots, paint)?;
        ids.extend(corners.iter().map(|i| i + first));
        first += made.count() as u32;
        pieces.push(Piece {
            ids: corners,
            ..made
        });
    }
    Ok(Whole::of(whole.at, pieces, ids))
}

/// `up`과 같은 쪽을 보는 면 가운데 가장 가까운 곳. 얇은 천의 뒷면이나 옆 손가락을 피한다.
fn near(tree: &Tree, at: Point, up: [f64; 3]) -> Option<Near> {
    let same = |t: &Triangle| {
        let way = normal(t);
        dot(way, up) > 0.2 * length(way) * length(up)
    };
    tree.nearest_of(at, &same).or_else(|| tree.nearest(at))
}

/// `spots`의 자리와 방향마다 `piece`의 겉면에서 자료를 섞어 한 줄씩 만든다.
fn rebuild(
    piece: &Piece,
    mesh: usize,
    tree: &Tree,
    spots: &[(Point, [f64; 3])],
    paint: &Paint,
) -> Result<Piece> {
    let kept = || piece.streams.iter().filter(|s| !stale(&s.place));
    let colored = paint.colored((mesh, piece.at));
    let row = |(at, up): &(Point, [f64; 3])| {
        let hit = near(tree, *at, *up).ok_or_else(broken)?;
        let corner = hit.face as usize * 3;
        let ids: [usize; 3] = std::array::from_fn(|k| piece.ids[corner + k] as usize);
        let mut row = vec![];
        for s in kept() {
            row.extend(match s.place.as_str() {
                "/attributes/POSITION" => at.iter().flat_map(|v| v.to_le_bytes()).collect(),
                place => match place.strip_prefix("/attributes/") {
                    Some(name) if name.starts_with("JOINTS_") || name.starts_with("WEIGHTS_") => {
                        vec![0; s.size]
                    }
                    _ => blend(piece, s, ids, hit.mix),
                },
            });
        }
        hold(piece, kept(), ids, hit.mix, &mut row);
        if colored {
            let color = paint.at((mesh, piece.at), hit.face, hit.mix);
            row.extend(color.iter().flat_map(|v| v.to_le_bytes()));
        }
        Ok(row)
    };
    let rows: Vec<Vec<u8>> = spots.par_iter().map(row).collect::<Result<_>>()?;
    let mut streams = vec![];
    let mut width = 0;
    for s in kept() {
        streams.push(Stream {
            place: s.place.clone(),
            kind: s.kind.clone(),
            from: width,
            size: s.size,
        });
        width += s.size;
    }
    if colored {
        streams.push(Stream {
            place: COLOR.into(),
            kind: json!({ "componentType": 5126, "type": "VEC4" }),
            from: width,
            size: 16,
        });
        width += 16;
    }
    Ok(Piece {
        at: piece.at,
        streams,
        width,
        rows: rows.concat(),
        ids: vec![],
    })
}

/// 정수로 적은 비율의 가장 큰 값. 소수면 1이다.
fn whole_of(kind: &Value) -> f64 {
    match kind["componentType"].as_u64() {
        Some(5120) => 127.0,
        Some(5121) => 255.0,
        Some(5122) => 32767.0,
        Some(5123) => 65535.0,
        _ => 1.0,
    }
}

fn numbers(kind: &Value, bytes: &[u8]) -> Vec<f64> {
    match kind["componentType"].as_u64() {
        Some(5120) => bytes.iter().map(|b| f64::from(*b as i8)).collect(),
        Some(5121) => bytes.iter().map(|b| f64::from(*b)).collect(),
        Some(5122) => {
            let (all, _) = bytes.as_chunks();
            all.iter().map(|b| i16::from_le_bytes(*b).into()).collect()
        }
        Some(5123) => {
            let (all, _) = bytes.as_chunks();
            all.iter().map(|b| u16::from_le_bytes(*b).into()).collect()
        }
        Some(5125) => {
            let (all, _) = bytes.as_chunks();
            all.iter().map(|b| u32::from_le_bytes(*b).into()).collect()
        }
        _ => {
            let (all, _) = bytes.as_chunks();
            all.iter().map(|b| f32::from_le_bytes(*b).into()).collect()
        }
    }
}

fn bytes(kind: &Value, all: &[f64]) -> Vec<u8> {
    let each = |v: &f64| match kind["componentType"].as_u64() {
        Some(5120) => vec![v.round() as i8 as u8],
        Some(5121) => vec![v.round() as u8],
        Some(5122) => (v.round() as i16).to_le_bytes().to_vec(),
        Some(5123) => (v.round() as u16).to_le_bytes().to_vec(),
        Some(5125) => (v.round() as u32).to_le_bytes().to_vec(),
        _ => (*v as f32).to_le_bytes().to_vec(),
    };
    all.iter().flat_map(each).collect()
}

fn own<'a>(piece: &'a Piece, s: &Stream, i: usize) -> &'a [u8] {
    let from = i * piece.width + s.from;
    &piece.rows[from..from + s.size]
}

/// 세 점의 자료를 섞는다. 노멀은 길이를 1로 맞춘다.
fn blend(piece: &Piece, s: &Stream, ids: [usize; 3], mix: [f64; 3]) -> Vec<u8> {
    let name = s.place.rsplit('/').next().unwrap_or_default();
    // 번호처럼 섞을 수 없는 것일 수 있다.
    if name.starts_with('_') {
        let most = (0..3).max_by(|a, b| mix[*a].total_cmp(&mix[*b]));
        return own(piece, s, ids[most.unwrap_or(0)]).to_vec();
    }
    let three = ids.map(|i| numbers(&s.kind, own(piece, s, i)));
    let mut out: Vec<f64> = (0..three[0].len())
        .map(|k| (0..3).map(|c| three[c][k] * mix[c]).sum())
        .collect();
    if s.place == "/attributes/NORMAL" {
        let long = out.iter().map(|v| v * v).sum::<f64>().sqrt();
        if long > 0.0 {
            let whole = whole_of(&s.kind);
            out.iter_mut().for_each(|v| *v *= whole / long);
        }
    }
    bytes(&s.kind, &out)
}

/// 세 점이 따르는 뼈를 모아 많이 따르는 것부터, 원래 적을 수 있던 수만큼 `row`에 적는다.
fn hold<'a>(
    piece: &Piece,
    kept: impl Iterator<Item = &'a Stream>,
    ids: [usize; 3],
    mix: [f64; 3],
    row: &mut [u8],
) {
    let (mut from, mut joints, mut weights) = (0, vec![], vec![]);
    for s in kept {
        match s.place.strip_prefix("/attributes/") {
            Some(name) if name.starts_with("JOINTS_") => joints.push((name, s, from)),
            Some(name) if name.starts_with("WEIGHTS_") => weights.push((name, s, from)),
            _ => {}
        }
        from += s.size;
    }
    // 두 목록의 이름은 뒤의 번호만 짝이 맞는다.
    joints.sort_unstable_by_key(|s| s.0);
    weights.sort_unstable_by_key(|s| s.0);
    let mut sum: Vec<(f64, f64)> = vec![];
    for (i, mix) in ids.into_iter().zip(mix) {
        for (j, w) in joints.iter().zip(&weights) {
            let bones = numbers(&j.1.kind, own(piece, j.1, i));
            let shares = numbers(&w.1.kind, own(piece, w.1, i));
            for (bone, share) in bones.into_iter().zip(shares) {
                let share = share / whole_of(&w.1.kind) * mix;
                match sum.iter_mut().find(|s| s.0 == bone) {
                    _ if share <= 0.0 => {}
                    Some(s) => s.1 += share,
                    None => sum.push((bone, share)),
                }
            }
        }
    }
    sum.sort_by(|a, b| b.1.total_cmp(&a.1));
    sum.resize(joints.len() * 4, (0.0, 0.0));
    let total: f64 = sum.iter().map(|s| s.1).sum();
    for ((j, w), four) in joints.iter().zip(&weights).zip(sum.chunks(4)) {
        let bones: Vec<_> = four.iter().map(|s| s.0).collect();
        let share = whole_of(&w.1.kind) / total.max(f64::MIN_POSITIVE);
        let shares: Vec<_> = four.iter().map(|s| s.1 * share).collect();
        row[j.2..j.2 + j.1.size].copy_from_slice(&bytes(&j.1.kind, &bones));
        row[w.2..w.2 + w.1.size].copy_from_slice(&bytes(&w.1.kind, &shares));
    }
}

/// UV가 없어졌으므로 `changed`의 재질에서 그림을 뺀다. 색은 정점마다 적어 두었다. 그대로 둔 물체와 함께 쓰는 재질은
/// 하나 더 만든다.
fn unpaint(json: &mut Value, changed: &[(usize, usize)]) -> Result<()> {
    let changed: HashSet<_> = changed.iter().copied().collect();
    let (mut mine, mut others) = (HashMap::<u64, Vec<_>>::new(), HashSet::new());
    for (mesh, m) in json["meshes"].as_array().into_iter().flatten().enumerate() {
        for (at, p) in m["primitives"].as_array().into_iter().flatten().enumerate() {
            let Some(material) = p["material"].as_u64() else {
                continue;
            };
            if changed.contains(&(mesh, at)) {
                mine.entry(material).or_default().push((mesh, at));
            } else {
                others.insert(material);
            }
        }
    }
    let mut mine: Vec<_> = mine.into_iter().collect();
    mine.sort_unstable();
    let mut used = vec![];
    for (material, places) in mine {
        let mut m = json["materials"][material as usize].clone();
        let colored = places.iter().any(|(mesh, at)| {
            json["meshes"][mesh]["primitives"][at]["attributes"]
                .get("COLOR_0")
                .is_some()
        });
        plain(m.as_object_mut().ok_or_else(broken)?, colored);
        let mut to = material as usize;
        if others.contains(&material) {
            let toon = json.pointer_mut("/extensions/VRM/materialProperties");
            if let Some(toon) = toon.and_then(Value::as_array_mut) {
                toon.extend(toon.get(to).cloned());
            }
            let all = json["materials"].as_array_mut().ok_or_else(broken)?;
            to = all.len();
            all.push(Value::Null);
            for (mesh, at) in places {
                json["meshes"][mesh]["primitives"][at]["material"] = json!(to);
            }
        }
        json["materials"][to] = m;
        used.push(to);
    }
    plain_vrm(json, &used);
    Ok(())
}

/// 재질에서 그림을 뺀다. `colored`면 색은 정점에 다 들어 있다.
fn plain(m: &mut serde_json::Map<String, Value>, colored: bool) {
    if let Some(more) = m.get_mut("extensions").and_then(Value::as_object_mut) {
        more.remove("VRMC_materials_mtoon");
        for own in more.values_mut().filter_map(Value::as_object_mut) {
            own.retain(|name, _| !name.ends_with("Texture"));
        }
    }
    m.remove("normalTexture");
    m.remove("occlusionTexture");
    if m.remove("emissiveTexture").is_some() {
        m.remove("emissiveFactor");
    }
    let Some(pbr) = m
        .get_mut("pbrMetallicRoughness")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    pbr.remove("baseColorTexture");
    if colored {
        pbr.remove("baseColorFactor");
    }
    // 그림에 적힌 값을 모르면 쇠처럼 번쩍이지 않게 한다.
    if pbr.remove("metallicRoughnessTexture").is_some() {
        pbr.insert("metallicFactor".into(), json!(0.0));
        pbr.insert("roughnessFactor".into(), json!(0.8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{
        compare, probe,
        reduce::tests::{ball, column, model, smooth},
        texture, unwrap, validate,
    };
    use studio_core::Category;

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn json_of(glb: &[u8]) -> Value {
        super::super::fit::parse(glb).unwrap().0
    }

    /// 새로 짠 것처럼, 겉면은 같고 면이 성긴 공.
    fn coarse(n: u32) -> Net {
        let (points, _, ids) = ball(n);
        let mut net = (vec![], vec![]);
        let mut seen = HashMap::new();
        for f in ids.as_chunks::<3>().0 {
            net.1.push(f.map(|i| {
                let p = points[i as usize];
                *seen.entry(p.map(f32::to_bits)).or_insert_with(|| {
                    net.0.push(p);
                    net.0.len() as u32 - 1
                })
            }));
        }
        net
    }

    fn weave(glb: &[u8], net: Net) -> Vec<u8> {
        retopo(glb, &[Some(net)], &Cancel::default()).unwrap()
    }

    fn rules(glb: &[u8]) -> Vec<String> {
        let found = validate("glb", glb, &|_| None, Category::Prop, None).unwrap();
        found.into_iter().map(|f| f.rule_id).collect()
    }

    /// 첫 메시의 `at`번째 조각에서 자료를 읽는다.
    fn read<const N: usize>(glb: &[u8], at: usize, name: &str) -> Vec<[f32; N]> {
        let (json, rest) = super::super::fit::parse(glb).unwrap();
        let data = inside(&json, rest).unwrap();
        let whole = gather(&json, data, 0, &json["meshes"][0]).unwrap().unwrap();
        whole.pieces[at]
            .floats(&format!("/attributes/{name}"))
            .unwrap()
    }

    #[test]
    fn the_shape_is_joined_before_it_is_sent() {
        let sent = nets(&smooth(20), 400).unwrap();
        let [((points, faces), goal)] = &sent[..] else {
            panic!("메시는 하나다");
        };
        assert_eq!((points.len(), faces.len(), *goal), (762, 1520, 400));
    }

    #[test]
    fn faces_that_blender_refuses_are_taken_apart() {
        // 모서리 하나에 면 셋이 만나고, 넷째 면은 앞뒤가 반대이고, 다섯째는 넓이가 없다.
        let (mut points, _, mut ids) = ball(20);
        let first = points.len() as u32;
        points.extend([[5.0, 0.0, 0.0], [6.0, 0.0, 0.0]]);
        points.extend([[5.0, 1.0, 0.0], [5.0, -1.0, 0.0], [5.0, 0.0, 1.0]]);
        let [a, b, c, d, e] = std::array::from_fn(|i| first + i as u32);
        ids.extend([a, b, c, b, a, d, a, b, e, c, b, d, a, a, b]);
        let glb = model(vec![(vec![column("POSITION", &points)], ids)], json!({}));
        let ((points, faces), _) = nets(&glb, 400).unwrap().remove(0);
        assert_eq!(faces.len(), 1520 + 4);
        let mut used = HashSet::new();
        for [a, b, c] in &faces {
            for e in [(a, b), (b, c), (c, a)] {
                assert!(used.insert(e), "같은 쪽으로 두 번 지나는 모서리");
            }
        }
        assert!(points.len() > 762 + 5);
    }

    #[test]
    fn simple_objects_and_wrong_goals_are_refused() {
        for goal in [0, FEWEST - 1, MOST + 1] {
            assert!(nets(&smooth(20), goal).is_err());
        }
        let e = nets(&file("robot.glb"), 1000).unwrap_err();
        assert!(e.detail.unwrap().contains("단순한"));
        // 하나도 짜지 못했으면 똑같은 모델을 새 결과로 남기지 않는다.
        assert!(retopo(&smooth(20), &[None], &Cancel::default()).is_err());
        // 없는 점을 가리키는 답은 쓰지 않는다.
        let net = (vec![[0.0; 3]; 3], vec![[0, 1, 9]]);
        assert!(retopo(&smooth(20), &[Some(net)], &Cancel::default()).is_err());
    }

    #[test]
    fn tc_m07_05_the_new_faces_keep_the_shape_and_its_smoothness() {
        let glb = smooth(40);
        let made = weave(&glb, coarse(16));
        let info = probe("glb", &made, &|_| None).unwrap();
        assert_eq!(info.triangles, 960);
        // 빈 값이 남으면 화면이 모델을 그리지 못한다.
        assert!(
            !super::super::fit::parse(&made)
                .unwrap()
                .0
                .to_string()
                .contains("null")
        );
        assert_eq!(rules(&made), Vec::<String>::new());
        let drift = compare(&glb, &made).unwrap().unwrap();
        assert!(drift.max < 0.02 && drift.outline > 0.95, "{drift:?}");
        let points = read::<3>(&made, 0, "POSITION");
        let normals = read::<3>(&made, 0, "NORMAL");
        for (p, n) in points.iter().zip(normals) {
            let out = [p[0], p[1] - 1.0, p[2]];
            let same: f32 = (0..3).map(|k| out[k] * n[k]).sum();
            assert!(same > 0.99, "{p:?} {n:?}");
        }
    }

    #[test]
    fn colors_are_kept_at_the_points_and_come_back_as_a_texture() {
        // 위쪽 절반은 빨강, 아래쪽 절반은 파랑인 재질 둘.
        let (points, _, ids) = ball(40);
        let (faces, _) = ids.as_chunks::<3>();
        let up = |f: &&[u32; 3]| f.iter().map(|i| points[*i as usize][1]).sum::<f32>() > 3.0;
        let half = |top: bool| -> Vec<u32> {
            let own = faces.iter().filter(|f| up(f) == top);
            own.flatten().copied().collect()
        };
        let facing: Vec<_> = points.iter().map(|p| [p[0], p[1] - 1.0, p[2]]).collect();
        let columns = || vec![column("POSITION", &points), column("NORMAL", &facing)];
        let paint = |color: [f32; 4]| json!({ "pbrMetallicRoughness": { "baseColorFactor": color, "metallicFactor": 0 } });
        let more =
            json!({ "materials": [paint([1.0, 0.0, 0.0, 1.0]), paint([0.0, 0.0, 1.0, 1.0])] });
        let glb = model(
            vec![(columns(), half(true)), (columns(), half(false))],
            more,
        );
        let made = weave(&glb, coarse(16));
        let high = read::<3>(&made, 0, "POSITION");
        let low = read::<3>(&made, 1, "POSITION");
        assert!(high.iter().all(|p| p[1] > 0.8) && low.iter().all(|p| p[1] < 1.2));
        let json = json_of(&made);
        assert_eq!(json["materials"], json_of(&glb)["materials"]);

        let laid = unwrap(&made, &Cancel::default()).unwrap().0;
        let (_, told) = texture(&laid, &glb, 1024, &Cancel::default()).unwrap();
        assert!(told.missed < 0.01, "{told:?}");
        assert_eq!(told.from, 6240);
    }

    #[test]
    fn a_picture_becomes_colors_of_the_points() {
        // 왼쪽은 초록, 오른쪽은 흰색인 그림을 입힌 공.
        let mut png = std::io::Cursor::new(vec![]);
        let dot = |x, _| match x < 32 {
            true => image::Rgba([0, 255, 0, 255]),
            false => image::Rgba([255, 255, 255, 255]),
        };
        image::RgbaImage::from_fn(64, 64, dot)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let glb = smooth(40);
        let glb = edit(&glb, |json, rest| {
            let mut data = inside(json, rest).unwrap().to_vec();
            data.resize(data.len().next_multiple_of(4), 0);
            let view =
                json!({ "buffer": 0, "byteOffset": data.len(), "byteLength": png.get_ref().len() });
            data.extend(png.get_ref());
            let views = json["bufferViews"].as_array_mut().unwrap();
            views.push(view);
            json["images"] = json!([{ "mimeType": "image/png", "bufferView": views.len() - 1 }]);
            json["textures"] = json!([{ "source": 0 }]);
            json["materials"][0] = json!({
                "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } },
                "normalTexture": { "index": 0 },
            });
            *rest = put_back(json, data)?;
            Ok(())
        })
        .unwrap();
        let made = weave(&glb, coarse(16));
        let points = read::<3>(&made, 0, "POSITION");
        let colors = read::<4>(&made, 0, "COLOR_0");
        let mut seen = [0; 2];
        for (p, c) in points.iter().zip(colors) {
            // u는 z가 +인 쪽이 앞의 절반이다.
            if p[2].abs() > 0.2 {
                let white = usize::from(p[2] < 0.0);
                seen[white] += 1;
                let want = if white == 1 { 1.0 } else { 0.0 };
                assert!((c[0] - want).abs() < 0.05 && c[1] > 0.95, "{p:?} {c:?}");
            }
        }
        assert!(seen.iter().all(|n| *n > 100), "{seen:?}");
        let json = json_of(&made);
        assert!(!json.to_string().contains("Texture"), "{json}");
        assert!(json["images"].as_array().is_none_or(Vec::is_empty));
        assert_eq!(rules(&made), Vec::<String>::new());
    }

    #[test]
    fn bones_and_expressions_follow_the_surface() {
        // 높이에 따라 뼈 0에서 뼈 1로 옮겨 가고, 표정은 위로 갈수록 많이 움직인다.
        let (points, _, ids) = ball(40);
        let share = |p: &[f32; 3]| p[1] / 2.0;
        let weights: Vec<_> = points
            .iter()
            .map(|p| [1.0 - share(p), share(p), 0.0, 0.0])
            .collect();
        let moved: Vec<_> = points.iter().map(|p| [0.0, share(p), 0.0]).collect();
        let kind = json!({ "componentType": 5121, "type": "VEC4", "count": points.len() });
        let columns = vec![
            column("POSITION", &points),
            ("JOINTS_0", kind, [0, 1, 0, 0].repeat(points.len())),
            column("WEIGHTS_0", &weights),
            column("target POSITION", &moved),
        ];
        let glb = model(vec![(columns, ids)], json!({}));
        let made = weave(&glb, coarse(16));
        let (json, rest) = super::super::fit::parse(&made).unwrap();
        let data = inside(&json, rest).unwrap();
        let whole = gather(&json, data, 0, &json["meshes"][0]).unwrap().unwrap();
        let piece = &whole.pieces[0];
        let joints = piece
            .streams
            .iter()
            .find(|s| s.place.ends_with("JOINTS_0"))
            .unwrap();
        let points = piece.floats::<3>("/attributes/POSITION").unwrap();
        let weights = piece.floats::<4>("/attributes/WEIGHTS_0").unwrap();
        let moved = piece.floats::<3>("/targets/0/POSITION").unwrap();
        for i in 0..points.len() {
            let bones = own(piece, joints, i);
            let up: f32 = (0..4)
                .filter(|k| bones[*k] == 1)
                .map(|k| weights[i][k])
                .sum();
            let want = share(&points[i]);
            assert!((up - want).abs() < 0.02, "{up} {want}");
            assert!((weights[i].iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!((moved[i][1] - want).abs() < 0.02);
        }
    }

    #[test]
    fn a_material_is_never_lost() {
        // 아주 작은 단추는 새 면 가운데 어느 것도 가까이 있지 않다.
        let (points, _, ids) = ball(40);
        let button = [[0.0, 2.0, 0.0], [0.001, 2.0, 0.0], [0.0, 2.0, 0.001]];
        let glb = model(
            vec![
                (vec![column("POSITION", &points)], ids),
                (vec![column("POSITION", &button)], vec![0, 2, 1]),
            ],
            json!({}),
        );
        let made = weave(&glb, coarse(16));
        assert_eq!(read::<3>(&made, 1, "POSITION").len(), 3);
        assert_eq!(probe("glb", &made, &|_| None).unwrap().triangles, 961);
    }
}
