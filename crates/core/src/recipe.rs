use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AlphaMode, AnchorKind, AppError, BlendMode, Clip, Direction, ErrorCode, PictureAlpha, Result,
    ScaleMethod, StylePreset, VerticalAlign,
};

/// 결과를 다시 만드는 데 필요한 처리 순서. 결과 리비전과 함께 저장한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Recipe {
    pub schema_version: u32,
    pub preset_revision_id: Option<String>,
    pub nodes: Vec<Node>,
    pub tools: Vec<Tool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Node {
    pub key: String,
    #[serde(flatten)]
    pub op: Op,
    pub version: u32,
    pub inputs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Tool {
    pub kind: String,
    pub version: String,
}

impl Tool {
    fn native() -> Self {
        Self {
            kind: "native".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
}

/// 처리 하나. 결과가 달라지게 고치면 노드 버전을 올린다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
#[ts(export)]
pub enum Op {
    AlphaClean(AlphaClean),
    PixelSnap(PixelSnap),
    CropTrim(CropTrim),
    PixelResize(PixelResize),
    Pad(Pad),
    /// 색을 맞추기 전에 프레임 사이의 작은 색 변화를 없앤다.
    Stabilize(Stabilize),
    PaletteMap(PaletteMap),
    Despeckle(Despeckle),
    Outline(Outline),
    /// 여러 그림을 받으므로 다른 처리와 이을 수 없다.
    SheetPack(SheetPack),
    /// 그림은 그대로 두고 프레임의 자리만 정한다.
    SheetSplit(SheetSplit),
    SheetUnfold(SheetUnfold),
    /// 몸 그림 위에 머리카락, 옷, 장비 같은 파츠를 겹친다. 입력은 몸과 파츠다.
    SheetLayers(SheetLayers),
    /// 그림은 그대로 두고 늘려 쓸 때 지킬 테두리만 정한다.
    NineSlice(NineSlice),
    /// 프레임의 자리는 그대로 두고, 이펙트로 보여 주는 방법을 정한다.
    SheetEffect(SheetEffect),
    SheetAseprite(SheetAseprite),
    SvgRaster(SvgRaster),
    BackgroundRemove(BackgroundRemove),
    /// 다른 처리와 이어서 할 수 있는 배경 지우기.
    BackgroundCut(BackgroundCut),
    DepthEstimate(DepthEstimate),
    NormalFromDepth(NormalFromDepth),
    ReferenceAlign(ReferenceAlign),
    OggEncode(OggEncode),
    VideoFrame(VideoFrame),
    ModelNormalize(ModelNormalize),
    ModelReduce(ModelReduce),
    ModelRetopo(ModelRetopo),
    ModelUnwrap(ModelUnwrap),
    /// 입력은 펼친 모델과, 색과 굴곡을 가져올 모델이다.
    ModelTexture(ModelTexture),
    ModelMotion(ModelMotion),
    ModelAttach(ModelAttach),
    ModelRender(ModelRender),
    BodyMake(BodyMake),
    /// 그림은 그대로 두고, 사람이 여기까지 한 것을 보고 이어서 할지 정한다. 결과의 레시피에는 남지 않는다.
    Review(Review),
}

macro_rules! params {
    ($($(#[$doc:meta])* $name:ident { $($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(deny_unknown_fields)]
        #[ts(export)]
        pub struct $name { $($(#[$attr])* pub $field: $ty,)* }
    )+};
}

/// 소리를 고치는 방법. 언제나 원본에서 다시 만들고, 시각은 원본의 처음부터 잰다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SoundEdit {
    pub start_ms: u32,
    /// 없으면 끝까지다.
    pub end_ms: Option<u32>,
    /// 서서히 커지고 작아지는 시간.
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
    /// 맞출 크기(LUFS). 없으면 그대로 둔다.
    pub loudness: Option<i32>,
    /// 반복할 소리면, 이음매가 들리지 않게 끝을 처음과 겹치는 시간. 그만큼 짧아진다.
    pub loop_ms: Option<u32>,
}

params! {
    AlphaClean { threshold: u8, mode: AlphaMode }
    /// 가짜 도트를 칸마다 픽셀 하나로 줄인다. `cell`이 없으면 칸 크기를 찾아 쓴다.
    PixelSnap { cell: Option<f64> }
    CropTrim {}
    PixelResize { method: ScaleMethod, width: u32, height: u32, fit: Fit, align: VerticalAlign }
    Pad { left: u32, top: u32, right: u32, bottom: u32 }
    /// `dither`는 섞는 세기(0~100)이고, 0이면 가장 가까운 색만 쓴다.
    PaletteMap { space: ColorSpace, palette_revision_id: String, #[serde(default)] dither: u8 }
    /// 앞 프레임과의 색 차이가 `tolerance`(OKLab 거리의 100배) 이하면 앞 프레임의 색을 이어 쓴다.
    Stabilize { tolerance: u8 }
    /// 이웃에 같은 색이 없는 픽셀을 없앤다.
    Despeckle {}
    /// 바깥에 한 픽셀 두께의 선을 두른다. `color`가 없으면 그림에서 가장 어두운 색을 쓴다.
    Outline { color: Option<[u8; 3]> }
    /// 프레임을 시트 한 장에 놓는다. `columns`가 있으면 같은 크기의 칸에 순서대로, 없으면 투명한
    /// 가장자리를 자르고 빈틈없이 놓는다. `extrude`는 옆 프레임이 비치지 않도록 가장자리 색을 늘리는
    /// 폭이다. `duration_ms`는 시간이 없는 그림 한 장을 보여 줄 시간이다.
    SheetPack { columns: Option<u32>, margin: u32, spacing: u32, extrude: u32, max_side: u32,
        duration_ms: u32 }
    /// 시트를 같은 크기의 칸으로 나눈다. `rows`가 있으면 줄마다 동작과 방향의 이름을 붙인다. `tiles`면 타일셋이라,
    /// 한 칸이 안 되는 끝은 빼고 나눈다.
    SheetSplit {
        width: u32, height: u32, margin: u32, spacing: u32, duration_ms: u32, rows: Vec<SheetRow>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] #[ts(as = "Option<bool>", optional)] tiles: bool,
    }
    /// 리비전 `body`의 그림에 `layers`를 아래에서 위로 놓는 차례대로 겹친다.
    SheetLayers { body: String, layers: Vec<PartLayer> }
    /// 겹칠 그림 `item`(리비전). 몸과 같은 프레임끼리 겹치고, 오른쪽과 아래로 `x`, `y`픽셀 옮긴다.
    PartLayer { item: String, slot: PartSlot, depth: PartDepth, x: i32, y: i32 }
    /// 버튼이나 창을 늘릴 때 그대로 두는 테두리의 두께(픽셀). 그 안쪽만 늘어난다.
    NineSlice { left: u32, top: u32, right: u32, bottom: u32 }
    /// `alpha`는 받은 그림의 색을 적은 방식이고, 결과는 언제나 `straight`다. `duration_ms`가 있으면 모든 프레임을
    /// 그 시간만큼 보여 주고, 없으면 시트의 시간을 지킨다.
    SheetEffect { alpha: PictureAlpha, blend: BlendMode, looped: bool, duration_ms: Option<u32> }
    /// 움직이는 그림의 모든 프레임을 시트로 펼친다. 시간은 파일에 적힌 대로 쓴다.
    SheetUnfold {}
    /// Aseprite로 ASE 파일의 모든 프레임을 시트로 펼친다. `version`은 그때 쓴 Aseprite다.
    SheetAseprite { version: String }
    /// SVG를 긴 변이 `side`픽셀인 그림으로 그린다.
    SvgRaster { side: u32 }
    /// 모델로 배경을 투명하게 한다. 어떤 모델이었는지 파일의 해시로 남긴다.
    BackgroundRemove { model: String, sha256: String }
    /// 테두리에서 이어진 한 가지 색을 투명하게 한다. 이미 투명한 그림은 그대로 둔다.
    BackgroundCut {}
    Review {}
    /// 모델이 그림 한 장에서 짐작한 깊이. 가까울수록 크고, 실제 거리는 모른다.
    DepthEstimate { model: String, sha256: String }
    /// 짐작한 깊이의 기울기로 구한 면의 방향. `strength`는 대상의 긴 변에 견준 두께로 친 값이다.
    NormalFromDepth { strength: f64 }
    /// 묶음의 다른 그림과 키, 발 위치, 캔버스를 맞춘다. 원본의 점 `(x, y)`는 한 변이 `side`인 그림의
    /// `(left + x·scale, top + y·scale)`로 간다. `scale`이 1보다 크면 키운 것이다. `cut`이면 단색 배경을 지웠다.
    ReferenceAlign { side: u32, scale: f64, left: f64, top: f64, cut: bool }
    /// 소리를 OGG(Vorbis)로 바꾼다. `quality`는 0~10이고 클수록 좋고 크다. `version`은 그때 쓴 FFmpeg다.
    /// `edit`는 바꾸면서 고친 것이고, 그대로 바꾸었으면 없다.
    OggEncode {
        quality: u8, version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] #[ts(optional)] edit: Option<SoundEdit>,
    }
    /// 영상에서 1초에 `fps`장으로 셀 때 `frame`번째(0부터) 그림. `version`은 그때 쓴 FFmpeg다.
    VideoFrame { fps: f64, frame: u32, version: String }
    /// 모델을 표준 좌표(m, +Y가 위, +Z가 앞, 바닥이 0)로 맞춘 GLB로 만든다. 파일의 1이 `scale`m이고,
    /// 세운 다음 위에서 보아 시계 반대 방향으로 `turn`도 돌린다. `center`면 바닥의 가운데를 원점으로 옮긴다.
    /// `blender`는 GLB로 바꿀 때 쓴 버전이고, 처음부터 GLB였으면 없다. `lost`는 BLEND 밖에 있어 빠진 그림의 이름이고,
    /// `skipped`는 그대로 옮기지 않고 빼거나 바꾼 것이다. `without`은 뺀 물체로, 받은 GLB의 `nodes`에서의 차례다.
    ModelNormalize {
        scale: f64, up: UpAxis, turn: u16, center: bool, #[serde(default)] blender: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[ts(as = "Option<Vec<String>>", optional)] lost: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[ts(as = "Option<Vec<String>>", optional)] skipped: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] #[ts(as = "Option<Vec<u32>>", optional)] without: Vec<u32>,
    }
    /// GLB의 삼각형을 모두 합쳐 `triangles`개쯤으로 줄인다. `made`는 줄인 뒤에 잰 것이다.
    ModelReduce { triangles: u32, #[serde(default)] made: Option<ModelReduced> }
    /// 줄이기 전과 뒤의 삼각형 수. `drift`는 잴 모양이 없으면 없다.
    ModelReduced { before: u32, after: u32, drift: Option<ModelDrift> }
    /// 줄인 모델이 원래와 얼마나 다른지. 두 겉면 사이의 거리(평균, 95%, 최대)를 원래 모델의 대각선에 대한 비율로
    /// 적는다. `outline`은 물체마다 둘레 여덟 방향에서 본
    /// 윤곽이 겹치는 비율(IoU) 가운데 가장 낮은 것이다.
    ModelDrift { mean: f64, p95: f64, max: f64, outline: f64 }
    /// GLB의 면을 Blender로 새로 짜서 모두 합쳐 `triangles`개쯤으로 만든다(리토폴로지). `made`는 짠 뒤에 잰 것이고,
    /// `version`은 그때 쓴 Blender다. 사람이 승인해야 다음 처리를 할 수 있다.
    ModelRetopo { triangles: u32, version: String, #[serde(default)] made: Option<ModelReduced> }
    /// GLB의 겉면을 겹치지 않게 텍스처 한 장에 펼친다(UV). `made`는 펼친 뒤에 잰 것이다.
    ModelUnwrap { #[serde(default)] made: Option<ModelUnwrapped> }
    /// UV의 `set`번째(0부터) 칸에 조각 `pieces`개로 펼쳤다. `used`는 텍스처에서 쓰는 넓이, `overlap`은 쓰는 넓이 가운데
    /// 둘 이상이 함께 쓰는 비율이다. `uneven`은 그림이 가장 촘촘한 곳이 가장 성긴 곳의 몇 배인지다(양 끝 5%는 뺀 길이의 비율).
    ModelUnwrapped { set: u32, pieces: u32, used: f64, overlap: f64, uneven: f64 }
    /// 둘째 입력의 색과 굴곡을, 첫째 입력을 펼친 한 장(가로세로 `side`)에 굽는다. `made`는 구운 뒤에 잰 것이다.
    ModelTexture { side: u32, #[serde(default)] made: Option<ModelTextured> }
    /// 삼각형 `from`개에서 옮겼다. `missed`는 두 겉면이 너무 떨어져 믿기 어려운 넓이의 비율, `bumps`는 작은 굴곡(노멀)도 담았는지다.
    ModelTextured { from: u32, missed: f64, bumps: bool }
    /// 둘째 입력에 든 `clip`번째(0부터) 동작을 GLB의 뼈대에 맞춰 `name`으로 더한다.
    ModelMotion { clip: u32, name: String }
    /// 리비전 `item`의 물건을 GLB의 몸에 `name`으로 붙인다. 알아서 놓은 자리에서 몸의 왼쪽, 위, 앞으로 `nudge_m`만큼 옮기고,
    /// 앞으로 숙이고, 왼쪽으로 돌리고, 오른쪽으로 기울이는 각도가 `turn_deg`이며, 크기는 `size`배다. `hide`면 옷에 덮인 몸을 뺀다.
    ModelAttach {
        item: String, name: String, slot: AttachSlot, nudge_m: [f64; 3], turn_deg: [f64; 3], size: f64, hide: bool,
        #[serde(default)] made: Option<ModelAttached>,
    }
    /// 붙인 물건의 부모 뼈와, 거기에서 본 자리다. 옷은 온몸의 뼈를 따르므로 `bone`이 없고 몸이 선 곳에서 본 자리다.
    ModelAttached { bone: Option<String>, translation: [f64; 3], rotation: [f64; 4], scale: [f64; 3] }
    /// 표준 좌표의 모델을 방향마다 직교 카메라로 그린다. 한 장은 `width`×`height`의 `supersample`배이고,
    /// 1m가 `pixels_per_meter`픽셀이며, 모델의 원점이 `anchor`에 온다(셋 다 배율을 곱하기 전의 값).
    /// 조명은 카메라를 따라 돌므로 어느 방향에서나 같은 쪽에서 비친다. `blender`는 그때 쓴 버전이다.
    ModelRender {
        directions: Vec<Direction>, elevation_deg: f64, pixels_per_meter: f64, width: u32, height: u32,
        anchor: [f64; 2], supersample: u32, light: String, engine: String, blender: Option<String>,
        /// 그린 동작. 없으면 멈춘 기본 자세다.
        #[serde(default)] clip: Option<RenderClip>,
        #[serde(default)] look: RenderLook,
        /// 깊이 그림에서 0(가장 먼 곳)과 1(가장 가까운 곳)이 원점보다 카메라에 얼마나 가까운지(m).
        #[serde(default)] depth_m: Option<[f64; 2]>,
    }
    /// 파일의 `index`번째 동작을 같은 간격의 `frames`장으로 나눈 것. `seconds`는 동작의 길이다.
    /// `looped`면 끝이 처음과 이어지는 동작이라 끝 자세를 빼고, 옮겨 가는 만큼을 되돌려 제자리에서 그린다.
    /// `moved_m`은 되돌린 거리(m)로, 모델의 왼쪽(+X)과 앞쪽(+Z)이다.
    RenderClip {
        index: u32, name: String, frames: u32, seconds: f64, looped: bool, moved_m: Option<[f64; 2]>,
    }
    /// 체형 값으로 만든 몸. 같은 값과 같은 버전이면 정점이 모두 같다. `rig`는 넣은 뼈대이고, `mpfb`와
    /// `blender`는 그때 쓴 버전이다.
    BodyMake { shape: BodyShape, rig: String, mpfb: String, blender: String }
    /// `gender`는 0이 여성이고 1이 남성, `age`는 0.5가 25세이고 1이 90세다. `muscle`과 `weight`는 0.5가 보통이다.
    BodyShape { gender: f64, age: f64, muscle: f64, weight: f64, height_m: f64 }
    /// 시트의 한 줄. `frames`는 앞에서부터 쓰는 칸의 수이고, 없으면 줄 전체를 쓴다.
    SheetRow { action: String, direction: Option<Direction>, frames: Option<u32> }
}

crate::types::str_enum!(
    /// `contain`은 비율을 지키고 남는 곳을 비운다. `stretch`는 크기를 그대로 맞춘다. `original`은
    /// 크기를 바꾸지 않고 넣으며, 들어가지 않을 때만 `contain`처럼 줄인다.
    Fit { Contain = "contain", Stretch = "stretch", Original = "original" }
);
crate::types::str_enum!(
    /// 물건을 붙이는 곳. `Body`는 옷처럼 온몸의 뼈를 따르고, 나머지는 뼈 하나에 매달린다.
    AttachSlot {
        Body = "body", Head = "head", RightHand = "right_hand", LeftHand = "left_hand",
        Back = "back", Waist = "waist",
    }
);
crate::types::str_enum!(
    /// 몸에 겹치는 그림이 무엇인지. 손은 캐릭터의 오른손과 왼손이다.
    PartSlot {
        Clothes = "clothes", Back = "back", Head = "head", Face = "face", Hair = "hair", Hat = "hat",
        RightHand = "right_hand", LeftHand = "left_hand",
    }
);
crate::types::str_enum!(
    /// 몸의 앞에 그릴지 뒤에 그릴지. `auto`는 방향마다 알아서 정한다.
    PartDepth { Auto = "auto", Front = "front", Back = "back" }
);
crate::types::str_enum!(
    /// 파일에서 위를 향한 축. `z`는 앞이 -Y인 Blender의 방향이다.
    UpAxis { Y = "y", Z = "z" }
);
crate::types::str_enum!(
    /// 모델을 무엇으로 그릴지. `color`는 게임에 쓰는 그림이고 나머지는 참고 그림이다. `clay`는 회색 점토다.
    /// `depth`는 가까울수록 밝고, `normal`은 카메라에서 본 면의 방향(오른쪽 +X, 위 +Y, 앞 +Z)을 색으로 적는다.
    #[derive(Default)]
    RenderLook { #[default] Color = "color", Clay = "clay", Depth = "depth", Normal = "normal" }
);

crate::types::str_enum!(ColorSpace { Oklab = "oklab" });

impl RenderClip {
    /// 규격의 빠르기에 가장 가까운 장수로 나눈다.
    pub fn new(index: u32, clip: &Clip, looped: bool, fps: u32) -> Self {
        let seconds = f64::from(clip.duration_ms) / 1000.0;
        let steps = (seconds * f64::from(fps)).round() as u32;
        Self {
            index,
            name: clip.name.clone(),
            frames: if looped { steps.max(1) } else { steps + 1 },
            seconds,
            looped,
            moved_m: None,
        }
    }
}

impl ModelAttach {
    pub fn validate(&self) -> Result<()> {
        let fits = self.nudge_m.iter().all(|v| v.abs() <= 3.0)
            && self.turn_deg.iter().all(|v| v.abs() <= 360.0)
            && (0.01..=100.0).contains(&self.size)
            && (!self.hide || self.slot == AttachSlot::Body);
        fits.then_some(()).ok_or_else(|| {
            AppError::new(ErrorCode::InvalidInput)
                .with_detail("3m까지 옮기고, 한 바퀴까지 돌리고, 1~10000% 크기로 붙일 수 있습니다")
        })
    }
}

impl PartLayer {
    /// `d`쪽을 볼 때 몸의 뒤에 그리는가. 방향을 모르면 앞을 본 것으로 친다.
    pub fn behind(&self, d: Option<Direction>) -> bool {
        // 카메라가 캐릭터의 앞이면 `ahead`가, 왼쪽이면 `left`가 1이다.
        let (left, ahead) = d.map_or(0.0, Direction::azimuth_deg).to_radians().sin_cos();
        // 카메라에 얼마나 가까운지. 손은 몸의 앞쪽 옆에 있다. 어느 쪽도 아니면 몸이 앞을 볼 때 앞이다.
        let near = match (self.depth, self.slot) {
            (PartDepth::Front, _) => return false,
            (PartDepth::Back, _) => return true,
            (PartDepth::Auto, PartSlot::Back) => -ahead,
            (PartDepth::Auto, PartSlot::RightHand) => ahead * 1.01 - left,
            (PartDepth::Auto, PartSlot::LeftHand) => ahead * 1.01 + left,
            (PartDepth::Auto, _) => return false,
        };
        near < 1e-6
    }
}

impl BodyShape {
    /// 옷이 없는 몸이라 어른만 만든다. 키는 어느 체형에서나 자연스러운 범위다.
    pub fn validate(&self) -> Result<()> {
        let fits = [self.gender, self.muscle, self.weight]
            .iter()
            .all(|v| (0.0..=1.0).contains(v))
            && (0.5..=1.0).contains(&self.age)
            && (1.4..=2.1).contains(&self.height_m);
        fits.then_some(()).ok_or_else(|| {
            AppError::new(ErrorCode::InvalidInput)
                .with_detail("키는 140~210cm이고, 나이는 어른이어야 합니다")
        })
    }
}

impl ModelRender {
    /// 그릴 때의 초. 멈춘 자세는 0초 한 장이다.
    pub fn times_s(&self) -> Vec<f64> {
        let Some(c) = &self.clip else {
            return vec![0.0];
        };
        let steps = if c.looped { c.frames } else { c.frames - 1 }.max(1);
        (0..c.frames)
            .map(|i| c.seconds * f64::from(i) / f64::from(steps))
            .collect()
    }
}

const INPUT: &str = "$input";

fn is_review(node: &Node) -> bool {
    matches!(node.op, Op::Review(_))
}

/// 참고 그림 한 장의 긴 변(픽셀).
const REFERENCE_SIDE: u32 = 1024;

/// 캐릭터 모델에서 잰 면의 방향과 견주어 가장 가까웠던 값.
const NORMAL_STRENGTH: f64 = 0.15;

fn clean(p: &StylePreset) -> Op {
    Op::AlphaClean(AlphaClean {
        threshold: p.alpha.threshold,
        mode: p.alpha.mode,
    })
}

/// 규격에 팔레트가 있으면 색을 맞춘다.
fn palette(p: &StylePreset) -> Option<(&'static str, Op)> {
    let map = PaletteMap {
        space: ColorSpace::Oklab,
        palette_revision_id: p.palette_revision_id.clone()?,
        dither: 0,
    };
    Some(("palette", Op::PaletteMap(map)))
}

impl Recipe {
    /// 처리 하나로 된 레시피.
    pub fn single(key: &str, op: Op, preset_revision_id: Option<String>) -> Self {
        Self {
            schema_version: 1,
            preset_revision_id,
            nodes: vec![Node {
                key: key.into(),
                op,
                version: 1,
                inputs: [("image".into(), INPUT.into())].into(),
            }],
            tools: vec![Tool::native()],
        }
    }

    /// 그림에서 짐작한 깊이나 면의 방향. 다른 `look`은 짐작할 수 없다.
    pub fn estimate(look: RenderLook, model: &str, sha256: &str) -> Result<Self> {
        let depth = Op::DepthEstimate(DepthEstimate {
            model: model.into(),
            sha256: sha256.into(),
        });
        let normal = Op::NormalFromDepth(NormalFromDepth {
            strength: NORMAL_STRENGTH,
        });
        let ops = match look {
            RenderLook::Depth => vec![("depth", depth)],
            RenderLook::Normal => vec![("depth", depth), ("normal", normal)],
            RenderLook::Color | RenderLook::Clay => {
                return Err(AppError::new(ErrorCode::InvalidInput)
                    .with_detail("그림에서는 깊이와 표면 방향만 뽑을 수 있습니다"));
            }
        };
        Ok(Self::chain(None, ops))
    }

    /// 프리셋 규격에 맞추는 기본 변환(P01).
    pub fn from_preset(preset_revision_id: &str, p: &StylePreset) -> Self {
        // 도트 단위로 작게 만든 뒤 마지막에 정수배로 키운다.
        let dot = p.pixel_size;
        let (w, h) = (p.canvas.width / dot, p.canvas.height / dot);
        let (x, y) = (p.anchor.x / dot, p.anchor.y / dot);
        // 기준점이 발밑이면 그림의 아래 가운데를 기준점에 맞춘다.
        let half = x.min(w - x);
        let on_ground = p.anchor.kind == AnchorKind::GroundCenter && y > 0 && half > 0;
        let (area, align) = if on_ground {
            ((half * 2, y), VerticalAlign::Bottom)
        } else {
            ((w, h), VerticalAlign::Center)
        };
        let resize = |width, height, fit, align| {
            Op::PixelResize(PixelResize {
                method: p.scale.method,
                width,
                height,
                fit,
                align,
            })
        };
        let mut ops = vec![
            ("alpha", clean(p)),
            ("trim", Op::CropTrim(CropTrim {})),
            ("scale", resize(area.0, area.1, Fit::Contain, align)),
        ];
        if area != (w, h) {
            let left = if on_ground { x - half } else { 0 };
            let pad = Pad {
                left,
                top: 0,
                right: w - area.0 - left,
                bottom: h - area.1,
            };
            ops.push(("pad", Op::Pad(pad)));
        }
        ops.extend(palette(p));
        if dot > 1 {
            ops.push((
                "dots",
                resize(
                    p.canvas.width,
                    p.canvas.height,
                    Fit::Stretch,
                    VerticalAlign::Center,
                ),
            ));
        }
        Self::chain(Some(preset_revision_id), ops)
    }

    /// 규격과 같은 각도와 자리에서 크게 그린 참고 그림. 도트로 줄이지 않는다.
    pub fn from_model_as(look: RenderLook, preset_revision_id: &str, p: &StylePreset) -> Self {
        let mut render = Self::model_render(p, None);
        render.look = look;
        render.supersample = (REFERENCE_SIDE / render.width.max(render.height)).max(1);
        Self::chain(
            Some(preset_revision_id),
            vec![("render", Op::ModelRender(render))],
        )
    }

    fn model_render(p: &StylePreset, clip: Option<RenderClip>) -> ModelRender {
        let dot = p.pixel_size;
        let (width, height) = (p.canvas.width / dot, p.canvas.height / dot);
        let per_dot = |v: f64| v / f64::from(dot);
        ModelRender {
            directions: p.directions.clone(),
            elevation_deg: p.camera.elevation_deg,
            pixels_per_meter: per_dot(p.camera.pixels_per_meter),
            width,
            height,
            anchor: [p.anchor.x, p.anchor.y].map(|v| per_dot(v.into())),
            supersample: 4,
            light: "top_left_soft".into(),
            engine: "eevee".into(),
            blender: None,
            clip,
            look: RenderLook::Color,
            depth_m: None,
        }
    }

    /// 모델을 규격의 방향마다 그려 도트로 줄이는 변환. 도트보다 네 배 크게 그린 다음 줄인다.
    pub fn from_model(preset_revision_id: &str, p: &StylePreset, clip: Option<RenderClip>) -> Self {
        let render = Self::model_render(p, clip);
        let (width, height, dot) = (render.width, render.height, p.pixel_size);
        let resize = |width, height, method| {
            Op::PixelResize(PixelResize {
                method,
                width,
                height,
                fit: Fit::Stretch,
                align: VerticalAlign::Center,
            })
        };
        let mut ops = vec![
            ("render", Op::ModelRender(render)),
            ("alpha", clean(p)),
            ("scale", resize(width, height, p.scale.method)),
        ];
        ops.extend(palette(p));
        if dot > 1 {
            let big = resize(p.canvas.width, p.canvas.height, p.scale.method);
            ops.push(("dots", big));
        }
        Self::chain(Some(preset_revision_id), ops)
    }

    /// 앞의 결과를 다음 처리에 차례로 넘긴다.
    pub fn chain(preset_revision_id: Option<&str>, ops: Vec<(&str, Op)>) -> Self {
        let mut from = INPUT.to_owned();
        let nodes = ops
            .into_iter()
            .map(|(key, op)| {
                let input = std::mem::replace(&mut from, format!("{key}.image"));
                Node {
                    key: key.into(),
                    op,
                    version: 1,
                    inputs: [("image".into(), input)].into(),
                }
            })
            .collect();
        Self {
            schema_version: 1,
            preset_revision_id: preset_revision_id.map(Into::into),
            nodes,
            tools: vec![Tool::native()],
        }
    }

    pub fn validate(&self) -> Result<()> {
        let bad = |detail: String| Err(AppError::new(ErrorCode::InvalidInput).with_detail(detail));
        if self.schema_version != 1 {
            return bad(format!(
                "레시피 형식 {}은 읽을 수 없습니다",
                self.schema_version
            ));
        }
        if self.nodes.is_empty() {
            return bad("처리 단계가 없습니다".into());
        }
        let mut from = INPUT.to_owned();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.version != 1 {
                return bad(format!(
                    "{}: 버전 {}을 실행할 수 없습니다",
                    node.key, node.version
                ));
            }
            if node.key.is_empty() || self.nodes[..i].iter().any(|n| n.key == node.key) {
                return bad(format!("단계 이름이 비었거나 겹칩니다: '{}'", node.key));
            }
            if node.inputs.len() != 1 || node.inputs.get("image") != Some(&from) {
                return bad(format!("{}: 입력은 {from}이어야 합니다", node.key));
            }
            from = format!("{}.image", node.key);
        }
        Ok(())
    }

    /// 이름을 붙여 저장해 두고 다른 그림에 쓸 수 있는지 본다.
    pub fn validate_order(&self) -> Result<()> {
        self.validate()?;
        let picture = |op: &Op| {
            matches!(
                op,
                Op::BackgroundCut(_)
                    | Op::AlphaClean(_)
                    | Op::PixelSnap(_)
                    | Op::CropTrim(_)
                    | Op::PixelResize(_)
                    | Op::Pad(_)
                    | Op::Stabilize(_)
                    | Op::PaletteMap(_)
                    | Op::Despeckle(_)
                    | Op::Outline(_)
                    | Op::Review(_)
            )
        };
        let bad = |why: &str| Err(AppError::new(ErrorCode::InvalidInput).with_detail(why));
        if !self.nodes.iter().all(|n| picture(&n.op)) {
            return bad("그림을 고치는 순서만 저장할 수 있습니다");
        }
        match self.nodes.iter().filter(|n| is_review(n)).count() {
            0 => Ok(()),
            1 if self.nodes.len() > 1 => Ok(()),
            1 => bad("확인하기 말고도 할 일을 하나는 넣어 주세요"),
            _ => bad("확인하기는 한 번만 넣을 수 있습니다"),
        }
    }

    /// 사람이 확인할 곳까지의 단계. 확인하는 단계가 없으면 `None`이고, 맨 앞에 있으면 비어 있다.
    pub fn before_review(&self) -> Option<Self> {
        let at = self.nodes.iter().position(is_review)?;
        Some(self.with_nodes(self.nodes[..at].to_vec()))
    }

    /// 확인하는 단계를 뺀 전체.
    pub fn without_review(&self) -> Self {
        let nodes = self.nodes.iter().filter(|n| !is_review(n));
        self.with_nodes(nodes.cloned().collect())
    }

    /// 단계를 바꾸고 차례대로 다시 잇는다.
    fn with_nodes(&self, mut nodes: Vec<Node>) -> Self {
        let mut from = INPUT.to_owned();
        for node in &mut nodes {
            let next = format!("{}.image", node.key);
            node.inputs = [("image".into(), std::mem::replace(&mut from, next))].into();
        }
        Self {
            nodes,
            ..self.clone()
        }
    }

    /// 규격의 칸에 맞추지 않고 그림 전체를 도트로 바꾸는 레시피면 도트 하나의 크기. 칸에 맞출 때는
    /// 항상 둘레를 잘라 내므로 그 단계가 없는 것으로 안다.
    pub fn whole_dot(&self) -> Option<u32> {
        let (mut dots, mut width) = (None, 0);
        for n in &self.nodes {
            match &n.op {
                Op::CropTrim(_) | Op::ModelRender(_) => return None,
                Op::PixelResize(p) => {
                    dots = Some(width);
                    width = p.width;
                }
                Op::Pad(p) => width += p.left + p.right,
                _ => {}
            }
        }
        dots.map(|small: u32| width.checked_div(small).unwrap_or(1).max(1))
    }

    pub fn cuts_background(&self) -> bool {
        let cut = |n: &Node| matches!(n.op, Op::BackgroundCut(_));
        self.nodes.iter().any(cut)
    }

    /// 이 레시피가 쓰는 팔레트 리비전.
    pub fn palettes(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().filter_map(|n| match &n.op {
            Op::PaletteMap(p) => Some(p.palette_revision_id.as_str()),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Canvas, StylePreset};

    fn example() -> Recipe {
        let doc = include_str!("../../../docs/data-model.md").replace("\r\n", "\n");
        let from = doc.find("### 7.2").unwrap();
        let body = &doc[from + doc[from..].find("```json\n").unwrap() + 8..];
        serde_json::from_str(&body[..body.find("```").unwrap()]).unwrap()
    }

    #[test]
    fn document_example_matches_default_preset() {
        let r = example();
        r.validate().unwrap();
        let spec = StylePreset {
            palette_revision_id: Some("0194…".into()),
            ..Default::default()
        };
        let made = Recipe::from_preset("0194…", &spec);
        assert_eq!(made.nodes, r.nodes);
        assert_eq!(
            serde_json::from_str::<Recipe>(&serde_json::to_string(&r).unwrap()).unwrap(),
            r
        );
    }

    #[test]
    fn large_dots_are_made_small_first() {
        let spec = StylePreset {
            canvas: Canvas {
                width: 128,
                height: 128,
            },
            pixel_size: 4,
            ..Default::default()
        };
        let sizes: Vec<_> = Recipe::from_preset("p", &spec)
            .nodes
            .iter()
            .filter_map(|n| match &n.op {
                Op::PixelResize(r) => Some((r.width, r.height)),
                _ => None,
            })
            .collect();
        assert_eq!(sizes, [(32, 29), (128, 128)]);
    }

    #[test]
    fn a_whole_picture_knows_how_big_its_dots_are() {
        let resize = |width, height| {
            Op::PixelResize(PixelResize {
                method: ScaleMethod::Nearest,
                width,
                height,
                fit: Fit::Stretch,
                align: VerticalAlign::Center,
            })
        };
        let room = Pad {
            left: 1,
            top: 1,
            right: 1,
            bottom: 1,
        };
        let whole = |ops| Recipe::chain(Some("p"), ops).whole_dot();
        assert_eq!(whole(vec![("scale", resize(384, 256))]), Some(1));
        assert_eq!(
            whole(vec![
                ("scale", resize(94, 62)),
                ("room", Op::Pad(room)),
                ("dots", resize(384, 256)),
            ]),
            Some(4)
        );
        let fitted = Recipe::from_preset("p", &StylePreset::default());
        assert_eq!(fitted.whole_dot(), None, "규격의 칸에 맞춘 그림");
        assert_eq!(whole(vec![("alpha", clean(&StylePreset::default()))]), None);
    }

    /// 확인하는 단계는 그림을 바꾸지 않으므로 결과의 레시피에는 남기지 않는다.
    #[test]
    fn an_order_is_split_where_it_waits_for_a_person() {
        let trim = || Op::CropTrim(CropTrim {});
        let look = || Op::Review(Review {});
        let cut = || Op::BackgroundCut(BackgroundCut {});
        let order = Recipe::chain(
            Some("p"),
            vec![("cut", cut()), ("review", look()), ("trim", trim())],
        );
        order.validate_order().unwrap();
        let first = Recipe::chain(Some("p"), vec![("cut", cut())]);
        assert_eq!(order.before_review(), Some(first));
        let whole = Recipe::chain(Some("p"), vec![("cut", cut()), ("trim", trim())]);
        assert_eq!(order.without_review(), whole);
        assert_eq!(whole.before_review(), None);
        let only = Recipe::chain(None, vec![("review", look())]);
        assert!(only.validate_order().is_err(), "할 일이 없다");
        let twice = Recipe::chain(None, vec![("a", look()), ("cut", cut()), ("b", look())]);
        assert!(twice.validate_order().is_err(), "한 번만 멈춘다");
    }

    #[test]
    fn a_model_is_drawn_in_dots_and_enlarged_last() {
        let mut spec = StylePreset {
            pixel_size: 2,
            palette_revision_id: Some("색".into()),
            ..Default::default()
        };
        let made = Recipe::from_model("p", &spec, None);
        made.validate().unwrap();
        let keys: Vec<_> = made.nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, ["render", "alpha", "scale", "palette", "dots"]);
        let Op::ModelRender(r) = &made.nodes[0].op else {
            panic!("먼저 그려야 한다");
        };
        assert_eq!((r.width, r.height, r.anchor), (64, 64, [32.0, 58.0]));
        assert_eq!((r.pixels_per_meter, r.elevation_deg), (32.0, 35.264));
        assert_eq!(r.directions, spec.directions);

        spec.pixel_size = 1;
        spec.palette_revision_id = None;
        assert_eq!(Recipe::from_model("p", &spec, None).nodes.len(), 3);
        assert_eq!(r.times_s(), [0.0]);
    }

    #[test]
    fn a_motion_is_split_evenly_at_the_speed_of_the_preset() {
        let times = |duration_ms, looped, fps| {
            let clip = Clip {
                name: "walk".into(),
                duration_ms,
            };
            let clip = RenderClip::new(0, &clip, looped, fps);
            let made = Recipe::from_model("p", &StylePreset::default(), Some(clip));
            let Op::ModelRender(r) = &made.nodes[0].op else {
                panic!("먼저 그려야 한다");
            };
            r.times_s()
        };
        // 되풀이하면 끝 자세가 처음과 같으므로 뺀다.
        assert_eq!(times(1000, true, 4), [0.0, 0.25, 0.5, 0.75]);
        assert_eq!(times(1000, false, 4), [0.0, 0.25, 0.5, 0.75, 1.0]);
        // 나누어떨어지지 않아도 마지막 간격만 짧아지지 않는다.
        let uneven = times(1200, true, 12);
        assert_eq!(uneven.len(), 14);
        assert!((uneven[13] - 1.2 * 13.0 / 14.0).abs() < 1e-9);
        // 한 순간뿐인 동작은 한 장이다.
        assert_eq!(
            (times(0, true, 12), times(0, false, 12)),
            (vec![0.0], vec![0.0])
        );
        assert_eq!(times(10, true, 12), [0.0]);

        // 예전에 그린 시트의 기록에는 동작이 없다.
        let mut old =
            serde_json::to_value(Recipe::from_model("p", &StylePreset::default(), None)).unwrap();
        let params = old["nodes"][0]["params"].as_object_mut().unwrap();
        params.remove("clip").unwrap();
        serde_json::from_value::<Recipe>(old).unwrap();
    }

    #[test]
    fn only_a_single_chain_is_accepted() {
        let broken: [fn(&mut Recipe); 6] = [
            |r| r.nodes.clear(),
            |r| r.schema_version = 2,
            |r| r.nodes[1].version = 9,
            |r| r.nodes[2].key = "alpha".into(),
            |r| {
                drop(
                    r.nodes[2]
                        .inputs
                        .insert("image".into(), "alpha.image".into()),
                )
            },
            |r| drop(r.nodes[0].inputs.insert("mask".into(), "$input".into())),
        ];
        for (i, change) in broken.iter().enumerate() {
            let mut r = example();
            change(&mut r);
            assert_eq!(
                r.validate().unwrap_err().code,
                ErrorCode::InvalidInput,
                "{i}"
            );
        }
        let unknown =
            r#"{"key":"a","type":"alpha_clean","version":1,"params":{"thresh":1},"inputs":{}}"#;
        assert!(serde_json::from_str::<Node>(unknown).is_err());
    }

    #[test]
    fn tc_m11_01_parts_go_behind_the_body_when_it_hides_them() {
        use Direction::*;
        let hidden = |slot, depth| {
            let part = PartLayer {
                item: "a".into(),
                slot,
                depth,
                x: 0,
                y: 0,
            };
            let turned = Direction::ALL.iter().copied().step_by(2);
            assert_eq!(part.behind(None), part.behind(Some(S)));
            turned.filter(|d| part.behind(Some(*d))).collect::<Vec<_>>()
        };
        let auto = |slot| hidden(slot, PartDepth::Auto);
        assert_eq!(auto(PartSlot::Back), [S, SE, E, W, SW]);
        assert_eq!(auto(PartSlot::RightHand), [NE, N, NW, W]);
        assert_eq!(auto(PartSlot::LeftHand), [E, NE, N, NW]);
        assert_eq!(auto(PartSlot::Clothes), []);
        assert_eq!(hidden(PartSlot::Back, PartDepth::Front), []);
        assert_eq!(hidden(PartSlot::Hair, PartDepth::Back).len(), 8);
    }

    #[test]
    fn finishing_steps_are_off_unless_chosen() {
        let preset = StylePreset {
            palette_revision_id: Some("p".into()),
            ..Default::default()
        };
        let made = Recipe::from_preset("x", &preset);
        assert!(made.nodes.iter().all(|n| match &n.op {
            Op::PaletteMap(p) => p.dither == 0,
            Op::Despeckle(_) | Op::Outline(_) | Op::Stabilize(_) => false,
            _ => true,
        }));
        // 디더링이 생기기 전에 저장한 레시피도 읽는다.
        let old = r#"{"type":"palette_map","params":{"space":"oklab","palette_revision_id":"p"}}"#;
        let op: Op = serde_json::from_str(old).unwrap();
        assert!(matches!(op, Op::PaletteMap(PaletteMap { dither: 0, .. })));
    }
}
