//! 모양을 지키며 면을 줄인다. 정점은 옮기지 않고 있던 것 가운데 남길 것만 고르므로 뼈의 가중치, 표정, 그림의
//! 자리가 그대로 맞는다.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use meshopt::SimplifyOptions;
use rayon::prelude::*;
use serde_json::{Value, json};
use studio_core::{AppError, Cancel, ErrorCode, Result};

use super::{
    HARMLESS, MAX_BYTES, Span, check,
    fit::{broken, compact, edit, inside, only_uses},
    open,
};

/// 목표보다 이만큼까지 많으면 맞춘 것으로 본다.
pub const NEAR: f64 = 0.05;
/// 이보다 단순한 물체는 되도록 줄이지 않는다.
pub(super) const SIMPLE: usize = 64;
/// 아주 작은 물체도 이만큼은 남긴다.
const LEAST: usize = 4;
/// 새 결함의 둘레를 남기며 다시 하는 횟수.
const TRIES: usize = 6;
/// 노멀과 UV가 모양에 견주어 얼마나 중요한가.
const WEIGHTS: [f32; 5] = [0.5, 0.5, 0.5, 1.0, 1.0];

/// 정점마다 있는 자료 하나.
pub(super) struct Stream {
    /// 조각 안에서 이 자료를 가리키는 자리.
    pub(super) place: String,
    /// 자료의 종류만 남긴 accessor.
    pub(super) kind: Value,
    pub(super) from: usize,
    pub(super) size: usize,
}

/// 재질이 같은 삼각형 묶음. 정점마다의 자료를 `rows`에 한 줄씩 잇는다.
pub(super) struct Piece {
    pub(super) at: usize,
    pub(super) streams: Vec<Stream>,
    pub(super) width: usize,
    pub(super) rows: Vec<u8>,
    pub(super) ids: Vec<u32>,
}

impl Piece {
    pub(super) fn count(&self) -> usize {
        self.rows.len() / self.width
    }

    /// `place`의 자료가 소수 `N`개로 되어 있으면 정점마다 준다.
    pub(super) fn floats<const N: usize>(&self, place: &str) -> Option<Vec<[f32; N]>> {
        let s = self.streams.iter().find(|s| s.place == place)?;
        (s.kind["componentType"] == 5126 && s.size == N * 4).then(|| {
            let rows = self.rows.chunks_exact(self.width);
            let row = |r: &[u8]| {
                let (each, _) = r[s.from..s.from + s.size].as_chunks::<4>();
                std::array::from_fn(|i| f32::from_le_bytes(each[i]))
            };
            rows.map(row).collect()
        })
    }
}

/// 메시 하나. 재질이 여럿이어도 이어서 줄여야 사이가 벌어지지 않는다.
pub(super) struct Whole {
    pub(super) at: usize,
    pub(super) pieces: Vec<Piece>,
    points: Vec<[f32; 3]>,
    looks: Vec<[f32; 5]>,
    pub(super) ids: Vec<u32>,
}

impl Whole {
    /// 파일에 적기만 할 메시. 줄일 때만 보는 것은 비워 둔다.
    pub(super) fn of(at: usize, pieces: Vec<Piece>, ids: Vec<u32>) -> Self {
        Self {
            at,
            pieces,
            points: vec![],
            looks: vec![],
            ids,
        }
    }

    /// 자리가 같은지 견주는 값.
    fn place(&self, i: u32) -> [u32; 3] {
        self.points[i as usize].map(f32::to_bits)
    }

    fn edge(&self, ends: &[u32; 2]) -> [[u32; 3]; 2] {
        let mut ends = ends.map(|i| self.place(i));
        ends.sort_unstable();
        ends
    }

    /// 재질이 다른 두 조각에 걸친 면의 점.
    fn across(&self, ids: &[u32]) -> Vec<u32> {
        let mut next = 0;
        let ends_at = self.pieces.iter().map(|p| {
            next += p.count() as u32;
            next
        });
        let ends_at: Vec<_> = ends_at.collect();
        let piece = |i: u32| ends_at.partition_point(|end| *end <= i);
        let (faces, _) = ids.as_chunks::<3>();
        let split = faces
            .iter()
            .filter(|f| f.iter().any(|i| piece(*i) != piece(f[0])));
        split.flatten().copied().collect()
    }
}

/// GLB의 면을 모두 합쳐 `triangles`개쯤으로 줄인다. 더 줄이면 모양이 깨지는 곳은 남기므로 목표보다 많을 수 있다.
pub fn reduce(glb: &[u8], triangles: u32, cancel: &Cancel) -> Result<Vec<u8>> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let before = open("glb", glb, &|_| None, false)?.info.triangles as usize;
    let goal = triangles as usize;
    if goal == 0 || goal >= before {
        return Err(bad("지금보다 적은 면 수를 골라 주세요"));
    }
    edit(glb, |json, rest| {
        let data = inside(json, rest)
            .ok_or_else(|| bad("모양이 파일 밖에 있거나 나뉘어 있는 GLB는 줄일 수 없습니다"))?;
        let mut wholes = vec![];
        for (at, mesh) in json["meshes"].as_array().into_iter().flatten().enumerate() {
            wholes.extend(gather(json, data, at, mesh)?);
        }
        let fixed = before - wholes.iter().map(size).sum::<usize>().min(before);
        let made = share_out(&wholes, goal.saturating_sub(fixed), cancel)?;
        let after = fixed + made.iter().map(|ids| ids.len() / 3).sum::<usize>();
        if after as f64 > before as f64 * (1.0 - NEAR) {
            return Err(bad("모양을 지키면서는 더 줄일 수 없는 모델입니다"));
        }
        let mut data = data.to_vec();
        for (whole, ids) in wholes.iter().zip(&made) {
            if ids.len() < whole.ids.len() {
                put(json, &mut data, whole, ids)?;
            }
        }
        *rest = put_back(json, data)?;
        // VRM은 그림과 뼈만 번호로 가리킨다.
        let safe = [&HARMLESS[..], &["VRM"]].concat();
        if only_uses(json, &safe) {
            compact(json, rest)?;
        }
        Ok(())
    })
}

