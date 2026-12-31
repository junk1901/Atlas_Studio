// 화면이 보여 줄 문구와 판단. 화면 부품과 Rust 호출을 쓰지 않는다.

import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { AttachSlot } from "./bindings/AttachSlot";
import type { AudioInfo } from "./bindings/AudioInfo";
import type { BaseKind } from "./bindings/BaseKind";
import type { BaseMesh } from "./bindings/BaseMesh";
import type { BodyMake } from "./bindings/BodyMake";
import type { BodyShape } from "./bindings/BodyShape";
import type { Category } from "./bindings/Category";
import type { CharacterPlan } from "./bindings/CharacterPlan";
import type { Clip } from "./bindings/Clip";
import type { Direction } from "./bindings/Direction";
import type { Finding } from "./bindings/Finding";
import type { FontInfo } from "./bindings/FontInfo";
import type { Handoff } from "./bindings/Handoff";
import type { ImportOutcome } from "./bindings/ImportOutcome";
import type { Job } from "./bindings/Job";
import type { JobEvent } from "./bindings/JobEvent";
import type { JobItem } from "./bindings/JobItem";
import type { JobKind } from "./bindings/JobKind";
import type { JobState } from "./bindings/JobState";
import type { LicenseTerms } from "./bindings/LicenseTerms";
import type { ModelAttach } from "./bindings/ModelAttach";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { ModelNormalize } from "./bindings/ModelNormalize";
import type { ModelReduced } from "./bindings/ModelReduced";
import type { ModelTextured } from "./bindings/ModelTextured";
import type { ModelUnwrapped } from "./bindings/ModelUnwrapped";
import type { Motion } from "./bindings/Motion";
import type { NineSlice } from "./bindings/NineSlice";
import type { Node } from "./bindings/Node";
import type { NodeState } from "./bindings/NodeState";
import type { PartLayer } from "./bindings/PartLayer";
import type { PartSlot } from "./bindings/PartSlot";
import type { Permission } from "./bindings/Permission";
import type { PixelResize } from "./bindings/PixelResize";
import type { Received } from "./bindings/Received";
import type { Recipe } from "./bindings/Recipe";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { ReferenceView } from "./bindings/ReferenceView";
import type { RenderLook } from "./bindings/RenderLook";
import type { Revision } from "./bindings/Revision";
import type { RevisionState } from "./bindings/RevisionState";
import type { RightsState } from "./bindings/RightsState";
import type { Service } from "./bindings/Service";
import type { ServicePlan } from "./bindings/ServicePlan";
import type { SheetLayers } from "./bindings/SheetLayers";
import type { SheetMeta } from "./bindings/SheetMeta";
import type { SheetRow } from "./bindings/SheetRow";
import type { SheetTag } from "./bindings/SheetTag";
import type { Skeleton } from "./bindings/Skeleton";
import type { SoundEdit } from "./bindings/SoundEdit";
import type { SourceOrigin } from "./bindings/SourceOrigin";
import type { StylePreset } from "./bindings/StylePreset";
import type { TurnFrame } from "./bindings/TurnFrame";
import type { TurnVerdict } from "./bindings/TurnVerdict";
import type { Unpacked } from "./bindings/Unpacked";
import type { UpAxis } from "./bindings/UpAxis";
import type { UserAction } from "./bindings/UserAction";
import type { VideoInfo } from "./bindings/VideoInfo";

export const CATEGORY: Record<Category, string> = {
  character: "캐릭터",
  prop: "소품",
  building: "건물",
  background: "배경",
  tile: "타일",
  ui: "UI",
  vfx: "이펙트",
  audio: "소리",
  palette: "팔레트",
  font: "폰트",
  reference: "참고 자료",
  base_mesh: "베이스 메시",
  other: "기타",
};
const BY_FILE = ["audio", "palette", "font"];
/** 가져온 뒤에 바꿀 수 있는 종류. 소리와 팔레트와 폰트는 파일을 보고 정한 것이라 고르게 하지 않는다. */
export const categoriesFor = (now: Category): Partial<typeof CATEGORY> =>
  Object.fromEntries(
    Object.entries(CATEGORY).filter(
      ([key]) => key === now || !BY_FILE.includes(key),
    ),
  );
/** 기본 모델의 종류. */
export const KIND: Record<BaseKind, string> = {
  body: "몸 전체",
  head: "머리",
  hand: "손",
  animal: "동물",
  object: "물건",
  garment: "옷",
  hair: "머리카락",
  equipment: "장비",
};
export const SKELETON: Record<Skeleton, string> = {
  vrm: "VRM",
  mixamo: "Mixamo",
  other: "",
};
export const ORIGIN: Record<SourceOrigin, string> = {
  unknown: "모름",
  self_made: "직접 제작",
  store: "스토어·무료 배포",
  ai_generated: "AI 생성",
  editor: "편집 도구",
  derived: "다른 에셋에서 만든 것",
};
export const STATE: Record<RevisionState, string> = {
  draft: "원본",
  in_review: "확인 전",
  approved: "쓰기로 함",
  rejected: "쓰지 않기로 함",
  superseded: "전에 쓰던 것",
};
export const RIGHTS: Record<RightsState, string> = {
  cleared: "확인됨",
  review_required: "증빙 필요",
  unknown: "확인 안 됨",
  restricted: "사용 제한",
};
export const PERMISSION: Record<Permission, string> = {
  unknown: "모름",
  yes: "허용",
  no: "금지",
};
export const OUTCOME: Record<ImportOutcome, string> = {
  imported: "등록됨",
  stored_only: "보관만",
  duplicate: "이미 있음",
  rejected: "실패",
};
export const ITEM_STATE: Record<NodeState, string> = {
  pending: "기다리는 중",
  running: "처리 중",
  awaiting_review: "확인 필요",
  succeeded: "완료",
  failed: "실패",
  cancelled: "취소됨",
  skipped: "건너뜀",
};
const JOB_KIND: Record<JobKind, string> = {
  import: "가져오기",
  pipeline: "변환",
  export: "내보내기",
  maintenance: "내려받기",
  generate: "그림 생성",
};
const JOB_STATE: Record<JobState, string> = {
  queued: "기다리는 중",
  running: "실행 중",
  awaiting_review: "확인 필요",
  succeeded: "완료",
  failed: "실패",
  cancelled: "취소됨",
  interrupted: "앱이 꺼져 중단됨",
};
const MISSING: Record<string, string> = {
  license: "라이선스",
  creator: "제작자",
  name: "라이선스 이름",
  source_url: "출처 주소",
  commercial_use: "상업 이용 조건",
  modification: "수정 조건",
  attribution_text: "표시할 문구",
  proof: "증빙 파일",
};
const HINT: Record<UserAction, string> = {
  retry: "다시 시도해 주세요.",
  choose_folder: "다른 폴더를 골라 주세요.",
  update_app: "앱을 업데이트해 주세요.",
  open_log: "앱 로그에 자세한 기록이 있습니다.",
  pick_file: "다른 파일을 골라 주세요.",
  keep_original_only: "보관만 하려면 읽지 못한 파일도 보관하기를 켜세요.",
  refresh: "화면을 새로 열어 확인해 주세요.",
  edit_input: "입력한 값을 고쳐 주세요.",
  review_issues: "검사 결과를 확인해 주세요.",
  review_rights: "출처와 라이선스를 확인해 주세요.",
  confirm_overwrite: "바뀌는 파일을 확인해 주세요.",
  open_settings: "설정 화면에서 확인해 주세요.",
};

export const hints = (e: AppError) => e.actions.map((a) => HINT[a]).join(" ");
export const missingText = (missing: string[]) =>
  missing.map((m) => MISSING[m] ?? m).join(", ");

export const isPalette = (format: string) => ["gpl", "hex"].includes(format);
/** 정보를 읽는 폰트. 그 밖의 폰트는 보관만 한다. */
export const isFont = (format: string) => ["ttf", "otf"].includes(format);
export const isAse = (format: string) => ["ase", "aseprite"].includes(format);
export const isImage = (r: { width: number | null }) => r.width !== null;
/** OGG로 바꿀 수 있는 원본. Rust의 `sound::readable`과 같아야 한다. */
export const isSound = (format: string) =>
  ["wav", "mp3", "m4a", "ogg", "flac"].includes(format);

/** 그림을 꺼낼 수 있는 영상. Rust의 `turntable::readable`과 같아야 한다. */
export const isVideo = (format: string) => ["mp4", "webm"].includes(format);

/** 정보를 읽는 3D 형식. Rust의 `mesh::readable`과 같아야 한다. */
export const isModel = (format: string) =>
  ["glb", "gltf", "fbx", "obj"].includes(format);
/** GLB로 만들 수 있는 3D 파일. BLEND의 정보는 Blender로 바꾼 다음에 안다. */
export const is3d = (format: string) => isModel(format) || format === "blend";

/** 개수와 이름. 이름은 20개까지만 적는다. */
export function named(names: string[]): string {
  if (!names.length) return "없음";
  const shown = names.slice(0, 20).map((n) => n || "이름 없음");
  const more =
    names.length > shown.length ? ` 외 ${names.length - shown.length}개` : "";
  return `${names.length.toLocaleString()}개: ${shown.join(", ")}${more}`;
}

/**
 * 화면에 그려도 되는 크기인가. OBJ와 FBX는 화면 코드가 통째로 풀어 읽어서 메모리를 많이 쓴다.
 * ponytail: 더 큰 모델이 필요해지면 Rust에서 GLB로 바꿔 보낸다.
 */
export const drawable = (r: Pick<Revision, "format" | "size">) =>
  !["obj", "fbx"].includes(r.format) || r.size <= 100 * 1024 * 1024;
type Seen = Pick<Revision, "format" | "size" | "width" | "model">;
/** 나란히 놓고 견줄 수 있는가. 그림은 그림과, 모양을 볼 수 있는 모델은 그런 모델과 견준다. */
export const comparable = (a: Seen, b: Seen) =>
  isImage(a)
    ? isImage(b)
    : [a, b].every((r) => r.model !== null && drawable(r));
/**
 * 목록에 넣을 작은 그림을 그려도 되는 모델인가. 묻지 않고 읽는 것이라 형식과 상관없이 크기를 막는다.
 */
export const thumbable = (r: Pick<Revision, "format" | "size">) =>
  isModel(r.format) && r.size <= 100 * 1024 * 1024;
/** 모델 안의 한 자리. 화면과 같은 m 단위이고 Y축이 위다. */
export type Place = [number, number, number];
/** 검사에서 찾은 자리. 규칙마다 1,000곳까지만 온다. */
export const placesOf = (f: Finding | undefined) =>
  (f?.evidence.spots ?? NOWHERE) as Place[];
const NOWHERE: Place[] = [];

type Size = [number, number, number];

/** 가로, 높이, 깊이. */
export function sizeText(size: Size, inMeters: boolean): string {
  const side = (v: number) => {
    if (!inMeters) return `${Number(v.toFixed(3))}`;
    return v < 1
      ? `${Number((v * 100).toFixed(1))}cm`
      : `${Number(v.toFixed(2))}m`;
  };
  return `가로 ${side(size[0])}, 높이 ${side(size[1])}, 깊이 ${side(size[2])}`;
}

/** 표준 좌표로 맞추려고 고른 것. `height`면 세운 다음의 키가 `height`m가 되게 한다. */
export type Fitting = {
  unit: "1" | "0.01" | "0.001" | "0.0254" | "height";
  height: string;
  up: UpAxis;
  turn: "0" | "90" | "180" | "270";
};

/** 배율과 맞춘 뒤의 크기. 계산은 Rust의 `mesh::normalize`와 같아야 한다. */
export function fitted([w, h, d]: Size, to: Fitting) {
  const [tall, deep] = to.up === "z" ? [d, h] : [h, d];
  const [x, z] = to.turn === "90" || to.turn === "270" ? [deep, w] : [w, deep];
  const scale =
    to.unit === "height" ? Number(to.height) / tall : Number(to.unit);
  if (!(scale > 0 && Number.isFinite(scale))) return null;
  return { scale, size: [x, tall, z].map((v) => v * scale) as Size };
}

