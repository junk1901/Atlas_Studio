//! 다른 파일의 동작을 모델에 입힌다. 뼈마다 세상에서 본 방향을 옮기므로 뼈의 이름, 길이, 축이 달라도 된다.
//! 기준 자세가 다른 팔다리는 먼저 같은 쪽을 보게 맞춘다.

use std::{borrow::Cow, collections::BTreeMap};

use gltf::animation::{Interpolation, Property, util::ReadOutputs};
use serde_json::{Value, json};
use studio_core::{AppError, Cancel, ErrorCode, Result};
use ufbx::{
    Matrix, Quat, Transform, Vec3, matrix_invert, matrix_mul, matrix_to_transform, quat_mul,
    quat_rotate_vec3, transform_position, transform_to_matrix,
};

use super::{
    fit::{broken, edit, inside, parse},
    limited, open,
    reduce::push,
    rig::{self, Bones},
};

/// 1초에 이만큼 자세를 적는다. Mixamo와 같다.
const FPS: f64 = 30.0;
/// 이보다 긴 동작은 받지 않는다(초).
const LONGEST: f64 = 600.0;
/// 발목에서 발볼까지의 이만큼을 앞으로 더 가면 발끝이고, 뒤로 가면 발꿈치다.
const TIP: f64 = 0.5;
const HEEL: f64 = 0.35;
/// 발이 다리 길이의 이만큼까지 뜨거나 묻힌 것은 잘못 만든 동작으로 보고 바닥에 붙인다. 사람에게는 3cm쯤이다.
const NEAR_FLOOR: f64 = 0.04;

/// 뼈 하나가 세상에서 놓인 자리와 방향.
type Place = (Vec3, Quat);

/// 옮길 동작. 자리는 모두 `bones`에 든 차례다.
struct Moves {
    /// 공통 이름과 `rest`에서의 차례.
    bones: Bones,
    rest: Vec<Place>,
    /// `FPS`마다의 자세와, 처음부터의 시간.
    frames: Vec<(f64, Vec<Place>)>,
}

/// `clip`번째 동작을 `glb`에 `name`으로 더한다. 모델에 있던 것은 모두 그대로 둔다.
pub fn wear(
    glb: &[u8],
    (format, motion): (&str, &[u8]),
    clip: u32,
    name: &str,
    cancel: &Cancel,
) -> Result<Vec<u8>> {
    let bad = |why: String| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let body = open("glb", glb, &|_| None, false)?;
    let floor = body.span.0.map_or(0.0, |(lo, _)| f64::from(lo[1]));
    let moves = match format {
        "fbx" => from_fbx(motion, clip as usize, cancel)?,
        "glb" | "vrm" => from_glb(motion, clip as usize, cancel)?,
        _ => return Err(bad("동작은 FBX와 GLB에서 가져올 수 있습니다".into())),
    };
    let tree = Tree::read(glb)?;
    for (what, bones) in [("동작 파일", &moves.bones), ("이 모델", &tree.bones)] {
        let lost = rig::missing(bones);
        if !lost.is_empty() {
            return Err(bad(format!(
                "{what}에서 찾지 못한 뼈: {}. 사람 모양의 뼈대만 동작을 옮길 수 있습니다",
                lost.join(", ")
            )));
        }
    }
    let made = tree.follow(&moves, floor);
    edit(glb, |json, rest| {
        write(json, rest, &moves, &tree, &made, name)
    })
}

/// 프레임마다의 시간. 끝은 언제나 들어간다.
fn times(seconds: f64) -> Result<Vec<f64>> {
    if !(0.0..=LONGEST).contains(&seconds) {
        return Err(
            AppError::new(ErrorCode::LimitExceeded).with_detail("동작은 10분까지 옮길 수 있습니다")
        );
    }
    if seconds == 0.0 {
        return Err(AppError::new(ErrorCode::NoAnimation).with_detail("움직이지 않는 동작입니다"));
    }
    let steps = (seconds * FPS - 0.01).ceil().max(1.0) as u32;
    let each = (0..steps).map(|i| f64::from(i) / FPS);
    Ok(each.chain([seconds]).collect())
}

fn place(m: &Matrix) -> Place {
    let t = matrix_to_transform(m);
    (t.translation, t.rotation)
}

