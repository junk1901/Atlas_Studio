//! 모델을 표준 좌표로 맞춘다. 모양과 동작은 건드리지 않고, 장면 맨 위에 옮기고 돌리고 키우는 노드를 하나 더한다.
//! 필요 없는 물체는 그 물체만 쓰던 재질과 그림까지 함께 뺀다.

use std::borrow::Cow;

use serde_json::{Value, json};
use studio_core::{AppError, ErrorCode, ModelNormalize, Result, recipe::UpAxis};

use super::{HARMLESS, open};

/// 긴 변의 이만큼까지는 어긋나도 맞은 것으로 본다.
const SLACK: f64 = 1e-5;

/// `without`의 물체를 빼고 GLB를 표준 좌표로 맞춘다. 뺄 것이 없고 이미 맞으면 `None`이다.
pub fn normalize(glb: &[u8], to: &ModelNormalize) -> Result<Option<Vec<u8>>> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    if !(1e-6..=1e6).contains(&to.scale) || !to.turn.is_multiple_of(90) || to.turn >= 360 {
        return Err(bad("크기나 각도가 올바르지 않습니다"));
    }
    let less = (!to.without.is_empty()).then(|| drop_objects(glb, &to.without));
    let less = less.transpose()?;
    let glb = less.as_deref().unwrap_or(glb);
    let (lo, hi) = open("glb", glb, &|_| None, false)?
        .span
        .0
        .ok_or_else(|| bad("모델의 크기를 잴 수 없습니다"))?;
    let turned = |p: [f32; 3]| {
        let [x, y, z] = p.map(f64::from);
        let [x, y, z] = match to.up {
            UpAxis::Y => [x, y, z],
            UpAxis::Z => [x, z, -y],
        };
        let [x, z] = match to.turn {
            90 => [z, -x],
            180 => [-x, -z],
            270 => [-z, x],
            _ => [x, z],
        };
        [x, y, z].map(|v| v * to.scale)
    };
    // 90도씩만 돌리므로 상자의 두 꼭짓점만 옮겨도 정확하다.
    let (a, b) = (turned(lo), turned(hi));
    let middle = |i: usize| -(a[i] + b[i]) / 2.0;
    let center = |i| if to.center { middle(i) } else { 0.0 };
    let shift = [center(0), -a[1].min(b[1]), center(2)];
    let side = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
    let still = to.scale == 1.0 && to.up == UpAxis::Y && to.turn == 0;
    if still && shift.iter().all(|v| v.abs() <= side * SLACK) {
        return Ok(less);
    }

    let (sin, cos) = (f64::from(to.turn) / 2.0).to_radians().sin_cos();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let rotation = match to.up {
        UpAxis::Y => [0.0, sin, 0.0, cos],
        UpAxis::Z => [-cos * half, sin * half, sin * half, cos * half],
    };
    let scale = [to.scale; 3];
    let node = json!({
        "name": "root", "translation": shift, "rotation": rotation, "scale": scale,
    });
    Ok(Some(on_top(glb, node)?))
}

/// `keep`번째 동작만 남긴 GLB. Blender는 가져오면서 첫 동작의 자세를 취하므로, 그릴 것만 넘긴다.
pub fn only_clip(glb: &[u8], keep: Option<u32>) -> Result<Vec<u8>> {
    edit(glb, |json, _| {
        let all = json.as_object_mut().ok_or_else(broken)?;
        let clips = all.remove("animations");
        if let Some(i) = keep {
            let clip = clips
                .as_ref()
                .and_then(|c| c.get(i as usize))
                .ok_or_else(|| AppError::new(ErrorCode::NoAnimation))?;
            all.insert("animations".into(), json!([clip]));
        }
        Ok(())
    })
}

/// 장면의 모든 것을 `node` 아래에 넣는다.
fn on_top(glb: &[u8], mut node: Value) -> Result<Vec<u8>> {
    edit(glb, |json, _| {
        // 다른 장면이 같은 노드를 쓰면 부모가 둘이 된다.
        if json["scenes"].as_array().is_none_or(|s| s.len() != 1) {
            return Err(AppError::new(ErrorCode::FormatUnsupported)
                .with_detail("장면이 하나인 파일만 맞출 수 있습니다"));
        }
        let nodes = json["nodes"].as_array_mut().ok_or_else(broken)?;
        let top = nodes.len();
        nodes.push(Value::Null);
        let scene = &mut json["scenes"][0]["nodes"];
        node["children"] = std::mem::replace(scene, json!([top]));
        json["nodes"][top] = node;
        Ok(())
    })
}

