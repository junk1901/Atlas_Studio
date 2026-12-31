// 이름을 붙여 저장한 작업 순서. 단계를 늘어놓고 고치며, 다른 그림에 다시 쓴다.
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Images, Plus, Trash2 } from "lucide-react";
import {
  Fragment,
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import type { Screen } from "./app";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { Node } from "./bindings/Node";
import type { Order } from "./bindings/Order";
import type { Project } from "./bindings/Project";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import {
  client,
  NO_FILTER,
  useAction,
  useAssets,
  useOrders,
  useRevisionJob,
} from "./data";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import {
  addStep,
  freeName,
  isImage,
  moveStep,
  newOrder,
  removeStep,
  resultSize,
  STEP_NAME,
  setParams,
  smallOf,
  stepsText,
  stepsToAdd,
  unpackedText,
  withDots,
  withResultSize,
} from "./logic";
import { ALPHA, presetText, SCALE, useProjectPreset } from "./preset";
import { CheckBox, Choice, Dialog, ErrorBox, TextField, Thumb } from "./ui";

/** 단계가 하는 일. 처음 보는 사람도 고를 수 있게 결과로 말한다. */
const ABOUT: Record<string, string> = {
  cut: "한 가지 색인 배경을 투명하게 합니다. 배경이 복잡한 그림은 설정에서 받은 AI 모델로 지웁니다.",
  alpha: "가장자리에 남은 반투명한 픽셀을 정리합니다.",
  snap: "AI가 크게 그린 가짜 도트를 진짜 도트 크기로 줄입니다.",
  trim: "대상 둘레의 빈 곳을 잘라 냅니다.",
  scale: "그림을 작게 줄여 도트로 만듭니다.",
  room: "외곽선이 그림 밖으로 나가지 않게 둘레를 한 칸 비웁니다. 외곽선 두르기를 빼면 함께 빠집니다.",
  pad: "대상 둘레에 빈 곳을 넣습니다. 결과의 크기는 그대로입니다.",
  stabilize: "움직이는 그림에서 프레임마다 색이 달라 깜빡이는 것을 줄입니다.",
  palette: "정해 둔 색만 쓰게 합니다. 여러 그림의 색이 하나로 어울립니다.",
  despeckle:
    "혼자 있는 픽셀을 없앱니다. 눈의 빛처럼 한 픽셀짜리 그림도 사라집니다.",
  outline: "대상 둘레에 한 픽셀짜리 선을 긋습니다.",
  dots: "도트 하나를 여러 픽셀로 키웁니다. 모양은 그대로이고 그림만 커집니다.",
  review:
    "그림은 바꾸지 않습니다. 만들 때 여기서 기다렸다가, 왼쪽까지 한 그림을 보고 이어서 할지 정합니다. 배경이 잘 지워졌는지 볼 때 좋습니다.",
};

const within = (s: string, low: number, high: number) =>
  Math.min(high, Math.max(low, Math.trunc(Number(s)) || low));
const toHex = (color: [number, number, number]) =>
  `#${color.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
const fromHex = (hex: string): [number, number, number] => {
  const n = Number.parseInt(hex.slice(1), 16);
  return [n >> 16, (n >> 8) & 255, n & 255];
};

/** 단계 하나의 설정. 설정이 없는 단계면 아무것도 그리지 않는다. */
export function StepFields(props: {
  node: Node | undefined;
  change: (params: object) => void;
}) {
  const { node, change } = props;
  // 소수점을 찍는 도중의 글자도 그대로 보여 준다.
  const [cell, setCell] = useState<string | null>(null);
  if (node?.type === "alpha_clean")
    return (
      <>
        <TextField
          label="투명도 임계값"
          type="number"
          value={String(node.params.threshold)}
          onChange={(s) =>
            change({
              threshold: Math.min(255, Math.max(0, Math.trunc(Number(s)))),
            })
          }
        />
        <Choice
          label="투명도"
          value={node.params.mode}
          options={ALPHA}
          onChange={(mode) => change({ mode })}
        />
      </>
    );
  if (node?.type === "pixel_snap")
    return (
      <TextField
        label="칸 크기 (비우면 자동)"
        value={cell ?? String(node.params.cell ?? "")}
        onChange={(s) => {
          setCell(s);
          // 숫자가 아니면 0을 보내 허용 범위를 안내받는다.
          change({ cell: s.trim() === "" ? null : Number(s) || 0 });
        }}
      />
    );
  if (node?.type === "palette_map")
    return (
      <>
        <CheckBox
          checked={node.params.dither > 0}
          onChange={(on) => change({ dither: on ? 50 : 0 })}
        >
          디더링 (팔레트에 없는 색을 두 색의 무늬로 나타냅니다)
        </CheckBox>
        {node.params.dither > 0 && (
          <TextField
            label="디더링 세기 (1~100)"
            type="number"
            value={String(node.params.dither)}
            onChange={(s) => change({ dither: within(s, 1, 100) })}
          />
        )}
      </>
    );
  if (node?.type === "outline")
    return (
      <div className="flex flex-wrap items-center gap-3">
        <CheckBox
          checked={node.params.color === null}
          onChange={(on) => change({ color: on ? null : [0, 0, 0] })}
        >
          가장 어두운 색으로
        </CheckBox>
        {node.params.color && (
          <label className="flex items-center gap-2">
            외곽선 색
            <input
              type="color"
              value={toHex(node.params.color)}
              onChange={(e) => change({ color: fromHex(e.target.value) })}
            />
          </label>
        )}
      </div>
    );
  if (node?.type === "stabilize")
    return (
      <TextField
        label="깜빡임으로 볼 색 차이 (1~20)"
        type="number"
        value={String(node.params.tolerance)}
        onChange={(s) => change({ tolerance: within(s, 1, 20) })}
      />
    );
  return null;
}

/** 저장한 순서의 목록. */
export function OrdersScreen({ project, go, notify }: Screen) {
  const orders = useOrders();
  const { busy, error, run } = useAction();
  const make = () =>
    run(async () => {
      const preset = project.preset_revision_id;
      const recipe = preset
        ? addStep(await ipc.pipelineRecipe(preset), "cut", 0)
        : newOrder();
      const name = freeName(
        "새 순서",
        (orders.data ?? []).map((o) => o.name),
      );
      const made = await ipc.orderSave(null, name, recipe);
      go({ at: "order", id: made.id });
    });
  const remove = (o: Order) =>
    run(async () => {
      await ipc.orderDelete(o.id);
      notify(`"${o.name}" 순서를 지웠습니다`, () =>
        ipc.orderSave(null, o.name, o.recipe),
      );
    });
  const [sending, setSending] = useState<Order | null>(null);
  const receive = () =>
    run(async () => {
      const got = await ipc.exchangeReceive(project.id);
      if (got) notify(unpackedText(got));
    });
  const buttons = (
    <div className="flex gap-2">
      <button type="button" className="btn" disabled={busy} onClick={receive}>
        파일에서 가져오기
      </button>
      <button
        type="button"
        className="btn btn-go"
        disabled={busy || !orders.data}
        onClick={make}
      >
        새 순서 만들기
      </button>
    </div>
  );
  return (
    <div className="space-y-4">
      <div className="flex items-center gap-4">
        <div className="flex-1">
          <h1>작업 순서</h1>
          <p className="text-soft">
            그림에 할 일을 차례로 저장해 두고, 다른 그림에도 똑같이 합니다. 모든
            프로젝트에서 함께 씁니다.
          </p>
        </div>
        {orders.data?.length !== 0 && buttons}
      </div>
      <ErrorBox error={error ?? orders.error} />
      {orders.data?.length === 0 && (
        <div className="grid place-items-center gap-3 py-20 text-center">
          <p>
            아직 저장한 순서가 없습니다. 새로 만들거나, 마음에 드는 결과를 열고
            “이 순서 저장하기”를 누르세요.
          </p>
          {buttons}
        </div>
      )}
      <ul className="space-y-2">
        {orders.data?.map((o) => (
          <li key={o.id} className="panel flex items-center gap-3 p-3">
            <span className="min-w-0 flex-1 px-1">
              <strong className="block truncate">{o.name}</strong>
              <span className="block text-soft">{stepsText(o.recipe)}</span>
            </span>
            <button
              type="button"
              className="btn"
              aria-label={`${o.name} 열기`}
              onClick={() => go({ at: "order", id: o.id })}
            >
              열기
            </button>
            <button
              type="button"
              className="btn"
              aria-label={`${o.name} 파일로 보내기`}
              onClick={() => setSending(o)}
            >
              파일로 보내기
            </button>
            <button
              type="button"
              className="btn btn-bare"
              aria-label={`${o.name} 지우기`}
              disabled={busy}
              onClick={() => remove(o)}
            >
              지우기
            </button>
          </li>
        ))}
      </ul>
      {sending && (
        <SendDialog
          order={sending}
          project={project}
          onClose={() => setSending(null)}
          onSent={(file) => {
            setSending(null);
            notify(`"${file}" 파일을 만들었습니다`);
          }}
        />
      )}
    </div>
  );
}

function SendDialog(props: {
  order: Order;
  project: Project;
  onClose: () => void;
  onSent: (file: string) => void;
}) {
  const { order } = props;
  const preset = useProjectPreset(props.project);
  const [both, setBoth] = useState(true);
  const { busy, error, run } = useAction();
  return (
    <Dialog title={`“${order.name}” 파일로 보내기`} onClose={props.onClose}>
      <div className="space-y-4">
        <p>
          다른 PC나 다른 사람에게 줄 파일 하나를 만듭니다. 순서에 쓰는 팔레트도
          함께 들어갑니다. 그림은 들어가지 않습니다. 받은 쪽에서는 작업 순서의
          “파일에서 가져오기”로 엽니다.
        </p>
        {preset && (
          <CheckBox checked={both} onChange={setBoth}>
            이 프로젝트의 규격도 함께 넣기
            <span className="block text-soft">
              {preset.name}: {presetText(preset.spec)}
            </span>
          </CheckBox>
        )}
        <ErrorBox error={error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={busy}
          onClick={() =>
            run(async () => {
              const file = await ipc.exchangeSend(
                order.name,
                order.id,
                both ? (preset?.id ?? null) : null,
              );
              if (file) props.onSent(file);
            })
          }
        >
          저장할 곳 고르기
        </button>
      </div>
    </Dialog>
  );
}

/** 순서 하나를 고친다. */
export function OrderScreen(props: Screen & { id: string }) {
  const orders = useOrders();
  const order = orders.data?.find((o) => o.id === props.id);
  if (!order) return <ErrorBox error={orders.error} />;
  return <Editor key={order.id} {...props} order={order} />;
}

/** 프로젝트마다 마지막으로 고른 그림. 순서를 닫았다 열어도 그 그림으로 본다. */
const viewed = new Map<string, string>();

type Look = { url: string; small: string; width: number };

function Editor(props: Screen & { order: Order }) {
  const { project, order, go, notify } = props;
  const [recipe, setRecipe] = useState(order.recipe);
  const [name, setName] = useState(order.name);
  const [error, setError] = useState<AppError | null>(null);
  /** 보고 있는 단계. 넣은 그림이면 null이다. */
  const [at, setAt] = useState<string | null>(
    order.recipe.nodes.some((n) => n.key === "scale")
      ? "scale"
      : (order.recipe.nodes.at(-1)?.key ?? null),
  );
  const [adding, setAdding] = useState<number | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [chosen, setChosen] = useState<AssetRow | null>(null);
  const recent = useAssets({ ...NO_FILTER, project_id: project.id });
  const pictures = recent.data?.rows.filter(isImage) ?? [];
  const last = pictures.find((r) => r.id === viewed.get(project.id));
  const picture = chosen ?? last ?? pictures[0] ?? null;
  const job = useRevisionJob(
    useCallback(
      (_, asset) => {
        if (asset) go({ at: "asset", ids: [asset], index: 0, review: false });
      },
      [go],
    ),
  );

  // 멈추면 보고 정하는 화면으로 간다.
  const paused = job.waiting && job.jobId;
  useEffect(() => {
    if (paused) go({ at: "jobs", jobId: paused });
  }, [paused, go]);

  // 고친 차례대로 하나씩 저장한다. 이름이 겹쳐 저장하지 못해도 단계는 저장된다.
  const queue = useRef(Promise.resolve());
  const save = (to: Partial<Pick<Order, "name" | "recipe">>) => {
    queue.current = queue.current.then(async () => {
      const all = () => client.getQueryData<Order[]>(["orders"]) ?? [];
      const now = { ...(all().find((o) => o.id === order.id) ?? order), ...to };
      try {
        const saved = await ipc.orderSave(order.id, now.name, now.recipe);
        client.setQueryData(
          ["orders"],
          all().map((o) => (o.id === saved.id ? saved : o)),
        );
        setError(null);
      } catch (e) {
        setError(e as AppError);
      }
    });
    return queue.current;
  };
  const change = (next: Recipe) => {
    setRecipe(next);
    return save({ recipe: next });
  };

  const source = picture?.base_id;
  const preview = useQuery({
    queryKey: ["order-preview", source, recipe],
    queryFn: () => ipc.orderPreview(source ?? "", recipe),
    enabled: source !== undefined,
    placeholderData: (old, query) =>
      query?.queryKey[1] === source ? old : undefined,
    // 앱이 오래된 미리보기를 버리므로 여기에도 남겨 두지 않는다.
    gcTime: 0,
  });
  const { steps = [], error: stopped = null } = preview.data ?? {};
  const input: Look | null = source
    ? {
        url: thumbUrl(source, "full"),
        small: thumbUrl(source, 256),
        width: picture?.width ?? 0,
      }
    : null;
  const look = (i: number): Look | null => {
    const step = i < 0 ? null : steps[i];
    if (!step) return i < 0 ? input : null;
    const url = previewUrl(step.id);
    return { url, small: url, width: step.width };
  };
  const index = recipe.nodes.findIndex((n) => n.key === at);
  const node = recipe.nodes[index];
  const title = (i: number) =>
    STEP_NAME[recipe.nodes[i]?.key ?? ""] ?? "넣은 그림";
  /** 멈춘 단계. 그 뒤로는 그림이 없다. */
  const broken = stopped ? steps.length : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <h1 className="sr-only">{name}</h1>
      <div className="flex items-center gap-3 border-b border-line px-4 py-2.5">
        <button
          type="button"
          className="btn btn-bare px-2"
          aria-label="작업 순서 목록으로"
          onClick={() => go({ at: "orders" })}
        >
          <ArrowLeft size={18} aria-hidden />
        </button>
        <input
          className="field w-64 min-w-0 shrink text-base font-semibold"
          aria-label="순서의 이름"
          value={name}
          onChange={(e) => setName(e.target.value)}
          onBlur={() => name !== order.name && save({ name })}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
        <span className="min-w-0 flex-1 truncate text-soft">
          고칠 때마다 저장됩니다
        </span>
        <button
          type="button"
          className="btn"
          disabled={!picture}
          onClick={() => setChoosing(true)}
        >
          <Images size={18} aria-hidden />
          다른 그림으로 보기
        </button>
        <button
          type="button"
          className="btn btn-go"
          disabled={job.working || !picture || preview.isPending}
          onClick={() =>
            job.start(() =>
              ipc.pipelineRun(project.id, [source ?? ""], {
                ...recipe,
                preset_revision_id: project.preset_revision_id,
              }),
            )
          }
        >
          {job.working ? "만드는 중" : "이 그림에 하기"}
        </button>
      </div>
      {(error ?? job.error ?? preview.error) && (
        <div className="border-b border-line px-4 py-2">
          <ErrorBox error={error ?? job.error ?? preview.error} />
        </div>
      )}
      <div className="grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_18rem]">
        <div className="flex min-h-0 min-w-0 gap-6 p-5">
          {!picture ? (
            <div className="m-auto space-y-3 text-center">
              <p>
                {recent.isPending
                  ? "그림을 찾고 있습니다."
                  : "이 프로젝트에 그림이 없습니다. 그림을 가져오면 단계마다 어떻게 바뀌는지 보입니다."}
              </p>
              {!recent.isPending && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => go({ at: "import" })}
                >
                  그림 가져오기
                </button>
              )}
            </div>
          ) : (
            <>
              {node && (
                <Big label={`${title(index - 1)}${index ? "까지" : ""}`}>
                  <Picture look={look(index - 1)} />
                </Big>
              )}
              <Big label={node ? `${title(index)} 다음` : picture.name} strong>
                {broken !== null && index >= broken ? (
                  <div className="m-auto max-w-sm space-y-2 p-4">
                    {index > broken ? (
                      <p>
                        앞의 “{title(broken)}”에서 멈춰 보여 드릴 수 없습니다.
                      </p>
                    ) : (
                      <>
                        <ErrorBox error={stopped} />
                        {at === "cut" && (
                          <p className="text-soft">
                            만들 때는 설정에서 받은 AI 모델로 지웁니다. 단계를
                            미리 보려면 배경이 한 가지 색인 그림을 고르세요.
                          </p>
                        )}
                      </>
                    )}
                  </div>
                ) : (
                  <Picture look={look(index)} />
                )}
              </Big>
            </>
          )}
        </div>
        <aside
          className="flex min-h-0 flex-col gap-4 overflow-y-auto border-l border-line bg-panel p-4"
          aria-label="고른 단계"
        >
          <div className="space-y-1">
            <h2>{title(index)}</h2>
            <p className="text-soft">
              {node
                ? ABOUT[node.key]
                : "단계마다 어떻게 바뀌는지 보여 주는 그림입니다. 그림을 바꿔도 순서는 그대로입니다."}
            </p>
          </div>
          {node && (
            <>
              <Fields
                key={node.key}
                project={project}
                node={node}
                recipe={recipe}
                change={change}
              />
              <div className="mt-auto flex">
                <button
                  type="button"
                  className="btn btn-bare px-2"
                  disabled={index === 0}
                  onClick={() => change(moveStep(recipe, node.key, -1))}
                >
                  왼쪽으로
                </button>
                <button
                  type="button"
                  className="btn btn-bare px-2"
                  disabled={index === recipe.nodes.length - 1}
                  onClick={() => change(moveStep(recipe, node.key, 1))}
                >
                  오른쪽으로
                </button>
                {node.key !== "room" && (
                  <button
                    type="button"
                    className="btn btn-bare ml-auto px-2"
                    disabled={recipe.nodes.length === 1}
                    onClick={() => {
                      const next = removeStep(recipe, node.key);
                      setAt(next.nodes[Math.max(0, index - 1)]?.key ?? null);
                      change(next);
                      notify(`“${title(index)}” 단계를 뺐습니다`, () =>
                        change(recipe),
                      );
                    }}
                  >
                    <Trash2 size={18} aria-hidden />
                    빼기
                  </button>
                )}
              </div>
            </>
          )}
        </aside>
      </div>
      <section
        className="border-t border-line bg-panel px-5 pt-3 pb-4"
        aria-label="하는 순서"
      >
        <p className="mb-2">
          <strong className="mr-2">하는 순서</strong>
          <span className="text-soft">
            왼쪽부터 차례로 합니다. 누르면 그 단계가 크게 보입니다. 여러 그림에
            한꺼번에 하려면 모든 에셋에서 그림을 고르세요.
          </span>
        </p>
        <ol className="flex items-center gap-1.5 overflow-x-auto p-0.5 pb-2">
          <Card
            name="넣은 그림"
            look={input}
            on={node === undefined}
            onPress={() => setAt(null)}
          />
          {recipe.nodes.map((n, i) => (
            <Fragment key={n.key}>
              <Gap onPress={() => setAdding(i)} name={title(i - 1)} />
              <Card
                name={title(i)}
                look={look(i)}
                stopped={broken === i}
                on={n.key === at}
                onPress={() => setAt(n.key)}
              />
            </Fragment>
          ))}
          <Gap
            onPress={() => setAdding(recipe.nodes.length)}
            name={title(recipe.nodes.length - 1)}
          />
        </ol>
      </section>
      {adding !== null && (
        <AddDialog
          project={project}
          recipe={recipe}
          onClose={() => setAdding(null)}
          onAdd={(key, palette) => {
            change(addStep(recipe, key, adding, palette));
            setAt(key);
            setAdding(null);
          }}
        />
      )}
      {choosing && (
        <PictureDialog
          project={project}
          onClose={() => setChoosing(false)}
          onPick={(row) => {
            setChosen(row);
            viewed.set(project.id, row.id);
            setChoosing(false);
          }}
        />
      )}
    </div>
  );
}

const Big = (props: {
  label: string;
  strong?: boolean;
  children: ReactNode;
}) => (
  <figure className="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
    <figcaption
      className={`truncate ${props.strong ? "font-semibold" : "text-mid"}`}
    >
      {props.label}
    </figcaption>
    <div
      className={`checker flex min-h-0 flex-1 overflow-hidden rounded-lg border ${props.strong ? "border-soft" : "border-line"}`}
    >
      {props.children}
    </div>
  </figure>
);

/** 작은 도트 그림만 또렷하게 키운다. 큰 그림은 부드럽게 줄인다. */
const Picture = ({ look, small }: { look: Look | null; small?: boolean }) =>
  look && (
    <img
      src={small ? look.small : look.url}
      alt=""
      draggable={false}
      className={`size-full object-contain ${look.width <= 256 ? "pixels" : ""}`}
    />
  );

function Card(props: {
  name: string;
  look: Look | null;
  on: boolean;
  stopped?: boolean;
  onPress: () => void;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const { on } = props;
  // 새로 넣거나 옮긴 단계가 화면 밖에 있을 수 있다.
  useEffect(() => {
    if (on)
      ref.current?.scrollIntoView({ inline: "nearest", block: "nearest" });
  });
  return (
    <li className="shrink-0">
      <button
        ref={ref}
        type="button"
        className="tile block w-32 overflow-hidden text-left"
        aria-pressed={on}
        onClick={props.onPress}
      >
        <span className="checker flex aspect-[5/4] w-full items-center justify-center overflow-hidden">
          {props.stopped ? (
            <span className="text-bad">멈췄습니다</span>
          ) : (
            <Picture look={props.look} small />
          )}
        </span>
        <span className="block truncate px-2.5 py-1.5">{props.name}</span>
      </button>
    </li>
  );
}

const Gap = (props: { name: string; onPress: () => void }) => (
  <li className="shrink-0">
    <button
      type="button"
      className="grid size-7 place-items-center rounded-full border border-edge border-dashed text-mid hover:border-key hover:text-ink"
      aria-label={`${props.name} 뒤에 단계 넣기`}
      title="단계 넣기"
      onClick={props.onPress}
    >
      <Plus size={16} aria-hidden />
    </button>
  </li>
);

const usePalettes = (project: Project) =>
  useAssets({ ...NO_FILTER, project_id: project.id, category: "palette" }).data
    ?.rows ?? [];

/** 고른 단계의 설정. */
function Fields(props: {
  project: Project;
  node: Node;
  recipe: Recipe;
  change: (recipe: Recipe) => void;
}) {
  const { node, recipe, change } = props;
  const palettes = usePalettes(props.project);
  const canvas = useProjectPreset(props.project)?.spec.canvas;
  const set = (params: object) => change(setParams(recipe, node.key, params));
  const size = resultSize(recipe);
  if (node.key === "dots")
    return (
      <Choice
        label="도트 하나의 크기"
        value={String(smallOf(recipe)?.dot ?? 1)}
        options={Object.fromEntries(
          [1, 2, 3, 4, 6, 8].map((n) => [String(n), `${n}배로 키우기`]),
        )}
        hint={size ? `결과는 ${size.width} × ${size.height}입니다.` : undefined}
        onChange={(n) => change(withDots(recipe, Number(n)))}
      />
    );
  if (node.key === "scale" && node.type === "pixel_resize")
    return (
      <>
        {size && (
          <SizeField
            size={Math.max(size.width, size.height)}
            onChange={(side) => change(withResultSize(recipe, side))}
          >
            지금 {size.width} × {size.height}입니다.
            {canvas &&
              (canvas.width !== size.width || canvas.height !== size.height) &&
              ` 이 프로젝트의 규격은 ${canvas.width} × ${canvas.height}입니다.`}
          </SizeField>
        )}
        <Choice
          label="줄이는 방법"
          value={node.params.method}
          options={SCALE}
          onChange={(method) => set({ method })}
        />
      </>
    );
  if (node.type === "pad")
    return node.key === "room" ? null : (
      <div className="grid grid-cols-2 gap-3">
        {(
          [
            ["left", "왼쪽"],
            ["right", "오른쪽"],
            ["top", "위"],
            ["bottom", "아래"],
          ] as const
        ).map(([side, label]) => (
          <TextField
            key={side}
            label={label}
            type="number"
            value={String(node.params[side])}
            onChange={(s) => set({ [side]: within(s, 0, 256) })}
          />
        ))}
      </div>
    );
  if (node.type === "palette_map")
    return (
      <>
        <Choice
          label="팔레트"
          value={node.params.palette_revision_id}
          options={{
            [node.params.palette_revision_id]: "다른 프로젝트의 팔레트",
            ...Object.fromEntries(palettes.map((r) => [r.revision_id, r.name])),
          }}
          onChange={(palette_revision_id) => set({ palette_revision_id })}
        />
        <StepFields node={node} change={set} />
      </>
    );
  return <StepFields node={node} change={set} />;
}

/** 결과의 긴 변. 숫자를 치는 도중에는 여백까지 함께 줄어들지 않게, 다 적은 뒤에 바꾼다. */
function SizeField(props: {
  size: number;
  onChange: (side: number) => void;
  children: ReactNode;
}) {
  const [text, setText] = useState<string | null>(null);
  const done = () => {
    if (text !== null && Number(text) !== props.size)
      props.onChange(within(text, 8, 1024));
    setText(null);
  };
  return (
    <div className="space-y-2">
      <p className="font-medium">결과 크기</p>
      <div className="grid grid-cols-4 gap-1.5">
        {[32, 64, 128, 256].map((n) => (
          <button
            key={n}
            type="button"
            className="tile py-1.5"
            aria-pressed={props.size === n}
            onClick={() => props.onChange(n)}
          >
            {n}
          </button>
        ))}
      </div>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          done();
        }}
        onBlur={done}
      >
        <TextField
          label="직접 적기 (긴 변, 픽셀)"
          type="number"
          value={text ?? String(props.size)}
          onChange={setText}
        />
      </form>
      <p className="text-soft">{props.children}</p>
    </div>
  );
}

function AddDialog(props: {
  project: Project;
  recipe: Recipe;
  onClose: () => void;
  onAdd: (key: string, palette?: string) => void;
}) {
  const { recipe } = props;
  const palette = usePalettes(props.project)[0]?.revision_id;
  const list = stepsToAdd(recipe);
  /** 지금은 넣을 수 없는 까닭. */
  const why = (key: string) =>
    key === "palette" && !palette
      ? ".hex나 .gpl 팔레트 파일을 먼저 가져오세요."
      : key === "dots" && !recipe.nodes.some((n) => n.key === "scale")
        ? "“도트로 줄이기”를 먼저 넣으세요."
        : null;
  return (
    <Dialog title="어떤 단계를 넣을까요?" onClose={props.onClose}>
      {list.length === 0 && <p>모든 단계가 이미 들어 있습니다.</p>}
      <ul className="space-y-2">
        {list.map((key) => (
          <li key={key}>
            <button
              type="button"
              className="tile block w-full px-3 py-2 text-left disabled:opacity-60"
              disabled={why(key) !== null}
              onClick={() => props.onAdd(key, palette)}
            >
              <strong className="block">{STEP_NAME[key]}</strong>
              <span className="block text-soft">{why(key) ?? ABOUT[key]}</span>
            </button>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

function PictureDialog(props: {
  project: Project;
  onClose: () => void;
  onPick: (row: AssetRow) => void;
}) {
  const [text, setText] = useState("");
  // ponytail: 최근 200개만 보여 준다. 더 오래된 것은 이름으로 찾는다.
  const found = useAssets({
    ...NO_FILTER,
    project_id: props.project.id,
    text: text.trim() || null,
  });
  const rows = found.data?.rows.filter(isImage) ?? [];
  return (
    <Dialog title="어떤 그림으로 볼까요?" onClose={props.onClose}>
      <div className="space-y-3">
        <input
          type="search"
          className="field"
          aria-label="그림 이름 찾기"
          placeholder="그림 이름 찾기"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        <ErrorBox error={found.error} />
        {found.data && rows.length === 0 && <p>그림이 없습니다.</p>}
        <ul className="grid grid-cols-4 gap-2">
          {rows.map((r) => (
            <li key={r.id}>
              <button
                type="button"
                className="tile block w-full overflow-hidden text-left"
                onClick={() => props.onPick(r)}
              >
                <Thumb revisionId={r.base_id} file={r} size={128} />
                <span className="block truncate px-2 py-1">{r.name}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </Dialog>
  );
}

/** 결과를 만들 때 한 일을 이름을 붙여 저장한다. */
export function SaveOrderDialog(props: {
  /** `orderOf`가 준 것. */
  order: { recipe: Recipe } | { problem: string };
  base: Revision;
  name: string;
  onClose: () => void;
  onSaved: (order: Order) => void;
}) {
  const { order, base } = props;
  const recipe = "recipe" in order ? order.recipe : null;
  const taken = useOrders().data;
  const [typed, setTyped] = useState<string | null>(null);
  const name =
    typed ??
    freeName(
      `${props.name} 순서`,
      (taken ?? []).map((o) => o.name),
    );
  const { busy, error, run } = useAction();
  const preview = useQuery({
    queryKey: ["order-preview", base.id, recipe],
    queryFn: () => ipc.orderPreview(base.id, recipe ?? newOrder()),
    enabled: recipe !== null,
    gcTime: 0,
  }).data;
  if (!recipe)
    return (
      <Dialog title="이 순서 저장하기" onClose={props.onClose}>
        <p>{"problem" in order && order.problem}</p>
      </Dialog>
    );
  return (
    <Dialog title="이 순서 저장하기" onClose={props.onClose}>
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          run(async () =>
            props.onSaved(await ipc.orderSave(null, name, recipe)),
          );
        }}
      >
        <p className="text-soft">
          이 그림을 만들 때 한 일을 저장합니다. 다음부터 다른 그림에도 똑같이
          합니다.
        </p>
        <ol className="grid grid-cols-4 gap-2">
          {recipe.nodes.map((n, i) => {
            const step = preview?.steps[i];
            const url = step ? previewUrl(step.id) : "";
            return (
              <li key={n.key}>
                <span className="checker flex aspect-square overflow-hidden rounded-md">
                  <Picture
                    look={step ? { url, small: url, width: step.width } : null}
                  />
                </span>
                <span className="mt-1 block truncate text-center text-[12px]">
                  {STEP_NAME[n.key]}
                </span>
              </li>
            );
          })}
        </ol>
        <TextField label="이름" value={name} onChange={setTyped} />
        <ErrorBox error={error} />
        <button
          type="submit"
          className="btn btn-go"
          disabled={busy || !taken || !name.trim()}
        >
          저장
        </button>
      </form>
    </Dialog>
  );
}

/** 고른 그림에 할 순서를 고른다. */
export function UseOrderDialog(props: {
  project: Project;
  count: number;
  busy: boolean;
  error: AppError | null;
  onClose: () => void;
  onPick: (order: Order) => void;
  onOpenList: () => void;
}) {
  const orders = useOrders();
  const canvas = useProjectPreset(props.project)?.spec.canvas;
  const differs = (r: Recipe) => {
    const size = resultSize(r);
    return (
      canvas && (size?.width !== canvas.width || size.height !== canvas.height)
    );
  };
  return (
    <Dialog
      title={`그림 ${props.count}개에 할 순서를 고르세요`}
      onClose={props.onClose}
    >
      <div className="space-y-3">
        <ErrorBox error={props.error ?? orders.error} />
        {orders.data?.length === 0 && (
          <p>
            아직 저장한 순서가 없습니다. 작업 순서에서 새로 만들거나, 마음에
            드는 결과를 열고 “이 순서 저장하기”를 누르세요.
          </p>
        )}
        <ul className="space-y-2">
          {orders.data?.map((o) => (
            <li key={o.id}>
              <button
                type="button"
                className="tile block w-full px-3 py-2 text-left"
                disabled={props.busy}
                onClick={() => props.onPick(o)}
              >
                <strong className="block">{o.name}</strong>
                <span className="block text-soft">{stepsText(o.recipe)}</span>
                {differs(o.recipe) && (
                  <span className="block text-warn">
                    이 프로젝트의 규격({canvas?.width} × {canvas?.height})과
                    결과의 크기가 달라, 쓸 때 하나씩 예외로 허용해야 합니다.
                  </span>
                )}
              </button>
            </li>
          ))}
        </ul>
        <button type="button" className="link" onClick={props.onOpenList}>
          작업 순서 열기
        </button>
      </div>
    </Dialog>
  );
}
