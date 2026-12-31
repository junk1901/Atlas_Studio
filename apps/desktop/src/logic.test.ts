import { describe, expect, test } from "vitest";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { BaseMesh } from "./bindings/BaseMesh";
import type { Finding } from "./bindings/Finding";
import type { ImportReport } from "./bindings/ImportReport";
import type { Job } from "./bindings/Job";
import type { JobItem } from "./bindings/JobItem";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Recipe } from "./bindings/Recipe";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { Revision } from "./bindings/Revision";
import type { SheetTag } from "./bindings/SheetTag";
import type { SoundEdit } from "./bindings/SoundEdit";
import type { TurnFrame } from "./bindings/TurnFrame";
import type { Unpacked } from "./bindings/Unpacked";
import { modelUrl } from "./ipc";
import {
  AS_IS,
  addParts,
  addStep,
  adjusted,
  adjustOf,
  approvalProblem,
  attachedTo,
  attachPicks,
  audioText,
  azimuthOf,
  BODY,
  baseNext,
  baseOf,
  bodyShape,
  categoriesFor,
  cellGuess,
  characterPlan,
  clipOf,
  comparable,
  directions,
  dotSizes,
  drawable,
  editText,
  effectText,
  elapsedText,
  enlarge,
  errorAt,
  findingSummary,
  firstAsk,
  fitSource,
  fitted,
  fitZoom,
  fontFacts,
  fontTerms,
  freeName,
  frontChoices,
  gridSize,
  guessKind,
  guessSide,
  guessSlot,
  heightOf,
  hints,
  isSound,
  jobProgress,
  jobStatus,
  jobTitle,
  kindOf,
  loudPart,
  type ModelPart,
  makeable,
  measuredText,
  modelFacts,
  money,
  mostUseful,
  motionPicks,
  moveFocus,
  moveStep,
  newOrder,
  nextFrame,
  onlyMade,
  orderOf,
  overlap,
  type Placed,
  parseRows,
  parseTags,
  partsOf,
  peaksOf,
  placeAll,
  placeNote,
  placePart,
  playOrder,
  quickFit,
  READY,
  readyPresets,
  receivedText,
  reduceGoals,
  reduceSource,
  removeStep,
  repeatOf,
  resized,
  resultSize,
  retopoGoal,
  retopoSource,
  retryLabel,
  revisionName,
  rowStatus,
  sequenceNotes,
  serviceTerms,
  setNotes,
  setStep,
  sharedText,
  shownModel,
  sideAt,
  sideFrame,
  sliceProblem,
  soundProblem,
  stepAt,
  stepsText,
  stepsToAdd,
  stepText,
  suggestDot,
  tagNames,
  tileDot,
  tileGrid,
  tileSize,
  timeAgo,
  tripoTerms,
  turnSummary,
  turnViews,
  unpackedText,
  unseen,
  uploadText,
  videoText,
  wholeOf,
  wholeSize,
  withOutline,
  withResultSize,
  withSnap,
  withStep,
  withWhole,
} from "./logic";

const row: AssetRow = {
  id: "a",
  name: "투수",
  category: "character",
  rights: "cleared",
  created_at: 0,
  revision_count: 1,
  base_id: "o",
  revision_id: "r",
  state: "draft",
  format: "png",
  size: 100,
  width: 10,
  height: 10,
  tags: [],
};
const job: Job = {
  id: "j",
  kind: "import",
  state: "running",
  project_id: null,
  total: 50,
  succeeded: 48,
  failed: 2,
  created_at: 0,
  finished_at: null,
};
const finding: Finding = {
  rule_id: "palette.outside",
  rule_version: 1,
  severity: "error",
  message: "팔레트에 없는 색이 있습니다",
  evidence: { count: 14, first: [52, 31] },
};

describe("에셋 상태 문구", () => {
  test("최신 결과의 상태를 쓴다", () => {
    expect(rowStatus(row)).toBe("원본");
    expect(rowStatus({ ...row, state: "in_review" })).toBe("확인 전");
    expect(rowStatus({ ...row, state: "approved" })).toBe("쓰기로 함");
    expect(rowStatus({ ...row, state: "rejected" })).toBe("쓰지 않기로 함");
  });
  test("쓰기로 했어도 권리 문제를 함께 알린다", () => {
    const approved = { ...row, state: "approved" } as const;
    expect(rowStatus({ ...approved, rights: "unknown" })).toBe(
      "쓰기로 함, 출처 확인 필요",
    );
    expect(rowStatus({ ...approved, rights: "restricted" })).toBe(
      "쓰기로 함, 사용 제한",
    );
  });
  test("변환할 수 없는 파일은 원본이라고 하지 않는다", () => {
    const file = { ...row, width: null, height: null };
    expect(rowStatus({ ...file, format: "psd" })).toBe("보관만");
    expect(rowStatus({ ...file, format: "gpl", category: "palette" })).toBe(
      "팔레트",
    );
    expect(rowStatus({ ...file, format: "hex" })).toBe("팔레트");
  });
  test("3D 파일은 모델이라고 한다", () => {
    const file = { ...row, width: null, height: null };
    for (const format of ["glb", "gltf", "fbx", "obj"])
      expect(rowStatus({ ...file, format })).toBe("3D 모델");
    // 정보는 읽지 못하지만 GLB로 바꿀 수 있다.
    expect(rowStatus({ ...file, format: "blend" })).toBe("3D 모델");
    expect(kindOf({ ...file, format: "blend" })).toBe("3D");
    const glb = { ...file, format: "glb", rights: "unknown" } as const;
    expect(rowStatus({ ...glb, state: "rejected" })).toBe("쓰지 않기로 함");
    expect(rowStatus({ ...glb, state: "approved" })).toBe(
      "쓰기로 함, 출처 확인 필요",
    );
  });
  test("OGG로 바꾼 소리는 그림처럼 상태를 보여 준다", () => {
    const file = { ...row, width: null, height: null };
    const ogg = { ...file, format: "ogg", state: "in_review" } as const;
    expect(rowStatus({ ...file, format: "mp3" })).toBe("원본");
    expect(rowStatus({ ...ogg, revision_count: 2 })).toBe("확인 전");
    // 받은 OGG도 고칠 수 있고, 그대로 쓸 수도 있다.
    expect(rowStatus({ ...file, format: "ogg" })).toBe("원본");
    for (const format of ["wav", "mp3", "m4a", "flac", "ogg"])
      expect(isSound(format)).toBe(true);
    expect(isSound(row.format)).toBe(false);
  });
  test("소리의 정보를 읽기 좋게 쓴다", () => {
    const text = (duration_ms: number, channels: number) =>
      audioText({ duration_ms, channels, sample_rate: 44100 });
    expect(text(1204, 2)).toBe("1.2초, 스테레오, 44,100Hz");
    expect(text(125_000, 1)).toBe("2분 5초, 모노, 44,100Hz");
    expect(text(59_960, 6)).toBe("1분 0초, 6채널, 44,100Hz");
  });
});

describe("소리 고치기", () => {
  const sound = (from: number, to: number) => {
    const s = new Float32Array(1000);
    for (let i = from; i < to; i++) s[i] = i % 2 ? 0.25 : -0.5;
    return s;
  };
  test("파형은 가장 큰 곳이 칸을 채우게 그린다", () => {
    expect(peaksOf([sound(500, 1000)], 4)).toEqual([0, 0, 1, 1]);
    expect(peaksOf([sound(0, 250), sound(500, 750)], 4)).toEqual([1, 0, 1, 0]);
    expect(peaksOf([new Float32Array(8)], 2)).toEqual([0, 0]);
    expect(peaksOf([new Float32Array(1)], 4)).toHaveLength(4);
  });
  test("앞뒤의 조용한 곳을 찾는다", () => {
    // 1초에 1000표본. 소리가 끊기지 않게 앞뒤로 10ms씩 남긴다.
    expect(loudPart([sound(200, 700)], 1000)).toEqual([190, 710]);
    expect(loudPart([sound(5, 1000)], 1000)).toEqual([0, 1000]);
    expect(loudPart([new Float32Array(10)], 1000)).toBe(null);
  });
  const edit = {
    start_ms: 0,
    end_ms: null,
    fade_in_ms: 0,
    fade_out_ms: 0,
    loudness: null,
    loop_ms: null,
  };
  test("할 수 없는 것은 바꾸기 전에 알린다", () => {
    const at = (more: Partial<SoundEdit>) =>
      soundProblem({ ...edit, ...more }, 1000);
    expect(at({})).toBe(null);
    expect(at({ start_ms: 200, end_ms: 700 })).toBe(null);
    for (const wrong of [
      { start_ms: 700, end_ms: 700 },
      { end_ms: 1001 },
      { start_ms: 1000 },
      { start_ms: 500, fade_in_ms: 300, fade_out_ms: 201 },
    ])
      expect(at(wrong)).not.toBe(null);
  });
  test("반복할 소리의 끝을 겹치는 시간은 소리의 길이를 넘지 않는다", () => {
    expect(overlap("none", 1000)).toBe(null);
    expect(overlap("tight", 1000)).toBe(10);
    expect(overlap("soft", 9000)).toBe(1000);
    expect(overlap("soft", 1000)).toBe(250);
    expect([null, 10, 250].map(repeatOf)).toEqual(["none", "tight", "soft"]);
  });
  test("무엇을 고쳤는지 말로 적는다", () => {
    expect(editText(edit)).toBe("");
    expect(editText({ ...edit, start_ms: 120, end_ms: 800 })).toBe(
      "0.12초부터 0.8초까지 자름",
    );
    expect(
      editText({ ...edit, start_ms: 120, loudness: -18, loop_ms: 10 }),
    ).toBe("0.12초부터 자름, 크기 맞춤, 반복");
    expect(editText({ ...edit, end_ms: 800, fade_out_ms: 100 })).toBe(
      "0.8초까지 자름, 서서히 작아짐",
    );
  });
});