/** 자리와 크기를 그대로 두는 맞추기. */
export const AS_IS: ModelNormalize = {
  scale: 1,
  up: "y",
  turn: 0,
  center: false,
  blender: null,
};

type Measured = Pick<ModelInfo, "size" | "in_meters" | "bones">;

/** 그리는 칸에 처음 보여 줄 높이(m). 단위가 없는 파일은 사람의 키로 본다. */
export const heightOf = (m: Measured) =>
  m.size && m.in_meters ? String(Number(m.size[1].toFixed(2))) : "1.7";

/**
 * 바로 그릴 때 모델을 맞추는 법. `height`가 null이면 높이를 고치지 않은 것이다. 그대로 그릴 수 있는 GLB면
 * `fit`이 null이고, 맞출 수 없으면 전체가 null이다. `without`은 화면에서 꺼 둔 물체다.
 */
export function quickFit(
  m: Measured,
  format: string,
  height: string | null,
  without: number[] = [],
): { fit: ModelNormalize | null } | null {
  const same = height === null || Number(height) === Number(heightOf(m));
  const less = without.length > 0 && { without };
  if (same && format === "glb")
    return !less ? { fit: null } : m.size && { fit: { ...AS_IS, ...less } };
  const keep = same && m.in_meters;
  const to =
    m.size &&
    fitted(m.size, {
      unit: keep ? "1" : "height",
      height: height ?? heightOf(m),
      up: "y",
      turn: "0",
    });
  if (!to) return null;
  // 뼈가 있는 캐릭터는 만든 사람이 두 발 사이를 원점으로 잡아 둔 경우가 많다.
  const center = m.bones === 0;
  return { fit: { ...AS_IS, scale: to.scale, center, ...less } };
}

/** 3D 화면에 보이는 물체 하나. `node`는 GLB에 적힌 차례이고, `box`는 가장 작은 점과 가장 큰 점이다. */
export type ModelPart = {
  node: number;
  name: string;
  box: [number, number, number, number, number, number];
};

/** 면을 얼마나 줄일지. */
export type Lighter = "limit" | "2" | "4" | "10" | "all" | "own";
/** 만들 모델마다 면의 수. 줄일 수 없으면 null이다. `own`은 직접 적은 수, `limit`은 규격의 상한이다. */
export function reduceGoals(
  how: Lighter,
  own: string,
  now: number,
  limit: number | null,
): number[] | null {
  const goals =
    how === "own"
      ? [Number(own)]
      : how === "limit"
        ? [limit ?? 0]
        : (how === "all" ? [2, 4, 10] : [Number(how)]).map((part) =>
            Math.round(now / part),
          );
  const fits = (n: number) => Number.isInteger(n) && n > 0 && n < now;
  return goals.every(fits) ? goals : null;
}

/** `types`의 처리를 하기 전의 것. 바로 앞의 것도 그런 처리면 더 앞의 것을 찾는다. */
function beforeAll(
  revisions: Revision[],
  right: Revision,
  types: string[],
): Revision {
  const parent = revisions.find((r) => r.id === right.parent_id);
  return types.includes(right.recipe?.nodes[0]?.type ?? "") && parent
    ? beforeAll(revisions, parent, types)
    : right;
}

/** 면을 줄일 때 쓸 파일. 여러 번 줄여도 쌓이지 않게 줄이기 전의 것에서 줄인다. */
export const reduceSource = (revisions: Revision[], right: Revision) =>
  beforeAll(revisions, right, ["model_reduce"]);

/** 면을 다시 짤 때 쓸 파일. 모양이 가장 온전한, 줄이거나 다시 짜기 전의 것이다. */
export const retopoSource = (revisions: Revision[], right: Revision) =>
  beforeAll(revisions, right, ["model_reduce", "model_retopo"]);

/** 면을 다시 짰고 아직 쓰기로 하지 않은 것인가. 엔진도 이것으로는 다음 일을 시작하지 않는다. */
export const unseen = (r: Pick<Revision, "recipe" | "state">) =>
  r.recipe?.nodes[0]?.type === "model_retopo" &&
  r.state !== "approved" &&
  r.state !== "superseded";

/** 다시 짤 때 고르는 면의 수. */
export const RETOPO = {
  "5000": "적게 (5,000개): 작게 보이거나 많이 나오는 것",
  "20000": "보통 (20,000개)",
  "50000": "많이 (50,000개): 손가락까지 살릴 때",
  own: "직접 적기",
};
/** 엔진이 받는 면의 수의 끝값. */
export const RETOPO_RANGE = [200, 100_000] as const;

/** 고른 것의 면의 수. 쓸 수 없는 수면 null이다. */
export function retopoGoal(
  how: string,
  own: string,
  limit: number | null,
): number | null {
  const goal = how === "limit" ? limit : Number(how === "own" ? own : how);
  const [low, high] = RETOPO_RANGE;
  return goal !== null && Number.isInteger(goal) && goal >= low && goal <= high
    ? goal
    : null;
}

/** 입힐 동작. `clip`은 그 파일에서의 차례다. */
export type MotionPick = { motionId: string; clip: number };
/** 고를 수 있는 동작. 지금 보는 모델에 든 것은 이미 있으므로 뺀다. */
export function motionPicks(
  motions: Motion[],
  assetId: string,
): (MotionPick & { key: string; label: string })[] {
  return motions
    .filter((m) => m.asset_id !== assetId)
    .flatMap((m) =>
      m.clips.map((c, clip) => ({
        // 목록이 바뀌어도 고른 것이 그대로이게 차례로 가리키지 않는다.
        key: `${m.revision_id} ${clip}`,
        motionId: m.revision_id,
        clip,
        label:
          m.clips.length > 1
            ? `${m.name}: ${clipText(c)}`
            : clipText({ ...c, name: m.name }),
      })),
    );
}

/** 꺼 둔 물체를 뺀 크기로 고친 모델. 남은 것이 없으면 크기도 없다. */
export function shownModel(
  model: ModelInfo,
  parts: ModelPart[],
  hidden: number[],
): ModelInfo {
  if (!hidden.length) return model;
  const left = parts.filter((p) => !hidden.includes(p.node));
  const span = (i: 0 | 1 | 2) =>
    Math.max(...left.map((p) => p.box[i + 3] ?? 0)) -
    Math.min(...left.map((p) => p.box[i]));
  return { ...model, size: left.length ? [span(0), span(1), span(2)] : null };
}

/**
 * 표준 좌표로 맞출 때 쓸 파일. 여러 번 맞춰도 쌓이지 않게 맨 처음 파일에서 맞추되, 물체를 빼거나 붙이거나, 면을 줄이거나, 다시 짜거나, UV를 펼치거나,
 * 텍스처를 만들거나, 동작을 입혔으면 그것에서 맞춘다. BLEND는 정보를 읽지 못해 처음 바꾼 GLB를 쓴다.
 */
export function fitSource(
  revisions: Revision[],
  right: Revision,
): Revision | undefined {
  let at: Revision | undefined = right;
  while (at) {
    const node = at.recipe?.nodes[0];
    if (
      node?.type === "model_reduce" ||
      node?.type === "model_retopo" ||
      node?.type === "model_unwrap" ||
      node?.type === "model_texture" ||
      node?.type === "model_motion" ||
      node?.type === "model_attach"
    )
      return at;
    if (node?.type === "model_normalize" && node.params.without?.length)
      return at;
    const { parent_id }: Revision = at;
    at = revisions.find((r) => r.id === parent_id);
  }
  return revisions.findLast((r) => r.model);
}

export const LOOKS: Record<RenderLook, string> = {
  color: "도트 그림",
  clay: "회색 점토",
  depth: "깊이",
  normal: "표면 방향",
};
export const LOOK_USE: Record<RenderLook, string> = {
  color: "게임에 바로 쓰는 그림입니다.",
  clay: "모양과 명암만 보는 참고 그림입니다.",
  depth: "가까울수록 밝게 그린 참고 그림입니다.",
  normal: "면이 보는 쪽을 색으로 적은 참고 그림입니다.",
};

const FACING =
  "색이 그 면이 보는 쪽입니다. 빨강이 셀수록 오른쪽, 초록이 셀수록 위, 파랑이 셀수록 앞을 봅니다.";

const count = (n: number) => `${n.toLocaleString()}개`;
/** 1m보다 짧은 길이를 읽기 쉬운 단위로 적는다. */
const short = (m: number) =>
  m < 0.0001
    ? "0.1mm 미만"
    : m < 0.01
      ? `${Number((m * 1000).toFixed(1))}mm`
      : `${Number((m * 100).toFixed(1))}cm`;

/** 면을 얼마나 줄였고 모양이 얼마나 달라졌는지. */
function reducedText(
  { before, after, drift }: ModelReduced,
  size: Size | null,
  did = "줄였습니다",
): string {
  const said = [`면을 ${count(before)}에서 ${count(after)}로 ${did}.`];
  if (drift && size) {
    const whole = Math.hypot(...size);
    const same = Math.floor(drift.outline * 100);
    said.push(
      `겉모양은 평균 ${short(drift.mean * whole)}, 가장 큰 곳은 ${short(drift.max * whole)} 달라졌고, 가장 많이 달라진 물체의 윤곽은 원래와 ${same}% 겹칩니다.`,
    );
    if (drift.outline < 0.95)
      said.push("눈에 띄게 달라졌을 수 있으니 원래 모델과 견주어 보세요.");
  }
  return said.join(" ");
}

/** 앱이 한 번에 펼칠 수 있는 면의 수. 엔진의 상한과 같다. */
export const UNWRAP_LIMIT = 150_000;

const unwrappedText = ({ pieces, used, overlap }: ModelUnwrapped) =>
  `겉면을 조각 ${count(pieces)}로 나눠 그림 한 장에 펼쳤습니다. 그림의 ${Math.round(used * 100)}%를 쓰고, ${
    overlap > 0
      ? `겹친 곳은 ${Number((overlap * 100).toPrecision(1))}%입니다.`
      : "겹친 곳은 없습니다."
  }`;

/** 텍스처의 크기. 처음에는 가운데 것을 쓴다. */
export const TEXTURE_SIDE = 2048;
export const TEXTURE_SIDES = {
  "1024": "작게 (1024): 작게 보이는 물건, 휴대폰 게임",
  "2048": "보통 (2048)",
  "4096": "크게 (4096): 화면을 채울 만큼 가까이 보는 주인공",
};

const texturedText = (side: number, { from, missed, bumps }: ModelTextured) =>
  `면이 ${count(from)}인 모델의 색${bumps ? "과 작은 굴곡" : ""}을 가로세로 ${side.toLocaleString()} 텍스처 한 벌에 옮겼습니다.${
    missed > 0.01
      ? ` 그 가운데 ${Number((missed * 100).toFixed(1))}%는 모양이 많이 달라진 곳이라 색이 틀릴 수 있습니다.`
      : ""
  }`;

/**
 * 모델에서 잰 참고 그림이거나 그림에서 짐작한 것이면 그 뜻, 면을 줄이거나 다시 짠 모델이면 달라진 정도, UV를 펼치거나 텍스처를 만든 모델이면 그 결과, 동작을 입힌 모델이면 그 이름, 앱이 만든 몸이면
 * 그 체형. 다른 것이면 null이다.
 */
export function measuredText(
  recipe: Recipe | null,
  model: Pick<ModelInfo, "size"> | null = null,
): string | null {
  const node = recipe?.nodes[0];
  if (node?.type === "model_reduce")
    return (
      node.params.made && reducedText(node.params.made, model?.size ?? null)
    );
  if (node?.type === "model_retopo")
    return (
      node.params.made &&
      reducedText(node.params.made, model?.size ?? null, "다시 짰습니다")
    );
  if (node?.type === "model_unwrap")
    return node.params.made && unwrappedText(node.params.made);
  if (node?.type === "model_texture")
    return node.params.made && texturedText(node.params.side, node.params.made);
  if (node?.type === "model_motion")
    return `"${node.params.name}" 동작을 입혔습니다.`;
  if (node?.type === "model_attach") return `붙인 것: ${node.params.name}`;
  if (node?.type === "body_make") return bodyText(node.params);
  if (node?.type === "depth_estimate") {
    const what = recipe?.nodes[1] ? FACING : "밝을수록 가깝습니다.";
    return `${what} AI가 그림 한 장을 보고 짐작한 것이고, 실제로 잰 값이 아닙니다.`;
  }
  if (node?.type !== "model_render") return null;
  const { look, depth_m } = node.params;
  if (look === "color") return null;
  const what = {
    clay: "모델을 회색 점토처럼 그렸습니다. 색 없이 모양과 명암만 봅니다.",
    depth: `밝을수록 카메라에 가깝습니다.${depth_m ? ` 가장 밝은 곳과 가장 어두운 곳은 앞뒤로 ${(depth_m[1] - depth_m[0]).toFixed(2)}m 떨어져 있습니다.` : ""}`,
    normal: FACING,
  }[look];
  return `${what} 실제 모델에서 잰 것이고, AI가 짐작한 것이 아닙니다.`;
}

