//! 체형을 고르면 뼈대가 있는 몸을 만들어 기본 모델로 등록한다. 몸은 사용자가 Blender에 설치한 MPFB가 만든다.

use std::fs;

use studio_adapters::{
    blender::{self, Blender},
    tool,
};
use studio_core::{
    BaseKind, BodyMake, BodyShape, Category, LicenseTerms, Permission, Recipe, Result, SourceInfo,
    SourceOrigin, ToolKind, new_id, recipe::Op,
};
use studio_processing::{Limits, mesh};
use studio_storage::{Library, Source, asset, base, license, revision, rusqlite::Connection};

use crate::{
    Item,
    model::{media, tell},
    scheduler::Amounts,
    sheet::store,
};

/// 뼈의 이름이 Mixamo와 같은 뼈대. 팔을 내린 자세가 기준이라, Mixamo의 동작은 자세 차이를 맞춰야 입힐 수 있다.
const RIG: &str = "mixamo";
const SITE: &str = "https://github.com/makehumancommunity/mpfb2";

/// 몸을 만드는 동안 Blender가 쓰는 메모리.
pub fn need() -> Amounts {
    Amounts {
        gpu: 1,
        ..Amounts::memory(1 << 30)
    }
}

/// 만들 몸의 이름. 작업 목록과 파일 이름에 쓴다.
pub fn name(shape: &BodyShape) -> String {
    let who = if shape.gender < 0.5 {
        "여성"
    } else {
        "남성"
    };
    let age = match shape.age {
        a if a < 0.65 => "청년",
        a if a < 0.9 => "중년",
        _ => "노년",
    };
    format!("{who} {age} {:.0}cm", shape.height_m * 100.0)
}

/// 몸을 만들어 새 에셋으로 넣고, 기본 모델로 등록하고, 출처와 라이선스를 적는다.
pub fn make(
    lib: &Library,
    project_id: &str,
    shape: &BodyShape,
    blender: &Blender,
    item: &Item,
) -> Result<String> {
    shape.validate()?;
    let version = tool::probe(ToolKind::Blender, &blender.exe)?;
    let dir = lib.root().join("work").join(new_id());
    fs::create_dir_all(&dir)?;
    let max = Limits::default().max_file_bytes;
    let made = blender::make_body(blender, &dir, shape, RIG, max, &item.cancel, &tell(item));
    let _ = fs::remove_dir_all(&dir);
    let (glb, mpfb) = made?;
    let model = mesh::probe("glb", &glb, &|_| None)?;
    let source = SourceInfo {
        origin: SourceOrigin::Editor,
        url: Some(SITE.into()),
        creator: Some("MakeHuman Team".into()),
        tool: Some("MPFB".into()),
        tool_version: Some(mpfb.clone()),
    };
    let how = BodyMake {
        shape: shape.clone(),
        rig: RIG.into(),
        mpfb,
        blender: version,
    };
    let mut recipe = Recipe::single("body", Op::BodyMake(how), None);
    recipe.nodes[0].inputs.clear();
    let file_name = &format!("{}.glb", name(shape));
    store(
        lib,
        (&[Source::Bytes(&glb)], &["glb"]),
        &media(&model),
        &[],
        item,
        |tx, files, node_run_id| {
            let add = |asset_id: &str| {
                license::attach(tx, asset_id, &cc0(tx)?)?;
                base::set(tx, asset_id, Some(BaseKind::Body))?;
                let new = revision::NewDerived {
                    asset_id,
                    parent_id: None,
                    inputs: &[],
                    recipe: &recipe,
                    node_run_id,
                    file_name,
                    hash: &files[0].hash,
                    sheet: None,
                    mask: None,
                };
                revision::insert_derived(tx, &new)
            };
            asset::insert_made(tx, project_id, Category::Character, file_name, &source, add)
        },
    )
}