fn from_fbx(bytes: &[u8], clip: usize, cancel: &Cancel) -> Result<Moves> {
    let bad = |e: ufbx::Error| AppError::new(ErrorCode::FileTruncated).with_detail(&*e.description);
    let opts = ufbx::LoadOpts {
        ignore_geometry: true,
        ignore_embedded: true,
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        ..limited()
    };
    let scene = ufbx::load_memory(bytes, opts).map_err(bad)?;
    let nodes = || {
        scene
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.bone.is_some())
    };
    let bones = rig::by_name(nodes().map(|(i, n)| (i, &*n.element.name)));
    let rest = |i: &usize| {
        let node = &scene.nodes[*i];
        let pose = node.bind_pose.as_ref();
        let bound = pose.and_then(|p| ufbx::get_bone_pose(p, node));
        place(&bound.map_or(node.node_to_world, |b| b.bone_to_world))
    };
    let rest = bones.values().map(rest).collect();
    let stack = scene.anim_stacks.get(clip);
    let stack = stack.ok_or_else(|| AppError::new(ErrorCode::NoAnimation))?;
    let mut frames = vec![];
    for t in times(stack.time_end - stack.time_begin)? {
        cancel.check()?;
        let now = ufbx::evaluate_scene(
            &scene,
            &stack.anim,
            stack.time_begin + t,
            Default::default(),
        );
        let now = now.map_err(bad)?;
        let places = bones.values().map(|i| place(&now.nodes[*i].node_to_world));
        frames.push((t, places.collect()));
    }
    Ok(Moves {
        bones: in_order(bones),
        rest,
        frames,
    })
}

/// 파일에서의 차례 대신 이름의 차례로 가리킨다.
fn in_order(bones: Bones) -> Bones {
    bones.into_keys().zip(0..).collect()
}

fn from_glb(bytes: &[u8], clip: usize, cancel: &Cancel) -> Result<Moves> {
    // 잘못된 파일은 여기서 걸린다.
    open("glb", bytes, &|_| None, false)?;
    let tree = Tree::read(bytes)?;
    let (json, rest) = parse(bytes)?;
    let data = inside(&json, rest).ok_or_else(outside)?;
    let doc = document(bytes)?;
    let clip = doc.animations().nth(clip);
    let clip = clip.ok_or_else(|| AppError::new(ErrorCode::NoAnimation))?;
    let mut tracks = vec![];
    for channel in clip.channels() {
        let reader = channel.reader(|_| Some(data));
        let keys: Vec<f32> = reader.read_inputs().ok_or_else(broken)?.collect();
        let four = |[x, y, z]: [f32; 3]| [x, y, z, 0.0];
        let mut values: Vec<[f32; 4]> = match reader.read_outputs().ok_or_else(broken)? {
            ReadOutputs::Translations(t) => t.map(four).collect(),
            ReadOutputs::Rotations(r) => r.into_f32().collect(),
            ReadOutputs::Scales(s) => s.map(four).collect(),
            ReadOutputs::MorphTargetWeights(_) => continue,
        };
        let how = channel.sampler().interpolation();
        if how == Interpolation::CubicSpline {
            // ponytail: 앞뒤의 기울기는 버리고 값 사이를 곧게 잇는다. 키가 드문 곡선이 눈에 띄면 기울기를 쓴다.
            values = values.into_iter().skip(1).step_by(3).collect();
        }
        if keys.is_empty() || values.len() < keys.len() {
            return Err(broken());
        }
        let target = channel.target();
        tracks.push((target.node().index(), target.property(), how, keys, values));
    }
    let end = tracks.iter().filter_map(|t| t.3.last()).copied();
    let end = f64::from(end.fold(0.0, f32::max));
    let places = |world: &[Matrix]| tree.bones.values().map(|i| place(&world[*i])).collect();
    let mut frames = vec![];
    for t in times(end)? {
        cancel.check()?;
        let mut local = tree.local.clone();
        for (node, property, how, keys, values) in &tracks {
            let after = keys.partition_point(|k| f64::from(*k) <= t);
            let (a, b) = (after.saturating_sub(1), after.min(keys.len() - 1));
            let long = f64::from(keys[b] - keys[a]);
            let part = match how {
                Interpolation::Step => 0.0,
                _ if long <= 0.0 => 0.0,
                _ => (t - f64::from(keys[a])) / long,
            };
            let [from, to] = [a, b].map(|i| values[i].map(f64::from));
            let to = match property {
                // 같은 방향도 부호가 반대인 두 값으로 적을 수 있다.
                Property::Rotation
                    if from.iter().zip(to).map(|(a, b)| a * b).sum::<f64>() < 0.0 =>
                {
                    to.map(|v| -v)
                }
                _ => to,
            };
            let [x, y, z, w] = [0, 1, 2, 3].map(|i| from[i] + (to[i] - from[i]) * part);
            let node = &mut local[*node];
            match property {
                Property::Translation => node.translation = Vec3 { x, y, z },
                Property::Rotation => node.rotation = ufbx::quat_normalize(Quat { x, y, z, w }),
                Property::Scale => node.scale = Vec3 { x, y, z },
                Property::MorphTargetWeights => {}
            }
        }
        frames.push((t, places(&tree.world(&local))));
    }
    let rest = places(&tree.world(&tree.local));
    Ok(Moves {
        bones: in_order(tree.bones),
        rest,
        frames,
    })
}

