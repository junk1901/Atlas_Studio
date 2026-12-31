//! 화면과 주고받는 값. Rust 타입이 기준이고 TypeScript 타입은 자동으로 만든다.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    AppError, BaseKind, Category, Decision, ExportEngine, ExportUsage, ImportOutcome, JobKind,
    JobState, License, MapEditor, MapLayerKind, ModelAttach, ModelNormalize, NodeState, PortType,
    Recipe, RenderLook, RevisionOrigin, RevisionState, Rights, RightsState, Service, ServicePlan,
    Severity, SheetMeta, Skeleton, SourceOrigin, StylePreset, SupportGrade, ToolKind, TurnVerdict,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub preset_revision_id: Option<String>,
    pub export_profile_id: Option<String>,
    pub created_at: i64,
    pub archived_at: Option<i64>,
}

/// 에셋의 출처. 사용자가 입력하며 모르는 항목은 비워 둔다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SourceInfo {
    pub origin: SourceOrigin,
    pub url: Option<String>,
    pub creator: Option<String>,
    pub tool: Option<String>,
    pub tool_version: Option<String>,
}

/// 여러 파일에 함께 적용하는 가져오기 설정.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ImportOptions {
    pub project_id: String,
    pub category: Category,
    pub source: SourceInfo,
    /// 읽을 수 없는 파일도 보관한다.
    pub keep_unreadable: bool,
    /// 서비스에 올린 그림으로 만들어 받은 모델이면 그 기록. 화면은 따로 있는 명령으로 보낸다.
    #[serde(default)]
    #[ts(skip)]
    pub handoff: Option<HandoffResult>,
}

/// 웹 서비스에 올리려고 내보낸 그림. 묶음을 나중에 고쳐도 바뀌지 않는다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Handoff {
    pub id: String,
    pub set_id: String,
    pub created_at: i64,
    /// 올리는 순서다.
    pub views: Vec<ReferencePlace>,
}

/// 서비스에서 모델을 만든 사람이 적는 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HandoffResult {
    pub handoff_id: String,
    pub plan: ServicePlan,
    /// 서비스에서 고른 모델의 이름과 버전.
    pub model: Option<String>,
    /// 만든 날. `2026-12-27`처럼 적는다.
    pub made_on: String,
    /// 그날의 약관을 적은 라이선스 기록.
    pub license_id: Option<String>,
}

/// 받은 모델이 어떤 그림으로 언제 만들어졌는지.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Received {
    pub handoff: Handoff,
    pub set_name: String,
    pub plan: ServicePlan,
    pub made_on: String,
}

/// 그림과 안내 글을 넣은 새 폴더.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandoffFolder {
    pub path: String,
    pub pictures: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ImportReport {
    pub file_name: String,
    pub outcome: ImportOutcome,
    /// 새로 만든 에셋. `duplicate`이면 이미 있던 에셋이다.
    pub asset_id: Option<String>,
    pub format: String,
    pub grade: SupportGrade,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub warnings: Vec<AppError>,
    pub error: Option<AppError>,
}

impl ImportReport {
    /// 등록하지 않은 파일이면 그 이유를 오류로 돌려준다.
    pub fn error_if_rejected(self) -> crate::Result<()> {
        match (self.outcome, self.error) {
            (ImportOutcome::Rejected, Some(e)) => Err(e),
            _ => Ok(()),
        }
    }
}

/// 두 이미지의 차이.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DiffStats {
    pub changed: u64,
    pub total: u64,
    pub max_channel_diff: u8,
    /// 달라진 영역 `[x, y, 폭, 높이]`.
    pub bounds: Option<[u32; 4]>,
    /// 크기가 달라 한쪽을 늘려서 비교했다.
    pub scaled: bool,
}

/// 비교 결과와, 다른 픽셀만 표시한 그림.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Comparison {
    pub stats: DiffStats,
    /// `preview` 주소로 그림을 읽을 때 쓴다.
    pub diff_id: String,
}

/// 묶음의 한 자리에 놓을 그림.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ReferencePlace {
    /// 카메라의 방위각. 0은 앞, 90은 대상의 왼쪽, 180은 뒤, 270은 오른쪽이다.
    pub azimuth_deg: f64,
    pub revision_id: String,
}