pub(super) fn size(w: &Whole) -> usize {
    w.ids.len() / 3
}

/// 모두 합쳐 `goal`개쯤이 되도록 메시마다 같은 비율로 줄인다.
fn share_out(wholes: &[Whole], goal: usize, cancel: &Cancel) -> Result<Vec<Vec<u32>>> {
    let all: usize = wholes.iter().map(size).sum();
    let limit = (goal as f64 * (1.0 + NEAR)) as usize;
    let mut made: Vec<_> = wholes.iter().map(|w| w.ids.clone()).collect();
    let mut least = all;
    // 단순한 물체는 줄여도 가벼워지지 않고 모양만 상한다. 다른 것으로 모자랄 때만 줄인다.
    for floor in [SIMPLE, LEAST] {
        let mut share = goal as f64 / all.max(1) as f64;
        // 더 줄지 않는 물체가 있으면 나머지를 더 줄여 전체를 맞춘다.
        for _ in 0..4 {
            if least <= limit {
                return Ok(made);
            }
            cancel.check()?;
            let each = |w: &Whole| {
                let goal = (size(w) as f64 * share).round() as usize;
                simpler(w, goal.max(floor), cancel)
            };
            let next: Vec<_> = wholes.par_iter().map(each).collect::<Result<_>>()?;
            let total = next.iter().map(|ids| ids.len() / 3).sum();
            if total >= least {
                break;
            }
            (made, least) = (next, total);
            share *= goal as f64 / total as f64;
        }
    }
    Ok(made)
}

/// 메시의 삼각형을 모은다. 띠로 적었거나 읽을 수 없는 조각은 그대로 둔다.
pub(super) fn gather(json: &Value, data: &[u8], at: usize, mesh: &Value) -> Result<Option<Whole>> {
    let mut whole = Whole {
        at,
        pieces: vec![],
        points: vec![],
        looks: vec![],
        ids: vec![],
    };
    let pieces = mesh["primitives"].as_array().into_iter().flatten();
    for (at, p) in pieces.enumerate() {
        if p.get("mode").is_some_and(|m| m != 4) {
            continue;
        }
        let Some(piece) = read(json, data, at, p)? else {
            continue;
        };
        let Some(points) = piece.floats::<3>("/attributes/POSITION") else {
            continue;
        };
        if piece.ids.is_empty() || points.iter().flatten().any(|v| !v.is_finite()) {
            continue;
        }
        let facing = piece.floats::<3>("/attributes/NORMAL").unwrap_or_default();
        let uv = piece
            .floats::<2>("/attributes/TEXCOORD_0")
            .unwrap_or_default();
        let look = |i: usize| {
            let [x, y, z] = facing.get(i).copied().unwrap_or_default();
            let [u, v] = uv.get(i).copied().unwrap_or_default();
            [x, y, z, u, v].map(|v| if v.is_finite() { v } else { 0.0 })
        };
        let first = whole.points.len() as u32;
        whole.looks.extend((0..points.len()).map(look));
        whole.points.extend(points);
        whole.ids.extend(piece.ids.iter().map(|i| i + first));
        whole.pieces.push(piece);
    }
    Ok((!whole.pieces.is_empty()).then_some(whole))
}