fn document(glb: &[u8]) -> Result<gltf::Document> {
    let read = gltf::Gltf::from_slice_without_validation(glb);
    Ok(read.map_err(|e| broken().with_detail(e))?.document)
}

fn outside() -> AppError {
    AppError::new(ErrorCode::InvalidInput)
        .with_detail("자료가 파일 밖에 있거나 나뉘어 있는 GLB에는 쓸 수 없습니다")
}

/// GLB에 적힌 노드의 부모와 처음 자세.
struct Tree {
    /// 부모가 먼저 오는 차례와 그 부모.
    order: Vec<(usize, Option<usize>)>,
    local: Vec<Transform>,
    bones: Bones,
}

impl Tree {
    fn read(glb: &[u8]) -> Result<Self> {
        let doc = document(glb)?;
        let local = doc.nodes().map(|n| {
            let (t, [x, y, z, w], s) = n.transform().decomposed();
            let vec = |v: [f32; 3]| {
                let [x, y, z] = v.map(f64::from);
                Vec3 { x, y, z }
            };
            let [x, y, z, w] = [x, y, z, w].map(f64::from);
            Transform {
                translation: vec(t),
                rotation: Quat { x, y, z, w },
                scale: vec(s),
            }
        });
        let local: Vec<_> = local.collect();
        let scene = doc.default_scene().or_else(|| doc.scenes().next());
        let mut left: Vec<_> = scene
            .iter()
            .flat_map(|s| s.nodes())
            .map(|n| (n, None))
            .collect();
        // 노드가 서로를 자식으로 둔 잘못된 파일도 있으므로 한 번 지난 노드는 다시 보지 않는다.
        let (mut seen, mut order) = (vec![false; local.len()], vec![]);
        let mut names = vec![];
        while let Some((node, parent)) = left.pop() {
            let i = node.index();
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            order.push((i, parent));
            names.push((i, node.name().unwrap_or_default().to_owned()));
            left.extend(node.children().map(|c| (c, Some(i))));
        }
        // 뼈와 이름이 같은 물체가 있을 수 있다. 모양 없이 동작만 든 파일에는 뼈라는 표시가 없다.
        let joints: Vec<_> = doc
            .skins()
            .flat_map(|s| s.joints())
            .map(|j| j.index())
            .collect();
        names.retain(|(i, _)| joints.is_empty() || joints.contains(i));
        let mut bones = rig::by_vrm(&parse(glb)?.0)
            .unwrap_or_else(|| rig::by_name(names.iter().map(|(i, n)| (*i, &**n))));
        bones.retain(|_, i| seen.get(*i) == Some(&true));
        Ok(Self {
            order,
            local,
            bones,
        })
    }

    fn world(&self, local: &[Transform]) -> Vec<Matrix> {
        let mut world: Vec<_> = local.iter().map(transform_to_matrix).collect();
        for (i, parent) in &self.order {
            if let Some(parent) = parent {
                world[*i] = matrix_mul(&world[*parent], &world[*i]);
            }
        }
        world
    }