/** 보여 줄 동작의 차례. 아직 고르지 않았으면(undefined) 방금 입힌 것이나 첫 동작, null이면 멈춘 자세다. */
export function clipOf(
  chosen: number | null | undefined,
  r: Pick<Revision, "model" | "recipe"> | undefined,
): number | null {
  if (chosen !== undefined) return chosen;
  const count = r?.model?.clips.length ?? 0;
  if (!count) return null;
  return r?.recipe?.nodes[0]?.type === "model_motion" ? count - 1 : 0;
}

export const clipText = (c: Clip) =>
  `${c.name || "이름 없음"} ${Number((c.duration_ms / 1000).toFixed(1))}초`;

export function revisionName(r: Revision) {
  if (r.origin === "original") return "원본";
  if (r.origin === "external_edit") return `${r.seq}번 고친 파일`;
  const node = r.recipe?.nodes[0];
  if (node?.type === "nine_slice") return `${r.seq}번 늘려 쓰는 그림`;
  if (node?.type === "sheet_effect") return `${r.seq}번 이펙트`;
  if (node?.type === "sheet_layers") return `${r.seq}번 파츠 겹친 결과`;
  if (node?.type === "reference_align") return `${r.seq}번 맞춘 그림`;
  if (node?.type === "model_motion")
    return `${r.seq}번 ${node.params.name} 결과`;
  if (node?.type === "model_retopo") return `${r.seq}번 면 다시 짠 결과`;
  if (node?.type === "model_unwrap") return `${r.seq}번 UV 펼친 결과`;
  if (node?.type === "model_texture") return `${r.seq}번 텍스처 결과`;
  if (node?.type === "model_attach")
    return `${r.seq}번 ${node.params.name} 붙인 결과`;
  if (node?.type !== "model_reduce" || !node.params.made)
    return `${r.seq}번 결과`;
  // 목표에 가까우면 고른 비율로 적는다. 절반을 골랐는데 52%라고 하면 헷갈린다.
  const { triangles: goal, made } = node.params;
  const near = Math.abs(made.after - goal) <= goal * 0.05;
  const part = (near ? goal : made.after) / made.before;
  return `${r.seq}번 ${Math.max(1, Math.round(part * 100))}% 결과`;
}

export const SLOTS: Record<AttachSlot, string> = {
  body: "옷처럼 온몸에 입히기",
  head: "머리",
  right_hand: "오른손",
  left_hand: "왼손",
  back: "등",
  waist: "왼쪽 허리",
};
const SLOT_OF: Partial<Record<BaseKind, AttachSlot>> = {
  garment: "body",
  hair: "head",
  equipment: "right_hand",
  object: "right_hand",
};

/** `assetId`의 몸에 붙일 수 있는 기본 모델. 쓰기로 정한 것이 있으면 그것을, 없으면 가장 새 GLB를 쓴다. */
export const attachPicks = (bases: BaseMesh[], assetId: string) =>
  bases.flatMap((b) => {
    const slot = SLOT_OF[b.kind];
    const use = b.ready ?? b.latest;
    return slot && b.asset_id !== assetId && use.format === "glb" && use.model
      ? [{ assetId: b.asset_id, item: use.id, name: b.name, slot }]
      : [];
  });

/** 위에 그리는 것부터 적은 파츠의 종류. */
export const PART_SLOT: Record<PartSlot, string> = {
  right_hand: "오른손에 든 것",
  left_hand: "왼손에 든 것",
  hat: "모자나 투구",
  hair: "머리카락",
  face: "얼굴이나 수염",
  head: "머리",
  clothes: "옷이나 갑옷",
  back: "등에 멘 것",
};
const SLOT_WORDS: [PartSlot, RegExp][] = [
  ["left_hand", /shield|방패|왼손/],
  ["right_hand", /sword|axe|staff|spear|weapon|검(?![은정])|칼|도끼|지팡이|활/],
  ["hat", /hat|helmet|hood|모자|투구/],
  ["hair", /hair|머리카락|앞머리|뒷머리/],
  ["face", /face|eye|beard|얼굴|눈|수염/],
  ["back", /cape|cloak|backpack|wing|망토|가방|날개/],
  ["head", /head|머리/],
];
export const guessSlot = (name: string): PartSlot =>
  SLOT_WORDS.find(([, words]) => words.test(name.toLowerCase()))?.[0] ??
  "clothes";

/** `from`번째 파츠의 종류를 `slot`으로 바꾸고, 그 종류가 대개 놓이는 자리로 옮긴다. */
export function placePart(
  layers: PartLayer[],
  from: number,
  slot: PartSlot,
): PartLayer[] {
  const part = layers[from];
  if (!part) return layers;
  const rest = layers.toSpliced(from, 1);
  const rank = Object.keys(PART_SLOT);
  const above = rest.findIndex(
    (l) => rank.indexOf(l.slot) < rank.indexOf(slot),
  );
  const at = above < 0 ? rest.length : above;
  return rest.toSpliced(at, 0, { ...part, slot });
}

/** 고른 그림을 더한다. 아직 몸이 없으면 이름을 보고, 이름으로 모르면 먼저 고른 것을 몸으로 쓴다. */
export function addParts(
  old: SheetLayers | null,
  rows: Pick<AssetRow, "revision_id" | "name">[],
): SheetLayers {
  const base = rows.find((r) => /body|base|몸/i.test(r.name)) ?? rows[0];
  const body = old?.body || (base?.revision_id ?? "");
  let layers = old?.layers ?? [];
  for (const r of rows) {
    if (!old?.body && r === base) continue;
    const part = { item: r.revision_id, depth: "auto", x: 0, y: 0 } as const;
    const slot = guessSlot(r.name);
    layers = placePart([...layers, { ...part, slot }], layers.length, slot);
  }
  return { body, layers };
}

/** 파츠를 겹쳐 만든 결과면 그때 쓴 몸과 파츠. */
export function partsOf(r: Revision): SheetLayers | null {
  const node = r.recipe?.nodes[0];
  return node?.type === "sheet_layers" ? node.params : null;
}

/** 이 결과까지 오면서 붙인 물건. */
export function attachedTo(revisions: Revision[], right: Revision): string[] {
  const node = right.recipe?.nodes[0];
  const parent = revisions.find((r) => r.id === right.parent_id);
  return [
    ...(node?.type === "model_attach" ? [node.params.item] : []),
    ...(parent ? attachedTo(revisions, parent) : []),
  ];
}

/** 모델에 이어서 할 일과, 하는 차례대로 적은 말. 고른 것이 없으면 null이다. */
export function characterPlan(to: {
  fit: ModelNormalize | null;
  items: ReturnType<typeof attachPicks>;
  motions: ReturnType<typeof motionPicks>;
  /** 몇 분의 1로 줄일지. "1"이면 그대로 둔다. */
  part: string;
  /** 텍스처 한 벌로 합칠지. */
  texture: boolean;
  draw: boolean;
  /** 그리기 전에 멈추고 모델을 볼지. 그 앞에서 바뀌는 것이 없으면 묻지 않는다. */
  look: boolean;
  /** 입힐 동작을 고르지 않았을 때 그릴 동작의 차례. */
  clip: number | null;
  looped: boolean;
}): { plan: CharacterPlan; todo: string[]; changes: boolean } | null {
  const { fit, items, motions, clip, looped } = to;
  const part = to.part === "1" ? null : Number(to.part);
  const changing = [
    ...(fit ? ["모델 맞추기"] : []),
    ...items.map((i) => `${i.name} 붙이기`),
    ...(motions.length ? [`동작 ${motions.length}개 입히기`] : []),
    ...(part ? [`${part}분의 1로 가볍게 하기`] : []),
    ...(to.texture ? ["텍스처 만들기"] : []),
  ];
  const changes = changing.length > 0;
  const look = to.look && to.draw && changes;
  const todo = [
    ...changing,
    ...(look ? ["멈추고 모델 보기"] : []),
    ...(to.draw
      ? [
          "검사하기",
          motions.length > 1 ? "동작마다 그림 그리기" : "그림 그리기",
        ]
      : []),
  ];
  if (!todo.length) return null;
  const plan = {
    fit,
    items: items.map(({ item, slot }) => ({
      ...(adjusted(adjustOf()) as AttachPlace),
      item,
      name: "",
      slot,
      hide: false,
      made: null,
    })),
    motions: motions.map((m) => ({ motion_id: m.motionId, clip: m.clip })),
    look,
    part,
    texture: to.texture ? TEXTURE_SIDE : null,
    draw: to.draw ? { clip, looped } : null,
  };
  return { plan, todo, changes };
}

/** 붙인 자리를 고치는 칸. 옮기는 것은 cm, 돌리는 것은 도, 크기는 %로 적는다. */
export const ADJUST = {
  left: "몸의 왼쪽으로(cm)",
  up: "위로(cm)",
  front: "앞으로(cm)",
  size: "크기(%)",
  bow: "앞으로 숙이기(도)",
  spin: "왼쪽으로 돌리기(도)",
  tilt: "오른쪽으로 기울이기(도)",
};
export type Adjust = Record<keyof typeof ADJUST, string>;

type AttachPlace = Pick<ModelAttach, "nudge_m" | "turn_deg" | "size">;
export function adjustOf(to?: AttachPlace): Adjust {
  const [left, up, front] = to?.nudge_m ?? [0, 0, 0];
  const [bow, spin, tilt] = to?.turn_deg ?? [0, 0, 0];
  const text = (v: number) => String(Number(v.toFixed(2)));
  return {
    left: text(left * 100),
    up: text(up * 100),
    front: text(front * 100),
    size: text((to?.size ?? 1) * 100),
    bow: text(bow),
    spin: text(spin),
    tilt: text(tilt),
  };
}

/** 칸에 적은 값. 숫자가 아니거나 너무 크면 null이다. */
export function adjusted(to: Adjust): AttachPlace | null {
  const n = (key: keyof Adjust) =>
    to[key].trim() === "" ? Number.NaN : Number(to[key]);
  const nudge = [n("left"), n("up"), n("front")] as const;
  const turn = [n("bow"), n("spin"), n("tilt")] as const;
  const size = n("size");
  const good =
    nudge.every((v) => Math.abs(v) <= 300) &&
    turn.every((v) => Math.abs(v) <= 360) &&
    size >= 1 &&
    size <= 10000;
  if (!good) return null;
  const [left, up, front] = nudge;
  return {
    nudge_m: [left / 100, up / 100, front / 100],
    turn_deg: [...turn],
    size: size / 100,
  };
}

/** 몸을 만들 때 고르는 말과 그 값. 양 끝값은 모양이 지나쳐서 조금 안쪽을 쓴다. */
export const BODY = {
  gender: { "0": "여성", "1": "남성" },
  // `1`로 적으면 자바스크립트가 맨 앞으로 옮긴다.
  age: { "0.5": "청년", "0.75": "중년", "1.0": "노년" },
  weight: { "0.2": "마름", "0.5": "보통", "0.8": "통통함" },
  muscle: { "0.2": "적음", "0.5": "보통", "0.8": "많음" },
};
export type BodyPart = keyof typeof BODY;

/** 고른 말의 값. 키(cm)를 만들 수 없으면 null이다. */
export function bodyShape(
  how: Record<BodyPart | "height", string>,
): BodyShape | null {
  const height = Number(how.height);
  if (!(height >= 140 && height <= 210)) return null;
  return {
    gender: Number(how.gender),
    age: Number(how.age),
    muscle: Number(how.muscle),
    weight: Number(how.weight),
    height_m: height / 100,
  };
}