describe("순서 안내", () => {
  test("화면과 에셋의 상태로 지금 순서를 안다", () => {
    expect(stepAt("import", null)).toBe("import");
    expect(stepAt("share", null)).toBe("import");
    expect(stepAt("generate", null)).toBe("make");
    expect(stepAt("sets", null)).toBe("make");
    expect(stepAt("export", null)).toBe("export");
    expect(stepAt("asset", "draft")).toBe("make");
    expect(stepAt("asset", "in_review")).toBe("check");
    expect(stepAt("asset", "approved")).toBe("check");
    expect(stepAt("library", "draft")).toBe("make");
    expect(stepAt("library", "in_review")).toBe("check");
  });
  test("이미 가져온 에셋은 빼고 센다", () => {
    expect(sharedText(3, 0)).toBe("에셋 3개를 가져왔습니다");
    expect(sharedText(2, 1)).toBe(
      "에셋 2개를 가져왔습니다. 1개는 이미 가져온 것입니다",
    );
    expect(sharedText(0, 2)).toBe("이미 모두 가져온 에셋입니다");
  });
  test("순서와 상관없는 화면에서는 아무것도 짚지 않는다", () => {
    for (const at of ["home", "jobs", "settings", "library", "asset"])
      expect(stepAt(at, null)).toBeNull();
    expect(stepAt("library", "rejected")).toBeNull();
  });
  test("방향을 이름에서 짐작한다", () => {
    const guess: [string, string | null][] = [
      ["girl_front", "S"],
      ["소녀 뒷모습", "N"],
      ["Left", "W"],
      ["앞 오른쪽", "SE"],
      ["back-left 2", "NW"],
      ["background", null],
      ["옆모습", null],
    ];
    for (const [name, side] of guess) expect(guessSide(name)).toBe(side);
  });
  test("방위각은 대상의 앞에서 대상의 왼쪽으로 돈다", () => {
    expect(["S", "W", "N", "E", "SW"].map((d) => azimuthOf(d as "S"))).toEqual([
      0, 90, 180, 270, 45,
    ]);
    expect([0, 90, 315].map(sideAt)).toEqual(["S", "W", "SE"]);
  });
  test("묶음에 그림을 더하고 같은 에셋은 새 그림으로 바꾼다", () => {
    const view = { ...row, asset_id: "a", azimuth_deg: 90, revision_id: "old" };
    const more = { ...row, id: "b", name: "투수 앞", base_id: "b1" };
    const placed = placeAll(
      [{ ...view, width: 1, height: 1, aligned: true }],
      [{ ...row, base_id: "new" }, more],
    );
    expect(placed.map((p) => [p.asset_id, p.revision_id, p.side])).toEqual([
      ["a", "new", "W"],
      ["b", "b1", "S"],
    ]);
    expect(placeNote(placed)).toBeNull();
    const [first, second] = placed as [Placed, Placed];
    expect(placeNote([first, { ...second, side: "" }])).toContain("고르세요");
    expect(placeNote([first, { ...second, side: "W" }])).toContain("왼쪽");
    const none = [first, second].map((p) => ({ ...p, side: "-" as const }));
    expect(placeNote(none)).not.toBeNull();
  });
  test("무엇인가로 만들 수 있는 원본만 권한다", () => {
    const file = { ...row, width: null, height: null };
    expect(makeable(row)).toBe(true);
    for (const format of ["glb", "fbx", "mp3"])
      expect(makeable({ ...file, format })).toBe(true);
    for (const format of ["gpl", "tmx", "ogg"])
      expect(makeable({ ...file, format })).toBe(false);
  });
  test("종류를 짧게 적는다", () => {
    const file = { ...row, width: null, height: null };
    const kinds = [
      row,
      ...["glb", "ogg", "hex", "tmx"].map((format) => ({ ...file, format })),
    ];
    expect(kinds.map(kindOf)).toEqual(["2D", "3D", "소리", "색", "파일"]);
    expect(kindOf({ ...file, format: "mp4" })).toBe("영상");
    expect(rowStatus({ ...file, format: "webm" })).toBe("영상");
  });
  test("만들 차례인지 쓸지 정할 차례인지 안다", () => {
    const made = (type: string | null, more: object = {}) =>
      ({
        origin: type ? "derived" : "original",
        state: type ? "in_review" : "draft",
        format: "png",
        recipe: type ? { nodes: [{ type }] } : null,
        ...more,
      }) as unknown as Revision;
    // 원본, 모델, 바꿀 준비만 한 그림은 이어서 만든다.
    expect(firstAsk(made(null), false)).toBe("make");
    expect(firstAsk(made("background_remove"), false)).toBe("make");
    expect(firstAsk(made("reference_align"), false)).toBe("make");
    expect(firstAsk(made("sheet_unfold"), false)).toBe("make");
    expect(firstAsk(made("model_normalize", { format: "glb" }), false)).toBe(
      "make",
    );
    expect(firstAsk(made("model_texture", { format: "glb" }), false)).toBe(
      "decide",
    );
    // 다 만든 것은 쓸지 묻는다.
    for (const type of ["alpha_clean", "model_render", "sheet_pack"])
      expect(firstAsk(made(type), false)).toBe("decide");
    expect(firstAsk(made("ogg_encode", { format: "ogg" }), false)).toBe(
      "decide",
    );
    // 확인하러 열었거나 이미 정한 것, 바꿀 것이 없는 OGG도 그렇다.
    expect(firstAsk(made("background_remove"), true)).toBe("decide");
    expect(firstAsk(made(null, { state: "approved" }), false)).toBe("decide");
    expect(firstAsk(made(null, { format: "ogg" }), false)).toBe("decide");
    // 기본 모델은 그림을 만들려는 것이 아니다. BLEND는 GLB로 바꾸는 것이 먼저다.
    const glb = made("model_normalize", { format: "glb" });
    expect(firstAsk(glb, false, "body")).toBe("decide");
    expect(firstAsk(made(null, { format: "glb" }), false, "body")).toBe(
      "decide",
    );
    expect(firstAsk(made(null, { format: "blend" }), false, "body")).toBe(
      "make",
    );
  });
  test("묶음의 같은 말은 방향을 모아 한 번만 한다", () => {
    const finding = (message: string, ...azimuths: number[]) => ({
      rule_id: "",
      rule_version: 1,
      severity: "warn" as const,
      message,
      evidence: { azimuths },
    });
    expect(
      setNotes([
        finding("작습니다", 0),
        finding("작습니다", 90),
        finding("서로 다릅니다", 90, 270),
      ]),
    ).toEqual([
      { sides: ["앞", "왼쪽"], message: "작습니다" },
      { sides: ["왼쪽", "오른쪽"], message: "서로 다릅니다" },
    ]);
  });
  test("Tripo에 올릴 그림을 올리는 순서대로 적는다", () => {
    expect(uploadText([0, 90, 270])).toBe(
      "Tripo에 올릴 그림 3장: 앞, 왼쪽, 오른쪽",
    );
    expect(uploadText([355])).toBe("Tripo에 올릴 그림 1장: 앞");
    expect(uploadText([])).toBe("아직 Tripo에 올릴 수 없습니다");
  });
  test("방향은 화면에서 보는 쪽으로 읽는다", () => {
    expect(tagNames(["walk_S", "walk_SE", "walk_N"])).toEqual([
      "앞",
      "앞 오른쪽",
      "뒤",
    ]);
    expect(tagNames(["walk_W", "idle_W"])).toEqual(["walk 왼쪽", "idle 왼쪽"]);
    expect(tagNames(["E", "blink", "NEWS"])).toEqual([
      "오른쪽",
      "blink",
      "NEWS",
    ]);
  });
});

describe("작업", () => {
  test("제목과 상태", () => {
    expect(jobTitle(job)).toBe("가져오기 50개");
    expect(jobStatus(job)).toBe("실행 중");
    expect(jobStatus({ ...job, state: "failed" })).toBe("2개 실패");
    expect(jobStatus({ ...job, state: "failed", failed: 0 })).toBe("실패");
    expect(jobStatus({ ...job, state: "interrupted" })).toBe(
      "앱이 꺼져 중단됨",
    );
  });
  test("다시 할 일이 있을 때만 버튼 이름이 있다", () => {
    expect(retryLabel(job)).toBeNull();
    expect(retryLabel({ ...job, state: "succeeded" })).toBeNull();
    expect(retryLabel({ ...job, state: "failed" })).toBe("실패한 2개 다시");
    // 마지막 항목을 끝낸 직후 앱이 꺼진 작업
    expect(
      retryLabel({ ...job, state: "interrupted", total: 1, succeeded: 1 }),
    ).toBe("마무리하기");
    expect(
      retryLabel({
        ...job,
        state: "interrupted",
        total: 300,
        succeeded: 128,
        failed: 0,
      }),
    ).toBe("남은 172개 계속");
  });
  test("지난 시간", () => {
    const now = 1_000_000_000_000;
    expect(timeAgo(now - 5_000, now)).toBe("방금");
    expect(timeAgo(now - 10 * 60_000, now)).toBe("10분 전");
    expect(timeAgo(now - 3 * 3_600_000, now)).toBe("3시간 전");
    expect(timeAgo(now - 2 * 86_400_000, now)).toBe("2일 전");
  });
});

describe("쓰기로 정하는 조건", () => {
  test("오류가 없으면 바로 쓸 수 있다", () => {
    expect(approvalProblem([], [], "")).toBeNull();
    expect(
      approvalProblem([{ ...finding, severity: "warn" }], [], ""),
    ).toBeNull();
  });
  test("오류는 예외로 고르고 사유를 적어야 한다", () => {
    expect(approvalProblem([finding], [], "사유")).toContain("예외");
    expect(approvalProblem([finding], ["palette.outside"], "  ")).toContain(
      "사유",
    );
    expect(
      approvalProblem([finding], ["palette.outside"], "의도한 색"),
    ).toBeNull();
  });
});

test("배율은 칸에 들어가는 가장 큰 정수배다", () => {
  expect(fitZoom(600, 500, 128, 128)).toBe(2);
  expect(fitZoom(600, 520, 128, 128)).toBe(4);
  expect(fitZoom(600, 500, 1024, 1536)).toBe(1);
  expect(fitZoom(9000, 9000, 16, 16)).toBe(16);
  expect(fitZoom(0, 0, 16, 16)).toBe(1);
});

test("방향키는 목록 밖으로 나가지 않는다", () => {
  expect(moveFocus(0, "ArrowRight", 6, 20)).toBe(1);
  expect(moveFocus(0, "ArrowLeft", 6, 20)).toBe(0);
  expect(moveFocus(3, "ArrowDown", 6, 20)).toBe(9);
  expect(moveFocus(17, "ArrowDown", 6, 20)).toBe(19);
  expect(moveFocus(3, "ArrowUp", 6, 20)).toBe(3);
  expect(moveFocus(5, "Home", 6, 20)).toBe(0);
  expect(moveFocus(5, "End", 6, 20)).toBe(19);
  expect(moveFocus(5, "a", 6, 20)).toBeNull();
});

