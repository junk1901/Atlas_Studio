// 3D 모델을 표준 좌표의 GLB로 맞추고, 방향마다 그림으로 그린다.
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useEffect, useState } from "react";
import type { ModelInfo } from "./bindings/ModelInfo";
import type { Project } from "./bindings/Project";
import type { RenderLook } from "./bindings/RenderLook";
import type { Revision } from "./bindings/Revision";
import {
  useBases,
  useMotions,
  useProgress,
  useRevisionJob,
  useStrangeBones,
} from "./data";
import { ipc } from "./ipc";
import {
  ADJUST,
  type Adjust,
  AS_IS,
  adjusted,
  adjustOf,
  attachPicks,
  characterPlan,
  clipText,
  elapsedText,
  type Fitting,
  fitted,
  heightOf,
  type Lighter,
  LOOK_USE,
  LOOKS,
  type ModelPart,
  measuredText,
  motionPicks,
  orderText,
  quickFit,
  RETOPO,
  RETOPO_RANGE,
  reduceGoals,
  retopoGoal,
  SLOTS,
  sizeText,
  stepText,
  TEXTURE_SIDE,
  TEXTURE_SIDES,
  UNWRAP_LIMIT,
} from "./logic";
import { cameraText, PresetDialog, useProjectPreset } from "./preset";
import {
  Back,
  CheckBox,
  Choice,
  Dock,
  ErrorBox,
  More,
  type MoreProps,
  Progress,
  Side,
  TextField,
} from "./ui";

const UNIT: Record<Fitting["unit"], string> = {
  "1": "1m (그대로)",
  "0.01": "1cm",
  "0.001": "1mm",
  "0.0254": "1인치",
  height: "키를 정해서 맞추기",
};
const UP: Record<Fitting["up"], string> = {
  y: "Y축 (그대로)",
  z: "Z축 (누운 모델 세우기)",
};
const TURN: Record<Fitting["turn"], string> = {
  "0": "그대로",
  "180": "뒤로 180도",
  "90": "모델의 왼쪽으로 90도",
  "270": "모델의 오른쪽으로 90도",
};

/** Blender를 쓸 수 있는지. 아직 모르면 undefined다. */
export const useBlender = () =>
  useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  }).data?.tools.some((t) => t.kind === "blender" && !t.problem);

export function NormalizePanel(props: {
  project: Project;
  original: Revision;
  model: ModelInfo;
  /** 화면에서 꺼 둔 물체. */
  hidden: number[];
  onSaved: (revisionId: string) => void;
}) {
  const { project, original, model, hidden } = props;
  const [to, setTo] = useState<Fitting>({
    unit: "1",
    height: "1.7",
    up: "y",
    turn: "0",
  });
  // 뼈가 있는 캐릭터는 만든 사람이 두 발 사이를 원점으로 잡아 둔 경우가 많다.
  const [center, setCenter] = useState(model.bones === 0);
  const { jobId, working, error, start } = useRevisionJob(props.onSaved);
  const through = original.format !== "glb";
  const blender = useBlender();
  const ready = !through || blender;
  const made = model.size && fitted(model.size, to);
  return (
    <section className="panel space-y-3">
      <h2>표준 좌표로 맞추기</h2>
      <p>
        위는 Y축, 앞은 Z축, 바닥은 0인 m 단위의 GLB를 새로 만듭니다. 원본은
        그대로 둡니다.
      </p>
      <Choice
        label="파일의 1이 뜻하는 길이"
        value={to.unit}
        options={UNIT}
        onChange={(unit) => setTo({ ...to, unit })}
      />
      {to.unit === "height" && (
        <TextField
          label="키(m)"
          type="number"
          value={to.height}
          onChange={(height) => setTo({ ...to, height })}
        />
      )}
      <Choice
        label="위를 향한 축"
        value={to.up}
        options={UP}
        onChange={(up) => setTo({ ...to, up })}
      />
      <Choice
        label="돌리기"
        value={to.turn}
        options={TURN}
        onChange={(turn) => setTo({ ...to, turn })}
      />
      <CheckBox checked={center} onChange={setCenter}>
        바닥의 가운데를 원점으로 옮기기
      </CheckBox>
      <p>
        {made
          ? `맞춘 뒤: ${sizeText(made.size, true)}`
          : model.size
            ? "키는 0보다 커야 합니다."
            : hidden.length
              ? KEEP_ONE
              : "크기를 잴 수 없어 맞출 수 없습니다."}
      </p>
      {through && (
        <p>
          GLB로 바꾸고 나면 필요 없는 물체를 빼거나 모델을 가볍게 할 수
          있습니다.
        </p>
      )}
      {ready === false && (
        <p className="text-bad">
          {original.format.toUpperCase()}를 바꾸려면 설정에서 Blender를 먼저
          골라 주세요.
        </p>
      )}
      <ErrorBox error={error} />
      {working && through && <Converting jobId={jobId} />}
      <button
        type="button"
        className="btn btn-go"
        disabled={working || !ready || !made}
        onClick={() =>
          made &&
          start(() =>
            ipc.modelNormalize(project.id, original.id, {
              scale: made.scale,
              up: to.up,
              turn: Number(to.turn),
              center,
              blender: null,
              without: hidden,
            }),
          )
        }
      >
        {working ? "맞추는 중" : "맞춘 GLB 만들기"}
      </button>
    </section>
  );
}