/// 번호로 가리키는 자리마다 부른다.
pub(super) type Visit<'a> = &'a mut dyn FnMut(&mut Value);

/// `of[name]`의 하나하나. 없으면 비어 있다.
pub(super) fn each<'a>(of: &'a mut Value, name: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = of.get_mut(name).and_then(Value::as_array_mut);
    list.into_iter().flatten()
}

/// `of[name]`의 값마다. 이름은 버린다.
fn values<'a>(of: &'a mut Value, name: &str) -> impl Iterator<Item = &'a mut Value> {
    let map = of.get_mut(name).and_then(Value::as_object_mut);
    map.into_iter().flat_map(|m| m.values_mut())
}

/// `nodes`의 차례로 적은 물체를 뺀다. 뼈나 다른 물체가 매달려 있을 수 있어 노드는 남기고 모양만 뗀다.
fn drop_objects(glb: &[u8], without: &[u32]) -> Result<Vec<u8>> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    edit(glb, |json, rest| {
        for i in without {
            let node = json.get_mut("nodes").and_then(|n| n.get_mut(*i as usize));
            let node = node.and_then(Value::as_object_mut);
            let node = node.filter(|n| n.contains_key("mesh"));
            let node = node.ok_or_else(|| bad("뺄 물체가 모델에 없습니다"))?;
            for key in ["mesh", "skin", "weights"] {
                node.remove(key);
            }
        }
        if !each(json, "nodes").any(|n| n.get("mesh").is_some()) {
            return Err(bad("남는 물체가 없습니다"));
        }
        // 표정을 움직이던 동작은 갈 곳이 없다.
        for clip in each(json, "animations") {
            if let Some(Value::Array(channels)) = clip.get_mut("channels") {
                channels.retain(|c| {
                    let to = &c["target"];
                    let gone = to["node"]
                        .as_u64()
                        .is_some_and(|n| without.iter().any(|w| u64::from(*w) == n));
                    !(gone && to["path"] == "weights")
                });
            }
        }
        if let Some(Value::Array(clips)) = json.get_mut("animations") {
            clips.retain(|c| c["channels"].as_array().is_none_or(|c| !c.is_empty()));
            if clips.is_empty() {
                json.as_object_mut().map(|j| j.remove("animations"));
            }
        }
        // 번호를 바꾸지 않으면 쓰지 않는 자료가 남을 뿐이다.
        if only_uses(json, &HARMLESS) {
            shrink(json, rest)?;
        }
        Ok(())
    })
}

/// 아무도 쓰지 않는 메시, 재질, 그림과 그 자료를 없앤다.
pub(super) fn shrink(json: &mut Value, rest: &mut Cow<'_, [u8]>) -> Result<()> {
    for clip in each(json, "animations") {
        keep_used(clip, "samplers", |clip, visit| {
            each(clip, "channels").for_each(|c| index(c, "sampler", visit));
        });
    }
    for name in [
        "meshes",
        "skins",
        "materials",
        "textures",
        "samplers",
        "images",
    ] {
        keep_used(json, name, |json, visit| refs(json, name, visit));
    }
    compact(json, rest)
}