/** 어떤 값과 도구로 만든 몸인지. */
function bodyText({ shape, mpfb, blender }: BodyMake): string {
  const said = (part: BodyPart) =>
    Object.entries(BODY[part]).find(
      ([value]) => Number(value) === shape[part],
    )?.[1] ?? shape[part];
  const cm = Number((shape.height_m * 100).toFixed(1));
  return `${said("gender")}, ${said("age")}, 키 ${cm}cm, 체격 ${said("weight")}, 근육 ${said("muscle")}으로 만든 몸입니다. MPFB ${mpfb}과 Blender ${blender}를 썼습니다. 눈, 머리카락, 옷은 없습니다.`;
}

/** 뼈의 수와, 널리 쓰는 뼈대면 그 이름. */
export function bonesText({ bones, skeleton }: ModelInfo): string {
  if (!bones) return "없음";
  const known = skeleton && SKELETON[skeleton];
  return `${bones.toLocaleString()}개${known ? ` (${known})` : ""}`;
}

/** 등록할 때 먼저 골라 둘 종류. */
export const guessKind = (
  category: Category,
  skeleton: Skeleton | null | undefined,
): BaseKind =>
  category === "character" ||
  category === "base_mesh" ||
  skeleton === "vrm" ||
  skeleton === "mixamo"
    ? "body"
    : "object";

/** 기본 모델을 쓰려면 다음에 할 일. */
export function baseNext(b: Pick<BaseMesh, "latest" | "ready" | "rights">) {
  const wait = (text: string) => ({ ready: false, text });
  if (!b.ready)
    return wait(
      b.latest.format === "glb"
        ? "확인하고 쓰기로 정해 주세요"
        : "GLB로 바꿔 주세요",
    );
  if (b.rights === "unknown" || b.rights === "review_required")
    return wait("출처와 권리를 채워 주세요");
  const text =
    b.rights === "restricted"
      ? "쓸 수 있지만 상업용으로는 안 됩니다"
      : "바로 쓸 수 있습니다";
  return { ready: true, text };
}

/** 3D 모델의 정보를 이름과 값으로. */
export function modelFacts(m: ModelInfo): [string, string][] {
  const some = (n: number, unit: string) =>
    n ? `${n.toLocaleString()}${unit}` : "없음";
  const size = m.size
    ? `${sizeText(m.size, m.in_meters)}${m.in_meters ? "" : " (파일에 단위가 없음)"}`
    : "알 수 없음";
  const faces =
    m.faces === m.triangles
      ? some(m.faces, "개")
      : `${some(m.faces, "개")} (삼각형 ${some(m.triangles, "개")})`;
  return [
    ["크기", size],
    [
      "모양",
      `메시 ${some(m.meshes, "개")}, 정점 ${some(m.vertices, "개")}, 면 ${faces}`,
    ],
    ["재질", named(m.materials)],
    ["그림", some(m.textures, "장")],
    ["뼈", bonesText(m)],
    ["애니메이션", named(m.clips.map(clipText))],
  ];
}

/** 다른 파일에 넣어도 되는지 폰트에 적힌 값. 여럿이면 가장 너그러운 것을 따른다. */
function embedText(bits: number | null): string {
  if (bits === null) return "적혀 있지 않음";
  const main =
    (bits & 0xe) === 0
      ? "허용"
      : bits & 8
        ? "허용, 폰트를 따로 설치하게 하는 것은 제외"
        : bits & 4
          ? "보기와 인쇄만 허용"
          : "금지, 만든 사람의 허락이 필요함";
  return bits & 0x100 ? `${main}, 일부 글자만 빼서 넣기는 금지` : main;
}

const HANGUL = 11172;
/** 폰트 파일에 적힌 정보를 화면에 놓는 순서대로. */
export function fontFacts(f: FontInfo): [string, string][] {
  const count = (n: number) => `${n.toLocaleString()}자`;
  const hangul =
    f.hangul === 0
      ? "없음"
      : f.hangul >= HANGUL
        ? "모두 있음"
        : `${count(f.hangul)} (모두 ${count(HANGUL)})`;
  return [
    ["이름", f.family ?? "없음"],
    [
      "모양",
      `${f.style ?? "없음"}${f.variable ? ", 굵기를 바꿀 수 있음" : ""}`,
    ],
    ["글자", `${f.glyphs.toLocaleString()}개`],
    ["한글", hangul],
    ["게임에 넣기", embedText(f.fs_type)],
    ["저작권", f.copyright ?? "없음"],
    ["라이선스", f.license ?? "없음"],
    ["주소", f.license_url ?? "없음"],
  ];
}

/** 늘어나는 부분이 잘못된 까닭. Rust의 `nine::check`와 같아야 한다. */
export function sliceProblem(
  width: number,
  height: number,
  s: NineSlice,
): string | null {
  if (s.left + s.right >= width || s.top + s.bottom >= height)
    return "늘어나는 가운데가 없습니다. 숫자를 줄여 주세요.";
  return s.left + s.right + s.top + s.bottom
    ? null
    : "모서리를 지킬 곳을 하나는 정해 주세요.";
}

/** 파형의 칸마다 가장 큰 값. 작은 소리도 보이게 가장 큰 곳을 1로 친다. */
export function peaksOf(channels: Float32Array[], columns: number): number[] {
  const peaks = new Array<number>(columns).fill(0);
  for (const samples of channels) {
    const wide = samples.length / columns;
    samples.forEach((v, i) => {
      const at = Math.floor(i / wide);
      peaks[at] = Math.max(peaks[at] ?? 0, Math.abs(v));
    });
  }
  const top = Math.max(...peaks);
  return top ? peaks.map((p) => p / top) : peaks;
}

/** 앞뒤의 조용한 곳을 뺀 자리(ms). 가장 큰 곳의 1%(-40dB)보다 작으면 조용한 것이다. 소리가 없으면 없다. */
export function loudPart(
  channels: Float32Array[],
  rate: number,
): [number, number] | null {
  let top = 0;
  for (const s of channels) for (const v of s) top = Math.max(top, Math.abs(v));
  if (!top) return null;
  const loud = (v: number) => Math.abs(v) > top * 0.01;
  const all = Math.max(...channels.map((s) => s.length));
  const first = channels.map((s) => s.findIndex(loud)).filter((i) => i >= 0);
  const last = channels.map((s) => s.findLastIndex(loud));
  const ms = (samples: number) => (samples * 1000) / rate;
  return [
    Math.max(0, Math.floor(ms(Math.min(...first))) - 10),
    Math.min(Math.floor(ms(all)), Math.ceil(ms(Math.max(...last) + 1)) + 10),
  ];
}

export const REPEAT = {
  none: "한 번만",
  tight: "반복 (음악)",
  soft: "부드럽게 이어 반복 (바람, 빗소리)",
};
export type Repeat = keyof typeof REPEAT;
/** 끝을 처음과 겹칠 시간. 음악은 박자가 어긋나지 않게 튀는 소리만 없앤다. */
export const overlap = (repeat: Repeat, length: number): number | null =>
  repeat === "none"
    ? null
    : Math.max(
        1,
        Math.min(repeat === "tight" ? 10 : 1000, Math.floor(length / 4)),
      );
export const repeatOf = (ms: number | null): Repeat =>
  ms === null ? "none" : ms > 10 ? "soft" : "tight";

/** 그렇게 고칠 수 없는 까닭. Rust의 `ffmpeg::plan`과 같아야 한다. */
export function soundProblem(e: SoundEdit, length: number): string | null {
  const end = e.end_ms ?? length;
  if (e.start_ms >= end || end > length)
    return "끝은 시작보다 뒤이고 소리의 길이 안이어야 합니다.";
  return e.fade_in_ms + e.fade_out_ms > end - e.start_ms
    ? "서서히 커지고 작아지는 시간이 남은 소리보다 깁니다."
    : null;
}

/** 결과를 만들 때 고친 것. 고치지 않았으면 비어 있다. */
export function editText(e: SoundEdit): string {
  const cut = [
    e.start_ms ? `${e.start_ms / 1000}초부터` : "",
    e.end_ms === null ? "" : `${e.end_ms / 1000}초까지`,
  ].filter(Boolean);
  return [
    cut.length ? `${cut.join(" ")} 자름` : "",
    e.fade_in_ms ? "서서히 커짐" : "",
    e.fade_out_ms ? "서서히 작아짐" : "",
    e.loudness === null ? "" : "크기 맞춤",
    e.loop_ms === null ? "" : "반복",
  ]
    .filter(Boolean)
    .join(", ");
}

function lengthText(ms: number): string {
  const tenths = Math.round(ms / 100);
  return tenths < 600
    ? `${tenths / 10}초`
    : `${Math.floor(tenths / 600)}분 ${Math.floor((tenths % 600) / 10)}초`;
}
export const videoText = (v: VideoInfo) =>
  `${lengthText(v.duration_ms)}, ${v.width} × ${v.height}`;
export function audioText(a: AudioInfo): string {
  const channels =
    { 1: "모노", 2: "스테레오" }[a.channels] ?? `${a.channels}채널`;
  return `${lengthText(a.duration_ms)}, ${channels}, ${a.sample_rate.toLocaleString()}Hz`;
}

/** 위쪽 순서 메뉴의 네 단계. */
export type Step = "import" | "make" | "check" | "export";
/** 화면 `at`이 어느 순서인가. `state`는 보고 있는 에셋이나 거른 목록의 상태다. */
export function stepAt(at: string, state: RevisionState | null): Step | null {
  if (at === "import" || at === "export") return at;
  if (at === "share") return "import";
  if (["generate", "sets", "bases", "parts"].includes(at)) return "make";
  if (at !== "asset" && at !== "library") return null;
  if (state === "draft") return "make";
  return state === "in_review" || (state && at === "asset") ? "check" : null;
}

type Kind = Pick<AssetRow, "format" | "width" | "revision_count">;
export function kindOf(
  r: Kind,
): "2D" | "3D" | "영상" | "소리" | "색" | "폰트" | "파일" {
  if (isImage(r)) return "2D";
  if (is3d(r.format)) return "3D";
  if (isPalette(r.format)) return "색";
  if (isFont(r.format)) return "폰트";
  if (isVideo(r.format)) return "영상";
  return isSound(r.format) ? "소리" : "파일";
}
/** 그림이나 OGG로 만들 원본인가. 받은 OGG는 만들 것 없이 쓸지만 정하면 된다. */
export const makeable = (r: AssetRow) =>
  isImage(r) ||
  is3d(r.format) ||
  (isSound(r.format) && (r.format !== "ogg" || r.revision_count > 1));

export const SIDE: Partial<Record<string, string>> = {
  S: "앞",
  SE: "앞 오른쪽",
  E: "오른쪽",
  NE: "뒤 오른쪽",
  N: "뒤",
  NW: "뒤 왼쪽",
  W: "왼쪽",
  SW: "앞 왼쪽",
};
/** 시트 구간의 이름을 읽기 쉽게. 동작이 하나뿐이면 방향만 적는다. */
export function tagNames(tags: string[]): string[] {
  const parts = tags.map((name) => {
    const [, action = "", way = ""] = /^(?:(.*)_)?([A-Z]+)$/.exec(name) ?? [];
    return { name, action, side: SIDE[way] };
  });
  const actions = new Set(parts.map((p) => p.action));
  return parts.map(({ name, action, side }) =>
    side ? (actions.size > 1 ? `${action} ${side}`.trim() : side) : name,
  );
}

export function rowStatus(r: AssetRow): string {
  if (isPalette(r.format)) return "팔레트";
  if (isVideo(r.format)) return "영상";
  const model = is3d(r.format);
  if (model && r.state === "draft") return "3D 모델";
  if (!model && !isImage(r) && !isSound(r.format) && !isFont(r.format))
    return "보관만";
  if (r.state !== "approved" || r.rights === "cleared") return STATE[r.state];
  const rights = r.rights === "restricted" ? "사용 제한" : "출처 확인 필요";
  return `${STATE.approved}, ${rights}`;
}