const KEEP_ONE = "물체를 하나는 남겨야 합니다.";

/** 3D 화면을 보며 필요 없는 물체를 끄고, 끈 것을 뺀 GLB를 만든다. */
export function PartsPanel(props: {
  project: Project;
  revision: Revision;
  parts: ModelPart[];
  hidden: number[];
  onHide: (hidden: number[]) => void;
  onSaved: (revisionId: string) => void;
}) {
  const { parts, hidden, onHide } = props;
  const { working, error, start } = useRevisionJob(props.onSaved);
  const all = hidden.length === parts.length;
  const size = ({ box }: ModelPart) =>
    Math.max(box[3] - box[0], box[4] - box[1], box[5] - box[2]);
  return (
    <section className="panel space-y-3">
      <h2>필요 없는 물체 빼기</h2>
      <p>
        체크를 끄면 화면에서 사라지고, 그림을 만들 때도 빠집니다. 배경판 같은 큰
        물체가 위에 있습니다.
      </p>
      <fieldset
        className="max-h-60 space-y-2 overflow-y-auto wrap-anywhere"
        disabled={working}
      >
        <legend className="sr-only">모델에 든 물체</legend>
        {parts
          .toSorted((a, b) => size(b) - size(a))
          .map(({ node, name }) => (
            <CheckBox
              key={node}
              checked={!hidden.includes(node)}
              onChange={(on) =>
                onHide(
                  on ? hidden.filter((n) => n !== node) : [...hidden, node],
                )
              }
            >
              {name}
            </CheckBox>
          ))}
      </fieldset>
      {all && <p className="text-bad">{KEEP_ONE}</p>}
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={working || all || !hidden.length}
        onClick={() =>
          start(() =>
            ipc.modelNormalize(props.project.id, props.revision.id, {
              ...AS_IS,
              without: hidden,
            }),
          )
        }
      >
        {working
          ? "빼는 중"
          : hidden.length
            ? `물체 ${hidden.length}개 빼고 만들기`
            : "뺄 물체를 끄세요"}
      </button>
    </section>
  );
}

/** 프로젝트에 있는 다른 파일의 동작을 뼈대가 든 GLB에 입힌다. */
export function MotionPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision } = props;
  const motions = useMotions(project.id);
  const [chosen, setChosen] = useState("");
  const { working, error, start } = useRevisionJob(props.onSaved);
  const picks = motionPicks(motions.data ?? [], revision.asset_id);
  const pick = picks.find((p) => p.key === chosen) ?? picks[0];
  const guide = (
    <ol className="list-decimal space-y-1 pl-5">
      <li>
        인터넷에서 mixamo.com을 열어 로그인하고 Animations에서 동작을 고릅니다.
        제자리에서 움직이게 하려면 In Place를 켭니다.
      </li>
      <li>
        Download를 누르고 Format은 FBX Binary, Skin은 Without Skin으로 받습니다.
      </li>
      <li>받은 파일을 이 프로젝트에 가져오면 여기에 나옵니다.</li>
    </ol>
  );
  return (
    <section className="panel space-y-3">
      <h2>동작 입히기</h2>
      <p>
        걷기나 뛰기 같은 동작을 이 모델에 더합니다. 사람 모양의 뼈대가 든 모델에
        쓸 수 있고, 키와 체형이 달라도 됩니다.
      </p>
      <ErrorBox error={motions.error} />
      {motions.data && !pick && (
        <>
          <p className="text-ink">
            입힐 동작이 아직 없습니다. Mixamo에서 받을 수 있습니다.
          </p>
          {guide}
        </>
      )}
      {pick && (
        <>
          <Choice
            label="어떤 동작을 입힐까요?"
            value={pick.key}
            options={Object.fromEntries(picks.map((p) => [p.key, p.label]))}
            onChange={setChosen}
          />
          <ErrorBox error={error} />
          <button
            type="button"
            className="btn btn-go"
            disabled={working}
            onClick={() =>
              start(() =>
                ipc.modelMotion(
                  project.id,
                  revision.id,
                  pick.motionId,
                  pick.clip,
                ),
              )
            }
          >
            {working ? "입히는 중" : "이 동작 입히기"}
          </button>
          <details>
            <summary>다른 동작을 받으려면</summary>
            <div className="pt-2">{guide}</div>
          </details>
        </>
      )}
    </section>
  );
}