test("내보내기 이름 오류는 그 이름을 쓴 줄에서 보여 준다", () => {
  const error = (detail: string) => ({
    code: "EXPORT_PATH_INVALID" as const,
    message: "",
    detail,
    retriable: false,
    actions: [],
  });
  expect(errorAt(error("a/../b.png"), "a/../b.png")).toBe(true);
  expect(errorAt(error("a.txt: 확장자는 .png여야 합니다"), "a.txt")).toBe(true);
  expect(errorAt(error("a.png"), "b.png")).toBe(false);
  expect(errorAt(error("a.png"), null)).toBe(false);
  expect(errorAt({ ...error("a.png"), code: "NOT_FOUND" }, "a.png")).toBe(
    false,
  );
});

test("오류에 맞는 다음 행동을 문장으로 알려 준다", () => {
  expect(
    hints({
      code: "FILE_TRUNCATED",
      message: "",
      detail: null,
      retriable: false,
      actions: ["pick_file", "keep_original_only"],
    }),
  ).toBe(
    "다른 파일을 골라 주세요. 보관만 하려면 읽지 못한 파일도 보관하기를 켜세요.",
  );
});

const recipe: Recipe = {
  schema_version: 1,
  preset_revision_id: "p",
  tools: [],
  nodes: [
    {
      key: "alpha",
      type: "alpha_clean",
      params: { threshold: 128, mode: "binary" },
      version: 1,
      inputs: { image: "$input" },
    },
    {
      key: "scale",
      type: "pixel_resize",
      params: {
        method: "nearest",
        width: 64,
        height: 64,
        fit: "contain",
        align: "bottom",
      },
      version: 1,
      inputs: { image: "alpha.image" },
    },
  ],
};

test("격자 맞추기를 켜고 끄면 처리 순서가 이어진다", () => {
  const on = withSnap(recipe, { cell: null });
  expect(on.nodes.map((n) => [n.key, n.inputs.image])).toEqual([
    ["alpha", "$input"],
    ["snap", "alpha.image"],
    ["scale", "snap.image"],
  ]);
  expect(on.nodes[2]?.params).toMatchObject({ fit: "original" });
  expect(withSnap(on, { cell: 8 }).nodes).toHaveLength(3);
  expect(withSnap(on, null)).toEqual(recipe);
});

describe("스프라이트 시트", () => {
  test("칸 수는 나누어떨어질 때만 나온다", () => {
    const cell = { width: 32, height: 32, margin: 0, spacing: 0 };
    expect(gridSize(128, 64, cell)).toEqual({ columns: 4, lines: 2 });
    expect(gridSize(130, 64, cell)).toBeNull();
    expect(gridSize(0, 0, { ...cell, width: 0 })).toBeNull();
    expect(gridSize(133, 66, { ...cell, margin: 1, spacing: 1 })).toBeNull();
    expect(gridSize(133, 67, { ...cell, margin: 1, spacing: 1 })).toEqual({
      columns: 4,
      lines: 2,
    });
    expect(gridSize(128, 64, { ...cell, margin: 99 })).toBeNull();
    expect(cellGuess(128, 96)).toEqual({ width: 32, height: 32 });
  });
  test("타일은 온전한 칸만 세고 남은 곳을 알린다", () => {
    const cell = { width: 16, height: 16, margin: 1, spacing: 2 };
    expect(tileGrid(77, 54, cell)).toEqual({
      columns: 4,
      lines: 3,
      right: 5,
      bottom: 0,
    });
    // 끝에 간격만큼 남은 것은 일부러 비운 자리다.
    expect(tileGrid(34, 32, { ...cell, margin: 0 })?.right).toBe(0);
    expect(tileGrid(10, 54, cell)).toBeNull();
    expect(tileGrid(77, 54, { ...cell, width: 0 })).toBeNull();
  });
  test("타일의 도트 크기는 칸의 크기를 바꾸지 않는 것만 쓴다", () => {
    const frames = [{ width: 16, height: 24 }];
    const sheet = { frames, tags: [] } as never;
    expect(tileSize("tile", sheet)).toEqual({ width: 16, height: 24 });
    expect(tileSize("character", sheet)).toBeNull();
    expect(tileSize("tile", null)).toBeNull();
    const area = (n: number) => ({ width: n, height: n });
    expect(tileDot(area(16), 1)).toBe(1);
    expect(tileDot(area(16), 3)).toBe(2);
    expect(tileDot(area(256), 1)).toBe(4);
  });
  test("번호가 빠지거나 크기가 다르면 알린다", () => {
    const rows = (...names: string[]) =>
      names.map((name) => ({ name, width: 8, height: 8 }));
    expect(sequenceNotes(rows("walk_01", "walk_02", "walk_03"))).toEqual([]);
    expect(sequenceNotes(rows("walk_01", "walk_02", "walk_04"))[0]).toContain(
      ": 3",
    );
    expect(sequenceNotes(rows("검1", "방패3"))).toEqual([]);
    expect(sequenceNotes(rows("검1", "검900"))).toEqual([]);
    const [a, b] = rows("검", "방패");
    expect(
      sequenceNotes([a, { ...b, width: 9 }] as (typeof a)[] as never),
    ).toHaveLength(1);
  });
  test("줄 이름에서 방향과 프레임 수를 뺄 수 있다", () => {
    expect(parseRows("walk ne 8\n\nidle 4\n공격\n")).toEqual([
      { action: "walk", direction: "NE", frames: 8 },
      { action: "idle", direction: null, frames: 4 },
      { action: "공격", direction: null, frames: null },
    ]);
    expect(parseRows("")).toEqual([]);
    expect(parseRows("walk 북쪽 8")).toContain("walk 북쪽 8");
    expect(parseRows("walk N 8 9")).toContain("읽을 수 없습니다");
  });
  test("방향은 앞에서 시작해 고르게 나눈다", () => {
    expect(directions(4)).toEqual(["S", "E", "N", "W"]);
    expect(directions(8)[1]).toBe("SE");
    expect(directions(16).slice(0, 3)).toEqual(["S", "SSE", "SE"]);
    expect(parseRows("walk sse 8")).toEqual([
      { action: "walk", direction: "SSE", frames: 8 },
    ]);
  });
  test("변환은 원본이나 나눈 시트에서 시작한다", () => {
    const make = (id: string, parent: string | null, type?: string) =>
      ({
        id,
        parent_id: parent,
        recipe: type ? { nodes: [{ type }] } : null,
      }) as unknown as Revision;
    const all = [
      make("d", "c", "alpha_clean"),
      make("c", "a", "sheet_split"),
      make("b", "a", "alpha_clean"),
      make("a", null),
      make("e", "a", "svg_raster"),
      make("f", "e", "alpha_clean"),
    ];
    const base = (id: string) =>
      baseOf(all, all.find((r) => r.id === id) as Revision).id;
    expect(["a", "b", "c", "d", "e", "f"].map(base)).toEqual([
      ...["a", "a", "c", "c", "e", "e"],
    ]);
  });
});

test("다듬는 단계는 정해진 순서로 들어가고 빼면 원래대로다", () => {
  const node = (key: string, type: string, params: object) => ({
    ...{ key, type, params, version: 1 },
    inputs: { image: "" },
  });
  const size = { method: "nearest", width: 128, height: 116, align: "bottom" };
  const plain = withSnap(
    {
      schema_version: 1,
      preset_revision_id: null,
      tools: [],
      nodes: [
        node("alpha", "alpha_clean", { threshold: 128, mode: "binary" }),
        node("scale", "pixel_resize", { ...size, fit: "contain" }),
        node("pad", "pad", { left: 0, top: 0, right: 0, bottom: 12 }),
        node("palette", "palette_map", { dither: 0 }),
        node("dots", "pixel_resize", size),
      ],
    } as unknown as Recipe,
    null,
  );
  let on = withStep(plain, "despeckle", { type: "despeckle", params: {} });
  on = withOutline(on, { color: null });
  on = withStep(on, "stabilize", {
    type: "stabilize",
    params: { tolerance: 4 },
  });
  expect(on.nodes.map((n) => n.key).join(" ")).toBe(
    "alpha scale room pad stabilize palette despeckle outline dots",
  );
  expect(on.nodes.at(-1)?.inputs.image).toBe("outline.image");
  expect(on.nodes[1]?.params).toMatchObject({ width: 126, height: 114 });
  // 색만 바꾸면 크기를 또 줄이지 않는다.
  on = withOutline(on, { color: [1, 2, 3] });
  expect(on.nodes[1]?.params).toMatchObject({ width: 126, height: 114 });
  on = withStep(withOutline(on, null), "stabilize", null);
  expect(withStep(on, "despeckle", null)).toEqual(plain);
});

test("태그는 쉼표로 나누고 겹친 것은 하나로 본다", () => {
  expect(parseTags(" 마을, 밤 ,,마을")).toEqual(["마을", "밤"]);
  expect(parseTags("한복".normalize("NFD"))).toEqual(["한복"]);
});

test("줄이 많으면 볼 필요가 있는 것을 먼저 남긴다", () => {
  expect(mostUseful(3, 5, () => false)).toEqual([0, 1, 2]);
  expect(mostUseful(10, 3, (i) => i >= 8)).toEqual([0, 8, 9]);
  expect(mostUseful(10, 3, (i) => i >= 2)).toEqual([2, 3, 4]);
});

test("돈은 센트 아래 자리까지 보여 준다", () => {
  expect([50_000, 7_930, 1_000_000, 0, 12_345_678].map(money)).toEqual([
    "$0.05",
    "$0.00793",
    "$1.00",
    "$0.00",
    "$12.345678",
  ]);
});

test("서비스 약관을 채워도 증빙은 직접 넣어야 한다", () => {
  const terms = serviceTerms("pixellab", new Date(2026, 11, 6));
  expect(terms.name).toBe("PixelLab 약관 (2026-12-06)");
  expect(terms.source_url).toBe("https://www.pixellab.ai/termsofservice");
  expect([terms.commercial_use, terms.modification]).toEqual(["yes", "yes"]);
  expect(terms.terms_captured_at).toBeNull();
});

test("Tripo 약관은 요금제와 공개 여부에 따라 다르다", () => {
  const today = new Date(2026, 11, 27);
  const use = (["paid_private", "paid_public", "free"] as const).map(
    (plan) => tripoTerms(plan, today).commercial_use,
  );
  expect(use).toEqual(["yes", "unknown", "no"]);
  const terms = tripoTerms("paid_private", today);
  expect(terms.name).toBe("Tripo 약관 (2026-12-27, 유료 요금제, 비공개)");
  expect(terms.terms_captured_at).toBeNull();
});

