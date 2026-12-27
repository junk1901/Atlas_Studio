//! 3D 생성 서비스 Tripo(웹 구독)가 받는 그림. 묶음에서 올릴 그림을 고르고 나머지는 이유와 함께 뺀다.
//! 2026-12-27에 Tripo Studio의 "Image to 3D" 안내에서 확인했다. 그림은 모두 맞춘 PNG라 형식과 크기는 보지 않는다.

use serde_json::json;
use studio_core::{Finding, Severity};

/// 받는 방향. 앞은 꼭 있어야 한다. 넣는 순서는 앞, 왼쪽, 뒤, 오른쪽이다.
const PLACES: [f64; 4] = [0.0, 90.0, 180.0, 270.0];
/// 이만큼까지 돌아간 그림은 그 방향으로 친다.
const NEAR: f64 = 10.0;
/// 마주 보는 두 그림이 이보다 다르면 자세나 방향이 다른 그림이다. 물건 하나가 빠지면 0.08쯤이다.
const CLASH: f64 = 0.15;

/// 묶음의 그림 하나.
pub struct View {
    pub azimuth_deg: f64,
    pub score: u32,
    /// 색이 아니라 깊이나 표면 방향을 담은 그림.
    pub map: bool,
}

/// 올릴 그림의 방위각을 올리는 순서대로, 뺀 그림은 이유와 함께 돌려준다. `found`는 묶음을 검사한 결과다.
pub fn choose(views: &[View], found: &[Finding]) -> (Vec<f64>, Vec<Finding>) {
    let mut out = vec![];
    let mut leave = |why: &str, severity, azimuths: &[f64], message: String| {
        out.push(Finding {
            rule_id: format!("tripo.{why}"),
            rule_version: 1,
            severity,
            message,
            evidence: json!({ "azimuths": azimuths }),
        });
    };
    let off =
        |v: &View, place: f64| ((v.azimuth_deg - place + 180.0).rem_euclid(360.0) - 180.0).abs();
    let worth = |v: &View, place: f64| f64::from(v.score) - off(v, place) * 2.0;
    let mut up: Vec<f64> = PLACES
        .iter()
        .filter_map(|p| {
            let near = views.iter().filter(|v| !v.map && off(v, *p) <= NEAR);
            near.max_by(|a, b| worth(a, *p).total_cmp(&worth(b, *p)))
        })
        .map(|v| v.azimuth_deg)
        .collect();

    for v in views.iter().filter(|v| !up.contains(&v.azimuth_deg)) {
        let (why, text) = if v.map {
            (
                "map",
                "Tripo가 받지 않는 깊이나 표면 방향 그림이라서 뺐습니다. 색이 있는 원래 그림을 넣으세요.",
            )
        } else if PLACES.iter().any(|p| off(v, *p) <= NEAR) {
            ("spare", "같은 방향에 더 알맞은 그림이 있어서 뺐습니다.")
        } else {
            (
                "direction",
                "Tripo는 앞, 왼쪽, 뒤, 오른쪽 그림만 받아서 뺐습니다.",
            )
        };
        leave(why, Severity::Info, &[v.azimuth_deg], text.into());
    }

    let front = views
        .iter()
        .find(|v| up.first() == Some(&v.azimuth_deg) && off(v, 0.0) <= NEAR);
    let Some(front) = front.map(|v| v.azimuth_deg) else {
        let text = "앞에서 본 그림이 꼭 있어야 합니다. 묶음에 앞 그림을 넣으세요.";
        leave("front", Severity::Error, &[0.0], text.into());
        return (vec![], out);
    };

    for f in found.iter().filter(|f| f.rule_id == "reference.opposite") {
        let value = f.evidence["value"].as_f64().unwrap_or(0.0);
        let pair = f.evidence["azimuths"].as_array().into_iter().flatten();
        let pair: Vec<f64> = pair.filter_map(|a| a.as_f64()).collect();
        if value <= CLASH || !pair.iter().all(|a| up.contains(a)) {
            continue;
        }
        // 어느 쪽이 틀렸는지 앱은 모른다. 꼭 있어야 하는 앞만 남긴다.
        let drop: Vec<f64> = pair.into_iter().filter(|a| *a != front).collect();
        up.retain(|a| !drop.contains(a));
        let percent = (value * 100.0).round();
        let text = if drop.len() == 1 {
            format!(
                "앞 그림과 모양이 크게 달라서({percent}%) 뺐습니다. 올리면 3D가 뒤틀릴 수 있습니다."
            )
        } else {
            format!(
                "두 그림의 모양이 크게 달라서({percent}%) 모두 뺐습니다. 틀린 그림을 바꾸면 둘 다 올릴 수 있습니다."
            )
        };
        leave("clash", Severity::Warn, &drop, text);
    }
    (up, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use studio_core::Severity;

    fn around(count: u32) -> Vec<View> {
        let step = 360.0 / f64::from(count);
        let view = |i| View {
            azimuth_deg: f64::from(i) * step,
            score: 100,
            map: false,
        };
        (0..count).map(view).collect()
    }

    fn differ(a: f64, b: f64, value: f64) -> Finding {
        Finding {
            rule_id: "reference.opposite".into(),
            rule_version: 1,
            severity: Severity::Warn,
            message: String::new(),
            evidence: json!({ "azimuths": [a, b], "value": value }),
        }
    }

    /// 뺀 까닭과 방향.
    fn told(out: &[Finding]) -> Vec<(&str, Vec<f64>)> {
        let views = |f: &Finding| serde_json::from_value(f.evidence["azimuths"].clone()).unwrap();
        out.iter()
            .map(|f| (f.rule_id.trim_start_matches("tripo."), views(f)))
            .collect()
    }

    #[test]
    fn tc_m18_03_only_what_tripo_takes_is_chosen() {
        let (up, out) = choose(&around(4), &[]);
        assert_eq!((up, told(&out)), (vec![0.0, 90.0, 180.0, 270.0], vec![]));

        // 24장이면 네 장만 올리고 스무 장은 뺀다. 다섯 장이면 한 장을 뺀다.
        let (up, out) = choose(&around(24), &[]);
        assert_eq!(up, [0.0, 90.0, 180.0, 270.0]);
        assert_eq!(out.len(), 20);
        assert!(told(&out).iter().all(|(why, _)| *why == "direction"));
        let mut five = around(4);
        five.push(View {
            azimuth_deg: 45.0,
            score: 100,
            map: false,
        });
        let (up, out) = choose(&five, &[]);
        assert_eq!((up.len(), told(&out)), (4, vec![("direction", vec![45.0])]));

        // 깊이 그림은 자리가 비어도 넣지 않는다.
        let mut depth = around(4);
        depth[1].map = true;
        let (up, out) = choose(&depth, &[]);
        assert_eq!(up, [0.0, 180.0, 270.0]);
        assert_eq!(told(&out), [("map", vec![90.0])]);
    }

    #[test]
    fn nothing_goes_up_without_a_front() {
        let mut depth = around(4);
        depth[0].map = true;
        let (up, out) = choose(&depth, &[]);
        assert_eq!(up, [] as [f64; 0]);
        assert_eq!(told(&out), [("map", vec![0.0]), ("front", vec![0.0])]);
        assert_eq!(told(&choose(&[], &[]).1), [("front", vec![0.0])]);
    }

    #[test]
    fn a_slightly_turned_picture_fills_a_place_once() {
        let mut views = around(4);
        views[1].azimuth_deg = 82.0;
        views.push(View {
            azimuth_deg: 95.0,
            score: 100,
            map: false,
        });
        // 각도가 가까운 쪽을 고르지만, 그림이 많이 나쁘면 다른 쪽을 고른다.
        let (up, out) = choose(&views, &[]);
        assert_eq!(up, [0.0, 95.0, 180.0, 270.0]);
        assert_eq!(told(&out), [("spare", vec![82.0])]);
        views[4].score = 75;
        assert_eq!(choose(&views, &[]).0, [0.0, 82.0, 180.0, 270.0]);
        // 앞에서 조금 돌아간 그림도 앞이다.
        views[0].azimuth_deg = 355.0;
        assert_eq!(choose(&views, &[]).0[0], 355.0);
        views[0].azimuth_deg = 337.5;
        assert_eq!(told(&choose(&views, &[]).1).last().unwrap().0, "front");
    }

    #[test]
    fn pictures_that_clash_badly_stay_out() {
        // 앞은 꼭 있어야 하므로 뒤를 뺀다. 옆은 어느 쪽이 틀렸는지 몰라 둘 다 뺀다.
        let (up, out) = choose(&around(4), &[differ(0.0, 180.0, 0.33)]);
        assert_eq!(up, [0.0, 90.0, 270.0]);
        assert_eq!(told(&out), [("clash", vec![180.0])]);
        assert!(out[0].message.contains("33%"), "{out:?}");
        let (up, out) = choose(&around(4), &[differ(90.0, 270.0, 0.34)]);
        assert_eq!(up, [0.0, 180.0]);
        assert_eq!(told(&out), [("clash", vec![90.0, 270.0])]);

        // 작은 차이는 알리기만 한다. 올리지 않는 비스듬한 그림끼리 어긋난 것은 상관없다.
        for found in [differ(0.0, 180.0, 0.09), differ(45.0, 225.0, 0.5)] {
            let (up, _) = choose(&around(8), &[found]);
            assert_eq!(up, [0.0, 90.0, 180.0, 270.0]);
        }
    }
}