/** 기본 모델로 등록한 머리카락, 옷, 장비를 뼈대가 든 GLB에 붙인다. */
export function AttachPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
  /** 붙어 있는 것을 여러 자세에서 검사한 결과. */
  children: ReactNode;
}) {
  const { project, revision } = props;
  const bases = useBases(project.id);
  const node = revision.recipe?.nodes[0];
  const last = node?.type === "model_attach" ? node.params : null;
  /** 방금 붙인 것을 고치는 중인가. */
  const [again, setAgain] = useState(last !== null);
  const was = again ? last : null;
  const [chosen, setChosen] = useState<string>();
  const [chosenSlot, setSlot] = useState(last?.slot);
  const [hide, setHide] = useState(last?.hide ?? false);
  const [to, setTo] = useState(() => adjustOf(last ?? undefined));
  const { working, error, start } = useRevisionJob(props.onSaved);
  const picks = attachPicks(bases.data ?? [], revision.asset_id);
  const pick = picks.find((p) => p.assetId === chosen) ?? picks[0];
  // 그사이 그 물건의 다른 결과를 쓰기로 했어도, 고칠 때는 붙인 것을 그대로 쓴다.
  const item = was?.item ?? pick?.item;
  const slot = chosenSlot ?? pick?.slot ?? "body";
  const place = adjusted(to);
  const from = was ? revision.parent_id : revision.id;
  const reset = () => {
    setSlot(undefined);
    setHide(false);
    setTo(adjustOf());
  };
  return (
    <section className="panel space-y-3">
      <h2>머리카락, 옷, 장비 붙이기</h2>
      <p>
        기본 모델로 등록한 것을 이 몸에 붙입니다. 붙인 뒤에는 앉기나 달리기 같은
        다섯 자세를 취하게 해서 몸이 뚫고 나오는지 검사합니다.
      </p>
      {props.children}
      <ErrorBox error={bases.error} />
      {last && (
        <Choice
          label="무엇을 할까요?"
          value={again ? "again" : "more"}
          options={{
            again: `방금 붙인 것 고치기 (${last.name})`,
            more: "다른 것 더 붙이기",
          }}
          onChange={(key) => {
            setAgain(key === "again");
            reset();
            if (key === "again") {
              setSlot(last.slot);
              setHide(last.hide);
              setTo(adjustOf(last));
            }
          }}
        />
      )}
      {bases.data && !item && (
        <ol className="list-decimal space-y-1 pl-5">
          <li>머리카락, 옷, 장비의 3D 파일을 이 프로젝트에 가져옵니다.</li>
          <li>
            기본 모델 화면에서 등록하고 종류를 고릅니다. GLB가 아니면 GLB로
            바꿉니다.
          </li>
          <li>그러면 여기에 나옵니다.</li>
        </ol>
      )}
      {item && (
        <>
          {!was && pick && (
            <Choice
              label="무엇을 붙일까요?"
              value={pick.assetId}
              options={Object.fromEntries(
                picks.map((p) => [p.assetId, p.name]),
              )}
              onChange={(id) => {
                setChosen(id);
                reset();
              }}
            />
          )}
          <Choice
            label="어디에 붙일까요?"
            value={slot}
            options={SLOTS}
            onChange={setSlot}
          />
          {slot === "body" && (
            <>
              <p>
                옷은 이 몸에 맞는 자리에 만든 것이어야 합니다. 뼈를 따르는
                정도는 몸에서 옮겨 옵니다.
              </p>
              <CheckBox checked={hide} onChange={setHide}>
                옷 속의 몸 숨기기 (움직일 때 덜 뚫고 나옵니다)
              </CheckBox>
            </>
          )}
          <details open={was !== null}>
            <summary>자리와 크기 고치기</summary>
            <div className="grid grid-cols-2 gap-2 pt-2">
              {(Object.keys(ADJUST) as (keyof Adjust)[]).map((key) => (
                <TextField
                  key={key}
                  label={ADJUST[key]}
                  type="number"
                  value={to[key]}
                  onChange={(value) => setTo({ ...to, [key]: value })}
                />
              ))}
            </div>
          </details>
          {!place && (
            <p className="text-bad">
              3m까지 옮기고, 360도까지 돌리고, 크기는 1~10000%로 적어 주세요.
            </p>
          )}
          <ErrorBox error={error} />
          <button
            type="button"
            className="btn btn-go"
            disabled={working || !place || !from}
            onClick={() =>
              place &&
              from &&
              start(() =>
                ipc.modelAttach(project.id, from, {
                  ...place,
                  item,
                  name: "",
                  slot,
                  hide: hide && slot === "body",
                  made: null,
                }),
              )
            }
          >
            {working ? "붙이는 중" : was ? "고쳐서 다시 붙이기" : "붙이기"}
          </button>
        </>
      )}
    </section>
  );
}

/** 정할 것이 생기면 아래에 가려지지 않게 한다. */
function reveal(el: HTMLElement | null) {
  el?.scrollIntoView({ block: "nearest" });
}

