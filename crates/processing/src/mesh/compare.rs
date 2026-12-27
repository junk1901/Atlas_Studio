//! 줄인 모델이 원본과 얼마나 다른지 잰다.

use rayon::prelude::*;
use studio_core::{ModelDrift, Result};

use super::open;

type Point = [f32; 3];
type Triangle = [Point; 3];

/// 한쪽 겉면에서 뽑는 점의 수.
const SAMPLES: usize = 10_000;
/// 윤곽을 그리는 그림의 한 변.
const SIDE: usize = 256;
/// 두 윤곽을 합쳐 이보다 좁으면 옆에서 본 얇은 판이라 견주지 않는다.
const THIN: usize = SIDE * 4;
/// 윤곽을 보는 방향의 수.
const VIEWS: u32 = 8;

/// 처음 자세로 놓은 두 GLB의 겉면 사이 거리와 윤곽을 견준다. 잴 모양이 없으면 없다.
pub fn compare(before: &[u8], after: &[u8]) -> Result<Option<ModelDrift>> {
    let read = |glb| {
        let model = open("glb", glb, &|_| None, true)?;
        let each = model.shapes.iter().map(|s| s.triangles().collect());
        Ok::<_, studio_core::AppError>((each.collect::<Vec<Vec<_>>>(), model.info.size))
    };
    let ((each_a, size), (each_b, _)) = (read(before)?, read(after)?);
    let (a, b) = (each_a.concat(), each_b.concat());
    let diagonal = size.map_or(0.0, |s| length(s.map(f64::from)));
    if a.is_empty() || b.is_empty() || diagonal <= 0.0 {
        return Ok(None);
    }
    let mut far = distances(&a, &Tree::new(b.clone()));
    far.extend(distances(&b, &Tree::new(a.clone())));
    far.sort_unstable_by(f64::total_cmp);
    let Some(max) = far.last() else {
        return Ok(None);
    };
    Ok(Some(ModelDrift {
        mean: far.iter().sum::<f64>() / far.len() as f64 / diagonal,
        p95: far[far.len() * 95 / 100] / diagonal,
        max: max / diagonal,
        // 물체마다 따로 본다. 한꺼번에 보면 큰 배경판이 망가진 신발을 가린다.
        outline: each_a
            .par_iter()
            .zip(&each_b)
            .map(|(a, b)| outline(a, b))
            .reduce(|| 1.0, f64::min),
    }))
}

fn sub(a: Point, b: Point) -> [f64; 3] {
    [0, 1, 2].map(|i| f64::from(a[i]) - f64::from(b[i]))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn area([a, b, c]: &Triangle) -> f64 {
    let (u, v) = (sub(*b, *a), sub(*c, *a));
    (dot(u, u) * dot(v, v) - dot(u, v).powi(2)).max(0.0).sqrt() / 2.0
}

/// `from`의 겉면에 고르게 놓은 점마다 `to`까지의 거리.
fn distances(from: &[Triangle], to: &Tree) -> Vec<f64> {
    let total: f64 = from.iter().map(area).sum();
    let step = total / SAMPLES as f64;
    let (mut out, mut passed, mut n) = (Vec::with_capacity(SAMPLES), 0.0, 0_u32);
    for t in from {
        passed += area(t);
        while out.len() < SAMPLES && (f64::from(n) + 0.5) * step < passed {
            // 고르게 퍼지는 두 수. 아무 수나 쓰면 잴 때마다 값이 다르다.
            let (u, v) = (
                (f64::from(n) * 0.754_877_666_246_693).fract(),
                (f64::from(n) * 0.569_840_290_998_053).fract(),
            );
            let (u, v) = if u + v > 1.0 {
                (1.0 - u, 1.0 - v)
            } else {
                (u, v)
            };
            let (e, f) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let p = [0, 1, 2].map(|i| (f64::from(t[0][i]) + e[i] * u + f[i] * v) as f32);
            out.push(to.nearest(p));
            n += 1;
        }
    }
    out
}

/// 가까운 삼각형을 빨리 찾도록 반씩 나눈 상자들. `n`번째 상자의 두 자식은 `2n+1`과 `2n+2`다.
struct Tree {
    faces: Vec<Triangle>,
    boxes: Vec<(Point, Point)>,
}

impl Tree {
    const LEAF: usize = 4;

    fn new(mut faces: Vec<Triangle>) -> Self {
        let mut boxes = vec![];
        Self::split(&mut faces, 0, &mut boxes);
        Self { faces, boxes }
    }

    fn split(faces: &mut [Triangle], at: usize, boxes: &mut Vec<(Point, Point)>) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in faces.iter().flatten() {
            lo = [0, 1, 2].map(|i| lo[i].min(p[i]));
            hi = [0, 1, 2].map(|i| hi[i].max(p[i]));
        }
        if boxes.len() <= at {
            boxes.resize(at + 1, ([f32::MAX; 3], [f32::MIN; 3]));
        }
        boxes[at] = (lo, hi);
        if faces.len() <= Self::LEAF {
            return;
        }
        let wide = |i: &usize| hi[*i] - lo[*i];
        let axis = (0..3)
            .max_by(|a, b| wide(a).total_cmp(&wide(b)))
            .unwrap_or(0);
        let middle = |t: &Triangle| t[0][axis] + t[1][axis] + t[2][axis];
        let half = faces.len() / 2;
        faces.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
        let (a, b) = faces.split_at_mut(half);
        Self::split(a, at * 2 + 1, boxes);
        Self::split(b, at * 2 + 2, boxes);
    }

    fn nearest(&self, p: Point) -> f64 {
        let mut best = f64::MAX;
        self.look(p, 0, 0..self.faces.len(), &mut best);
        best.sqrt()
    }

    fn look(&self, p: Point, at: usize, own: std::ops::Range<usize>, best: &mut f64) {
        if own.len() <= Self::LEAF {
            for t in &self.faces[own] {
                *best = best.min(squared(p, t));
            }
            return;
        }
        let half = own.start + own.len() / 2;
        let mut sides = [(at * 2 + 1, own.start..half), (at * 2 + 2, half..own.end)]
            .map(|(at, own)| (self.gap(p, at), at, own));
        sides.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (gap, at, own) in sides {
            if gap < *best {
                self.look(p, at, own, best);
            }
        }
    }

    /// 상자까지의 거리의 제곱.
    fn gap(&self, p: Point, at: usize) -> f64 {
        let (lo, hi) = self.boxes[at];
        let out = [0, 1, 2].map(|i| f64::from((lo[i] - p[i]).max(p[i] - hi[i]).max(0.0)));
        dot(out, out)
    }
}