/// 묶음에 놓인 그림 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceView {
    pub azimuth_deg: f64,
    pub revision_id: String,
    pub asset_id: String,
    /// 에셋의 이름.
    pub name: String,
    pub format: String,
    #[ts(type = "number")]
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// 묶음의 다른 그림과 키와 발 위치를 맞췄다.
    pub aligned: bool,
}

/// 같은 대상을 여러 방향에서 본 그림의 묶음.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceSet {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub created_at: i64,
    /// 방위각 순서다. 지운 그림은 빠진다.
    pub views: Vec<ReferenceView>,
    /// 서비스에 올리려고 내보낸 기록. 최신이 먼저다.
    pub handoffs: Vec<Handoff>,
    /// 그 그림으로 만들어 받은 에셋. 최신이 먼저다.
    pub made: Vec<String>,
}

/// 저장된 프리셋 리비전. `spec`은 바뀌지 않는다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PresetRevision {
    pub id: String,
    pub preset_id: String,
    pub name: String,
    pub seq: u32,
    pub spec: StylePreset,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    pub state: JobState,
    pub project_id: Option<String>,
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

/// 작업 안의 항목 하나. 가져오기라면 파일 하나다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobItem {
    pub key: String,
    pub label: String,
    pub state: NodeState,
    pub attempts: u32,
    /// 마지막 시도의 오류.
    pub error: Option<AppError>,
    pub output: Option<JobOutput>,
    /// 새로 만들지 않고 저장된 결과를 다시 썼다.
    pub reused: bool,
}

/// 성공한 항목이 만든 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum JobOutput {
    Import(ImportReport),
    Revision {
        revision_id: String,
        /// 예전 작업의 기록에는 없다.
        #[serde(default)]
        asset_id: Option<String>,
    },
    Export {
        export_id: String,
    },
    /// 이 PC에 받아 둔 모델 파일.
    Model {
        name: String,
    },
    /// 그래프 노드가 포트마다 만든 파일.
    Node {
        outputs: BTreeMap<String, PortValue>,
    },
}

/// 노드 사이를 오가는 값. 내용은 파일 저장소에 있다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PortValue {
    #[serde(rename = "type")]
    pub kind: PortType,
    pub hash: String,
}

/// 화면에 보내는 진행 상황. 놓쳐도 `Job`을 다시 조회하면 된다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct JobEvent {
    pub job_id: String,
    pub state: JobState,
    /// 끝난 항목 수. 실패한 항목도 센다. 항목이 하나면 그 안에서 끝난 몫일 수 있다(그림 96장 가운데 40장).
    pub done: u32,
    pub total: u32,
    /// 지금 하는 일. 여러 일을 차례로 하는 작업에만 있고, 일마다 `done`과 `total`을 새로 센다.
    pub step: Option<String>,
}

/// 묶음의 그림을 견준 결과. 어느 방향인지는 `findings`의 `evidence.azimuths`에 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceCheck {
    pub findings: Vec<Finding>,
    /// 그림마다의 점수. 묶음의 `views`와 순서가 같고 100이 가장 좋다.
    pub scores: Vec<u32>,
    /// Tripo에 올릴 그림의 방위각. 올리는 순서이고, 앞 그림이 없으면 비어 있다.
    pub upload: Vec<f64>,
    /// 올리지 않는 그림과 이유. 모양은 `findings`와 같다.
    pub left_out: Vec<Finding>,
}

/// 검사 결과 하나. 같은 규칙은 한 번만 나오고 `evidence`에 개수와 첫 위치가 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Finding {
    pub rule_id: String,
    pub rule_version: u32,
    pub severity: Severity,
    pub message: String,
    #[ts(type = "Record<string, unknown>")]
    pub evidence: serde_json::Value,
}

/// 소리 파일에 적힌 정보.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AudioInfo {
    pub duration_ms: u32,
    pub channels: u32,
    pub sample_rate: u32,
}

/// 폰트 파일에 적힌 정보. 만든 사람이 적은 그대로다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FontInfo {
    pub family: Option<String>,
    /// 굵기와 기울기의 이름.
    pub style: Option<String>,
    pub glyphs: u32,
    /// 들어 있는 한글 글자의 수. 모두 있으면 11,172자다.
    pub hangul: u32,
    /// 굵기를 바꿔 쓸 수 있다.
    pub variable: bool,
    /// 다른 파일에 넣어도 되는지 적은 값(OS/2 표의 fsType). 참고일 뿐이고 라이선스가 먼저다.
    pub fs_type: Option<u16>,
    pub copyright: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
}