/** 물건을 붙이고 동작을 입혀 그리는 일까지, 고른 것을 한 번에 이어서 한다. */
export function CharacterPanel(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  /** 지금 보이는 동작의 차례. 없으면 멈춘 자세다. */
  clip: number | null;
  hidden: number[];
  /** 이미 붙인 물건. */
  attached: string[];
  /** 단계마다 새 결과가 생겨 이 칸이 새로 열려도 이어지게, 작업은 바깥에서 맡는다. */
  job: ReturnType<typeof useRevisionJob>;
}) {
  const { project, revision, attached, job } = props;
  const bases = useBases(project.id);
  const motions = useMotions(project.id);
  const heard = useProgress();
  const progress = heard?.job_id === job.jobId ? heard : null;
  const [chosen, setChosen] = useState<string[]>([]);
  const [part, setPart] = useState("1");
  const [texture, setTexture] = useState(false);
  const [wantsDraw, setDraw] = useState(true);
  const [look, setLook] = useState(false);
  const [looped, setLooped] = useState(true);
  const blender = useBlender();
  const preset = useProjectPreset(project);
  const drawable = Boolean(blender && preset);
  const draw = wantsDraw && drawable;
  const items = attachPicks(bases.data ?? [], revision.asset_id).filter(
    (i) => !attached.includes(i.item),
  );
  const moves = motionPicks(motions.data ?? [], revision.asset_id);
  const how = quickFit(props.model, revision.format, null, props.hidden);
  const order = characterPlan({
    fit: how?.fit ?? null,
    items: items.filter((i) => chosen.includes(i.item)),
    motions: moves.filter((m) => chosen.includes(m.key)),
    part,
    texture,
    draw,
    look,
    clip: props.clip,
    looped,
  });
  const box = (key: string, text: string) => (
    <CheckBox
      key={key}
      checked={chosen.includes(key)}
      onChange={(on) =>
        setChosen(on ? [...chosen, key] : chosen.filter((k) => k !== key))
      }
    >
      {text}
    </CheckBox>
  );
  const moving = props.clip !== null || order?.plan.motions.length;
  const heavy = texture && props.model.triangles / Number(part) > UNWRAP_LIMIT;
  const strange = useStrangeBones(revision);
  // GLB가 아니면 Blender로 먼저 바꿔야 한다.
  const stuck = !how || (revision.format !== "glb" && !blender);
  return (
    <section className="panel space-y-3">
      <h2>여러 일을 한 번에 하기</h2>
      <p>
        고른 것을 차례로 이어서 하고, 단계마다 결과를 따로 남깁니다. 붙일 자리나
        크기를 바꾸려면 아래의 다른 칸에서 하나씩 하세요.
      </p>
      {job.waiting ? (
        <div className="space-y-2" ref={reveal}>
          <p className="text-ink">
            그릴 모델이 준비됐습니다. 돌려 보고, 이대로 그릴지 정해 주세요.
          </p>
          <div className="flex gap-2">
            <button
              type="button"
              className="btn btn-go"
              onClick={() => job.decide(true)}
            >
              이대로 그리기
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => job.decide(false)}
            >
              그만두기
            </button>
          </div>
          <p className="text-soft">
            그만둬도 만든 모델은 남습니다. 고쳐서 다시 하면 바뀐 단계부터
            합니다.
          </p>
        </div>
      ) : job.working ? (
        <div className="space-y-1">
          <p>{orderText(progress)}</p>
          <Progress
            done={progress?.done ?? 0}
            total={progress?.total ?? 1}
            label="이어서 하는 중"
          />
        </div>
      ) : (
        <>
          <ErrorBox error={bases.error ?? motions.error} />
          {strange ? (
            <p className="text-warn">
              이 모델은 뼈의 이름을 알아볼 수 없어 동작을 입히거나 머리카락, 옷,
              장비를 붙일 수 없습니다. 사람 모양이고 뼈 이름이 Mixamo나 VRM
              방식이어야 합니다. “몸 만들기”로 만든 몸에는 쓸 수 있습니다.
            </p>
          ) : (
            <>
              <fieldset className="max-h-40 space-y-2 overflow-y-auto wrap-anywhere">
                <legend className="font-semibold">붙일 것</legend>
                {items.map((i) => box(i.item, `${i.name}: ${SLOTS[i.slot]}`))}
                {!items.length && (
                  <p>옷이나 장비를 기본 모델로 등록하면 여기에 나옵니다.</p>
                )}
              </fieldset>
              <fieldset className="max-h-40 space-y-2 overflow-y-auto wrap-anywhere">
                <legend className="font-semibold">입힐 동작</legend>
                {moves.map((m) => box(m.key, m.label))}
                {!moves.length && (
                  <p>동작 파일을 이 프로젝트에 가져오면 여기에 나옵니다.</p>
                )}
              </fieldset>
            </>
          )}
          <Choice
            label="모델을 가볍게 할까요?"
            value={part}
            options={{
              "1": "그대로 두기",
              "2": "면을 절반으로",
              "4": "면을 4분의 1로",
              "10": "면을 10분의 1로",
            }}
            onChange={setPart}
          />
          <CheckBox checked={texture} onChange={setTexture}>
            텍스처 만들기 (모델째 게임에 넣을 때)
          </CheckBox>
          {heavy && <p className="text-bad">{TOO_HEAVY}</p>}
          {drawable ? (
            <CheckBox checked={wantsDraw} onChange={setDraw}>
              도트 그림까지 그리기
            </CheckBox>
          ) : (
            <p>
              그림까지 그리려면 프로젝트 규격을 정하고 설정에서 Blender를 골라
              주세요.
            </p>
          )}
          {draw && order?.changes && (
            <CheckBox checked={look} onChange={setLook}>
              그리기 전에 멈추고 모델 보기
            </CheckBox>
          )}
          {draw && moving && (
            <CheckBox checked={looped} onChange={setLooped}>
              걷기처럼 끝과 처음이 이어지는 동작입니다
            </CheckBox>
          )}
          {stuck && (
            <p className="text-bad">
              {how
                ? "GLB로 바꾸려면 설정에서 Blender를 먼저 골라 주세요."
                : "크기를 잴 수 없어 이어서 할 수 없습니다."}
            </p>
          )}
        </>
      )}
      <ErrorBox error={job.error} />
      {job.error && job.jobId && (
        <p>
          끝낸 단계의 결과는 남아 있습니다. 까닭을 고친 뒤 “작업” 화면에서 멈춘
          단계부터 이어서 할 수 있습니다.
        </p>
      )}
      {!job.working && order && (
        <p className="text-ink">할 일: {order.todo.join(" → ")}</p>
      )}
      {!job.waiting && (
        <button
          type="button"
          className="btn btn-go"
          disabled={job.working || stuck || heavy || !order}
          onClick={() =>
            order &&
            job.start(() =>
              ipc.characterMake(project.id, revision.id, order.plan),
            )
          }
        >
          {job.working ? "이어서 하는 중" : "한 번에 하기"}
        </button>
      )}
    </section>
  );
}