    /// 동작을 따라 했을 때 프레임마다 뼈의 방향(부모에서 본 것)과 엉덩이의 자리. 방향은 `both`의 차례다.
    fn follow(&self, moves: &Moves, floor: f64) -> Vec<(Vec<Quat>, Vec3)> {
        let world = self.world(&self.local);
        let mine = |key: &str| self.bones.get(key).map(|i| place(&world[*i]));
        let theirs = |key: &str| moves.bones.get(key).map(|i| moves.rest[*i]);

        // 두 사람이 같은 쪽을 보게 한다.
        let across = |at: &dyn Fn(&str) -> Option<Place>| {
            let [l, r] = ["leftUpperLeg", "rightUpperLeg"].map(|k| at(k).unwrap_or_default().0);
            Vec3 {
                y: 0.0,
                ..sub(l, r)
            }
        };
        let turn = between(across(&theirs), across(&mine));
        let turned = |(p, q): Place| (quat_rotate_vec3(turn, p), quat_mul(turn, q));
        let theirs = |key: &str| theirs(key).map(turned);

        let fix = fixes(&mine, &theirs);
        // 처음 자세의 방향에 곱하면 그 순간의 방향이 되는 값의 뒷부분.
        let off: BTreeMap<_, _> = self
            .both(moves)
            .map(|(key, i, from)| {
                let (_, me) = place(&world[i]);
                let (_, you) = turned(moves.rest[from]);
                let fix = fix.get(key).copied().unwrap_or(STILL);
                (i, (from, quat_mul(quat_mul(back(you), fix), me)))
            })
            .collect();

        let leg = |at: &dyn Fn(&str) -> Option<Place>| {
            let of = |side: &str| {
                let [a, b, c] = ["UpperLeg", "LowerLeg", "Foot"]
                    .map(|k| at(&format!("{side}{k}")).unwrap_or_default().0);
                long(sub(a, b)) + long(sub(b, c))
            };
            (of("left") + of("right")) / 2.0
        };
        let (my_leg, your_leg) = (leg(&mine), leg(&theirs).max(1e-9));
        let ratio = my_leg / your_leg;
        let my_soles = soles(&mine, floor);
        // 바닥이 0이 아닌 동작 파일도 있다. 그러면 발목의 높이가 이 모델과 같은 비율이라고 본다.
        let ankle = |at: &dyn Fn(&str) -> Option<Place>| {
            let y = ["leftFoot", "rightFoot"].map(|k| at(k).unwrap_or_default().0.y);
            y[0].min(y[1])
        };
        let your_floor = match ankle(&theirs) {
            y if (0.0..your_leg / 4.0).contains(&y) => 0.0,
            y => y - (ankle(&mine) - floor) / ratio,
        };
        let your_soles = soles(&theirs, your_floor);

        let hips = self.bones["hips"];
        let above = self
            .order
            .iter()
            .find(|(i, _)| *i == hips)
            .and_then(|o| o.1);
        let into = above.map(|p| matrix_invert(&world[p]));
        let rest_hips = [mine("hips"), theirs("hips")].map(|p| p.unwrap_or_default().0);
        let frame = |(_, places): &(f64, Vec<Place>)| {
            let places: Vec<_> = places.iter().map(|p| turned(*p)).collect();
            let mut now: Vec<Place> = world.iter().map(place).collect();
            let mut turns = vec![];
            for (i, parent) in &self.order {
                let above = parent.map(|p| (now[p], place(&world[p])));
                let (at, was) = above.unwrap_or_default();
                let was_me = place(&world[*i]);
                if above.is_some() {
                    // 뼈의 길이는 그대로이고 부모를 따라 돈다.
                    let swing = quat_mul(at.1, back(was.1));
                    now[*i] = (
                        add(at.0, quat_rotate_vec3(swing, sub(was_me.0, was.0))),
                        quat_mul(swing, was_me.1),
                    );
                }
                if let Some((from, off)) = off.get(i) {
                    now[*i].1 = quat_mul(places[*from].1, *off);
                    let up = above.map_or(STILL, |_| at.1);
                    turns.push((*i, quat_mul(back(up), now[*i].1)));
                }
                if *i == hips {
                    let went = sub(places[moves.bones["hips"]].0, rest_hips[1]);
                    now[*i].0 = add(rest_hips[0], times_by(went, ratio));
                }
            }
            // 발이 닿는 높이를 맞춘다. 몸의 비율이 달라 그대로 두면 떠 있거나 파묻힌다.
            let lowest = |soles: &[(String, Vec3)], at: &dyn Fn(&str) -> Place| {
                let y = soles.iter().map(|(key, sole)| {
                    let (p, q) = at(key);
                    p.y + quat_rotate_vec3(q, *sole).y
                });
                y.fold(f64::INFINITY, f64::min)
            };
            let me = lowest(&my_soles, &|k| now[self.bones[k]]) - floor;
            let you = lowest(&your_soles, &|k| places[moves.bones[k]]) - your_floor;
            let mut at = now[hips].0;
            at.y += settled(you * ratio, my_leg * NEAR_FLOOR) - me;
            turns.sort_unstable_by_key(|(i, _)| *i);
            (
                turns.into_iter().map(|t| t.1).collect(),
                into.map_or(at, |into| transform_position(&into, at)),
            )
        };
        moves.frames.iter().map(frame).collect()
    }

    /// 양쪽에 다 있는 뼈의 이름과, 이 모델의 노드와, 동작에서의 차례.
    fn both<'a>(&'a self, moves: &'a Moves) -> impl Iterator<Item = (&'a str, usize, usize)> {
        self.bones
            .iter()
            .filter_map(|(key, i)| Some((&**key, *i, *moves.bones.get(key)?)))
    }
}

/// `near`보다 작은 높이를 없앤다. 뛰어오르는 동작이 끊기지 않게 그 두 배까지는 이어서 되살린다.
fn settled(height: f64, near: f64) -> f64 {
    let left = ((height.abs() - near) * 2.0).clamp(0.0, height.abs());
    left.copysign(height)
}