export const SERVICE: Record<Service, string> = {
  retro_diffusion: "Retro Diffusion",
  pixellab: "PixelLab",
};
/** 출처에 적는 주소. Rust의 `service_url`과 같아야 한다. */
export const SERVICE_URL: Record<Service, string> = {
  retro_diffusion: "https://retrodiffusion.ai",
  pixellab: "https://www.pixellab.ai",
};
const TERMS_URL: Record<Service, string> = {
  retro_diffusion: "https://retrodiffusion.ai/terms",
  pixellab: "https://www.pixellab.ai/termsofservice",
};
/** 2026-12-26에 읽은 약관으로 채운다. 약관은 바뀌므로 이름에 채운 날짜를 넣어 구분한다. */
export const serviceTerms = (
  service: Service,
  today = new Date(),
): LicenseTerms => ({
  name: `${SERVICE[service]} 약관 (${today.toLocaleDateString("sv")})`,
  spdx: null,
  source_url: TERMS_URL[service],
  creator: null,
  commercial_use: "yes",
  modification: "yes",
  attribution_text: null,
  share_alike: false,
  terms_captured_at: null,
});

const OFL = /SIL Open Font License|openfontlicense\.org|sil\.org\/OFL/i;
/** 폰트에 OFL이라고 적혀 있으면 그 라이선스. 다른 라이선스는 사람이 읽고 적는다. */
export const fontTerms = (f: FontInfo): LicenseTerms | null =>
  OFL.test(`${f.license} ${f.license_url}`)
    ? {
        name: `SIL Open Font License 1.1 (${f.family ?? "폰트"})`,
        spdx: "OFL-1.1",
        source_url: "https://openfontlicense.org",
        creator: f.copyright,
        commercial_use: "yes",
        modification: "yes",
        attribution_text: f.copyright,
        share_alike: false,
        terms_captured_at: null,
      }
    : null;

/** Tripo에서 모델을 만들 때의 요금제와 공개 여부. */
export const PLAN: Record<ServicePlan, string> = {
  paid_private: "유료 요금제, 비공개",
  paid_public: "유료 요금제, 공개",
  free: "무료 요금제",
};
export const TRIPO_TERMS = "https://www.tripo3d.ai/terms";
const TRIPO_USE: Record<ServicePlan, Permission> = {
  paid_private: "yes",
  paid_public: "unknown",
  free: "no",
};
/** 2026-12-27에 읽은 약관과 요금표로 채운다. 같은 날 같은 요금제면 이름이 같아 한 기록을 함께 쓴다. */
export const tripoTerms = (
  plan: ServicePlan,
  today = new Date(),
): LicenseTerms => ({
  name: `Tripo 약관 (${today.toLocaleDateString("sv")}, ${PLAN[plan]})`,
  spdx: null,
  source_url: TRIPO_TERMS,
  creator: null,
  commercial_use: TRIPO_USE[plan],
  modification: plan === "paid_private" ? "yes" : "unknown",
  attribution_text: null,
  share_alike: false,
  terms_captured_at: null,
});
/** 채운 약관에서 사용자가 알아야 할 조건. */
export const TERMS_NOTE: Record<Service, string> = {
  retro_diffusion:
    "만든 그림은 사용자의 것입니다. 결제를 환불하거나 취소하면 그 돈으로 만든 그림의 권리가 사라지고, 그림으로 다른 AI를 학습시킬 수 없습니다.",
  pixellab:
    "만든 그림은 사용자의 것이고 상업용으로 쓸 수 있습니다. 그림으로 다른 AI를 학습시킬 수 없습니다.",
};
/** 서비스마다 고를 수 있는 그림체. 비용은 서비스에 물어서 보여 준다. */
export const STYLES: Record<Service, Record<string, string>> = {
  retro_diffusion: {
    rd_lite__default: "Lite, 기본",
    rd_lite__simple: "Lite, 단순하게",
    rd_lite__topdown: "Lite, 위에서 본 시점",
    rd_lite__isometric: "Lite, 아이소메트릭",
    rd_lite__platformer: "Lite, 옆에서 본 시점",
    rd_core__default: "Core, 기본",
    rd_pro__default: "Pro, 기본",
    rd_pro__topdown: "Pro, 위에서 본 시점",
  },
  pixellab: {
    any: "시점 맡기기",
    side: "옆에서 본 시점",
    "low top-down": "약간 위에서 본 시점",
    "high top-down": "위에서 본 시점",
  },
};
/** 100만분의 1달러를 읽기 좋게 쓴다. 1센트보다 작은 자리도 버리지 않는다. */
export const money = (micros: number) =>
  `$${(micros / 1e6).toFixed(6).replace(/(\.\d\d\d*?)0+$/, "$1")}`;
export const jobTitle = (j: Job) => `${JOB_KIND[j.kind]} ${j.total}개`;
export const isActive = (s: JobState) => s === "queued" || s === "running";
export const jobStatus = (j: Job) =>
  j.state === "failed" && j.failed > 0
    ? `${j.failed}개 실패`
    : JOB_STATE[j.state];
/** 얼마나 했는지. 항목이 하나인 작업은 진행 소식이 그 안에서 끝난 몫을 알려 준다. */
export const jobProgress = (j: Job, event: JobEvent | null | undefined) =>
  isActive(j.state) && event?.job_id === j.id
    ? { done: event.done, total: event.total }
    : { done: j.succeeded + j.failed, total: j.total };
/** Blender로 바꾸는 동안 지금 하는 일. 처음 소식이 오기 전에는 Blender가 켜지고 파일을 읽는 중이다. */
export const stepText = (e: JobEvent | null | undefined) =>
  e?.step
    ? `${e.step}.${e.total > 1 ? ` (${e.done}/${e.total})` : ""}`
    : "Blender를 켜고 파일을 읽고 있습니다.";
/** 여러 단계를 이어서 하는 동안 지금 하는 일. */
export const orderText = (e: JobEvent | null | undefined) =>
  e?.step
    ? `${e.total}단계 중 ${e.done + 1}단계: ${e.step}`
    : "차례를 기다리고 있습니다.";
export const elapsedText = (seconds: number) =>
  `${seconds >= 60 ? `${Math.floor(seconds / 60)}분 ` : ""}${seconds % 60}초 지남`;
/** 파일 하나를 알릴 것 없이 가져왔을 때, 새로 만든 에셋. 연 화면에서도 보이는 알림은 세지 않는다. */
export function onlyMade(items: JobItem[] | undefined): string | null {
  const [item, ...more] = items ?? [];
  if (item?.state !== "succeeded" || more.length > 0) return null;
  const made = item.output;
  return made?.kind === "import" &&
    made.outcome === "imported" &&
    made.warnings.every(
      (w) => w.code === "ANIMATION_IGNORED" && made.format !== "webp",
    )
    ? made.asset_id
    : null;
}
export function retryLabel(j: Job): string | null {
  if (j.state === "failed") return `실패한 ${j.total - j.succeeded}개 다시`;
  if (j.state === "interrupted" || j.state === "cancelled")
    return j.total > j.succeeded
      ? `남은 ${j.total - j.succeeded}개 계속`
      : "마무리하기";
  return null;
}

export function timeAgo(ms: number, now = Date.now()): string {
  const minutes = Math.floor((now - ms) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}시간 전`;
  return `${Math.floor(minutes / 1440)}일 전`;
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes}B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)}KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)}MB`;
  return `${(bytes / 1024 ** 3).toFixed(1)}GB`;
}
/** "2026. 12. 31. 오후 2:20 (3시간 전)" */
export const dateText = (ms: number) =>
  `${new Date(ms).toLocaleString("ko-KR", { dateStyle: "medium", timeStyle: "short" })} (${timeAgo(ms)})`;

export const SEVERITY = { error: "오류", warn: "주의", info: "참고" };
export const openErrors = (findings: Finding[]) =>
  findings.filter((f) => f.severity === "error");

/** 검사 결과를 한 줄로. 하나도 없으면 부르지 않는다. */
export function findingSummary(findings: Finding[]): string {
  const counts = (["error", "warn", "info"] as const)
    .map((s) => [SEVERITY[s], findings.filter((f) => f.severity === s).length])
    .filter(([, n]) => n)
    .map(([name, n]) => `${name} ${n}개`);
  const usable = openErrors(findings).length === 0;
  return `${usable ? "쓸 수 있음" : "고칠 것이 있음"}. ${counts.join(", ")}`;
}

/** 지금 쓰기로 정할 수 없는 이유. 마지막 확인은 Rust가 다시 한다. */
export function approvalProblem(
  findings: Finding[],
  waived: string[],
  note: string,
): string | null {
  const errors = openErrors(findings);
  if (errors.some((f) => !waived.includes(f.rule_id)))
    return "오류를 고치거나 예외로 허용해야 쓸 수 있습니다";
  if (errors.length > 0 && !note.trim())
    return "예외로 허용하는 사유를 적어 주세요";
  return null;
}

/** 단계의 순서. 색을 맞추기 전에 떨림을 없애고, 맞춘 뒤에 도트를 다듬는다. */
const STEPS = [
  ...["cut", "alpha", "snap", "trim", "scale", "room", "pad"],
  ...["stabilize", "palette", "despeckle", "outline", "dots"],
];

type Part = Node extends infer N
  ? N extends { type: string; params: unknown }
    ? Pick<N, "type" | "params">
    : never
  : never;

/** 이름이 `key`인 단계를 넣거나 바꾼다. `step`이 null이면 뺀다. */
export function withStep(
  recipe: Recipe,
  key: string,
  step: Part | null,
): Recipe {
  const nodes: Node[] = recipe.nodes.filter((n) => n.key !== key);
  if (step) {
    const rank = STEPS.indexOf(key);
    const at = nodes.findIndex((n) => STEPS.indexOf(n.key) > rank);
    const node = { ...step, key, version: 1, inputs: {} } as Node;
    nodes.splice(at < 0 ? nodes.length : at, 0, node);
  }
  return linked({ ...recipe, nodes });
}

/** 단계를 늘어놓은 차례대로 잇는다. */
function linked(recipe: Recipe): Recipe {
  let from = "$input";
  return {
    ...recipe,
    nodes: recipe.nodes.map((n): Node => {
      const inputs = { image: from };
      from = `${n.key}.image`;
      return { ...n, inputs };
    }),
  };
}

const scaled = (recipe: Recipe, change: (p: PixelResize) => PixelResize) => ({
  ...recipe,
  nodes: recipe.nodes.map((n) =>
    n.key === "scale" && n.type === "pixel_resize"
      ? { ...n, params: change(n.params) }
      : n,
  ),
});

/** 격자 맞추기를 넣거나 뺀다. */
export function withSnap(
  recipe: Recipe,
  snap: { cell: number | null } | null,
): Recipe {
  const step = snap && ({ type: "pixel_snap", params: snap } as const);
  // 찾은 도트를 다시 늘리면 칸 크기가 고르지 않게 된다.
  const fit = snap ? "original" : "contain";
  return scaled(withStep(recipe, "snap", step), (p) => ({ ...p, fit }));
}

/** 외곽선을 넣거나 뺀다. 선이 그림 밖으로 나가지 않도록 둘레를 한 도트씩 비운다. */
export function withOutline(
  recipe: Recipe,
  outline: { color: [number, number, number] | null } | null,
): Recipe {
  const had = recipe.nodes.some((n) => n.key === "room");
  const by = Number(had) * 2 - Number(outline !== null) * 2;
  const room = { left: 1, top: 1, right: 1, bottom: 1 };
  const spaced = withStep(
    recipe,
    "room",
    outline && { type: "pad", params: room },
  );
  return scaled(
    withStep(
      spaced,
      "outline",
      outline && { type: "outline", params: outline },
    ),
    (p) => ({
      ...p,
      width: Math.max(1, p.width + by),
      height: Math.max(1, p.height + by),
    }),
  );
}

type Area = { width: number; height: number };
type Whole = Area & { dot: number };

/** 캐릭터처럼 한 칸에 맞추지 않고, 원본 크기를 지키는 것이 보통인 분류. */
export const keepsSize = (category: Category) =>
  ["building", "background", "tile", "ui"].includes(category);