/// 조각이 쓰는 정점의 자료를 모두 읽고, 모든 자료가 똑같은 정점은 하나로 합친다.
fn read(json: &Value, data: &[u8], at: usize, p: &Value) -> Result<Option<Piece>> {
    let add = |path: &str, of: &Value| -> Vec<(String, u64)> {
        let all = of.as_object().into_iter().flatten();
        all.filter_map(|(name, i)| Some((format!("{path}/{name}"), i.as_u64()?)))
            .collect()
    };
    let mut found = add("/attributes", &p["attributes"]);
    let targets = p["targets"].as_array().into_iter().flatten();
    for (i, target) in targets.enumerate() {
        found.extend(add(&format!("/targets/{i}"), target));
    }
    let Some(points) = found.iter().find(|(p, _)| p == "/attributes/POSITION") else {
        return Ok(None);
    };
    let count = json["accessors"][points.1 as usize]["count"].as_u64();
    let count = count.ok_or_else(broken)? as usize;
    let (mut streams, mut width, mut columns) = (vec![], 0, vec![]);
    for (place, i) in found {
        let (kind, size, bytes) = dense(json, data, i).ok_or_else(broken)?;
        if bytes.len() != count * size {
            return Err(broken());
        }
        streams.push(Stream {
            place,
            kind,
            from: width,
            size,
        });
        columns.push((size, bytes));
        width += size;
    }
    let ids: Vec<u32> = match p.get("indices").and_then(Value::as_u64) {
        None => (0..count as u32).collect(),
        Some(i) => {
            let (_, size, bytes) = dense(json, data, i).ok_or_else(broken)?;
            let number = |b: &[u8]| b.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b));
            bytes.chunks_exact(size).map(number).collect()
        }
    };
    let mut all = Vec::with_capacity(count * width);
    for i in 0..count {
        for (size, bytes) in &columns {
            all.extend(&bytes[i * size..(i + 1) * size]);
        }
    }
    let mut seen: HashMap<&[u8], u32> = HashMap::new();
    let (mut to, mut rows) = (vec![u32::MAX; count], vec![]);
    let mut kept = Vec::with_capacity(ids.len());
    for face in ids.as_chunks::<3>().0 {
        // 없는 정점을 쓰는 면은 보이지 않는다.
        if face.iter().any(|i| *i as usize >= count) {
            continue;
        }
        for i in face.map(|i| i as usize) {
            if to[i] == u32::MAX {
                let row = &all[i * width..(i + 1) * width];
                let next = seen.len() as u32;
                to[i] = *seen.entry(row).or_insert_with(|| {
                    rows.extend(row);
                    next
                });
            }
            kept.push(to[i]);
        }
    }
    Ok(Some(Piece {
        at,
        streams,
        width,
        rows,
        ids: kept,
    }))
}

/// accessor의 종류와, 하나의 크기와, 빈틈없이 이은 값.
fn dense(json: &Value, data: &[u8], index: u64) -> Option<(Value, usize, Vec<u8>)> {
    let a = json["accessors"].get(index as usize)?;
    let number = |v: &Value| v.as_u64().map(|n| n as usize);
    let bytes_of = |kind: &Value| match kind.as_u64()? {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    };
    let each = match a["type"].as_str()? {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => return None,
    };
    let size = bytes_of(&a["componentType"])? * each;
    let count = number(&a["count"])?;
    let total = count.checked_mul(size).filter(|n| *n as u64 <= MAX_BYTES)?;
    let part = |at: &Value| {
        let view = json["bufferViews"].get(number(&at["bufferView"])?)?;
        let from = number(&view["byteOffset"]).unwrap_or(0);
        let own = number(&at["byteOffset"]).unwrap_or(0);
        Some((data.get(from.checked_add(own)?..)?, view))
    };
    let mut out = vec![0; total];
    if a.get("bufferView").is_some() {
        let (from, view) = part(a)?;
        let step = number(&view["byteStride"]).unwrap_or(size);
        for (i, to) in out.chunks_exact_mut(size).enumerate() {
            let at = i.checked_mul(step)?;
            to.copy_from_slice(from.get(at..at.checked_add(size)?)?);
        }
    }
    // Blender는 표정처럼 거의 다 0인 자료를 달라지는 곳만 적는다.
    if let Some(sparse) = a.get("sparse") {
        let (ids, _) = part(&sparse["indices"])?;
        let (values, _) = part(&sparse["values"])?;
        let wide = bytes_of(&sparse["indices"]["componentType"])?;
        for i in 0..number(&sparse["count"])? {
            let id = ids.get(i * wide..(i + 1) * wide)?;
            let id = id.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b));
            let to = out.get_mut(id.checked_mul(size)?..)?.get_mut(..size)?;
            to.copy_from_slice(values.get(i * size..(i + 1) * size)?);
        }
    }
    let mut kind = a.clone();
    for key in ["bufferView", "byteOffset", "sparse", "count", "min", "max"] {
        kind.as_object_mut()?.remove(key);
    }
    Some((kind, size, out))
}

/// 삼각형을 `goal`개쯤으로 줄인다. 면이 셋 이상 만나는 모서리가 늘거나 재질 둘에 걸친 면이 생기면 그 둘레의 점을
/// 남기게 하고 다시 한다. 그래도 생기면 목표를 늘리고, 끝까지 안 되면 줄이지 않는다.
fn simpler(whole: &Whole, goal: usize, cancel: &Cancel) -> Result<Vec<u32>> {
    let now = whole.ids.len() / 3;
    let before = check::crowded(&whole.points, &whole.ids);
    let before: HashSet<_> = before
        .as_chunks::<2>()
        .0
        .iter()
        .map(|e| whole.edge(e))
        .collect();
    let (mut best, mut goal) = (whole.ids.clone(), goal);
    while goal < now && best.len() == whole.ids.len() {
        let limit = (goal as f64 * (1.0 + NEAR)) as usize;
        // 면마다 노멀이 갈라진 각진 모델은 갈라진 곳도 합쳐야 줄어든다.
        for options in [SimplifyOptions::None, SimplifyOptions::Permissive] {
            let mut kept = vec![false; whole.points.len()];
            for _ in 0..TRIES {
                cancel.check()?;
                let mut ids = meshopt::simplify_with_attributes_and_locks_decoder(
                    &whole.ids,
                    &whole.points,
                    whole.looks.as_flattened(),
                    &WEIGHTS,
                    size_of_val(&WEIGHTS),
                    &kept,
                    goal * 3,
                    f32::MAX,
                    options,
                    None,
                );
                keep_all(whole, &mut ids);
                let bad = check::crowded(&whole.points, &ids);
                let (edges, _) = bad.as_chunks::<2>();
                let mut bad = whole.across(&ids);
                if bad.is_empty() && edges.len() <= before.len() {
                    if ids.len() < best.len() {
                        best = ids;
                    }
                    break;
                }
                // 처음부터 있던 것까지 남기면 다른 곳이 그만큼 더 깎인다.
                let new = edges.iter().filter(|e| !before.contains(&whole.edge(e)));
                bad.extend(new.flatten());
                keep_around(whole, &bad, &mut kept);
            }
            if best.len() / 3 <= limit {
                break;
            }
        }
        goal += goal.div_ceil(2);
    }
    Ok(best)
}