const STILL: Quat = Quat {
    x: 0.0,
    y: 0.0,
    z: 0.0,
    w: 1.0,
};

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    add(a, times_by(b, -1.0))
}
fn times_by(a: Vec3, k: f64) -> Vec3 {
    Vec3 {
        x: a.x * k,
        y: a.y * k,
        z: a.z * k,
    }
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}
fn long(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
fn back(q: Quat) -> Quat {
    Quat {
        x: -q.x,
        y: -q.y,
        z: -q.z,
        w: q.w,
    }
}

/// `a`를 `b` 쪽으로 가장 조금 돌리는 회전.
fn between(a: Vec3, b: Vec3) -> Quat {
    let (la, lb) = (long(a), long(b));
    if la < 1e-9 || lb < 1e-9 {
        return STILL;
    }
    let (a, b) = (times_by(a, 1.0 / la), times_by(b, 1.0 / lb));
    let w = 1.0 + dot(a, b);
    if w < 1e-9 {
        // 정반대면 위아래 축으로 돈다. 위아래를 보고 있으면 옆 축으로 돈다.
        return match a.y.abs() < 0.9 {
            true => Quat {
                y: 1.0,
                w: 0.0,
                ..STILL
            },
            false => Quat {
                x: 1.0,
                w: 0.0,
                ..STILL
            },
        };
    }
    let (x, y, z) = (
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    );
    ufbx::quat_normalize(Quat { x, y, z, w })
}

/// 이 모델의 처음 자세를 동작의 기준 자세로 바꾸는 회전. 팔다리와 손가락만 맞춘다. 몸통과 어깨는 자세가
/// 아니라 뼈를 놓은 자리가 달라서 방향이 다르다.
fn fixes(
    mine: &dyn Fn(&str) -> Option<Place>,
    theirs: &dyn Fn(&str) -> Option<Place>,
) -> BTreeMap<String, Quat> {
    let mut fixes = BTreeMap::new();
    for side in ["left", "right"] {
        let mut chain = |bones: &[&str], start: Quat| {
            let mut fix = start;
            for pair in bones.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(|k| format!("{side}{k}"));
                let dir = |at: &dyn Fn(&str) -> Option<Place>| Some(sub(at(&b)?.0, at(&a)?.0));
                if let Some((me, you)) = dir(mine).zip(dir(theirs)) {
                    let me = quat_rotate_vec3(fix, me);
                    fix = quat_mul(between(me, you), fix);
                }
                fixes.insert(a, fix);
            }
            // 끝 뼈에는 방향을 알려 줄 다음 뼈가 없다.
            if let Some(last) = bones.last() {
                fixes.insert(format!("{side}{last}"), fix);
            }
            fix
        };
        let hand = chain(&["UpperArm", "LowerArm", "Hand", "Middle1"], STILL);
        for finger in ["Thumb", "Index", "Middle", "Ring", "Little"] {
            let bones = [1, 2, 3].map(|n| format!("{finger}{n}"));
            chain(&bones.each_ref().map(|b| &**b), hand);
        }
        chain(&["UpperLeg", "LowerLeg", "Foot"], STILL);
        // 발은 두 자세 모두 바닥을 딛고 있으므로 발끝이 보는 쪽만 맞춘다.
        let toes = |at: &dyn Fn(&str) -> Option<Place>| {
            let [a, b] = ["Foot", "Toes"].map(|k| Some(at(&format!("{side}{k}"))?.0));
            Some(Vec3 {
                y: 0.0,
                ..sub(b?, a?)
            })
        };
        let foot = toes(mine)
            .zip(toes(theirs))
            .map_or(STILL, |(me, you)| between(me, you));
        for key in ["Foot", "Toes"] {
            fixes.insert(format!("{side}{key}"), foot);
        }
    }
    fixes
}

/// 바닥에 닿는 자리와 그 자리가 붙은 뼈. 발꿈치, 발볼, 발끝이고 뼈에서 본 자리로 적는다.
fn soles(at: &dyn Fn(&str) -> Option<Place>, floor: f64) -> Vec<(String, Vec3)> {
    let mut out = vec![];
    for side in ["left", "right"] {
        let [foot, toes] = ["Foot", "Toes"].map(|k| format!("{side}{k}"));
        let Some((ankle, turn)) = at(&foot) else {
            continue;
        };
        let down = |p: Vec3| Vec3 { y: floor, ..p };
        let ball = at(&toes);
        let heel = ball.map_or(ankle, |(b, _)| add(ankle, times_by(sub(b, ankle), -HEEL)));
        out.push((foot, quat_rotate_vec3(back(turn), sub(down(heel), ankle))));
        if let Some((ball, turn)) = ball {
            let tip = add(ball, times_by(sub(ball, ankle), TIP));
            for p in [ball, tip] {
                out.push((
                    toes.clone(),
                    quat_rotate_vec3(back(turn), sub(down(p), ball)),
                ));
            }
        }
    }
    out
}