/** 멀리 보이거나 많이 나오는 모델에 쓰도록 면을 줄인 GLB를 만든다. */
export function ReducePanel(props: {
  project: Project;
  /** 줄이기 전의 GLB. */
  source: Revision;
  model: ModelInfo;
  /** 지금 보는 것이 줄인 모델이면 달라진 정도. */
  report: string | null;
  onSaved: (revisionId: string) => void;
}) {
  const { project, source, model } = props;
  const now = model.triangles;
  const limit = useProjectPreset(project)?.spec.max_triangles ?? null;
  const over = limit !== null && now > limit;
  const [chosen, setChosen] = useState<Lighter | null>(null);
  const [own, setOwn] = useState("");
  const { working, error, start } = useRevisionJob(props.onSaved);
  // 규격보다 많으면 규격에 맞추는 것이 먼저다.
  const how = chosen ?? (over ? "limit" : "2");
  const goals = reduceGoals(how, own, now, limit);
  const about = (part: number) =>
    `${Math.round(now / part).toLocaleString()}개`;
  return (
    <section className="panel space-y-3">
      <h2>모델 가볍게 하기</h2>
      <p>
        모델을 이루는 작은 면의 수를 줄입니다. 화면에 작게 보이거나 한꺼번에
        많이 나오는 모델에 씁니다. 뼈, 동작, 색은 그대로입니다.
      </p>
      <p className="text-ink">
        {props.report ?? `지금 면이 ${now.toLocaleString()}개입니다.`}
      </p>
      <Choice
        label="얼마나 줄일까요?"
        value={how}
        options={{
          ...(over && {
            limit: `규격에 맞게 (${limit.toLocaleString()}개)`,
          }),
          "2": `절반 (${about(2)})`,
          "4": `4분의 1 (${about(4)})`,
          "10": `10분의 1 (${about(10)})`,
          all: "위의 세 가지를 한꺼번에",
          own: "직접 적기",
        }}
        onChange={(key) => setChosen(key as Lighter)}
      />
      {how === "own" && (
        <TextField
          label="남길 면의 수"
          type="number"
          value={own}
          onChange={setOwn}
        />
      )}
      {!goals && (how !== "own" || own !== "") && (
        <p className="text-bad">
          {how === "own"
            ? `1부터 ${(now - 1).toLocaleString()} 사이의 수를 적어 주세요.`
            : "너무 단순한 모델이라 더 줄일 수 없습니다."}
        </p>
      )}
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={working || !goals}
        onClick={() =>
          goals && start(() => ipc.modelReduce(project.id, source.id, goals))
        }
      >
        {working ? "줄이는 중" : "가벼운 모델 만들기"}
      </button>
    </section>
  );
}

