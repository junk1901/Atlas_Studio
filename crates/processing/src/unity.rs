//! Unity가 원래 쓰는 파일을 만든다. 그림의 설정(`.meta`), 동작이 든 애니메이터(`.controller`), 끌어다 놓는
//! 프리팹(`.prefab`)이다.
//!
//! 스크립트를 넣지 않는다. 폴더마다 같은 스크립트가 들어가면 이름이 겹쳐 프로젝트가 멈춘다. 파일은 서로를 GUID로
//! 찾는다. GUID는 `seed`에서 정하므로 다시 내보내도 게임에서 이어 둔 것이 끊기지 않는다.

use std::fmt::{Result, Write};

use sha2::{Digest, Sha256};
use studio_core::Rect;

use crate::engine::{PIXEL_ART, Sprite, animations, shown_ms};

pub const PICTURE: &str = ".png.meta";
/// 여러 장인 그림에 더하는 파일들.
pub const SHEET: [&str; 4] = [".controller", ".controller.meta", ".prefab", ".prefab.meta"];
/// 뒤의 색에 더해 빛나는 이펙트면 더하는 파일들.
pub const GLOW: [&str; 2] = [".mat", ".mat.meta"];
/// Unity가 한 그림에 받는 가장 큰 크기. 이보다 작게 두면 큰 시트가 줄어든다.
const MAX_SIDE: u32 = 16384;
/// Unity가 물체와 하위 에셋에 붙이는 번호.
const CONTROLLER: u64 = 9_100_000;
const MACHINE: u64 = 110_700_000;
const MATERIAL: u64 = 2_100_000;
const HEAD: &str = "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n";

const fn sprite_id(i: usize) -> usize {
    21_300_000 + 2 * i
}
const fn clip_id(i: usize) -> usize {
    7_400_000 + 2 * i
}
const fn state_id(i: usize) -> usize {
    110_200_000 + 2 * i
}