/// 영상 파일에 적힌 정보.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VideoInfo {
    pub duration_ms: u32,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// 파일에 적힌 색의 규격. `bt709`처럼 적는다.
    pub color: Option<String>,
}

/// 빙 돌려 찍은 영상의 한 장. 방향은 첫 장이 0도이고 영상이 도는 쪽으로 커진다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TurnFrame {
    pub azimuth_deg: f64,
    pub verdict: TurnVerdict,
}

/// 빙 돌려 찍은 영상을 살펴본 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Turntable {
    pub frames: Vec<TurnFrame>,
    /// 한 바퀴를 도는 것을 찾았다. 아니면 처음부터 끝까지를 한 바퀴로 친 방향이다.
    pub loops: bool,
    /// 모든 장을 한 줄에 `columns`장씩 놓은 미리보기 그림.
    pub sheet: String,
    pub columns: u32,
    /// 미리보기에서 한 장의 크기.
    pub tile: (u32, u32),
}

/// 영상에서 꺼낼 한 장과 놓을 방향.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TurnPick {
    pub frame: u32,
    pub azimuth_deg: f64,
}

/// 3D 파일에 적힌 정보. 같은 메시를 여러 번 놓아도 한 번만 센다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelInfo {
    pub meshes: u32,
    /// 파일에 적힌 정점 수. glTF는 노멀이나 UV가 갈라지는 곳에서 정점을 나누어 다른 형식보다 많다.
    pub vertices: u32,
    pub faces: u32,
    pub triangles: u32,
    pub materials: Vec<String>,
    pub textures: u32,
    pub bones: u32,
    pub clips: Vec<Clip>,
    /// 폭, 높이, 깊이. Y축이 위다. 함께 쓰는 파일이 없어 잴 수 없으면 없다.
    pub size: Option<[f32; 3]>,
    /// 거짓이면 파일에 단위가 없어 `size`가 몇 m인지 모른다.
    pub in_meters: bool,
    /// 뼈가 있을 때만 있다.
    #[serde(default)]
    pub skeleton: Option<Skeleton>,
    /// 메시마다 정점 수와 면이 잇는 정점 번호의 해시. 같은 모델끼리만 표정과 뼈 가중치를 그대로 옮겨 쓸 수 있다.
    /// 형식이 다르면 정점을 세는 법이 달라 같은 모델도 다르다. 예전에 읽은 파일에는 없다.
    #[serde(default)]
    pub topology: Option<String>,
}

/// 3D 파일에 든 애니메이션 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Clip {
    pub name: String,
    pub duration_ms: u32,
}

/// 그릴 동작. `clip`은 `ModelInfo::clips`의 차례다. `looped`는 `RenderClip`에 적은 뜻과 같다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClipChoice {
    pub clip: u32,
    pub looped: bool,
}

/// 모델을 그리는 방법. `clip`이 없으면 멈춘 기본 자세를 그린다. `fit`이 있으면 먼저 모델을 그렇게 맞춘다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RenderChoice {
    pub clip: Option<ClipChoice>,
    pub fit: Option<ModelNormalize>,
    pub look: RenderLook,
}

/// 모델에 이어서 할 일. 적힌 차례대로 하고, 없는 것은 건너뛴다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CharacterPlan {
    /// GLB가 아니거나 뺄 물체가 있으면 먼저 이렇게 맞춘다.
    pub fit: Option<ModelNormalize>,
    pub items: Vec<ModelAttach>,
    pub motions: Vec<MotionChoice>,
    /// 그리기 전에 멈추고 사람이 모델을 본다.
    #[serde(default)]
    pub look: bool,
    /// 면을 몇 분의 1로 줄일지.
    pub part: Option<u32>,
    /// 색과 굴곡을 구울 텍스처의 가로세로. 있으면 UV를 펼치고 굽는다.
    pub texture: Option<u32>,
    /// 있으면 마지막에 규격의 방향마다 그린다.
    pub draw: Option<DrawChoice>,
}