/** Blender로 면을 고르게 새로 짠다. 결과는 사람이 살펴보고 쓰기로 해야 다음 일에 쓸 수 있다. */
export function RetopoPanel(props: {
  project: Project;
  /** 줄이거나 다시 짜기 전의 GLB. */
  source: Revision;
  model: ModelInfo;
  /** 살펴보고 쓰기로 해야 하는가. */
  waiting: boolean;
  onSaved: (revisionId: string) => void;
}) {
  const { project, source, model } = props;
  const limit = useProjectPreset(project)?.spec.max_triangles ?? null;
  // 손가락까지 살리려면 많이 필요하다.
  const fine = model.bones > 0 && model.triangles >= 10_000;
  const [how, setHow] = useState(fine ? "50000" : "20000");
  const [own, setOwn] = useState("");
  const { jobId, working, error, start } = useRevisionJob(props.onSaved);
  const blender = useBlender();
  const goal = retopoGoal(how, own, limit);
  const [low, high] = RETOPO_RANGE;
  return (
    <section className="panel space-y-3">
      <h2>면 다시 짜기</h2>
      <p>
        겉모양은 두고 면을 고른 크기의 그물로 새로 짭니다. AI가 만들었거나
        스캔한 모델처럼 면이 뒤죽박죽일 때 씁니다. 움직일 때 덜 찌그러집니다.
      </p>
      {props.waiting && (
        <p>
          살펴보고 “이 모델 쓰기”를 눌러야 텍스처 만들기 같은 다음 일을 할 수
          있습니다. 마음에 들지 않으면 면의 수를 바꿔 다시 짜세요.
        </p>
      )}
      {model.triangles < 10_000 && (
        <p className="text-warn">
          면이 {model.triangles.toLocaleString()}개로 이미 가벼운 모델입니다.
          각진 곳과 작은 부품이 뭉개질 수 있어 권하지 않습니다.
        </p>
      )}
      <Choice
        label="면을 몇 개쯤으로 할까요?"
        value={how}
        options={{
          ...(limit && {
            limit: `규격에 맞게 (${limit.toLocaleString()}개)`,
          }),
          ...RETOPO,
        }}
        onChange={setHow}
      />
      {how === "own" && (
        <TextField
          label="면의 수"
          type="number"
          value={own}
          onChange={setOwn}
        />
      )}
      {goal === null && (how !== "own" || own !== "") && (
        <p className="text-bad">
          {low}부터 {high.toLocaleString()} 사이만 할 수 있습니다.
        </p>
      )}
      <p>
        손가락, 이빨, 얼굴처럼 작은 곳은 뭉개질 수 있습니다. 그림은 빠지고 색만
        대략 남으니, 쓰기로 한 뒤 “텍스처 만들기”로 원래 그림을 옮기세요.
      </p>
      {blender === false && (
        <p className="text-bad">설정에서 Blender를 먼저 골라 주세요.</p>
      )}
      <ErrorBox error={error} />
      {working ? (
        <Converting jobId={jobId} />
      ) : (
        <p>보통 1분 안에 끝나고, 복잡한 모델은 몇 분 걸립니다.</p>
      )}
      <button
        type="button"
        className="btn btn-go"
        disabled={working || goal === null || !blender}
        onClick={() =>
          goal !== null &&
          start(() => ipc.modelRetopo(project.id, source.id, goal))
        }
      >
        {working ? "다시 짜는 중" : "면 다시 짜기"}
      </button>
    </section>
  );
}

const TOO_HEAVY = `면이 ${UNWRAP_LIMIT.toLocaleString()}개보다 많으면 너무 오래 걸립니다. 먼저 더 가볍게 해 주세요.`;

/** 여러 재질과 그림을 텍스처 한 벌로 합치고, 줄이기 전 모델의 굴곡까지 옮긴다. */
export function TexturePanel(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, model } = props;
  const { working, error, start } = useRevisionJob(props.onSaved);
  const node = revision.recipe?.nodes[0];
  const made = node?.type === "model_texture" ? node.params.side : null;
  const [side, setSide] = useState(String(made ?? TEXTURE_SIDE));
  const heavy = model.triangles > UNWRAP_LIMIT;
  return (
    <section className="panel space-y-3">
      <h2>텍스처 만들기</h2>
      <p>
        모델의 색과 그림을 모두 한 벌로 합칩니다. 게임이 더 가볍게 돌아가고,
        가볍게 줄인 모델도 줄이기 전처럼 섬세해 보입니다. 모델을 그림이 아니라
        모델째 게임에 넣을 때 합니다.
      </p>
      {made !== null && (
        <p className="text-ink">
          {measuredText(revision.recipe)} 다른 크기로 다시 만들어도 모양은
          바뀌지 않습니다.
        </p>
      )}
      <Choice
        label="텍스처 크기"
        value={side}
        options={TEXTURE_SIDES}
        onChange={setSide}
      />
      <p>
        {heavy
          ? TOO_HEAVY
          : side === "4096"
            ? "1분쯤 걸립니다."
            : "10초쯤 걸리고, 면이 아주 많으면 1~2분 걸립니다."}
      </p>
      <ErrorBox error={error} />
      <button
        type="button"
        className="btn btn-go"
        disabled={working || heavy || side === String(made)}
        onClick={() =>
          start(() => ipc.modelTexture(project.id, revision.id, Number(side)))
        }
      >
        {working ? "만드는 중" : "텍스처 만들기"}
      </button>
    </section>
  );
}

