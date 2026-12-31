# 아키텍처

- 기준일: 2026-12-25 · 상태: 승인됨(2026-12-25), 1단계 구현 중
- 확정 사항: Rust, Tauri 2, Windows, 로컬 우선. 이 문서는 그 안의 구조를 정한다.
- 관련 문서: [기술 스택](technology-stack.md) · [데이터 모델](data-model.md) · [기능 명세](feature-specification.md) · [ADR 목록](adr/README.md)

## 1. 한눈에 보기

```mermaid
flowchart TB
  subgraph UI[WebView2 — React]
    LIB[라이브러리] --- CMP[비교·픽셀 화면] --- V3D[3D 미리보기] --- JOBUI[작업 현황]
  end
  subgraph APP[desktop — Tauri 2]
    CMD[명령·채널] --- PROTO[thumb 프로토콜] --- CAP[권한]
  end
  subgraph CORE[Rust 코어]
    WF[workflow: 작업·그래프·리비전·export]
    PROC[processing: 픽셀·시트·메시·일관성]
    STO[storage: SQLite·blob]
    DOM[core: 타입·규칙]
  end
  subgraph EXT[별도 프로세스·네트워크]
    BL[Blender] --- FF[FFmpeg] --- AS[Aseprite] --- API[Tripo·Meshy]
  end
  UI --> APP --> WF
  WF --> PROC
  WF --> STO
  WF --> AD[adapters]
  AD --> EXT
  AD --> ORT[ONNX Runtime DLL]
  PROC --> DOM
  STO --> DOM
  AD --> DOM
```

- 단일 실행 파일의 **모듈형 모놀리스**다. 서버, 메시지 큐, 마이크로서비스는 없다.
- 무거운 일(픽셀 처리, DB)은 Rust 안에서, 이미 잘하는 도구가 있는 일(3D 편집, 영상)은 별도 프로세스에서 한다.
- UI는 결과를 보여 주고 요청할 뿐이다. 파일 경로, 셸 명령, DB에 직접 닿지 않는다.

## 2. 크레이트와 폴더

```text
Asset_Studio/
├─ Cargo.toml  rust-toolchain.toml  deny.toml
├─ crates/
│  ├─ core/         타입, ID, 오류, 규칙, 프리셋 (I/O 없음)
│  ├─ storage/      SQLite, 마이그레이션, blob, 저널
│  ├─ processing/   이미지·픽셀·시트·메시 계산 (DB·프로세스 없음)
│  ├─ workflow/     서비스, 작업 실행기, 그래프, export
│  └─ adapters/     외부 도구, ONNX, 유료 API, 키 저장 (2단계에 추가)
├─ apps/desktop/
│  ├─ src/          React
│  └─ src-tauri/    명령, 권한, 프로토콜
├─ scripts/         check.ps1, blender/*.py
├─ tests/fixtures/  직접 만든 테스트 파일과 출처 기록
└─ docs/
```

의존 방향은 `desktop → workflow → {processing, storage, adapters} → core` 한 방향이다. `processing`이 DB를 모르게 해서 단독 테스트와 벤치마크를 쉽게 한다. 크레이트를 더 쪼개는 일은 빌드 시간이나 경계 문제가 실제로 생겼을 때 한다.

## 3. 프로세스와 스레드

| 종류 | 담당 | 상한(초깃값) |
|---|---|---|
| Tauri 주 스레드 | 창 | 여기서 계산 금지 |
| Tauri의 비동기 스레드 | IPC 명령, 썸네일 | 기본값. 1단계는 tokio를 직접 쓰지 않는다 |
| 작업 스레드 | 작업을 차례로 하나씩 맡아 항목과 노드를 나눠 준다 | 1 |
| 항목 스레드 | 항목과 노드를 동시에 실행. 결과는 목록 순서대로 등록 | 물리 코어 수 − 1 = 7 |
| Rayon 풀 | 그림 하나를 나눠 계산 | 물리 코어 수 − 1 = 7 |
| DB | 잠금으로 보호하는 연결 | 1. 목록이 쓰기를 기다리는 것이 측정되면 읽기 연결을 나눈다 |
| Blender·FFmpeg | 자식 프로세스 + Job Object | 각 1 |
| ONNX | 세션 1개, 내부 스레드 제한 | GPU 1 |
| 외부 서비스 호출 | 네트워크 | 2 |