test("묶음마다 다음에 할 일을 짚는다", () => {
  const view = { aligned: true };
  const at = (aligned: boolean, handoffs: number, made: number) =>
    setStep({
      views: [view, { aligned }],
      handoffs: Array(handoffs),
      made: Array(made),
    } as unknown as ReferenceSet);
  expect([
    at(false, 0, 0),
    at(true, 0, 0),
    at(true, 1, 0),
    at(true, 1, 1),
  ]).toEqual([0, 1, 2, 4]);
  expect(at(false, 1, 1)).toBe(0);
});

test("받은 모델이 어떤 그림으로 언제 만들어졌는지 한 줄로 보여 준다", () => {
  const view = (azimuth_deg: number) => ({ azimuth_deg, revision_id: "" });
  expect(
    receivedText({
      handoff: {
        id: "h",
        set_id: "s",
        created_at: 0,
        views: [view(0), view(90)],
      },
      set_name: "소녀",
      plan: "paid_private",
      made_on: "2026-12-27",
    }),
  ).toBe(
    '"소녀" 묶음의 앞, 왼쪽 그림으로 2026-12-27에 만들었습니다. 유료 요금제, 비공개',
  );
});

describe("기본 모델", () => {
  const glb = { id: "2", seq: 2, format: "glb" } as Revision;
  const base = {
    latest: glb,
    ready: glb,
    rights: "cleared",
  } as BaseMesh;
  const blend = { ...glb, id: "1", seq: 1, format: "blend" };
  test("쓰기까지 남은 일을 하나씩 알려 준다", () => {
    const of = (more: Partial<BaseMesh>) => baseNext({ ...base, ...more });
    expect(of({})).toEqual({ ready: true, text: "바로 쓸 수 있습니다" });
    expect(of({ ready: null, latest: blend }).text).toBe("GLB로 바꿔 주세요");
    expect(of({ ready: null, latest: { ...glb, format: "fbx" } }).text).toBe(
      "GLB로 바꿔 주세요",
    );
    expect(of({ ready: null }).text).toBe("확인하고 쓰기로 정해 주세요");
    // 권리는 모델을 정한 다음에 묻는다.
    expect(of({ ready: null, rights: "unknown" }).ready).toBe(false);
    for (const rights of ["unknown", "review_required"] as const)
      expect(of({ rights })).toEqual({
        ready: false,
        text: "출처와 권리를 채워 주세요",
      });
    expect(of({ rights: "restricted" })).toEqual({
      ready: true,
      text: "쓸 수 있지만 상업용으로는 안 됩니다",
    });
  });
  test("종류는 사람 뼈대나 캐릭터면 몸으로 짐작한다", () => {
    expect(guessKind("character", null)).toBe("body");
    expect(guessKind("base_mesh", null)).toBe("body");
    expect(guessKind("other", "vrm")).toBe("body");
    expect(guessKind("prop", "mixamo")).toBe("body");
    expect(guessKind("prop", "other")).toBe("object");
    expect(guessKind("other", undefined)).toBe("object");
  });
});

describe("3D 모델의 정보", () => {
  const robot: ModelInfo = {
    meshes: 2,
    vertices: 1600,
    faces: 12,
    triangles: 24,
    materials: ["몸", ""],
    textures: 1,
    bones: 2,
    clips: [{ name: "walk", duration_ms: 1200 }],
    size: [0.255, 1.7, 1],
    in_meters: true,
    skeleton: "mixamo",
    topology: "a",
  };
  const facts = (more: Partial<ModelInfo>) =>
    Object.fromEntries(modelFacts({ ...robot, ...more }));
  test("있는 것을 모두 보여 준다", () => {
    expect(facts({})).toEqual({
      크기: "가로 25.5cm, 높이 1.7m, 깊이 1m",
      모양: "메시 2개, 정점 1,600개, 면 12개 (삼각형 24개)",
      재질: "2개: 몸, 이름 없음",
      그림: "1장",
      뼈: "2개 (Mixamo)",
      애니메이션: "1개: walk 1.2초",
    });
  });
  test("없는 것과 모르는 것을 구분한다", () => {
    const none = {
      materials: [],
      textures: 0,
      bones: 0,
      skeleton: null,
      clips: [],
    };
    expect(facts({ skeleton: "other" }).뼈).toBe("2개");
    expect(facts({ ...none, faces: 24, size: null })).toEqual({
      크기: "알 수 없음",
      모양: "메시 2개, 정점 1,600개, 면 24개",
      재질: "없음",
      그림: "없음",
      뼈: "없음",
      애니메이션: "없음",
    });
    expect(facts({ in_meters: false }).크기).toBe(
      "가로 0.255, 높이 1.7, 깊이 1 (파일에 단위가 없음)",
    );
  });
  test("이름이 많으면 앞의 것만 보여 준다", () => {
    const materials = Array.from({ length: 30 }, (_, i) => `m${i}`);
    expect(facts({ materials }).재질).toMatch(/^30개: m0, .*m19 외 10개$/);
  });
});

test("큰 OBJ와 FBX는 그리지 않는다", () => {
  const drawn = (format: string, mb: number) =>
    drawable({ format, size: mb * 1024 * 1024 });
  expect(drawn("obj", 100)).toBe(true);
  expect(drawn("obj", 101)).toBe(false);
  expect(drawn("fbx", 101)).toBe(false);
  expect(drawn("glb", 500)).toBe(true);
});

test("모델과 함께 쓰는 파일의 이름을 주소로 바꾼다", () => {
  const base = "http://model.localhost/r/";
  expect(modelUrl("r")).toBe(base);
  expect(modelUrl("r", "../tex\\나 무%.png")).toBe(
    `${base}..%2Ftex%5C%EB%82%98%20%EB%AC%B4%25.png`,
  );
  // glTF에는 이미 바뀐 이름이 적혀 있다.
  expect(modelUrl("r", "../tex/나%20무.png", true)).toBe(
    `${base}..%2Ftex%2F%EB%82%98%20%EB%AC%B4.png`,
  );
});

describe("표준 좌표로 맞추기", () => {
  const as = { unit: "1", height: "", up: "y", turn: "0" } as const;
  const size: [number, number, number] = [1, 2, 4];

  test("단위, 위쪽, 방향에 따라 맞춘 뒤의 크기를 보여 준다", () => {
    expect(fitted(size, as)).toEqual({ scale: 1, size });
    expect(fitted(size, { ...as, unit: "0.01" })?.scale).toBe(0.01);
    expect(fitted(size, { ...as, up: "z" })?.size).toEqual([1, 4, 2]);
    expect(fitted(size, { ...as, turn: "180" })?.size).toEqual(size);
    const both = { ...as, up: "z", turn: "90" } as const;
    expect(fitted(size, both)?.size).toEqual([2, 4, 1]);
  });

  test("세운 다음의 높이로 배율을 정한다", () => {
    const tall = { ...as, unit: "height", height: "1.6", up: "z" } as const;
    expect(fitted(size, tall)?.scale).toBeCloseTo(0.4);
    expect(fitted(size, tall)?.size[1]).toBeCloseTo(1.6);
    for (const height of ["", "0", "-1", "a"])
      expect(fitted(size, { ...tall, height })).toBeNull();
    expect(fitted([1, 0, 1], { ...tall, up: "y" })).toBeNull();
  });

  test("모델에서 잰 참고 그림만 그 뜻을 적는다", () => {
    const drawn = (look: string, depth_m: number[] | null) =>
      ({
        nodes: [{ type: "model_render", params: { look, depth_m } }],
      }) as unknown as Recipe;
    expect(measuredText(null)).toBeNull();
    expect(measuredText(drawn("color", null))).toBeNull();
    expect(measuredText(drawn("depth", [-0.32, 0.74]))).toContain("1.06m");
    for (const look of ["clay", "normal"])
      expect(measuredText(drawn(look, null))).toContain("실제 모델에서 잰");
    const guessed = (...types: string[]) =>
      ({
        nodes: types.map((type) => ({ type, params: {} })),
      }) as unknown as Recipe;
    const depth = measuredText(guessed("depth_estimate"));
    expect(depth).toContain("밝을수록 가깝습니다. AI가");
    expect(depth).toContain("실제로 잰 값이 아닙니다");
    expect(
      measuredText(guessed("depth_estimate", "normal_from_depth")),
    ).toContain("빨강이 셀수록 오른쪽");
  });

  test("고른 말로 몸의 체형 값을 정한다", () => {
    const how = {
      gender: "0",
      age: "0.5",
      weight: "0.5",
      muscle: "0.8",
      height: "165",
    };
    const shape = {
      gender: 0,
      age: 0.5,
      weight: 0.5,
      muscle: 0.8,
      height_m: 1.65,
    };
    expect(bodyShape(how)).toEqual(shape);
    for (const height of ["", "139", "211", "1.65", "키"])
      expect(bodyShape({ ...how, height })).toBeNull();
    expect(Object.values(BODY.age)).toEqual(["청년", "중년", "노년"]);
    const params = { shape, rig: "mixamo", mpfb: "2.0.18", blender: "5.2.6" };
    const recipe = {
      nodes: [{ type: "body_make", params }],
    } as unknown as Recipe;
    expect(measuredText(recipe)).toContain(
      "여성, 청년, 키 165cm, 체격 보통, 근육 많음",
    );
    expect(measuredText(recipe)).toContain("MPFB 2.0.18");
  });

  test("바로 그릴 때는 높이만 정해도 맞춘다", () => {
    const model = { size, in_meters: true, bones: 3 };
    const fit = { scale: 1, up: "y", turn: 0, center: false, blender: null };
    // 그대로 그릴 수 있는 GLB는 새로 만들지 않는다.
    expect(quickFit(model, "glb", null)).toEqual({ fit: null });
    expect(quickFit(model, "glb", "1")).toEqual({
      fit: { ...fit, scale: 0.5 },
    });
    expect(quickFit(model, "glb", "2.0")).toEqual({ fit: null });
    expect(quickFit(model, "fbx", null)).toEqual({ fit });
    expect(quickFit({ ...model, bones: 0 }, "fbx", null)).toEqual({
      fit: { ...fit, center: true },
    });
    expect(quickFit(model, "fbx", "0")).toBeNull();
    // 단위가 없는 OBJ는 사람의 키로 본다.
    const obj = { ...model, in_meters: false };
    expect(heightOf(model)).toBe("2");
    expect(heightOf(obj)).toBe("1.7");
    expect(quickFit(obj, "obj", null)?.fit?.scale).toBeCloseTo(0.85);
    // 크기를 잴 수 없으면 GLB만 그대로 그린다.
    const none = { ...model, size: null };
    expect(quickFit(none, "glb", null)).toEqual({ fit: null });
    expect(quickFit(none, "fbx", null)).toBeNull();
    // 물체를 껐으면 보이는 대로 그리려고 뺀 GLB를 먼저 만든다.
    expect(quickFit(model, "glb", null, [4])).toEqual({
      fit: { ...fit, without: [4] },
    });
    expect(quickFit(model, "glb", "1", [4])).toEqual({
      fit: { ...fit, scale: 0.5, without: [4] },
    });
  });
});