/// `motion_id`에 든 `clip`번째 동작.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MotionChoice {
    pub motion_id: String,
    pub clip: u32,
}

/// 입힌 동작마다 시트를 하나씩 그린다. 입힌 것이 없으면 모델에 든 `clip`번째 동작이나 멈춘 자세를 그린다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DrawChoice {
    pub clip: Option<u32>,
    pub looped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Revision {
    pub id: String,
    pub asset_id: String,
    pub seq: u32,
    pub parent_id: Option<String>,
    pub origin: RevisionOrigin,
    pub state: RevisionState,
    pub recipe: Option<Recipe>,
    pub file_name: String,
    pub hash: String,
    pub format: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 프레임으로 펼칠 수 있는 움직이는 그림인가.
    pub animated: bool,
    /// FFmpeg로 읽은 소리만 있다.
    pub audio: Option<AudioInfo>,
    /// FFmpeg로 읽은 영상만 있다.
    pub video: Option<VideoInfo>,
    /// 읽을 수 있는 3D 파일만 있다.
    pub model: Option<ModelInfo>,
    /// 읽을 수 있는 폰트만 있다.
    pub font: Option<FontInfo>,
    pub created_at: i64,
}

/// 승인·반려 요청. 오류가 있는 결과를 승인하려면 규칙 이름과 사유가 모두 필요하다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecisionRequest {
    pub revision_id: String,
    /// 원본을 승인할 때 어느 프로젝트의 규격으로 검사할지 정한다.
    pub project_id: String,
    pub decision: Decision,
    pub note: String,
    pub waived_rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ExportItemRequest {
    pub revision_id: String,
    /// 내보낼 폴더 기준 경로. 비우면 분류와 에셋 이름으로 정한다.
    pub path: Option<String>,
}

