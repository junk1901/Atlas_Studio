//! 만든 곳마다 이름이 다른 뼈를 공통 이름으로 잇는다. 공통 이름은 VRM의 사람 뼈대를 따르고, 손가락만
//! `leftIndex1`처럼 손바닥에서부터 번호를 매긴다.

use std::collections::BTreeMap;

use serde_json::Value;

/// 공통 이름과, 그 뼈가 파일에서 몇 번째인지.
pub(super) type Bones = BTreeMap<String, usize>;

/// 동작을 옮기려면 꼭 있어야 하는 뼈. 팔다리는 양쪽 모두다.
const MIDDLE: [(&str, &str); 3] = [("hips", "엉덩이"), ("spine", "허리"), ("head", "머리")];
const LIMBS: [(&str, &str); 6] = [
    ("UpperArm", "위팔"),
    ("LowerArm", "아래팔"),
    ("Hand", "손"),
    ("UpperLeg", "허벅지"),
    ("LowerLeg", "종아리"),
    ("Foot", "발"),
];

/// 없는 필수 뼈의 우리말 이름.
pub(super) fn missing(bones: &Bones) -> Vec<String> {
    let middle = MIDDLE.map(|(key, name)| (key.to_owned(), name.to_owned()));
    let limbs = [("left", "왼쪽"), ("right", "오른쪽")]
        .into_iter()
        .flat_map(|(key, side)| LIMBS.map(|(k, n)| (format!("{key}{k}"), format!("{side} {n}"))));
    let all = middle.into_iter().chain(limbs);
    all.filter(|(key, _)| !bones.contains_key(key))
        .map(|(_, name)| name)
        .collect()
}

/// 뼈의 이름을 보고 잇는다. 부모가 먼저 와야 한다.
pub(super) fn by_name<'a>(names: impl Iterator<Item = (usize, &'a str)>) -> Bones {
    let (mut bones, mut back, mut pelvis) = (Bones::new(), vec![], None);
    for (i, name) in names {
        match common(name).as_deref() {
            Some("pelvis") => pelvis = pelvis.or(Some(i)),
            Some("back") => back.push(i),
            Some(key) => {
                bones.entry(key.to_owned()).or_insert(i);
            }
            None => {}
        }
    }
    // 엉덩이 아래에 골반을 따로 둔 뼈대에서는 엉덩이가 온몸을 움직인다.
    if let Some(i) = pelvis {
        bones.entry("hips".into()).or_insert(i);
    }
    // 등뼈는 만든 곳마다 수가 다르다. 맨 아래와 맨 위가 맞아야 어깨와 머리의 방향이 맞는다.
    let ends = [
        ("spine", 0),
        ("chest", 1),
        ("upperChest", back.len().max(3) - 1),
    ];
    for (key, at) in ends {
        if let Some(i) = back.get(at) {
            bones.insert(key.into(), *i);
        }
    }
    bones
}

/// VRM에는 어느 뼈가 무엇인지 적혀 있다. VRM이 아니면 없다.
pub(super) fn by_vrm(json: &Value) -> Option<Bones> {
    let new = json.pointer("/extensions/VRMC_vrm/humanoid/humanBones");
    let old = json.pointer("/extensions/VRM/humanoid/humanBones");
    let pairs: Vec<(&str, &Value)> = match (new, old) {
        (Some(Value::Object(all)), _) => all.iter().map(|(k, v)| (&**k, &v["node"])).collect(),
        (_, Some(Value::Array(all))) => all
            .iter()
            .filter_map(|b| Some((b["bone"].as_str()?, &b["node"])))
            .collect(),
        _ => return None,
    };
    let key = |name: &str| {
        // 엄지의 마디 이름은 판마다 하나씩 밀려 있다.
        let thumb = new.is_some() && name.contains("ThumbProximal");
        match name {
            "spine" | "chest" | "upperChest" => Some(name.to_owned()),
            _ if thumb => common(&name.replace("Proximal", "2")),
            _ => common(name),
        }
    };
    let found = |(name, node): (&str, &Value)| Some((key(name)?, node.as_u64()? as usize));
    Some(pairs.into_iter().filter_map(found).collect())
}