메모리 예산은 8GB다. 항목과 노드는 실행 전에 예상 사용량(이미지는 `파일 크기 + 폭×높이×4×4`)을 신고하고, 스레드·메모리·GPU·네트워크가 모두 남을 때만 시작한다. 순서대로 시작하므로 큰 일이 작은 일에 밀리지 않는다. 예산보다 큰 일은 다른 일이 모두 끝난 뒤 혼자 실행한다. 구현은 `workflow::scheduler`다.

상한은 개발 PC(32GB, 8코어)를 기준으로 정했다. T2-02에서 2048px 100장을 동시에 처리하며 재 보니 최대 약 300MB여서 그대로 둔다. 코어 수와 메모리는 설정 화면에서 바꿀 수 있고, 앱을 다시 켜면 적용된다(`workflow::settings`). 창을 띄운 화면의 썸네일과 미리보기는 이 예산에 넣지 않는다.

## 4. IPC

### 4.1 규칙

- 명령은 얇은 껍데기다. 입력을 타입으로 받아 `workflow` 서비스를 부르고 DTO를 돌려준다.
- Rust 타입에서 `ts-rs`로 TypeScript 타입을 만든다. 생성 결과가 커밋된 파일과 다르면 점검이 실패한다.
- 이미지 바이트는 JSON으로 보내지 않는다. `thumb://`와 `preview://` 주소로 읽고, 화면이 그린 그림은 명령의 본문에 바이트 그대로 싣는다.
- 진행률은 `Channel`로 보내며 작업당 초당 최대 10회다. 상태가 바뀌는 이벤트는 줄이지 않는다.
- 화면이 새로 열리면 이벤트에 의존하지 않고 DB 상태를 다시 조회한다.

### 4.2 1단계 명령

인자와 반환 타입은 [ipc.ts](../apps/desktop/src/ipc.ts)에 있다. 등록한 명령과 이 파일이 어긋나면 테스트가 실패한다.

| 묶음 | 명령 |
|---|---|
| 라이브러리 | `library_status`, `library_pick`, `library_open`, `library_create` |
| 백업과 정리 | `backup_pick`, `backup_save`, `backup_list`, `backup_restore`(진행은 Channel), `backup_cancel`, `cleanup_plan`, `cleanup_run`(본 것과 같을 때만) |
| 프로젝트 | `project_list`, `project_create`, `project_update` |
| 가져오기 | `pick_files`, `import_start` |
| 에셋 | `asset_list`(필터, 커서), `asset_get`, `asset_rename`, `asset_category`, `asset_share`(다른 프로젝트에서 쓰기로 한 것을 새 에셋으로 가져옴) |
| 권리 | `source_set`, `license_list`, `license_add`, `license_attach`, `license_detach`, `rights_get` |
| 변환 | `preset_list`, `preset_save`, `pipeline_recipe`, `pipeline_preview`(DB에 남기지 않음), `pipeline_run`, `sheet_info`, `sheet_pack`, `sheet_split`, `sheet_unfold`, `layers_preview`(DB에 남기지 않음), `layers_make`, `effect_look`(DB에 남기지 않음), `sheet_effect` |
| 외부 편집 | `edit_start`, `edit_state`(화면이 2초마다 물음), `edit_take`(저장한 것을 새 리비전으로), `edit_end` |
| 작업 순서 | `order_list`, `order_save`, `order_delete`, `order_preview`(단계마다 거기까지 한 그림. DB에 남기지 않음) |
| 파일로 주고받기 | `exchange_send`(순서와 규격을 고른 자리에 저장), `exchange_receive`(고른 파일을 읽어 등록) |
| 검토 | `revision_findings`, `revision_compare`(차이 수와 차이 그림), `revision_decide` |
| 작업 | `job_list`, `job_items`, `job_cancel`, `job_retry`, `job_decide`(멈춘 작업에서 뺄 것을 정하고 이어서 함), `job_picture`(멈춘 곳까지 한 그림. DB에 남기지 않음), `job_subscribe`(진행 채널) |
| 내보내기 | `export_pick`, `export_plan`, `export_run`(계획 해시, 덮어쓰기 확인) |