/** 원본과 거의 같으면서 `dot`으로 나누어떨어지는 크기. */
export function wholeSize({ width, height }: Area, dot: number): Whole {
  const snap = (n: number) => Math.max(1, Math.round(n / dot)) * dot;
  return { width: snap(width), height: snap(height), dot };
}

/** 긴 변이 도트 256개쯤 되는 굵기. 옛날 게임 화면과 비슷하다. */
export const suggestDot = ({ width, height }: Area, preset: number) =>
  preset > 1 ? preset : Math.max(2, Math.round(Math.max(width, height) / 256));

/** 둘레를 자르지 않고 그림 전체를 `to` 크기의 도트로 바꾸는 레시피로 고친다. */
export function withWhole(recipe: Recipe, to: Whole): Recipe {
  const outline = recipe.nodes.find((n) => n.type === "outline");
  let next = withOutline(recipe, null);
  for (const key of ["snap", "trim", "pad", "dots"])
    next = withStep(next, key, null);
  const size = { width: to.width / to.dot, height: to.height / to.dot };
  next = scaled(next, (p) => ({
    ...p,
    ...size,
    fit: "stretch",
    align: "center",
  }));
  if (to.dot > 1)
    next = withStep(next, "dots", {
      type: "pixel_resize",
      params: {
        method: "nearest",
        width: to.width,
        height: to.height,
        fit: "stretch",
        align: "center",
      },
    });
  return outline?.type === "outline" ? withOutline(next, outline.params) : next;
}

/** `withWhole`로 만든 레시피면 그 크기. Rust의 `whole_dot`과 같은 규칙이다. */
export function wholeOf(recipe: Recipe): Whole | null {
  if (recipe.nodes.some((n) => ["crop_trim", "model_render"].includes(n.type)))
    return null;
  const small = { width: 0, height: 0 };
  let big: Area | null = null;
  for (const n of recipe.nodes) {
    if (n.type === "pixel_resize" && n.key === "dots") big = n.params;
    else if (n.type === "pixel_resize") Object.assign(small, sizeOf(n.params));
    else if (n.type === "pad") {
      small.width += n.params.left + n.params.right;
      small.height += n.params.top + n.params.bottom;
    }
  }
  if (!small.width) return null;
  const { width, height } = big ?? small;
  return { width, height, dot: Math.round(width / small.width) };
}
const sizeOf = ({ width, height }: Area): Area => ({ width, height });

// ---- 저장하는 작업 순서. 단계의 이름(`key`)은 `STEPS`와 같고 한 번씩만 넣는다.

export const STEP_NAME: Record<string, string> = {
  cut: "배경 지우기",
  alpha: "흐린 곳 정리",
  snap: "도트 칸 맞추기",
  trim: "둘레 자르기",
  scale: "도트로 줄이기",
  room: "둘레 한 칸 비우기",
  pad: "여백 넣기",
  stabilize: "깜빡임 줄이기",
  palette: "색 맞추기",
  despeckle: "튀는 점 지우기",
  outline: "외곽선 두르기",
  dots: "크게 키우기",
  review: "멈추고 확인하기",
};
/** 처음 넣을 때의 값. 둘레를 비우는 단계는 외곽선이, 팔레트는 고른 것이 정한다. */
const FIRST: Record<string, Part> = {
  cut: { type: "background_cut", params: {} },
  alpha: { type: "alpha_clean", params: { threshold: 128, mode: "binary" } },
  snap: { type: "pixel_snap", params: { cell: null } },
  trim: { type: "crop_trim", params: {} },
  scale: {
    type: "pixel_resize",
    params: {
      ...{ method: "nearest", width: 64, height: 64 },
      ...{ fit: "contain", align: "bottom" },
    },
  },
  pad: { type: "pad", params: { left: 4, top: 4, right: 4, bottom: 4 } },
  stabilize: { type: "stabilize", params: { tolerance: 4 } },
  despeckle: { type: "despeckle", params: {} },
  outline: { type: "outline", params: { color: null } },
  dots: {
    type: "pixel_resize",
    params: {
      ...{ method: "nearest", width: 128, height: 128 },
      ...{ fit: "stretch", align: "center" },
    },
  },
  review: { type: "review", params: {} },
};
/** 이 순서에 더 넣을 수 있는 단계. */
export const stepsToAdd = (recipe: Recipe) =>
  // 멈추는 곳은 정해진 자리가 없어 `STEPS`에 넣지 않는다.
  [...STEPS, "review"].filter(
    (k) => k !== "room" && !recipe.nodes.some((n) => n.key === k),
  );

export const newOrder = (): Recipe =>
  ["cut", "alpha", "trim", "scale"].reduce<Recipe>(
    (recipe, key) => withStep(recipe, key, FIRST[key] ?? null),
    { schema_version: 1, preset_revision_id: null, tools: [], nodes: [] },
  );

/** `key`인 단계 앞까지 한 그림의 크기. 주지 않으면 결과의 크기다. 그림마다 다르면 null. */
export function resultSize(recipe: Recipe, key?: string): Area | null {
  let size: Area | null = null;
  for (const n of recipe.nodes) {
    if (n.key === key) break;
    if (n.type === "crop_trim") size = null;
    else if (n.type === "pixel_resize") size = sizeOf(n.params);
    else if (n.type === "pad" && size)
      size = {
        width: size.width + n.params.left + n.params.right,
        height: size.height + n.params.top + n.params.bottom,
      };
  }
  return size;
}

type Small = Area & { dot: number };
/** 크게 키우기 전의 크기와, 도트 하나를 몇 배로 키우는지. */
export function smallOf(recipe: Recipe): Small | null {
  const small = resultSize(recipe, "dots");
  const dots = recipe.nodes.find((n) => n.key === "dots");
  if (!small || dots?.type !== "pixel_resize")
    return small && { ...small, dot: 1 };
  const dot = Math.max(1, Math.round(dots.params.width / small.width));
  return { ...small, dot };
}

/** 여백과 선이 차지하는 자리를 빼고 줄여서, 다 하면 `to`가 되게 한다. */
function settle(recipe: Recipe, to: Small | null): Recipe {
  if (!to) return recipe;
  const taken = resultSize(recipe, "dots");
  const scale = recipe.nodes.find((n) => n.key === "scale");
  if (!taken || scale?.type !== "pixel_resize") return recipe;
  const size = (key: string, old: Area): Area =>
    key === "dots"
      ? { width: to.width * to.dot, height: to.height * to.dot }
      : {
          width: Math.max(1, to.width - taken.width + old.width),
          height: Math.max(1, to.height - taken.height + old.height),
        };
  return {
    ...recipe,
    nodes: recipe.nodes.map((n) =>
      n.type === "pixel_resize"
        ? { ...n, params: { ...n.params, ...size(n.key, n.params) } }
        : n,
    ),
  };
}

/** 단계의 설정을 바꾼다. 여백을 바꿔도 결과의 크기는 그대로다. */
export const setParams = (
  recipe: Recipe,
  key: string,
  params: object,
): Recipe =>
  settle(
    {
      ...recipe,
      nodes: recipe.nodes.map((n) =>
        n.key === key
          ? ({ ...n, params: { ...n.params, ...params } } as Node)
          : n,
      ),
    },
    key === "scale" ? null : smallOf(recipe),
  );

/** 결과의 긴 변을 `side`로 바꾼다. 여백은 같은 비율로 줄고, 선이 지나갈 한 칸은 그대로다. */
export function withResultSize(recipe: Recipe, side: number): Recipe {
  const small = smallOf(recipe);
  if (!small) return recipe;
  const by = side / small.dot / Math.max(small.width, small.height);
  const to = (n: number) => Math.max(1, Math.round(n * by));
  const nodes = recipe.nodes.map((n) => {
    if (n.key !== "pad" || n.type !== "pad") return n;
    const { left, top, right, bottom } = n.params;
    const near = (v: number) => Math.round(v * by);
    const params = {
      ...{ left: near(left), top: near(top) },
      ...{ right: near(right), bottom: near(bottom) },
    };
    return { ...n, params };
  });
  const size = { width: to(small.width), height: to(small.height) };
  return settle({ ...recipe, nodes }, { ...size, dot: small.dot });
}

/** 도트 하나를 몇 배로 키울지 바꾼다. */
export function withDots(recipe: Recipe, dot: number): Recipe {
  const small = smallOf(recipe);
  return small ? settle(recipe, { ...small, dot }) : recipe;
}

/** `at`번째 자리에 단계를 넣는다. */
export function addStep(
  recipe: Recipe,
  key: string,
  at: number,
  palette = "",
): Recipe {
  const next = recipe.nodes[at]?.key;
  const step: Part | undefined =
    key === "palette"
      ? {
          type: "palette_map",
          params: { space: "oklab", palette_revision_id: palette, dither: 0 },
        }
      : FIRST[key];
  if (!step) return recipe;
  let made =
    key === "outline"
      ? withOutline(recipe, { color: null })
      : key === "snap"
        ? withSnap(recipe, { cell: null })
        : withStep(recipe, key, step);
  const node = made.nodes.find((n) => n.key === key);
  const rest = made.nodes.filter((n) => n.key !== key);
  const to = next ? rest.findIndex((n) => n.key === next) : rest.length;
  if (node) made = linked({ ...made, nodes: rest.toSpliced(to, 0, node) });
  const small = smallOf(recipe) ?? { width: 64, height: 64, dot: 1 };
  return settle(made, key === "dots" ? { ...small, dot: 2 } : small);
}

/** 단계를 왼쪽이나 오른쪽으로 `by`칸 옮긴다. */
export function moveStep(recipe: Recipe, key: string, by: number): Recipe {
  const at = recipe.nodes.findIndex((n) => n.key === key);
  const node = recipe.nodes[at];
  if (!node || !recipe.nodes[at + by]) return recipe;
  const nodes = recipe.nodes.toSpliced(at, 1).toSpliced(at + by, 0, node);
  return linked({ ...recipe, nodes });
}

/** 단계를 뺀다. 여백이나 외곽선을 빼도 결과의 크기는 그대로다. */
export function removeStep(recipe: Recipe, key: string): Recipe {
  if (key === "outline")
    return settle(withOutline(recipe, null), smallOf(recipe));
  if (key === "snap") return withSnap(recipe, null);
  if (key === "scale")
    return withStep(withStep(recipe, "scale", null), "dots", null);
  return settle(withStep(recipe, key, null), smallOf(recipe));
}

/** 이 결과를 만든 순서. 그림을 고치는 순서가 아니면 null이고, 다른 그림에 쓸 수 없으면 까닭이 있다. */
export function orderOf(
  recipe: Recipe,
  base: Revision,
): { recipe: Recipe } | { problem: string } | null {
  if (recipe.nodes.some((n) => !(n.key in STEP_NAME) || !isPictureStep(n.type)))
    return null;
  const scale = recipe.nodes.find((n) => n.key === "scale");
  if (
    wholeOf(recipe) &&
    scale?.type === "pixel_resize" &&
    scale.params.fit === "stretch"
  )
    return {
      problem:
        "원본 크기를 지킨 그림은 그림마다 크기가 달라 순서로 저장할 수 없습니다. “고치기”에서 규격에 맞춰 만든 뒤 저장하세요.",
    };
  const cut = base.recipe?.nodes[0]?.type === "background_remove";
  return {
    recipe: {
      ...(cut ? withStep(recipe, "cut", FIRST.cut ?? null) : recipe),
      preset_revision_id: null,
    },
  };
}
const isPictureStep = (type: string) =>
  type === "palette_map" || Object.values(FIRST).some((s) => s.type === type);

/** 순서를 한 줄로 적은 것. 저절로 따라오는 여백은 뺀다. */
export const stepsText = (recipe: Recipe) =>
  recipe.nodes
    .filter((n) => n.type !== "pad")
    .map((n) => {
      const size = n.key === "scale" ? resultSize(recipe) : null;
      return size
        ? `${Math.max(size.width, size.height)}로 줄이기`
        : STEP_NAME[n.key];
    })
    .join(", ");

