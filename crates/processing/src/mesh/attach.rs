//! 머리카락, 옷, 장비를 몸에 붙인다. 들거나 쓰는 것은 뼈 하나에 매달고, 옷은 가까운 몸에서 뼈를 따르는 정도를
//! 옮겨 온다. 붙인 것은 여러 자세를 취하게 해서 몸이 뚫고 나오는 곳을 찾는다.

use std::collections::{BTreeSet, HashMap, HashSet};

use rayon::prelude::*;
use serde_json::{Value, json};
use studio_core::{
    AppError, ErrorCode, ModelAttach, ModelAttached, Result, Stance,
    recipe::AttachSlot::{self, Back, Body, Head, LeftHand, RightHand, Waist},
};
use ufbx::{Quat, Transform, Vec3, matrix_invert, matrix_mul, quat_mul, quat_rotate_vec3};

use super::{
    HARMLESS, Matrix, STILL, Span,
    check::{self, has_faces},
    fit::{broken, compact, edit, inside, only_uses, parse, refs, shrink},
    motion::{Tree as Bones, add, back, between, document, long, outside, sub, times_by},
    moved, mul, open,
    reduce::{push, put_back},
    rig,
    surface::{Point, Tree, Triangle, cross, length, normal},
    uv,
};

/// 붙인 물건의 노드에 붙인 곳을 적는 이름. 나중에 면을 줄이거나 동작을 입혀도 남는다.
const MARK: &str = "atlas_attach";
/// 살갗에서 밖으로 이만큼 안에 옷이 있으면 덮인 곳이고, 밖에는 없고 안으로 이만큼 안에 있으면 몸이 뚫고 나온 곳이다(m).
const COVER: f64 = 0.1;
/// 몸을 숨길 때는 바짝 붙은 옷만 본다. 넉넉한 치마 속의 다리까지 숨기면 아래에서 빈 곳이 보인다.
const NEAR: f64 = 0.03;
/// 면에서 바로 나아가면 자기 자신을 만난다.
const SKIN: f64 = 1e-4;
/// 붙일 자리에서 이만큼 안에 있으면 몸에 맞춰 만든 것으로 본다.
const IN_PLACE: f64 = 0.08;

/// 검사할 자세. 뼈와, 방향을 알려 줄 다음 뼈와, 몸의 왼쪽, 위, 앞으로 본 방향이다.
type Pose = (
    &'static str,
    &'static [(&'static str, &'static str, [f64; 3])],
);
const POSES: [Pose; 5] = [
    ("기본", &[]),
    (
        "팔 위로",
        &[
            ("leftUpperArm", "leftLowerArm", [0.3, 1.0, 0.0]),
            ("leftLowerArm", "leftHand", [0.1, 1.0, 0.0]),
            ("rightUpperArm", "rightLowerArm", [-0.3, 1.0, 0.0]),
            ("rightLowerArm", "rightHand", [-0.1, 1.0, 0.0]),
        ],
    ),
    (
        "앉기",
        &[
            ("leftUpperLeg", "leftLowerLeg", [0.15, 0.0, 1.0]),
            ("leftLowerLeg", "leftFoot", [0.0, -1.0, 0.0]),
            ("rightUpperLeg", "rightLowerLeg", [-0.15, 0.0, 1.0]),
            ("rightLowerLeg", "rightFoot", [0.0, -1.0, 0.0]),
        ],
    ),
    (
        "달리기",
        &[
            ("spine", "head", [0.0, 1.0, 0.15]),
            ("leftUpperLeg", "leftLowerLeg", [0.05, -0.6, 0.8]),
            ("leftLowerLeg", "leftFoot", [0.0, -1.0, -0.3]),
            ("rightUpperLeg", "rightLowerLeg", [-0.05, -1.0, -0.35]),
            ("rightLowerLeg", "rightFoot", [0.0, -0.4, -1.0]),
            ("leftUpperArm", "leftLowerArm", [0.3, -0.8, -0.6]),
            ("leftLowerArm", "leftHand", [0.1, -0.2, 1.0]),
            ("rightUpperArm", "rightLowerArm", [-0.3, -0.8, 0.5]),
            ("rightLowerArm", "rightHand", [0.1, 0.6, 0.8]),
        ],
    ),
    (
        "웅크리기",
        &[
            ("spine", "head", [0.0, 1.0, 0.7]),
            ("leftUpperLeg", "leftLowerLeg", [0.35, 0.3, 1.0]),
            ("leftLowerLeg", "leftFoot", [0.0, -1.0, -0.5]),
            ("rightUpperLeg", "rightLowerLeg", [-0.35, 0.3, 1.0]),
            ("rightLowerLeg", "rightFoot", [0.0, -1.0, -0.5]),
            ("leftUpperArm", "leftLowerArm", [0.4, -0.8, 0.6]),
            ("rightUpperArm", "rightLowerArm", [-0.4, -0.8, 0.6]),
        ],
    ),
];

/// 어떤 자세로 놓은 메시의 조각 하나.
struct Part {
    node: usize,
    mesh: usize,
    at: usize,
    /// 정점마다 파일에 적힌 자리에서 놓인 자리로 옮기는 행렬.
    by: Vec<Matrix>,
    points: Vec<Point>,
    /// 정점마다 따르는 노드와 그 정도. 합은 1이다.
    hold: Vec<[(usize, f32); 4]>,
    faces: Vec<[u32; 3]>,
}

impl Part {
    fn triangles(&self) -> impl Iterator<Item = Triangle> {
        self.faces
            .iter()
            .map(|f| f.map(|i| self.points[i as usize]))
    }

    /// 정점이 가장 많이 따르는 노드.
    fn main(&self, i: u32) -> usize {
        let of = self.hold[i as usize].iter();
        of.max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |h| h.0)
    }
}

fn flat(m: &ufbx::Matrix) -> Matrix {
    let col = |[x, y, z]: [f64; 3], w| [x as f32, y as f32, z as f32, w];
    [
        col([m.m00, m.m10, m.m20], 0.0),
        col([m.m01, m.m11, m.m21], 0.0),
        col([m.m02, m.m12, m.m22], 0.0),
        col([m.m03, m.m13, m.m23], 1.0),
    ]
}

