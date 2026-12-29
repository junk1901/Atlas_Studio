//! 삼각형 여럿 가운데 가까운 것이나, 한쪽으로 나아가다 처음 만나는 것을 빨리 찾는다.

use std::ops::Range;

pub(super) type Point = [f32; 3];
pub(super) type Triangle = [Point; 3];

pub(super) fn sub(a: Point, b: Point) -> [f64; 3] {
    [0, 1, 2].map(|i| f64::from(a[i]) - f64::from(b[i]))
}

pub(super) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// 가장 가까운 곳. `face`는 처음에 준 차례이고, `mix`는 세 꼭짓점을 섞는 비율이다.
pub(super) struct Near {
    pub far: f64,
    pub face: u32,
    pub mix: [f64; 3],
}

/// 가까운 삼각형을 빨리 찾도록 반씩 나눈 상자들. `n`번째 상자의 두 자식은 `2n+1`과 `2n+2`다.
pub(super) struct Tree {
    faces: Vec<(Triangle, u32)>,
    boxes: Vec<(Point, Point)>,
}

impl Tree {
    const LEAF: usize = 4;

    pub(super) fn new(faces: Vec<Triangle>) -> Self {
        let mut faces: Vec<_> = faces.into_iter().zip(0..).collect();
        let mut boxes = vec![];
        Self::split(&mut faces, 0, &mut boxes);
        Self { faces, boxes }
    }

    fn split(faces: &mut [(Triangle, u32)], at: usize, boxes: &mut Vec<(Point, Point)>) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in faces.iter().flat_map(|f| f.0) {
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
        let middle = |(t, _): &(Triangle, u32)| t[0][axis] + t[1][axis] + t[2][axis];
        let half = faces.len() / 2;
        faces.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
        let (a, b) = faces.split_at_mut(half);
        Self::split(a, at * 2 + 1, boxes);
        Self::split(b, at * 2 + 2, boxes);
    }

    /// `p`에서 가장 가까운 곳. 삼각형이 없으면 없다.
    pub(super) fn nearest(&self, p: Point) -> Option<Near> {
        self.nearest_of(p, &|_| true)
    }

    /// `takes`가 받아들이는 면 가운데 `p`에서 가장 가까운 곳.
    pub(super) fn nearest_of(&self, p: Point, takes: &impl Fn(&Triangle) -> bool) -> Option<Near> {
        let mut best = None;
        self.look(p, 0, 0..self.faces.len(), &mut best, takes);
        best.map(|n| Near {
            far: n.far.sqrt(),
            ..n
        })
    }

    fn look(
        &self,
        p: Point,
        at: usize,
        own: Range<usize>,
        best: &mut Option<Near>,
        takes: &impl Fn(&Triangle) -> bool,
    ) {
        let far = |best: &Option<Near>| best.as_ref().map_or(f64::MAX, |n| n.far);
        if own.len() <= Self::LEAF {
            for (t, face) in &self.faces[own] {
                let (squared, mix) = squared(p, t);
                if squared < far(best) && takes(t) {
                    let face = *face;
                    *best = Some(Near {
                        far: squared,
                        face,
                        mix,
                    });
                }
            }
            return;
        }
        let half = own.start + own.len() / 2;
        let mut sides = [(at * 2 + 1, own.start..half), (at * 2 + 2, half..own.end)]
            .map(|(at, own)| (self.gap(p, at), at, own));
        sides.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (gap, at, own) in sides {
            if gap < far(best) {
                self.look(p, at, own, best, takes);
            }
        }
    }

    /// 상자까지의 거리의 제곱.
    fn gap(&self, p: Point, at: usize) -> f64 {
        let (lo, hi) = self.boxes[at];
        let out = [0, 1, 2].map(|i| f64::from((lo[i] - p[i]).max(p[i] - hi[i]).max(0.0)));
        dot(out, out)
    }

