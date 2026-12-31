import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import {
  Fragment,
  lazy,
  type ReactNode,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { Route, Screen } from "./app";
import { BasePanel, BlendPanel } from "./bases";
import type { AppError } from "./bindings/AppError";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { Category } from "./bindings/Category";
import type { Decision } from "./bindings/Decision";
import type { Finding } from "./bindings/Finding";
import type { Fit } from "./bindings/Fit";
import type { PreviewInfo } from "./bindings/PreviewInfo";
import type { Project } from "./bindings/Project";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import type { SheetMeta } from "./bindings/SheetMeta";
import { Compare, type Shown, type Spot } from "./compare";
import {
  useAction,
  useAsset,
  usePresets,
  useRevisionJob,
  useStances,
  useStrangeBones,
} from "./data";
import { EditPanel, EffectDialog } from "./effect";
import { FontView } from "./font";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import {
  type Ask,
  approvalProblem,
  attachedTo,
  baseOf,
  CATEGORY,
  categoriesFor,
  clipOf,
  comparable,
  deletedText,
  drawable,
  effectText,
  fileSize,
  findingSummary,
  firstAsk,
  fitSource,
  fontFacts,
  isAse,
  isImage,
  isModel,
  isPalette,
  isSound,
  isVideo,
  keepsSize,
  type ModelPart,
  measuredText,
  missingText,
  modelFacts,
  money,
  ORIGIN,
  openErrors,
  orderOf,
  partsOf,
  placesOf,
  RIGHTS,
  receivedText,
  reduceSource,
  retopoSource,
  revisionName,
  rowStatus,
  SEVERITY,
  STATE,
  shownModel,
  splitsTile,
  suggestDot,
  tagNames,
  tileDot,
  tileSize,
  unseen,
  wholeOf,
  wholeSize,
  withOutline,
  withSnap,
  withStep,
  withWhole,
} from "./logic";
import { isMap, MapView } from "./map";
import {
  AttachPanel,
  CharacterPanel,
  MotionPanel,
  NormalizePanel,
  PartsPanel,
  ReducePanel,
  RenderPanel,
  RetopoPanel,
  TexturePanel,
  UnwrapPanel,
} from "./model";
import { NineDialog } from "./nine";
import { SaveOrderDialog, StepFields } from "./order";
import { PresetDialog, SCALE } from "./preset";
import { StartPanel } from "./sets";
import {
  AsepritePanel,
  BackgroundPanel,
  DepthPanel,
  Player,
  SheetPanel,
  TileDialog,
  useSheet,
  VectorPanel,
} from "./sheet";
import { OggPanel, SoundView } from "./sound";
import { SourceDialog } from "./source";
import { TagDialog } from "./tags";
import {
  Back,
  Badge,
  CheckBox,
  Choice,
  Dock,
  ErrorBox,
  Labeled,
  More,
  type MoreProps,
  Side,
  Status,
  Thumb,
} from "./ui";
import { TurnPanel, VideoView } from "./video";

const Viewer = lazy(() => import("./viewer"));

const NONE: number[] = [];

type At = Extract<Route, { at: "asset" }>;

export function AssetScreen(
  props: Screen & {
    route: At;
    /** 아래 칸에서 묻는 것이 바뀌었다. 위쪽 순서가 따라간다. */
    onAsk: (ask: Ask) => void;
    /** "정보와 출처"를 열어 두었는가. 다음 에셋에서도 그대로다. */
    info: boolean;
    setInfo: (open: boolean) => void;
    /** 모든 에셋에서 고른 것에서 뺀다. */
    unselect: (id: string) => void;
    /** 다른 프로젝트로 옮겨 간다. */
    enter: (projectId: string) => void;
  },
) {
  const { route, go, enter, project } = props;
  const id = route.ids[route.index] ?? "";
  const detail = useAsset(id);
  // 출처를 따라가면 다른 프로젝트의 에셋이 열린다. 이쪽 규격으로 고치지 않게 그 프로젝트로 옮겨 간다.
  const home = detail.data?.project_id ?? project.id;
  useEffect(() => {
    if (home !== project.id) enter(home);
  }, [home, project.id, enter]);
  const step = (by: number) => go({ ...route, index: route.index + by });
  const { busy, error, run } = useAction();
  const deleted = detail.data?.deleted ?? false;
  const remove = () =>
    run(async () => {
      await ipc.assetDelete([id], !deleted);
      props.unselect(id);
      if (deleted) return props.notify("에셋을 되살렸습니다");
      // 확인하던 중이면 다음 것으로 넘어간다. 지운 것은 "이전"에도 나오지 않는다.
      const ids = route.ids.filter((other) => other !== id);
      if (route.review && ids.length)
        go({ ...route, ids, index: Math.min(route.index, ids.length - 1) });
      else go({ at: route.review ? "home" : "library" });
      props.notify(deletedText(1), () => ipc.assetDelete([id], false));
    });
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ErrorBox error={error ?? detail.error} />
      {detail.data && (
        <Detail
          key={project.id}
          {...props}
          detail={detail.data}
          review={route.review}
          busy={busy}
          remove={remove}
          steps={
            route.ids.length > 1 && (
              <div className="flex items-center gap-2">
                <span className="float whitespace-nowrap">
                  {route.review ? "확인 " : ""}
                  {route.index + 1} / {route.ids.length}
                </span>
                <button
                  type="button"
                  className="btn"
                  disabled={route.index === 0}
                  onClick={() => step(-1)}
                >
                  이전
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={route.index + 1 >= route.ids.length}
                  onClick={() => step(1)}
                >
                  다음
                </button>
              </div>
            )
          }
          onDecided={(text) => {
            if (!route.review) return;
            if (route.index + 1 < route.ids.length) step(1);
            else go({ at: "home" });
            props.notify(text);
          }}
        />
      )}
    </div>
  );
}

const shown = (r: Revision): Shown => ({
  url: thumbUrl(r.id, "full"),
  label: `${revisionName(r)} ${r.width} × ${r.height}`,
  width: r.width ?? 1,
  height: r.height ?? 1,
  converted: r.origin !== "original",
});
/** 자세한 설정에서 먼저 할 일이 있는 원본. 펼쳐 두지 않으면 모르고 지나친다. */
const needsMore = (r: Revision | undefined) =>
  r?.origin === "original" &&
  (r.animated || r.format === "svg" || (isAse(r.format) && !isImage(r)));