/// 내보내는 화면에서 고른 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ExportChoice {
    pub usage: ExportUsage,
    pub engine: ExportEngine,
    pub maps: MapEditor,
    /// 화면용 그림을 몇 배까지 키운 것도 함께 내보낼지. 1이면 원래 크기만이다.
    pub ui_scale: u32,
    pub items: Vec<ExportItemRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ExportRequest {
    pub project_id: String,
    pub target_dir: String,
    pub usage: ExportUsage,
    /// 내보낸 것을 쓸 곳.
    #[serde(default)]
    pub engine: ExportEngine,
    #[serde(default)]
    pub maps: MapEditor,
    #[serde(default)]
    pub ui_scale: u32,
    /// 비우면 프로젝트의 승인된 그림, OGG, GLB, 폰트를 모두 내보낸다.
    pub items: Vec<ExportItemRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExportPlanItem {
    pub revision_id: String,
    pub asset_id: String,
    pub asset_name: String,
    pub path: String,
    /// 시트라면 함께 쓰는 Aseprite 형식의 프레임 정보.
    pub sheet_path: Option<String>,
    /// 모델이면 엔진에 따로 넣는 텍스처의 경로.
    pub map_paths: Vec<String>,
    /// 타일셋이면 타일 하나의 크기.
    pub tile: Option<(u32, u32)>,
    /// 화면용 그림이면 함께 나가는 가장 큰 배율. 고른 것보다 작으면 더 키우면 흐려지는 그림이다.
    pub ui_scale: Option<u32>,
    /// 키운 그림의 경로. 두 배부터 차례대로다.
    pub scale_paths: Vec<String>,
    /// 그림을 게임 엔진이나 맵 편집기에서 바로 쓰게 하는 파일의 경로. Godot이면 장면, Unity면 설정과 프리팹이다.
    pub engine_paths: Vec<String>,
    /// 같은 까닭의 파일이지만, 이미 있고 사람이 그 안에서 맵이나 충돌을 만들었을 수 있어 그대로 두는 것.
    pub kept_paths: Vec<String>,
    /// 반복해 쓰게 만든 소리.
    pub looped: bool,
    pub rights: Rights,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExportPlan {
    /// 사용자가 확인한 내용의 해시. 실행할 때 달라졌으면 다시 확인받는다.
    pub plan_hash: String,
    pub items: Vec<ExportPlanItem>,
    /// 이미 있어서 바뀌는 파일.
    pub conflicts: Vec<String>,
    /// 권리 문제로 이 용도로는 내보낼 수 없다.
    pub blocked: bool,
}

/// 맵이나 타일셋 파일에 든 것.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapInfo {
    /// 만든 프로그램의 이름.
    pub program: String,
    pub version: Option<String>,
    /// 맵의 크기(칸). 끝없는 맵이거나 레벨마다 다르면 없다.
    pub size: Option<(u32, u32)>,
    /// 한 칸의 크기(픽셀).
    pub tile: Option<(u32, u32)>,
    pub levels: Vec<String>,
    pub layers: Vec<MapLayer>,
    pub tilesets: Vec<MapTileset>,
    /// 만든 사람이 붙인 속성의 이름.
    pub properties: Vec<String>,
    /// 이 앱이 모르는 항목. 원본에는 그대로 남아 있다.
    pub unknown: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapLayer {
    pub name: String,
    pub kind: MapLayerKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapTileset {
    pub name: String,
    /// 가리키는 타일셋이나 그림 파일. 적힌 그대로다.
    pub file: Option<String>,
    pub tile: Option<(u32, u32)>,
    pub count: Option<u32>,
}

/// 목록 조건. 비운 항목은 거르지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AssetFilter {
    pub project_id: Option<String>,
    pub category: Option<Category>,
    pub rights: Option<RightsState>,
    /// 최신 리비전의 상태.
    pub state: Option<RevisionState>,
    /// 이름이나 태그에 들어 있는 글자. 빈칸으로 나눈 낱말이 모두 있어야 한다.
    pub text: Option<String>,
    /// 지운 에셋만 본다. 아니면 지우지 않은 것만 본다.
    #[serde(default)]
    pub deleted: bool,
    /// 최신 리비전 대신 쓰기로 한 리비전을 본다. 쓰기로 한 것이 없는 에셋은 빠진다.
    #[serde(default)]
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetRow {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub rights: RightsState,
    pub created_at: i64,
    pub revision_count: u32,
    /// 변환을 시작할 리비전. 원본이거나, 프레임으로 나눈 시트다.
    pub base_id: String,
    /// 최신 리비전.
    pub revision_id: String,
    pub state: RevisionState,
    pub format: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// 가나다순.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetPage {
    pub rows: Vec<AssetRow>,
    /// 조건에 맞는 전체 개수. 첫 쪽에서만 센다.
    pub total: Option<u32>,
    /// 다음 쪽을 읽을 때 넘길 값. 마지막 쪽이면 없다.
    pub next: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssetDetail {
    pub row: AssetRow,
    pub project_id: String,
    /// 지운 에셋도 되살리거나, 이것으로 만든 그림의 출처를 고치러 열 수 있다.
    pub deleted: bool,
    pub source: SourceInfo,
    pub original_path: Option<String>,
    /// 원본과 함께 보관한 파일의 상대 경로.
    pub files: Vec<String>,
    /// 원본이 가리키지만 가져올 때 없었던 파일.
    pub missing_files: Vec<String>,
    pub licenses: Vec<License>,
    /// 권리를 확인하는 데 빠진 항목.
    pub missing: Vec<String>,
    /// 최신이 먼저다.
    pub revisions: Vec<Revision>,
    /// 이 앱에서 유료 서비스로 만들었을 때만 있다.
    pub generated: Option<Generated>,
    /// 서비스에 올린 그림으로 만들어 받았을 때만 있다.
    pub received: Option<Received>,
    /// 기본 모델로 등록했을 때만 있다.
    pub base: Option<BaseKind>,
    /// 다른 프로젝트에서 가져왔을 때만 있다.
    pub shared: Option<SharedFrom>,
}

/// 다른 프로젝트의 어느 에셋에서 가져왔는지. 둘 다 지금 이름이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SharedFrom {
    pub asset_id: String,
    pub project: String,
    pub asset: String,
}

/// 다른 모델의 출발점으로 쓰려고 등록한 모델.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BaseMesh {
    pub asset_id: String,
    pub name: String,
    pub kind: BaseKind,
    pub rights: RightsState,
    /// 가장 새 결과.
    pub latest: Revision,
    /// 쓰기로 한 GLB. 이것으로 만든 모델은 나중에 다른 결과를 골라도 이 리비전을 계속 가리킨다.
    pub ready: Option<Revision>,
}

/// 다른 모델에 입힐 수 있는 동작이 든 에셋.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Motion {
    pub asset_id: String,
    pub revision_id: String,
    pub name: String,
    pub clips: Vec<Clip>,
}

/// 사용자가 고른 파일. 경로 대신 토큰을 넘겨 화면이 임의 경로를 만들지 못하게 한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Picked {
    pub token: String,
    /// 화면에 보여 줄 이름. 폴더는 전체 경로다.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PreviewInfo {
    /// `preview` 주소로 그림을 읽을 때 쓴다.
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub findings: Vec<Finding>,
}