/// 파일 전체에서 `list`의 것을 번호로 가리키는 자리마다 `visit`을 부른다.
pub(super) fn refs(json: &mut Value, list: &str, visit: Visit<'_>) {
    /// 확장까지 포함해, 재질이 그림을 가리키는 자리의 이름은 모두 `Texture`로 끝난다.
    fn textures(of: &mut Value, visit: Visit<'_>) {
        for (key, value) in of.as_object_mut().into_iter().flatten() {
            if key.ends_with("Texture") {
                index(value, "index", visit);
            } else if key != "extras" {
                textures(value, visit);
            }
        }
    }
    match list {
        "nodes" => {
            each(json, "nodes").for_each(|n| each(n, "children").for_each(&mut *visit));
            each(json, "scenes").for_each(|s| each(s, "nodes").for_each(&mut *visit));
            for skin in each(json, "skins") {
                each(skin, "joints").for_each(&mut *visit);
                index(skin, "skeleton", visit);
            }
        }
        "meshes" => each(json, "nodes").for_each(|n| index(n, "mesh", visit)),
        "skins" => each(json, "nodes").for_each(|n| index(n, "skin", visit)),
        "materials" => {
            for p in primitives(json) {
                index(p, "material", visit);
                if let Some(more) = p.pointer_mut("/extensions/KHR_materials_variants") {
                    each(more, "mappings").for_each(|m| index(m, "material", visit));
                }
            }
        }
        "textures" => {
            each(json, "materials").for_each(|m| textures(m, visit));
            // VRM의 작은 소개 그림
            json.pointer_mut("/extensions/VRM/meta/texture")
                .into_iter()
                .for_each(visit);
        }
        "samplers" => each(json, "textures").for_each(|t| index(t, "sampler", visit)),
        "images" => {
            for t in each(json, "textures") {
                index(t, "source", visit);
                values(t, "extensions").for_each(|e| index(e, "source", visit));
            }
            json.pointer_mut("/extensions/VRMC_vrm/meta/thumbnailImage")
                .into_iter()
                .for_each(visit);
        }
        "accessors" => {
            for p in primitives(json) {
                index(p, "indices", visit);
                values(p, "attributes").for_each(&mut *visit);
                for target in each(p, "targets") {
                    let target = target.as_object_mut().into_iter();
                    target.for_each(|t| t.values_mut().for_each(&mut *visit));
                }
            }
            each(json, "skins").for_each(|s| index(s, "inverseBindMatrices", visit));
            for sampler in each(json, "animations").flat_map(|a| each(a, "samplers")) {
                index(sampler, "input", visit);
                index(sampler, "output", visit);
            }
        }
        "bufferViews" => {
            for a in each(json, "accessors") {
                index(a, "bufferView", visit);
                values(a, "sparse").for_each(|s| index(s, "bufferView", visit));
            }
            each(json, "images").for_each(|i| index(i, "bufferView", visit));
        }
        _ => {}
    }
}

fn index(of: &mut Value, name: &str, visit: Visit<'_>) {
    of.get_mut(name).into_iter().for_each(visit);
}

fn primitives(json: &mut Value) -> impl Iterator<Item = &mut Value> {
    each(json, "meshes").flat_map(|m| each(m, "primitives"))
}

/// 모르는 확장이 번호로 무언가를 가리킬 수 있다. `safe`로 시작하는 것만 쓰면 번호를 바꿔도 된다.
pub(super) fn only_uses(json: &mut Value, safe: &[&str]) -> bool {
    each(json, "extensionsUsed").all(|e| {
        let name = e.as_str().unwrap_or_default();
        safe.iter().any(|s| name.starts_with(s))
    })
}

/// 파일 안에 하나로 든 내용. 여럿으로 나뉘었거나 밖에 있으면 없다. 앞의 8바이트는 길이와 이름이다.
pub(super) fn inside<'a>(json: &Value, rest: &'a [u8]) -> Option<&'a [u8]> {
    let buffers = json["buffers"].as_array()?;
    let (head, data) = rest.split_at_checked(8)?;
    let one = buffers.len() == 1 && buffers[0].get("uri").is_none();
    (one && head.ends_with(b"BIN\0")).then_some(data)
}

/// 아무도 쓰지 않는 자료를 없애고 내용을 다시 잇는다.
pub(super) fn compact(json: &mut Value, rest: &mut Cow<'_, [u8]>) -> Result<()> {
    for name in ["accessors", "bufferViews"] {
        keep_used(json, name, |json, visit| refs(json, name, visit));
    }

    // 내용이 파일 안에 하나로 있을 때만 줄인다.
    let Some(data) = inside(json, rest) else {
        return Ok(());
    };
    let mut parts = vec![];
    for view in each(json, "bufferViews") {
        let number = |name: &str| view.get(name).map_or(Some(0), Value::as_u64);
        let (from, len) = number("byteOffset")
            .zip(number("byteLength"))
            .ok_or_else(broken)?;
        let part = data
            .get(from as usize..)
            .and_then(|d| d.get(..len as usize));
        parts.push(part.ok_or_else(broken)?);
    }
    // 여러 곳이 같은 자료를 겹쳐 쓰는 파일은 따로 떼면 오히려 커진다.
    let size = |part: &&[u8]| part.len().next_multiple_of(4);
    let total: usize = parts.iter().map(size).sum();
    if total > data.len() {
        return Ok(());
    }
    let mut kept = Vec::with_capacity(8 + total);
    kept.extend((total as u32).to_le_bytes());
    kept.extend(b"BIN\0");
    for (view, part) in each(json, "bufferViews").zip(parts) {
        view["byteOffset"] = json!(kept.len() - 8);
        kept.extend(part);
        kept.resize(kept.len().next_multiple_of(4), 0);
    }
    json["buffers"][0]["byteLength"] = json!(total);
    *rest = Cow::Owned(kept);
    Ok(())
}