파일 선택은 Rust에서 대화상자를 열고, 받은 경로를 토큰과 함께 메모리에 보관한다. 화면은 토큰만 넘기므로 임의 경로를 만들 수 없다. 끌어다 놓기는 Tauri의 창 이벤트로 Rust가 직접 받아 토큰을 알려 준다. 명령줄의 `--library <폴더>`로 다른 라이브러리를 열 수 있다.

### 4.3 오류 형식

```rust
pub struct AppError {
    pub code: ErrorCode,          // SIGNATURE_MISMATCH, LIBRARY_LOCKED, ...
    pub message: String,          // 한국어 문구
    pub detail: Option<String>,   // 로그용 추가 정보, 비밀값 제거됨
    pub retriable: bool,
    pub actions: Vec<UserAction>, // Retry, LocateTool, OpenLog, ReviewRights, ...
}
```

### 4.4 미리보기 프로토콜

`register_asynchronous_uri_scheme_protocol`로 `thumb`, `preview`, `sound`, `model`을 등록한다. `model` 경로는 `/<리비전 ID>/<함께 쓰는 파일의 이름>`이고 그 리비전과 함께 보관한 파일만 준다. `thumb` 경로는 `/<리비전 ID>/<128, 256, 512, full>`이고 `preview` 경로는 `/<미리보기 ID>`다. DB에 있는 리비전이나 메모리에 있는 미리보기인지 확인하고, 아니면 404를 돌려준다. 3D 모델의 작은 그림은 화면이 처음 볼 때 그려 `model_drawn`으로 맡기며, 아직 없으면 204를 돌려준다. Windows에서는 주소가 `http://thumb.localhost/...` 형태가 되므로 CSP의 `img-src`에 그 주소만 추가한다. 화면 코드가 내용을 읽어야 하는 `model`과 `sound`(파형)만 `connect-src`에도 넣는다. 픽셀 화면은 `image-rendering: pixelated`와 정수 배율을 쓴다.

## 5. 보안 경계

| 경계 | 위협 | 대응 |
|---|---|---|
| 웹 화면 → Rust | 임의 명령·경로 | capability 최소화(이벤트 수신만. 대화상자도 Rust가 연다), shell·fs 플러그인 미설치, CSP `default-src 'self'`, 원격 페이지 로드 금지 |
| 가져온 파일 → 디코더 | 폭탄 이미지, 디코더 결함 | 헤더에서 픽셀 수 확인, `image::Limits`, panic 격리, 크기 상한 |
| ZIP | 경로 탈출, 폭탄 | 정규화한 상대 경로만 허용, 링크 거부, 전체·개별 크기와 압축비 상한 |
| 받은 순서·규격 파일 | 큰 파일, 잘못된 값, 경로가 든 이름 | 8MB까지, 형식 표시와 판 확인, 모르는 처리 거부, 저장할 때와 같은 검사, 파일 이름 정리, 모두 통과해야 한 트랜잭션으로 등록 |
| SVG·glTF·TMX | 외부 참조 | 네트워크·절대 경로·UNC 거부, 묶음 폴더 밖 참조 거부 |
| 외부 도구 | 인자 주입, 무한 실행 | 인자 배열, 고정 스크립트, 전용 작업 폴더, 시간 제한, Job Object |
| BLEND 파일 | 내장 Python 실행 | `--factory-startup --disable-autoexec`로만 연다 |
| 유료 API | 무단 전송·과금 | 건별 승인, 전송 파일 목록 표시, 키는 자격 증명 저장소 |
| export 경로 | 탈출, 덮어쓰기 | 정규화 후 대상 폴더 안인지 확인, 예약 이름 거부, 충돌 확인 |

한도: 이미지 한 변 32,768px·총 2억 6,800만 픽셀, 파일 4GB, ZIP 엔트리 10,000개·총 해제 8GB·압축비 200배. 코드에 정해 둔 값이고 설정에서 바꾸지 않는다.