/// `bad`의 점에 처음부터 닿아 있던 면의 점을 모두 남긴다. 자리가 같은 점은 한 점이다.
fn keep_around(whole: &Whole, bad: &[u32], kept: &mut [bool]) {
    let place = |i: &u32| whole.place(*i);
    let bad: HashSet<_> = bad.iter().map(place).collect();
    let (faces, _) = whole.ids.as_chunks::<3>();
    let near = faces
        .iter()
        .filter(|f| f.iter().any(|i| bad.contains(&place(i))));
    let near: HashSet<_> = near.flatten().map(place).collect();
    for (i, kept) in (0..).zip(kept) {
        *kept |= near.contains(&place(&i));
    }
}

/// 재질이 통째로 사라지면 색이 달라 보인다. 그 재질의 면은 처음 것을 그대로 쓴다.
fn keep_all(whole: &Whole, ids: &mut Vec<u32>) {
    let (mut first, mut from) = (0, 0);
    for piece in &whole.pieces {
        let next = first + piece.count() as u32;
        if !ids.iter().any(|i| (first..next).contains(i)) {
            ids.extend(&whole.ids[from..from + piece.ids.len()]);
        }
        (first, from) = (next, from + piece.ids.len());
    }
}

/// 줄인 면과, 그 면이 쓰는 정점의 자료를 파일에 적는다.
pub(super) fn put(json: &mut Value, data: &mut Vec<u8>, whole: &Whole, ids: &[u32]) -> Result<()> {
    let mut first = 0;
    for piece in &whole.pieces {
        let count = piece.count() as u32;
        let own = first..first + count;
        let (mut to, mut kept) = (vec![u32::MAX; count as usize], vec![]);
        let mut faces = vec![];
        for face in ids
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|f| own.contains(&f[0]))
        {
            for i in face {
                let i = i.checked_sub(first).filter(|i| *i < count);
                let i = i.ok_or_else(|| AppError::new(ErrorCode::Internal))?;
                let id = &mut to[i as usize];
                if *id == u32::MAX {
                    *id = kept.len() as u32;
                    kept.push(i as usize);
                }
                faces.push(*id);
            }
        }
        first += count;

        for s in &piece.streams {
            let row = |i: &usize| {
                let from = i * piece.width + s.from;
                &piece.rows[from..from + s.size]
            };
            let mut kind = s.kind.clone();
            kind["count"] = json!(kept.len());
            if s.place.ends_with("/POSITION") {
                let mut span = Span::default();
                for i in &kept {
                    let (each, _) = row(i).as_chunks::<4>();
                    if let [x, y, z] = each {
                        span.add([x, y, z].map(|b| f32::from_le_bytes(*b)));
                    }
                }
                if let Some((lo, hi)) = span.0 {
                    (kind["min"], kind["max"]) = (json!(lo), json!(hi));
                }
            }
            let index = push(json, data, kind, s.size, kept.iter().map(row));
            let p = &mut json["meshes"][whole.at]["primitives"][piece.at];
            *p.pointer_mut(&s.place).ok_or_else(broken)? = index;
        }
        // 번호의 가장 큰 값은 띠를 끊는 표시라 쓰지 않는다.
        let small = kept.len() < usize::from(u16::MAX);
        let (kind, size) = if small { (5123, 2) } else { (5125, 4) };
        let kind = json!({ "componentType": kind, "type": "SCALAR", "count": faces.len() });
        let faces: Vec<_> = faces.iter().map(|i| i.to_le_bytes()).collect();
        let index = push(json, data, kind, 0, faces.iter().map(|b| &b[..size]));
        let p = &mut json["meshes"][whole.at]["primitives"][piece.at];
        p["indices"] = index;
        // 압축한 옛 모양이 함께 들어 있으면 그쪽을 읽는 프로그램이 있다.
        if let Some(more) = p.get_mut("extensions").and_then(Value::as_object_mut) {
            more.remove("KHR_draco_mesh_compression");
        }
    }
    Ok(())
}

/// 덧붙인 내용을 파일에 다시 넣는다.
pub(super) fn put_back(json: &mut Value, mut data: Vec<u8>) -> Result<Cow<'static, [u8]>> {
    data.resize(data.len().next_multiple_of(4), 0);
    let len = u32::try_from(data.len()).map_err(|_| AppError::new(ErrorCode::LimitExceeded))?;
    json["buffers"][0]["byteLength"] = json!(len);
    Ok(Cow::Owned(
        [&len.to_le_bytes()[..], b"BIN\0", &data].concat(),
    ))
}

