//! 원래 모델의 색과 굴곡을, 겉면을 펼친 모델의 텍스처 한 장으로 옮긴다(베이크).
//!
//! 두 모델은 같은 메시와 재질 묶음을 같은 차례로 가져야 한다. 면을 줄이고 UV를 펼친 모델은 그렇다. 묶음끼리만
//! 견주므로 몸을 덮은 옷의 색이 몸에 묻지 않는다.

use std::{collections::HashMap, io::Cursor};

use image::{ImageReader, RgbaImage};
use rayon::prelude::*;
use serde_json::{Value, json};
use studio_core::{AppError, Cancel, ErrorCode, ModelTextured, Result};

use super::{
    HARMLESS, check,
    check::has_faces,
    fit::{broken, compact, edit, inside, keep_used, only_uses, parse, refs},
    motion::document,
    open,
    reduce::{push, put_back},
    surface::{Near, Point, Tree, Triangle, cross, dot, length, normal, sub},
    uv,
};
use crate::pixel::LINEAR;

/// 고를 수 있는 텍스처의 가로세로.
pub const SIDES: [u32; 3] = [1024, 2048, 4096];
/// 텍셀 하나를 가로세로 이만큼씩 나눠 보고 고르게 섞는다.
const FINE: u32 = 2;
/// 텍셀 하나에서 둘레가 막혔는지 보는 횟수. `FINE`의 제곱으로 나누어떨어진다.
const RAYS: u32 = 16;
/// 그늘의 잡티를 없애려고 둘레의 이만큼까지 고르게 섞는다. 조각 사이의 절반이라 다른 조각과 섞이지 않는다.
const SOFT: u32 = uv::GAP / 2;
/// 모델 대각선의 이만큼 안에 있는 것만 그늘을 만든다. 멀리 있는 것까지 보면 움직일 때 어색하다.
const SHADE: f64 = 0.1;
/// 대각선의 이만큼보다 멀리서 가져온 색은 믿기 어렵다.
const APART: f64 = 0.02;
/// 한꺼번에 풀어 놓을 그림의 픽셀 수.
const MAX_DOTS: u64 = 1 << 28;

type V = [f64; 3];

fn mix<const N: usize>(all: &[[f32; N]], ids: [u32; 3], by: V) -> [f64; N] {
    std::array::from_fn(|i| {
        (0..3)
            .map(|k| f64::from(all[ids[k] as usize][i]) * by[k])
            .sum()
    })
}

fn unit(v: V) -> V {
    let long = length(v);
    if long > 0.0 {
        v.map(|x| x / long)
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn blend(base: [V; 3], by: V) -> V {
    std::array::from_fn(|i| (0..3).map(|k| base[k][i] * by[k]).sum())
}

/// `v`를 세 방향의 합으로 나타내는 비율. 세 방향이 한 면에 있으면 없다.
fn along([a, b, c]: [V; 3], v: V) -> Option<V> {
    let whole = dot(a, cross(b, c));
    let by = [
        dot(v, cross(b, c)),
        dot(v, cross(c, a)),
        dot(v, cross(a, b)),
    ];
    (whole.abs() > 1e-30).then(|| by.map(|x| x / whole))
}

/// 재질이 같은 면 한 묶음.
struct Part {
    at: (usize, usize),
    points: Vec<Point>,
    faces: Vec<[u32; 3]>,
    normals: Option<Vec<[f32; 3]>>,
    tangents: Option<Vec<[f32; 4]>>,
    uv: Vec<Vec<[f32; 2]>>,
    colors: Option<Vec<[f32; 4]>>,
    /// 처음 자세에서 놓인 자리.
    placed: Vec<Point>,
    /// 놓인 길이가 만든 길이의 몇 배인지.
    grown: f64,
    material: Option<usize>,
    /// 앱이 펼친 UV의 칸.
    set: Option<usize>,
}

impl Part {
    fn triangle(&self, face: u32) -> Triangle {
        self.faces[face as usize].map(|i| self.points[i as usize])
    }

    /// `set`번째 UV로 그린 굴곡 그림이 뜻하는 방향. glTF는 그림의 위쪽이 초록이다.
    fn lay(&self, set: usize) -> Option<Vec<[f32; 4]>> {
        let (normals, uv) = (self.normals.as_ref()?, self.uv.get(set)?);
        let mut sums = vec![([0.0; 3], 0.0); self.points.len()];
        for ids in &self.faces {
            let [a, b, c] = ids.map(|i| self.points[i as usize]);
            let [ua, ub, uc] = ids.map(|i| uv[i as usize].map(f64::from));
            let (e, f) = (sub(b, a), sub(c, a));
            let (du, dv) = (
                [ub[0] - ua[0], uc[0] - ua[0]],
                [ua[1] - ub[1], ua[1] - uc[1]],
            );
            let turn = du[0] * dv[1] - du[1] * dv[0];
            let way: V = std::array::from_fn(|i| (e[i] * dv[1] - f[i] * dv[0]) * turn.signum());
            if turn == 0.0 || length(way) == 0.0 {
                continue;
            }
            for k in 0..3 {
                // MikkTSpace처럼 꼭짓점의 각도만큼 센다.
                let [p, q, r] = [k, (k + 1) % 3, (k + 2) % 3].map(|k| self.points[ids[k] as usize]);
                let (x, y) = (unit(sub(q, p)), unit(sub(r, p)));
                let wide = dot(x, y).clamp(-1.0, 1.0).acos();
                let i = ids[k] as usize;
                let up = unit(normals[i].map(f64::from));
                let flat = unit(blend([way, up, up], [1.0, -dot(way, up), 0.0]));
                let (sum, side) = &mut sums[i];
                *sum = blend([*sum, flat, up], [1.0, wide, 0.0]);
                *side += turn.signum() * wide;
            }
        }
        let each = sums.iter().zip(normals).map(|((sum, side), up)| {
            let up = unit(up.map(f64::from));
            // 펼친 넓이가 없는 점은 아무 쪽이나 보게 한다.
            let sum = match length(*sum) > 1e-9 {
                true => *sum,
                false => cross(
                    up,
                    if up[0].abs() < 0.9 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 1.0, 0.0]
                    },
                ),
            };
            let [x, y, z] = unit(sum).map(|v| v as f32);
            [x, y, z, if *side < 0.0 { -1.0 } else { 1.0 }]
        });
        Some(each.collect())
    }

    /// 굴곡 그림의 빨강, 초록, 파랑이 뜻하는 방향.
    fn frame(&self, tangents: &[[f32; 4]], ids: [u32; 3], by: V, up: V) -> [V; 3] {
        let [x, y, z, _] = mix(tangents, ids, by);
        let way = unit([x, y, z]);
        let side = f64::from(tangents[ids[0] as usize][3]);
        [way, cross(up, way).map(|v| v * side), up]
    }

    fn up(&self, face: u32, by: V) -> V {
        let ids = self.faces[face as usize];
        match &self.normals {
            Some(all) => unit(mix(all, ids, by)),
            None => unit(normal(&self.triangle(face))),
        }
    }
}