## 6. 작업과 워크플로 엔진

### 6.1 상태

```mermaid
stateDiagram-v2
  [*] --> pending
  pending --> running: 입력 준비, 자원 확보
  pending --> skipped: 선행 노드 실패
  pending --> cancelled: 사용자 취소
  pending --> succeeded: 저장된 결과 재사용
  running --> succeeded
  running --> failed
  running --> cancelled
  running --> awaiting_review: 승인 필요 노드
  awaiting_review --> succeeded: 승인
  awaiting_review --> skipped: 사람이 뺌
  failed --> pending: 재시도(새 시도 기록)
```

- `failed` 노드의 모든 후속은 `skipped`다. 독립 가지는 기본적으로 계속 실행한다. `stop_on_first_failure` 설정으로 바꿀 수 있다.
- 작업 순서의 "멈추고 확인하기"와 3D의 "그리기 전에 멈추고 모델 보기"는 `awaiting_review`로 기다린다. 앱을 다시 켜도 그대로다. `job_decide`가 작업 하나를 한 번에 정한다. 뺀 것과 그 후속은 `skipped`가 되고, 모두 빼면 작업은 `cancelled`다. 앞에서 실패한 것이 있어도 나머지는 기다렸다가 이어서 한다.
- 비결정적 노드(AI 생성)는 사용자가 "이전 결과 사용"이나 "새로 생성"을 고르기 전에는 실행하지 않는다. 노드와 그 후속은 `pending`으로 남고 작업은 `awaiting_review`가 된다. 상관없는 가지는 끝까지 간다. 선택은 한 번의 실행에만 쓰므로 재시도할 때 다시 묻는다.
- 비결정적 노드가 결과를 낸 뒤에는 그사이 취소해도 저장한다. 이미 비용을 냈을 수 있다.
- 다른 프로그램이 파일을 쓰고 있으면(`FILE_BUSY`) 0.1초, 0.3초, 0.9초 뒤에 자동으로 다시 해 본다. 시도는 모두 기록한다. 비결정적 노드는 자동으로 다시 하지 않는다.
- 결과 파일과 `succeeded` 상태는 한 트랜잭션에서 기록한다. 재시도로 산출물이 두 번 등록되지 않는다.
- 취소는 `studio_core::Cancel`이다. 네이티브 계산은 타일이나 프레임 단위로 확인하고, 외부 도구는 정상 종료 요청 → 5초 → Job Object 종료 순서다.

### 6.2 캐시 키

```text
BLAKE3( "node-cache/1"
      ‖ node_type ‖ node_version
      ‖ 정규화한 params JSON (키 정렬, 기본값 채움)
      ‖ 포트 이름별 입력 blob 해시 목록
      ‖ preset_revision_id (노드가 프리셋을 쓸 때만)
      ‖ tool_kind ‖ tool_version (외부 도구일 때만)
      ‖ model_hash (ONNX일 때만) )
```

각 항목은 길이를 앞에 붙여 이어 붙인다. 프리셋, 도구, 모델은 값이 있는지도 함께 넣어 없는 것과 빈 값을 구분한다. 노드 이름은 결과와 상관없어 넣지 않는다. 다시 쓴 결과는 `node_run.reused_from`에 원래 실행을 남긴다. 비결정적 노드(유료 생성)는 이 키로 자동 재사용하지 않는다. 같은 요청의 이전 결과가 있으면 "이전 결과 사용"과 "새로 생성(비용 발생)"을 사용자에게 묻는다.

그래프가 아닌 작업도 같은 칸을 쓴다(T4-04). 3D의 "여러 일을 한 번에 하기"와 멈추는 순서의 앞부분은 `BLAKE3("step-cache/1 {앱 버전} {할 일 JSON}")`이 같으면 앞의 결과와 승인을 다시 쓴다. 할 일에는 입력 리비전과 모델을 바꾸는 앞 단계가 모두 들어가고, Blender를 쓰는 단계에는 실행 파일과 `run.py`의 크기와 바뀐 때도 들어간다. 그래서 뒤의 단계만 고치면 거기부터 한다. 결과를 지웠거나 파일이 없으면 다시 만들고, 검사는 늘 다시 한다.