function Detail(
  props: Screen & {
    detail: AssetDetail;
    onAsk: (ask: Ask) => void;
    info: boolean;
    setInfo: (open: boolean) => void;
    review: boolean;
    busy: boolean;
    /** 에셋을 지우거나, 지운 에셋을 되살린다. */
    remove: () => void;
    steps: ReactNode;
    onDecided: (text: string) => void;
  },
) {
  const { detail, project, go } = props;
  const { row, revisions } = detail;
  const original = revisions.at(-1);
  const [chosenLeft, setLeft] = useState<string>();
  const [rightId, setRight] = useState(row.revision_id);
  const [preview, setPreview] = useState<PreviewInfo | null>(null);
  const [spot, setSpot] = useState<Spot | null>(null);
  /** 3D 화면에서 짚어 보는 검사 규칙. */
  const [marked, setMarked] = useState<string | null>(null);
  const [dialog, setDialog] = useState<
    "source" | "tags" | "order" | "nine" | "effect" | null
  >(null);
  const [moreOpen, setMoreOpen] = useState(
    needsMore(revisions.find((r) => r.id === row.revision_id)),
  );
  const { info, setInfo } = props;
  const side = moreOpen ? "more" : info ? "info" : null;
  const setSide = (which: "info" | "more" | null) => {
    setMoreOpen(which === "more");
    setInfo(which === "info");
  };
  /** 아래 칸에서 묻는 것을 사람이 바꿨을 때. */
  const [asked, setAsked] = useState<Ask | null>(null);
  /** 시트를 움직이는 대신 통째로 본다. */
  const [flat, setFlat] = useState(false);
  const right = revisions.find((r) => r.id === rightId) ?? revisions[0];
  const strange = useStrangeBones(right);
  const ask =
    asked ??
    (right
      ? firstAsk(right, props.review, detail.base, detail.row.category)
      : "make");
  const showPreview = useCallback((next: PreviewInfo | null) => {
    setSpot(null);
    setPreview(next);
  }, []);
  const { onAsk } = props;
  useEffect(() => onAsk(ask), [onAsk, ask]);
  // 모델은 면을 줄이거나 다시 짠 것만 처음부터 그 전과 나란히 보여 준다.
  const leftId =
    chosenLeft ??
    (right?.model
      ? right !== retopoSource(revisions, right) && right.parent_id
      : original?.id);
  const left = revisions.find(
    (r) =>
      r.id === leftId && r.id !== right?.id && right && comparable(right, r),
  );
  // 새 결과를 고를 때 그 결과의 정보가 아직 없을 수 있어, 첫 동작은 그릴 때 정한다.
  const [chosenClip, setClip] = useState<number | null>();
  const clip = clipOf(chosenClip, right);
  /** GLB에 든 물체와, 필요 없어 꺼 둔 것. 쓸지 정할 때는 파일에 든 그대로 보여 준다. */
  const [parts, setParts] = useState<ModelPart[]>([]);
  const [off, setOff] = useState<number[]>([]);
  const hidden = ask === "make" ? off : NONE;
  const image = right !== undefined && isImage(right);
  const sheet = useSheet(image ? right.id : null).data;
  const [tag, setTag] = useState<string | null>(null);
  const presets = usePresets().data;
  // 기준점은 지금 프로젝트 규격이 아니라 그 그림을 만든 규격에서 찾는다.
  const madeWith = preview
    ? project.preset_revision_id
    : right?.recipe?.preset_revision_id;
  const spec = presets?.find((p) => p.id === madeWith)?.spec;
  const findings = useQuery({
    // 모델은 저장해 둔 결과 대신 지금 프로젝트의 규격으로 새로 검사한다.
    queryKey: ["findings", right?.id, right?.model && project],
    queryFn: () =>
      right?.model
        ? ipc.modelCheck(right.id, project.id)
        : ipc.revisionFindings(right?.id ?? ""),
    enabled: right !== undefined,
  });
  const diff = useQuery({
    queryKey: ["compare", left?.id, right?.id],
    queryFn: () => ipc.revisionCompare(left?.id ?? "", right?.id ?? ""),
    enabled: Boolean(left && image),
    // 차이 그림은 Rust가 몇 개만 기억하므로 다시 볼 때 새로 만든다.
    staleTime: 0,
    gcTime: 0,
  });
  const pick = (id: string) => {
    setPreview(null);
    setSpot(null);
    setMarked(null);
    setAsked(null);
    setFlat(false);
    setTag(null);
    setRight(id);
    setClip(undefined);
    setParts([]);
    setOff([]);
  };
  // 여러 일을 이어서 하면 마지막 결과를 연다. 그림을 그렸으면 그 그림이다.
  const chain = useRevisionJob((first, _, all) => {
    const sheets = all.flatMap((o) =>
      o.asset_id && o.asset_id !== row.id ? [o.asset_id] : [],
    );
    if (!sheets.length) return pick(all.at(-1)?.revision_id ?? first);
    go({ at: "asset", ids: sheets, index: 0, review: false });
    props.notify(
      `그림 ${sheets.length}개를 만들었습니다. 모델은 "${row.name}"에 있습니다`,
    );
  });
  // 멈추면 정할 모델을 보여 준다.
  const { waiting: made } = chain;
  const seen = useRef<string | null>(null);
  useEffect(() => {
    if (made && made !== seen.current) pick(made);
    seen.current = made;
  });
  // 가장 새 결과를 보고 있었으면 그다음 결과도 저절로 연다. 옛 결과를 골라 보는 중이면 그대로 둔다.
  const newest = useRef(row.revision_id);
  useEffect(() => {
    const before = newest.current;
    newest.current = row.revision_id;
    // 이어서 하는 동안 단계마다 화면을 바꾸지 않는다.
    if (chain.jobId || chain.working) return;
    if (before !== row.revision_id && rightId === before) pick(row.revision_id);
  });
  if (!right || !original) return null;
  const readable = revisions.findLast((r) => r.model);
  const model = right.model && shownModel(right.model, parts, hidden);
  // 끈 물체의 차례는 보고 있는 GLB의 것이다.
  const source = hidden.length ? right : fitSource(revisions, right);

  const sound = isSound(original.format);
  const base = baseOf(revisions, right);
  const rightShown = preview
    ? {
        url: previewUrl(preview.id),
        label: `미리보기(저장 안 됨) ${preview.width} × ${preview.height}`,
        width: preview.width,
        height: preview.height,
        converted: true,
      }
    : shown(right);
  const fits =
    spec &&
    rightShown.width === spec.canvas.width &&
    rightShown.height === spec.canvas.height;
  const measured = measuredText(right.recipe, right.model);
  const light = reduceSource(revisions, right);
  const firm = retopoSource(revisions, right);
  const woven = right.recipe?.nodes[0]?.type === "model_retopo";
  const waiting = unseen(right);
  const whole = !preview && right.recipe ? wholeOf(right.recipe) : null;
  const found = preview?.findings ?? findings.data ?? [];
  const tile = tileSize(row.category, sheet);
  const moving = image && !preview && !tile && sheet && sheet.frames.length > 1;
  // 방향이 여럿이면 하나씩 보여 준다.
  const part = tag ?? (sheet?.tags.length ? "0" : "all");
  const decidable =
    image ||
    right.font !== null ||
    (right.format === "ogg" && right.audio !== null) ||
    (right.model !== null && findings.data !== undefined);
  const makeable =
    (image && !measured) || (right.model !== null && !waiting) || sound;
  const order = right.recipe && orderOf(right.recipe, base);
  const FilePanel = right.format === "svg" ? VectorPanel : SheetPanel;
  const toggle = (which: "info" | "more") =>
    setSide(side === which ? null : which);
  const closeSide = () => setSide(null);
  const more = { open: side === "more", toggle: () => toggle("more") };
  const back =
    firstAsk(right, false, detail.base, row.category) === "decide"
      ? () => setAsked("decide")
      : undefined;

  const fitted = found.filter((f) => f.rule_id.startsWith("attach."));
  const attachPanel = (
    <AttachPanel
      key={`attach${right.id}`}
      project={project}
      revision={right}
      onSaved={pick}
    >
      {fitted.length > 0 && (
        <ul className="space-y-2">
          {fitted.map((f) => (
            <FindingItem
              key={f.message}
              finding={f}
              onSpot={setSpot}
              marked={marked}
              onMark={setMarked}
            />
          ))}
        </ul>
      )}
    </AttachPanel>
  );
  // 붙인 직후에는 자리를 고치거나 하나 더 붙이는 일이 많다.
  const justPut = right.recipe?.nodes[0]?.type === "model_attach";
  const retopoPanel = firm.format === "glb" && firm.model && (
    <RetopoPanel
      key={`retopo${right.id}`}
      project={project}
      source={firm}
      model={firm.model}
      waiting={waiting}
      onSaved={pick}
    />
  );
  // 살펴보기 전에는 다시 짜는 것 말고 이어서 할 수 있는 일이 없다.
  const panels = waiting
    ? retopoPanel
    : !preview && (
        <>
          {justPut && attachPanel}
          {model && model.bones > 0 && (
            <CharacterPanel
              key={`chain${right.id}`}
              project={project}
              revision={right}
              model={model}
              clip={clip}
              hidden={hidden}
              attached={attachedTo(revisions, right)}
              job={chain}
            />
          )}
          {parts.length > 1 && (
            <PartsPanel
              key={`parts${right.id}`}
              project={project}
              revision={right}
              parts={parts}
              hidden={hidden}
              onHide={setOff}
              onSaved={pick}
            />
          )}
          {right.format === "glb" && model && model.bones > 0 && !strange && (
            <>
              <MotionPanel
                key={`motion${right.id}`}
                project={project}
                revision={right}
                onSaved={pick}
              />
              {!justPut && attachPanel}
            </>
          )}
          {light.format === "glb" && light.model && (
            <ReducePanel
              key={`light${right.id}`}
              project={project}
              source={light}
              model={light.model}
              report={light === right ? null : measured}
              onSaved={pick}
            />
          )}
          {retopoPanel}
          {right.format === "glb" && model && (
            <TexturePanel
              key={`texture${right.id}`}
              project={project}
              revision={right}
              model={model}
              onSaved={pick}
            />
          )}
          {right.format === "glb" && model && (
            <UnwrapPanel
              key={`uv${right.id}`}
              project={project}
              revision={right}
              model={model}
              onSaved={pick}
            />
          )}
          {source?.model && (
            <NormalizePanel
              key={`fit${right.id}`}
              project={project}
              original={source}
              model={(source === right && model) || source.model}
              hidden={hidden}
              onSaved={pick}
            />
          )}
          {isAse(right.format) && (
            <AsepritePanel
              key={`ase${right.id}`}
              project={project}
              revision={right}
              onSaved={pick}
            />
          )}
          {image && right.format !== "svg" && (
            <BackgroundPanel
              key={`matte${right.id}`}
              project={project}
              revision={right}
              onSaved={pick}
            />
          )}
          {image && right.format !== "svg" && (
            <StartPanel
              key={`start${base.id}`}
              project={project}
              go={go}
              name={row.name}
              revisionId={base.id}
            />
          )}
          {image && right.format !== "svg" && (
            <DepthPanel
              key={`depth${right.id}`}
              project={project}
              revision={right}
              onMade={(id) =>
                go({ at: "asset", ids: [id], index: 0, review: false })
              }
            />
          )}
          {image && (
            <FilePanel
              key={`sheet${right.id}`}
              project={project}
              category={row.category}
              revision={right}
              onSaved={pick}
            />
          )}
          {decidable && ask === "make" && !back && (
            <section className="panel space-y-2">
              <h2>바꾸지 않고 쓰기</h2>
              <p>이 파일을 그대로 게임에 넣을 때만 고르세요.</p>
              <button
                type="button"
                className="btn"
                onClick={() => {
                  setAsked("decide");
                  closeSide();
                }}
              >
                그대로 쓸지 정하기
              </button>
            </section>
          )}
        </>
      );
  const unlicensed = right.font !== null && row.rights !== "cleared";
  // 도트로 바꾸면 테두리가 새 그림으로 이어지지 않으므로, 만든 다음에 정하게 한다.
  const layered = partsOf(right);
  const nine = image && row.category === "ui" && sheet === null && !preview;
  const sliced = right.recipe?.nodes[0]?.type === "nine_slice";
  const effect = row.category === "vfx" && image && !preview && sheet;
  const slicer = nine && (
    <button type="button" className="btn" onClick={() => setDialog("nine")}>
      {sliced ? "늘어나는 부분 고치기" : "늘어나는 부분 정하기"}
    </button>
  );
  const view = moving && (
    <button type="button" className="btn" onClick={() => setFlat(!flat)}>
      {flat ? "움직임 보기" : "시트 전체 보기"}
    </button>
  );

  return (
    <div className="work">
      {revisions.length > 1 && (
        <Strip
          revisions={revisions}
          left={left?.id}
          right={preview ? undefined : right.id}
          setLeft={setLeft}
          setRight={pick}
          notify={props.notify}
        />
      )}
      <div className="view stage">
        {moving && !flat ? (
          <Player
            key={right.id}
            url={thumbUrl(right.id, "full")}
            meta={sheet}
            part={part}
            onPart={setTag}
          >
            {view}
          </Player>
        ) : image ? (
          <Compare
            left={preview ? shown(base) : left ? shown(left) : null}
            right={rightShown}
            diff={preview ? undefined : diff.data}
            anchor={fits ? spec.anchor : null}
            dot={whole?.dot ?? (fits ? spec.pixel_size : 1)}
            spot={spot}
          >
            {view}
          </Compare>
        ) : right.model?.meshes === 0 ? (
          <p className="m-auto max-w-xl p-6 pb-20 text-center">
            모양 없이 동작만 든 파일입니다.
          </p>
        ) : right.model && drawable(right) ? (
          <Suspense>
            <Viewer
              key={right.id}
              revision={right}
              beside={left}
              places={placesOf(found.find((f) => f.message === marked))}
              clip={clip}
              onClip={setClip}
              hidden={hidden}
              onParts={setParts}
            />
          </Suspense>
        ) : right.font ? (
          <FontView key={right.id} revisionId={right.id} font={right.font} />
        ) : (
          <div className="m-auto w-full max-w-xl p-6 pb-20">
            {sound ? (
              <SoundView
                key={ask}
                revision={ask === "make" ? original : right}
                bare={ask === "make"}
              />
            ) : isVideo(right.format) ? (
              <VideoView revision={right} />
            ) : isMap(right.format) ? (
              <MapView revision={right} missing={detail.missing_files} />
            ) : (
              <p className="text-center">
                {right.model
                  ? "OBJ와 FBX는 100MB까지만 모양을 보여 줍니다. 정보와 검사 결과는 “정보와 출처”에 있습니다."
                  : isPalette(right.format)
                    ? "팔레트입니다. 프로젝트 규격에서 골라 쓸 수 있습니다."
                    : isModel(right.format)
                      ? "읽은 정보가 없습니다. 원본을 다시 가져오면 정보를 읽거나 읽지 못한 까닭을 알려 줍니다."
                      : right.format === "blend"
                        ? "Blender로 작업한 파일입니다. GLB로 바꾸면 모양을 볼 수 있습니다."
                        : right.format === "efkefc"
                          ? "Effekseer로 만든 이펙트입니다. 움직이는 모습은 Effekseer에서 볼 수 있습니다."
                          : "이 형식은 아직 그림으로 볼 수 없어 원본만 보관합니다."}
              </p>
            )}
          </div>
        )}
        <div className="pointer-events-none absolute inset-x-3 bottom-3 flex items-end justify-between gap-3 text-ink *:pointer-events-auto max-[900px]:flex-wrap">
          <div className="float flex min-w-0 items-center gap-3">
            <button
              type="button"
              className="flex shrink-0 items-center gap-1 hover:text-ink"
              onClick={() => go({ at: "library" })}
            >
              <ArrowLeft size={16} aria-hidden />
              목록
            </button>
            <h1 className="truncate text-base text-ink">{row.name}</h1>
            <Badge row={row} />
            <button
              type="button"
              className="link shrink-0"
              aria-expanded={side === "info"}
              onClick={() => toggle("info")}
            >
              정보와 출처
            </button>
          </div>
          {props.steps}
        </div>
      </div>
      {side === "info" && (
        <Side title="정보와 출처" onClose={closeSide}>
          <Info
            {...props}
            revision={right}
            original={original}
            edit={setDialog}
          >
            {measured && <p className="py-4">{measured}</p>}
            {(right.model || right.format === "blend") && (
              <BasePanel
                key={`base${detail.base}${detail.row.category}`}
                detail={detail}
                skeleton={readable?.model?.skeleton}
                go={go}
                notify={props.notify}
              />
            )}
            {(image || right.model || found.length > 0) && (
              <Findings
                findings={found}
                busy={right.model !== null && findings.isPending}
                error={findings.error}
                original={
                  image &&
                  !preview &&
                  right.origin === "original" &&
                  right.state !== "approved"
                }
                onSpot={(at) => {
                  setFlat(true);
                  setSpot(at);
                }}
                marked={marked}
                onMark={setMarked}
              />
            )}
          </Info>
        </Side>
      )}
      {detail.deleted ? (
        <Dock
          title="지운 에셋입니다."
          about="되살리면 목록에 다시 나옵니다."
          actions={
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={props.busy}
              onClick={props.remove}
            >
              되살리기
            </button>
          }
        />
      ) : decidable && findings.isPending ? (
        <Dock title="검사하고 있습니다" />
      ) : decidable && ask === "decide" ? (
        <Decide
          key={`${right.id}${right.state}`}
          project={project}
          revision={right}
          findings={findings.data ?? []}
          unchecked={image && right.origin === "original"}
          noun={image ? "그림" : right.font ? "폰트" : sound ? "소리" : "모델"}
          unlicensed={unlicensed}
          onDecided={props.onDecided}
          onInfo={() => setSide("info")}
          onExport={() => go({ at: "export", revisionIds: [right.id] })}
          onMake={makeable ? () => setAsked("make") : undefined}
          more={(image && !makeable) || waiting ? more : undefined}
        >
          {unlicensed && (
            <div className="flex items-center justify-between gap-3">
              <p className="text-warn">
                폰트는 취미로 만드는 게임에도 라이선스가 있어야 넣을 수
                있습니다.
              </p>
              <button
                type="button"
                className="btn shrink-0"
                onClick={() => setDialog("source")}
              >
                라이선스 적기
              </button>
            </div>
          )}
          {slicer && <div className="flex justify-end">{slicer}</div>}
          {effect && (
            <div className="flex items-center justify-between gap-3">
              <p>{effectText(sheet)}</p>
              <button
                type="button"
                className="btn shrink-0"
                onClick={() => setDialog("effect")}
              >
                {sheet.effect ? "이펙트 고치기" : "이펙트로 맞추기"}
              </button>
            </div>
          )}
          {layered && !props.busy && (
            <div className="flex justify-end">
              <button
                type="button"
                className="btn"
                onClick={() =>
                  go({ at: "parts", start: layered, assetId: detail.row.id })
                }
              >
                파츠 바꾸기
              </button>
            </div>
          )}
          {order && (
            <div className="flex justify-end">
              <button
                type="button"
                className="btn"
                onClick={() => setDialog("order")}
              >
                이 순서 저장하기
              </button>
            </div>
          )}
          {woven && (
            <WovenGuide revision={right} waiting={waiting} report={measured} />
          )}
          {moving && sheet.tags.length > 1 && (
            <Parts
              revision={right}
              meta={sheet}
              part={flat ? null : part}
              onPart={(next) => {
                setFlat(false);
                setTag(next);
              }}
            />
          )}
        </Decide>
      ) : image && makeable ? (
        <Settings
          key={`settings ${right.id}`}
          project={project}
          category={row.category}
          base={base}
          from={right.id === base.id ? null : right.recipe}
          previewing={preview !== null}
          onPreview={showPreview}
          onSaved={pick}
          more={more}
          back={back}
        >
          {panels}
        </Settings>
      ) : model?.meshes === 0 ? (
        <Dock
          title="다른 모델에 입히는 동작입니다"
          about="사람 모양의 뼈대가 든 모델을 열고, 자세한 설정의 “동작 입히기”에서 고르세요."
        />
      ) : model ? (
        <RenderPanel
          key={right.id}
          project={project}
          revision={right}
          model={model}
          clip={clip}
          hidden={hidden}
          onMade={(id) =>
            go({ at: "asset", ids: [id], index: 0, review: false })
          }
          onSettings={() => go({ at: "settings" })}
          more={more}
          back={back}
        >
          {panels}
        </RenderPanel>
      ) : sound ? (
        <OggPanel
          key={`ogg${right.id}`}
          project={project}
          original={original}
          made={right.recipe}
          onSaved={pick}
          back={back}
        />
      ) : right.format === "blend" ? (
        <BlendPanel
          key={right.id}
          project={project}
          revision={right}
          onSaved={pick}
          onSettings={() => go({ at: "settings" })}
        />
      ) : right.format === "efkefc" ? (
        <EditPanel
          key={right.id}
          revision={right}
          onSaved={pick}
          onSettings={() => go({ at: "settings" })}
        />
      ) : isVideo(right.format) ? (
        <TurnPanel
          key={right.id}
          project={project}
          revision={right}
          onStart={(jobId) => go({ at: "sets", jobId })}
        />
      ) : (
        <Dock
          title="보관만 하는 파일입니다"
          about="원본 파일은 언제든 그대로 남아 있습니다."
          actions={isAse(right.format) && <More {...more} />}
        />
      )}
      {side === "more" &&
        (ask === "decide" || !(image || right.model)) &&
        !detail.deleted && (
          <Side title="자세한 설정" onClose={closeSide}>
            {panels}
          </Side>
        )}
      {dialog === "order" && order && (
        <SaveOrderDialog
          order={order}
          base={base}
          name={row.name}
          onClose={() => setDialog(null)}
          onSaved={(saved) => {
            setDialog(null);
            props.notify(
              `“${saved.name}” 순서를 저장했습니다. 모든 에셋에서 그림을 여러 개 고르고 “저장한 순서로 하기”를 누르면 똑같이 합니다.`,
            );
          }}
        />
      )}
      {dialog === "nine" && (
        <NineDialog
          project={project}
          revision={right}
          onClose={() => setDialog(null)}
          onSaved={(id) => {
            setDialog(null);
            pick(id);
          }}
        />
      )}
      {dialog === "effect" && (
        <EffectDialog
          project={project}
          revision={right}
          onClose={() => setDialog(null)}
          onSaved={(id) => {
            setDialog(null);
            pick(id);
          }}
        />
      )}
      {dialog === "tags" && (
        <TagDialog
          rows={[row]}
          onClose={() => setDialog(null)}
          onSaved={() => setDialog(null)}
        />
      )}
      {dialog === "source" && (
        <SourceDialog
          assetIds={[row.id]}
          onClose={() => setDialog(null)}
          onSaved={(text) => {
            setDialog(null);
            props.notify(text);
          }}
        />
      )}
    </div>
  );
}