/// 파일의 면 묶음을 차례대로 읽는다. 면이 아닌 것은 뺀다.
fn parts(glb: &[u8], json: &Value) -> Result<Vec<Part>> {
    let shapes = open("glb", glb, &|_| None, true)?.shapes;
    let (_, rest) = parse(glb)?;
    let data = inside(json, rest).ok_or_else(|| {
        AppError::new(ErrorCode::InvalidInput)
            .with_detail("모양이 파일 밖에 있거나 나뉘어 있는 모델에서는 텍스처를 만들 수 없습니다")
    })?;
    let doc = document(glb)?;
    let mut all = vec![];
    for (mesh, shape) in doc.meshes().zip(&shapes) {
        let mut first = 0;
        for p in mesh.primitives() {
            let reader = p.reader(|_| Some(data));
            let Some(points) = reader.read_positions().filter(|_| has_faces(p.mode())) else {
                continue;
            };
            let points: Vec<_> = points.collect();
            let count = points.len();
            let ids: Vec<u32> = match reader.read_indices() {
                Some(ids) => ids.into_u32().collect(),
                None => (0..count as u32).collect(),
            };
            let sound = |i: &u32| {
                let at = points.get(*i as usize);
                at.is_some_and(|p| p.iter().all(|v| v.is_finite()))
            };
            let faces = check::faces(p.mode(), &ids);
            let faces = faces.filter(|f| f.iter().all(sound)).collect();
            let placed = shape.placed.get(first..first + count).unwrap_or_default();
            first += count;
            let full = |n: usize| (n == count).then_some(()).ok_or_else(broken);
            let normals: Option<Vec<_>> = reader.read_normals().map(Iterator::collect);
            let tangents: Option<Vec<_>> = reader.read_tangents().map(Iterator::collect);
            let colors = reader
                .read_colors(0)
                .map(|c| c.into_rgba_f32().collect::<Vec<_>>());
            let uv = (0..).map_while(|set| reader.read_tex_coords(set));
            let uv: Vec<Vec<_>> = uv.map(|t| t.into_f32().collect()).collect();
            for n in [
                normals.as_ref().map(Vec::len),
                tangents.as_ref().map(Vec::len),
                colors.as_ref().map(Vec::len),
            ]
            .into_iter()
            .flatten()
            .chain(uv.iter().map(Vec::len))
            {
                full(n)?;
            }
            let own = &json["meshes"][mesh.index()]["primitives"][p.index()];
            let set = own["extras"][uv::MARK]["set"].as_u64().map(|s| s as usize);
            all.push(Part {
                at: (mesh.index(), p.index()),
                faces,
                normals,
                tangents,
                colors,
                placed: placed.to_vec(),
                grown: f64::from(shape.grown()),
                material: own["material"].as_u64().map(|m| m as usize),
                set: set.filter(|s| *s < uv.len() && placed.len() == count),
                uv,
                points,
            });
        }
    }
    Ok(all)
}

/// 재질이 가리키는 그림 하나와 붙이는 방법.
struct Slot {
    image: usize,
    set: usize,
    wrap: [u64; 2],
    offset: [f64; 2],
    scale: [f64; 2],
    turn: f64,
    /// 굴곡의 세기나 그늘의 세기.
    strength: f64,
}

impl Slot {
    fn read(json: &Value, of: &Value) -> Result<Option<Self>> {
        let Some(at) = of["index"].as_u64() else {
            return Ok(None);
        };
        let texture = &json["textures"][at as usize];
        let more = texture["extensions"].as_object().into_iter().flatten();
        let mut more = more.filter_map(|(_, e)| e["source"].as_u64());
        let image = texture["source"]
            .as_u64()
            .or(more.next_back())
            .ok_or_else(broken)?;
        let sampler = texture["sampler"]
            .as_u64()
            .map(|s| &json["samplers"][s as usize]);
        let wrap = |name| sampler.and_then(|s| s[name].as_u64()).unwrap_or(10497);
        let moved = &of["extensions"]["KHR_texture_transform"];
        let number = |v: &Value, or: f64| v.as_f64().unwrap_or(or);
        let pair = |v: &Value, or| [number(&v[0], or), number(&v[1], or)];
        let set = moved["texCoord"].as_u64().or(of["texCoord"].as_u64());
        Ok(Some(Self {
            image: image as usize,
            set: set.unwrap_or(0) as usize,
            wrap: [wrap("wrapS"), wrap("wrapT")],
            offset: pair(&moved["offset"], 0.0),
            scale: pair(&moved["scale"], 1.0),
            turn: number(&moved["rotation"], 0.0),
            strength: number(&of["scale"], number(&of["strength"], 1.0)),
        }))
    }

    /// 네 텍셀을 섞은 값(0~1). `light`면 색을 빛의 세기로 바꿔 섞는다.
    fn look(&self, images: &HashMap<usize, RgbaImage>, uv: [f64; 2], light: bool) -> [f64; 4] {
        let Some(image) = images.get(&self.image) else {
            return [1.0; 4];
        };
        let (sin, cos) = self.turn.sin_cos();
        let [u, v] = [uv[0] * self.scale[0], uv[1] * self.scale[1]];
        let at = [
            cos * u + sin * v + self.offset[0],
            cos * v - sin * u + self.offset[1],
        ];
        let sizes = [image.width(), image.height()];
        let near = |i: usize| {
            let size = f64::from(sizes[i]);
            let dot = at[i] * size - 0.5;
            let place = |n: f64| match self.wrap[i] {
                33071 => n.clamp(0.0, size - 1.0),
                33648 => {
                    let n = n.rem_euclid(size * 2.0);
                    n.min(size * 2.0 - 1.0 - n)
                }
                _ => n.rem_euclid(size),
            };
            let low = dot.floor();
            // 좌표가 아주 크거나 숫자가 아니어도 그림 안에 머문다.
            let safe = |n: f64| (place(n) as u32).min(sizes[i] - 1);
            ([safe(low), safe(low + 1.0)], (dot - low).clamp(0.0, 1.0))
        };
        let ((xs, a), (ys, b)) = (near(0), near(1));
        let mut out = [0.0; 4];
        for (x, wx) in [(xs[0], 1.0 - a), (xs[1], a)] {
            for (y, wy) in [(ys[0], 1.0 - b), (ys[1], b)] {
                let dot = image.get_pixel(x, y).0;
                for (i, (out, v)) in out.iter_mut().zip(dot).enumerate() {
                    let v = match light && i < 3 {
                        true => f64::from(LINEAR[usize::from(v)]),
                        false => f64::from(v) / 255.0,
                    };
                    *out += v * wx * wy;
                }
            }
        }
        out
    }
}

/// 재질에서 텍스처에 담을 것.
struct Look {
    base: [f64; 4],
    metal: f64,
    rough: f64,
    glow: V,
    opaque: bool,
    /// 색, 금속과 거칠기, 굴곡, 그늘, 빛.
    slots: [Option<Slot>; 5],
}

impl Look {
    fn read(json: &Value, m: &Value) -> Result<Self> {
        if m["extensions"]["KHR_materials_pbrSpecularGlossiness"].is_object() {
            return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(
                "옛 방식의 재질(specular-glossiness)이라 색을 옮길 수 없습니다. Blender에서 다시 내보내 주세요",
            ));
        }
        let pbr = &m["pbrMetallicRoughness"];
        let number = |v: &Value, or: f64| v.as_f64().unwrap_or(or);
        let slot = |of: &Value| Slot::read(json, of);
        Ok(Self {
            base: std::array::from_fn(|i| number(&pbr["baseColorFactor"][i], 1.0)),
            metal: number(&pbr["metallicFactor"], 1.0),
            rough: number(&pbr["roughnessFactor"], 1.0),
            glow: std::array::from_fn(|i| number(&m["emissiveFactor"][i], 0.0)),
            opaque: matches!(m["alphaMode"].as_str(), None | Some("OPAQUE")),
            slots: [
                slot(&pbr["baseColorTexture"])?,
                slot(&pbr["metallicRoughnessTexture"])?,
                slot(&m["normalTexture"])?,
                slot(&m["occlusionTexture"])?,
                slot(&m["emissiveTexture"])?,
            ],
        })
    }
}

/// `texture`번째 텍스처의 그림.
pub(super) fn picture(json: &Value, data: &[u8], texture: u64) -> Result<RgbaImage> {
    let slot = Slot::read(json, &json!({ "index": texture }))?.ok_or_else(broken)?;
    let look = Look {
        slots: [Some(slot), None, None, None, None],
        ..Look::read(json, &Value::Null)?
    };
    let made = pictures(json, data, &[&look])?.into_values().next();
    made.ok_or_else(broken)
}

/// 묶음마다 겉면의 색.
pub(super) struct Paint {
    parts: HashMap<(usize, usize), (Part, Look)>,
    images: HashMap<usize, RgbaImage>,
}