/// 앱이 만든 파일 하나를 가리키는 이름표.
fn guid(seed: &str, suffix: &str) -> String {
    let hash = Sha256::digest(format!("{seed}{suffix}"));
    hash[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// 따옴표로 묶은 글자. Unity처럼 영문이 아닌 글자는 번호로 적는다.
fn quoted(text: &str) -> String {
    let one = |c: char| match c {
        '"' | '\\' => format!("\\{c}"),
        ' '..='~' => c.to_string(),
        c if u32::from(c) <= 0xffff => format!("\\u{:04X}", u32::from(c)),
        c => format!("\\U{:08X}", u32::from(c)),
    };
    format!("\"{}\"", text.chars().map(one).collect::<String>())
}

/// 그림 하나와 함께 둘 파일을 만든다. `suffix`는 `PICTURE`나 `SHEET`에 있는 것이고, `(w, h)`는 그림 전체의 크기다.
pub fn file(suffix: &str, sprite: &Sprite<'_>, (w, h): (u32, u32), seed: &str) -> String {
    let mut out = String::new();
    // String에 쓰는 것은 실패하지 않는다.
    let _ = match suffix {
        PICTURE => picture(&mut out, sprite, (w, h), seed),
        ".controller" => controller(&mut out, sprite, seed),
        ".prefab" => prefab(&mut out, sprite, seed),
        ".mat" => glow(&mut out, sprite),
        ".controller.meta" | ".mat.meta" => {
            let (id, of) = match suffix {
                ".mat.meta" => (MATERIAL, ".mat"),
                _ => (CONTROLLER, ".controller"),
            };
            let main = format!("  mainObjectFileID: {id}\n");
            meta(&mut out, "NativeFormatImporter", &main, &guid(seed, of))
        }
        _ => meta(&mut out, "PrefabImporter", "", &guid(seed, ".prefab")),
    };
    out
}

/// Unity가 만든 형식의 파일에 붙는 설정.
fn meta(out: &mut String, importer: &str, main: &str, guid: &str) -> Result {
    write!(
        out,
        "fileFormatVersion: 2\nguid: {guid}\n{importer}:\n  externalObjects: {{}}\n{main}  userData: \n  assetBundleName: \n  assetBundleVariant: \n"
    )
}

/// 잘라 둔 자리 안에서 본 원점. 0은 왼쪽 아래, 1은 오른쪽 위다. 잘라 낸 여백에 있으면 그 밖의 값이 된다.
fn pivot(anchor: Option<(u32, u32)>, (w, h): (u32, u32), cut: Rect) -> (f64, f64) {
    let (x, y) = anchor.map_or((f64::from(w) / 2.0, f64::from(h) / 2.0), |(x, y)| {
        (x.into(), y.into())
    });
    (
        (x - f64::from(cut.x)) / f64::from(cut.w),
        1.0 - (y - f64::from(cut.y)) / f64::from(cut.h),
    )
}

fn picture(out: &mut String, sprite: &Sprite<'_>, (w, h): (u32, u32), seed: &str) -> Result {
    let small = sprite.side <= PIXEL_ART;
    let whole = Rect { x: 0, y: 0, w, h };
    let (px, py) = pivot(sprite.anchor, (w, h), whole);
    let (mode, filter) = (if sprite.sheet.is_some() { 2 } else { 1 }, u8::from(!small));
    // 도트는 압축하면 색이 번진다.
    let compression = u8::from(!small);
    let all = sprite.sheet.map_or(&[][..], |s| &s.frames);
    // 빈 타일은 뺀다. 남은 타일의 번호는 그대로다.
    let shown = |i: &usize| sprite.tiles.is_none_or(|t| t.filled[*i]);
    let frames: Vec<_> = (0..all.len()).filter(shown).map(|i| (i, &all[i])).collect();
    // 타일은 Unity의 격자 한 칸(1)에 꼭 맞아야 한다. 키운 그림은 게임에서 원래 그림과 같은 크기로 보인다.
    let unit = sprite.tiles.map_or(100 * sprite.scale, |t| t.grid.tile.0);
    // Unity는 왼쪽, 아래, 오른쪽, 위의 차례로 적는다.
    let [left, bottom, right, top] = sprite
        .nine
        .as_ref()
        .map_or([0; 4], |s| [s.left, s.bottom, s.right, s.top]);
    let base = sprite.image.strip_suffix(".png").unwrap_or(sprite.image);
    let names: Vec<_> = frames
        .iter()
        .map(|(i, _)| (*i, quoted(&format!("{base}_{i}"))))
        .collect();
    write!(
        out,
        "fileFormatVersion: 2\nguid: {}\nTextureImporter:\n",
        guid(seed, ".png")
    )?;
    if names.is_empty() {
        writeln!(out, "  internalIDToNameTable: []")?;
    } else {
        writeln!(out, "  internalIDToNameTable:")?;
        for (i, name) in &names {
            writeln!(
                out,
                "  - first:\n      213: {}\n    second: {name}",
                sprite_id(*i)
            )?;
        }
    }
    write!(
        out,
        "  externalObjects: {{}}
  serializedVersion: 12
  mipmaps:
    mipMapMode: 0
    enableMipMap: 0
    sRGBTexture: 1
  isReadable: 0
  textureFormat: 1
  maxTextureSize: {MAX_SIDE}
  textureSettings:
    serializedVersion: 2
    filterMode: {filter}
    aniso: 1
    mipBias: 0
    wrapU: 1
    wrapV: 1
    wrapW: 1
  nPOTScale: 0
  compressionQuality: 50
  spriteMode: {mode}
  spriteExtrude: 1
  spriteMeshType: 0
  alignment: 9
  spritePivot: {{x: {px}, y: {py}}}
  spritePixelsToUnits: {unit}
  spriteBorder: {{x: {left}, y: {bottom}, z: {right}, w: {top}}}
  spriteGenerateFallbackPhysicsShape: 1
  alphaUsage: 1
  alphaIsTransparency: 1
  textureType: 8
  textureShape: 1
  platformSettings:
  - serializedVersion: 3
    buildTarget: DefaultTexturePlatform
    maxTextureSize: {MAX_SIDE}
    resizeAlgorithm: 0
    textureFormat: -1
    textureCompression: {compression}
    compressionQuality: 50
    crunchedCompression: 0
    allowsAlphaSplitting: 0
    overridden: 0
  spriteSheet:
    serializedVersion: 2
"
    )?;
    if names.is_empty() {
        writeln!(out, "    sprites: []")?;
    } else {
        writeln!(out, "    sprites:")?;
    }
    for ((i, f), (_, name)) in frames.iter().zip(&names) {
        let (px, py) = pivot(sprite.anchor, (f.width, f.height), f.source);
        // Unity는 그림의 아래에서부터 센다.
        let (r, y) = (f.rect, h - f.rect.y - f.rect.h);
        write!(
            out,
            "    - serializedVersion: 2
      name: {name}
      rect:
        serializedVersion: 2
        x: {}
        y: {y}
        width: {}
        height: {}
      alignment: 9
      pivot: {{x: {px}, y: {py}}}
      border: {{x: 0, y: 0, z: 0, w: 0}}
      outline: []
      physicsShape: []
      tessellationDetail: 0
      bones: []
      spriteID: {}
      internalID: {}
      vertices: []
      indices: 
      edges: []
      weights: []
",
            r.x,
            r.w,
            r.h,
            guid(seed, &format!(".png#{i}")),
            sprite_id(*i)
        )?;
    }
    write!(
        out,
        "    outline: []
    physicsShape: []
    bones: []
    spriteID: {}
    internalID: 0
    vertices: []
    indices: 
    edges: []
    weights: []
    secondaryTextures: []
",
        guid(seed, ".png#")
    )?;
    if names.is_empty() {
        writeln!(out, "    nameFileIdTable: {{}}")?;
    } else {
        writeln!(out, "    nameFileIdTable:")?;
        for (i, name) in &names {
            writeln!(out, "      {name}: {}", sprite_id(*i))?;
        }
    }
    writeln!(
        out,
        "  spritePackingTag: \n  userData: \n  assetBundleName: \n  assetBundleVariant: "
    )
}

const fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// 동작마다 클립과 상태를 하나씩 둔 애니메이터. 처음 동작부터 재생한다.
fn controller(out: &mut String, sprite: &Sprite<'_>, seed: &str) -> Result {
    let Some(meta) = sprite.sheet else {
        return Ok(());
    };
    let png = guid(seed, ".png");
    let all = animations(meta, &['/', '.']);
    let base = sprite.image.strip_suffix(".png").unwrap_or(sprite.image);
    write!(
        out,
        "{HEAD}--- !u!91 &{CONTROLLER}
AnimatorController:
  m_ObjectHideFlags: 0
  m_Name: {}
  serializedVersion: 5
  m_AnimatorParameters: []
  m_AnimatorLayers:
  - serializedVersion: 5
    m_Name: Base Layer
    m_StateMachine: {{fileID: {MACHINE}}}
    m_Mask: {{fileID: 0}}
    m_Motions: []
    m_Behaviours: []
    m_BlendingMode: 0
    m_SyncedLayerIndex: -1
    m_DefaultWeight: 0
    m_IKPass: 0
    m_SyncedLayerAffectsTiming: 0
    m_Controller: {{fileID: {CONTROLLER}}}
--- !u!1107 &{MACHINE}
AnimatorStateMachine:
  serializedVersion: 6
  m_ObjectHideFlags: 1
  m_Name: Base Layer
  m_ChildStates:
",
        quoted(base)
    )?;
    for i in 0..all.len() {
        write!(
            out,
            "  - serializedVersion: 1\n    m_State: {{fileID: {}}}\n    m_Position: {{x: 300, y: {}, z: 0}}\n",
            state_id(i),
            i * 60
        )?;
    }
    write!(
        out,
        "  m_ChildStateMachines: []
  m_AnyStateTransitions: []
  m_EntryTransitions: []
  m_StateMachineTransitions: {{}}
  m_StateMachineBehaviours: []
  m_AnyStatePosition: {{x: 50, y: 60, z: 0}}
  m_EntryPosition: {{x: 50, y: 0, z: 0}}
  m_ExitPosition: {{x: 50, y: 120, z: 0}}
  m_ParentStateMachinePosition: {{x: 800, y: 20, z: 0}}
  m_DefaultState: {{fileID: {}}}
",
        state_id(0)
    )?;
    for (i, (name, order)) in all.iter().enumerate() {
        let name = quoted(name);
        write!(
            out,
            "--- !u!1102 &{}
AnimatorState:
  serializedVersion: 6
  m_ObjectHideFlags: 1
  m_Name: {name}
  m_Speed: 1
  m_CycleOffset: 0
  m_Transitions: []
  m_StateMachineBehaviours: []
  m_Position: {{x: 50, y: 50, z: 0}}
  m_IKOnFeet: 0
  m_WriteDefaultValues: 1
  m_Mirror: 0
  m_SpeedParameterActive: 0
  m_MirrorParameterActive: 0
  m_CycleOffsetParameterActive: 0
  m_TimeParameterActive: 0
  m_Motion: {{fileID: {}}}
  m_Tag: 
  m_SpeedParameter: 
  m_MirrorParameter: 
  m_CycleOffsetParameter: 
  m_TimeParameter: 
",
            state_id(i),
            clip_id(i)
        )?;
        let ms = |i: u32| shown_ms(&meta.frames[i as usize]);
        // 모든 장의 시간을 나누어떨어지게 하는 가장 긴 간격이 클립의 한 칸이다.
        let step = order.iter().map(|&i| ms(i)).fold(0, gcd);
        let (mut keys, mut used, mut at) = (String::new(), String::new(), 0_u32);
        for &f in order {
            let own = format!(
                "{{fileID: {}, guid: {png}, type: 3}}",
                sprite_id(f as usize)
            );
            write!(
                keys,
                "    - time: {}\n      value: {own}\n",
                f64::from(at) / 1000.0
            )?;
            writeln!(used, "    - {own}")?;
            at += ms(f);
        }
        write!(
            out,
            "--- !u!74 &{}
AnimationClip:
  m_ObjectHideFlags: 0
  m_Name: {name}
  serializedVersion: 7
  m_Legacy: 0
  m_Compressed: 0
  m_UseHighQualityCurve: 1
  m_RotationCurves: []
  m_CompressedRotationCurves: []
  m_EulerCurves: []
  m_PositionCurves: []
  m_ScaleCurves: []
  m_FloatCurves: []
  m_PPtrCurves:
  - serializedVersion: 2
    curve:
{keys}    attribute: m_Sprite
    path: 
    classID: 212
    script: {{fileID: 0}}
    flags: 2
  m_SampleRate: {}
  m_WrapMode: 0
  m_ClipBindingConstant:
    genericBindings:
    - serializedVersion: 2
      path: 0
      attribute: 0
      script: {{fileID: 0}}
      typeID: 212
      customType: 23
      isPPtrCurve: 1
    pptrCurveMapping:
{used}  m_AnimationClipSettings:
    serializedVersion: 2
    m_StartTime: 0
    m_StopTime: {}
    m_LoopTime: {}
  m_EditorCurves: []
  m_EulerEditorCurves: []
  m_Events: []
",
            clip_id(i),
            1000.0 / f64::from(step),
            f64::from(at) / 1000.0,
            u8::from(sprite.looped)
        )?;
    }
    Ok(())
}

/// 뒤의 색에 더하는 재질. Unity에 들어 있는 셰이더(Legacy Shaders/Particles/Additive)를 쓴다. 이 셰이더는 색을 두 배로
/// 하므로 절반을 곱해 원래 색으로 맞춘다.
fn glow(out: &mut String, sprite: &Sprite<'_>) -> Result {
    let base = sprite.image.strip_suffix(".png").unwrap_or(sprite.image);
    write!(
        out,
        "{HEAD}--- !u!21 &{MATERIAL}
Material:
  serializedVersion: 8
  m_ObjectHideFlags: 0
  m_Name: {}
  m_Shader: {{fileID: 200, guid: 0000000000000000f000000000000000, type: 0}}
  m_CustomRenderQueue: -1
  m_SavedProperties:
    serializedVersion: 3
    m_TexEnvs: []
    m_Floats: []
    m_Colors:
    - _TintColor: {{r: 0.5, g: 0.5, b: 0.5, a: 0.5}}
",
        quoted(base)
    )
}

/// 장면에 끌어다 놓는 물체. 첫 프레임을 보이고 애니메이터를 단다.
fn prefab(out: &mut String, sprite: &Sprite<'_>, seed: &str) -> Result {
    let base = sprite.image.strip_suffix(".png").unwrap_or(sprite.image);
    let name = quoted(base);
    let material = match sprite.glows() {
        true => format!(
            "{{fileID: {MATERIAL}, guid: {}, type: 2}}",
            guid(seed, ".mat")
        ),
        false => "{fileID: 10754, guid: 0000000000000000f000000000000000, type: 0}".into(),
    };
    write!(
        out,
        "{HEAD}--- !u!1 &100000
GameObject:
  m_ObjectHideFlags: 0
  serializedVersion: 6
  m_Component:
  - component: {{fileID: 400000}}
  - component: {{fileID: 21200000}}
  - component: {{fileID: 9500000}}
  m_Layer: 0
  m_Name: {name}
  m_TagString: Untagged
  m_IsActive: 1
--- !u!4 &400000
Transform:
  m_ObjectHideFlags: 0
  m_GameObject: {{fileID: 100000}}
  serializedVersion: 2
  m_LocalRotation: {{x: 0, y: 0, z: 0, w: 1}}
  m_LocalPosition: {{x: 0, y: 0, z: 0}}
  m_LocalScale: {{x: 1, y: 1, z: 1}}
  m_Children: []
  m_Father: {{fileID: 0}}
--- !u!212 &21200000
SpriteRenderer:
  m_ObjectHideFlags: 0
  m_GameObject: {{fileID: 100000}}
  m_Enabled: 1
  m_Materials:
  - {material}
  m_Sprite: {{fileID: {}, guid: {}, type: 3}}
  m_Color: {{r: 1, g: 1, b: 1, a: 1}}
--- !u!95 &9500000
Animator:
  serializedVersion: 5
  m_ObjectHideFlags: 0
  m_GameObject: {{fileID: 100000}}
  m_Enabled: 1
  m_Avatar: {{fileID: 0}}
  m_Controller: {{fileID: {CONTROLLER}, guid: {}, type: 2}}
",
        sprite_id(0),
        guid(seed, ".png"),
        guid(seed, ".controller")
    )
}

#[cfg(test)]
mod tests {
    use studio_core::{SheetFrame, SheetMeta, SheetTag, TagDirection};

    use super::*;

    /// 10×20으로 잘라 둔 32×48 프레임 세 장. 시간이 서로 다르다.
    fn walking() -> SheetMeta {
        let frame = |x, duration_ms| SheetFrame {
            name: String::new(),
            rect: Rect {
                x,
                y: 0,
                w: 10,
                h: 20,
            },
            source: Rect {
                x: 8,
                y: 24,
                w: 10,
                h: 20,
            },
            width: 32,
            height: 48,
            duration_ms,
        };
        let tag = |name: &str, from, to| SheetTag {
            name: name.into(),
            from,
            to,
            direction: TagDirection::Forward,
        };
        SheetMeta {
            schema_version: 1,
            frames: vec![frame(0, 80), frame(10, 120), frame(20, 0)],
            tags: vec![tag("걷기/S", 0, 1), tag("idle", 2, 2)],
            effect: None,
        }
    }

    fn made(suffix: &str, sheet: Option<&SheetMeta>, seed: &str) -> String {
        let sprite = Sprite {
            name: "기사",
            image: "기사.png",
            side: 48,
            sheet,
            anchor: Some((16, 44)),
            looped: false,
            tiles: None,
            nine: None,
            scale: 1,
        };
        file(suffix, &sprite, (30, 64), seed)
    }

    fn has(text: &str, all: &[&str]) {
        for want in all {
            assert!(text.contains(want), "{want}\n---\n{text}");
        }
    }

    #[test]
    fn tc_m23_05_a_sheet_is_sliced_with_its_feet_as_the_pivot() {
        let sheet = walking();
        let text = made(PICTURE, Some(&sheet), "a");
        has(
            &text,
            &[
                "spriteMode: 2",
                "filterMode: 0",
                "textureCompression: 0",
                "name: \"\\uAE30\\uC0AC_1\"",
                // Unity는 아래에서부터 센다: 64 - 0 - 20
                "x: 10\n        y: 44\n        width: 10\n        height: 20",
                // 발 (16, 44)는 잘라 둔 자리의 왼쪽에서 8/10, 바닥이다.
                "pivot: {x: 0.8, y: 0}",
            ],
        );
        assert_eq!(text.matches("internalID: 2130000").count(), 3);
    }

    #[test]
    fn tc_m23_05_each_tag_becomes_a_clip_with_its_own_timing() {
        let text = made(".controller", Some(&walking()), "a");
        has(
            &text,
            &[
                "m_Name: \"\\uAC77\\uAE30_S\"",
                "- time: 0.08\n",
                // 80과 120밀리초를 나누어떨어지게 하는 간격은 40밀리초다.
                "m_SampleRate: 25\n",
                "m_StopTime: 0.2\n    m_LoopTime: 0",
                "m_StopTime: 0.1\n",
            ],
        );
        assert_eq!(text.matches("--- !u!74 ").count(), 2);
        assert_eq!(text.matches("--- !u!1102 ").count(), 2);
    }

    /// 다시 내보내도 GUID가 같아 게임에서 이어 둔 것이 끊기지 않는다. 다른 에셋과는 겹치지 않는다.
    #[test]
    fn tc_m23_05_files_find_each_other_and_keep_their_guid() {
        let sheet = walking();
        let of = |suffix: &str, seed: &str| {
            let text = made(suffix, Some(&sheet), seed);
            text.lines().nth(1).unwrap()["guid: ".len()..].to_owned()
        };
        let (png, own) = (of(PICTURE, "a"), of(".controller.meta", "a"));
        assert_eq!(png.len(), 32);
        has(&made(".controller", Some(&sheet), "a"), &[&png]);
        has(&made(".prefab", Some(&sheet), "a"), &[&png, &own]);
        assert_eq!(png, of(PICTURE, "a"));
        assert!(![own, of(".prefab.meta", "a"), of(PICTURE, "b")].contains(&png));
    }

    #[test]
    fn tc_m23_05_one_picture_keeps_its_feet() {
        let text = made(PICTURE, None, "a");
        has(
            &text,
            &["spriteMode: 1", "sprites: []", "nameFileIdTable: {}"],
        );
        // 16/30, 1 - 44/64
        has(&text, &["spritePivot: {x: 0.5333333333333333, y: 0.3125}"]);
    }
}