/** 이 에셋이 무엇이고 어디에서 왔는지. */
function Info(
  props: Pick<Screen, "go"> & {
    detail: AssetDetail;
    revision: Revision;
    original: Revision;
    busy: boolean;
    remove: () => void;
    edit: (what: "source" | "tags") => void;
    children: ReactNode;
  },
) {
  const { detail, revision, original } = props;
  const from = detail.shared;
  const rights = useQuery({
    queryKey: ["rights", revision.id],
    queryFn: () => ipc.rightsGet(revision.id),
  });
  const { error, run } = useAction();
  return (
    <>
      <p className="border-b border-line py-3 text-soft">
        {CATEGORY[detail.row.category]}, {rowStatus(detail.row)}
      </p>
      {(isImage(revision) || revision.model || revision.format === "blend") && (
        <section className="panel space-y-2">
          <Choice
            label="종류"
            value={detail.row.category}
            options={categoriesFor(detail.row.category)}
            hint="종류에 맞춰 크기와 모양을 검사합니다. 잘못 골랐으면 여기서 바꾸세요."
            onChange={(category) =>
              run(() => ipc.assetCategory(detail.row.id, category))
            }
          />
          <ErrorBox error={error} />
        </section>
      )}
      {props.children}
      <section className="panel space-y-2">
        <h2>출처와 권리</h2>
        <p>
          얻은 방법:{" "}
          {from ? (
            <>
              {from.project} 프로젝트의{" "}
              <button
                type="button"
                className="link"
                onClick={() =>
                  props.go({
                    at: "asset",
                    ids: [from.asset_id],
                    index: 0,
                    review: false,
                  })
                }
              >
                {from.asset}
              </button>
              에서 가져온 것
            </>
          ) : (
            ORIGIN[detail.source.origin]
          )}
          {detail.source.creator && `, 제작자 ${detail.source.creator}`}
        </p>
        {detail.source.tool && (
          <p className="select-text">
            만든 도구: {detail.source.tool}
            {detail.source.tool_version && `, ${detail.source.tool_version}`}
          </p>
        )}
        {detail.generated && (
          <>
            <p className="select-text">
              설명: {detail.generated.request.prompt}
            </p>
            <p>
              비용:{" "}
              {detail.generated.spent_micros === null
                ? `서비스가 알려 주지 않음 (허락한 금액 ${money(detail.generated.approved_micros)})`
                : money(detail.generated.spent_micros)}
              {detail.generated.spent_micros === 0 &&
                " (무료나 구독 횟수를 씀)"}
            </p>
          </>
        )}
        {detail.received && <p>{receivedText(detail.received)}</p>}
        {detail.source.url && (
          <p className="select-text">{detail.source.url}</p>
        )}
        {detail.licenses.map((l) => (
          <p key={l.id}>
            {l.terms.name}
            {l.proof_hash ? " (증빙 있음)" : " (증빙 없음)"}
          </p>
        ))}
        {rights.data && (
          <>
            <p className="font-medium">
              {RIGHTS[rights.data.state]}.{" "}
              {rights.data.state === "cleared"
                ? "상업용으로 쓸 수 있음"
                : "상업용으로 내보낼 수 없음"}
            </p>
            <ul className="text-warn">
              {rights.data.problems.map((p) => (
                <li key={p.asset_id}>
                  {p.asset_id === detail.row.id ? (
                    p.asset_name
                  ) : (
                    <button
                      type="button"
                      className="link"
                      onClick={() =>
                        props.go({
                          at: "asset",
                          ids: [p.asset_id],
                          index: 0,
                          review: false,
                        })
                      }
                    >
                      {p.asset_name}
                    </button>
                  )}
                  :{" "}
                  {p.missing.length
                    ? `${missingText(p.missing)} 없음`
                    : "라이선스가 금지함"}
                </li>
              ))}
            </ul>
          </>
        )}
        <ErrorBox error={rights.error} />
        <button
          type="button"
          className="btn"
          onClick={() => props.edit("source")}
        >
          출처 고치기
        </button>
      </section>
      {revision.font && (
        <section className="panel space-y-2">
          <h2>폰트 정보</h2>
          <dl className="grid grid-cols-[5.5rem_minmax(0,1fr)] gap-y-1 select-text">
            {fontFacts(revision.font).map(([name, value]) => (
              <Fragment key={name}>
                <dt className="text-soft">{name}</dt>
                <dd className="break-words">{value}</dd>
              </Fragment>
            ))}
          </dl>
          <p className="text-soft">
            파일에 적힌 그대로입니다. “게임에 넣기”는 참고만 하고, 실제로 써도
            되는지는 라이선스를 따르세요.
          </p>
        </section>
      )}
      {revision.model && (
        <section className="panel space-y-2">
          <h2>모델 정보</h2>
          <dl className="grid grid-cols-[5.5rem_minmax(0,1fr)] gap-y-1 select-text">
            {modelFacts(revision.model).map(([name, value]) => (
              <Fragment key={name}>
                <dt className="text-soft">{name}</dt>
                <dd className="break-words">{value}</dd>
              </Fragment>
            ))}
          </dl>
          <p className="text-soft">
            {revision.format.toUpperCase()}, {fileSize(revision.size)}
          </p>
        </section>
      )}
      <section className="panel space-y-2">
        <h2>태그</h2>
        <p>{detail.row.tags.join(", ") || "붙인 태그가 없습니다."}</p>
        <button
          type="button"
          className="btn"
          onClick={() => props.edit("tags")}
        >
          태그 바꾸기
        </button>
      </section>
      <section className="panel space-y-1">
        <h2>원본 파일</h2>
        <p>
          {original.file_name}, {fileSize(original.size)}
        </p>
        <p className="select-text text-soft">해시 {original.hash}</p>
        {detail.original_path && (
          <p className="select-text text-soft">
            가져온 곳 {detail.original_path}
          </p>
        )}
        {detail.files.length > 0 && (
          <details>
            <summary>함께 보관한 파일 {detail.files.length}개</summary>
            <ul className="select-text break-all text-soft">
              {detail.files.map((name) => (
                <li key={name}>{name}</li>
              ))}
            </ul>
          </details>
        )}
        {detail.missing_files.length > 0 && (
          <div className="text-warn">
            <p>빠진 파일이 있습니다. 폴더째 다시 가져오면 함께 들어옵니다.</p>
            <ul className="select-text break-all">
              {detail.missing_files.map((name) => (
                <li key={name}>{name}</li>
              ))}
            </ul>
          </div>
        )}
      </section>
      {!detail.deleted && (
        <section className="panel">
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={props.remove}
          >
            에셋 지우기
          </button>
        </section>
      )}
    </>
  );
}