/// `mixamorig:LeftForeArm`, `forearm_l`, `J_Bip_L_LowerArm`은 모두 `leftLowerArm`이다. 등뼈는 모두 `back`이다.
fn common(name: &str) -> Option<String> {
    let mut words = words(name.rsplit(':').next()?);
    // 뼈대의 이름이 앞에 붙기도 한다.
    while let Some(first) = words.first() {
        let extra = ["mixamorig", "j", "c", "bip", "cc", "base", "def", "org"];
        if !extra.contains(&&**first) {
            break;
        }
        words.remove(0);
        if words.first().is_some_and(|w| w.parse::<u32>().is_ok()) {
            words.remove(0);
        }
    }
    let side = words
        .iter()
        .position(|w| matches!(&**w, "l" | "left" | "r" | "right"));
    let side = side.map(|i| match words.remove(i).starts_with('l') {
        true => "left",
        false => "right",
    });
    let word = words.concat();
    let Some(side) = side else {
        let back = word.trim_end_matches(|c: char| c.is_ascii_digit());
        return Some(match (&*word, back) {
            ("hips" | "hip", _) => "hips".into(),
            ("pelvis" | "head", _) => word,
            ("neck" | "neck1" | "necktwist1", _) => "neck".into(),
            (_, "spine" | "chest" | "upperchest" | "waist") => "back".into(),
            _ => return None,
        });
    };
    let part = match &*word {
        "shoulder" | "clavicle" | "collar" => "Shoulder",
        "arm" | "upperarm" => "UpperArm",
        "forearm" | "lowerarm" => "LowerArm",
        "hand" => "Hand",
        "upleg" | "upperleg" | "thigh" => "UpperLeg",
        "leg" | "lowerleg" | "calf" | "shin" => "LowerLeg",
        "foot" => "Foot",
        "toe" | "toes" | "toebase" | "ball" => "Toes",
        _ => return finger(&word).map(|f| format!("{side}{f}")),
    };
    Some(format!("{side}{part}"))
}

/// `handindex1`, `findex01`, `indexproximal`은 모두 `Index1`이다.
fn finger(word: &str) -> Option<String> {
    let all = [
        ("thumb", "Thumb"),
        ("index", "Index"),
        ("middle", "Middle"),
        ("ring", "Ring"),
        ("little", "Little"),
        ("pinky", "Little"),
    ];
    let (before, name, joint) = all.iter().find_map(|(key, name)| {
        let (before, joint) = word.split_once(key)?;
        Some((before, name, joint))
    })?;
    let joint = match joint {
        "1" | "metacarpal" | "proximal" => 1,
        "2" | "intermediate" => 2,
        "3" | "distal" => 3,
        _ => return None,
    };
    matches!(before, "" | "hand" | "f").then(|| format!("{name}{joint}"))
}