impl Paint {
    pub(super) fn read(glb: &[u8]) -> Result<Self> {
        let (json, rest) = parse(glb)?;
        let mut all = HashMap::new();
        for part in parts(glb, &json)? {
            let own = part
                .material
                .map_or(&Value::Null, |m| &json["materials"][m]);
            let mut look = Look::read(&json, own)?;
            look.slots[1..].fill_with(|| None);
            all.insert(part.at, (part, look));
        }
        let data = inside(&json, rest).ok_or_else(broken)?;
        let looks: Vec<_> = all.values().map(|(_, look)| look).collect();
        let images = pictures(&json, data, &looks)?;
        Ok(Self { parts: all, images })
    }

    /// 그림이나 정점 색이 있어 자리마다 색이 다른가.
    pub(super) fn colored(&self, at: (usize, usize)) -> bool {
        let own = self.parts.get(&at);
        own.is_some_and(|(part, look)| part.colors.is_some() || look.slots[0].is_some())
    }

    /// `face`번째 면의 한 자리에서 보이는 색(빛의 세기).
    pub(super) fn at(&self, at: (usize, usize), face: u32, by: V) -> [f32; 4] {
        let Some((part, look)) = self.parts.get(&at) else {
            return [1.0; 4];
        };
        let ids = part.faces[face as usize];
        let mut base = look.base;
        if let Some(slot) = &look.slots[0]
            && let Some(uv) = part.uv.get(slot.set)
        {
            let dot = slot.look(&self.images, mix(uv, ids, by), true);
            base = std::array::from_fn(|i| base[i] * dot[i]);
        }
        if let Some(colors) = &part.colors {
            let own = mix(colors, ids, by);
            base = std::array::from_fn(|i| base[i] * own[i]);
        }
        base.map(|v| v as f32)
    }
}

/// 재질들이 쓰는 그림을 푼다.
fn pictures(json: &Value, data: &[u8], looks: &[&Look]) -> Result<HashMap<usize, RgbaImage>> {
    let used = looks.iter().flat_map(|l| l.slots.iter().flatten());
    let mut used: Vec<_> = used.map(|s| s.image).collect();
    used.sort_unstable();
    used.dedup();
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    let bytes = |at: usize| {
        let view = &json["bufferViews"][json["images"][at]["bufferView"].as_u64()? as usize];
        let from = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = view["byteLength"].as_u64()? as usize;
        data.get(from..from.checked_add(len)?)
    };
    let mut left = MAX_DOTS;
    let mut sources = vec![];
    for at in used {
        let own = bytes(at).ok_or_else(|| {
            bad("그림이 파일 밖에 있는 모델입니다. 그림을 넣은 GLB로 다시 내보내 주세요")
        })?;
        let read = || ImageReader::new(Cursor::new(own)).with_guessed_format();
        let size = read()?.into_dimensions()?;
        let dots = u64::from(size.0) * u64::from(size.1);
        left = left.checked_sub(dots).filter(|_| dots > 0).ok_or_else(|| {
            AppError::new(ErrorCode::LimitExceeded)
                .with_detail("모델에 든 그림이 너무 크거나 많습니다")
        })?;
        sources.push((at, own));
    }
    let open = |(at, own): (usize, &[u8])| {
        let read = ImageReader::new(Cursor::new(own)).with_guessed_format()?;
        Ok((at, read.decode()?.to_rgba8()))
    };
    sources.into_par_iter().map(open).collect()
}

/// 텍스처 한 점. 색(sRGB)과 투명도, 굴곡, 그늘·거칠기·금속, 빛(sRGB)을 잇는다.
type Dot = [u8; 13];

fn to_byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn to_srgb(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    to_byte(if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    })
}

/// 구울 묶음과 색을 가져올 묶음.
struct Pair<'a> {
    to: &'a Part,
    from: &'a Part,
    tree: Tree,
    /// 구울 쪽의 굴곡 방향과 가져올 쪽의 굴곡 방향.
    ways: Option<Vec<[f32; 4]>>,
    own: Option<Vec<[f32; 4]>>,
    look: &'a Look,
}

struct Scene<'a> {
    pairs: Vec<Pair<'a>>,
    images: HashMap<usize, RgbaImage>,
    /// 그늘을 만드는 모든 면.
    all: Tree,
    /// 모델의 대각선.
    long: f64,
}

/// 텍셀의 한 자리에서 본 것.
struct Seen {
    base: [f64; 4],
    up: V,
    orm: V,
    glow: V,
    far: bool,
}