describe("필요 없는 물체 빼기", () => {
  const parts: ModelPart[] = [
    { node: 7, name: "배경판", box: [-3, 0, -3, 3, 4, 1] },
    { node: 2, name: "몸", box: [-0.5, 0.1, -0.2, 0.5, 1.8, 0.2] },
    { node: 3, name: "모자", box: [-0.2, 1.7, -0.2, 0.2, 2, 0.3] },
  ];
  test("남은 물체만으로 크기를 잰다", () => {
    const model = { size: [6, 4, 4], bones: 3 } as unknown as ModelInfo;
    expect(shownModel(model, parts, [])).toBe(model);
    const { size, bones } = shownModel(model, parts, [7]);
    expect(size?.map((v) => Number(v.toFixed(3)))).toEqual([1, 1.9, 0.5]);
    expect(bones).toBe(3);
    // 다 끄면 만들 것이 없다.
    expect(shownModel(model, parts, [7, 2, 3]).size).toBeNull();
  });
  test("한 번 뺀 물체는 다시 맞춰도 돌아오지 않는다", () => {
    const made = (id: string, parent_id: string | null, without?: number[]) =>
      ({
        id,
        parent_id,
        model: {},
        recipe: parent_id && {
          nodes: [{ type: "model_normalize", params: { without } }],
        },
      }) as unknown as Revision;
    const blend = { ...made("원본", null), model: null };
    const first = made("1", "원본");
    const again = made("2", "1");
    const less = made("3", "2", [7]);
    const last = made("4", "3");
    const all = [last, less, again, first, blend];
    // 여러 번 맞춰도 쌓이지 않게 맨 처음 것에서 맞춘다.
    expect(fitSource(all, again)).toBe(first);
    expect(fitSource(all, less)).toBe(less);
    expect(fitSource(all, last)).toBe(less);
    expect(fitSource([blend], blend)).toBeUndefined();
  });

  const light = (id: string, parent_id: string | null, type?: string) =>
    ({
      id,
      parent_id,
      model: {},
      recipe: type && { nodes: [{ type, params: {} }] },
    }) as unknown as Revision;
  const reducedMade = {
    before: 10000,
    after: 2510,
    drift: { mean: 0.0005, p95: 0.001, max: 0.002, outline: 0.9912 },
  };
  const reduced = {
    ...light("3", "2", "model_reduce"),
    origin: "derived",
    seq: 3,
    recipe: {
      nodes: [
        {
          type: "model_reduce",
          params: {
            triangles: 2500,
            made: reducedMade,
          },
        },
      ],
    },
    model: { size: [0, 2, 0] },
  } as unknown as Revision;
  test("면은 늘 줄이기 전의 것에서 줄이고, 줄인 것은 맞춰도 남는다", () => {
    const first = light("1", null);
    const fitted = light("2", "1", "model_normalize");
    const less = light("4", "3", "model_reduce");
    const again = light("5", "3", "model_normalize");
    const all = [again, less, reduced, fitted, first];
    expect(reduceSource(all, less)).toBe(fitted);
    expect(reduceSource(all, fitted)).toBe(fitted);
    // 줄인 것을 버리고 처음 것에서 맞추면 도로 무거워진다.
    expect(fitSource(all, again)).toBe(reduced);
    expect(fitSource(all, reduced)).toBe(reduced);
  });
  test("TC-M07-05 면을 다시 짠 것은 사람이 쓰기로 해야 다음 일을 한다", () => {
    const woven = (state: string) =>
      ({
        ...reduced,
        id: "6",
        parent_id: "2",
        seq: 6,
        state,
        recipe: {
          nodes: [
            {
              type: "model_retopo",
              params: { triangles: 2500, made: reducedMade },
            },
          ],
        },
      }) as unknown as Revision;
    const first = light("1", null);
    const fitted = light("2", "1", "model_normalize");
    const now = woven("in_review");
    for (const [state, waits] of [
      ["in_review", true],
      ["rejected", true],
      ["approved", false],
      ["superseded", false],
    ] as const) {
      expect(unseen(woven(state)), state).toBe(waits);
      expect(firstAsk(woven(state), false)).toBe("decide");
    }
    expect(unseen(fitted)).toBe(false);
    // 다시 짤 때는 온전한 모양에서 짜고, 짠 것을 줄일 때는 짠 것에서 줄인다.
    const all = [now, fitted, first];
    expect(retopoSource(all, now)).toBe(fitted);
    expect(reduceSource(all, now)).toBe(now);
    expect(fitSource(all, now)).toBe(now);
    expect(revisionName(now)).toBe("6번 면 다시 짠 결과");
    expect(measuredText(now.recipe, now.model)).toContain(
      "면을 10,000개에서 2,510개로 다시 짰습니다.",
    );
  });
  test("다시 짤 면의 수는 엔진이 받는 만큼만 고른다", () => {
    expect(retopoGoal("20000", "", null)).toBe(20000);
    expect(retopoGoal("limit", "", 12000)).toBe(12000);
    expect(retopoGoal("limit", "", null)).toBe(null);
    expect(retopoGoal("own", "200", null)).toBe(200);
    for (const bad of ["", "199", "100001", "1.5", "많이"])
      expect(retopoGoal("own", bad, null), bad).toBe(null);
  });
  test("입힌 동작은 다시 맞춰도 남고, 다른 파일의 동작만 고른다", () => {
    const worn = {
      ...light("3", "2"),
      origin: "derived",
      seq: 3,
      recipe: {
        nodes: [{ type: "model_motion", params: { clip: 0, name: "걷기" } }],
      },
    } as unknown as Revision;
    const all = [worn, light("2", "1", "model_normalize"), light("1", null)];
    expect(fitSource(all, worn)).toBe(worn);
    expect(reduceSource(all, worn)).toBe(worn);
    expect(revisionName(worn)).toBe("3번 걷기 결과");
    expect(measuredText(worn.recipe)).toBe('"걷기" 동작을 입혔습니다.');

    const motion = (id: string, ...names: string[]) => ({
      asset_id: id,
      revision_id: `${id}-r`,
      name: `에셋 ${id}`,
      clips: names.map((name) => ({ name, duration_ms: 1030 })),
    });
    const picks = motionPicks(
      [motion("a", "mixamo.com"), motion("b", "idle", "run"), motion("c", "x")],
      "c",
    );
    expect(picks).toEqual([
      { key: "a-r 0", motionId: "a-r", clip: 0, label: "에셋 a 1초" },
      { key: "b-r 0", motionId: "b-r", clip: 0, label: "에셋 b: idle 1초" },
      {
        key: "b-r 1",
        motionId: "b-r",
        clip: 1,
        label: "에셋 b: run 1초",
      },
    ]);
  });
  test("UV를 펼친 모델은 다시 맞춰도 남고, 어떻게 펼쳤는지 말해 준다", () => {
    const laid = (overlap: number) =>
      ({
        ...light("3", "2"),
        origin: "derived",
        seq: 3,
        recipe: {
          nodes: [
            {
              type: "model_unwrap",
              params: {
                made: {
                  set: 0,
                  pieces: 305,
                  used: 0.358,
                  overlap,
                  uneven: 1.8,
                },
              },
            },
          ],
        },
      }) as unknown as Revision;
    const now = laid(0);
    const all = [now, light("2", "1", "model_reduce"), light("1", null)];
    expect(fitSource(all, now)).toBe(now);
    expect(reduceSource(all, now)).toBe(now);
    expect(revisionName(now)).toBe("3번 UV 펼친 결과");
    expect(measuredText(now.recipe)).toBe(
      "겉면을 조각 305개로 나눠 그림 한 장에 펼쳤습니다. 그림의 36%를 쓰고, 겹친 곳은 없습니다.",
    );
    expect(measuredText(laid(0.0004).recipe)).toContain(
      "겹친 곳은 0.04%입니다",
    );
  });
  test("텍스처를 만든 모델은 어디서 얼마나 옮겼는지 말해 준다", () => {
    const baked = (missed: number, bumps: boolean) =>
      ({
        ...light("3", "2"),
        origin: "derived",
        seq: 3,
        recipe: {
          nodes: [
            {
              type: "model_texture",
              params: { side: 2048, made: { from: 26756, missed, bumps } },
            },
          ],
        },
      }) as unknown as Revision;
    const now = baked(0, true);
    expect(fitSource([now, light("2", null)], now)).toBe(now);
    expect(revisionName(now)).toBe("3번 텍스처 결과");
    expect(measuredText(now.recipe)).toBe(
      "면이 26,756개인 모델의 색과 작은 굴곡을 가로세로 2,048 텍스처 한 벌에 옮겼습니다.",
    );
    const far = measuredText(baked(0.034, false).recipe);
    expect(far).toContain("모델의 색을 가로세로");
    expect(far).toContain("3.4%는 모양이 많이 달라진 곳");
  });
  test("붙일 것을 고르고, 붙인 자리를 고친다", () => {
    const put = {
      ...light("3", "2"),
      origin: "derived",
      seq: 3,
      recipe: { nodes: [{ type: "model_attach", params: { name: "모자" } }] },
    } as unknown as Revision;
    const all = [put, light("2", "1", "model_normalize"), light("1", null)];
    expect(fitSource(all, put)).toBe(put);
    expect(reduceSource(all, put)).toBe(put);
    expect(revisionName(put)).toBe("3번 모자 붙인 결과");
    expect(measuredText(put.recipe)).toBe("붙인 것: 모자");

    const thing = (id: string, kind: string, more = {}) =>
      ({
        asset_id: id,
        name: id,
        kind,
        ready: null,
        latest: { ...light(`${id}-2`, null), format: "glb" },
        ...more,
      }) as unknown as BaseMesh;
    const picks = attachPicks(
      [
        thing("몸", "body"),
        thing("나", "object"),
        thing("모자", "equipment", {
          ready: { ...light("모자-1", null), format: "glb" },
        }),
        thing("셔츠", "garment"),
        thing("가발", "hair"),
        thing("원본", "hair", { latest: { format: "blend" } }),
      ],
      "나",
    );
    expect(picks).toEqual([
      { assetId: "모자", item: "모자-1", name: "모자", slot: "right_hand" },
      { assetId: "셔츠", item: "셔츠-2", name: "셔츠", slot: "body" },
      { assetId: "가발", item: "가발-2", name: "가발", slot: "head" },
    ]);

    const place = {
      nudge_m: [0.015, -0.2, 0],
      turn_deg: [10, 0, -90],
      size: 1.1,
    } as Parameters<typeof adjustOf>[0];
    const text = adjustOf(place);
    expect(text).toMatchObject({ left: "1.5", up: "-20", size: "110" });
    expect(adjusted(text)).toEqual(place);
    expect(adjustOf()).toMatchObject({ left: "0", size: "100", tilt: "0" });
    for (const wrong of [{ size: "0" }, { up: "" }, { spin: "720" }])
      expect(adjusted({ ...text, ...wrong })).toBeNull();
  });
  test("이어서 할 일을 고른 대로 차례로 적는다", () => {
    const shirt = { assetId: "셔츠", item: "셔츠-2", name: "셔츠" };
    const walk = { key: "걷기-1 0", motionId: "걷기-1", clip: 0 };
    const none = {
      fit: null,
      items: [],
      motions: [],
      part: "1",
      texture: false,
      draw: false,
      look: false,
      clip: null,
      looped: true,
    } as Parameters<typeof characterPlan>[0];
    expect(characterPlan(none)).toBeNull();
    const all = characterPlan({
      ...none,
      items: [{ ...shirt, slot: "body" }],
      motions: [
        { ...walk, label: "걷기 1.2초" },
        { ...walk, clip: 1, label: "뛰기 0.8초" },
      ],
      part: "4",
      texture: true,
      draw: true,
      clip: 3,
    });
    expect(all?.plan).toMatchObject({
      fit: null,
      items: [{ item: "셔츠-2", slot: "body", size: 1, hide: false }],
      motions: [
        { motion_id: "걷기-1", clip: 0 },
        { motion_id: "걷기-1", clip: 1 },
      ],
      part: 4,
      texture: 2048,
      draw: { clip: 3, looped: true },
    });
    // 그리기 전에 멈추는 것은 앞에서 모델을 바꿀 때만 뜻이 있다.
    expect(all?.plan.look).toBe(false);
    const looked = { ...none, look: true, draw: true };
    expect(characterPlan(looked)?.plan.look).toBe(false);
    const halved = characterPlan({ ...looked, part: "2" });
    expect(halved?.plan.look).toBe(true);
    expect(halved?.todo).toEqual([
      "2분의 1로 가볍게 하기",
      "멈추고 모델 보기",
      "검사하기",
      "그림 그리기",
    ]);
    expect(all?.todo).toEqual([
      "셔츠 붙이기",
      "동작 2개 입히기",
      "4분의 1로 가볍게 하기",
      "텍스처 만들기",
      "검사하기",
      "동작마다 그림 그리기",
    ]);
    const still = characterPlan({ ...none, fit: AS_IS, draw: true });
    expect(still?.plan.part).toBeNull();
    expect(still?.plan.texture).toBeNull();
    expect(still?.todo).toEqual(["모델 맞추기", "검사하기", "그림 그리기"]);
  });
  test("이미 붙인 것을 안다", () => {
    const put = (id: string, parent_id: string | null, item?: string) =>
      ({
        id,
        parent_id,
        recipe: item && {
          nodes: [{ type: "model_attach", params: { item } }],
        },
      }) as unknown as Revision;
    const revisions = [
      put("4", "2", "칼"),
      put("3", "2", "모자"),
      put("2", "1", "셔츠"),
      put("1", null),
    ];
    const on = (at: number) => attachedTo(revisions, revisions[at] as Revision);
    expect(on(1)).toEqual(["모자", "셔츠"]);
    expect(on(3)).toEqual([]);
  });
  test("줄인 모델은 얼마나 달라졌는지 말해 준다", () => {
    expect(revisionName(reduced)).toBe("3번 25% 결과");
    // 절반을 골랐으면 조금 어긋나도 50%다. 많이 어긋나면 실제로 남은 만큼 적는다.
    const name = (triangles: number, after: number) =>
      revisionName({
        ...reduced,
        recipe: {
          nodes: [
            {
              type: "model_reduce",
              params: { triangles, made: { before: 10000, after } },
            },
          ],
        },
      } as unknown as Revision);
    expect(name(5000, 5200)).toBe("3번 50% 결과");
    expect(name(1000, 3000)).toBe("3번 30% 결과");
    const text = measuredText(reduced.recipe, reduced.model);
    expect(text).toContain("10,000개에서 2,510개로");
    expect(text).toContain("평균 1mm, 가장 큰 곳은 4mm");
    expect(text).toContain("99% 겹칩니다");
    expect(text).not.toContain("견주어");
    const rough = structuredClone(reduced);
    const node = rough.recipe?.nodes[0];
    if (node?.type === "model_reduce" && node.params.made?.drift)
      node.params.made.drift.outline = 0.9;
    expect(measuredText(rough.recipe, rough.model)).toContain("견주어");
  });
  test("고른 만큼 줄일 면의 수를 정한다", () => {
    expect(reduceGoals("2", "", 1001, null)).toEqual([501]);
    expect(reduceGoals("all", "", 1000, null)).toEqual([500, 250, 100]);
    expect(reduceGoals("limit", "", 1000, 300)).toEqual([300]);
    expect(reduceGoals("own", "700", 1000, null)).toEqual([700]);
    for (const wrong of ["", "0", "1000", "1.5", "많이"])
      expect(reduceGoals("own", wrong, 1000, null)).toBeNull();
    // 너무 단순한 모델은 줄일 것이 없다.
    expect(reduceGoals("10", "", 3, null)).toBeNull();
  });
  test("그림은 그림과, 모델은 모델과 견준다", () => {
    const picture = { ...light("1", null), model: null, width: 8 } as Revision;
    const model = { ...light("2", null), width: null, format: "glb", size: 1 };
    const heavy = { ...model, format: "fbx", size: 101 * 1024 * 1024 };
    expect(comparable(picture, picture)).toBe(true);
    expect(comparable(model, model)).toBe(true);
    expect(comparable(picture, model)).toBe(false);
    expect(comparable(model, picture)).toBe(false);
    expect(comparable(model, heavy)).toBe(false);
  });
});