/** 새 텍스처를 그리거나 구울 수 있게 모델의 겉면을 그림 한 장에 펼친다. */
export function UnwrapPanel(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision, model } = props;
  const { working, error, start } = useRevisionJob(props.onSaved);
  // 막 펼친 것은 다시 펼쳐도 똑같다.
  const done = revision.recipe?.nodes[0]?.type === "model_unwrap";
  const heavy = model.triangles > UNWRAP_LIMIT;
  return (
    <section className="panel space-y-3">
      <h2>UV 펼치기</h2>
      <p>
        종이 상자를 펴듯이 모델의 겉면을 잘라 그림 한 장에 펼칩니다. 다른
        프로그램에서 겉에 입힐 그림을 직접 그릴 때만 필요합니다. “텍스처
        만들기”는 알아서 펼칩니다. 지금 입혀진 색과 그림은 바뀌지 않습니다.
      </p>
      {done ? (
        <p className="text-ink">
          {measuredText(revision.recipe)} 화면 위의 "바둑판"을 켜면 칸이 고르게
          펴졌는지 볼 수 있습니다.
        </p>
      ) : (
        <>
          <p>
            {heavy
              ? `면이 ${UNWRAP_LIMIT.toLocaleString()}개보다 많으면 너무 오래 걸립니다. "모델 가볍게 하기"로 먼저 줄여 주세요.`
              : "몇 초면 끝나고, 면이 아주 많으면 1~2분 걸립니다."}
          </p>
          <ErrorBox error={error} />
          <button
            type="button"
            className="btn btn-go"
            disabled={working || heavy}
            onClick={() =>
              start(() => ipc.modelUnwrap(project.id, revision.id))
            }
          >
            {working ? "펼치는 중" : "UV 펼치기"}
          </button>
        </>
      )}
    </section>
  );
}

/** 3D 화면에 보이는 동작을 프로젝트 규격의 방향마다 그려 시트 에셋을 만든다. */
export function RenderPanel(props: {
  project: Project;
  revision: Revision;
  model: ModelInfo;
  /** 그릴 동작의 차례. 없으면 멈춘 자세다. */
  clip: number | null;
  /** 화면에서 꺼 둔 물체. 그림에서도 뺀다. */
  hidden: number[];
  onMade: (assetId: string) => void;
  /** Blender를 고르러 설정으로 간다. */
  onSettings: () => void;
  more: MoreProps;
  back: (() => void) | undefined;
  /** 자세한 설정에 함께 두는 칸. */
  children: ReactNode;
}) {
  const { project, revision, model, hidden, onMade } = props;
  const [choosing, setChoosing] = useState(false);
  const [looped, setLooped] = useState(true);
  const [look, setLook] = useState<RenderLook>("color");
  const game = look === "color";
  // 고치지 않았으면 null이다.
  const [height, setHeight] = useState<string | null>(null);
  const preset = useProjectPreset(project);
  const ready = useBlender();
  const { jobId, working, error, start } = useRevisionJob((_, asset) => {
    if (asset) onMade(asset);
  });
  const glb = revision.format === "glb";
  const { clips } = model;
  const how = quickFit(model, revision.format, height, hidden);
  const motion = props.clip === null || !game ? undefined : clips[props.clip];
  const clip =
    props.clip === null || !motion ? null : { clip: props.clip, looped };
  const problem = !model.size
    ? hidden.length
      ? KEEP_ONE
      : "크기를 잴 수 없어 그릴 수 없습니다."
    : how
      ? null
      : "높이는 0보다 커야 합니다.";
  return (
    <>
      <Dock
        title="무엇을 만들까요?"
        about={LOOK_USE[look]}
        actions={
          <>
            {!preset ? (
              <button
                type="button"
                className="btn btn-go btn-big"
                onClick={() => setChoosing(true)}
              >
                규격 정하기
              </button>
            ) : ready === false ? (
              <button
                type="button"
                className="btn btn-go btn-big"
                onClick={props.onSettings}
              >
                설정 열기
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-go btn-big"
                disabled={working || !ready || !how}
                onClick={() =>
                  how &&
                  start(() =>
                    ipc.modelRender(project.id, revision.id, {
                      clip,
                      fit: how.fit,
                      look,
                    }),
                  )
                }
              >
                {working
                  ? "그리는 중"
                  : game
                    ? "도트 그림 만들기"
                    : "참고 그림 만들기"}
              </button>
            )}
            <div className="flex justify-center">
              <More {...props.more} />
              <Back back={props.back} />
            </div>
          </>
        }
      >
        <div className="grid grid-cols-4 gap-2">
          {Object.entries(LOOKS).map(([key, name]) => (
            <button
              key={key}
              type="button"
              aria-pressed={look === key}
              className="tile flex min-h-14 items-center gap-3 px-3 text-left"
              disabled={working}
              onClick={() => setLook(key as RenderLook)}
            >
              {key === "color" ? (
                <Dots />
              ) : (
                <span className="ball shrink-0" data-look={key} />
              )}
              {name}
            </button>
          ))}
        </div>
        {working ? (
          <Drawing jobId={jobId} />
        ) : (
          <p className={problem ? "text-bad" : "text-soft"}>
            {!preset
              ? "먼저 만들 그림의 크기와 보는 방향을 정합니다. 한 번만 정하면 됩니다."
              : ready === false
                ? "그리려면 설정에서 Blender를 먼저 골라 주세요."
                : (problem ??
                  (motion
                    ? `지금 보이는 동작(${clipText(motion)})을 ${preset.spec.directions.length}방향으로 그립니다.`
                    : !game
                      ? "참고 그림은 멈춘 자세만 그립니다."
                      : clips.length
                        ? "멈춘 자세를 그립니다. 다른 동작은 위에서 고릅니다."
                        : `파일에 동작이 없어 멈춘 자세만 그릴 수 있습니다.${glb && model.bones ? " 동작은 자세한 설정에서 입힙니다." : ""}`))}
            {hidden.length > 0 &&
              !problem &&
              ` 꺼 둔 물체 ${hidden.length}개는 뺍니다.`}
          </p>
        )}
        <ErrorBox error={error} />
      </Dock>
      {props.more.open && (
        <Side title="자세한 설정" onClose={props.more.toggle}>
          <section className="panel space-y-3">
            <h2>그리는 방법</h2>
            <p>
              {preset
                ? `${cameraText(preset.spec)}${game ? `, 한 장 ${preset.spec.canvas.width} × ${preset.spec.canvas.height}` : ". 규격과 같은 자리를 크게 그립니다."}`
                : "그리려면 프로젝트 규격을 먼저 정해야 합니다."}
            </p>
            <button
              type="button"
              className="btn"
              onClick={() => setChoosing(true)}
            >
              {preset ? "규격 바꾸기" : "규격 정하기"}
            </button>
            {motion && preset && (
              <p>
                동작은 초당 {preset.spec.animation.fps}장으로 나누어 한 줄에
                차례로 놓습니다.
              </p>
            )}
            {clip && (
              <CheckBox checked={looped} onChange={setLooped}>
                걷기처럼 끝과 처음이 이어지는 동작입니다. 앞으로 나아가면
                제자리에서 걷게 그립니다.
              </CheckBox>
            )}
            {model.size && (
              <TextField
                label="모델의 높이(m)"
                type="number"
                value={height ?? heightOf(model)}
                onChange={setHeight}
              />
            )}
            {!glb && (
              <p>
                그리기 전에 GLB로 맞추고, 맞춘 모델도 이 에셋에 남깁니다. 모델이
                누워 있거나 뒤를 보고 있으면 아래에서 먼저 고쳐 주세요.
              </p>
            )}
          </section>
          {props.children}
        </Side>
      )}
      {choosing && (
        <PresetDialog project={project} onClose={() => setChoosing(false)} />
      )}
    </>
  );
}