/** 파일에서 가져온 것을 알리는 말. */
export function unpackedText(u: Unpacked): string {
  const named = (kind: string, list: { name: string }[]) =>
    list.map((one) => `${kind} “${one.name}”`);
  const all = [
    ...named("순서", u.orders),
    ...named("규격", u.presets),
    ...(u.palettes ? [`팔레트 ${u.palettes}개`] : []),
  ];
  return `가져왔습니다: ${all.join(", ")}`;
}

/** `taken`과 겹치지 않는 이름. */
export function freeName(name: string, taken: string[]): string {
  let n = 1;
  const named = () => (n === 1 ? name : `${name} ${n}`);
  while (taken.includes(named())) n++;
  return named();
}

/** 너비와 높이를 모두 나누는 도트 크기. 16보다 굵은 것은 쓸 일이 없다. */
export const dotSizes = ({ width, height }: Area) =>
  Array.from({ length: 16 }, (_, i) => i + 1).filter(
    (n) => n === 1 || (width * height > 0 && !(width % n) && !(height % n)),
  );

/**
 * 규격의 크기를 바꾸고 기준점과 3D의 크기를 같은 비율로 맞춘다. 숫자를 지우고 다시 쓰는 동안에는 크기가
 * 0이나 한 자리가 되므로, 바로 앞의 값이 아니라 고치기 전의 규격 `from`에서 비율을 구한다.
 */
export function resized(
  spec: StylePreset,
  from: StylePreset,
  side: "width" | "height",
  value: number,
): StylePreset {
  const canvas = { ...spec.canvas, [side]: value };
  const at = side === "width" ? "x" : "y";
  const before = from.canvas[side];
  const moved = before
    ? Math.round((from.anchor[at] / before) * value)
    : spec.anchor[at];
  const scale = side === "height" && before ? value / before : null;
  const pixels_per_meter =
    scale === null
      ? spec.camera.pixels_per_meter
      : Math.max(1, Math.round(from.camera.pixels_per_meter * scale));
  return {
    ...spec,
    canvas,
    anchor: { ...spec.anchor, [at]: moved },
    camera: { ...spec.camera, pixels_per_meter },
    pixel_size: dotSizes(canvas).findLast((n) => n <= from.pixel_size) ?? 1,
  };
}

/** 지운 뒤의 알림. 알림을 닫은 뒤에 되살릴 곳도 알려 준다. */
export const deletedText = (count: number) =>
  `에셋 ${count}개를 지웠습니다. 모든 에셋의 상태에서 '지운 것'을 고르면 언제든 되살릴 수 있습니다.`;

/** 다른 프로젝트에서 가져온 뒤의 알림. */
export const sharedText = (made: number, had: number) =>
  made
    ? `에셋 ${made}개를 가져왔습니다${had ? `. ${had}개는 이미 가져온 것입니다` : ""}`
    : "이미 모두 가져온 에셋입니다";

/** 변환을 시작할 리비전. 원본이거나, 프레임으로 나눈 시트거나, SVG를 그리거나 배경을 지운 그림이다. */
export function baseOf(revisions: Revision[], from: Revision): Revision {
  const type = from.recipe?.nodes[0]?.type;
  const starts = ["svg_raster", "background_remove"];
  if (!type || type.startsWith("sheet_") || starts.includes(type)) return from;
  const parent = revisions.find((r) => r.id === from.parent_id);
  return parent ? baseOf(revisions, parent) : from;
}

const PREPARED = [
  "svg_raster",
  "background_remove",
  "reference_align",
  "sheet_split",
  "sheet_unfold",
  "sheet_aseprite",
];
/** 에셋 화면이 묻는 것. 무엇을 만들지, 쓸지. */
export type Ask = "make" | "decide";
/**
 * 에셋을 열면 먼저 물을 것. 이어서 만들 원본인지, 쓸지 정할 결과인지 가린다. `base`는 기본 모델로 등록한 종류다.
 */
export function firstAsk(
  r: Revision,
  review: boolean,
  base: BaseKind | null = null,
  category?: Category,
): Ask {
  if (r.format === "ogg" || isFont(r.format) || (base && r.format === "glb"))
    return "decide";
  if (r.state !== "draft" && (review || r.state !== "in_review"))
    return "decide";
  const start = r.recipe?.nodes[0];
  const type = start?.type ?? "";
  // 타일셋과 이펙트는 대개 이미 다 그린 것이라 나누면 바로 쓴다.
  if (
    start?.type === "sheet_split" &&
    (start.params.tiles || category === "vfx")
  )
    return "decide";
  // 텍스처까지 만든 모델은 모델째 게임에 넣으려는 것이고, 면을 다시 짠 것은 사람이 먼저 보아야 한다.
  if (type === "model_texture" || type === "model_retopo") return "decide";
  return r.origin === "original" || isModel(r.format) || PREPARED.includes(type)
    ? "make"
    : "decide";
}

/** 이펙트를 게임에서 어떻게 보여 주기로 했는지. */
export const effectText = ({ effect }: Pick<SheetMeta, "effect">) =>
  effect
    ? `${effect.blend === "add" ? "빛나게" : "보통으로"} 겹치고 ${effect.looped ? "계속 되풀이합니다" : "한 번만 보여 줍니다"}.`
    : "겹치는 방법과 속도를 정하면 게임에서도 그대로 보입니다.";

/** 묶기 전에 알릴 점. 번호가 빠졌거나 크기가 다르면 움직임이 어긋난다. */
export function sequenceNotes(
  rows: Pick<AssetRow, "name" | "width" | "height">[],
): string[] {
  const notes: string[] = [];
  const parts = rows.map((r) => /^(.*?)(\d+)$/.exec(r.name));
  const prefix = parts[0]?.[1];
  if (parts.every((p) => p && p[1] === prefix)) {
    const found = new Set(parts.map((p) => Number(p?.[2])));
    const low = Math.min(...found);
    const missing: number[] = [];
    // 번호가 띄엄띄엄 멀면 연속한 프레임이 아니다.
    if (Math.max(...found) - low < rows.length * 2)
      for (let n = low; n <= Math.max(...found); n++)
        if (!found.has(n)) missing.push(n);
    if (missing.length)
      notes.push(`빠진 번호가 있습니다: ${missing.join(", ")}`);
  }
  if (new Set(rows.map((r) => `${r.width}x${r.height}`)).size > 1)
    notes.push(
      "그림의 크기가 서로 다릅니다. 칸은 가장 큰 그림에 맞추고 왼쪽 위부터 놓습니다.",
    );
  return notes;
}

export const squareColumns = (n: number) => Math.ceil(Math.sqrt(n));

/** 정사각형 칸으로 나누어떨어지는 가장 큰 크기. */
export function cellGuess(width: number, height: number) {
  const gcd = (a: number, b: number): number => (b ? gcd(b, a % b) : a);
  const side = gcd(width, height);
  return { width: side, height: side };
}

/** 시트의 칸 수. 나누어떨어지지 않으면 null이다. */
export function gridSize(
  width: number,
  height: number,
  cell: { width: number; height: number; margin: number; spacing: number },
): { columns: number; lines: number } | null {
  const cells = (side: number, one: number) => {
    const n =
      (side - cell.margin * 2 + cell.spacing) / (one + cell.spacing || 1);
    return one > 0 && n >= 1 && Number.isInteger(n) ? n : 0;
  };
  const [columns, lines] = [
    cells(width, cell.width),
    cells(height, cell.height),
  ];
  return columns && lines ? { columns, lines } : null;
}

/**
 * 타일의 칸 수와 끝에 남는 픽셀. 한 칸이 안 되는 끝은 뺀다. Rust의 `atlas::split`, `tiles::check`와 같은 규칙이다.
 */
export function tileGrid(
  width: number,
  height: number,
  cell: Area & { margin: number; spacing: number },
) {
  const { margin, spacing } = cell;
  const cells = (side: number, one: number) => {
    const n = Math.floor((side - margin + spacing) / (one + spacing || 1));
    if (one < 1 || n < 1) return null;
    const rest = side - margin - n * (one + spacing) + spacing;
    return { n, rest: rest > Math.max(margin, spacing) ? rest - margin : 0 };
  };
  const [x, y] = [cells(width, cell.width), cells(height, cell.height)];
  return x && y
    ? { columns: x.n, lines: y.n, right: x.rest, bottom: y.rest }
    : null;
}

/** 타일셋이면 타일 하나의 크기. 종류가 타일이고 모든 칸의 크기가 같아야 한다. */
export function tileSize(
  category: Category,
  sheet: SheetMeta | null | undefined,
): Area | null {
  const first = sheet?.frames[0];
  const even = sheet?.frames.every(
    (f) => f.width === first?.width && f.height === first.height,
  );
  return category === "tile" && first && even ? sizeOf(first) : null;
}

/** 타일을 바꿀 때 쓸 도트 크기. 맵의 칸이 달라지지 않게 타일의 크기를 나누어떨어지게 하는 것만 고른다. */
export function tileDot(tile: Area, preset: number): number {
  const side = Math.max(tile.width, tile.height);
  let dot = Math.max(preset, Math.round(side / 64), 1);
  while (!splitsTile(tile, dot)) dot--;
  return dot;
}
export const splitsTile = ({ width, height }: Area, dot: number) =>
  width % dot === 0 && height % dot === 0;

const DIRECTIONS = "S SSE SE ESE E ENE NE NNE N NNW NW WNW W WSW SW SSW".split(
  " ",
) as Direction[];

/** 카메라의 방위각. 대상의 앞이 0이고 대상의 왼쪽(얼굴이 화면 왼쪽을 향한다)으로 돈다. */
export const azimuthOf = (d: Direction) =>
  ((16 - DIRECTIONS.indexOf(d)) % 16) * 22.5;
export const sideAt = (azimuth: number) =>
  DIRECTIONS[(16 - Math.round(azimuth / 22.5)) % 16] ?? "S";
/** 이름에 적힌 방향. 모르면 null이고 사용자가 고른다. */
export function guessSide(name: string): Direction | null {
  const has = (en: string, ko: string) =>
    new RegExp(`(?<![a-z])(${en})(?![a-z])|${ko}`, "i").test(name);
  const face = has("front", "앞|정면") ? "S" : has("back|rear", "뒤|뒷") && "N";
  const side = has("left", "왼") ? "W" : has("right", "오른") && "E";
  return (((face || "") + (side || "")) as Direction) || null;
}

/** 묶음에서 살펴볼 곳. 여러 그림에 같은 말을 할 때는 방향을 모아 한 번만 한다. */
export function setNotes(findings: Finding[]) {
  const notes: { sides: string[]; message: string }[] = [];
  for (const f of findings) {
    const sides = (f.evidence.azimuths as number[]).map(
      (a) => SIDE[sideAt(a)] ?? "",
    );
    const same = notes.find((n) => n.message === f.message);
    if (same) same.sides.push(...sides);
    else notes.push({ sides, message: f.message });
  }
  return notes;
}

const sideNames = (azimuths: number[]) =>
  azimuths.map((a) => SIDE[sideAt(a)] ?? "").join(", ");
/** Tripo에 올릴 그림. `upload`는 올리는 순서대로 놓인 방위각이다. */
export function uploadText(upload: number[]) {
  if (!upload.length) return "아직 Tripo에 올릴 수 없습니다";
  return `Tripo에 올릴 그림 ${upload.length}장: ${sideNames(upload)}`;
}
/** 받은 모델이 어떤 그림으로 언제 만들어졌는지. */
export const receivedText = (r: Received) =>
  `"${r.set_name}" 묶음의 ${sideNames(r.handoff.views.map((v) => v.azimuth_deg))} 그림으로 ${r.made_on}에 만들었습니다. ${PLAN[r.plan]}`;
/** 그림에서 3D 모델까지 가는 순서. 세 번째는 앱 밖에서 한다. */
export const SET_STEPS = [
  "그림 맞추기",
  "폴더에 담기",
  "Tripo에서 만들기",
  "받은 모델 넣기",
];
export const setReady = (set: ReferenceSet) =>
  set.views.length > 0 && set.views.every((v) => v.aligned);
/** 묶음이 어디까지 왔는지. 다 했으면 순서의 수와 같다. */
export function setStep(set: ReferenceSet) {
  if (!setReady(set)) return 0;
  if (set.made.length) return SET_STEPS.length;
  return set.handoffs.length ? 2 : 1;
}
/** 언제 몇 장을 내보냈는지. */
export const sentText = (h: Handoff) =>
  `${new Date(h.created_at).toLocaleString("ko", { dateStyle: "medium", timeStyle: "short" })}에 넣은 그림 ${h.views.length}장`;