/// 만든 자세를 새 동작으로 적는다.
fn write(
    json: &mut Value,
    rest: &mut Cow<'_, [u8]>,
    moves: &Moves,
    tree: &Tree,
    made: &[(Vec<Quat>, Vec3)],
    name: &str,
) -> Result<()> {
    let mut data = inside(json, rest).ok_or_else(outside)?.to_vec();
    let mut add = |json: &mut Value, kind: &str, rows: Vec<Vec<f64>>, ends: bool| {
        let bytes: Vec<Vec<u8>> = rows
            .iter()
            .map(|r| r.iter().flat_map(|v| (*v as f32).to_le_bytes()).collect())
            .collect();
        let mut kind = json!({ "componentType": 5126, "type": kind, "count": rows.len() });
        if ends {
            let end = |r: Option<&Vec<f64>>| json!([r.map_or(0.0, |r| r[0]) as f32]);
            (kind["min"], kind["max"]) = (end(rows.first()), end(rows.last()));
        }
        push(json, &mut data, kind, 0, bytes.iter().map(Vec::as_slice))
    };
    let time = moves.frames.iter().map(|f| vec![f.0]).collect();
    let input = add(json, "SCALAR", time, true);
    let (mut samplers, mut channels) = (vec![], vec![]);
    let mut track = |output: Value, node: usize, path: &str| {
        channels
            .push(json!({ "sampler": samplers.len(), "target": { "node": node, "path": path } }));
        samplers.push(json!({ "input": input, "output": output }));
    };
    let mut nodes: Vec<_> = tree.both(moves).map(|(_, i, _)| i).collect();
    nodes.sort_unstable();
    for (at, node) in nodes.iter().enumerate() {
        let mut before = STILL;
        let turns = made.iter().map(|(turns, _)| {
            before = ufbx::quat_fix_antipodal(turns[at], before);
            vec![before.x, before.y, before.z, before.w]
        });
        let turns = turns.collect();
        track(add(json, "VEC4", turns, false), *node, "rotation");
    }
    let went = made.iter().map(|(_, p)| vec![p.x, p.y, p.z]).collect();
    track(
        add(json, "VEC3", went, false),
        tree.bones["hips"],
        "translation",
    );

    // 행렬로 적은 노드는 규격이 움직이지 못하게 하므로 나누어 적는다.
    for i in nodes {
        let node = json["nodes"][i].as_object_mut().ok_or_else(broken)?;
        if node.remove("matrix").is_some() {
            let Transform {
                translation: t,
                rotation: r,
                scale: s,
            } = tree.local[i];
            node.insert("translation".into(), json!([t.x, t.y, t.z]));
            node.insert("rotation".into(), json!([r.x, r.y, r.z, r.w]));
            node.insert("scale".into(), json!([s.x, s.y, s.z]));
        }
    }

    let clip = json!({ "name": name, "samplers": samplers, "channels": channels });
    let all = json.as_object_mut().ok_or_else(broken)?;
    let clips = all.entry("animations").or_insert_with(|| json!([]));
    clips.as_array_mut().ok_or_else(broken)?.push(clip);

    data.resize(data.len().next_multiple_of(4), 0);
    let len = u32::try_from(data.len()).map_err(|_| AppError::new(ErrorCode::LimitExceeded))?;
    json["buffers"][0]["byteLength"] = json!(len);
    *rest = Cow::Owned([&len.to_le_bytes()[..], b"BIN\0", &data].concat());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn worn(glb: &[u8], motion: (&str, &[u8]), clip: u32) -> Result<Vec<u8>> {
        wear(glb, motion, clip, "걷기", &Cancel::default())
    }

    /// 프레임마다 이름으로 찾은 뼈의 자리와 방향.
    fn moves(format: &str, bytes: &[u8], clip: usize) -> Moves {
        match format {
            "fbx" => from_fbx(bytes, clip, &Cancel::default()).unwrap(),
            _ => from_glb(bytes, clip, &Cancel::default()).unwrap(),
        }
    }

    fn way(m: &Moves, at: &[Place], from: &str, to: &str) -> Vec3 {
        let v = sub(at[m.bones[to]].0, at[m.bones[from]].0);
        times_by(v, 1.0 / long(v))
    }

    /// 팔다리가 원본과 같은 쪽을 보는지 프레임마다 본다. `turn`은 원본을 돌려 놓은 만큼이다.
    fn follows(original: &Moves, copy: &Moves, turn: Quat) {
        assert_eq!(original.frames.len(), copy.frames.len());
        for ((t, a), (u, b)) in original.frames.iter().zip(&copy.frames) {
            assert!((t - u).abs() < 1e-4);
            for side in ["left", "right"] {
                for (from, to) in [
                    ("UpperArm", "LowerArm"),
                    ("LowerArm", "Hand"),
                    ("UpperLeg", "LowerLeg"),
                    ("LowerLeg", "Foot"),
                ] {
                    let [from, to] = [from, to].map(|k| format!("{side}{k}"));
                    let you = quat_rotate_vec3(turn, way(original, a, &from, &to));
                    let off = long(sub(you, way(copy, b, &from, &to)));
                    assert!(off < 1e-3, "{from} {t}: {off}");
                }
            }
        }
    }

    /// 프레임마다 두 발의 상자에서 가장 낮은 곳. 상자는 뼈에 단단히 붙어 있다.
    fn lowest(m: &Moves) -> Vec<f64> {
        let corner = |side: &str, foot: bool, i: usize| {
            let x = if side == "left" { 0.1 } else { -0.1 };
            let z = if foot { [-0.05, 0.13] } else { [0.13, 0.2] };
            Vec3 {
                x: x + [-0.04, 0.04][i & 1],
                y: [0.0, 0.07][i >> 1 & 1],
                z: z[i >> 2],
            }
        };
        let low = |(_, at): &(f64, Vec<Place>)| {
            let mut low = f64::INFINITY;
            for side in ["left", "right"] {
                for (name, foot) in [("Foot", true), ("Toes", false)] {
                    let bone = m.bones[&format!("{side}{name}")];
                    let ((was, turn), (now, turned)) = (m.rest[bone], at[bone]);
                    for i in 0..8 {
                        let p = quat_rotate_vec3(back(turn), sub(corner(side, foot, i), was));
                        low = low.min(add(now, quat_rotate_vec3(turned, p)).y);
                    }
                }
            }
            low
        };
        m.frames.iter().map(low).collect()
    }

    #[test]
    fn tc_m09_02_limbs_follow_a_motion_made_for_another_body() {
        let (person, motion) = (file("person.glb"), file("motion.fbx"));
        let glb = worn(&person, ("fbx", &motion), 0).unwrap();
        let info = open("glb", &glb, &|_| None, false).unwrap().info;
        assert_eq!(info.clips.len(), 1);
        assert_eq!(
            (&*info.clips[0].name, info.clips[0].duration_ms),
            ("걷기", 1000)
        );
        // 팔을 옆으로 뻗은 자세에서 만든 동작을, 팔을 내린 자세의 사람이 따라 한다.
        let original = moves("fbx", &motion, 0);
        let copy = moves("glb", &glb, 0);
        follows(&original, &copy, STILL);
        // 옮긴 동작을 다시 다른 모델로 옮겨도 같다.
        let again = worn(&person, ("glb", &glb), 0).unwrap();
        follows(&original, &moves("glb", &again, 0), STILL);
    }

    #[test]
    fn tc_m09_03_feet_stay_on_the_floor() {
        let (person, motion) = (file("person.glb"), file("motion.fbx"));
        let walk = worn(&person, ("fbx", &motion), 0).unwrap();
        for low in lowest(&moves("glb", &walk, 0)) {
            assert!(low.abs() < 0.01, "{low}");
        }
        // 뛰는 동작은 바닥에 붙이지 않는다. 40cm를 다리 길이의 비율만큼 뛴다.
        let jump = worn(&person, ("fbx", &motion), 1).unwrap();
        let low = lowest(&moves("glb", &jump, 0));
        let high = low.iter().copied().fold(0.0, f64::max);
        assert!(low[0].abs() < 0.01 && low[30].abs() < 0.01, "{low:?}");
        assert!((0.28..0.36).contains(&high), "{high}");
    }

    #[test]
    fn tc_m09_02_a_body_may_face_anywhere_and_stand_under_a_scaled_node() {
        let motion = file("motion.fbx");
        // 사람을 뒤로 돌려세우고 cm로 만든 것처럼 노드 밑에 둔다.
        let turned = edit(&file("person.glb"), |json, _| {
            let nodes = json["nodes"].as_array_mut().unwrap();
            for (key, size) in [("translation", 100.0)] {
                for node in nodes.iter_mut().filter(|n| n.get(key).is_some()) {
                    for v in node[key].as_array_mut().unwrap() {
                        *v = json!(v.as_f64().unwrap() * size);
                    }
                }
            }
            nodes.push(json!({
                "name": "위", "children": [0], "rotation": [0.0, 1.0, 0.0, 0.0], "scale": [0.01, 0.01, 0.01],
            }));
            json["scenes"][0]["nodes"] = json!([18, 19]);
            Ok(())
        })
        .unwrap();
        let glb = worn(&turned, ("fbx", &motion), 0).unwrap();
        let around = Quat {
            y: 1.0,
            w: 0.0,
            ..STILL
        };
        follows(&moves("fbx", &motion, 0), &moves("glb", &glb, 0), around);
    }

    #[test]
    fn tc_m09_02_other_clips_and_the_shape_are_kept() {
        let (person, motion) = (file("person.glb"), file("motion.fbx"));
        let one = worn(&person, ("fbx", &motion), 0).unwrap();
        let two = wear(&one, ("fbx", &motion), 1, "뛰기", &Cancel::default()).unwrap();
        let info = |glb: &[u8]| open("glb", glb, &|_| None, false).unwrap().info;
        let (before, after) = (info(&person), info(&two));
        let names: Vec<_> = after.clips.iter().map(|c| &*c.name).collect();
        assert_eq!(names, ["걷기", "뛰기"]);
        assert_eq!(before.topology, after.topology);
        assert_eq!(before.size, after.size);
        // 먼저 있던 동작의 자세가 그대로다.
        follows(&moves("glb", &one, 0), &moves("glb", &two, 0), STILL);
    }

    #[test]
    fn tc_m09_02_a_moving_bone_is_not_written_as_a_matrix() {
        // 규격은 행렬로 적은 노드를 움직이지 못하게 한다.
        let person = edit(&file("person.glb"), |json, _| {
            for node in json["nodes"].as_array_mut().unwrap() {
                let node = node.as_object_mut().unwrap();
                if let Some(at) = node.remove("translation") {
                    let (x, y, z) = (&at[0], &at[1], &at[2]);
                    let all = json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]);
                    node.insert("matrix".into(), all);
                }
            }
            Ok(())
        });
        let motion = file("motion.fbx");
        let glb = worn(&person.unwrap(), ("fbx", &motion), 0).unwrap();
        let json = parse(&glb).unwrap().0;
        for channel in json["animations"][0]["channels"].as_array().unwrap() {
            let node = channel["target"]["node"].as_u64().unwrap() as usize;
            assert_eq!(json["nodes"][node].get("matrix"), None);
        }
        follows(&moves("fbx", &motion, 0), &moves("glb", &glb, 0), STILL);
    }

    #[test]
    fn tc_m09_02_what_cannot_be_moved_says_why() {
        let (person, motion) = (file("person.glb"), file("motion.fbx"));
        let why = |r: Result<Vec<u8>>| {
            let e = r.unwrap_err();
            (e.code, e.detail.unwrap_or_default())
        };
        // 뼈 둘뿐인 로봇은 사람이 아니다. 어느 쪽의 어느 뼈가 없는지 알린다.
        let (code, detail) = why(worn(&file("robot.glb"), ("fbx", &motion), 0));
        assert_eq!(code, ErrorCode::InvalidInput);
        assert!(
            detail.contains("이 모델") && detail.contains("왼쪽 위팔"),
            "{detail}"
        );
        let (code, detail) = why(worn(&person, ("fbx", &file("robot.fbx")), 0));
        assert_eq!(code, ErrorCode::InvalidInput);
        assert!(detail.contains("동작 파일"), "{detail}");

        assert_eq!(
            why(worn(&person, ("glb", &person), 0)).0,
            ErrorCode::NoAnimation
        );
        assert_eq!(
            why(worn(&person, ("fbx", &motion), 9)).0,
            ErrorCode::NoAnimation
        );
        assert_eq!(
            why(worn(&person, ("obj", &motion), 0)).0,
            ErrorCode::InvalidInput
        );
        let cut = &motion[..motion.len() / 2];
        assert_eq!(
            why(worn(&person, ("fbx", cut), 0)).0,
            ErrorCode::FileTruncated
        );
        let stop = Cancel::default();
        stop.cancel();
        let stopped = wear(&person, ("fbx", &motion), 0, "걷기", &stop);
        assert_eq!(why(stopped).0, ErrorCode::Cancelled);
    }

    /// 실행: `STUDIO_BODY`와 `STUDIO_MOTION`에 파일의 경로를, `STUDIO_OUT`에 만들 파일의 경로를 적는다.
    #[test]
    #[ignore = "사람이 받은 파일로 해 볼 때만 실행한다"]
    fn real_try() {
        let read = |key| std::fs::read(std::env::var(key).unwrap()).unwrap();
        let motion = std::env::var("STUDIO_MOTION").unwrap();
        let clip = std::env::var("STUDIO_CLIP").map_or(0, |c| c.parse().unwrap());
        let format = motion.rsplit('.').next().unwrap().to_owned();
        let glb = wear(
            &read("STUDIO_BODY"),
            (&format, &read("STUDIO_MOTION")),
            clip,
            "걷기",
            &Cancel::default(),
        )
        .unwrap();
        std::fs::write(std::env::var("STUDIO_OUT").unwrap(), glb).unwrap();
    }
}