/// 자료를 덧붙이고 새 accessor의 번호를 준다. `size`가 있으면 정점마다의 자료라 4의 배수로 띄운다.
pub(super) fn push<'a>(
    json: &mut Value,
    data: &mut Vec<u8>,
    mut kind: Value,
    size: usize,
    rows: impl Iterator<Item = &'a [u8]>,
) -> Value {
    data.resize(data.len().next_multiple_of(4), 0);
    let from = data.len();
    let step = size.next_multiple_of(4);
    for (i, row) in rows.enumerate() {
        if size > 0 {
            data.resize(from + i * step, 0);
        }
        data.extend(row);
    }
    let mut view = json!({ "buffer": 0, "byteOffset": from, "byteLength": data.len() - from });
    if step != size {
        view["byteStride"] = json!(step);
    }
    let mut add = |name: &str, one: Value| {
        let all = json[name].as_array_mut();
        all.map_or(0, |all| {
            all.push(one);
            all.len() - 1
        })
    };
    kind["bufferView"] = json!(add("bufferViews", view));
    json!(add("accessors", kind))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::mesh::{compare, probe, validate};
    use studio_core::Category;

    /// 정점마다의 자료: 이름, 종류, 하나의 크기, 내용.
    pub(crate) type Column = (&'static str, Value, Vec<u8>);

    /// 조각마다 정점의 자료와 삼각형을 받아 메시 하나인 GLB를 만든다. 재질은 조각마다 다르다.
    pub(crate) fn model(pieces: Vec<(Vec<Column>, Vec<u32>)>, more: Value) -> Vec<u8> {
        let mut json = json!({
            "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }], "meshes": [{ "primitives": [] }], "materials": [],
            "accessors": [], "bufferViews": [], "buffers": [{ "byteLength": 0 }],
        });
        let mut data = vec![];
        for (columns, ids) in pieces {
            let mut p = json!({ "material": json["materials"].as_array().unwrap().len() });
            json["materials"].as_array_mut().unwrap().push(json!({}));
            for (place, mut kind, bytes) in columns {
                let n = kind["count"].as_u64().unwrap() as usize;
                let size = bytes.len() / n;
                if place.ends_with("POSITION") {
                    let mut span = Span::default();
                    let (all, _) = bytes.as_chunks::<4>();
                    let all: Vec<_> = all.iter().map(|b| f32::from_le_bytes(*b)).collect();
                    all.as_chunks::<3>().0.iter().for_each(|p| span.add(*p));
                    let (lo, hi) = span.0.unwrap();
                    (kind["min"], kind["max"]) = (json!(lo), json!(hi));
                }
                let i = push(&mut json, &mut data, kind, size, bytes.chunks(size));
                match place.strip_prefix("target ") {
                    Some(name) => p["targets"] = json!([{ name: i }]),
                    None => p["attributes"][place] = i,
                }
            }
            let kind = json!({ "componentType": 5125, "type": "SCALAR", "count": ids.len() });
            let ids: Vec<_> = ids.iter().map(|i| i.to_le_bytes()).collect();
            p["indices"] = push(&mut json, &mut data, kind, 0, ids.iter().map(|b| &b[..]));
            json["meshes"][0]["primitives"]
                .as_array_mut()
                .unwrap()
                .push(p);
        }
        json["buffers"][0]["byteLength"] = json!(data.len());
        for (key, value) in more.as_object().unwrap() {
            json[key] = value.clone();
        }
        let mut text = json.to_string();
        text.extend(std::iter::repeat_n(
            ' ',
            text.len().next_multiple_of(4) - text.len(),
        ));
        data.resize(data.len().next_multiple_of(4), 0);
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend((28 + text.len() as u32 + data.len() as u32).to_le_bytes());
        for (name, part) in [(b"JSON", text.as_bytes()), (b"BIN\0", &data)] {
            out.extend((part.len() as u32).to_le_bytes());
            out.extend(name);
            out.extend(part);
        }
        out
    }

    pub(crate) fn column<const N: usize>(name: &'static str, all: &[[f32; N]]) -> Column {
        let kind = json!({ "componentType": 5126, "type": format!("VEC{N}"), "count": all.len() });
        let bytes = all.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        (name, kind, bytes)
    }

    /// 지름이 2m인 공의 점과 면. 이음매의 점은 나뉘어 있다.
    pub(crate) fn ball(n: u32) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let (mut points, mut uv, mut ids) = (vec![], vec![], vec![]);
        for y in 0..=n {
            for x in 0..=n * 2 {
                let (u, v) = (x as f32 / (n * 2) as f32, y as f32 / n as f32);
                let (a, b) = ((x % (n * 2)) as f32 / n as f32, v);
                let (sin, cos) = (a * std::f32::consts::PI).sin_cos();
                // 극의 점은 모두 같은 자리여야 한다.
                let (r, up) = match y {
                    0 => (0.0, 1.0),
                    y if y == n => (0.0, -1.0),
                    _ => (b * std::f32::consts::PI).sin_cos(),
                };
                points.push([r * cos, up + 1.0, r * sin]);
                uv.push([u, v]);
                let (i, w) = (y * (n * 2 + 1) + x, n * 2 + 1);
                if y < n && x < n * 2 {
                    if y > 0 {
                        ids.extend([i, i + 1, i + w]);
                    }
                    if y + 1 < n {
                        ids.extend([i + 1, i + w + 1, i + w]);
                    }
                }
            }
        }
        (points, uv, ids)
    }

    pub(crate) fn smooth(n: u32) -> Vec<u8> {
        let (points, uv, ids) = ball(n);
        let facing: Vec<_> = points.iter().map(|p| [p[0], p[1] - 1.0, p[2]]).collect();
        let columns = vec![
            column("POSITION", &points),
            column("NORMAL", &facing),
            column("TEXCOORD_0", &uv),
        ];
        model(vec![(columns, ids)], json!({}))
    }

    fn faces(glb: &[u8]) -> u32 {
        probe("glb", glb, &|_| None).unwrap().triangles
    }

    fn less(glb: &[u8], to: u32) -> Vec<u8> {
        reduce(glb, to, &Cancel::default()).unwrap()
    }

    fn rules(glb: &[u8]) -> Vec<String> {
        let found = validate("glb", glb, &|_| None, Category::Prop, None).unwrap();
        found.into_iter().map(|f| f.rule_id).collect()
    }

    fn json_of(glb: &[u8]) -> Value {
        let mut out = Value::Null;
        edit(glb, |json, _| {
            out = json.clone();
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn tc_m07_04_the_goal_is_met_without_new_faults() {
        let glb = smooth(60);
        let before = faces(&glb);
        assert_eq!(rules(&glb), Vec::<String>::new());
        for part in [2, 4, 10, 20, 50] {
            let goal = before / part;
            let made = less(&glb, goal);
            let off = f64::from(faces(&made)) / f64::from(goal) - 1.0;
            assert!(off.abs() <= NEAR, "{part}: {off}");
            assert_eq!(rules(&made), Vec::<String>::new(), "{part}");
            // 쓰지 않게 된 정점까지 빠져야 파일이 작아진다.
            assert!(made.len() < glb.len() * 2 / part as usize, "{part}");
        }
    }

    #[test]
    fn tc_m07_10_the_drift_is_measured() {
        let glb = smooth(60);
        let drift = |to| compare(&glb, &less(&glb, to)).unwrap().unwrap();
        let (fine, rough) = (drift(faces(&glb) / 4), drift(200));
        assert!(fine.mean <= fine.p95 && fine.p95 <= fine.max, "{fine:?}");
        assert!(fine.max < 0.003 && fine.outline > 0.98, "{fine:?}");
        assert!(rough.mean > fine.mean * 3.0 && rough.outline < fine.outline);
        let same = compare(&glb, &glb).unwrap().unwrap();
        assert!(same.max < 1e-6 && same.outline == 1.0, "{same:?}");

        // 반지름을 1에서 0.9로 줄인 공은 어디서나 0.1m 떨어져 있다. 대각선은 2√3m다.
        let (points, _, ids) = ball(60);
        let small: Vec<_> = points
            .iter()
            .map(|p| [p[0] * 0.9, (p[1] - 1.0) * 0.9 + 1.0, p[2] * 0.9])
            .collect();
        let small = model(vec![(vec![column("POSITION", &small)], ids)], json!({}));
        let drift = compare(&glb, &small).unwrap().unwrap();
        let want = 0.1 / 12.0_f64.sqrt();
        assert!((drift.mean - want).abs() < want * 0.02, "{drift:?}");
        assert!((drift.outline - 0.81).abs() < 0.01, "{drift:?}");
    }

    #[test]
    fn a_big_backdrop_does_not_hide_a_broken_object() {
        let beside = |r: f32| {
            let (points, _, ids) = ball(40);
            let points: Vec<_> = points
                .iter()
                .map(|p| [p[0] * r, (p[1] - 1.0) * r + 1.0, p[2] * r])
                .collect();
            let wall = [
                [-20.0, 0.0, -2.0],
                [20.0, 0.0, -2.0],
                [20.0, 40.0, -2.0],
                [-20.0, 40.0, -2.0],
            ];
            let pieces = vec![
                (vec![column("POSITION", &wall)], vec![0, 1, 2, 0, 2, 3]),
                (vec![column("POSITION", &points)], ids),
            ];
            let mesh = |i: u32| json!({ "primitives": [{ "attributes": { "POSITION": i }, "indices": i + 1 }] });
            let more = json!({
                "scenes": [{ "nodes": [0, 1] }], "nodes": [{ "mesh": 0 }, { "mesh": 1 }],
                "meshes": [mesh(0), mesh(2)],
            });
            model(pieces, more)
        };
        let whole = beside(1.0);
        let drift = compare(&whole, &beside(0.9)).unwrap().unwrap();
        assert!((drift.outline - 0.81).abs() < 0.02, "{drift:?}");
        // 옆에서 보면 선이 되는 판은 그 방향에서 잴 것이 없다.
        assert_eq!(compare(&whole, &whole).unwrap().unwrap().outline, 1.0);
    }

    #[test]
    fn materials_stay_joined() {
        // 위아래의 재질이 다른 공. 따로 줄이면 사이가 벌어진다.
        let (points, uv, ids) = ball(40);
        let half = ids.len() / 6 * 3;
        let part = |ids: &[u32]| {
            let columns = vec![column("POSITION", &points), column("TEXCOORD_0", &uv)];
            (columns, ids.to_vec())
        };
        let glb = model(vec![part(&ids[..half]), part(&ids[half..])], json!({}));
        assert_eq!(rules(&glb), Vec::<String>::new());
        let made = less(&glb, faces(&glb) / 8);
        assert_eq!(rules(&made), Vec::<String>::new());
        let pieces = &json_of(&made)["meshes"][0]["primitives"];
        assert_eq!(
            (&pieces[0]["material"], &pieces[1]["material"]),
            (&json!(0), &json!(1))
        );
        let count = |p: &Value| {
            json_of(&made)["accessors"][p["indices"].as_u64().unwrap() as usize]["count"].as_u64()
        };
        let (a, b) = (count(&pieces[0]).unwrap(), count(&pieces[1]).unwrap());
        assert!(a.min(b) * 3 > a.max(b), "{a} {b}");
    }

    #[test]
    fn a_material_is_never_lost() {
        // 큰 공에 다른 재질로 붙은 삼각형 하나.
        let (points, _, ids) = ball(40);
        let dot = [[3.0, 0.0, 0.0], [3.01, 0.0, 0.0], [3.0, 0.01, 0.0]];
        let glb = model(
            vec![
                (vec![column("POSITION", &points)], ids),
                (vec![column("POSITION", &dot)], vec![0, 1, 2]),
            ],
            json!({}),
        );
        let made = json_of(&less(&glb, 100));
        let last = made["meshes"][0]["primitives"][1]["indices"]
            .as_u64()
            .unwrap();
        assert_eq!(made["accessors"][last as usize]["count"], 3);
    }

    #[test]
    fn weights_and_expressions_follow_their_points() {
        let (points, _, ids) = ball(30);
        // 자리로 값을 정해 두면, 줄인 뒤에도 짝이 맞는지 알 수 있다.
        let weights: Vec<_> = points
            .iter()
            .map(|p| [p[1] / 2.0, 1.0 - p[1] / 2.0, 0.0, 0.0])
            .collect();
        let smile: Vec<_> = points.iter().map(|p| [0.0, p[1] * 0.1, 0.0]).collect();
        let n = points.len();
        let joints = (0..n).flat_map(|_| [0_u8, 1, 0, 0]).collect();
        // 색은 세 바이트라 정점마다 한 바이트를 비워 두어야 한다.
        let color = points
            .iter()
            .flat_map(|p| [(p[1] * 100.0) as u8, 1, 2])
            .collect();
        let columns = vec![
            column("POSITION", &points),
            (
                "JOINTS_0",
                json!({ "componentType": 5121, "type": "VEC4", "count": n }),
                joints,
            ),
            column("WEIGHTS_0", &weights),
            (
                "COLOR_0",
                json!({ "componentType": 5121, "type": "VEC3", "normalized": true, "count": n }),
                color,
            ),
            column("target POSITION", &smile),
        ];
        let more = json!({
            "nodes": [{ "mesh": 0, "skin": 0 }, { "children": [2] }, {}],
            "scenes": [{ "nodes": [0, 1] }],
            "skins": [{ "joints": [1, 2] }],
        });
        let glb = model(vec![(columns, ids)], more);
        let made = less(&glb, faces(&glb) / 5);
        assert_eq!(probe("glb", &made, &|_| None).unwrap().bones, 2);
        edit(&made, |json, rest| {
            let data = inside(json, rest).unwrap();
            let p = &json["meshes"][0]["primitives"][0];
            let piece = read(json, data, 0, p)?.unwrap();
            let points = piece.floats::<3>("/attributes/POSITION").unwrap();
            assert!(points.len() < 500);
            let weights = piece.floats::<4>("/attributes/WEIGHTS_0").unwrap();
            let smile = piece.floats::<3>("/targets/0/POSITION").unwrap();
            let color = piece
                .streams
                .iter()
                .find(|s| s.place.ends_with("COLOR_0"))
                .unwrap();
            assert_eq!((color.size, &color.kind["normalized"]), (3, &json!(true)));
            for (i, p) in points.iter().enumerate() {
                assert_eq!(weights[i][0], p[1] / 2.0);
                assert_eq!(smile[i][1], p[1] * 0.1);
                assert_eq!(
                    piece.rows[i * piece.width + color.from],
                    (p[1] * 100.0) as u8
                );
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn numbers_written_only_where_they_change_are_read() {
        // 표정은 달라지는 점만 적혀 있다: 1번 점이 (0, 5, 0)만큼 움직인다.
        let mut data = vec![1_u8, 0, 0, 0];
        data.extend([0.0_f32, 5.0, 0.0].iter().flat_map(|v| v.to_le_bytes()));
        let json = json!({
            "accessors": [{ "componentType": 5126, "type": "VEC3", "count": 3, "sparse": { "count": 1,
                "indices": { "bufferView": 0, "componentType": 5121 }, "values": { "bufferView": 1 } } }],
            "bufferViews": [{ "byteLength": 1 }, { "byteOffset": 4, "byteLength": 12 }],
        });
        let (kind, size, all) = dense(&json, &data, 0).unwrap();
        assert_eq!((size, kind.get("sparse")), (12, None));
        let (all, _) = all.as_chunks::<4>();
        let all: Vec<_> = all.iter().map(|b| f32::from_le_bytes(*b)).collect();
        assert_eq!(all, [0.0, 0.0, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(dense(&json, &data[..8], 0).is_none());
    }

    #[test]
    fn hard_edges_can_be_reduced_too() {
        // 면마다 점이 따로 있는 각진 공. 이어진 곳이 하나도 없어 보인다.
        let (points, _, ids) = ball(40);
        let points: Vec<_> = ids.iter().map(|i| points[*i as usize]).collect();
        let (faces_of, _) = points.as_chunks::<3>();
        let facing: Vec<_> = faces_of
            .iter()
            .flat_map(|t| [[0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0); 3])
            .collect();
        let columns = vec![column("POSITION", &points), column("NORMAL", &facing)];
        let glb = model(
            vec![(columns, (0..points.len() as u32).collect())],
            json!({}),
        );
        let goal = faces(&glb) / 4;
        let made = less(&glb, goal);
        assert!(
            f64::from(faces(&made)) <= f64::from(goal) * (1.0 + NEAR),
            "{}",
            faces(&made)
        );
        assert_eq!(rules(&made), Vec::<String>::new());
    }

    #[test]
    fn repeated_points_are_written_once() {
        // 면마다 점을 따로 적었지만 내용은 같은 공.
        let (points, _, ids) = ball(20);
        let points: Vec<_> = ids.iter().map(|i| points[*i as usize]).collect();
        let ids = (0..points.len() as u32).collect();
        let glb = model(vec![(vec![column("POSITION", &points)], ids)], json!({}));
        let info = probe("glb", &less(&glb, faces(&glb) / 2), &|_| None).unwrap();
        assert!(info.vertices < info.triangles, "{info:?}");
    }

    #[test]
    fn a_result_with_new_faults_is_not_used() {
        // 크게 줄이면 납작해진 곳에서 면 셋이 한 모서리에 만나기도 한다.
        for n in (8..48).step_by(4) {
            let (points, uv, ids) = ball(n);
            let whole = Whole {
                at: 0,
                pieces: vec![],
                looks: uv.iter().map(|[u, v]| [0.0, 0.0, 0.0, *u, *v]).collect(),
                points,
                ids,
            };
            for goal in (16..64).step_by(2) {
                let ids = simpler(&whole, goal, &Cancel::default()).unwrap();
                assert!(check::crowded(&whole.points, &ids).is_empty(), "{n} {goal}");
                // 그렇다고 통째로 포기하지도 않는다.
                assert!(ids.len() / 3 <= goal * 2, "{n} {goal} {}", ids.len() / 3);
            }
        }
    }

    #[test]
    fn hard_edges_with_many_materials_stay_joined() {
        // 면마다 점이 따로 있고, 띠마다 재질이 다른 공.
        let (points, _, ids) = ball(32);
        let (faces_of, _) = ids.as_chunks::<3>();
        let pieces = faces_of.chunks(faces_of.len().div_ceil(8)).map(|part| {
            let at = |f: &[u32; 3]| f.map(|i| points[i as usize]);
            let own: Vec<_> = part.iter().flat_map(at).collect();
            let middle = |t: [[f32; 3]; 3]| [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            let facing: Vec<_> = part.iter().flat_map(|f| [middle(at(f)); 3]).collect();
            let ids = (0..own.len() as u32).collect();
            (
                vec![column("POSITION", &own), column("NORMAL", &facing)],
                ids,
            )
        });
        let glb = model(pieces.collect(), json!({}));
        let old = rules(&glb);
        for part in [2, 4, 10] {
            let made = less(&glb, faces(&glb) / part);
            assert_eq!(rules(&made), old, "{part}");
        }
    }

    #[test]
    fn a_simple_object_beside_a_heavy_one_is_left_alone() {
        let whole = |n: u32, at: usize| {
            let (points, uv, ids) = ball(n);
            let looks = uv.iter().map(|[u, v]| [0.0, 0.0, 0.0, *u, *v]).collect();
            let pieces = vec![];
            Whole {
                at,
                pieces,
                points,
                looks,
                ids,
            }
        };
        let all = [whole(40, 0), whole(4, 1)];
        let sizes = |goal| -> Vec<_> {
            let made = share_out(&all, goal, &Cancel::default()).unwrap();
            made.iter().map(|ids| ids.len() / 3).collect()
        };
        assert_eq!(all[1].ids.len() / 3, 48);
        let made = sizes(600);
        assert_eq!(made[1], 48);
        assert!((540..=582).contains(&made[0]), "{made:?}");
        // 그것까지 줄여야 할 때만 줄인다.
        assert!(sizes(40)[1] < 48);
    }

    #[test]
    fn a_wrong_goal_or_a_simple_model_is_refused() {
        let glb = smooth(8);
        for goal in [0, faces(&glb), u32::MAX] {
            let e = reduce(&glb, goal, &Cancel::default()).unwrap_err();
            assert!(e.detail.unwrap().contains("적은"), "{goal}");
        }
        let one = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        let glb = model(
            vec![(vec![column("POSITION", &one)], vec![0, 1, 2, 2, 1, 3])],
            json!({}),
        );
        let e = reduce(&glb, 1, &Cancel::default()).unwrap_err();
        assert!(e.detail.unwrap().contains("더 줄일 수 없는"));
    }

    #[test]
    fn unknown_extensions_keep_their_numbers() {
        let mut names = vec![];
        for name in ["VRM", "MY_numbers"] {
            let (points, _, ids) = ball(20);
            let columns = vec![column("POSITION", &points)];
            let glb = model(vec![(columns, ids)], json!({ "extensionsUsed": [name] }));
            let made = less(&glb, faces(&glb) / 4);
            assert_eq!(rules(&made), Vec::<String>::new());
            names.push(json_of(&made)["accessors"].as_array().unwrap().len());
        }
        assert_eq!(names, [2, 4]);
    }
}