impl Scene<'_> {
    /// `by`는 구울 면의 세 꼭짓점을 섞는 비율이고, `spin`은 텍셀마다 다른 수다.
    fn see(&self, pair: &Pair<'_>, face: u32, by: V, turn: u32, spin: [f64; 2]) -> Option<Seen> {
        let Pair { to, from, look, .. } = pair;
        let ids = to.faces[face as usize];
        let (at, up) = (mix(&to.points, ids, by), to.up(face, by));
        let at = at.map(|v| v as f32);
        // 얇은 천의 뒷면이나 옆 손가락이 더 가까울 수 있어, 같은 쪽을 보는 면만 찾는다.
        let same = |t: &Triangle| {
            let way = normal(t);
            dot(way, up) > 0.2 * length(way)
        };
        let near = pair.tree.nearest_of(at, &same);
        let near = near.or_else(|| pair.tree.nearest(at))?;
        let hit = from.faces[near.face as usize];
        let uv = |set: usize| from.uv.get(set).map(|all| mix(all, hit, near.mix));
        let sample = |i: usize, light: bool| {
            let slot = look.slots[i].as_ref()?;
            Some((slot.look(&self.images, uv(slot.set)?, light), slot.strength))
        };

        let mut base = look.base;
        if let Some((dot, _)) = sample(0, true) {
            base = std::array::from_fn(|i| base[i] * dot[i]);
        }
        if let Some(colors) = &from.colors {
            let own = mix(colors, hit, near.mix);
            base = std::array::from_fn(|i| base[i] * own[i]);
        }
        if look.opaque {
            base[3] = 1.0;
        }
        let [_, rough, metal, _] = sample(1, false).map_or([1.0; 4], |s| s.0);
        let glow = sample(4, true).map_or([1.0; 4], |s| s.0);

        let smooth = from.up(near.face, near.mix);
        let mut facing = smooth;
        if let (Some((dot, scale)), Some(own)) = (sample(2, false), &pair.own) {
            let [x, y, z, _] = dot.map(|v| v * 2.0 - 1.0);
            let frame = from.frame(own, hit, near.mix, smooth);
            facing = unit(blend(frame, [x * scale, y * scale, z]));
        }
        let up = match &pair.ways {
            Some(ways) => {
                let frame = to.frame(ways, ids, by, up);
                along(frame, facing).map_or([0.0, 0.0, 1.0], unit)
            }
            None => [0.0, 0.0, 1.0],
        };

        let mut shade = self.shade(from, &near, smooth, turn, spin);
        if let Some((dot, strength)) = sample(3, false) {
            shade = shade.min(1.0 + strength * (dot[0] - 1.0));
        }
        Some(Seen {
            base,
            up,
            orm: [shade, look.rough * rough, look.metal * metal],
            glow: std::array::from_fn(|i| look.glow[i] * glow[i]),
            far: near.far * to.grown > self.long * APART,
        })
    }

    /// 둘레가 트인 정도. 1이면 가리는 것이 없다.
    fn shade(&self, from: &Part, near: &Near, up: V, turn: u32, spin: [f64; 2]) -> f64 {
        let ids = from.faces[near.face as usize];
        let sides = |[a, b, c]: Triangle| {
            let (e, f) = (sub(b, a), sub(c, a));
            [e, f, cross(e, f)]
        };
        let Some(placed) = ids
            .iter()
            .map(|i| from.placed.get(*i as usize).copied())
            .collect::<Option<Vec<_>>>()
        else {
            return 1.0;
        };
        // 뼈로 놓은 자리에서도 같은 쪽을 보게 면을 기준으로 옮긴다.
        let (own, here) = (
            sides(from.triangle(near.face)),
            sides([placed[0], placed[1], placed[2]]),
        );
        let flat = unit(here[2]);
        let grown = (length(here[2]) / length(own[2]).max(f64::MIN_POSITIVE)).sqrt();
        let up = along(own, up).map_or(flat, |[a, b, c]| unit(blend(here, [a, b, c / grown])));
        let at = blend([0, 1, 2].map(|i| placed[i].map(f64::from)), near.mix);
        let start = blend([at, flat, flat], [1.0, self.long * 1e-4, 0.0]);
        let side = cross(
            up,
            if up[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            },
        );
        let side = unit(side);
        let other = cross(up, side);
        let (mut open, mut all) = (0, 0);
        for i in 0..RAYS / (FINE * FINE) {
            let k = i * FINE * FINE + turn;
            let a = (f64::from(k) / f64::from(RAYS) + spin[0]).fract();
            let b = (f64::from(k.reverse_bits()) / 2_f64.powi(32) + spin[1]).fract();
            let (sin, cos) = (b * std::f64::consts::TAU).sin_cos();
            let wide = a.sqrt();
            let way = blend(
                [side, other, up],
                [wide * cos, wide * sin, (1.0 - a).sqrt()],
            );
            // 둥글게 보이는 면에서는 제 면 아래로 나가는 것도 있다.
            if dot(way, flat) <= 0.0 {
                continue;
            }
            all += 1;
            open += u32::from(!self.all.blocked(start, way, self.long * SHADE));
        }
        match all {
            0 => 1.0,
            all => f64::from(open) / f64::from(all),
        }
    }

    /// 펼친 자리의 `x`, `y` 텍셀. 아무 면도 없으면 없다.
    fn dot(&self, faces: &Faces, x: u32, y: u32) -> Option<(Dot, bool)> {
        // 이웃한 텍셀이 서로 다른 쪽을 살피게 섞는다.
        let mut seed = (u64::from(x) << 32 | u64::from(y)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        seed = (seed ^ seed >> 32).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        let spin = [seed >> 32, seed & 0xFFFF_FFFF].map(|v| v as f64 / 2_f64.powi(32));
        let (mut base, mut clear, mut up, mut orm, mut glow) =
            ([0.0; 3], 0.0, [0.0; 3], [0.0; 3], [0.0; 3]);
        let (mut count, mut far) = (0.0, 0);
        for turn in 0..FINE * FINE {
            let Some((pair, face, by)) =
                faces.at(x * FINE + turn % FINE, y * FINE + turn / FINE, &self.pairs)
            else {
                continue;
            };
            let Some(seen) = self.see(pair, face, by, turn, spin) else {
                continue;
            };
            // 비치는 곳의 보이지 않는 색이 섞이지 않게 한다.
            let share = seen.base[3].max(1e-3);
            for i in 0..3 {
                base[i] += seen.base[i] * share;
                up[i] += seen.up[i];
                orm[i] += seen.orm[i];
                glow[i] += seen.glow[i];
            }
            clear += share;
            count += 1.0;
            far += u32::from(seen.far);
        }
        if count == 0.0 {
            return None;
        }
        let up = unit(up);
        let mut dot = [0; 13];
        for i in 0..3 {
            dot[i] = to_srgb(base[i] / clear);
            dot[4 + i] = to_byte(up[i] * 0.5 + 0.5);
            dot[7 + i] = to_byte(orm[i] / count);
            dot[10 + i] = to_srgb(glow[i] / count);
        }
        dot[3] = to_byte(clear / count);
        Some((dot, f64::from(far) > count / 2.0))
    }
}