describe("구간 재생", () => {
  const order = (direction: SheetTag["direction"], from = 2, to = 5) =>
    playOrder({ from, to, direction });
  test("Aseprite에서 정한 방향대로 보여 준다", () => {
    expect(order("forward")).toEqual([2, 3, 4, 5]);
    expect(order("reverse")).toEqual([5, 4, 3, 2]);
    expect(order("pingpong")).toEqual([2, 3, 4, 5, 4, 3]);
    expect(order("pingpong_reverse")).toEqual([5, 4, 3, 2, 3, 4]);
  });
  test("짧은 구간에서 같은 프레임을 되풀이하지 않는다", () => {
    expect(order("pingpong", 1, 1)).toEqual([1]);
    expect(order("pingpong_reverse", 1, 2)).toEqual([2, 1]);
  });
});

describe("프레임을 크게 보기", () => {
  test("칸에 들어가는 가장 큰 정수 배율로 키운다", () => {
    expect(enlarge([128, 128], [900, 416], 1)).toBe(3);
    // 화면 배율이 1.5면 화소 단위로 맞춘다. 416 × 1.5 = 624화소이고 4배가 들어간다.
    expect(enlarge([128, 128], [900, 416], 1.5)).toBeCloseTo(4 / 1.5);
  });
  test("칸보다 큰 그림은 줄여서 다 보여 준다", () => {
    expect(enlarge([1000, 832], [900, 416], 1)).toBe(0.5);
  });
});

describe("쉽게 쓰기", () => {
  test("검사 결과를 한 줄로 줄인다", () => {
    const of = (...all: Finding["severity"][]) =>
      findingSummary(all.map((severity) => ({ ...finding, severity })));
    expect(of("warn", "warn", "info")).toBe("쓸 수 있음. 주의 2개, 참고 1개");
    expect(of("warn", "error")).toBe("고칠 것이 있음. 오류 1개, 주의 1개");
  });

  test("파일 하나를 탈 없이 가져왔을 때만 바로 연다", () => {
    const report: ImportReport = {
      file_name: "a.png",
      outcome: "imported",
      asset_id: "에셋",
      format: "png",
      grade: "transform",
      width: 1,
      height: 1,
      warnings: [],
      error: null,
    };
    const item = (change: Partial<ImportReport>): JobItem => ({
      key: "0",
      label: "a.png",
      state: "succeeded",
      attempts: 1,
      error: null,
      output: { kind: "import", ...report, ...change },
      reused: false,
    });
    const warning: AppError = {
      code: "NOT_FOUND",
      message: "",
      detail: null,
      retriable: false,
      actions: [],
    };
    expect(onlyMade([item({})])).toBe("에셋");
    expect(onlyMade([item({}), item({})])).toBeNull();
    expect(onlyMade([item({ warnings: [warning] })])).toBeNull();
    // 움직이는 그림이라는 말은 연 화면에도 있다. 펼칠 수 없는 WebP에는 없다.
    const moving: AppError = { ...warning, code: "ANIMATION_IGNORED" };
    const gif = { warnings: [moving], format: "gif" };
    expect(onlyMade([item(gif)])).toBe("에셋");
    expect(onlyMade([item({ ...gif, format: "webp" })])).toBeNull();
    expect(onlyMade([item({ outcome: "duplicate" })])).toBeNull();
    expect(onlyMade([{ ...item({}), state: "running" }])).toBeNull();
    expect(onlyMade(undefined)).toBeNull();
  });

  test("항목이 하나인 작업은 그 안에서 몇 장째인지 보여 준다", () => {
    const one: Job = { ...job, total: 1, succeeded: 0, failed: 0 };
    const event = {
      job_id: "j",
      state: "running",
      done: 40,
      total: 96,
      step: null,
    } as const;
    expect(jobProgress(one, event)).toEqual({
      done: 40,
      total: 96,
    });
    expect(jobProgress(one, { ...event, job_id: "k" })).toEqual({
      done: 0,
      total: 1,
    });
    const ended: Job = { ...one, state: "succeeded", succeeded: 1 };
    expect(jobProgress(ended, event)).toEqual({ done: 1, total: 1 });
  });

  test("준비된 규격은 캐릭터가 같은 비율로 들어간다", () => {
    for (const { spec } of READY) {
      const { canvas, anchor, camera } = spec;
      expect(anchor).toMatchObject({ x: canvas.width / 2 });
      // 비스듬히 위에서 보면 앞으로 내민 발이 발 자리보다 아래에 그려진다.
      const under = camera.elevation_deg > 0 ? 0.156 : 0.094;
      expect(1 - anchor.y / canvas.height).toBeCloseTo(under, 2);
      expect(camera.pixels_per_meter).toBe(canvas.height / 2);
    }
  });

  test("이미 저장한 이름의 준비된 규격은 다시 보이지 않는다", () => {
    expect(readyPresets([]).map((r) => r.name)[0]).toBe("캐릭터 128");
    expect(readyPresets(["캐릭터 128"]).map((r) => r.name)).not.toContain(
      "캐릭터 128",
    );
  });
});