/// 겹칠 수 없는 파츠와 그 까닭.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PartProblem {
    /// 몇 번째(0부터) 파츠인지.
    pub layer: u32,
    pub message: String,
    /// 몸에는 있는데 파츠에 없는 구간의 이름.
    pub missing: Vec<String>,
}

/// 파츠를 겹친 모습. 맞지 않는 파츠는 빼고 그린다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PartsPreview {
    pub image: PreviewInfo,
    pub sheet: Option<SheetMeta>,
    pub problems: Vec<PartProblem>,
    /// 몸과 파츠의 리비전마다 그 에셋의 이름.
    pub names: BTreeMap<String, String>,
}

/// 이펙트로 정하기 전에 화면이 알아야 할 것.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EffectLook {
    /// 바탕이 되는 리비전. 다시 정할 때는 앞에서 정한 것의 바탕이다.
    pub revision_id: String,
    pub sheet: SheetMeta,
    /// 색에 투명도를 미리 곱해 둔 그림이라면 되돌린 것. 있으면 어느 쪽이 맞는지 사람에게 묻는다.
    pub fixed: Option<PreviewInfo>,
    /// 검은 바탕에 그린 그림이라 빛나게 겹쳐야 한다.
    pub on_black: bool,
}

/// 외부 프로그램으로 고치고 있는 에셋.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ExternalEdit {
    /// 고치는 사본이 든 폴더.
    pub folder: String,
    /// 바탕이 되는 리비전.
    pub revision_id: String,
    /// 저장했지만 아직 가져오지 않은 내용이 있다.
    pub changed: bool,
    /// 폴더 안에 없어 함께 보관하지 못하는 파일.
    pub missing: Vec<String>,
}

/// 이름을 붙여 저장한 작업 순서. 어느 프로젝트에서나 쓰므로 규격은 할 때 정한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Order {
    pub id: String,
    pub name: String,
    pub recipe: Recipe,
    #[ts(type = "number")]
    pub updated_at: i64,
}

/// 파일에서 가져온 것. 똑같은 것이 이미 있으면 그것이다.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Unpacked {
    pub orders: Vec<Order>,
    pub presets: Vec<PresetRevision>,
    /// 새로 등록한 팔레트의 수.
    pub palettes: u32,
}

/// 단계마다 거기까지 한 그림. 하다가 안 되면 그 앞까지의 그림과 까닭이 있다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OrderPreview {
    pub steps: Vec<PreviewInfo>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LibraryInfo {
    /// 열려 있는 라이브러리. 없으면 아직 열지 않은 것이다.
    pub root: Option<String>,
    pub default_root: String,
    /// 시작할 때 라이브러리를 열지 못한 이유.
    pub problem: Option<AppError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProjectChange {
    Name(String),
    Archived(bool),
    /// 프리셋 리비전. `null`이면 해제한다.
    Preset(Option<String>),
}

/// 작업에 쓸 자원의 상한. 비우면 이 PC에 맞춘 값을 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ResourceLimits {
    pub threads: Option<u32>,
    pub memory_gb: Option<u32>,
}

/// 모델이 잘 구부러지는지 볼 자세. `turns`는 돌릴 노드와, 부모에 대한 회전(x, y, z, w)이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Stance {
    pub name: String,
    pub turns: Vec<(u32, [f64; 4])>,
}

/// 외부 프로그램을 찾은 결과. `problem`이 없으면 쓸 수 있다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolInfo {
    pub kind: ToolKind,
    pub path: Option<String>,
    pub version: Option<String>,
    pub problem: Option<AppError>,
}