function Strip(props: {
  revisions: Revision[];
  left: string | undefined;
  right: string | undefined;
  setLeft: (id: string) => void;
  setRight: (id: string) => void;
  notify: Screen["notify"];
}) {
  const oldestFirst = props.revisions.toReversed();
  const now = oldestFirst.find((r) => r.id === props.right);
  const others = oldestFirst.filter((r) =>
    now ? r !== now && comparable(now, r) : isImage(r),
  );
  const { busy, error, run } = useAction();
  // 첫 리비전은 에셋을 지울 때 함께 지운다.
  const target = oldestFirst.find((r, i) => i > 0 && r.id === props.right);
  const used = oldestFirst.some((r) => r.parent_id === target?.id);
  const remove = (r: Revision) =>
    run(async () => {
      await ipc.revisionDelete(r.id, true);
      props.notify(`${revisionName(r)}를 지웠습니다.`, () =>
        ipc.revisionDelete(r.id, false),
      );
    });
  return (
    <section
      aria-label="만든 결과"
      className="flex w-38 flex-col gap-2 overflow-y-auto border-r border-line bg-panel p-3 [grid-area:strip]"
    >
      {oldestFirst.map((r) => (
        <button
          key={r.id}
          type="button"
          aria-pressed={r.id === props.right}
          className="tile shrink-0 overflow-hidden text-left"
          onClick={() => props.setRight(r.id)}
        >
          <Thumb revisionId={r.id} file={r} size={128} wide />
          <span className="block px-2 pt-1">{revisionName(r)}</span>
          <span className="block px-2 pb-1.5 text-xs text-soft">
            {r.state !== "draft" && (
              <Status state={r.state}>{STATE[r.state]}</Status>
            )}
          </span>
        </button>
      ))}
      {others.length > 0 && (
        <Choice
          label={`왼쪽에 비교할 ${others.some(isImage) ? "그림" : "모델"}`}
          value={props.left ?? ""}
          options={Object.fromEntries([
            ["", "없음"],
            ...others.map((r) => [r.id, revisionName(r)]),
          ])}
          onChange={props.setLeft}
        />
      )}
      {target && (
        <button
          type="button"
          className="btn px-2 whitespace-normal"
          disabled={busy || used}
          onClick={() => remove(target)}
        >
          {revisionName(target)} 지우기
        </button>
      )}
      {target && used && (
        <p className="text-xs text-soft">
          이것으로 만든 결과를 먼저 지워야 지울 수 있습니다.
        </p>
      )}
      <ErrorBox error={error} />
    </section>
  );
}