describe("원본 크기 그대로 도트로 바꾸기", () => {
  const town = { width: 384, height: 256 };

  test("줄였다가 같은 크기로 키우고, 자르거나 둘레를 비우지 않는다", () => {
    const trimmed = withStep(recipe, "trim", { type: "crop_trim", params: {} });
    const made = withWhole(trimmed, wholeSize(town, 4));
    expect(made.nodes.map((n) => [n.key, n.inputs.image])).toEqual([
      ["alpha", "$input"],
      ["scale", "alpha.image"],
      ["dots", "scale.image"],
    ]);
    expect(made.nodes[1]?.params).toMatchObject({
      width: 96,
      height: 64,
      fit: "stretch",
    });
    expect(made.nodes[2]?.params).toMatchObject(town);
    expect(wholeOf(made)).toEqual({ ...town, dot: 4 });
    expect(wholeOf(trimmed)).toBeNull();
  });

  test("도트 크기를 바꾸거나 외곽선을 둘러도 크기가 그대로다", () => {
    const lined = withOutline(withWhole(recipe, wholeSize(town, 2)), {
      color: null,
    });
    expect(wholeOf(lined)).toEqual({ ...town, dot: 2 });
    const thick = withWhole(lined, wholeSize(town, 8));
    expect(wholeOf(thick)).toEqual({ ...town, dot: 8 });
    expect(thick.nodes.map((n) => n.key)).toContain("outline");
    expect(wholeOf(withWhole(thick, wholeSize(town, 1)))?.dot).toBe(1);
  });

  test("나누어떨어지지 않으면 가장 가까운 크기로 맞춘다", () => {
    expect(wholeSize({ width: 101, height: 3 }, 8)).toEqual({
      width: 104,
      height: 8,
      dot: 8,
    });
  });

  test("큰 그림일수록 굵은 도트를 권한다", () => {
    expect(suggestDot(town, 1)).toBe(2);
    expect(suggestDot({ width: 1920, height: 1080 }, 1)).toBe(8);
    expect(suggestDot(town, 4)).toBe(4);
  });
});

describe("규격의 크기 바꾸기", () => {
  const start = READY[0].spec;

  test("지웠다가 다시 써도 기준점이 같은 비율의 자리에 있다", () => {
    let now = start;
    for (const typed of [12, 1, 0, 3, 38, 384])
      now = resized(now, start, "width", typed);
    expect(now.canvas).toEqual({ width: 384, height: 128 });
    expect(now.anchor).toMatchObject({ x: 192, y: 108 });
    expect(now.camera).toEqual(start.camera);
  });

  test("높이를 바꾸면 3D도 같은 비율로 작아져 잘리지 않는다", () => {
    let now = start;
    for (const typed of [12, 1, 0, 9, 96])
      now = resized(now, start, "height", typed);
    expect(now.camera.pixels_per_meter).toBe(48);
    expect(now.anchor.y).toBe(81);
  });

  test("도트 크기는 너비와 높이를 모두 나누는 수만 고른다", () => {
    expect(dotSizes({ width: 384, height: 256 })).toEqual([1, 2, 4, 8, 16]);
    expect(dotSizes({ width: 0, height: 256 })).toEqual([1]);
    const thick = { ...start, pixel_size: 4 };
    expect(resized(thick, thick, "width", 130).pixel_size).toBe(2);
    expect(resized(thick, thick, "width", 256).pixel_size).toBe(4);
  });
});

describe("빙 돌려 찍은 영상", () => {
  /** 15도씩 돈 24장. `bad`번은 쓸 수 없다. */
  const frames = (...bad: number[]): TurnFrame[] =>
    Array.from({ length: 24 }, (_, i) => ({
      azimuth_deg: i * 15,
      verdict: bad.includes(i) ? "blurred" : "good",
    }));
  const views = (...args: Parameters<typeof turnViews>) =>
    Object.fromEntries(turnViews(...args).map((v) => [v.side, v.frame]));

  test("앞모습과 도는 쪽으로 네 방향을 고른다", () => {
    expect(views(frames(), 0, 360, true, 4)).toEqual({
      S: 0,
      W: 6,
      N: 12,
      E: 18,
    });
    // 얼굴이 화면 오른쪽을 보면 왼쪽과 오른쪽이 바뀐다.
    expect(views(frames(), 0, 360, false, 4)).toEqual({
      S: 0,
      W: 18,
      N: 12,
      E: 6,
    });
    expect(views(frames(), 20, 360, true, 4)).toEqual({
      S: 20,
      W: 2,
      N: 8,
      E: 14,
    });
    expect(Object.keys(views(frames(), 0, 360, true, 8))).toHaveLength(8);
  });

  test("쓸 수 없는 그림은 건너뛰고, 너무 멀면 비워 둔다", () => {
    const one = views(frames(6), 0, 360, true, 4).W;
    expect(one).toBeNull();
    const fine = frames(6).flatMap((f) => [
      f,
      { azimuth_deg: f.azimuth_deg + 7.5, verdict: "good" as const },
    ]);
    expect(views(fine, 0, 360, true, 4).W).toBe(11);
    expect(nextFrame(frames(6), 5, 1)).toBe(7);
    expect(nextFrame(frames(), 0, -1)).toBe(23);
    expect(nextFrame(frames(), 23, 1)).toBe(0);
  });

  test("반 바퀴만 돌면 보이지 않는 쪽은 비운다", () => {
    expect(views(frames(), 0, 180, true, 4)).toEqual({
      S: 0,
      W: 12,
      N: 23,
      E: null,
    });
    // 가운데가 앞모습이면 두 옆모습이 있다.
    expect(views(frames(), 12, 180, true, 4)).toEqual({
      S: 12,
      W: 23,
      N: null,
      E: 0,
    });
    expect(sideFrame(frames(), 0, 180)).toEqual({ frame: 12, ahead: true });
    expect(sideFrame(frames(), 23, 180)).toEqual({ frame: 11, ahead: false });
  });

  test("앞모습 후보와 요약", () => {
    expect(frontChoices(frames(), 12)).toEqual([
      0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22,
    ]);
    expect(turnSummary(frames())).toBe("그림 24장을 살펴보았습니다.");
    expect(turnSummary(frames(3, 4))).toBe(
      "그림 24장을 살펴보았습니다. 흐린 그림 2장은 뺐습니다.",
    );
    expect(
      videoText({
        duration_ms: 5040,
        width: 1280,
        height: 720,
        fps: 24,
        color: null,
      }),
    ).toBe("5초, 1280 × 720");
  });
});

test("동작을 고르지 않았으면 늦게 온 모델이라도 첫 동작을 보여 준다", () => {
  const clips = ["걷기", "뛰기"].map((name) => ({ name, duration_ms: 1000 }));
  const moving = (all: typeof clips, type?: string) =>
    ({
      model: { clips: all },
      recipe: type && { nodes: [{ type }] },
    }) as unknown as Revision;
  expect(clipOf(undefined, undefined)).toBeNull();
  expect(clipOf(undefined, moving([]))).toBeNull();
  expect(clipOf(undefined, moving(clips))).toBe(0);
  // 방금 입힌 동작은 맨 뒤에 있다.
  expect(clipOf(undefined, moving(clips, "model_motion"))).toBe(1);
  // 사람이 멈춘 자세를 골랐으면 그대로 둔다.
  expect(clipOf(null, moving(clips))).toBeNull();
});

test("오래 걸리는 일은 지금 하는 것과 지난 시간을 보여 준다", () => {
  const event = { job_id: "a", state: "running" as const, done: 0, total: 1 };
  expect(stepText(null)).toBe("Blender를 켜고 파일을 읽고 있습니다.");
  expect(stepText({ ...event, step: null })).toBe(stepText(null));
  const step = "동작을 옮기고 있습니다";
  expect(stepText({ ...event, step })).toBe("동작을 옮기고 있습니다.");
  expect(stepText({ ...event, step, done: 12, total: 26 })).toBe(
    "동작을 옮기고 있습니다. (12/26)",
  );
  expect(elapsedText(9)).toBe("9초 지남");
  expect(elapsedText(80)).toBe("1분 20초 지남");
});

test("소리와 팔레트는 이미 그럴 때만 종류로 고를 수 있다", () => {
  expect(categoriesFor("character")).toMatchObject({ prop: "소품" });
  expect(categoriesFor("character")).not.toHaveProperty("audio");
  expect(categoriesFor("character")).not.toHaveProperty("palette");
  expect(categoriesFor("palette")).toHaveProperty("palette");
});