    /// `from`에서 `way`(길이가 1) 쪽으로 `within`까지 가다가 처음 만나는 면까지의 거리. `front`면 앞면을 마주
    /// 보는 것만 센다.
    pub(super) fn ray(
        &self,
        from: [f64; 3],
        way: [f64; 3],
        within: f64,
        front: bool,
    ) -> Option<f64> {
        let mut best = within;
        let mut left = vec![(0, 0..self.faces.len())];
        let mut hit = false;
        while let Some((at, own)) = left.pop() {
            if !self.crosses(from, way, best, at) {
                continue;
            }
            if own.len() <= Self::LEAF {
                for (t, _) in &self.faces[own] {
                    let faces = !front || facing(t, way);
                    let far = meets(from, way, t).filter(|far| *far <= best && faces);
                    if let Some(far) = far {
                        (best, hit) = (far, true);
                    }
                }
                continue;
            }
            let half = own.start + own.len() / 2;
            left.push((at * 2 + 1, own.start..half));
            left.push((at * 2 + 2, half..own.end));
        }
        hit.then_some(best)
    }

    /// `from`에서 `way` 쪽으로 `within` 안에 면이 하나라도 있는가. 어디서 만나는지는 찾지 않아 `ray`보다 빠르다.
    pub(super) fn blocked(&self, from: [f64; 3], way: [f64; 3], within: f64) -> bool {
        let over = way.map(|v| 1.0 / v);
        let near = |at: usize| {
            let (lo, hi) = &self.boxes[at];
            let (mut near, mut far) = (0.0_f64, within);
            for i in 0..3 {
                let (lo, hi) = (f64::from(lo[i]), f64::from(hi[i]));
                if way[i] == 0.0 {
                    if from[i] < lo || from[i] > hi {
                        return false;
                    }
                    continue;
                }
                let (a, b) = ((lo - from[i]) * over[i], (hi - from[i]) * over[i]);
                (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
            }
            near <= far + 1e-9
        };
        // 반씩 나누므로 깊이는 32를 넘지 않는다.
        let mut left = [(0, 0, 0); 40];
        left[0] = (0, 0, self.faces.len());
        let mut count = 1;
        while count > 0 {
            count -= 1;
            let (at, start, end) = left[count];
            if start == end || !near(at) {
                continue;
            }
            if end - start <= Self::LEAF {
                let own = &self.faces[start..end];
                if own
                    .iter()
                    .any(|(t, _)| meets(from, way, t).is_some_and(|far| far <= within))
                {
                    return true;
                }
                continue;
            }
            let half = start + (end - start) / 2;
            left[count] = (at * 2 + 1, start, half);
            left[count + 1] = (at * 2 + 2, half, end);
            count += 2;
        }
        false
    }

    fn crosses(&self, from: [f64; 3], way: [f64; 3], within: f64, at: usize) -> bool {
        let (lo, hi) = self.boxes[at];
        let (mut near, mut far) = (0.0_f64, within);
        for i in 0..3 {
            let (lo, hi) = (f64::from(lo[i]), f64::from(hi[i]));
            if way[i].abs() < 1e-12 {
                if from[i] < lo || from[i] > hi {
                    return false;
                }
                continue;
            }
            let (a, b) = ((lo - from[i]) / way[i], (hi - from[i]) / way[i]);
            (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
        }
        near <= far + 1e-9
    }
}

/// 면의 앞쪽이 `way`를 비스듬하지 않게(70도 안쪽) 마주 보는가.
fn facing(t: &Triangle, way: [f64; 3]) -> bool {
    let normal = normal(t);
    dot(normal, way) < -0.34 * length(normal)
}

/// 길이가 넓이의 두 배인, 면의 앞쪽 방향.
pub(super) fn normal([a, b, c]: &Triangle) -> [f64; 3] {
    cross(sub(*b, *a), sub(*c, *a))
}

/// 앞으로 나아가다 삼각형을 만나는 거리. 앞면과 뒷면을 가리지 않는다.
fn meets(from: [f64; 3], way: [f64; 3], [a, b, c]: &Triangle) -> Option<f64> {
    let (u, v) = (sub(*b, *a), sub(*c, *a));
    let p = cross(way, v);
    let base = dot(u, p);
    if base.abs() < 1e-18 {
        return None;
    }
    let to = [0, 1, 2].map(|i| from[i] - f64::from(a[i]));
    let q = cross(to, u);
    let (s, t) = (dot(to, p) / base, dot(way, q) / base);
    let far = dot(v, q) / base;
    // 두 면이 만나는 모서리로 빠져나가지 않게 아주 조금 넓게 본다.
    let edge = -1e-9;
    (s >= edge && t >= edge && s + t <= 1.0 - edge && far >= 0.0).then_some(far)
}

/// 점에서 삼각형까지의 거리의 제곱과, 가장 가까운 곳에서 세 꼭짓점을 섞는 비율.
fn squared(p: Point, [a, b, c]: &Triangle) -> (f64, [f64; 3]) {
    let (u, v, w) = (sub(*b, *a), sub(*c, *a), sub(p, *a));
    let (uu, uv, vv, wu, wv) = (dot(u, u), dot(u, v), dot(v, v), dot(w, u), dot(w, v));
    let base = uu * vv - uv * uv;
    let (s, t) = (vv * wu - uv * wv, uu * wv - uv * wu);
    if base > 0.0 && s >= 0.0 && t >= 0.0 && s + t <= base {
        let (s, t) = (s / base, t / base);
        let off = [0, 1, 2].map(|i| w[i] - (u[i] * s + v[i] * t));
        return (dot(off, off), [1.0 - s - t, s, t]);
    }
    let edge = |from: usize, to: usize| {
        let of = [a, b, c];
        let (e, w) = (sub(*of[to], *of[from]), sub(p, *of[from]));
        let along = dot(e, e);
        let at = if along > 0.0 {
            (dot(w, e) / along).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let off = [0, 1, 2].map(|i| w[i] - e[i] * at);
        let mut mix = [0.0; 3];
        (mix[from], mix[to]) = (1.0 - at, at);
        (dot(off, off), mix)
    };
    let less = |a: (f64, [f64; 3]), b: (f64, [f64; 3])| if b.0 < a.0 { b } else { a };
    less(less(edge(0, 1), edge(1, 2)), edge(2, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_and_the_first_met_are_the_same_as_looking_at_all() {
        // 아무렇게나 놓은 삼각형 200개.
        let mut n = 0.0_f32;
        let mut next = || {
            n += 0.754_877_7;
            (n * n).fract()
        };
        let faces: Vec<Triangle> = (0..200)
            .map(|_| {
                let at = [next(), next(), next()];
                std::array::from_fn(|_| at.map(|v| v + next() * 0.2))
            })
            .collect();
        let tree = Tree::new(faces.clone());
        for _ in 0..100 {
            let p = [next(), next(), next()];
            let near = tree.nearest(p).unwrap();
            let all = faces.iter().map(|t| squared(p, t).0);
            assert!((near.far - all.fold(f64::MAX, f64::min).sqrt()).abs() < 1e-9);
            let t = faces[near.face as usize];
            let at: [f64; 3] =
                [0, 1, 2].map(|i| (0..3).map(|k| f64::from(t[k][i]) * near.mix[k]).sum());
            let off = [0, 1, 2].map(|i| at[i] - f64::from(p[i]));
            assert!((length(off) - near.far).abs() < 1e-6);

            let way = [next(), next(), next()].map(|v| f64::from(v) - 0.5);
            let way = way.map(|v| v / length(way));
            let from = p.map(f64::from);
            let all = faces.iter().filter_map(|t| meets(from, way, t));
            let first = all.fold(f64::MAX, f64::min);
            let first = (first <= 0.5).then_some(first);
            assert_eq!(tree.ray(from, way, 0.5, false), first);
            assert_eq!(tree.blocked(from, way, 0.5), first.is_some());
            let all = faces.iter().filter(|t| facing(t, way));
            let first = all
                .filter_map(|t| meets(from, way, t))
                .fold(f64::MAX, f64::min);
            let first = (first <= 0.5).then_some(first);
            assert_eq!(tree.ray(from, way, 0.5, true), first);
        }
        assert!(Tree::new(vec![]).nearest([0.0; 3]).is_none());
        assert_eq!(
            Tree::new(vec![]).ray([0.0; 3], [1.0, 0.0, 0.0], 9.0, false),
            None
        );
    }
}