/// 잘게 나눈 텍셀마다 놓인 면. 묶음의 면을 차례로 이은 번호이고, 없으면 `NONE`이다.
struct Faces {
    side: u32,
    ids: Vec<u32>,
    /// 묶음마다 첫 면의 번호.
    first: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Faces {
    fn new(side: u32, pairs: &[Pair<'_>], cancel: &Cancel) -> Result<Self> {
        let side = side * FINE;
        let mut ids = vec![NONE; (side * side) as usize];
        let (mut first, mut next) = (vec![], 0);
        for pair in pairs {
            cancel.check()?;
            first.push(next);
            for face in 0..pair.to.faces.len() as u32 {
                let flat = flat(pair.to, face, side);
                let span = |i: usize| {
                    let lo = flat.iter().fold(f64::MAX, |n, p| n.min(p[i]));
                    let hi = flat.iter().fold(f64::MIN, |n, p| n.max(p[i]));
                    let end = f64::from(side);
                    // 칸의 가운데가 면 안에 들 수 있는 칸만 본다.
                    (lo - 0.5).ceil().clamp(0.0, end) as u32
                        ..((hi - 0.5).floor() + 1.0).clamp(0.0, end) as u32
                };
                let mut hit = false;
                for y in span(1) {
                    for x in span(0) {
                        let at = [f64::from(x) + 0.5, f64::from(y) + 0.5];
                        if shares(flat, at).is_some_and(|by| by.iter().all(|v| *v >= -1e-9)) {
                            ids[(y * side + x) as usize] = next + face;
                            hit = true;
                        }
                    }
                }
                // 칸 사이에 끼인 작은 면도 제 색을 하나는 갖게 한다.
                if !hit {
                    let [x, y] = [0, 1].map(|i| {
                        let middle = flat.iter().map(|p| p[i]).sum::<f64>() / 3.0;
                        middle.clamp(0.0, f64::from(side - 1)) as u32
                    });
                    let dot = &mut ids[(y * side + x) as usize];
                    if *dot == NONE {
                        *dot = next + face;
                    }
                }
            }
            next += pair.to.faces.len() as u32;
        }
        Ok(Self { side, ids, first })
    }

    fn at<'a>(&self, x: u32, y: u32, pairs: &'a [Pair<'a>]) -> Option<(&'a Pair<'a>, u32, V)> {
        let id = self.ids[(y * self.side + x) as usize];
        if id == NONE {
            return None;
        }
        let own = self.first.partition_point(|f| *f <= id) - 1;
        let (pair, face) = (&pairs[own], id - self.first[own]);
        let at = [f64::from(x) + 0.5, f64::from(y) + 0.5];
        let by = shares(flat(pair.to, face, self.side), at).unwrap_or([1.0 / 3.0; 3]);
        // 끼인 면은 칸의 가운데가 면 밖에 있다.
        let by = by.map(|v| v.max(0.0));
        let whole: f64 = by.iter().sum();
        Some((pair, face, by.map(|v| v / whole)))
    }
}

/// 면이 텍스처에 놓인 자리.
fn flat(part: &Part, face: u32, side: u32) -> [[f64; 2]; 3] {
    let uv = &part.uv[part.set.unwrap_or_default()];
    part.faces[face as usize].map(|i| uv[i as usize].map(|v| f64::from(v) * f64::from(side)))
}

/// 평면의 한 점에서 세 꼭짓점을 섞는 비율. 넓이가 없으면 없다.
fn shares([a, b, c]: [[f64; 2]; 3], p: [f64; 2]) -> Option<V> {
    let edge = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let whole = edge(a, b, c);
    (whole.abs() > 1e-12).then(|| [edge(b, c, p), edge(c, a, p), edge(a, b, p)].map(|v| v / whole))
}

/// `at`에서 가로세로로 `by`텍셀까지의 자리.
fn around(at: usize, by: u32, side: u32) -> impl Iterator<Item = usize> {
    let (x, y) = (at as u32 % side, at as u32 / side);
    let xs = x.saturating_sub(by)..(x + by + 1).min(side);
    let ys = y.saturating_sub(by)..(y + by + 1).min(side);
    ys.flat_map(move |y| xs.clone().map(move |x| (y * side + x) as usize))
}

/// 그늘을 이웃한 텍셀과 섞는다.
fn soften(dots: &mut [Option<Dot>], side: u32) {
    let shade: Vec<_> = dots.iter().map(|d| d.map(|d| d[7])).collect();
    dots.par_iter_mut().enumerate().for_each(|(at, dot)| {
        let Some(dot) = dot else { return };
        let (mut sum, mut count) = (0, 0);
        for v in around(at, SOFT, side).filter_map(|i| shade[i]) {
            (sum, count) = (sum + u32::from(v), count + 1);
        }
        dot[7] = ((sum + count / 2) / count) as u8;
    });
}

/// 조각 밖으로 `times`텍셀까지 가장자리 색을 늘리고 나머지는 평균으로 채운다. 멀리서 볼 때 이음매가 비치지 않는다.
fn spread(dots: &[Option<Dot>], side: u32, times: u32) -> Vec<Dot> {
    let mut out = dots.to_vec();
    let mean = |all: &mut dyn Iterator<Item = &Dot>| {
        let (mut sum, mut count) = ([0_u64; 13], 0);
        for dot in all {
            count += 1;
            sum.iter_mut()
                .zip(dot)
                .for_each(|(s, v)| *s += u64::from(*v));
        }
        sum.map(|s| ((s + count / 2) / count.max(1)) as u8)
    };
    let mut edge: Vec<usize> = (0..out.len()).filter(|i| out[*i].is_some()).collect();
    for _ in 0..times {
        let mut next: Vec<_> = edge.iter().flat_map(|i| around(*i, 1, side)).collect();
        next.retain(|i| out[*i].is_none());
        next.sort_unstable();
        next.dedup();
        let made: Vec<_> = next
            .iter()
            .map(|i| mean(&mut around(*i, 1, side).filter_map(|i| out[i].as_ref())))
            .collect();
        for (i, dot) in next.iter().zip(made) {
            out[*i] = Some(dot);
        }
        edge = next;
    }
    let rest = mean(&mut dots.iter().flatten());
    out.into_iter().map(|dot| dot.unwrap_or(rest)).collect()
}

/// 겉면을 펼친 `glb`에 `from`의 색과 굴곡을 구워 텍스처 한 장으로 바꾼다. 이미 입힌 그림과 재질의 값은 새 것으로 바뀐다.
pub fn texture(
    glb: &[u8],
    from: &[u8],
    side: u32,
    cancel: &Cancel,
) -> Result<(Vec<u8>, ModelTextured)> {
    let bad = |why: &str| AppError::new(ErrorCode::InvalidInput).with_detail(why);
    if !SIDES.contains(&side) {
        return Err(bad("텍스처는 1024, 2048, 4096 가운데 하나로 만듭니다"));
    }
    let ((to_json, _), (json, rest)) = (parse(glb)?, parse(from)?);
    let (to, source) = (parts(glb, &to_json)?, parts(from, &json)?);
    let laid: Vec<_> = to.iter().filter(|p| p.set.is_some()).collect();
    if laid.is_empty() {
        return Err(bad("UV를 펼친 뒤에 텍스처를 만들 수 있습니다"));
    }
    // 재질을 적지 않은 묶음은 규격의 처음 값을 쓴다.
    let looks = source.iter().map(|p| {
        let own = p.material.map_or(&Value::Null, |m| &json["materials"][m]);
        Look::read(&json, own)
    });
    let looks = looks.collect::<Result<Vec<_>>>()?;
    let mut pairs = vec![];
    for to in &laid {
        cancel.check()?;
        let own = (to.at, to.material.is_some());
        let found = source.iter().zip(&looks);
        let found = found.filter(|(p, _)| !p.faces.is_empty());
        let (from, look) = found
            .into_iter()
            .find(|(p, _)| (p.at, p.material.is_some()) == own)
            .ok_or_else(|| bad("색을 가져올 모델과 물체의 수가 달라 텍스처를 옮길 수 없습니다"))?;
        // 굴곡 그림은 정점의 방향이 있어야 뜻이 정해진다.
        let ways = to.lay(to.set.unwrap_or_default());
        let own = look.slots[2]
            .as_ref()
            .and_then(|s| match (s.set, &from.tangents) {
                (0, Some(all)) => Some(all.clone()),
                (set, _) => from.lay(set),
            });
        let tree = Tree::new(
            (0..from.faces.len() as u32)
                .map(|f| from.triangle(f))
                .collect(),
        );
        pairs.push(Pair {
            to,
            from,
            tree,
            ways,
            own,
            look,
        });
    }
    let data = inside(&json, rest).ok_or_else(broken)?;
    let images = pictures(
        &json,
        data,
        &pairs.iter().map(|p| p.look).collect::<Vec<_>>(),
    )?;
    let shown = source
        .iter()
        .filter(|p| p.grown > 0.0 && !p.placed.is_empty());
    let all: Vec<Triangle> = shown
        .flat_map(|p| p.faces.iter().map(|ids| ids.map(|i| p.placed[i as usize])))
        .filter(|t| t.iter().flatten().all(|v| v.is_finite()))
        .collect();
    let mut span = super::Span::default();
    all.iter().flatten().for_each(|p| span.add(*p));
    let scene = Scene {
        long: length(span.size().unwrap_or_default().map(f64::from)),
        all: Tree::new(all),
        images,
        pairs,
    };

    let faces = Faces::new(side, &scene.pairs, cancel)?;
    let rows = (0..side).into_par_iter().map(|y| {
        cancel.check()?;
        Ok((0..side)
            .map(|x| scene.dot(&faces, x, y))
            .collect::<Vec<_>>())
    });
    let dots = rows.collect::<Result<Vec<_>>>()?;
    let dots: Vec<_> = dots.into_iter().flatten().collect();
    let used = dots.iter().flatten().count();
    let far = dots.iter().flatten().filter(|d| d.1).count();
    let mut dots: Vec<_> = dots.into_iter().map(|d| d.map(|d| d.0)).collect();
    soften(&mut dots, side);
    let bumps = dots.iter().flatten().any(|d| {
        let [x, y] = [d[4], d[5]].map(|v| v.abs_diff(128));
        x.max(y) > 1
    });
    let glows = dots
        .iter()
        .flatten()
        .any(|d| d[10..].iter().any(|v| *v > 0));
    let from_faces = scene
        .pairs
        .iter()
        .map(|p| p.from.faces.len())
        .sum::<usize>();
    let made = ModelTextured {
        from: super::count(from_faces),
        missed: far as f64 / used.max(1) as f64,
        bumps,
    };
    drop(faces);
    let dots = spread(&dots, side, side / 1024 * uv::GAP);
    cancel.check()?;
    let sheets = [
        Some((0..4, "색")),
        Some((7..10, "그늘, 거칠기, 금속")),
        bumps.then_some((4..7, "굴곡")),
        glows.then_some((10..13, "빛")),
    ];
    let sheets = sheets.into_par_iter().map(|one| {
        let Some((own, name)) = one else {
            return Ok(None);
        };
        let kind = match own.len() {
            4 => image::ExtendedColorType::Rgba8,
            _ => image::ExtendedColorType::Rgb8,
        };
        let bytes: Vec<u8> = dots.iter().flat_map(|d| d[own.clone()].to_vec()).collect();
        let mut out = Cursor::new(vec![]);
        image::write_buffer_with_format(
            &mut out,
            &bytes,
            side,
            side,
            kind,
            image::ImageFormat::Png,
        )?;
        Ok(Some((name, out.into_inner())))
    });
    let sheets = sheets.collect::<Result<Vec<_>>>()?;
    cancel.check()?;
    let ways: Vec<_> = scene
        .pairs
        .iter()
        .map(|p| (p.to.at, p.to.set.unwrap_or_default(), p.ways.as_ref()))
        .collect();
    Ok((dress(glb, &sheets, &ways)?, made))
}

type Laid<'a> = ((usize, usize), usize, Option<&'a Vec<[f32; 4]>>);

/// 구운 그림을 파일에 넣고 재질이 그것을 가리키게 한다. 더 쓰지 않는 그림과 UV는 없앤다.
fn dress(glb: &[u8], sheets: &[Option<(&str, Vec<u8>)>], parts: &[Laid<'_>]) -> Result<Vec<u8>> {
    edit(glb, |json, rest| {
        let mut data = inside(json, rest).ok_or_else(broken)?.to_vec();
        for name in ["images", "textures", "samplers", "materials"] {
            if !json[name].is_array() {
                json[name] = json!([]);
            }
        }
        let add = |json: &mut Value, name: &str, one: Value| {
            let all = json[name].as_array_mut();
            all.map_or(0, |all| {
                all.push(one);
                all.len() - 1
            })
        };
        let clamp = json!({ "wrapS": 33071, "wrapT": 33071, "magFilter": 9729, "minFilter": 9987 });
        let sampler = add(json, "samplers", clamp);
        let mut made = vec![];
        for sheet in sheets {
            let Some((name, bytes)) = sheet else {
                made.push(None);
                continue;
            };
            data.resize(data.len().next_multiple_of(4), 0);
            let view = json!({ "buffer": 0, "byteOffset": data.len(), "byteLength": bytes.len() });
            data.extend(bytes);
            let view = add(json, "bufferViews", view);
            let image = json!({ "name": name, "mimeType": "image/png", "bufferView": view });
            let source = add(json, "images", image);
            let one = add(
                json,
                "textures",
                json!({ "sampler": sampler, "source": source }),
            );
            made.push(Some(json!({ "index": one })));
        }
        let bumps = made[2].is_some();

        for ((mesh, at), set, ways) in parts {
            let tangent = ways.filter(|_| bumps).map(|all| {
                let rows: Vec<Vec<u8>> = all
                    .iter()
                    .map(|t| t.iter().flat_map(|v| v.to_le_bytes()).collect())
                    .collect();
                let kind = json!({ "componentType": 5126, "type": "VEC4", "count": all.len() });
                push(json, &mut data, kind, 16, rows.iter().map(Vec::as_slice))
            });
            if json["meshes"][mesh]["primitives"][at]["material"].is_null() {
                let new = add(json, "materials", json!({}));
                json["meshes"][mesh]["primitives"][at]["material"] = json!(new);
            }
            let p = &mut json["meshes"][mesh]["primitives"][at];
            let uv = p["attributes"][format!("TEXCOORD_{set}")].take();
            let own = p["attributes"].as_object_mut().ok_or_else(broken)?;
            // 색은 그림에 담았고, 다른 UV를 쓰는 그림은 이제 없다.
            own.retain(|name, _| {
                let gone = ["TEXCOORD_", "COLOR_", "TANGENT"];
                !gone.iter().any(|g| name.starts_with(g))
            });
            own.insert("TEXCOORD_0".into(), uv);
            if let Some(tangent) = tangent {
                own.insert("TANGENT".into(), tangent);
            }
            p["extras"][uv::MARK]["set"] = json!(0);
            // 다른 색으로 바꾸는 재질은 옛 UV에 그린 것이다.
            if let Some(more) = p["extensions"].as_object_mut() {
                more.remove("KHR_materials_variants");
            }
        }

        let mut used: Vec<_> = parts
            .iter()
            .filter_map(|((m, p), ..)| json["meshes"][m]["primitives"][p]["material"].as_u64())
            .map(|m| m as usize)
            .collect();
        used.sort_unstable();
        used.dedup();
        for at in &used {
            let m = &mut json["materials"][*at];
            repaint(m.as_object_mut().ok_or_else(broken)?, &made);
        }
        let vrm = !only_uses(json, &HARMLESS);
        plain_vrm(json, &used);
        if !vrm {
            // 이제 똑같아진 재질은 하나만 쓴다. 게임에서 한 번에 그릴 수 있다.
            let same = |json: &Value, a: usize, b: usize| {
                let bare = |at: usize| {
                    let mut m = json["materials"][at].clone();
                    m.as_object_mut().map(|m| m.remove("name"));
                    m
                };
                bare(a) == bare(b)
            };
            for ((mesh, at), ..) in parts {
                let own = json["meshes"][mesh]["primitives"][at]["material"].as_u64();
                let own = own.unwrap_or_default() as usize;
                let first = used.iter().find(|m| same(json, **m, own)).copied();
                json["meshes"][mesh]["primitives"][at]["material"] = json!(first.unwrap_or(own));
            }
        }
        *rest = put_back(json, data)?;
        let safe = [&HARMLESS[..], &["VRM"]].concat();
        if only_uses(json, &safe) {
            let lists = ["materials", "textures", "samplers", "images"];
            for name in &lists[usize::from(vrm)..] {
                keep_used(json, name, |json, visit| refs(json, name, visit));
            }
            compact(json, rest)?;
        }
        Ok(())
    })
}

/// VRM은 재질을 번호로 짝지어 따로 적는다. `used`의 재질은 glTF에 적은 대로 보이게 하고 번호는 그대로 둔다.
pub(super) fn plain_vrm(json: &mut Value, used: &[usize]) {
    let toon = json.pointer_mut("/extensions/VRM/materialProperties");
    let toon = toon.and_then(Value::as_array_mut);
    for (at, own) in toon.into_iter().flatten().enumerate() {
        if used.contains(&at) {
            *own = json!({
                "name": own["name"], "shader": "VRM_USE_GLTFSHADER", "renderQueue": 2000,
                "floatProperties": {}, "vectorProperties": {}, "textureProperties": {},
                "keywordMap": {}, "tagMap": {},
            });
        }
    }
}

/// 재질의 색과 그림을 구운 것으로 바꾼다. 비치는 방식과 양면인지는 그대로 둔다.
/// 텍스처를 만들거나 면을 다시 짜면 단순해지는 재질의 이름. 유리의 두께처럼 자리마다 다르게 그린 표현은 옮길 그림이
/// 없고, 만화풍 재질은 보통 재질이 된다.
pub fn special(glb: &[u8]) -> Result<Vec<String>> {
    let json = parse(glb)?.0;
    let toons = &json["extensions"]["VRM"]["materialProperties"];
    let all = json["materials"].as_array().into_iter().flatten();
    let all = all.enumerate().filter(|(at, m)| {
        let mut more = m["extensions"].as_object().into_iter().flatten();
        toons[at]["shader"] == "VRM/MToon"
            || more.any(|(name, own)| {
                let mut own = own.as_object().into_iter().flatten();
                name == "VRMC_materials_mtoon" || own.any(|(name, _)| name.ends_with("Texture"))
            })
    });
    Ok(all
        .map(|(_, m)| m["name"].as_str().unwrap_or("이름 없는 재질").to_owned())
        .collect())
}

fn repaint(m: &mut serde_json::Map<String, Value>, made: &[Option<Value>]) {
    if let Some(more) = m.get_mut("extensions").and_then(Value::as_object_mut) {
        more.remove("VRMC_materials_mtoon");
        // 확장에 든 그림은 옛 UV에 그린 것이다.
        for own in more.values_mut().filter_map(Value::as_object_mut) {
            own.retain(|name, _| !name.ends_with("Texture"));
        }
    }
    let new = [
        ("normalTexture", &made[2]),
        ("occlusionTexture", &made[1]),
        ("emissiveTexture", &made[3]),
    ];
    for (name, one) in new {
        match one {
            Some(one) => m.insert(name.into(), one.clone()),
            None => m.remove(name),
        };
    }
    m.remove("emissiveFactor");
    if made[3].is_some() {
        m.insert("emissiveFactor".into(), json!([1, 1, 1]));
    }
    let pbr = json!({ "baseColorTexture": made[0], "metallicRoughnessTexture": made[1] });
    m.insert("pbrMetallicRoughness".into(), pbr);
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;
    use crate::mesh::{
        maps, probe, reduce,
        reduce::tests::{column, model},
        unwrap, validate,
    };
    use studio_core::{Category, ExportEngine, Severity};

    fn file(name: &str) -> Vec<u8> {
        std::fs::read(format!("../../tests/fixtures/model/{name}")).unwrap()
    }

    fn lay(glb: &[u8]) -> Vec<u8> {
        unwrap(glb, &Cancel::default()).unwrap().0
    }

    fn bake(glb: &[u8], from: &[u8]) -> (Vec<u8>, ModelTextured) {
        texture(glb, from, 1024, &Cancel::default()).unwrap()
    }

    fn json_of(glb: &[u8]) -> Value {
        parse(glb).unwrap().0
    }

    /// 겉면의 여러 자리에서 재질이 뜻하는 색(sRGB), 굴곡이 가리키는 방향, 그늘을 읽는다.
    fn look(glb: &[u8], each: &mut dyn FnMut((usize, usize), V, [f64; 4], V, V)) {
        let json = json_of(glb);
        let all = parts(glb, &json).unwrap();
        let (_, rest) = parse(glb).unwrap();
        let data = inside(&json, rest).unwrap();
        for p in &all {
            let look = Look::read(
                &json,
                p.material.map_or(&Value::Null, |m| &json["materials"][m]),
            );
            let look = look.unwrap();
            let images = pictures(&json, data, &[&look]).unwrap();
            for (face, ids) in p.faces.iter().enumerate() {
                for by in [
                    [0.34, 0.33, 0.33],
                    [0.8, 0.1, 0.1],
                    [0.1, 0.8, 0.1],
                    [0.1, 0.1, 0.8],
                ] {
                    let read = |i: usize, light| {
                        let slot = look.slots[i].as_ref()?;
                        Some(slot.look(&images, mix(&p.uv[slot.set], *ids, by), light))
                    };
                    let base = read(0, true).unwrap_or([1.0; 4]);
                    let base = std::array::from_fn(|i| base[i] * look.base[i]);
                    let up = p.up(face as u32, by);
                    let facing = read(2, false)
                        .zip(p.tangents.as_ref())
                        .map_or(up, |(d, t)| {
                            let [x, y, z, _] = d.map(|v| v * 2.0 - 1.0);
                            unit(blend(p.frame(t, *ids, by, up), [x, y, z]))
                        });
                    let orm = read(1, false).unwrap_or([1.0; 4]);
                    let orm = [orm[0], orm[1] * look.rough, orm[2] * look.metal];
                    each(p.at, mix(&p.points, *ids, by), base, facing, orm);
                }
            }
        }
    }

    /// 가로세로 2m인 판을 `n`칸으로 나눈다. `up`은 자리마다의 높이와 기울기다.
    fn plate(n: u32, up: impl Fn(f64) -> (f64, f64)) -> Vec<u8> {
        let (mut points, mut facing, mut ids) = (vec![], vec![], vec![]);
        for y in 0..=n {
            for x in 0..=n {
                let [a, b] = [x, y].map(|v| f64::from(v) / f64::from(n) * 2.0 - 1.0);
                let (high, slope) = up(a);
                points.push([a, high, -b].map(|v| v as f32));
                facing.push(unit([-slope, 1.0, 0.0]).map(|v| v as f32));
                let (i, w) = (y * (n + 1) + x, n + 1);
                if x < n && y < n {
                    ids.extend([i, i + 1, i + w, i + 1, i + w + 1, i + w]);
                }
            }
        }
        let columns = vec![column("POSITION", &points), column("NORMAL", &facing)];
        model(vec![(columns, ids)], json!({}))
    }

    #[test]
    fn tc_m08_04_colors_move_onto_one_sheet() {
        let robot = file("robot.glb");
        let laid = lay(&robot);
        let (glb, made) = bake(&laid, &robot);
        assert!(made.missed == 0.0 && !made.bumps, "{made:?}");
        let mut want = vec![];
        look(&laid, &mut |_, _, base, _, orm| want.push((base, orm)));
        let mut at = 0;
        let (mut worst, mut sum) = (0.0_f64, 0.0);
        look(&glb, &mut |_, _, base, _, orm| {
            let (was, old) = want[at];
            for i in 0..3 {
                let off = (f64::from(to_srgb(base[i])) - f64::from(to_srgb(was[i]))).abs();
                worst = worst.max(off);
                sum += off;
            }
            for i in 1..3 {
                assert!((orm[i] - old[i]).abs() < 0.01, "{at} {orm:?} {old:?}");
            }
            at += 1;
        });
        assert_eq!(at, want.len());
        // 원래 그림의 칸이 바뀌는 자리만 조금 다르다.
        assert!(
            sum / (at * 3) as f64 <= 2.0,
            "{} {worst}",
            sum / (at * 3) as f64
        );

        let json = json_of(&glb);
        assert_eq!(json["materials"].as_array().unwrap().len(), 1);
        assert_eq!(json["images"].as_array().unwrap().len(), 2);
        for p in json["meshes"][0]["primitives"].as_array().unwrap() {
            assert!(p["attributes"]["TEXCOORD_1"].is_null());
        }
        let (old, new) = (
            probe("glb", &robot, &|_| None),
            probe("glb", &glb, &|_| None),
        );
        let (old, new) = (old.unwrap(), new.unwrap());
        assert_eq!(
            (old.triangles, old.bones, old.clips),
            (new.triangles, new.bones, new.clips)
        );
        let found = validate("glb", &glb, &|_| None, Category::Character, None).unwrap();
        assert!(
            found.iter().all(|f| f.severity != Severity::Error),
            "{found:?}"
        );
        assert_eq!(bake(&laid, &robot).0, glb);
    }

    #[test]
    fn tc_m08_04_lost_bumps_come_back_as_a_normal_map() {
        // 물결치는 판을 편평한 판에 굽는다. 방향의 정답을 안다.
        let wave = |x: f64| {
            (
                0.004 * (x * TAU * 4.0).sin(),
                0.004 * TAU * 4.0 * (x * TAU * 4.0).cos(),
            )
        };
        let (high, low) = (plate(400, wave), plate(3, |_| (0.0, 0.0)));
        let (glb, made) = bake(&lay(&low), &high);
        assert!(made.bumps && made.missed == 0.0, "{made:?}");
        assert_eq!(made.from, 320_000);
        let (mut worst, mut count) = (0.0_f64, 0);
        look(&glb, &mut |_, at, _, facing, _| {
            let want = unit([-wave(at[0]).1, 1.0, 0.0]);
            worst = worst.max(dot(facing, want).clamp(-1.0, 1.0).acos().to_degrees());
            count += 1;
        });
        assert!(count == 72 && worst < 1.0, "{worst}");

        // 굴곡이 있는 재질을 다시 구워도 같은 쪽을 본다.
        let (again, _) = bake(&glb, &glb);
        let mut before = vec![];
        look(&glb, &mut |_, _, _, facing, _| before.push(facing));
        let mut before = before.into_iter();
        look(&again, &mut |_, _, _, facing, _| {
            assert!(dot(facing, before.next().unwrap()) > 0.9998);
        });
    }

    #[test]
    fn tc_m08_04_corners_are_shaded() {
        // 바닥과 벽. 벽에서 `d`만큼 떨어진 바닥은 높이 `h`인 벽이 (1 - d/√(d²+h²))/2만큼 가린다.
        let (h, far) = (0.1_f32, 4.0_f32);
        let floor = [
            [0.0, 0.0, -far],
            [far, 0.0, -far],
            [far, 0.0, far],
            [0.0, 0.0, far],
        ];
        let wall = [
            [0.0, 0.0, -far],
            [0.0, 0.0, far],
            [0.0, h, far],
            [0.0, h, -far],
        ];
        let points: Vec<_> = floor.into_iter().chain(wall).collect();
        let facing = [[[0.0, 1.0, 0.0]; 4], [[1.0, 0.0, 0.0]; 4]].concat();
        let ids = vec![0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7];
        let columns = vec![column("POSITION", &points), column("NORMAL", &facing)];
        let glb = model(vec![(columns, ids)], json!({}));
        let json = json_of(&glb);
        let all = parts(&glb, &json).unwrap();
        let part = &all[0];
        let scene = Scene {
            pairs: vec![],
            images: HashMap::new(),
            all: Tree::new((0..4).map(|f| part.triangle(f)).collect()),
            long: f64::from(far) * 3.0,
        };
        for d in [0.02, 0.05, 0.1, 0.3] {
            let tree = Tree::new((0..4).map(|f| part.triangle(f)).collect());
            let near = tree.nearest([d, 0.0, 0.1]).unwrap();
            // 텍셀 하나는 네 번 보고, 둘레의 25개와 섞는다.
            let looks = (0..100_u32).map(|i| {
                let spin = [0.618, 0.755].map(|v| (f64::from(i / 4) * v).fract());
                scene.shade(part, &near, [0.0, 1.0, 0.0], i % 4, spin)
            });
            let open = looks.sum::<f64>() / 100.0;
            let (d, h) = (f64::from(d), f64::from(h));
            let want = 1.0 - (1.0 - d / d.hypot(h)) / 2.0;
            assert!((open - want).abs() < 0.02, "{d} {open} {want}");
        }
    }

    #[test]
    fn a_lighter_model_takes_the_look_of_the_heavy_one() {
        let ball = reduce::tests::smooth(48);
        let light = reduce(&ball, 600, &Cancel::default()).unwrap();
        let (glb, made) = bake(&lay(&light), &ball);
        // 정점의 방향만으로 둥글게 보이면 굴곡 그림은 넣지 않는다.
        assert!(!made.bumps && made.missed == 0.0, "{made:?}");
        // 각진 공도 원래 공처럼 둥글게 빛난다.
        look(&glb, &mut |_, at, _, facing, _| {
            let round = unit([at[0], at[1] - 1.0, at[2]]);
            assert!(dot(facing, round) > 0.995, "{at:?} {facing:?}");
        });
        // 구운 뒤에 더 줄여도 그대로 쓴다.
        let less = reduce(&glb, 300, &Cancel::default()).unwrap();
        assert!(maps(&less, ExportEngine::Unity).unwrap().len() == 3);
    }

    #[test]
    fn see_through_parts_vertex_colors_and_light_are_kept() {
        let (points, uv, ids) = reduce::tests::ball(12);
        let half: Vec<_> = points.iter().map(|_| [0.5_f32, 1.0, 1.0, 0.5]).collect();
        let columns = || {
            vec![
                column("POSITION", &points),
                column("TEXCOORD_0", &uv),
                column("COLOR_0", &half),
            ]
        };
        let more = json!({ "materials": [
            { "alphaMode": "BLEND", "doubleSided": true, "emissiveFactor": [0, 0.5, 0],
              "extensions": { "KHR_materials_unlit": {} } },
            { "name": "b", "pbrMetallicRoughness": { "baseColorFactor": [1, 0, 0, 0.2], "metallicFactor": 0 } },
        ] });
        let ball = model(vec![(columns(), ids.clone()), (columns(), ids)], more);
        let (glb, _) = bake(&lay(&ball), &ball);
        let json = json_of(&glb);
        let all = json["materials"].as_array().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            (&all[0]["alphaMode"], &all[0]["doubleSided"]),
            (&json!("BLEND"), &json!(true))
        );
        assert!(all[0]["extensions"]["KHR_materials_unlit"].is_object());
        assert_eq!(all[0]["emissiveFactor"], json!([1, 1, 1]));
        assert!(json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"].is_null());
        look(&glb, &mut |(_, part), _, base, _, _| {
            let want = [[0.5, 1.0, 1.0, 0.5], [0.5, 0.0, 0.0, 1.0]][part];
            for i in 0..4 {
                assert!((base[i] - want[i]).abs() < 0.01, "{part} {base:?}");
            }
        });
    }

    #[test]
    fn a_vrm_keeps_its_numbers() {
        let toon = |name: &str| json!({ "name": name, "shader": "VRM/MToon", "textureProperties": { "_MainTex": 0 } });
        let glb = edit(&file("robot.glb"), |json, _| {
            json["extensionsUsed"] = json!(["VRM"]);
            json["extensions"]["VRM"] = json!({
                "meta": { "texture": 0 }, "materialProperties": [toon("몸"), toon("나무")],
            });
            Ok(())
        });
        let glb = glb.unwrap();
        let (made, _) = bake(&lay(&glb), &glb);
        let json = json_of(&made);
        let vrm = &json["extensions"]["VRM"];
        assert_eq!(json["materials"].as_array().unwrap().len(), 2);
        assert_eq!(vrm["materialProperties"][1]["name"], "나무");
        assert_eq!(vrm["materialProperties"][1]["shader"], "VRM_USE_GLTFSHADER");
        // 소개 그림은 구운 그림과 함께 남는다.
        assert_eq!(json["images"].as_array().unwrap().len(), 3);
        assert_eq!(vrm["meta"]["texture"], 0);
    }

    #[test]
    fn small_faces_at_the_edge_get_one_dot() {
        // 한 칸보다 작은 면을 왼쪽 위 끝, 가운데, 오른쪽 아래 끝에 둔다.
        let near = 1.0 - 1e-5_f32;
        let (mut uv, mut points) = (vec![], vec![]);
        for at in [0.0, 0.5, near] {
            uv.extend([[at, at], [at + 1e-6, at], [at, at + 1e-6]]);
            points.extend([[at, 0.0, 0.0], [at + 1.0, 0.0, 0.0], [at, 0.0, 1.0]]);
        }
        let columns = vec![column("POSITION", &points), column("TEXCOORD_0", &uv)];
        let glb = edit(
            &model(vec![(columns, (0..9).collect())], json!({})),
            |json, _| {
                json["meshes"][0]["primitives"][0]["extras"][uv::MARK] = json!({ "set": 0 });
                Ok(())
            },
        );
        let glb = glb.unwrap();
        let all = parts(&glb, &json_of(&glb)).unwrap();
        let look = Look::read(&json!({}), &Value::Null).unwrap();
        let tree = Tree::new((0..3).map(|f| all[0].triangle(f)).collect());
        let pair = Pair {
            to: &all[0],
            from: &all[0],
            tree,
            ways: None,
            own: None,
            look: &look,
        };
        let faces = Faces::new(1024, &[pair], &Cancel::default()).unwrap();
        for face in 0..3 {
            assert_eq!(
                faces.ids.iter().filter(|id| **id == face).count(),
                1,
                "{face}"
            );
        }
    }

    #[test]
    fn what_cannot_be_baked_says_why() {
        let (ball, robot) = (file("ball.glb"), file("robot.glb"));
        let go = |to: &[u8], from: &[u8], side| {
            texture(to, from, side, &Cancel::default())
                .unwrap_err()
                .code
        };
        assert_eq!(go(&ball, &ball, 1024), ErrorCode::InvalidInput);
        assert_eq!(go(&lay(&ball), &ball, 1000), ErrorCode::InvalidInput);
        assert_eq!(go(&lay(&robot), &ball, 1024), ErrorCode::InvalidInput);
        let old = edit(&robot, |json, _| {
            json["materials"][0]["extensions"] =
                json!({ "KHR_materials_pbrSpecularGlossiness": {} });
            Ok(())
        });
        assert_eq!(
            go(&lay(&robot), &old.unwrap(), 1024),
            ErrorCode::FormatUnsupported
        );
        let away = edit(&robot, |json, _| {
            json["images"][0] = json!({ "uri": "robot.png" });
            Ok(())
        });
        assert_eq!(
            go(&lay(&robot), &away.unwrap(), 1024),
            ErrorCode::InvalidInput
        );
        let cancel = Cancel::default();
        cancel.cancel();
        let e = texture(&lay(&ball), &ball, 1024, &cancel).unwrap_err();
        assert_eq!(e.code, ErrorCode::Cancelled);
    }
}