### 6.3 노드 타입

포트 타입은 `Image`, `ImageSeq`, `Mask`, `Palette`, `RefSet`, `GeometryMap`, `Video`, `Model`, `TextureSet`, `Sheet`, `Audio`, `Report`다. 암묵 변환은 하지 않는다.

`workflow::graph`가 실행 전에 노드 종류와 버전, 파라미터, 포트 타입, 필수 입력, 순환을 검사한다. 지금 실행할 수 있는 노드는 레시피의 `alpha_clean`, `pixel_snap`, `crop_trim`, `pixel_resize`, `pad`, `palette_map`이다. 그래프는 `JobSpec::Graph`로 앱의 작업 목록에서 실행된다.

화면에서 만드는 작업 순서(T4-01)는 그래프가 아니라 갈래가 없는 레시피다. 이름을 붙여 `workflow` 표에 저장하고, 그림에 할 때 프로젝트의 규격을 붙여 `JobSpec::Pipeline`으로 실행한다. `background_cut`은 테두리에서 이어진 한 가지 색을 지운다. 배경이 복잡하면 `pipeline::run_order`가 받아 둔 AI 모델로 먼저 지워 따로 리비전을 남기고, 그 결과에서 순서를 실행한다. `review` 단계가 있으면 그림마다 앞부분과 나머지로 나눠 그 사이에서 기다린다. 노드는 둘이지만 작업의 개수와 항목은 그림 하나로 센다. 이 단계는 순서에만 있고, 그래프에 넣으면 실행 전에 거절한다.

| 분류 | 노드 |
|---|---|
| 입력 | `source`, `video_frames` |
| 이미지 | `alpha_clean`, `crop_trim`, `reference_align`, `background_remove`, `background_cut`, `pixel_snap`, `pixel_resize`, `palette_map`, `pixel_cleanup` |
| 레퍼런스 | `silhouette`, `depth_estimate`, `normal_from_depth`, `turntable_select`, `consistency_check`, `reference_select` |
| 3D | `model_generate`(유료), `mesh_validate`, `mesh_normalize`, `mesh_simplify`, `retopo`, `uv_unwrap`, `bake`, `texture_generate`(유료), `rig_apply`, `attach`, `render_views` |
| 출력 | `sheet_pack`, `validate`, `review`, `export` |

### 6.4 파이프라인 템플릿

| 템플릿 | 노드 순서 | 단계 |
|---|---|---|
| P01 원화→도트 | source → background_remove? → alpha_clean → crop_trim → pixel_resize → palette_map → validate → review → export | 1–2 |
| P02 외부 도트 통합 | source → 프레임 분할 → pixel_snap? → palette_map → sheet_pack → validate → review → export | 2 |
| P03 / F 3D→2D | source(model) → mesh_validate → mesh_normalize → render_views → pixel_resize(mode) → palette_map → pixel_cleanup → sheet_pack → validate → review → export | 3A |
| A 단일 이미지→3D | source → background_remove → reference_align → review → model_generate → mesh_validate → mesh_simplify → review | 3B |
| B 다중 이미지→3D | source×n → reference_align → consistency_check → reference_select → review → model_generate → mesh_validate → review | 3B |
| C 지오메트리 참조 | source×n(클레이) → reference_align → depth_estimate → normal_from_depth → consistency_check → reference_select → review → model_generate → mesh_validate → retopo → uv_unwrap → texture_generate 또는 bake → rig_apply → review | 3C |
| D 턴테이블→3D | video_frames → turntable_select → background_remove → reference_align → consistency_check → reference_select → review → model_generate → mesh_validate → review | 3B |
| E 베이스 메시 제작 | source(base) → 매개변수 적용 → 외부 편집 → mesh_validate → attach → uv_unwrap → bake 또는 texture_generate → rig_apply → review | 3C |
| P04 파츠 조합 | 몸 + 파츠 n개 → sheet_layers → validate → review → export | 5 |
| P05 타일셋 | source → 타일 분할 → validate → review → export | 5 |
| P07 이펙트 | source → sheet_pack → sheet_effect → validate → review → export | 5 |
| P06 오디오 | source → trim·정규화·루프 → validate → review → export | 5 |