/** 시트의 방향이나 동작을 작은 그림으로 고른다. */
function Parts(props: {
  revision: Revision;
  meta: SheetMeta;
  part: string | null;
  onPart: (part: string) => void;
}) {
  const { revision, meta } = props;
  const names = tagNames(meta.tags.map((t) => t.name));
  return (
    <div className="flex gap-2 overflow-x-auto">
      {meta.tags.map((t, i) => {
        const rect = meta.frames[t.from]?.rect;
        return (
          <button
            key={`${t.name}${t.from}`}
            type="button"
            title={t.name}
            aria-pressed={props.part === String(i)}
            className="tile grid min-w-20 flex-1 justify-items-center gap-1 px-2 py-1.5 text-soft aria-pressed:text-ink"
            onClick={() => props.onPart(String(i))}
          >
            {rect && (
              <svg
                viewBox={`${rect.x} ${rect.y} ${rect.w} ${rect.h}`}
                className="pixels size-12"
                aria-hidden
              >
                <image
                  href={thumbUrl(revision.id, "full")}
                  width={revision.width ?? 1}
                  height={revision.height ?? 1}
                />
              </svg>
            )}
            <span className="text-xs whitespace-nowrap">{names[i]}</span>
          </button>
        );
      })}
    </div>
  );
}