fn vec3([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// 노드를 `world`에 놓았을 때 화면에 보이는 모든 조각.
fn parts(glb: &[u8], bones: &Bones, world: &[ufbx::Matrix]) -> Result<Vec<Part>> {
    let (json, rest) = parse(glb)?;
    let data = inside(&json, rest).ok_or_else(outside)?;
    let doc = document(glb)?;
    let nodes: Vec<_> = doc.nodes().collect();
    let world: Vec<_> = world.iter().map(flat).collect();
    let mut out = vec![];
    for (node, _) in &bones.order {
        let Some(mesh) = nodes[*node].mesh() else {
            continue;
        };
        let here = world[*node];
        let skin = nodes[*node].skin().map(|skin| {
            let inverse = skin.reader(|_| Some(data)).read_inverse_bind_matrices();
            let inverse = inverse.into_iter().flatten();
            let joints = skin.joints().map(|j| j.index());
            let joints = joints.zip(inverse.chain(std::iter::repeat(STILL)));
            joints
                .map(|(j, inverse)| (j, mul(&world[j], &inverse)))
                .collect::<Vec<_>>()
        });
        for (at, p) in mesh.primitives().enumerate() {
            if !has_faces(p.mode()) {
                continue;
            }
            let reader = p.reader(|_| Some(data));
            let Some(points) = reader.read_positions() else {
                continue;
            };
            let points: Vec<_> = points.collect();
            let still = ([(*node, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], here);
            let mut follow = vec![still; points.len()];
            if let (Some(skin), Some(joints), Some(weights)) =
                (&skin, reader.read_joints(0), reader.read_weights(0))
            {
                let each = joints.into_u16().zip(weights.into_f32());
                for (follow, (joints, weights)) in follow.iter_mut().zip(each) {
                    let total: f32 = weights.iter().sum();
                    if total.is_nan() || total <= 0.0 {
                        follow.0 = [(0, 0.0); 4];
                        continue;
                    }
                    *follow = ([(0, 0.0); 4], [[0.0; 4]; 4]);
                    for (k, (joint, weight)) in joints.into_iter().zip(weights).enumerate() {
                        let joint = skin.get(usize::from(joint));
                        let (joint, m) = joint.copied().unwrap_or((*node, STILL));
                        follow.0[k] = (joint, weight / total);
                        for (to, from) in follow.1.iter_mut().flatten().zip(m.iter().flatten()) {
                            *to += from * weight / total;
                        }
                    }
                }
            }
            let (hold, by): (Vec<_>, Vec<_>) = follow.into_iter().unzip();
            let ids: Vec<u32> = match reader.read_indices() {
                Some(ids) => ids.into_u32().collect(),
                None => (0..points.len() as u32).collect(),
            };
            let points: Vec<_> = points.iter().zip(&by).map(|(p, m)| moved(m, *p)).collect();
            let good = |i: &u32| {
                let p = points.get(*i as usize);
                p.is_some_and(|p| p.iter().all(|v| v.is_finite()))
            };
            // 거울처럼 뒤집어 놓으면 면의 앞뒤도 바뀐다.
            let turned = |m: &Matrix| {
                let [x, y, z] = [0, 1, 2].map(|c| [0, 1, 2].map(|r| f64::from(m[c][r])));
                super::surface::dot(cross(x, y), z) < 0.0
            };
            let faces = check::faces(p.mode(), &ids).filter(|f| f.iter().all(good));
            let faces = faces.map(|[a, b, c]| match turned(&by[a as usize]) {
                true => [a, c, b],
                false => [a, b, c],
            });
            out.push(Part {
                node: *node,
                mesh: mesh.index(),
                at,
                faces: faces.collect(),
                by,
                points,
                hold,
            });
        }
    }
    Ok(out)
}

/// 몸에 붙인 물건의 노드와 붙인 곳.
fn marked(json: &Value) -> HashMap<usize, AttachSlot> {
    let nodes = json["nodes"].as_array().into_iter().flatten().enumerate();
    let slot = |(i, n): (usize, &Value)| {
        n.get("mesh")?;
        let slot = n["extras"][MARK].as_str()?;
        Some((i, slot.parse().ok()?))
    };
    nodes.filter_map(slot).collect()
}

/// `item`을 몸에 붙인다. 몸에 있던 것은 `hide`로 뺀 면 말고는 모두 그대로 둔다.
pub fn attach(body: &[u8], item: &[u8], to: &ModelAttach) -> Result<(Vec<u8>, ModelAttached)> {
    to.validate()?;
    let bad = |why: String| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    for (what, glb) in [("모델", body), ("붙일 물건", item)] {
        if open("glb", glb, &|_| None, false)?.span.0.is_none() {
            return Err(bad(format!("{what}의 크기를 잴 수 없습니다")));
        }
    }
    let bones = Bones::read(body)?;
    let lost = rig::missing(&bones.bones);
    if !lost.is_empty() {
        return Err(bad(format!(
            "이 모델에서 찾지 못한 뼈: {}. 사람 모양의 뼈대가 든 모델에만 붙일 수 있습니다",
            lost.join(", ")
        )));
    }
    let world = bones.world(&bones.local);
    let already = marked(&parse(body)?.0);
    let mut skin = parts(body, &bones, &world)?;
    // 먼저 붙인 것은 몸이 아니다.
    skin.retain(|p| !already.contains_key(&p.node));

    let of_item = Bones::read(item)?;
    let mut pieces = parts(item, &of_item, &of_item.world(&of_item.local))?;
    let mut span = Span::default();
    let used = pieces.iter().flat_map(Part::triangles).flatten();
    used.for_each(|p| span.add(p));
    let span = span.0.ok_or_else(|| bad("붙일 모양이 없습니다".into()))?;
    let (bone, place) = place(to, &bones, &world, &skin, span)?;

    let mut json = parse(item)?.0;
    if !only_uses(&mut json, &[&HARMLESS[..], &["VRM"]].concat()) {
        return Err(bad(
            "붙일 물건이 압축했거나 특별한 기능을 쓰는 GLB입니다. 그런 기능 없이 내보낸 것을 써 주세요".into(),
        ));
    }
    let mut follow = None;
    let offset = match bone {
        Some(bone) => matrix_mul(&matrix_invert(&world[bone]), &place),
        None => {
            // 온몸의 뼈를 따르는 것은 노드의 자리를 쓰지 못한다.
            let to = flat(&place);
            for p in &mut pieces {
                p.by.iter_mut().for_each(|m| *m = mul(&to, m));
                p.points.iter_mut().for_each(|at| *at = moved(&to, *at));
            }
            follow = Some(borrow(&skin, &mut pieces));
            place
        }
    };
    let (item, item_data) = only_shape(item, json, &pieces, follow.as_deref())?;

    let Transform {
        translation: t,
        rotation: r,
        scale: s,
    } = ufbx::matrix_to_transform(&offset);
    let nodes = document(body)?;
    let name = |i: usize| nodes.nodes().nth(i).and_then(|n| n.name().map(Into::into));
    let made = ModelAttached {
        bone: bone.map(|i| name(i).unwrap_or_default()),
        translation: [t.x, t.y, t.z],
        rotation: [r.x, r.y, r.z, r.w],
        scale: [s.x, s.y, s.z],
    };
    let glb = edit(body, |json, rest| {
        let mut data = inside(json, rest).ok_or_else(outside)?.to_vec();
        if to.hide {
            hide(json, &mut data, &skin, &pieces);
        }
        let mesh = join(json, &mut data, item, &item_data);
        let mut node = json!({
            "name": to.name, "mesh": mesh, "extras": { MARK: to.slot.as_str() },
        });
        if let Some(joints) = follow {
            let inverse = joints.iter().map(|i| flat(&matrix_invert(&world[*i])));
            let inverse: Vec<Vec<u8>> = inverse
                .map(|m| m.iter().flatten().flat_map(|v| v.to_le_bytes()).collect())
                .collect();
            let kind = json!({ "componentType": 5126, "type": "MAT4", "count": inverse.len() });
            let inverse = push(json, &mut data, kind, 0, inverse.iter().map(Vec::as_slice));
            let skin = json!({ "name": to.name, "joints": joints, "inverseBindMatrices": inverse });
            node["skin"] = json!(append(json, "skins", vec![skin]));
        } else {
            node["translation"] = json!(made.translation);
            node["rotation"] = json!(made.rotation);
            node["scale"] = json!(made.scale);
        }
        let at = append(json, "nodes", vec![node]);
        let parent = match bone {
            Some(bone) => &mut json["nodes"][bone]["children"],
            None => {
                let scene = json["scene"].as_u64().unwrap_or(0) as usize;
                &mut json["scenes"][scene]["nodes"]
            }
        };
        if parent.is_null() {
            *parent = json!([]);
        }
        let parent = parent.as_array_mut().ok_or_else(broken)?;
        parent.push(json!(at));
        *rest = put_back(json, data)?;
        // 숨긴 면의 자료를 없앤다. VRM은 그림과 뼈만 번호로 가리킨다.
        if only_uses(json, &[&HARMLESS[..], &["VRM"]].concat()) {
            compact(json, rest)?;
        }
        Ok(())
    })?;
    Ok((glb, made))
}

/// `list`의 끝에 넣고 첫째의 번호를 준다.
fn append(json: &mut Value, list: &str, more: Vec<Value>) -> usize {
    if json[list].is_null() {
        json[list] = json!([]);
    }
    json[list].as_array_mut().map_or(0, |all| {
        let from = all.len();
        all.extend(more);
        from
    })
}

/// 물건을 놓을 자리와, 매달 뼈. 몸에 맞춰 만든 것은 있던 자리에 그대로 두고, 원점에 만든 것은 붙일 곳으로 옮긴다.
fn place(
    to: &ModelAttach,
    bones: &Bones,
    world: &[ufbx::Matrix],
    body: &[Part],
    (lo, hi): (Point, Point),
) -> Result<(Option<usize>, ufbx::Matrix)> {
    let bone = |keys: &[&str]| {
        let found = keys.iter().find_map(|k| bones.bones.get(*k).copied());
        found.ok_or_else(|| AppError::new(ErrorCode::Internal))
    };
    let at = |i: usize| vec3([world[i].m03, world[i].m13, world[i].m23]);
    let [l, r] = [bone(&["leftUpperLeg"])?, bone(&["rightUpperLeg"])?].map(at);
    let across = Vec3 {
        y: 0.0,
        ..sub(l, r)
    };
    // 몸이 +Z를 볼 때의 왼쪽, 위, 앞을 이 몸의 것으로 돌린다.
    let face = between(vec3([1.0, 0.0, 0.0]), across);
    let local = |p: Vec3| quat_rotate_vec3(back(face), p);

    // 뼈 `of`와 그 아래의 뼈를 주로 따르는 겉면의 상자.
    let area = |of: &HashSet<usize>, near: &dyn Fn(f64) -> bool| {
        let mut span = Span::default();
        for p in body {
            for i in p.faces.iter().flatten() {
                let at = local(vec3(p.points[*i as usize].map(f64::from)));
                if near(at.y) && of.contains(&p.main(*i)) {
                    span.add([at.x, at.y, at.z].map(|v| v as f32));
                }
            }
        }
        span.0
            .map(|(lo, hi)| (lo.map(f64::from), hi.map(f64::from)))
    };
    let trunk = || {
        let mut all = under(bones, bones.bones["hips"]);
        for key in ["UpperArm", "UpperLeg"] {
            for side in ["left", "right"] {
                let limb = under(bones, bones.bones[&format!("{side}{key}")]);
                all.retain(|i| !limb.contains(i));
            }
        }
        all
    };
    let (lo, hi) = (lo.map(f64::from), hi.map(f64::from));
    let mid = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
    let size = [0, 1, 2].map(|i| hi[i] - lo[i]);
    let all = |_: f64| true;
    // 매달 뼈, 붙일 자리(몸에서 본 것), 거기에 댈 물건의 자리.
    let (hold, spot, grip) = match to.slot {
        Body => (None, None, mid),
        Head => {
            let bone = bone(&["head"])?;
            let top = area(&under(bones, bone), &all).map(|(lo, hi)| {
                // 이마의 높이다.
                let brow = hi[1] - (hi[1] - lo[1]) * 0.35;
                [(lo[0] + hi[0]) / 2.0, brow, (lo[2] + hi[2]) / 2.0]
            });
            (Some(bone), top, [mid[0], lo[1], mid[2]])
        }
        RightHand | LeftHand => {
            let side = if to.slot == LeftHand { "left" } else { "right" };
            let bone = bone(&[&format!("{side}Hand")])?;
            let middle = |(lo, hi): ([f64; 3], [f64; 3])| [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
            let palm = area(&[bone].into(), &all).map(middle);
            // 만든 사람이 손잡이를 원점에 두었으면 거기를, 아니면 아래쪽을 쥔다.
            let grip = if lo[1] < -1e-3 {
                0.0
            } else {
                lo[1] + size[1] * 0.1
            };
            (Some(bone), palm, [mid[0], grip, mid[2]])
        }
        Back => {
            let bone = bone(&["upperChest", "chest", "spine"])?;
            let y = local(at(bone)).y;
            let behind = area(&trunk(), &|at| (at - y).abs() < 0.1);
            let behind = behind.map(|(lo, hi)| [(lo[0] + hi[0]) / 2.0, y, lo[2]]);
            (Some(bone), behind, [mid[0], mid[1], hi[2]])
        }
        Waist => {
            let bone = bone(&["hips"])?;
            let y = local(at(bone)).y;
            let side = area(&trunk(), &|at| (at - y).abs() < 0.1);
            let side = side.map(|(lo, hi)| [hi[0], y, (lo[2] + hi[2]) / 2.0]);
            (Some(bone), side, [lo[0], hi[1], mid[2]])
        }
    };
    // 가까운 모서리까지의 거리.
    let gap = |p: [f64; 3]| length([0, 1, 2].map(|i| (lo[i] - p[i]).max(p[i] - hi[i]).max(0.0)));
    let spot_world = spot.map(|s| quat_rotate_vec3(face, vec3(s)));
    let spot_world = spot_world.map(|s| [s.x, s.y, s.z]);
    // 원점은 발밑이라, 몸에 맞춰 만들었으면 원점에 닿지 않는다.
    let fits = spot_world.is_none_or(|s| gap([0.0; 3]) > IN_PLACE && gap(s) < IN_PLACE);
    let nudge = quat_rotate_vec3(face, vec3(to.nudge_m));
    let turn = to.turn_deg.map(|d| (d / 2.0).to_radians().sin_cos());
    let still = Quat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };
    let [x, y, z] = [
        Quat {
            x: turn[0].0,
            w: turn[0].1,
            ..still
        },
        Quat {
            y: turn[1].0,
            w: turn[1].1,
            ..still
        },
        Quat {
            z: -turn[2].0,
            w: turn[2].1,
            ..still
        },
    ];
    let turn = quat_mul(face, quat_mul(y, quat_mul(x, z)));
    let (grip, spot, turn) = match spot_world.filter(|_| !fits) {
        None => (mid, mid, quat_mul(turn, back(face))),
        Some(spot) => {
            // 세워 둔 막대는 앞을 보게 쥔다. 팔을 어디로 뻗어도 손에 자연스럽다.
            let tall = size[1] > size[0].max(size[2]);
            let ahead = matches!(to.slot, RightHand | LeftHand) && tall;
            let half = std::f64::consts::FRAC_1_SQRT_2;
            let first = Quat {
                x: if ahead { half } else { 0.0 },
                w: if ahead { half } else { 1.0 },
                ..still
            };
            (grip, spot, quat_mul(turn, first))
        }
    };
    let moved = quat_rotate_vec3(turn, times_by(vec3(grip), -to.size));
    let place = Transform {
        translation: add(add(vec3(spot), nudge), moved),
        rotation: turn,
        scale: vec3([to.size; 3]),
    };
    Ok((hold, ufbx::transform_to_matrix(&place)))
}

/// 뼈와 그 아래의 모든 노드.
fn under(bones: &Bones, top: usize) -> HashSet<usize> {
    let mut all = HashSet::from([top]);
    for (i, parent) in &bones.order {
        if parent.is_some_and(|p| all.contains(&p)) {
            all.insert(*i);
        }
    }
    all
}

/// 물건의 정점마다 가장 가까운 몸이 따르는 뼈를 따르게 한다. 쓰는 뼈를 차례로 준다.
///
/// ponytail: 거리만 보므로 몸통에 붙은 팔처럼 두 곳이 가까우면 옆 것을 따를 수 있다. 자세 검사에 자주 걸리면
/// 면의 방향도 견준다.
fn borrow(body: &[Part], item: &mut [Part]) -> Vec<usize> {
    let from: Vec<_> = body
        .iter()
        .flat_map(|p| p.faces.iter().map(move |f| (p, f)))
        .collect();
    let tree = Tree::new(body.iter().flat_map(Part::triangles).collect());
    for part in item.iter_mut() {
        let near = |p: &Point| {
            let Some(near) = tree.nearest(*p) else {
                return [(0, 0.0); 4];
            };
            let (part, face) = from[near.face as usize];
            let mut sum: Vec<(usize, f32)> = vec![];
            for (i, mix) in face.iter().zip(near.mix) {
                for (bone, weight) in part.hold[*i as usize] {
                    let weight = weight * mix as f32;
                    match sum.iter_mut().find(|s| s.0 == bone) {
                        Some(s) => s.1 += weight,
                        None => sum.push((bone, weight)),
                    }
                }
            }
            sum.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
            sum.resize(4, (0, 0.0));
            let total: f32 = sum.iter().map(|s| s.1).sum();
            let share = |w: f32| if total > 0.0 { w / total } else { 0.0 };
            [0, 1, 2, 3].map(|i| (sum[i].0, share(sum[i].1)))
        };
        part.hold = part.points.par_iter().map(near).collect();
    }
    let used = item.iter().flat_map(|p| &p.hold).flatten();
    let used: BTreeSet<_> = used.filter(|h| h.1 > 0.0).map(|h| h.0).collect();
    used.into_iter().collect()
}

/// 물건에서 보이는 모양과 재질만 남겨 메시 하나로 만든다. 뼈, 동작, 표정, 조명은 뺀다.
///
/// `joints`가 있으면 그 노드들을 따르게 한다.
fn only_shape(
    glb: &[u8],
    mut json: Value,
    pieces: &[Part],
    joints: Option<&[usize]>,
) -> Result<(Value, Vec<u8>)> {
    let (_, rest) = parse(glb)?;
    let source = inside(&json, rest).ok_or_else(outside)?;
    let mut data = source.to_vec();
    let doc = document(glb)?;
    let meshes: Vec<_> = doc.meshes().collect();
    let mut primitives = vec![];
    for part in pieces.iter().filter(|p| !p.faces.is_empty()) {
        let was = &json["meshes"][part.mesh]["primitives"][part.at];
        let mut attributes = was["attributes"].clone();
        let material = was.get("material").cloned();
        let laid = was["extras"].get(uv::MARK).cloned();
        let own = attributes.as_object_mut().ok_or_else(broken)?;
        own.retain(|name, _| !name.starts_with("JOINTS_") && !name.starts_with("WEIGHTS_"));
        let p = meshes[part.mesh].primitives().nth(part.at);
        let p = p.ok_or_else(broken)?;
        let reader = p.reader(|_| Some(source));

        let mut put = |json: &mut Value, kind: &str, rows: &[Vec<f32>], ends: Option<Span>| {
            let mut kind = json!({ "componentType": 5126, "type": kind, "count": rows.len() });
            if let Some((lo, hi)) = ends.and_then(|s| s.0) {
                (kind["min"], kind["max"]) = (json!(lo), json!(hi));
            }
            let bytes = |r: &Vec<f32>| r.iter().flat_map(|v| v.to_le_bytes()).collect();
            let rows: Vec<Vec<u8>> = rows.iter().map(bytes).collect();
            push(json, &mut data, kind, 0, rows.iter().map(Vec::as_slice))
        };
        // 잴 수 없는 자리는 어느 면에도 쓰이지 않는다.
        let sound = |p: &Point| p.map(|v| if v.is_finite() { v } else { 0.0 });
        let points: Vec<_> = part.points.iter().map(sound).collect();
        let mut span = Span::default();
        points.iter().for_each(|p| span.add(*p));
        let points: Vec<_> = points.iter().map(|p| p.to_vec()).collect();
        attributes["POSITION"] = put(&mut json, "VEC3", &points, Some(span));
        // 방향은 옮기지 않고 돌리기만 한다.
        let turned = |m: &Matrix, [x, y, z]: [f32; 3]| {
            let v = [0, 1, 2].map(|r| f64::from(m[0][r] * x + m[1][r] * y + m[2][r] * z));
            let size = length(v);
            match size > 0.0 {
                true => v.map(|v| (v / size) as f32),
                false => [0.0, 1.0, 0.0],
            }
        };
        if let Some(normals) = reader.read_normals() {
            let rows = part.by.iter().zip(normals);
            let rows: Vec<_> = rows.map(|(m, n)| turned(m, n).to_vec()).collect();
            attributes["NORMAL"] = put(&mut json, "VEC3", &rows, None);
        }
        if let Some(tangents) = reader.read_tangents() {
            let rows = part.by.iter().zip(tangents).map(|(m, [x, y, z, w])| {
                let [x, y, z] = turned(m, [x, y, z]);
                vec![x, y, z, w]
            });
            let rows: Vec<_> = rows.collect();
            attributes["TANGENT"] = put(&mut json, "VEC4", &rows, None);
        }
        if let Some(joints) = joints {
            let rows = part.hold.iter().map(|h| h.iter().map(|h| h.1).collect());
            let rows: Vec<Vec<f32>> = rows.collect();
            attributes["WEIGHTS_0"] = put(&mut json, "VEC4", &rows, None);
            // 쓰지 않는 자리는 규격대로 0번을 가리킨다.
            let of = |(node, weight): &(usize, f32)| match joints.binary_search(node) {
                Ok(i) if *weight > 0.0 => i as u16,
                _ => 0,
            };
            let rows: Vec<Vec<u8>> = part
                .hold
                .iter()
                .map(|h| h.iter().flat_map(|h| of(h).to_le_bytes()).collect())
                .collect();
            let kind = json!({ "componentType": 5123, "type": "VEC4", "count": rows.len() });
            attributes["JOINTS_0"] = push(
                &mut json,
                &mut data,
                kind,
                0,
                rows.iter().map(Vec::as_slice),
            );
        }
        let indices = put_faces(&mut json, &mut data, part.faces.iter());
        let mut one = json!({ "attributes": attributes, "indices": indices });
        if let Some(material) = material {
            one["material"] = material;
        }
        if let Some(laid) = laid {
            one["extras"] = json!({ uv::MARK: laid });
        }
        primitives.push(one);
    }
    json["meshes"] = json!([{ "primitives": primitives }]);
    json["nodes"] = json!([{ "mesh": 0 }]);
    json["scenes"] = json!([{ "nodes": [0] }]);
    let all = json.as_object_mut().ok_or_else(broken)?;
    for name in ["animations", "skins", "cameras", "extensions"] {
        all.remove(name);
    }
    let mut rest = put_back(&mut json, data)?;
    shrink(&mut json, &mut rest)?;
    let data = inside(&json, &rest).ok_or_else(broken)?.to_vec();
    Ok((json, data))
}

fn put_faces<'a>(
    json: &mut Value,
    data: &mut Vec<u8>,
    faces: impl Iterator<Item = &'a [u32; 3]>,
) -> Value {
    let ids: Vec<_> = faces.flatten().map(|i| i.to_le_bytes()).collect();
    let kind = json!({ "componentType": 5125, "type": "SCALAR", "count": ids.len() });
    push(json, data, kind, 0, ids.iter().map(|b| &b[..]))
}

/// 물건의 모양과 재질을 몸의 파일에 넣고 메시의 번호를 준다.
fn join(json: &mut Value, data: &mut Vec<u8>, mut item: Value, more: &[u8]) -> usize {
    data.resize(data.len().next_multiple_of(4), 0);
    let from = data.len();
    data.extend(more);
    if let Some(views) = item["bufferViews"].as_array_mut() {
        for view in views {
            view["byteOffset"] = json!(view["byteOffset"].as_u64().unwrap_or(0) + from as u64);
        }
    }
    for list in [
        "materials",
        "textures",
        "samplers",
        "images",
        "accessors",
        "bufferViews",
    ] {
        let count = json[list].as_array().map_or(0, Vec::len) as u64;
        refs(&mut item, list, &mut |v| {
            if let Some(i) = v.as_u64() {
                *v = json!(i + count);
            }
        });
    }
    for list in [
        "materials",
        "textures",
        "samplers",
        "images",
        "accessors",
        "bufferViews",
    ] {
        if let Some(Value::Array(more)) = item.get_mut(list).map(Value::take) {
            append(json, list, more);
        }
    }
    for list in ["extensionsUsed", "extensionsRequired"] {
        if let Some(Value::Array(more)) = item.get_mut(list).map(Value::take) {
            let new = |e: &Value| json[list].as_array().is_none_or(|all| !all.contains(e));
            let more: Vec<_> = more.into_iter().filter(new).collect();
            if !more.is_empty() {
                append(json, list, more);
            }
        }
    }
    append(json, "meshes", vec![item["meshes"][0].take()])
}

/// 몸의 면이 물건에 덮였는가.
#[derive(Clone, Copy, PartialEq)]
enum Touch {
    /// 가까이에 물건이 없다.
    Free,
    /// 물건 아래에 있다.
    Under,
    /// 물건 위로 나와 있다.
    Out,
}

/// 면의 가운데에서 밖과 안으로 `near`까지 본다.
fn touch(t: &Triangle, item: &Tree, body: &Tree, near: f64) -> Touch {
    let normal = normal(t);
    let size = length(normal);
    if size == 0.0 {
        return Touch::Free;
    }
    let out = normal.map(|v| v / size);
    let middle = [0, 1, 2].map(|i| t.iter().map(|p| f64::from(p[i])).sum::<f64>() / 3.0);
    let from = [0, 1, 2].map(|i| middle[i] - out[i] * SKIN);
    if item.ray(from, out, near, false).is_some() {
        return Touch::Under;
    }
    // 손가락처럼 얇은 곳에서는 반대쪽 옷까지 가지 않게 몸 안에서만 본다.
    let into = out.map(|v| -v);
    let deep = body.ray(from, into, near, false).unwrap_or(near);
    // 막힌 모자의 밑면이나 반대쪽 소매는 살갗과 다른 쪽을 본다.
    match item.ray(from, into, deep, true) {
        Some(_) => Touch::Out,
        None => Touch::Free,
    }
}

/// 물건의 정점이 주로 따르는 뼈. 옷이 없는 손이 바지 곁에 있다고 덮인 것은 아니다.
fn worn<'a>(item: impl Iterator<Item = &'a Part>) -> HashSet<usize> {
    let each = |p: &Part| {
        let ids: BTreeSet<_> = p.faces.iter().flatten().copied().collect();
        ids.into_iter().map(|i| p.main(i)).collect::<Vec<_>>()
    };
    item.flat_map(each).collect()
}

/// 옷에 바짝 덮인 몸의 면을 뺀다. 옷의 끝에서 속이 보이지 않게, 덮이지 않은 면과 닿은 면은 남긴다.
fn hide(json: &mut Value, data: &mut Vec<u8>, body: &[Part], item: &[Part]) {
    let cloth = Tree::new(item.iter().flat_map(Part::triangles).collect());
    let whole = Tree::new(body.iter().flat_map(Part::triangles).collect());
    let worn = worn(item.iter());
    let covered = |p: &Part| -> Vec<bool> {
        let one = |f: &[u32; 3]| {
            let t = f.map(|i| p.points[i as usize]);
            worn.contains(&p.main(f[0])) && touch(&t, &cloth, &whole, NEAR) != Touch::Free
        };
        p.faces.par_iter().map(one).collect()
    };
    let covered: Vec<_> = body.iter().map(covered).collect();
    let place = |p: &Part, i: &u32| p.points[*i as usize].map(f32::to_bits);
    let mut open = HashSet::new();
    for (p, covered) in body.iter().zip(&covered) {
        let bare = p.faces.iter().zip(covered).filter(|(_, c)| !**c);
        open.extend(bare.flat_map(|(f, _)| f).map(|i| place(p, i)));
    }
    let mut seen = HashSet::new();
    for p in body {
        // 같은 메시를 여러 번 놓았으면 한 번만 고친다.
        if !seen.insert((p.mesh, p.at)) {
            continue;
        }
        let left = |f: &&[u32; 3]| f.iter().any(|i| open.contains(&place(p, i)));
        let mut left: Vec<_> = p.faces.iter().filter(left).collect();
        if left.len() == p.faces.len() || p.faces.is_empty() {
            continue;
        }
        if left.is_empty() {
            // 면이 없는 조각은 규격에 어긋난다.
            left.push(&p.faces[0]);
        }
        let ids = put_faces(json, data, left.into_iter());
        let to = &mut json["meshes"][p.mesh]["primitives"][p.at];
        to["indices"] = ids;
        // 띠로 적혀 있었어도 이제는 삼각형이다.
        to["mode"] = json!(4);
        if let Some(more) = to.get_mut("extensions").and_then(Value::as_object_mut) {
            more.remove("KHR_draco_mesh_compression");
        }
    }
}

/// 붙인 물건 하나를 다섯 자세에서 본 결과.
pub(super) struct Worn {
    pub name: String,
    pub slot: AttachSlot,
    /// 자세마다, 뚫고 나온 몸의 넓이를 붙인 것의 넓이에 견준 비율.
    pub poses: [(&'static str, f64); 5],
    /// 옷인데 몸을 덮은 곳이 없다.
    pub loose: bool,
    /// 뚫고 나온 곳이 처음 자세에서 있는 자리.
    pub spots: Vec<Point>,
}

/// 몸에 붙인 물건마다 자세를 바꿔 가며 몸이 뚫고 나오는지 본다. 붙인 것이 없으면 비어 있다.
pub(super) fn fitting(glb: &[u8]) -> Result<Vec<Worn>> {
    let (json, rest) = parse(glb)?;
    let slots = marked(&json);
    if slots.is_empty() || inside(&json, rest).is_none() {
        return Ok(vec![]);
    }
    let bones = Bones::read(glb)?;
    if !rig::missing(&bones.bones).is_empty() {
        return Ok(vec![]);
    }
    let rest = bones.world(&bones.local);
    let look = |(_, to): &Pose| {
        let all = parts(glb, &bones, &posed(&bones, &rest, to))?;
        let (item, body): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|p| slots.contains_key(&p.node));
        let whole = Tree::new(body.iter().flat_map(Part::triangles).collect());
        let mut found = vec![];
        for (node, _) in bones.order.iter().filter(|(i, _)| slots.contains_key(i)) {
            let own: Vec<_> = item.iter().filter(|p| p.node == *node).collect();
            let tree = Tree::new(own.iter().flat_map(|p| p.triangles()).collect());
            let all: Vec<_> = body.iter().flat_map(Part::triangles).collect();
            // 단단한 것은 옷과 달리 밑이 막힌 것이 많아, 깊이 보면 멀쩡한 턱까지 걸린다.
            let near = if slots[node] == Body { COVER } else { NEAR };
            let each = all.par_iter().map(|t| touch(t, &tree, &whole, near));
            found.push((*node, each.collect::<Vec<_>>()));
        }
        Ok((body, item, found))
    };
    let looks: Vec<_> = POSES.par_iter().map(look).collect::<Result<_>>()?;
    let (body, item, _) = &looks[0];
    let triangles: Vec<_> = body.iter().flat_map(Part::triangles).collect();
    let mains = body
        .iter()
        .flat_map(|p| p.faces.iter().map(|f| p.main(f[0])));
    let mains: Vec<_> = mains.collect();

    let mut out = vec![];
    for (at, (node, first)) in looks[0].2.iter().enumerate() {
        let slot = slots[node];
        let own: Vec<_> = item.iter().filter(|p| p.node == *node).collect();
        let worn = worn(own.iter().copied());
        // 손에 쥔 것은 손과 겹치는 것이 맞다.
        let held = match slot {
            RightHand | LeftHand => bones.order.iter().find(|(i, _)| i == node),
            _ => None,
        };
        let held = held.and_then(|o| o.1).map(|hand| under(&bones, hand));
        let counts = |i: usize| match slot {
            Body => first[i] != Touch::Free && worn.contains(&mains[i]),
            _ => held.as_ref().is_none_or(|h| !h.contains(&mains[i])),
        };
        let mine: Vec<_> = (0..mains.len()).filter(|i| counts(*i)).collect();
        let wide = |t: &Triangle| length(normal(t));
        // 숨긴 몸이 있어도 견줄 수 있게, 몸이 아니라 붙인 것의 넓이를 잰다.
        let own_wide: f64 = own
            .iter()
            .flat_map(|p| p.triangles())
            .map(|t| wide(&t))
            .sum();
        let mut bad = BTreeSet::new();
        let poses = std::array::from_fn(|k| {
            let touches = &looks[k].2[at].1;
            let through = mine.iter().filter(|i| touches[**i] == Touch::Out);
            let through = through.inspect(|i| {
                bad.insert(**i);
            });
            let through: f64 = through.map(|i| wide(&triangles[*i])).sum();
            (
                POSES[k].0,
                if own_wide > 0.0 {
                    (through / own_wide).min(1.0)
                } else {
                    0.0
                },
            )
        });
        let middle = |i: &usize| {
            let t = triangles[*i];
            [0, 1, 2].map(|a| (t[0][a] + t[1][a] + t[2][a]) / 3.0)
        };
        let name = json["nodes"][*node]["name"].as_str().unwrap_or("이름 없음");
        out.push(Worn {
            name: name.into(),
            slot,
            poses,
            loose: slot == Body && mine.is_empty(),
            spots: bad.iter().map(middle).collect(),
        });
    }
    Ok(out)
}

/// 사람 모양의 뼈대를 검사할 자세로 돌리는 방법. 처음 자세는 뺀다. 사람 모양이 아니면 비어 있다.
pub fn stances(glb: &[u8]) -> Result<Vec<Stance>> {
    let bones = Bones::read(glb)?;
    if !rig::missing(&bones.bones).is_empty() {
        return Ok(vec![]);
    }
    let rest = bones.world(&bones.local);
    let each = POSES[1..].iter().map(|(name, to)| {
        let now = posed(&bones, &rest, to);
        let turned = to.iter().filter_map(|(bone, ..)| bones.bones.get(*bone));
        let turn = |node: &usize| {
            let parent = bones.order.iter().find(|o| o.0 == *node).and_then(|o| o.1);
            let local = match parent {
                Some(p) => matrix_mul(&matrix_invert(&now[p]), &now[*node]),
                None => now[*node],
            };
            let Quat { x, y, z, w } = ufbx::matrix_to_transform(&local).rotation;
            (*node as u32, [x, y, z, w])
        };
        Stance {
            name: (*name).into(),
            turns: turned.map(turn).collect(),
        }
    });
    Ok(each.collect())
}

/// 뼈마다 정한 쪽을 보게 돌렸을 때 모든 노드의 자리. 나머지는 부모를 따라간다.
fn posed(bones: &Bones, rest: &[ufbx::Matrix], to: &[(&str, &str, [f64; 3])]) -> Vec<ufbx::Matrix> {
    let at = |m: &ufbx::Matrix| vec3([m.m03, m.m13, m.m23]);
    let [l, r] = ["leftUpperLeg", "rightUpperLeg"].map(|k| at(&rest[bones.bones[k]]));
    let across = Vec3 {
        y: 0.0,
        ..sub(l, r)
    };
    let face = between(vec3([1.0, 0.0, 0.0]), across);
    let mut now = rest.to_vec();
    for (i, parent) in &bones.order {
        if let Some(p) = parent {
            let local = matrix_mul(&matrix_invert(&rest[*p]), &rest[*i]);
            now[*i] = matrix_mul(&now[*p], &local);
        }
        let find = |k: &str| bones.bones.get(k).copied();
        let turn = to.iter().find(|(bone, ..)| find(bone) == Some(*i));
        if let Some((_, next, way)) = turn
            && let Some(next) = find(next)
        {
            let local = matrix_mul(&matrix_invert(&rest[*i]), &rest[next]);
            let here = at(&now[*i]);
            let along = sub(at(&matrix_mul(&now[*i], &local)), here);
            let way = quat_rotate_vec3(face, vec3(*way));
            if long(along) > 0.0 {
                let turn = between(along, way);
                let spin = Transform {
                    translation: sub(here, quat_rotate_vec3(turn, here)),
                    rotation: turn,
                    scale: vec3([1.0; 3]),
                };
                now[*i] = matrix_mul(&ufbx::transform_to_matrix(&spin), &now[*i]);
            }
        }
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{probe, validate};
    use studio_core::{Category, Severity};

    #[test]
    fn stances_turn_only_the_bones_of_a_person() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        assert_eq!(stances(&robot).unwrap(), []);
        let glb = person();
        let all = stances(&glb).unwrap();
        let names: Vec<_> = all.iter().map(|s| &*s.name).collect();
        assert_eq!(names, ["팔 위로", "앉기", "달리기", "웅크리기"]);
        // 적힌 대로 노드를 돌리면 검사할 때 쓰는 자세와 같은 곳에 놓인다.
        let bones = Bones::read(&glb).unwrap();
        let rest = bones.world(&bones.local);
        for (stance, (_, to)) in all.iter().zip(&POSES[1..]) {
            let mut local = bones.local.clone();
            for (node, [x, y, z, w]) in &stance.turns {
                local[*node as usize].rotation = Quat {
                    x: *x,
                    y: *y,
                    z: *z,
                    w: *w,
                };
            }
            let (made, want) = (bones.world(&local), posed(&bones, &rest, to));
            for (i, _) in &bones.order {
                let off = [
                    made[*i].m03 - want[*i].m03,
                    made[*i].m13 - want[*i].m13,
                    made[*i].m23 - want[*i].m23,
                ];
                assert!(length(off) < 1e-4, "{} {i} {off:?}", stance.name);
            }
        }
    }

    fn person() -> Vec<u8> {
        std::fs::read("../../tests/fixtures/model/person.glb").unwrap()
    }

    /// 두 모서리로 정한 상자. 면이 모두 밖을 본다.
    fn boxed(lo: Point, hi: Point) -> Vec<u8> {
        let corner = |i: usize| [0, 1, 2].map(|a| if i >> a & 1 == 1 { hi[a] } else { lo[a] });
        let quads = [
            [0, 4, 6, 2],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 2, 3, 1],
            [4, 5, 7, 6],
        ];
        let mut data = vec![];
        for i in 0..8 {
            data.extend(corner(i).iter().flat_map(|v| v.to_le_bytes()));
        }
        for [a, b, c, d] in quads {
            data.extend(
                [a, b, c, a, c, d]
                    .iter()
                    .flat_map(|i: &u32| i.to_le_bytes()),
            );
        }
        let json = json!({
            "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0, "name": "상자" }], "materials": [{ "name": "천" }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1, "material": 0 }] }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "type": "VEC3", "count": 8, "min": lo, "max": hi },
                { "bufferView": 1, "componentType": 5125, "type": "SCALAR", "count": 36 },
            ],
            "bufferViews": [
                { "buffer": 0, "byteLength": 96 },
                { "buffer": 0, "byteOffset": 96, "byteLength": 144 },
            ],
            "buffers": [{ "byteLength": 240 }],
        });
        let mut text = json.to_string();
        while !text.len().is_multiple_of(4) {
            text.push(' ');
        }
        let total = 28 + text.len() + data.len();
        [
            &b"glTF\x02\0\0\0"[..],
            &(total as u32).to_le_bytes(),
            &(text.len() as u32).to_le_bytes(),
            b"JSON",
            text.as_bytes(),
            &(data.len() as u32).to_le_bytes(),
            b"BIN\0",
            &data,
        ]
        .concat()
    }

    fn at(slot: AttachSlot) -> ModelAttach {
        ModelAttach {
            item: String::new(),
            name: "물건".into(),
            slot,
            nudge_m: [0.0; 3],
            turn_deg: [0.0; 3],
            size: 1.0,
            hide: false,
            made: None,
        }
    }

    /// 붙인 것을 `pose`번째 자세로 놓았을 때의 상자.
    fn seen(glb: &[u8], pose: usize) -> (Point, Point) {
        let bones = Bones::read(glb).unwrap();
        let world = posed(&bones, &bones.world(&bones.local), POSES[pose].1);
        let marks = marked(&parse(glb).unwrap().0);
        let mut span = Span::default();
        for p in parts(glb, &bones, &world).unwrap() {
            if marks.contains_key(&p.node) {
                p.points.iter().for_each(|p| span.add(*p));
            }
        }
        span.0.unwrap()
    }

    fn close(got: (Point, Point), lo: Point, hi: Point) {
        let far = got.0.iter().chain(&got.1).zip(lo.iter().chain(&hi));
        assert!(far.clone().all(|(a, b)| (a - b).abs() < 2e-3), "{got:?}");
    }

    /// 몸통에 맞고 팔에 닿지 않는 옷. 몸통은 폭 0.26, 깊이 0.156이다.
    const SHIRT: (Point, Point) = ([-0.15, 0.93, -0.1], [0.15, 1.2, 0.1]);

    #[test]
    fn tc_m07_08_a_hat_made_at_the_origin_goes_on_the_head_and_follows_it() {
        let hat = boxed([-0.12, 0.0, -0.12], [0.12, 0.15, 0.12]);
        let (glb, made) = attach(&person(), &hat, &at(Head)).unwrap();
        assert_eq!(made.bone.as_deref(), Some("Head"));
        // 머리는 1.4m에서 1.6m까지이고, 이마는 1.53m다.
        close(seen(&glb, 0), [-0.12, 1.53, -0.12], [0.12, 1.68, 0.12]);
        assert!((made.translation[1] - 0.13).abs() < 1e-3, "{made:?}");
        // 웅크리면 머리와 함께 앞으로 간다.
        assert!(seen(&glb, 4).1[2] > 0.3);

        let (was, now) = [&person(), &glb]
            .map(|g| probe("glb", g, &|_| None).unwrap())
            .into();
        assert_eq!((now.bones, now.triangles), (was.bones, was.triangles + 12));
        assert_eq!(now.materials, ["천"]);
    }

    #[test]
    fn tc_m07_08_what_was_made_on_the_body_stays_where_it_was() {
        let (lo, hi) = ([-0.1, 1.45, -0.1], [0.1, 1.65, 0.1]);
        let (glb, _) = attach(&person(), &boxed(lo, hi), &at(Head)).unwrap();
        close(seen(&glb, 0), lo, hi);
        // 사람이 옮기고 키운 것은 그 자리에서부터다.
        let to = ModelAttach {
            nudge_m: [0.0, 0.1, 0.02],
            size: 2.0,
            turn_deg: [0.0, 90.0, 0.0],
            ..at(Head)
        };
        let (glb, _) = attach(&person(), &boxed(lo, hi), &to).unwrap();
        close(seen(&glb, 0), [-0.2, 1.45, -0.18], [0.2, 1.85, 0.22]);
    }

    #[test]
    fn tc_m07_08_a_sword_points_ahead_from_the_hand() {
        let sword = boxed([-0.02, 0.0, -0.02], [0.02, 1.0, 0.02]);
        let (glb, made) = attach(&person(), &sword, &at(RightHand)).unwrap();
        assert_eq!(made.bone.as_deref(), Some("Right_Hand"));
        let (lo, hi) = seen(&glb, 0);
        assert!(
            (hi[2] - 0.9).abs() < 0.01 && (lo[2] + 0.1).abs() < 0.01,
            "{lo:?} {hi:?}"
        );
        // 오른손은 -X 쪽이다.
        assert!(hi[0] < -0.3 && lo[1] > 0.7, "{lo:?} {hi:?}");
        let (left, _) = attach(&person(), &sword, &at(LeftHand)).unwrap();
        assert!(seen(&left, 0).0[0] > 0.3);
        // 손에 쥔 곳이 손과 겹치는 것은 잘못이 아니다.
        assert_eq!(fitting(&glb).unwrap()[0].poses[0].1, 0.0);
    }

    #[test]
    fn tc_m07_08_things_on_the_back_and_waist_touch_the_body_from_outside() {
        let bag = boxed([-0.1, 0.0, -0.05], [0.1, 0.3, 0.05]);
        let (glb, _) = attach(&person(), &bag, &at(Back)).unwrap();
        let (lo, hi) = seen(&glb, 0);
        assert!(
            (hi[2] + 0.078).abs() < 2e-3 && lo[0] == -hi[0],
            "{lo:?} {hi:?}"
        );
        let (glb, _) = attach(&person(), &bag, &at(Waist)).unwrap();
        let (lo, hi) = seen(&glb, 0);
        assert!(lo[0] > 0.1 && (hi[1] - 0.8).abs() < 2e-3, "{lo:?} {hi:?}");
    }

    #[test]
    fn tc_m07_08_clothes_follow_the_bones_of_the_body_under_them() {
        let (glb, made) = attach(&person(), &boxed(SHIRT.0, SHIRT.1), &at(Body)).unwrap();
        assert_eq!((made.bone, made.translation), (None, [0.0; 3]));
        close(seen(&glb, 0), SHIRT.0, SHIRT.1);
        // 웅크리면 옷의 위쪽이 몸통과 함께 앞으로 간다.
        assert!(seen(&glb, 4).1[2] > 0.2);
        let found = validate("glb", &glb, &|_| None, Category::BaseMesh, None).unwrap();
        assert!(
            found.iter().all(|f| f.severity != Severity::Error),
            "{found:?}"
        );
    }

    /// 몸의 폭과 깊이를 `k`배로 한다.
    fn wider(k: f32) -> Vec<u8> {
        edit(&person(), |json, rest| {
            let at =
                &json["bufferViews"][json["accessors"][0]["bufferView"].as_u64().unwrap() as usize];
            let from = at["byteOffset"].as_u64().unwrap_or(0) as usize + 8;
            let len = at["byteLength"].as_u64().unwrap() as usize;
            let data = rest.to_mut();
            for p in data[from..from + len].as_chunks_mut::<12>().0 {
                for a in [0, 8] {
                    let v = f32::from_le_bytes([p[a], p[a + 1], p[a + 2], p[a + 3]]) * k;
                    p[a..a + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            Ok(())
        })
        .unwrap()
    }

    #[test]
    fn tc_m07_08_the_same_clothes_on_a_wider_body_are_pierced() {
        let shirt = boxed(SHIRT.0, SHIRT.1);
        let look = |body: &[u8]| fitting(&attach(body, &shirt, &at(Body)).unwrap().0).unwrap();
        let fits = look(&person());
        assert_eq!(
            fits[0].poses.map(|p| p.0),
            ["기본", "팔 위로", "앉기", "달리기", "웅크리기"]
        );
        assert_eq!(
            fits[0].poses[0].1, 0.0,
            "{:?} {:?}",
            fits[0].poses, fits[0].spots
        );
        let tight = look(&wider(1.4));
        assert!(tight[0].poses[0].1 > 0.1, "{:?}", tight[0].poses);
        // 뚫고 나온 곳은 몸통이다.
        assert!(
            tight[0]
                .spots
                .iter()
                .any(|p| (0.95..1.32).contains(&p[1]) && p[2].abs() > 0.1)
        );
        let found = validate(
            "glb",
            &attach(&wider(1.4), &shirt, &at(Body)).unwrap().0,
            &|_| None,
            Category::BaseMesh,
            None,
        );
        let found = found.unwrap();
        let one = found
            .iter()
            .find(|f| f.rule_id == "attach.pierced")
            .unwrap();
        assert!(
            one.message.contains("물건") && one.evidence["spots"][0].is_array(),
            "{one:?}"
        );
    }

    #[test]
    fn tc_m07_08_clothes_far_from_the_body_are_told() {
        let far = boxed([2.0, 1.0, 0.0], [2.3, 1.3, 0.3]);
        let (glb, _) = attach(&person(), &far, &at(Body)).unwrap();
        assert!(fitting(&glb).unwrap()[0].loose);
    }

    #[test]
    fn tc_m07_08_the_body_under_clothes_can_be_hidden() {
        let shirt = boxed([-0.15, 0.93, -0.1], [0.15, 1.34, 0.1]);
        let to = ModelAttach {
            hide: true,
            ..at(Body)
        };
        let count = |glb: &[u8]| probe("glb", glb, &|_| None).unwrap().triangles;
        let (all, _) = attach(&person(), &shirt, &at(Body)).unwrap();
        let (less, _) = attach(&person(), &shirt, &to).unwrap();
        assert!(count(&less) < count(&all), "{}", count(&less));
        // 드러난 머리, 손, 발은 그대로다.
        let size = |glb: &[u8]| probe("glb", glb, &|_| None).unwrap().size;
        assert_eq!(size(&less), size(&all));
        // 손에 든 것 아래의 몸은 숨기지 않는다.
        let to = ModelAttach { slot: Head, ..to };
        assert_eq!(
            attach(&person(), &shirt, &to).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    #[test]
    fn tc_m07_08_the_look_comes_along_without_bones_or_motion() {
        let robot = std::fs::read("../../tests/fixtures/model/robot.glb").unwrap();
        let (glb, _) = attach(&person(), &robot, &at(Back)).unwrap();
        // 붙인 것 위에 또 붙인다.
        let (glb, _) = attach(&glb, &boxed([-0.1, 0.0, -0.1], [0.1, 0.1, 0.1]), &at(Head)).unwrap();
        let now = probe("glb", &glb, &|_| None).unwrap();
        assert_eq!((now.meshes, now.textures, now.clips.len()), (3, 1, 0));
        assert_eq!(now.materials, ["몸", "나무", "천"]);
        assert_eq!(now.bones, probe("glb", &person(), &|_| None).unwrap().bones);
        assert_eq!(fitting(&glb).unwrap().len(), 2);
    }

    #[test]
    fn tc_m07_08_only_a_body_with_bones_can_wear() {
        let hat = boxed([-0.1, 0.0, -0.1], [0.1, 0.1, 0.1]);
        let e = attach(&hat, &hat, &at(Head)).unwrap_err();
        assert!(e.detail.unwrap().contains("찾지 못한 뼈"));
        let to = ModelAttach {
            size: 0.0,
            ..at(Head)
        };
        assert!(attach(&person(), &hat, &to).is_err());
    }

    /// `STUDIO_BODY`에 `STUDIO_ITEMS`(`붙일 곳=파일`을 `;`로 이은 것)를 차례로 붙이고, 자세마다 놓은 GLB를
    /// `STUDIO_OUT`의 폴더에 적는다.
    #[test]
    #[ignore = "사람이 받은 파일로 해 볼 때만 실행한다"]
    fn real_try() {
        let var = |key: &str| std::env::var(key).unwrap();
        let mut glb = std::fs::read(var("STUDIO_BODY")).unwrap();
        for one in var("STUDIO_ITEMS").split(';') {
            let (slot, file) = one.split_once('=').unwrap();
            let to = ModelAttach {
                name: file.rsplit('/').next().unwrap().into(),
                hide: std::env::var("STUDIO_HIDE").is_ok() && slot == "body",
                ..at(slot.parse().unwrap())
            };
            let start = std::time::Instant::now();
            let made = attach(&glb, &std::fs::read(file).unwrap(), &to).unwrap();
            println!("{:?} {:?}", start.elapsed(), made.1);
            glb = made.0;
        }
        let start = std::time::Instant::now();
        for w in fitting(&glb).unwrap() {
            println!(
                "{} {:?} 떨어짐 {}, 짚은 곳 {}",
                w.name,
                w.poses,
                w.loose,
                w.spots.len()
            );
        }
        println!("검사 {:?}", start.elapsed());
        let bones = Bones::read(&glb).unwrap();
        let rest = bones.world(&bones.local);
        for (k, (_, to)) in POSES.iter().enumerate() {
            let now = posed(&bones, &rest, to);
            let glb = edit(&glb, |json, _| {
                for (i, parent) in &bones.order {
                    let up = parent.map(|p| matrix_invert(&now[p]));
                    let own = up.map_or(now[*i], |up| matrix_mul(&up, &now[*i]));
                    let node = json["nodes"][*i].as_object_mut().unwrap();
                    node.retain(|k, _| !["translation", "rotation", "scale"].contains(&&**k));
                    node.insert("matrix".into(), json!(flat(&own).as_flattened()));
                }
                json.as_object_mut().unwrap().remove("animations");
                Ok(())
            });
            std::fs::write(format!("{}/pose{k}.glb", var("STUDIO_OUT")), glb.unwrap()).unwrap();
        }
    }
}