파이프라인 C에서 깊이·노멀 맵은 **일관성 검사와 사람의 검토에만** 쓴다. 조사한 세 서비스 모두 깊이·노멀 입력을 받지 않기 때문이다. 근거는 [multi-view-pipeline.md](multi-view-pipeline.md#4-공급자-입력-규격)에 있다.

F는 JSON이 아니라 렌더링 작업에 `fit`을 더해 구현했다(T3A-06). 맞추기와 그리기가 한 작업에서 이어지고 두 결과가 리비전으로 남는다. 그래프 노드는 파일 내용만 주고받는데, 모델은 함께 가져온 텍스처와 동작 정보가 있어야 하기 때문이다. 검수와 export는 사람이 결과를 보고 한다.

A·B·D도 JSON이 아니라 작업 하나(`workflow::template`)로 구현했다(T3B-12). 셋은 시작하는 것만 다르고 뒤는 같다.

| 시작 | 앱이 이어서 하는 단계 | 사람이 하는 단계 |
|---|---|---|
| A 앞모습 한 장 | 복잡한 배경 지우기 → 키와 발 위치 맞추기 | 살펴보고 폴더에 담기 → Tripo에서 만들기 → 받은 모델 넣기 |
| B 여러 방향 그림 | A와 같다 | A와 같다 |
| D 빙 돌려 찍은 영상 | 영상에서 그림 꺼내기 → A와 같다 | A와 같다 |

- 한 단계가 끝나야 다음 단계를 한다. 안 되면 거기서 멈추고, 다시 하면 거기서 잇는다. 단계마다 결과가 리비전으로 남는다.
- 배경은 단색으로 지우지 못하는 그림만 AI 모델로 지운다. 모델을 받지 않았으면 어느 그림인지와 할 일을 알린다.
- 어긋난 곳 찾기와 올릴 그림 고르기는 저장하지 않고 화면에서 볼 때 계산한다. `mesh_validate`도 받은 모델을 열 때 한다.
- 표의 `model_generate`는 구독 서비스에서 사람이 한다. 그래서 작업은 그 앞에서 끝나고, `handoff`가 결과를 묶음에 잇는다. A의 `mesh_simplify`는 넣지 않았다. T3A-04의 기능을 받은 모델에서 따로 쓴다.

C와 E는 모델이 생긴 뒤가 같아 `workflow::character` 하나로 구현했다(T3C-09). C의 앞부분은 위의 B와 같다. 클레이 그림을 넣고 Tripo에서 만들어 받으면 된다. E는 기본 모델에서 바로 시작한다.

> 맞추기(필요할 때) → 붙이기(고른 수만큼) → 동작 입히기(고른 수만큼) → 면 줄이기(골랐을 때) → UV 펼치기와 텍스처 만들기(골랐을 때) → 멈추고 모델 보기(골랐을 때) → 검사(그릴 때) → 그리기(동작마다 한 장)

- 단계는 앞 단계가 남긴 리비전을 읽는다. 멈추면 거기까지의 결과가 남고, 다시 하면 거기서 잇는다.
- 할 수 없는 것(뼈대 없음, 규격이나 Blender 없음 따위)은 시작하기 전에 알린다.
- 검사에서 오류가 나오면 그리지 않는다. 면이 규격보다 많은 것만 넘어간다. 그림에는 영향이 없다.
- 텍스처는 모델째 게임에 넣을 때만 필요하다. 그림만 만들 때는 골라도 그림이 거의 달라지지 않아 꺼 둔다.
- **이 순서에 넣지 않은 단계**: `retopo`. 사람이 보고 쓰기로 해야 다음으로 가므로 따로 한다(T3C-04). 쓰기로 한 결과에서 이 작업을 시작할 수 있다. `texture_generate`는 `bake`로 갈음했다. 있는 색을 옮길 뿐 AI로 새 그림을 그리지 않는다(T3C-06).
- E의 "매개변수 적용"은 몸 만들기 화면(T3C-02)에서, "외부 편집"은 사람이 따로 한다. C의 깊이·노멀은 [geometry-map-pipeline.md](geometry-map-pipeline.md)대로 넣지 않고 따로 뽑는다.

`review`는 유료 호출 앞과 최종 결과 앞에 반드시 있다. 템플릿은 프로젝트로 복제하면 그 프로젝트의 워크플로 리비전이 되고 이후 수정이 원본에 영향을 주지 않는다.

## 7. 외부 어댑터

### 7.1 로컬 도구

공통 trait은 두지 않고, 도구마다 함수 하나를 둔다. 모두 `adapters::process::run`으로 실행한다.

- 드라이브부터 적은 `.exe` 경로와 인자 배열만 받는다. 배치 파일은 인자를 셸이 다시 해석하므로 거부한다.
- Job Object에 넣어 실행한다. 취소, 시간 제한, 앱 종료 때 그 도구가 띄운 프로세스까지 모두 끝낸다.
- 도구가 쓴 글은 앞의 1MB만 기억하고, 실패하면 앞의 500자를 오류에 붙인다.
- 원본의 사본을 `work/<ID>/`에 만들어 주고, 끝나면 폴더를 지운다. 앱이 갑자기 꺼져 남은 것은 다음에 켤 때 지운다.
- 사람이 다른 프로그램으로 고치는 사본은 `edits/<에셋 ID>/`에 따로 둔다. 그 프로그램은 앱을 꺼도 남고, 폴더는 “고치기 끝내기”를 누를 때만 지운다.
- `adapters::model`은 받을 수 있는 모델의 주소, 크기, 라이선스, 해시를 코드에 둔다. 승인한 해시는 `settings.json`에 적고, 승인 없이는 내려받는 함수를 부를 수 없게 타입으로 막는다. 파일은 앱 데이터 폴더의 `models/`에 두고 쓰기 직전에 해시를 다시 확인한다.
- `adapters::onnx`는 받아 둔 `onnxruntime.dll`을 읽어 모델을 실행한다. CPU만 쓴다. 전처리와 마스크 계산은 `processing::matte`에 있다.
- `adapters::tool`은 사용자가 고른 경로, 없으면 `Program Files`와 `PATH`에서 도구를 찾고 `--version`으로 확인한다. 경로는 PC마다 다르므로 라이브러리가 아니라 `settings.json`에 둔다.

| 도구 | 계약 | 라이선스 처리 |
|---|---|---|
| Blender | `blender -b --factory-startup --disable-autoexec --offline-mode --python-exit-code 1 -P run.py -- job.json` → GLB + `result.json` | 사용자 설치본만 사용. 우리 bpy 스크립트는 GPL 호환 조건으로 따로 배포 ([ADR-0008](adr/0008-blender-job-adapter.md)) |
| FFmpeg | `ffprobe -of json` → `ffmpeg -nostdin` | 사용자 설치본 경로 등록 |
| Aseprite | `aseprite -b in.aseprite --sheet-type packed --format json-array --list-tags --sheet out.png --data out.json` | 사용자 설치본만 사용 |
| ONNX Runtime | DLL을 실행 중에 로드 | MIT, 배포 가능 |

### 7.2 유료 서비스

픽셀 아트 서비스 두 곳을 연결한다([ADR-0014](adr/0014-pixel-services-api-mcp.md)). 3D 생성 서비스는 웹 구독으로 쓰므로 연결하지 않는다([ADR-0013](adr/0013-subscription-web-services.md)).

| 맡는 곳 | 하는 일 |
|---|---|
| `adapters::provider` | 키 보관(`Keys`), 요청 전송(`Api`), 서비스별 형식(`Provider`). 응답을 "보내지 않음", "거절", "모름"으로 나눈다 |
| `storage::paid` | 승인과 상태 기록. 지금 상태가 예상과 다르면 바꾸지 않는다 |
| `workflow::generate` | 보내도 되는지 판단하고, 결과를 기다려 에셋으로 등록 |

요청 하나는 이렇게 진행된다.

1. 무료로 견적을 받아 보여 주고 승인받는다. 승인한 내용과 금액을 기록한다.
2. 보내기 직전에 견적을 다시 받는다. 승인한 금액보다 비싸면 보내지 않는다.
3. 상태를 `submitting`으로 저장한 다음 보낸다.
4. 접수 번호를 받으면 `running`이 되고, 앱을 껐다 켜도 이 번호로 결과만 다시 묻는다.
5. 접수되었는지 모르면 `unknown`이 되고 자동으로 다시 보내지 않는다. 같은 이름의 요청에 요금을 한 번만 받는다고 약속한 서비스에서만, 사용자가 "다시"를 누르면 같은 이름으로 다시 묻는다.

돈이 드는 함수는 `Provider::submit` 하나이고 `Permit`을 받는다. `Permit`은 3번을 마친 `workflow::generate`에서만 만든다.

## 8. UI

구현 전에 와이어프레임을 승인받는다. 화면 구성만 정하고 기존 제품의 외관은 따르지 않는다.

| 화면 | 단계 | 핵심 |
|---|---|---|
| 프로젝트 전환·홈 | 1 | 최근 작업, 검토 대기, 실패 작업 |
| 가져오기 | 1 | 파일별 판정, 지원 등급, 경고 |
| 라이브러리 | 1 | 목록, 필터, 상태 문구 |
| 에셋 상세·비교 | 1 | 원본과 결과를 나란히·겹쳐 보기, 정수 배율, 계보, 권리 |
| 내보내기 | 1 | 계획, 차단 사유, 덮어쓰기 확인 |
| 작업 현황 | 1 | 진행, 로그, 취소, 재시도 |
| 시트·애니메이션 | 2 | 프레임, 앵커, 빠진 방향 |
| 3D 미리보기 | 3A | 회전, 방향 전환, 검사 결과 강조 |
| 레퍼런스 보드 | 3B | 방향별 뷰, 충돌 표시, 선택 근거 |
| 유료 호출 승인 | 3B | 보낼 파일, 예상 비용, 약관 상태 |
| 베이스 메시 | 3C | 종류, 매개변수, 부착 |
| 작업 순서 | 4 | 단계마다 바뀐 그림, 고른 단계의 설정, 넣기·옮기기·빼기 |

상태는 색과 함께 문구와 아이콘으로 표시한다.

## 9. 관측과 배포

- 로그: `tracing` JSON 파일을 날짜별로 14일 보관. API 키와 서명된 주소는 기록 전에 가린다. 외부로 보내지 않는다.
- 설치본: NSIS, 사용자 단위 설치(관리자 권한 불필요), WebView2 부트스트래퍼. MSI는 필요가 생기면 추가한다. 1단계에서 만들고 설치해 확인했다([결과](verification/phase1.md)). 새 버전은 덮어 설치하고, 이전 버전으로는 덮어쓰지 못한다. 문구와 옛 이름의 앱을 치우는 일은 `src-tauri/nsis/`에 있다. 업데이트, 제거, 재설치는 `scripts/smoke_reinstall.mjs`로 확인한다([결과](verification/phase6.md)).
- 버전은 `Cargo.toml`의 `workspace.package.version` 하나다. 설치 파일을 새로 만들어 줄 때마다 올린다. 그래야 설치 프로그램이 새 버전인지 안다. 올리면 지난 단계의 중간 결과는 다시 쓰지 않는다.
- 자동 업데이트와 원격 측정은 넣지 않는다.

## 10. 의도적으로 하지 않는 것

| 하지 않는 것 | 이유 | 다시 검토할 조건 |
|---|---|---|
| 자체 3D 엔진·wgpu 렌더러 | Blender와 three.js로 충분 | 방향별 렌더링 시간이 승인된 예산을 넘고 Blender 설정으로 줄지 않을 때 ([ADR-0009](adr/0009-no-custom-3d-engine.md)) |
| Python 백엔드 | 배포와 환경 관리 부담 | 없음 |
| 코드 플러그인 | 필요가 확인되지 않음 | 외부 기여 노드가 실제로 필요할 때 |
| ORM·저장소 추상화 계층 | SQLite 하나만 사용 | DB를 바꿀 때 |
| 실시간 공동 작업·계정 | 개인용 | 요구가 바뀔 때 |