type Marking = {
  /** 모양에서 짚고 있는 알림의 글. 물건을 여럿 붙이면 한 규칙이 여러 번 나온다. */
  marked: string | null;
  onMark: (message: string | null) => void;
};

function FindingItem(
  props: Marking & { finding: Finding; onSpot: (spot: Spot) => void },
) {
  const f = props.finding;
  const first = f.evidence.first as [number, number] | undefined;
  const count = f.evidence.count as number | undefined;
  const on = props.marked === f.message;
  return (
    <li>
      <span className={f.severity === "error" ? "text-bad" : ""}>
        {SEVERITY[f.severity]}: {f.message}
      </span>
      {first && (
        <button
          type="button"
          className="link block"
          onClick={() => props.onSpot({ x: first[0], y: first[1] })}
        >
          {count?.toLocaleString()}픽셀, 첫 위치 ({first.join(", ")})
        </button>
      )}
      {placesOf(f).length > 0 && (
        <button
          type="button"
          className="link block"
          aria-pressed={on}
          onClick={() => props.onMark(on ? null : f.message)}
        >
          {on ? "표시 지우기" : "모양에서 보기"}
        </button>
      )}
    </li>
  );
}

function Findings(
  props: Marking & {
    findings: Finding[];
    busy: boolean;
    error: AppError | null;
    original: boolean;
    onSpot: (spot: Spot) => void;
  },
) {
  return (
    <section className="panel space-y-2">
      <h2>검사</h2>
      <ErrorBox error={props.error} />
      {props.findings.length === 0 && !props.error && (
        <p>
          {props.busy
            ? "검사하고 있습니다."
            : props.original
              ? "원본은 그대로 쓸 때만 검사합니다."
              : "문제가 없습니다."}
        </p>
      )}
      {props.findings.length > 0 && (
        <details open={openErrors(props.findings).length > 0}>
          <summary>{findingSummary(props.findings)}</summary>
          <ul className="mt-2 space-y-2">
            {props.findings.map((f) => (
              <FindingItem key={f.message} finding={f} {...props} />
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}

/** 면을 다시 짠 모델에서 살펴볼 것. 쓰기로 했으면 다음에 할 일. */
function WovenGuide(props: {
  revision: Revision;
  waiting: boolean;
  report: string | null;
}) {
  const bends = useStances(props.revision).length > 0;
  if (!props.waiting)
    return (
      <p>
        게임에 넣기 전에 “그림 만들기”의 자세한 설정에서 “텍스처 만들기”를 하면
        원래 모델의 그림이 옮겨집니다.
      </p>
    );
  return (
    <p>
      {props.report} 왼쪽의 원래 모델과 견주어 손, 얼굴, 이빨처럼 작은 곳과
      구멍을 살펴보세요.
      {bends && " 화면 위의 “동작”에서 앉기 같은 자세로 바꿔 관절도 보세요."}
    </p>
  );
}

/** 결과를 쓸지 정한다. */
function Decide(props: {
  project: Project;
  revision: Revision;
  findings: Finding[];
  /** 원본 그림은 쓰기로 할 때 처음 검사한다. */
  unchecked: boolean;
  noun: "그림" | "소리" | "모델" | "폰트";
  /** 라이선스를 적어야 내보낼 수 있는 폰트. */
  unlicensed: boolean;
  onDecided: (text: string) => void;
  onInfo: () => void;
  onExport: () => void;
  /** 만드는 칸으로 간다. 더 만들 것이 없으면 없다. */
  onMake: (() => void) | undefined;
  more: MoreProps | undefined;
  children?: ReactNode;
}) {
  const { revision, findings, noun } = props;
  const [waived, setWaived] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const { busy, error, run } = useAction();
  const errors = openErrors(findings);
  const problem = approvalProblem(findings, waived, note);
  const decide = (decision: Decision, text: string) =>
    run(async () => {
      await ipc.revisionDecide({
        revision_id: revision.id,
        project_id: props.project.id,
        decision,
        note,
        waived_rules: decision === "approved" ? waived : [],
      });
      props.onDecided(`${revision.file_name}: ${text}`);
    });
  const approved = revision.state === "approved";
  const object = `${noun}${noun === "소리" || noun === "폰트" ? "를" : "을"}`;
  const reason = (
    <Labeled label={errors.length ? "사유" : "메모"}>
      <textarea
        className="field"
        rows={1}
        value={note}
        onChange={(e) => setNote(e.target.value)}
      />
    </Labeled>
  );
  return (
    <Dock
      title={
        approved
          ? `이 ${object} 쓰기로 했습니다`
          : revision.state === "rejected"
            ? `쓰지 않기로 한 ${noun}입니다`
            : revision.state === "superseded"
              ? `전에 쓰던 ${noun}입니다`
              : `이 ${object} 쓸까요?`
      }
      about={
        <>
          <p
            className={
              errors.length
                ? "text-bad"
                : (props.unchecked && !approved) ||
                    props.unlicensed ||
                    unseen(revision)
                  ? "text-soft"
                  : "text-good"
            }
          >
            {findings.length
              ? findingSummary(findings)
              : props.unlicensed
                ? "글자 모양을 보고 정하세요. 내보내려면 라이선스도 적어야 합니다."
                : approved
                  ? "이제 내보낼 수 있습니다."
                  : unseen(revision)
                    ? "검사에 걸린 것은 없습니다. 모양은 직접 보고 정하세요."
                    : props.unchecked
                      ? "규격에 맞는지는 “이 그림 쓰기”를 누르면 검사합니다."
                      : "바로 쓸 수 있습니다. 걸린 것이 없습니다."}
          </p>
          {findings.length > 0 && (
            <button type="button" className="link" onClick={props.onInfo}>
              자세히 보기
            </button>
          )}
        </>
      }
      actions={
        <>
          {approved ? (
            <button
              type="button"
              className="btn btn-go btn-big"
              onClick={props.onExport}
            >
              폴더로 내보내기
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={busy || problem !== null}
              onClick={() => decide("approved", "쓰기로 했습니다")}
            >
              이 {noun} 쓰기
            </button>
          )}
          <div className="flex justify-center">
            {approved && (
              <button
                type="button"
                className="btn btn-bare"
                disabled={busy}
                onClick={() => decide("revoked", "쓰기로 한 것을 취소했습니다")}
              >
                쓰기 취소
              </button>
            )}
            {(revision.state === "in_review" || revision.state === "draft") && (
              <button
                type="button"
                className="btn btn-bare"
                disabled={busy}
                onClick={() => decide("rejected", "쓰지 않기로 했습니다")}
              >
                쓰지 않기
              </button>
            )}
            {props.onMake && (
              <button
                type="button"
                className="btn btn-bare"
                onClick={props.onMake}
              >
                {noun === "모델" ? "그림 만들기" : "고치기"}
              </button>
            )}
            {props.more && <More {...props.more} />}
          </div>
        </>
      }
    >
      <ErrorBox error={error} />
      {props.children}
      {!approved && errors.length > 0 && (
        <div className="grid grid-cols-2 items-start gap-4">
          <div className="space-y-1">
            {errors.map((f) => (
              <CheckBox
                key={f.rule_id}
                checked={waived.includes(f.rule_id)}
                onChange={(on) =>
                  setWaived(
                    on
                      ? [...waived, f.rule_id]
                      : waived.filter((w) => w !== f.rule_id),
                  )
                }
              >
                "{f.message}"를 예외로 허용
              </CheckBox>
            ))}
            {problem && <p className="text-soft">{problem}.</p>}
          </div>
          {reason}
        </div>
      )}
      {!approved && errors.length === 0 && (
        <details>
          <summary className="text-soft">메모 남기기</summary>
          {reason}
        </details>
      )}
    </Dock>
  );
}

const FIT: Record<Fit, string> = {
  contain: "비율 유지",
  stretch: "꽉 채우기",
  original: "크기 유지",
};

/** `base`에서 다시 변환한다. 저장하기 전에는 아무것도 남지 않는다. */
function Settings(props: {
  project: Project;
  category: Category;
  /** 원본이거나, 프레임으로 나눈 시트. */
  base: Revision;
  from: Recipe | null;
  previewing: boolean;
  onPreview: (preview: PreviewInfo | null) => void;
  onSaved: (revisionId: string) => void;
  more: MoreProps;
  back: (() => void) | undefined;
  /** 자세한 설정에 함께 두는 칸. */
  children: ReactNode;
}) {
  const { project, base, onSaved, onPreview } = props;
  const preset = project.preset_revision_id;
  const spec = usePresets().data?.find((p) => p.id === preset)?.spec;
  const start = useQuery({
    queryKey: ["recipe", preset],
    queryFn: () => ipc.pipelineRecipe(preset ?? ""),
    enabled: preset !== null,
  });
  const sheet = useQuery({
    queryKey: ["sheet", base.id],
    queryFn: () => ipc.sheetInfo(base.id),
  });
  const [edited, setEdited] = useState<Recipe | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [cutting, setCutting] = useState(false);
  const { error, run } = useAction();
  const job = useRevisionJob(onSaved);
  const turn = useRef(0);
  /** 미리보기를 만든다. 그사이 설정을 또 바꿨으면 늦게 온 것은 버린다. */
  const look = (r: Recipe) => {
    const mine = ++turn.current;
    run(async () => {
      const made = await ipc.pipelinePreview(base.id, r);
      if (mine === turn.current) onPreview(made);
    });
  };
  // 저장하지 않은 미리보기를 보면서 저장된 그림을 승인하지 않게, 이 칸을 떠나면 늦게 오는 것까지 버린다.
  // 승인 칸이 한 순간도 미리보기와 함께 보이지 않게, 화면을 그리기 전에 버린다.
  useLayoutEffect(
    () => () => {
      turn.current++;
      onPreview(null);
    },
    [onPreview],
  );
  // 규격을 바꾼 뒤에는 지난 설정이 아니라 새 규격에서 시작한다.
  const same = props.from?.preset_revision_id === preset ? props.from : null;
  // 타일셋은 타일의 크기를 그대로 둔다. 바뀌면 맵의 칸과 어긋난다.
  const tile = tileSize(props.category, sheet.data);
  const size = tile ?? { width: base.width ?? 1, height: base.height ?? 1 };
  const fine = spec?.pixel_size ?? 1;
  const whole = (r: Recipe) =>
    withWhole(
      r,
      wholeSize(size, tile ? tileDot(tile, fine) : suggestDot(size, fine)),
    );
  // 프레임으로 나눈 시트는 프레임마다 규격의 칸에 맞춘다.
  const single = sheet.data === null;
  const first =
    start.data &&
    ((single || tile) && keepsSize(props.category)
      ? whole(start.data)
      : start.data);
  const recipe = edited ?? same ?? first;

  if (!preset)
    return (
      <>
        <Dock
          title="도트 그림으로 바꿀까요?"
          about="먼저 만들 그림의 크기와 보는 방향을 정합니다. 한 번만 정하면 됩니다."
          actions={
            <button
              type="button"
              className="btn btn-go btn-big"
              onClick={() => setChoosing(true)}
            >
              규격 정하기
            </button>
          }
        />
        {choosing && (
          <PresetDialog project={project} onClose={() => setChoosing(false)} />
        )}
      </>
    );
  if (!recipe || !spec || sheet.isPending)
    return <ErrorBox error={start.error} />;

  const alpha = recipe.nodes.find((n) => n.type === "alpha_clean");
  const scale = recipe.nodes.find((n) => n.key === "scale");
  const snap = recipe.nodes.find((n) => n.type === "pixel_snap");
  const palette = recipe.nodes.find((n) => n.type === "palette_map");
  const outline = recipe.nodes.find((n) => n.type === "outline");
  const stabilize = recipe.nodes.find((n) => n.type === "stabilize");
  const has = (key: string) => recipe.nodes.some((n) => n.key === key);
  const update = (next: Recipe) => {
    setEdited(next);
    if (props.previewing) look(next);
  };
  const change = (key: string, params: object) =>
    update({
      ...recipe,
      nodes: recipe.nodes.map((n) =>
        n.key === key
          ? ({ ...n, params: { ...n.params, ...params } } as typeof n)
          : n,
      ),
    });
  const kept = wholeOf(recipe);
  const { canvas } = spec;
  return (
    <>
      <Dock
        title={
          props.previewing ? "이대로 만들까요?" : "도트 그림으로 바꿀까요?"
        }
        about={
          base.recipe
            ? `${base.recipe.nodes[0]?.type === "svg_raster" ? "SVG를 그린 그림" : base.recipe.nodes[0]?.type === "background_remove" ? "배경을 지운 그림" : tile ? "타일로 나눈 그림" : "프레임으로 나눈 시트"}에서 바꿉니다.`
            : "원본은 그대로 두고 새 결과를 만듭니다."
        }
        actions={
          <>
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={job.working}
              onClick={() =>
                job.start(() => ipc.pipelineRun(project.id, [base.id], recipe))
              }
            >
              {job.working ? "만드는 중" : "도트 그림 만들기"}
            </button>
            <div className="flex justify-center">
              <More {...props.more} />
              <Back back={props.back} />
            </div>
          </>
        }
      >
        <div className="flex flex-wrap items-start gap-x-3 gap-y-2 *:min-w-34 *:flex-1">
          {single && (
            <Choice
              label="결과 크기"
              value={kept ? "whole" : "canvas"}
              options={{
                canvas: `규격에 맞추기 (${canvas.width} × ${canvas.height})`,
                whole: `원본 크기 그대로 (${size.width} × ${size.height})`,
              }}
              hint={
                kept
                  ? "배경이나 건물에 맞습니다."
                  : "캐릭터나 소품에 맞습니다. 배경은 원본 크기를 고르세요."
              }
              onChange={(to) =>
                start.data &&
                update(to === "whole" ? whole(recipe) : start.data)
              }
            />
          )}
          {kept && (
            <Choice
              label="도트 크기"
              value={String(kept.dot)}
              options={Object.fromEntries(
                [...new Set([1, 2, 3, 4, 6, 8, 12, 16, kept.dot])]
                  .filter((n) => !tile || splitsTile(tile, n))
                  .sort((a, b) => a - b)
                  .map((n) => [
                    String(n),
                    n === 1 ? "1픽셀 (이미 도트인 그림)" : `${n}픽셀`,
                  ]),
              )}
              hint="클수록 도트가 굵어집니다."
              onChange={(n) =>
                update(withWhole(recipe, wholeSize(size, Number(n))))
              }
            />
          )}
          {scale?.type === "pixel_resize" && (
            <Choice
              label="줄이는 방법"
              value={scale.params.method}
              options={SCALE}
              onChange={(method) => change(scale.key, { method })}
            />
          )}
          {single && props.category === "tile" && (
            <button
              type="button"
              className="btn mt-6 px-2"
              onClick={() => setCutting(true)}
            >
              타일로 나누기
            </button>
          )}
          <button
            type="button"
            className="btn mt-6 max-w-32 min-w-28! px-2"
            aria-pressed={props.previewing}
            disabled={job.working}
            onClick={() => (props.previewing ? onPreview(null) : look(recipe))}
          >
            {props.previewing ? "미리보기 끄기" : "미리보기"}
          </button>
        </div>
        <ErrorBox error={error ?? job.error} />
        {cutting && (
          <TileDialog
            project={project}
            revision={base}
            onClose={() => setCutting(false)}
            onSaved={onSaved}
          />
        )}
      </Dock>
      {props.more.open && (
        <Side title="자세한 설정" onClose={props.more.toggle}>
          <section className="panel space-y-3">
            <h2>도트로 바꾸는 방법</h2>
            <div className="space-y-3">
              <StepFields
                node={alpha}
                change={(params) => change("alpha", params)}
              />
              {scale?.type === "pixel_resize" && !kept && (
                <Choice
                  label="맞춤"
                  value={scale.params.fit}
                  options={FIT}
                  onChange={(fit) => change(scale.key, { fit })}
                />
              )}
            </div>
            {!kept && (
              <>
                <CheckBox
                  checked={snap !== undefined}
                  onChange={(on) =>
                    update(withSnap(recipe, on ? { cell: null } : null))
                  }
                >
                  가짜 도트의 격자 맞추기 (AI가 크게 그린 도트를 실제 크기로
                  줄입니다)
                </CheckBox>
                <StepFields
                  node={snap}
                  change={(params) => change("snap", params)}
                />
              </>
            )}
            <StepFields
              node={palette}
              change={(params) => change("palette", params)}
            />
            <CheckBox
              checked={has("despeckle")}
              onChange={(on) =>
                update(
                  withStep(
                    recipe,
                    "despeckle",
                    on ? { type: "despeckle", params: {} } : null,
                  ),
                )
              }
            >
              혼자 있는 픽셀 없애기 (눈의 빛처럼 한 픽셀짜리 그림도 사라집니다)
            </CheckBox>
            <CheckBox
              checked={outline !== undefined}
              onChange={(on) =>
                update(withOutline(recipe, on ? { color: null } : null))
              }
            >
              외곽선 두르기
            </CheckBox>
            <StepFields
              node={outline}
              change={(params) => change("outline", params)}
            />
            {sheet.data && (
              <CheckBox
                checked={stabilize !== undefined}
                onChange={(on) =>
                  update(
                    withStep(
                      recipe,
                      "stabilize",
                      on
                        ? { type: "stabilize", params: { tolerance: 4 } }
                        : null,
                    ),
                  )
                }
              >
                프레임 사이의 깜빡임 줄이기
              </CheckBox>
            )}
            <StepFields
              node={stabilize}
              change={(params) => change("stabilize", params)}
            />
          </section>
          {props.children}
        </Side>
      )}
    </>
  );
}