describe("저장하는 작업 순서", () => {
  const start = newOrder();
  const keys = (r: Recipe) => r.nodes.map((n) => n.key).join(" ");
  const linked = (r: Recipe) =>
    r.nodes.every(
      (n, i) =>
        n.inputs.image === (i ? `${r.nodes[i - 1]?.key}.image` : "$input"),
    );

  test("멈추는 곳을 한 번 넣고, 다른 단계의 자리는 그대로다", () => {
    const paused = addStep(start, "review", 1);
    expect(keys(paused)).toBe("cut review alpha trim scale");
    expect(linked(paused)).toBe(true);
    expect(stepsToAdd(paused)).not.toContain("review");
    expect(stepsToAdd(start)).toContain("review");
    expect(resultSize(paused)).toEqual({ width: 64, height: 64 });
    expect(keys(addStep(paused, "outline", 5))).toBe(
      "cut review alpha trim scale room outline",
    );
    expect(stepsText(paused)).toContain("배경 지우기, 멈추고 확인하기,");
    expect(removeStep(paused, "review")).toEqual(start);
  });
  test("누른 자리에 단계를 넣고, 옮기고, 뺀다", () => {
    expect(keys(start)).toBe("cut alpha trim scale");
    // 외곽선은 둘레를 비우는 단계와 함께 들어가고 함께 빠진다.
    const lined = addStep(start, "outline", 4);
    expect(keys(lined)).toBe("cut alpha trim scale room outline");
    expect(resultSize(lined)).toEqual({ width: 64, height: 64 });
    expect(removeStep(lined, "outline")).toEqual(start);
    // 순서에 정해진 자리가 있어도 누른 곳에 넣는다.
    const early = addStep(start, "despeckle", 1);
    expect(keys(early)).toBe("cut despeckle alpha trim scale");
    const moved = moveStep(early, "despeckle", 1);
    expect(keys(moved)).toBe("cut alpha despeckle trim scale");
    expect([lined, early, moved].every(linked)).toBe(true);
    expect(moveStep(start, "cut", -1)).toEqual(start);
    expect(addStep(start, "palette", 4, "팔레트").nodes[4]?.params).toEqual({
      ...{ space: "oklab", palette_revision_id: "팔레트", dither: 0 },
    });
  });

  test("결과의 긴 변을 고르면 여백과 도트까지 더해 그 크기가 된다", () => {
    const big = addStep(
      addStep(addStep(start, "pad", 4), "outline", 5),
      "dots",
      9,
    );
    expect(resultSize(big)).toEqual({ width: 128, height: 128 });
    const small = withResultSize(big, 32);
    expect(resultSize(small)).toEqual({ width: 32, height: 32 });
    expect(small.nodes.find((n) => n.key === "room")?.params).toMatchObject({
      left: 1,
    });
    // 여백을 빼도 결과의 크기는 그대로다.
    expect(resultSize(removeStep(big, "pad"))).toEqual(resultSize(big));
    expect(resultSize(removeStep(big, "dots"))).toEqual({
      ...{ width: 64, height: 64 },
    });
    // 줄이는 단계가 없으면 결과의 크기는 그림마다 다르다.
    const free = removeStep(big, "scale");
    expect(resultSize(free)).toBeNull();
    expect(free.nodes.some((n) => n.key === "dots")).toBe(false);
  });

  test("만든 그림에서 저장할 수 있는지 가린다", () => {
    const rev = (type: string) =>
      ({ recipe: { nodes: [{ type }] } }) as unknown as Revision;
    const made = removeStep(start, "cut");
    expect(orderOf(made, rev("background_remove"))).toEqual({ recipe: start });
    expect(orderOf(made, rev("sheet_split"))).toEqual({ recipe: made });
    const whole = withWhole(made, { width: 100, height: 50, dot: 1 });
    expect(orderOf(whole, rev("x"))).toMatchObject({
      problem: expect.stringContaining("원본 크기"),
    });
    const render = {
      ...start,
      nodes: [{ ...start.nodes[0], type: "model_render" }],
    } as unknown as Recipe;
    expect(orderOf(render, rev("x"))).toBeNull();
    expect(stepsText(addStep(start, "outline", 4))).toBe(
      "배경 지우기, 흐린 곳 정리, 둘레 자르기, 64로 줄이기, 외곽선 두르기",
    );
  });

  test("새 순서의 이름은 겹치지 않는다", () => {
    expect(freeName("새 순서", [])).toBe("새 순서");
    expect(freeName("새 순서", ["새 순서", "새 순서 2"])).toBe("새 순서 3");
  });
});

test("파일에서 가져온 것을 이름으로 알린다", () => {
  const got = (o: string[], p: string[], palettes: number) =>
    unpackedText({
      orders: o.map((name) => ({ name })),
      presets: p.map((name) => ({ name })),
      palettes,
    } as unknown as Unpacked);
  expect(got(["기사 도트 2"], ["128px"], 1)).toBe(
    "가져왔습니다: 순서 “기사 도트 2”, 규격 “128px”, 팔레트 1개",
  );
  expect(got([], ["128px"], 0)).toBe("가져왔습니다: 규격 “128px”");
});

describe("화면용 그림과 폰트", () => {
  const font = {
    family: "Tiny Test",
    style: "Regular",
    glyphs: 67,
    hangul: 3,
    variable: false,
    fs_type: 0,
    copyright: "Copyright 2026 나",
    license: "This Font is licensed under the SIL Open Font License, 1.1",
    license_url: null,
  };
  const fact = (change: object, name: string) =>
    fontFacts({ ...font, ...change }).find(([key]) => key === name)?.[1];

  test("TC-M14-02 다른 파일에 넣어도 되는지는 적힌 값마다 다르게 알린다", () => {
    const said = (fs_type: number | null) =>
      fact({ fs_type }, "게임에 넣기") ?? "";
    expect(said(0)).toMatch(/^허용/);
    expect(said(8)).toMatch(/^허용/);
    expect(said(4)).toMatch(/^보기와 인쇄만/);
    expect(said(2)).toMatch(/^금지/);
    expect(said(null)).toMatch(/^적혀 있지 않음/);
    // 여럿이 함께 켜져 있으면 가장 너그러운 것을 따른다.
    expect(said(2 | 8)).toBe(said(8));
    expect(said(0x100)).toContain("일부 글자만");
    expect(new Set([0, 8, 4, 2, null].map(said)).size).toBe(5);
  });

  test("한글이 얼마나 들었는지 알린다", () => {
    expect(fact({ hangul: 0 }, "한글")).toBe("없음");
    expect(fact({ hangul: 11172 }, "한글")).toBe("모두 있음");
    expect(fact({ hangul: 2350 }, "한글")).toBe("2,350자 (모두 11,172자)");
  });

  test("OFL이라고 적힌 폰트만 라이선스를 채워 준다", () => {
    expect(fontTerms(font)).toMatchObject({
      spdx: "OFL-1.1",
      commercial_use: "yes",
      attribution_text: "Copyright 2026 나",
    });
    const url = "http://scripts.sil.org/OFL";
    expect(fontTerms({ ...font, license: null, license_url: url })).not.toBe(
      null,
    );
    expect(fontTerms({ ...font, license: "All rights reserved" })).toBe(null);
  });

  test("폰트는 만들 것 없이 바로 쓸지 묻는다", () => {
    const file = { ...row, width: null, height: null, format: "ttf" };
    expect(kindOf(file)).toBe("폰트");
    expect(rowStatus({ ...file, state: "draft" })).toBe("원본");
    expect(rowStatus({ ...file, format: "woff2" })).toBe("보관만");
    const r = { format: "otf", state: "draft", origin: "original" } as Revision;
    expect(firstAsk(r, false)).toBe("decide");
    expect(Object.keys(categoriesFor("ui"))).not.toContain("font");
  });

  test("TC-M14-01 늘어나는 가운데가 없으면 알린다", () => {
    const at = (left: number, top: number, right: number, bottom: number) =>
      sliceProblem(24, 16, { left, top, right, bottom });
    expect(at(3, 2, 5, 4)).toBe(null);
    expect(at(0, 0, 5, 0)).toBe(null);
    expect(at(12, 2, 12, 4)).not.toBe(null);
    expect(at(3, 9, 5, 8)).not.toBe(null);
    expect(at(0, 0, 0, 0)).not.toBe(null);
  });
});

describe("이펙트", () => {
  test("TC-M15-01 어떻게 보여 줄지 말로 알린다", () => {
    expect(effectText({ effect: { blend: "add", looped: false } })).toBe(
      "빛나게 겹치고 한 번만 보여 줍니다.",
    );
    expect(effectText({ effect: { blend: "normal", looped: true } })).toBe(
      "보통으로 겹치고 계속 되풀이합니다.",
    );
    expect(effectText({})).toContain("정하면");
  });
});

describe("캐릭터 파츠", () => {
  const row = (id: string, name: string) => ({ revision_id: id, name });

  test("이름을 보고 무엇인지 짐작한다", () => {
    const guess = (names: string[]) => names.map(guessSlot);
    expect(guess(["hair_red", "앞머리", "머리카락 2"])).toEqual(
      Array(3).fill("hair"),
    );
    expect(guess(["투구", "iron helmet", "검", "longsword"])).toEqual([
      "hat",
      "hat",
      "right_hand",
      "right_hand",
    ]);
    expect(guess(["방패", "cape", "얼굴 1", "머리", "갑옷", "무엇"])).toEqual([
      "left_hand",
      "back",
      "face",
      "head",
      "clothes",
      "clothes",
    ]);
  });

  test("고른 그림에서 몸을 찾고 나머지를 아래에서 위로 놓는다", () => {
    const made = addParts(null, [
      row("h", "hat"),
      row("b", "body_walk"),
      row("c", "shirt"),
      row("w", "sword"),
      row("r", "hair"),
    ]);
    expect(made.body).toBe("b");
    expect(made.layers.map((l) => l.item)).toEqual(["c", "r", "h", "w"]);
    // 몸이라는 이름이 없으면 먼저 고른 것이 몸이다.
    const first = addParts(null, [row("x", "기사"), row("y", "모자")]);
    expect([first.body, first.layers.length]).toEqual(["x", 1]);
    // 이미 몸이 있으면 바꾸지 않고, 손으로 정한 차례도 그대로 둔다.
    const swapped = { ...made, layers: [...made.layers].reverse() };
    const more = addParts(swapped, [row("b2", "body 2")]);
    expect(more.body).toBe("b");
    expect(more.layers.map((l) => l.item).filter((i) => i !== "b2")).toEqual([
      "w",
      "h",
      "r",
      "c",
    ]);
  });

  test("종류를 바꾸면 그 종류의 자리로 옮긴다", () => {
    const made = addParts(null, [
      row("b", "body"),
      row("a", "shirt"),
      row("x", "무엇"),
      row("h", "hair"),
    ]);
    expect(made.layers.map((l) => l.item)).toEqual(["a", "x", "h"]);
    const hat = placePart(made.layers, 1, "hat");
    expect(hat.map((l) => l.item)).toEqual(["a", "h", "x"]);
    expect(hat[2]?.slot).toBe("hat");
  });

  test("결과의 이름과 물을 것이 맞다", () => {
    const op = addParts(null, [row("b", "body"), row("a", "shirt")]);
    const of = (type: string, params: unknown) =>
      ({
        id: "r",
        seq: 2,
        origin: "derived",
        state: "in_review",
        format: "png",
        recipe: { nodes: [{ type, params }] },
      }) as unknown as Revision;
    const made = of("sheet_layers", op);
    expect(revisionName(made)).toBe("2번 파츠 겹친 결과");
    expect(firstAsk(made, false)).toBe("decide");
    expect(baseOf([made], made)).toBe(made);
    expect(partsOf(made)).toEqual(op);
    expect(partsOf(of("sheet_split", {}))).toBeNull();
    expect(stepAt("parts", null)).toBe("make");
  });
});