const BALL = [
  "  cccc  ",
  " cbbbbc ",
  "cbaabbbc",
  "cbabbbbc",
  "cbbbbbdc",
  "cbbbbddc",
  " cbdddc ",
  "  cccc  ",
];
const INK: Record<string, string> = {
  a: "#f4d9a0",
  b: "#d98a4e",
  c: "#4a2c40",
  d: "#a5524a",
};
/** 도트로 찍은 공. 다른 세 가지의 공과 짝이다. */
const Dots = () => (
  <svg viewBox="0 0 8 8" className="size-10 shrink-0" aria-hidden>
    {BALL.flatMap((line, y) =>
      [...line].map(
        (ink, x) =>
          INK[ink] && (
            <rect
              // biome-ignore lint/suspicious/noArrayIndexKey: 자리가 바뀌지 않는 그림이다
              key={`${x} ${y}`}
              x={x}
              y={y}
              width="1.02"
              height="1.02"
              fill={INK[ink]}
            />
          ),
      ),
    )}
  </svg>
);

/** Blender로 바꾸는 동안 무엇을 어디까지 했고 얼마나 지났는지. 남은 시간은 알 수 없다. */
export function Converting({ jobId }: { jobId: string | null }) {
  const progress = useProgress();
  const now = progress && progress.job_id === jobId ? progress : null;
  const [since] = useState(Date.now);
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const timer = setInterval(
      () => setSeconds(Math.floor((Date.now() - since) / 1000)),
      1000,
    );
    return () => clearInterval(timer);
  }, [since]);
  return (
    <div className="space-y-1">
      <p>
        {stepText(now)}{" "}
        <span className="text-soft">{elapsedText(seconds)}</span>
      </p>
      <Progress
        done={now?.step ? now.done : 0}
        total={now?.step ? now.total : 1}
        label="바꾸는 중"
      />
    </div>
  );
}

/** 몇 장째 그리는지. 차례를 기다리거나 Blender가 켜지고 모델을 읽는 동안에는 아직 소식이 없다. */
function Drawing({ jobId }: { jobId: string | null }) {
  const progress = useProgress();
  const { done, total } =
    progress && progress.job_id === jobId ? progress : { done: 0, total: 1 };
  return (
    <div className="space-y-1">
      <p>
        {done === 0
          ? "그릴 준비를 하고 있습니다. 10초 넘게 걸릴 수 있습니다."
          : done < total
            ? `${total}장 중 ${done}장을 그렸습니다.`
            : "다 그렸습니다. 마무리하고 있습니다."}
      </p>
      <Progress done={done} total={total} label="그리는 중" />
    </div>
  );
}