/// 기호, 대문자, 숫자에서 나눈 소문자 낱말. 숫자 앞의 0은 뗀다.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = vec![String::new()];
    for (i, c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| chars[i]);
        let after = chars.get(i + 1);
        let cut = before.is_some_and(|b| {
            let new =
                c.is_uppercase() && (!b.is_uppercase() || after.is_some_and(|a| a.is_lowercase()));
            !c.is_alphanumeric() || new || b.is_ascii_digit() != c.is_ascii_digit()
        });
        if cut {
            out.push(String::new());
        }
        if c.is_alphanumeric()
            && let Some(last) = out.last_mut()
        {
            last.extend(c.to_lowercase());
        }
    }
    out.retain(|w| !w.is_empty());
    for w in &mut out {
        if let Ok(n) = w.parse::<u32>() {
            *w = n.to_string();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 파일에 적힌 이름과 공통 이름.
    fn named(names: &[&str]) -> Vec<(String, String)> {
        let bones = by_name(names.iter().copied().enumerate());
        let pair = |(key, i): (String, usize)| (names[i].to_owned(), key);
        bones.into_iter().map(pair).collect()
    }

    fn both(middle: &[&str], limbs: &[&str], side: impl Fn(&str, bool) -> String) -> Vec<String> {
        let middle = middle.iter().map(|n| n.to_string());
        let limbs = [true, false]
            .into_iter()
            .flat_map(|left| limbs.iter().map(move |n| (n, left)));
        middle.chain(limbs.map(|(n, left)| side(n, left))).collect()
    }

    fn finds(names: &[String], want: &[(&str, &str)]) {
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let bones = by_name(names.iter().copied().enumerate());
        assert_eq!(missing(&bones), [""; 0], "{names:?}");
        let got = named(&names);
        for (name, key) in want {
            let pair = (name.to_string(), key.to_string());
            assert!(got.contains(&pair), "{name} → {key}: {got:?}");
        }
    }

    #[test]
    fn tc_m09_02_every_kind_of_skeleton_gives_the_needed_bones() {
        let word = |left| if left { "Left" } else { "Right" };
        let mixamo = both(
            &[
                "Hips",
                "Spine",
                "Spine1",
                "Spine2",
                "Neck",
                "Head",
                "HeadTop_End",
            ]
            .map(|n| &*Box::leak(format!("mixamorig:{n}").into_boxed_str())),
            &[
                "Shoulder",
                "Arm",
                "ForeArm",
                "Hand",
                "HandThumb1",
                "HandPinky3",
                "HandPinky4",
                "UpLeg",
                "Leg",
                "Foot",
                "ToeBase",
                "Toe_End",
            ],
            |n, left| format!("mixamorig:{}{n}", word(left)),
        );
        finds(
            &mixamo,
            &[
                ("mixamorig:Spine2", "upperChest"),
                ("mixamorig:LeftArm", "leftUpperArm"),
                ("mixamorig:RightLeg", "rightLowerLeg"),
                ("mixamorig:LeftHandPinky3", "leftLittle3"),
                ("mixamorig:RightToeBase", "rightToes"),
            ],
        );
        assert_eq!(
            named(&["mixamorig:HeadTop_End", "mixamorig:LeftToe_End"]),
            []
        );

        // Tripo에서 고를 수 있는 다른 이름들.
        let short = |left| if left { "l" } else { "r" };
        let unreal = both(
            &[
                "pelvis", "spine_01", "spine_02", "spine_03", "spine_04", "neck_01", "head",
            ],
            &[
                "clavicle",
                "upperarm",
                "upperarm_twist_01",
                "lowerarm",
                "hand",
                "index_02",
                "thigh",
                "calf",
                "foot",
                "ball",
            ],
            |n, left| format!("{n}_{}", short(left)),
        );
        finds(
            &unreal,
            &[
                ("pelvis", "hips"),
                ("spine_04", "upperChest"),
                ("upperarm_l", "leftUpperArm"),
                ("index_02_r", "rightIndex2"),
            ],
        );
        let actor = both(
            &[
                "CC_Base_Hip",
                "CC_Base_Pelvis",
                "CC_Base_Waist",
                "CC_Base_Spine01",
                "CC_Base_NeckTwist01",
                "CC_Base_Head",
            ],
            &[
                "Clavicle", "Upperarm", "Forearm", "Hand", "Index1", "Thigh", "Calf", "Foot",
                "ToeBase",
            ],
            |n, left| format!("CC_Base_{}_{n}", short(left).to_uppercase()),
        );
        finds(
            &actor,
            &[
                ("CC_Base_Hip", "hips"),
                ("CC_Base_Waist", "spine"),
                ("CC_Base_L_Index1", "leftIndex1"),
            ],
        );
        let unity = both(
            &["Hips", "Spine", "Chest", "UpperChest", "Neck", "Head"],
            &[
                "Shoulder", "UpperArm", "LowerArm", "Hand", "UpperLeg", "LowerLeg", "Foot", "Toes",
            ],
            |n, left| format!("{}_{n}", word(left)),
        );
        finds(
            &unity,
            &[("Chest", "chest"), ("Left_UpperArm", "leftUpperArm")],
        );
        let vroid = both(
            &[
                "J_Bip_C_Hips",
                "J_Bip_C_Spine",
                "J_Bip_C_Chest",
                "J_Bip_C_Neck",
                "J_Bip_C_Head",
            ],
            &[
                "Shoulder", "UpperArm", "LowerArm", "Hand", "Thumb1", "UpperLeg", "LowerLeg",
                "Foot",
            ],
            |n, left| format!("J_Bip_{}_{n}", short(left).to_uppercase()),
        );
        finds(
            &vroid,
            &[
                ("J_Bip_R_LowerArm", "rightLowerArm"),
                ("J_Bip_L_Thumb1", "leftThumb1"),
            ],
        );
    }

    #[test]
    fn tc_m09_02_a_vrm_says_which_bone_is_which() {
        let bones = [
            "hips",
            "leftUpperArm",
            "leftThumbProximal",
            "leftIndexProximal",
        ];
        let old: Vec<_> = (3..)
            .zip(bones)
            .map(|(n, b)| json!({ "bone": b, "node": n }))
            .collect();
        let old = json!({ "extensions": { "VRM": { "humanoid": { "humanBones": old } } } });
        let new: serde_json::Map<_, _> = (3..)
            .zip(bones)
            .map(|(n, b)| (b.to_owned(), json!({ "node": n })))
            .collect();
        let new = json!({ "extensions": { "VRMC_vrm": { "humanoid": { "humanBones": new } } } });
        let want = |thumb: &str| {
            let all = [
                ("hips", 3),
                ("leftUpperArm", 4),
                (thumb, 5),
                ("leftIndex1", 6),
            ];
            all.map(|(k, n)| (k.to_owned(), n)).into()
        };
        assert_eq!(by_vrm(&old), Some(want("leftThumb1")));
        assert_eq!(by_vrm(&new), Some(want("leftThumb2")));
        assert_eq!(by_vrm(&json!({})), None);
    }

    #[test]
    fn tc_m09_02_what_is_missing_is_named() {
        let bones = by_name([(0, "Hips"), (1, "Spine"), (2, "Head"), (3, "Prop_L")].into_iter());
        let lost = missing(&bones);
        assert_eq!(lost.len(), 12);
        assert_eq!((&*lost[0], &*lost[11]), ("왼쪽 위팔", "오른쪽 발"));
    }
}