/// MPFB의 몸에 붙는 라이선스. 앞에서 적은 것이 있으면 그것을 쓴다.
fn cc0(db: &Connection) -> Result<String> {
    let terms = LicenseTerms {
        name: "MPFB 신체 (CC0 1.0)".into(),
        spdx: Some("CC0-1.0".into()),
        source_url: Some(format!("{SITE}/blob/master/LICENSE.md")),
        creator: Some("MakeHuman Team".into()),
        commercial_use: Permission::Yes,
        modification: Permission::Yes,
        attribution_text: None,
        share_alike: false,
        terms_captured_at: None,
    };
    match license::list(db)?.into_iter().find(|l| l.terms == terms) {
        Some(l) => Ok(l.id),
        None => Ok(license::create(db, &terms, None)?.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::tests::real, testing::Env};
    use studio_core::{ErrorCode, Revision, RightsState, Skeleton};

    const SHAPE: BodyShape = BodyShape {
        gender: 0.0,
        age: 0.5,
        muscle: 0.5,
        weight: 0.5,
        height_m: 1.65,
    };

    fn fake(env: &Env) -> Blender {
        blender::fake(&crate::testing::fake_tool(), &env.dir.path().join("bin"))
    }

    fn go(env: &Env, shape: &BodyShape, blender: &Blender) -> Result<Revision> {
        let id = make(&env.lib, &env.project, shape, blender, &env.item())?;
        env.lib.read(|c| revision::get(c, &id))
    }

    #[test]
    fn req_m07_07_a_body_is_a_base_model_with_its_shape_and_rights_written_down() {
        let env = Env::new();
        let blender = fake(&env);
        let made = go(&env, &SHAPE, &blender).unwrap();
        assert_eq!(
            (&*made.file_name, &*made.format),
            ("여성 청년 165cm.glb", "glb")
        );
        let recipe = made.recipe.unwrap();
        assert!(recipe.nodes[0].inputs.is_empty(), "재료가 없다");
        let Op::BodyMake(how) = &recipe.nodes[0].op else {
            panic!("다른 처리다");
        };
        assert_eq!(how.shape, SHAPE);
        assert_eq!((&*how.mpfb, &*how.blender), ("2.0.18", "5.2.6 LTS"));

        let old = BodyShape {
            gender: 1.0,
            age: 1.0,
            ..SHAPE
        };
        go(&env, &old, &blender).unwrap();
        let all = env.lib.read(|c| base::list(c, &env.project)).unwrap();
        let said: Vec<_> = all.iter().map(|b| (&*b.name, b.kind, b.rights)).collect();
        let body = |name| (name, BaseKind::Body, RightsState::Cleared);
        assert_eq!(said, [body("남성 노년 165cm"), body("여성 청년 165cm")]);
        let source = env
            .lib
            .read(|c| asset::detail(c, &made.asset_id))
            .unwrap()
            .source;
        assert_eq!(source.origin, SourceOrigin::Editor);
        assert_eq!(source.tool.as_deref(), Some("MPFB"));
        let licenses = env.lib.read(license::list).unwrap();
        assert_eq!(licenses.len(), 1, "라이선스는 한 번만 적는다");
    }

    #[test]
    fn a_failed_body_says_why_and_leaves_nothing() {
        let env = Env::new();
        let missing = BodyShape {
            height_m: 1.5,
            ..SHAPE
        };
        let e = go(&env, &missing, &fake(&env)).unwrap_err();
        assert_eq!(e.code, ErrorCode::ToolFailed);
        assert!(e.detail.unwrap().contains("MPFB"));
        assert_eq!(
            env.lib.read(|c| base::list(c, &env.project)).unwrap().len(),
            0
        );
        let work = env.lib.root().join("work");
        assert_eq!(std::fs::read_dir(work).map_or(0, |d| d.count()), 0);
    }

    #[test]
    fn only_grown_ups_of_a_real_height_are_made() {
        let bad = [
            BodyShape { age: 0.4, ..SHAPE },
            BodyShape {
                height_m: 1.3,
                ..SHAPE
            },
            BodyShape {
                height_m: 165.0,
                ..SHAPE
            },
            BodyShape {
                weight: f64::NAN,
                ..SHAPE
            },
            BodyShape {
                gender: 1.1,
                ..SHAPE
            },
        ];
        for shape in bad {
            assert_eq!(shape.validate().unwrap_err().code, ErrorCode::InvalidInput);
        }
        SHAPE.validate().unwrap();
    }

    /// 실행: `STUDIO_BLENDER`에 blender.exe의 경로를 적고 `cargo test -p studio-workflow real_blender -- --ignored`.
    #[test]
    #[ignore = "Blender와 MPFB가 깔린 PC에서만 실행한다"]
    fn tc_m07_07_real_blender_makes_the_same_body_from_the_same_shape() {
        let env = Env::new();
        let made = go(&env, &SHAPE, &real()).unwrap();
        let model = made.model.unwrap();
        assert_eq!((model.bones, model.skeleton), (52, Some(Skeleton::Mixamo)));
        let height = model.size.unwrap()[1];
        assert!((height - 1.65).abs() < 0.001, "{height}");
        assert_eq!(go(&env, &SHAPE, &real()).unwrap().hash, made.hash);
        // 끝값에서도 키가 맞고 모양은 달라진다.
        let big = BodyShape {
            gender: 1.0,
            muscle: 1.0,
            weight: 1.0,
            height_m: 2.1,
            ..SHAPE
        };
        let big = go(&env, &big, &real()).unwrap();
        let height = big.model.unwrap().size.unwrap()[1];
        assert!((height - 2.1).abs() < 0.001, "{height}");
        assert_ne!(big.hash, made.hash);
    }
}