/// `refs`가 찾아 주는 번호로 쓰인 것만 `of[name]`에 남기고 번호를 다시 매긴다.
pub(super) fn keep_used(of: &mut Value, name: &str, refs: impl Fn(&mut Value, Visit<'_>)) {
    let Some(Value::Array(mut all)) = of.as_object_mut().and_then(|o| o.remove(name)) else {
        return;
    };
    let mut used = vec![false; all.len()];
    let place = |v: &Value| v.as_u64().and_then(|i| usize::try_from(i).ok());
    refs(of, &mut |v| {
        if let Some(used) = place(v).and_then(|i| used.get_mut(i)) {
            *used = true;
        }
    });
    let mut next = 0;
    let to: Vec<u32> = used
        .iter()
        .map(|used| {
            let now = next;
            next += u32::from(*used);
            now
        })
        .collect();
    refs(of, &mut |v| {
        if let Some(to) = place(v).and_then(|i| to.get(i)) {
            *v = json!(to);
        }
    });
    let mut used = used.into_iter();
    all.retain(|_| used.next() == Some(true));
    // 빈 목록은 규격에 어긋난다.
    if !all.is_empty() {
        of[name] = Value::Array(all);
    }
}

pub(super) fn broken() -> AppError {
    AppError::new(ErrorCode::FileTruncated)
}

/// GLB의 정보와, 모양과 그림이 든 뒷부분. 뒷부분은 조각의 머리까지 통째로 준다.
pub(super) fn parse(glb: &[u8]) -> Result<(Value, &[u8])> {
    let len = glb
        .get(12..)
        .and_then(|b| b.first_chunk())
        .ok_or_else(broken)?;
    let end = 20 + u32::from_le_bytes(*len) as usize;
    let text = glb.get(20..end).ok_or_else(broken)?;
    let json = serde_json::from_slice(text).map_err(|e| broken().with_detail(e))?;
    Ok((json, &glb[end..]))
}

/// 빈 값을 뺀다. 없는 칸을 고치려고 들여다보면 빈 값이 생기는데, glTF에는 빈 값을 쓸 수 없어 읽지 못하는 프로그램이 있다.
fn drop_null(value: &mut Value) {
    match value {
        Value::Object(all) => {
            all.retain(|_, v| !v.is_null());
            all.values_mut().for_each(drop_null);
        }
        Value::Array(all) => all.iter_mut().for_each(drop_null),
        _ => {}
    }
}

/// GLB의 정보를 고친다.
pub(super) fn edit(
    glb: &[u8],
    change: impl FnOnce(&mut Value, &mut Cow<'_, [u8]>) -> Result<()>,
) -> Result<Vec<u8>> {
    let (mut json, rest) = parse(glb)?;
    let mut rest = Cow::Borrowed(rest);
    change(&mut json, &mut rest)?;
    drop_null(&mut json);

    let mut text = json.to_string();
    text.extend(std::iter::repeat_n(
        ' ',
        text.len().next_multiple_of(4) - text.len(),
    ));
    let size = |n: usize| {
        u32::try_from(n)
            .map(u32::to_le_bytes)
            .map_err(|_| AppError::new(ErrorCode::LimitExceeded))
    };
    let total = size(20 + text.len() + rest.len())?;
    Ok([
        &glb[..8],
        &total,
        &size(text.len())?,
        b"JSON",
        text.as_bytes(),
        &rest,
    ]
    .concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::probe;

    const KEEP: ModelNormalize = ModelNormalize {
        scale: 1.0,
        up: UpAxis::Y,
        turn: 0,
        center: true,
        blender: None,
        lost: vec![],
        skipped: vec![],
        without: vec![],
    };

    /// 점 네 개로 된 모델. 코가 앞(+Z)으로 나와 있어 어디를 보는지 알 수 있다.
    const PERSON: [[f32; 3]; 4] = [
        [-0.3, 0.0, -0.1],
        [0.5, 0.2, -0.1],
        [0.1, 1.7, 0.0],
        [0.1, 1.5, 0.3],
    ];

    fn glb(points: [[f32; 3]; 4], more: &str) -> Vec<u8> {
        let mut data: Vec<u8> = points
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        data.extend([0_u16, 1, 2, 0, 1, 3].iter().flat_map(|i| i.to_le_bytes()));
        let edge = |f: fn(f32, f32) -> f32| {
            let all = points
                .into_iter()
                .reduce(|a, b| [0, 1, 2].map(|i| f(a[i], b[i])));
            format!("{:?}", all.unwrap())
        };
        let (min, max) = (edge(f32::min), edge(f32::max));
        let mut json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}{more}],"nodes":[{{"mesh":0}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":{min},"max":{max}}},
            {{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}],
            "bufferViews":[{{"buffer":0,"byteLength":48}},{{"buffer":0,"byteOffset":48,"byteLength":12}}],
            "buffers":[{{"byteLength":60}}]}}"#
        );
        while json.len() % 4 != 0 {
            json.push(' ');
        }
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend((12 + 8 + json.len() as u32 + 8 + 60).to_le_bytes());
        for (name, part) in [(b"JSON", json.as_bytes()), (b"BIN\0", &data)] {
            out.extend((part.len() as u32).to_le_bytes());
            out.extend(name);
            out.extend(part);
        }
        out
    }

    /// 정점이 놓인 자리.
    fn placed(glb: &[u8]) -> Vec<[f32; 3]> {
        let model = open("glb", glb, &|_| None, true).unwrap();
        model.shapes.into_iter().flat_map(|s| s.placed).collect()
    }

    fn close(a: &[[f32; 3]], b: &[[f32; 3]]) {
        assert_eq!(a.len(), b.len());
        let far = a.iter().flatten().zip(b.iter().flatten());
        assert!(
            far.clone().all(|(a, b)| (a - b).abs() < 1e-4),
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn tc_m07_03_the_same_model_in_other_units_and_axes_ends_up_the_same() {
        let want = PERSON.map(|[x, y, z]| [x - 0.1, y, z - 0.1]);
        // 미터, 바닥이 떠 있고 옆으로 비켜 있다.
        let metres = PERSON.map(|[x, y, z]| [x + 3.0, y + 0.5, z - 2.0]);
        let made = normalize(&glb(metres, ""), &KEEP).unwrap().unwrap();
        close(&placed(&made), &want);
        // 센티미터, 뒤를 보고 있다.
        let back = PERSON.map(|[x, y, z]| [-x * 100.0, y * 100.0, -z * 100.0]);
        let to = ModelNormalize {
            scale: 0.01,
            turn: 180,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(back, ""), &to).unwrap().unwrap()),
            &want,
        );
        // 인치, Z가 위이고 앞은 -Y다.
        let inches = PERSON.map(|[x, y, z]| [x / 0.0254, -z / 0.0254, y / 0.0254]);
        let to = ModelNormalize {
            scale: 0.0254,
            up: UpAxis::Z,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(inches, ""), &to).unwrap().unwrap()),
            &want,
        );
    }

    #[test]
    fn turning_goes_counterclockwise_seen_from_above() {
        let to = ModelNormalize {
            turn: 90,
            center: false,
            ..KEEP
        };
        let made = normalize(&glb(PERSON, ""), &to).unwrap().unwrap();
        close(&placed(&made), &PERSON.map(|[x, y, z]| [z, y, -x]));
        // 눕힌 것을 세우면서 돌린다.
        let to = ModelNormalize {
            up: UpAxis::Z,
            turn: 270,
            center: false,
            ..KEEP
        };
        let lying = PERSON.map(|[x, y, z]| [x, -z, y]);
        let made = normalize(&glb(lying, ""), &to).unwrap().unwrap();
        close(&placed(&made), &PERSON.map(|[x, y, z]| [-z, y, x]));
    }

    #[test]
    fn points_no_face_uses_do_not_move_the_model() {
        // 마지막 점은 멀리 있고 어느 면에도 쓰이지 않는다. 화면에도 보이지 않는다.
        let mut far = PERSON;
        far[3] = [0.0, -50.0, 0.0];
        let mut model = glb(far, "");
        let faces = model.len() - 12;
        model[faces..].copy_from_slice(&[0, 0, 1, 0, 2, 0, 0, 0, 1, 0, 2, 0]);
        let size = |glb: &[u8]| probe("glb", glb, &|_| None).unwrap().size.unwrap();
        assert!((size(&model)[1] - 1.7).abs() < 1e-4, "{:?}", size(&model));
        let obj = b"v 0 0 0\nv 1 0 0\nv 0 1.5 0\nv 0 -50 0\nf 1 2 3\n";
        let size = probe("obj", obj, &|_| None).unwrap().size;
        assert_eq!(size, Some([1.0, 1.5, 0.0]));
    }

    #[test]
    fn the_middle_can_be_left_where_the_author_put_it() {
        let up = PERSON.map(|[x, y, z]| [x, y + 1.0, z]);
        let to = ModelNormalize {
            center: false,
            ..KEEP
        };
        close(
            &placed(&normalize(&glb(up, ""), &to).unwrap().unwrap()),
            &PERSON,
        );
    }

    #[test]
    fn bones_motion_and_pictures_are_kept() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        let none = |_: &str| None;
        let was = probe("glb", &robot, &none).unwrap();
        let to = ModelNormalize { scale: 2.0, ..KEEP };
        let mut now = probe("glb", &normalize(&robot, &to).unwrap().unwrap(), &none).unwrap();
        let size = now.size.take().unwrap().map(|v| (v * 1e3).round() / 1e3);
        assert_eq!(size, [2.0, 3.4, 2.0]);
        assert_eq!(now, crate::mesh::ModelInfo { size: None, ..was });
    }

    #[test]
    fn only_the_wanted_clip_is_left() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        let was = probe("glb", &robot, &|_| None).unwrap();
        assert_eq!(was.clips.len(), 2);
        let kept = |keep| only_clip(&robot, keep).map(|glb| probe("glb", &glb, &|_| None).unwrap());
        assert_eq!(kept(Some(1)).unwrap().clips, was.clips[1..]);
        assert_eq!(kept(Some(2)).unwrap_err().code, ErrorCode::NoAnimation);
        let now = kept(None).unwrap();
        assert_eq!(
            now,
            crate::mesh::ModelInfo {
                clips: vec![],
                ..was
            }
        );
    }

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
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

    fn dropped(glb: &[u8], without: &[u32]) -> Result<Vec<u8>> {
        let to = ModelNormalize {
            center: false,
            without: without.to_vec(),
            ..KEEP
        };
        Ok(normalize(glb, &to)?.expect("뺀 것이 있으면 늘 새로 만든다"))
    }

    fn on_floor(all: &[[f32; 3]]) -> Vec<[f32; 3]> {
        let floor = all.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        all.iter().map(|[x, y, z]| [*x, y - floor, *z]).collect()
    }

    #[test]
    fn a_dropped_object_takes_its_data_along() {
        let robot = fixture("robot.glb");
        let was = probe("glb", &robot, &|_| None).unwrap();
        let shapes = open("glb", &robot, &|_| None, true).unwrap().shapes;

        // 받침은 하나뿐인 그림을 쓴다.
        let glb = dropped(&robot, &[4]).unwrap();
        let now = probe("glb", &glb, &|_| None).unwrap();
        assert_eq!((now.meshes, now.textures), (1, 0));
        assert_eq!(now.materials, ["몸"]);
        assert_eq!((now.bones, &now.clips), (was.bones, &was.clips));
        // 딛고 선 받침이 없어졌으니 바닥으로 내려온다.
        close(&placed(&glb), &on_floor(&shapes[0].placed));
        assert!(glb.len() < robot.len() - 500, "{}", glb.len());

        // 몸통을 빼면 남은 것의 번호가 모두 당겨진다. 뼈는 쓰는 것이 없어 빠진다.
        let glb = dropped(&robot, &[3]).unwrap();
        let now = probe("glb", &glb, &|_| None).unwrap();
        assert_eq!((now.meshes, now.textures, now.bones), (1, 1, 0));
        assert_eq!(now.materials, ["나무"]);
        close(&placed(&glb), &on_floor(&shapes[1].placed));
        let (old, new) = (json_of(&robot), json_of(&glb));
        let picture = |json: &Value, glb: &[u8]| {
            let view =
                &json["bufferViews"][json["images"][0]["bufferView"].as_u64().unwrap() as usize];
            let from = glb.len() - json["buffers"][0]["byteLength"].as_u64().unwrap() as usize;
            let at = from + view["byteOffset"].as_u64().unwrap() as usize;
            glb[at..][..view["byteLength"].as_u64().unwrap() as usize].to_vec()
        };
        assert_eq!(picture(&new, &glb), picture(&old, &robot));
        assert!(picture(&new, &glb).starts_with(b"\x89PNG"));
    }

    #[test]
    fn what_hangs_on_a_dropped_object_stays() {
        let walker = fixture("walker.glb");
        let shapes = open("glb", &walker, &|_| None, true).unwrap().shapes;
        let glb = dropped(&walker, &[0]).unwrap();
        close(&placed(&glb), &on_floor(&shapes[1].placed));
        assert_eq!(probe("glb", &glb, &|_| None).unwrap().clips.len(), 1);
    }

    #[test]
    fn a_dropped_face_takes_its_expressions_along() {
        // 팔의 표정만 움직이는 동작과, 몸도 함께 움직이는 동작.
        let walker = edit(&fixture("walker.glb"), |json, _| {
            let face = json!({"sampler": 1, "target": {"node": 1, "path": "weights"}});
            let mut only = json["animations"][0].clone();
            only["name"] = json!("표정");
            only["channels"] = json!([face]);
            json["animations"][0]["channels"][1] = face;
            json["animations"].as_array_mut().unwrap().insert(0, only);
            Ok(())
        })
        .unwrap();
        let json = json_of(&dropped(&walker, &[1]).unwrap());
        let clips = json["animations"].as_array().unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0]["name"], "walk");
        assert_eq!(clips[0]["channels"].as_array().unwrap().len(), 1);
        assert_eq!(clips[0]["samplers"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn numbers_an_unknown_extension_may_use_are_left_alone() {
        let robot = edit(&fixture("robot.glb"), |json, _| {
            json["extensionsUsed"] = json!(["VRMC_vrm"]);
            Ok(())
        })
        .unwrap();
        let glb = dropped(&robot, &[3]).unwrap();
        let (old, new) = (json_of(&robot), json_of(&glb));
        for name in ["meshes", "materials", "accessors", "bufferViews", "buffers"] {
            assert_eq!(old[name], new[name]);
        }
        assert_eq!(new["nodes"][3]["mesh"], Value::Null);
        assert_eq!(new["nodes"][4]["mesh"], 1);
    }

    #[test]
    fn only_what_is_there_can_be_dropped() {
        let robot = fixture("robot.glb");
        for (without, why) in [(vec![2], "물체"), (vec![99], "물체"), (vec![3, 4], "남는")] {
            let e = dropped(&robot, &without).unwrap_err();
            assert_eq!(e.code, ErrorCode::InvalidInput);
            assert!(e.detail.unwrap().contains(why));
        }
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        let code = |glb: &[u8], to| normalize(glb, &to).unwrap_err();
        for to in [
            ModelNormalize { scale: 0.0, ..KEEP },
            ModelNormalize {
                scale: f64::NAN,
                ..KEEP
            },
            ModelNormalize { scale: 1e9, ..KEEP },
            ModelNormalize { turn: 45, ..KEEP },
        ] {
            assert_eq!(code(&glb(PERSON, ""), to).code, ErrorCode::InvalidInput);
        }
        let done = normalize(&glb(PERSON, ""), &KEEP).unwrap().unwrap();
        assert_eq!(
            normalize(&done, &KEEP).unwrap(),
            None,
            "두 번 맞추지 않는다"
        );
        let e = code(&glb(PERSON, r#",{"nodes":[0]}"#), KEEP);
        assert!(e.detail.unwrap().contains("장면"));
        assert_eq!(code(b"glTF", KEEP).code, ErrorCode::FileTruncated);
    }
}