/// 점에서 삼각형까지의 거리의 제곱.
fn squared(p: Point, [a, b, c]: &Triangle) -> f64 {
    let (u, v, w) = (sub(*b, *a), sub(*c, *a), sub(p, *a));
    let (uu, uv, vv, wu, wv) = (dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v));
    let base = uu * vv - uv * uv;
    let (s, t) = (vv * wu - uv * wv, uu * wv - uv * wu);
    if base > 0.0 && s >= 0.0 && t >= 0.0 && s + t <= base {
        let off = [0, 1, 2].map(|i| w[i] - (u[i] * s + v[i] * t) / base);
        return dot(off, off);
    }
    let edge = |from: Point, to: Point| {
        let (e, w) = (sub(to, from), sub(p, from));
        let along = dot(e, e);
        let at = if along > 0.0 {
            (dot(w, e) / along).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let off = [0, 1, 2].map(|i| w[i] - e[i] * at);
        dot(off, off)
    };
    edge(*a, *b).min(edge(*b, *c)).min(edge(*c, *a))
}

/// 빙 둘러 여덟 방향에서 본 윤곽이 겹치는 비율 가운데 가장 낮은 것.
fn outline(a: &[Triangle], b: &[Triangle]) -> f64 {
    let views = (0..VIEWS).map(|i| {
        let (sin, cos) = (std::f64::consts::TAU * f64::from(i) / f64::from(VIEWS)).sin_cos();
        let flat = |p: &Point| {
            let [x, y, z] = p.map(f64::from);
            [x * cos + z * sin, y]
        };
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in a.iter().chain(b).flatten().map(flat) {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        let wide = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(f64::MIN_POSITIVE);
        let fill = |all: &[Triangle]| {
            let mut dots = vec![false; SIDE * SIDE];
            for t in all {
                let at = |p: &Point| {
                    let p = flat(p);
                    [0, 1].map(|i| (p[i] - lo[i]) / wide * SIDE as f64)
                };
                paint(&mut dots, [at(&t[0]), at(&t[1]), at(&t[2])]);
            }
            dots
        };
        let (a, b) = (fill(a), fill(b));
        let count =
            |f: fn(bool, bool) -> bool| a.iter().zip(&b).filter(|(a, b)| f(**a, **b)).count();
        match count(|a, b| a || b) {
            ..THIN => 1.0,
            all => count(|a, b| a && b) as f64 / all as f64,
        }
    });
    views.fold(1.0, f64::min)
}

/// 가운데가 삼각형 안에 드는 칸을 칠한다.
fn paint(dots: &mut [bool], [a, b, c]: [[f64; 2]; 3]) {
    let side = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    };
    let range = |i: usize| {
        let lo = a[i].min(b[i]).min(c[i]) - 0.5;
        let hi = a[i].max(b[i]).max(c[i]) + 0.5;
        lo.max(0.0) as usize..(hi.max(0.0) as usize).min(SIDE)
    };
    for y in range(1) {
        for x in range(0) {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let s = [side(a, b, p), side(b, c, p), side(c, a, p)];
            if s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0) {
                dots[y * SIDE + x] = true;
            }
        }
    }
}