/// 유료 서비스에 보낼 요청. 승인할 때 본 것과 같은 내용만 보낸다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct GenerateRequest {
    pub service: Service,
    /// 서비스가 정한 그림체나 모델의 이름.
    pub style: String,
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub transparent: bool,
    pub seed: Option<u32>,
}

/// 무료로 확인한 비용. 100만분의 1달러 단위다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GeneratePrice {
    #[ts(type = "number")]
    pub micros: u64,
    /// 계정에 남은 돈. 알려 주지 않는 서비스도 있다.
    #[ts(type = "number | null")]
    pub balance: Option<u64>,
    /// 돈 대신 쓰는 무료나 구독 횟수가 얼마나 남았는지. 없는 서비스도 있다.
    pub free_left: Option<u32>,
    /// 서비스가 알려 준 금액이 아니라 가격표로 어림한 것이다. 실제 금액은 만든 뒤에야 안다.
    pub guessed: bool,
}

/// 에셋을 만들 때 보낸 유료 요청. 금액은 100만분의 1달러 단위다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Generated {
    pub request: GenerateRequest,
    pub model: String,
    #[ts(type = "number")]
    pub approved_micros: u64,
    /// 실제로 나간 금액. 서비스가 알려 주지 않으면 없다.
    #[ts(type = "number | null")]
    pub spent_micros: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ServiceInfo {
    pub service: Service,
    pub has_key: bool,
}

/// 승인하면 인터넷에서 받는 파일.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelFile {
    pub name: String,
    pub source: String,
    pub license: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
    /// 이 PC에 있다.
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SettingsView {
    /// 앱의 버전.
    pub version: String,
    pub limits: ResourceLimits,
    /// 비웠을 때 쓰는 값.
    pub usual: ResourceLimits,
    pub max: ResourceLimits,
    pub tools: Vec<ToolInfo>,
    /// 배경 제거에 필요한 파일.
    pub background: Vec<ModelFile>,
    /// 깊이를 뽑는 데 필요한 파일.
    pub depth: Vec<ModelFile>,
    /// 지금 라이브러리를 마지막으로 백업한 곳.
    pub backup: Option<LastBackup>,
}

/// 백업하거나 되살리는 동안 옮긴 양(바이트).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CopyProgress {
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number")]
    pub total: u64,
}

/// 백업한 때 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BackupPoint {
    pub id: String,
    #[ts(type = "number")]
    pub at: i64,
    pub projects: Vec<String>,
    /// 지운 것은 세지 않는다.
    pub assets: u32,
    #[ts(type = "number")]
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BackupList {
    pub folder: String,
    /// 최신이 먼저다.
    pub points: Vec<BackupPoint>,
    /// 따로 고르지 않으면 되살릴 곳.
    pub to: String,
}

/// 백업하거나 되살린 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CopyReport {
    pub folder: String,
    pub files: u32,
    #[ts(type = "number")]
    pub size: u64,
    /// 이번에 새로 복사한 양.
    #[ts(type = "number")]
    pub copied: u64,
    /// 파일이 없거나 내용이 깨져 복사하지 못한 에셋의 이름.
    pub damaged: Vec<String>,
    /// 외부 프로그램으로 고치는 중이라 고친 내용이 들어가지 않은 에셋의 이름.
    pub editing: Vec<String>,
}

/// 되살린 결과. 사용자가 보고 나서 연다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Restored {
    pub report: CopyReport,
    pub library: Picked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LastBackup {
    pub folder: String,
    #[ts(type = "number")]
    pub at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pile {
    pub files: u32,
    #[ts(type = "number")]
    pub size: u64,
}

/// 정리해도 되는 파일. 승인하기 전에는 아무것도 지우지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Cleanup {
    /// 본 것과 지우는 것이 같은지 확인하는 값.
    pub token: String,
    /// 쓰다 남았거나 다시 만들 수 있는 파일.
    pub spare: Pile,
    /// 지운 에셋과 지운 결과의 파일. 정리하면 되살릴 수 없다.
    pub deleted: Pile,
    /// 그 에셋의 이름.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Cleaned {
    pub pile: Pile,
    /// 휴지통으로 보내지 못해 파일을 모아 둔 폴더.
    pub folder: Option<String>,
}