/** 이보다 어긋난 그림은 그 방향으로 치지 않는다. */
const NEAR = 15;
/**
 * 빙 돌려 찍은 영상에서 `front`번째 그림을 앞으로 놓았을 때, 영상이 도는 쪽으로 `want`도에 가장 가까운 쓸 만한
 * 그림. `span`은 영상이 도는 각도다. 가까운 것이 없으면 null이다.
 */
export function frameAt(
  frames: TurnFrame[],
  front: number,
  span: number,
  want: number,
): number | null {
  const start = frames[front]?.azimuth_deg ?? 0;
  let best: number | null = null;
  let least = NEAR;
  frames.forEach((f, i) => {
    if (f.verdict !== "good") return;
    const turned = ((f.azimuth_deg - start) * span) / 360 - want;
    const off = Math.abs(((((turned + 180) % 360) + 360) % 360) - 180);
    if (off < least) [best, least] = [i, off];
  });
  return best;
}
/** 앞모습을 고르기 좋게 고르게 뽑은 그림. */
export function frontChoices(frames: TurnFrame[], count: number): number[] {
  const all = Array.from({ length: count }, (_, i) =>
    frameAt(frames, 0, 360, (i * 360) / count),
  );
  return [...new Set(all.filter((i) => i !== null))].sort((a, b) => a - b);
}
/** 앞모습에서 90도 돈 그림. `ahead`면 영상이 도는 쪽이다. */
export function sideFrame(frames: TurnFrame[], front: number, span: number) {
  for (const ahead of [true, false]) {
    const frame = frameAt(frames, front, span, ahead ? 90 : 270);
    if (frame !== null) return { frame, ahead };
  }
  return null;
}
/** 방향마다 놓을 그림. `toLeft`면 영상이 도는 쪽이 대상의 왼쪽이다. */
export function turnViews(
  frames: TurnFrame[],
  front: number,
  span: number,
  toLeft: boolean,
  count: 4 | 8,
): { side: Direction; frame: number | null }[] {
  return directions(count).map((side) => {
    const at = azimuthOf(side);
    const want = toLeft ? at : (360 - at) % 360;
    return { side, frame: frameAt(frames, front, span, want) };
  });
}
/** `from`에서 앞이나 뒤로 가장 가까운 쓸 만한 그림. 끝에서는 처음으로 돌아간다. */
export function nextFrame(frames: TurnFrame[], from: number, by: 1 | -1) {
  const n = frames.length;
  for (let i = 1; i < n; i++) {
    const at = (from + by * i + n * i) % n;
    if (frames[at]?.verdict === "good") return at;
  }
  return from;
}
/** 영상에서 몇 장을 보고 무엇을 뺐는지. */
export function turnSummary(frames: TurnFrame[]): string {
  const many = (verdict: TurnVerdict) =>
    frames.filter((f) => f.verdict === verdict).length;
  const out = [
    ["흐린 그림", many("blurred")],
    ["모양이나 밝기가 튀는 그림", many("distorted")],
    ["똑같은 그림", many("duplicate")],
  ].filter(([, n]) => n);
  const seen = `그림 ${frames.length}장을 살펴보았습니다.`;
  if (!out.length) return seen;
  return `${seen} ${out.map(([what, n]) => `${what} ${n}장`).join(", ")}은 뺐습니다.`;
}

/** 묶음에 놓을 그림. `side`가 비면 아직 고르지 않은 것이고 `-`면 넣지 않는다. */
export type Placed = Omit<ReferenceView, "azimuth_deg" | "aligned"> & {
  side: Direction | "" | "-";
};
/** 묶음의 그림에 고른 에셋을 더한다. 이미 있는 에셋은 그 자리에서 새 그림으로 바꾼다. */
export function placeAll(views: ReferenceView[], rows: AssetRow[]): Placed[] {
  const placed: Placed[] = views.map((v) => ({
    ...v,
    side: sideAt(v.azimuth_deg),
  }));
  for (const r of rows) {
    const at = placed.findIndex((p) => p.asset_id === r.id);
    placed.splice(at < 0 ? placed.length : at, 1, {
      ...r,
      asset_id: r.id,
      // 도트로 줄이기 전의 그림이라야 모양을 알아볼 수 있다.
      revision_id: r.base_id,
      width: r.width ?? 0,
      height: r.height ?? 0,
      side: placed[at]?.side ?? guessSide(r.name) ?? "",
    });
  }
  return placed;
}
/** 묶음을 저장할 수 없는 이유. */
export function placeNote(placed: Placed[]): string | null {
  if (placed.some((p) => p.side === "")) return "그림마다 방향을 고르세요.";
  const sides = placed.map((p) => p.side).filter((s) => s !== "-");
  const twice = sides.find((s, i) => sides.indexOf(s) !== i);
  if (twice)
    return `'${SIDE[twice]}'을 고른 그림이 둘입니다. 한 방향에는 하나만 넣을 수 있습니다.`;
  return sides.length ? null : "넣을 그림이 없습니다.";
}

/** 앞을 보는 S에서 시작해 `count`개로 고르게 나눈 방향. */
export const directions = (count: 4 | 8 | 16): Direction[] =>
  DIRECTIONS.filter((_, i) => i % (16 / count) === 0);

/** 정사각형 캐릭터 규격. 키 1.7m인 캐릭터가 다 들어가고 발밑이 아래에서 1/10쯤에 놓인다. 비스듬히 위에서 보면
 * 키는 짧아지고 앞으로 내민 발은 더 아래로 내려오므로 발밑을 조금 올린다. */
const character = (
  side: number,
  elevation_deg: number,
  faces: Direction[],
): StylePreset => ({
  schema_version: 1,
  canvas: { width: side, height: side },
  pixel_size: 1,
  palette_revision_id: null,
  alpha: { threshold: 128, mode: "binary" },
  scale: { method: "nearest" },
  camera: {
    projection: "orthographic",
    elevation_deg,
    pixels_per_meter: side / 2,
  },
  directions: faces,
  anchor: {
    kind: "ground_center",
    x: side / 2,
    y: Math.round((side * (elevation_deg > 0 ? 108 : 116)) / 128),
  },
  animation: { fps: 12, name_pattern: "{asset}_{action}_{dir}_{frame:02}" },
  max_triangles: null,
});

/** 처음 쓰는 사람이 그대로 고를 수 있는 규격. 첫 번째가 기본값이다. */
export const READY: [ReadyPreset, ...ReadyPreset[]] = [
  {
    name: "캐릭터 128",
    about:
      "가장 무난합니다. 가로세로 128픽셀이고, 3D는 비스듬히 위에서 8방향으로 그립니다.",
    spec: character(128, 35.264, directions(8)),
  },
  {
    name: "작은 캐릭터 64",
    about:
      "옛날 게임처럼 도트가 굵습니다. 가로세로 64픽셀이고, 3D는 비스듬히 위에서 8방향으로 그립니다.",
    spec: character(64, 35.264, directions(8)),
  },
  {
    name: "옆모습 캐릭터 128",
    about:
      "옆으로 걷고 뛰는 게임에 맞습니다. 가로세로 128픽셀이고, 3D는 옆에서 오른쪽과 왼쪽만 그립니다.",
    spec: character(128, 0, ["E", "W"]),
  },
];
type ReadyPreset = { name: string; about: string; spec: StylePreset };

/** 아직 저장하지 않은 준비된 규격. 저장한 것은 저장한 규격으로 보인다. */
export const readyPresets = (saved: string[]) =>
  READY.filter((r) => !saved.includes(r.name));

/** `동작 방향 프레임수`를 한 줄에 하나씩 읽는다. 잘못되면 이유를 돌려준다. */
export function parseRows(text: string): SheetRow[] | string {
  const rows: SheetRow[] = [];
  for (const line of text.split("\n").filter((l) => l.trim())) {
    const words = line.trim().split(/\s+/);
    const last = words.at(-1) ?? "";
    const frames =
      words.length > 1 && /^\d+$/.test(last) ? Number(words.pop()) : null;
    const direction =
      words.length > 1
        ? DIRECTIONS.find((d) => d === words[1]?.toUpperCase())
        : undefined;
    const [action] = words;
    if (!action || words.length > (direction ? 2 : 1))
      return `"${line.trim()}"을 읽을 수 없습니다. 방향은 ${DIRECTIONS.join(", ")} 중 하나입니다.`;
    rows.push({ action, direction: direction ?? null, frames });
  }
  return rows;
}

export const ZOOMS = [1, 2, 4, 8, 16];
/** 칸에 다 들어가는 가장 큰 배율. 1배로도 넘치면 1배다. */
export const fitZoom = (paneW: number, paneH: number, w: number, h: number) =>
  ZOOMS.findLast((z) => w * z <= paneW && h * z <= paneH) ?? 1;

/** 구간 하나를 한 번 재생할 때 보여 주는 프레임의 차례. 왕복은 양 끝을 두 번 보여 주지 않는다. */
export function playOrder({ from, to, direction }: Omit<SheetTag, "name">) {
  const up = Array.from({ length: to - from + 1 }, (_, i) => from + i);
  const down = up.toReversed();
  switch (direction) {
    case "forward":
      return up;
    case "reverse":
      return down;
    case "pingpong":
      return [...up, ...down.slice(1, -1)];
    case "pingpong_reverse":
      return [...down, ...up.slice(1, -1)];
  }
}

type Pair = [width: number, height: number];
/**
 * 그림을 칸에 가득 키우는 배율. 화면의 화소로 정수배라야 도트가 고르게 보인다.
 * 칸보다 큰 그림은 줄여서 다 보여 준다.
 */
export function enlarge([w, h]: Pair, [paneW, paneH]: Pair, ratio: number) {
  const most = Math.min(paneW / w, paneH / h) * ratio;
  return (most >= 1 ? Math.floor(most) : most) / ratio;
}

/** 방향키를 누른 뒤의 위치. 다른 키면 null이다. */
export function moveFocus(
  at: number,
  key: string,
  columns: number,
  total: number,
): number | null {
  const last = total - 1;
  switch (key) {
    case "ArrowRight":
      return Math.min(at + 1, last);
    case "ArrowLeft":
      return Math.max(at - 1, 0);
    case "ArrowDown":
      return Math.min(at + columns, last);
    case "ArrowUp":
      return at < columns ? at : at - columns;
    case "Home":
      return 0;
    case "End":
      return last;
    default:
      return null;
  }
}

/** 이 이름 때문에 난 오류인지. Rust가 `이름` 또는 `이름: 이유`로 알려 준다. */
export const errorAt = (e: AppError, path: string | null) =>
  e.code === "EXPORT_PATH_INVALID" &&
  path !== null &&
  (e.detail === path || (e.detail?.startsWith(`${path}: `) ?? false));

/** 무엇을 읽지 못했는지는 자세한 내용에만 있다. 다른 오류의 자세한 내용은 개발용이라 뺀다. */
export const notice = (e: AppError) =>
  e.detail &&
  [
    "PARTLY_SUPPORTED",
    "FORMAT_UNSUPPORTED",
    "SIDECAR_MISSING",
    "ARCHIVE_UNSAFE",
  ].includes(e.code)
    ? `${e.message}: ${e.detail}`
    : e.message;

/** 쉼표로 나눠 적은 태그. 한글은 완성된 글자로 맞춘다. */
export const parseTags = (text: string): string[] => [
  ...new Set(
    text
      .normalize("NFC")
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean),
  ),
];

/** 줄이 너무 많으면 볼 필요가 있는 것부터 `limit`개만 고른다. 고른 줄의 순서는 그대로다. */
export function mostUseful(
  count: number,
  limit: number,
  needsLook: (index: number) => boolean,
): number[] {
  const all = Array.from({ length: count }, (_, i) => i);
  if (count <= limit) return all;
  const first = all.filter(needsLook).slice(0, limit);
  const rest = all.filter((i) => !needsLook(i)).slice(0, limit - first.length);
  return [...first, ...rest].sort((a, b) => a - b);
}
