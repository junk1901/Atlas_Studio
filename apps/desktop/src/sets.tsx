// 같은 대상을 여러 방향에서 본 그림을 묶는다.
import { useQuery } from "@tanstack/react-query";
import { Check } from "lucide-react";
import { useEffect, useState } from "react";
import type { Screen } from "./app";
import type { AssetRow } from "./bindings/AssetRow";
import type { Direction } from "./bindings/Direction";
import type { JobItem } from "./bindings/JobItem";
import type { Picked } from "./bindings/Picked";
import type { Project } from "./bindings/Project";
import type { ReferenceCheck } from "./bindings/ReferenceCheck";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { ServicePlan } from "./bindings/ServicePlan";
import { useAction, useItems, useSetCheck, useSets } from "./data";
import { ipc } from "./ipc";
import {
  azimuthOf,
  ITEM_STATE,
  PLAN,
  type Placed,
  placeAll,
  placeNote,
  SET_STEPS,
  SIDE,
  sentText,
  setNotes,
  setReady,
  setStep,
  sideAt,
  TRIPO_TERMS,
  tripoTerms,
  uploadText,
} from "./logic";
import { useSheet } from "./sheet";
import { Choice, Dialog, ErrorBox, TextField, Thumb } from "./ui";

/** 흔히 쓰는 네 방향이 먼저다. */
const SIDES = ["S", "W", "N", "E", "SW", "SE", "NW", "NE"] as Direction[];

/** 그림마다 방향을 정한다. `set`을 주면 그 묶음을 고치고, 아니면 어디에 넣을지 고른다. */
export function SetDialog(props: {
  project: Project;
  rows: AssetRow[];
  set?: ReferenceSet;
  onClose: () => void;
  /** `jobId`는 묶은 그림을 준비하는 작업이다. 이미 준비된 그림뿐이면 없다. */
  onSaved: (text: string, jobId?: string) => void;
}) {
  const { project, rows } = props;
  const sets = useSets(project.id).data ?? [];
  const [set, setSet] = useState(props.set);
  const [name, setName] = useState(props.set?.name ?? rows[0]?.name ?? "");
  const [placed, setPlaced] = useState(() =>
    placeAll(props.set?.views ?? [], rows),
  );
  const { busy, error, run } = useAction();
  const note = placeNote(placed);
  const move = (id: string, side: Placed["side"]) =>
    setPlaced(placed.map((p) => (p.asset_id === id ? { ...p, side } : p)));
  const save = () =>
    run(async () => {
      const places = placed.flatMap(({ side, revision_id }) =>
        side && side !== "-"
          ? [{ azimuth_deg: azimuthOf(side), revision_id }]
          : [],
      );
      const saved = await ipc.referenceSave(
        set?.id ?? null,
        project.id,
        name,
        places,
      );
      props.onSaved(
        `"${name.trim()}"에 그림 ${places.length}개를 묶었습니다`,
        setReady(saved) ? undefined : await ipc.referenceAlign(saved.id),
      );
    });
  return (
    <Dialog
      title={props.set ? "묶음 고치기" : "방향별로 묶기"}
      onClose={props.onClose}
    >
      <div className="space-y-4">
        {!props.set && sets.length > 0 && (
          <Choice
            label="어디에 넣을까요?"
            value={set?.id ?? ""}
            options={{
              "": "새 묶음",
              ...Object.fromEntries(sets.map((s) => [s.id, s.name])),
            }}
            onChange={(id) => {
              const next = sets.find((s) => s.id === id);
              setSet(next);
              setName(next?.name ?? rows[0]?.name ?? "");
              setPlaced(placeAll(next?.views ?? [], rows));
            }}
          />
        )}
        <TextField label="묶음 이름" value={name} onChange={setName} />
        <p className="text-soft">
          어느 쪽에서 본 그림인지 고르세요. 옆모습은 얼굴이 화면 왼쪽을 향하면
          왼쪽, 오른쪽을 향하면 오른쪽입니다.
        </p>
        <ul className="space-y-3">
          {placed.map((p) => (
            <li key={p.asset_id} className="flex items-center gap-3">
              <span className="w-20 shrink-0 overflow-hidden rounded-md">
                <Thumb revisionId={p.revision_id} file={p} size={128} />
              </span>
              <span className="min-w-0 flex-1">
                <Choice
                  label={p.name}
                  value={p.side}
                  options={
                    Object.fromEntries([
                      ...(p.side ? [] : [["", "방향 고르기"]]),
                      ...SIDES.map((s) => [s, SIDE[s]]),
                      ["-", "넣지 않기"],
                    ]) as Record<Placed["side"], string>
                  }
                  onChange={(side) => move(p.asset_id, side)}
                />
              </span>
            </li>
          ))}
        </ul>
        {note && <p className="text-warn">{note}</p>}
        <ErrorBox error={error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || note !== null || !name.trim()}
          onClick={save}
        >
          {set ? "묶음 저장" : "묶음 만들기"}
        </button>
      </div>
    </Dialog>
  );
}

/** 그림 한 장으로 시작한다. 앞모습 하나로 묶음을 만들고 바로 준비한다. */
export function StartPanel(
  props: Pick<Screen, "project" | "go"> & { name: string; revisionId: string },
) {
  const { busy, error, run } = useAction();
  const sheet = useSheet(props.revisionId);
  // 시트는 나누기 전의 그림에서 시작한다.
  if (sheet.data !== null) return null;
  const start = () =>
    run(async () => {
      const set = await ipc.referenceSave(null, props.project.id, props.name, [
        { azimuth_deg: 0, revision_id: props.revisionId },
      ]);
      props.go({ at: "sets", jobId: await ipc.referenceAlign(set.id) });
    });
  return (
    <section className="panel space-y-2">
      <h2>3D 모델 만들기</h2>
      <p>
        앞에서 본 그림이면 이 한 장으로 시작할 수 있습니다. 옆이나 뒤 그림도
        있으면 모든 에셋에서 함께 골라 "방향별로 묶기"를 누르세요.
      </p>
      <ErrorBox error={error} />
      <button type="button" className="btn" disabled={busy} onClick={start}>
        이 그림으로 시작하기
      </button>
    </section>
  );
}

/** 그림을 준비하는 작업이 어디까지 했는지. */
function Preparing(props: { items: JobItem[]; working: boolean }) {
  const { items } = props;
  return (
    <section className="panel space-y-2" aria-label="그림 준비">
      <h2>
        {props.working
          ? "3D로 만들 그림을 준비하고 있습니다"
          : "그림을 준비하다 멈췄습니다"}
      </h2>
      <ol className="space-y-1">
        {items.map((i) => (
          <li key={i.key} className={i.state === "pending" ? "text-soft" : ""}>
            {i.label}: {ITEM_STATE[i.state]}
          </li>
        ))}
      </ol>
      <ErrorBox error={items.find((i) => i.state === "failed")?.error} />
    </section>
  );
}

export function SetsScreen({
  project,
  go,
  notify,
  jobId,
}: Screen & { jobId?: string }) {
  const sets = useSets(project.id);
  const items = useItems(jobId ?? null).data ?? [];
  const left = items.some((i) => i.state !== "succeeded");
  const working =
    left && !items.some((i) => i.state === "failed" || i.state === "cancelled");
  const prepare = (id: string) => go({ at: "sets", jobId: id });
  const [editing, setEditing] = useState<ReferenceSet | null>(null);
  const { busy, error, run } = useAction();
  const remove = (set: ReferenceSet) =>
    run(async () => {
      await ipc.referenceDelete(set.id, true);
      notify(`"${set.name}" 묶음을 지웠습니다. 그림은 그대로 있습니다`, () =>
        ipc.referenceDelete(set.id, false),
      );
    });
  const choose = (
    <button
      type="button"
      className="btn"
      onClick={() => go({ at: "library", only: {} })}
    >
      그림 고르러 가기
    </button>
  );
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h1>방향별 묶음</h1>
        <p className="flex-1 text-soft">
          같은 캐릭터나 물건을 앞, 옆, 뒤에서 본 그림을 모아 둡니다. 나중에 3D
          모델을 만들 때 씁니다.
        </p>
        {sets.data?.length ? choose : null}
      </div>
      <ErrorBox error={error ?? sets.error} />
      {left && <Preparing items={items} working={working} />}
      {sets.data?.length === 0 && !left && (
        <div className="grid place-items-center gap-3 py-20 text-center">
          <p>
            아직 묶음이 없습니다. 가지고 있는 것에 맞게 시작하면 그림 준비는
            앱이 이어서 합니다.
          </p>
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2 text-left">
            <dt className="font-semibold">앞모습 한 장</dt>
            <dd>
              그림을 열고 "자세한 설정"에서 "이 그림으로 시작하기"를 누릅니다.
            </dd>
            <dt className="font-semibold">앞, 옆, 뒤 그림</dt>
            <dd>
              모든 에셋에서 함께 고르고 "방향별로 묶기"를 누릅니다. 가장 맞게
              나옵니다.
            </dd>
            <dt className="font-semibold">빙 돌려 찍은 영상</dt>
            <dd>영상을 열고 "방향별 그림 고르기"를 누릅니다.</dd>
          </dl>
          {choose}
        </div>
      )}
      {sets.data?.map((set) => (
        <section key={set.id} className="panel space-y-3" aria-label={set.name}>
          <div className="flex items-center gap-2">
            <h2 className="min-w-0 flex-1 truncate text-base">{set.name}</h2>
            <button
              type="button"
              className="btn"
              onClick={() => setEditing(set)}
            >
              고치기
            </button>
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => remove(set)}
            >
              지우기
            </button>
          </div>
          <Stages set={set} go={go} />
          <Align set={set} working={working} onStart={prepare} />
          {setReady(set) ? (
            <Checked set={set} go={go} notify={notify} />
          ) : (
            <>
              <Receive set={set} go={go} />
              <Views set={set} go={go} />
            </>
          )}
        </section>
      ))}
      {editing && (
        <SetDialog
          project={project}
          rows={[]}
          set={editing}
          onClose={() => setEditing(null)}
          onSaved={(text, id) => {
            setEditing(null);
            notify(text);
            if (id) prepare(id);
          }}
        />
      )}
    </div>
  );
}

/** 그림에서 3D 모델까지 가는 순서와 지금 할 일. */
function Stages({ set, go }: { set: ReferenceSet; go: Screen["go"] }) {
  const now = setStep(set);
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1">
      <ol className="contents">
        {SET_STEPS.map((name, i) => (
          <li
            key={name}
            aria-current={i === now ? "step" : undefined}
            className={`flex items-center gap-1 ${i === now ? "font-semibold" : "text-soft"}`}
          >
            {i < now ? (
              <Check size={15} aria-label="끝남" className="text-good" />
            ) : (
              `${i + 1}.`
            )}{" "}
            {name}
          </li>
        ))}
      </ol>
      {set.made.length > 0 && (
        <button
          type="button"
          className="link"
          onClick={() =>
            go({ at: "asset", ids: set.made, index: 0, review: false })
          }
        >
          받은 모델 {set.made.length}개 보기
        </button>
      )}
    </div>
  );
}

/** 맞춘 그림에서 살펴볼 곳을 알려 주고, 그림마다 점수를 붙인다. */
function Checked({
  set,
  go,
  notify,
}: { set: ReferenceSet } & Pick<Screen, "go" | "notify">) {
  const { data, error } = useSetCheck(set);
  const notes = setNotes(data?.findings ?? []);
  const sides = set.views.some((v) => v.azimuth_deg % 180 !== 0);
  return (
    <>
      <div aria-live="polite" className="space-y-1">
        {!data && !error && <p>어긋난 곳이 있는지 보고 있습니다.</p>}
        <ErrorBox error={error} />
        {notes.length > 0 && (
          <>
            <h3 className="font-semibold text-warn">
              살펴볼 곳 {notes.length}가지
            </h3>
            <ul className="list-disc space-y-1 pl-5">
              {notes.map((n) => (
                <li key={n.sides.join() + n.message}>
                  <b>{n.sides.join(", ")}</b>: {n.message}
                </li>
              ))}
            </ul>
          </>
        )}
        {data && notes.length === 0 && (
          <p className="text-good">
            {set.views.length > 1
              ? "어긋난 곳을 찾지 못했습니다."
              : "그림에 문제가 없습니다. 다른 방향을 더하면 서로 맞는지도 봅니다."}
          </p>
        )}
        {data && sides && (
          <p className="text-soft">
            왼쪽과 오른쪽이 뒤바뀐 것은 앱이 알 수 없습니다. "왼쪽"은 얼굴이
            화면 왼쪽을 향한 그림인지 보세요.
          </p>
        )}
      </div>
      {data && <Upload set={set} check={data} notify={notify} />}
      <Receive set={set} go={go} />
      <Views set={set} go={go} scores={data?.scores} />
    </>
  );
}

/** 3D로 만들 때 Tripo에 올릴 그림과, 빼는 그림의 이유. */
function Upload(
  props: { set: ReferenceSet; check: ReferenceCheck } & Pick<Screen, "notify">,
) {
  const { upload, left_out } = props.check;
  const { busy, error, run } = useAction();
  const save = () =>
    run(async () => {
      const made = await ipc.handoffExport(props.set.id);
      if (made)
        props.notify(
          `그림 ${made.pictures}장과 올리는 방법을 넣었습니다: ${made.path}`,
        );
    });
  return (
    <section aria-label="Tripo에 올릴 그림" className="space-y-1">
      <h3 className={`font-semibold ${upload.length ? "" : "text-warn"}`}>
        {uploadText(upload)}
      </h3>
      <p className="text-soft">
        Tripo는 그림으로 3D 모델을 만드는 웹 서비스입니다. 앱이 대신 보내지는
        않고, 그림과 올리는 방법을 폴더에 담아 드립니다.
        {upload.length === 1 &&
          " 옆이나 뒤 그림을 더하면 가려진 곳도 더 맞게 나옵니다."}
      </p>
      {left_out.length > 0 && (
        <ul className="list-disc space-y-1 pl-5">
          {setNotes(left_out).map((n) => (
            <li key={n.sides.join() + n.message}>
              <b>{n.sides.join(", ")}</b>: {n.message}
            </li>
          ))}
        </ul>
      )}
      {upload.length > 0 && (
        <button
          type="button"
          className={`btn ${props.set.handoffs.length ? "" : "btn-go"}`}
          disabled={busy}
          onClick={save}
        >
          폴더에 담기
        </button>
      )}
      <ErrorBox error={error} />
    </section>
  );
}

/** 폴더에 담은 적이 있으면, 그 그림으로 만든 모델을 넣는 단추를 보여 준다. */
function Receive({ set, go }: { set: ReferenceSet; go: Screen["go"] }) {
  const [open, setOpen] = useState(false);
  const last = set.handoffs[0];
  if (!last) return null;
  return (
    <div className="flex flex-wrap items-center gap-3">
      <button
        type="button"
        className="btn btn-go"
        onClick={() => setOpen(true)}
      >
        받은 모델 넣기
      </button>
      <p className="flex-1 text-soft">
        {sentText(last)}으로 Tripo에서 모델을 만들었으면 내려받은 파일을
        넣으세요.
      </p>
      {open && (
        <ReceiveDialog set={set} go={go} onClose={() => setOpen(false)} />
      )}
    </div>
  );
}

const PLANS = { "": "고르기", ...PLAN };

/** 받은 모델을 올린 그림과 그날의 약관에 이어 등록하고, 끝나면 연다. */
function ReceiveDialog(props: {
  set: ReferenceSet;
  go: Screen["go"];
  onClose: () => void;
}) {
  const { set, go } = props;
  const [sent, setSent] = useState(set.handoffs[0]?.id ?? "");
  const [file, setFile] = useState<Picked | null>(null);
  const [plan, setPlan] = useState<ServicePlan | "">("");
  const [proof, setProof] = useState<Picked | null>(null);
  const [madeOn, setMadeOn] = useState(new Date().toLocaleDateString("sv"));
  const [model, setModel] = useState("");
  const [jobId, setJobId] = useState<string | null>(null);
  const { busy, error, run } = useAction();
  const licenses = useQuery({
    queryKey: ["licenses"],
    queryFn: ipc.licenseList,
  });
  /** 같은 날 같은 요금제로 만든 것은 약관 기록 하나를 함께 쓴다. */
  const same = plan
    ? licenses.data?.find((l) => l.terms.name === tripoTerms(plan).name)
    : undefined;
  const items = useItems(jobId).data;
  const working =
    jobId !== null &&
    (!items || items.some((i) => ["pending", "running"].includes(i.state)));
  const failed = items?.find((i) => i.state === "failed");
  const made = (items ?? []).flatMap((i) =>
    i.output?.kind === "import" && i.output.asset_id ? i.output.asset_id : [],
  );
  const opened = !working && !failed && made[0] ? made.join() : null;
  useEffect(() => {
    if (opened)
      go({ at: "asset", ids: opened.split(","), index: 0, review: false });
  }, [opened, go]);

  const save = () =>
    run(async () => {
      if (!file || !plan) return;
      let license = same;
      if (!license)
        license = await ipc.licenseAdd(
          { ...tripoTerms(plan), terms_captured_at: proof ? Date.now() : null },
          proof?.token ?? null,
          [],
        );
      else if (proof && !license.proof_hash)
        await ipc.licenseProve(license.id, proof.token);
      setJobId(
        await ipc.handoffReceive(file.token, {
          handoff_id: sent,
          plan,
          model: model.trim() || null,
          made_on: madeOn,
          license_id: license.id,
        }),
      );
    });
  return (
    <Dialog title="받은 모델 넣기" onClose={props.onClose}>
      <div className="space-y-4">
        {set.handoffs.length > 1 && (
          <Choice
            label="어떤 그림을 올렸나요?"
            value={sent}
            options={Object.fromEntries(
              set.handoffs.map((h) => [h.id, sentText(h)]),
            )}
            onChange={setSent}
          />
        )}
        <div className="flex items-center gap-2">
          <button
            type="button"
            className="btn"
            onClick={() =>
              run(async () => setFile((await ipc.pickImport(false)) ?? file))
            }
          >
            모델 파일 고르기
          </button>
          <span className="min-w-0 truncate text-soft">
            {file?.names.join(", ") ?? "Tripo에서 내려받은 GLB나 FBX"}
          </span>
        </div>
        <Choice
          label="어떤 요금제로 만들었나요?"
          value={plan}
          options={PLANS}
          onChange={setPlan}
        />
        {plan === "free" && (
          <p className="text-warn">
            무료로 만든 모델은 상업용으로 내보낼 수 없습니다. 나중에 구독해도
            바뀌지 않습니다.
          </p>
        )}
        {plan === "paid_public" && (
          <p className="text-warn">
            공개로 만든 모델을 상업용으로 써도 되는지는 확인하지 못했습니다.
            상업용으로 쓰려면 비공개로 만드세요.
          </p>
        )}
        {plan === "paid_private" &&
          (same?.proof_hash ? (
            <p className="text-soft">오늘 넣은 약관 사본을 함께 씁니다.</p>
          ) : (
            <div className="space-y-1">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  className="btn"
                  onClick={() =>
                    run(async () => setProof((await ipc.pickFiles()) ?? proof))
                  }
                >
                  약관 PDF 고르기
                </button>
                <span className="min-w-0 truncate text-soft">
                  {proof?.names[0] ?? "나중에 넣어도 됩니다"}
                </span>
              </div>
              <p className="select-text text-soft">
                {TRIPO_TERMS} 를 브라우저에서 열어 PDF로 저장하세요. 넣기 전에는
                상업용으로 내보낼 수 없습니다.
              </p>
            </div>
          ))}
        <TextField
          label="만든 날"
          type="date"
          value={madeOn}
          onChange={setMadeOn}
        />
        <TextField
          label="Tripo에서 고른 모델 (몰라도 됩니다)"
          placeholder="P2.0, H3.5 등"
          value={model}
          onChange={setModel}
        />
        <ErrorBox error={error ?? failed?.error ?? licenses.error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={
            busy || working || !file || !plan || !madeOn || !licenses.data
          }
          onClick={save}
        >
          {working ? "넣는 중" : "모델 넣기"}
        </button>
      </div>
    </Dialog>
  );
}

/** 그림을 모두 같은 키와 발 위치로 맞춘다. 끝나면 묶음의 그림이 저절로 바뀐다. */
function Align(props: {
  set: ReferenceSet;
  /** 다른 묶음을 준비하는 중에도 기다린다. */
  working: boolean;
  onStart: (jobId: string) => void;
}) {
  const { set } = props;
  const { busy, error, run } = useAction();
  const working = busy || props.working;
  if (!set.views.length) return null;
  const done = setReady(set);
  return (
    <>
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className={`btn ${done ? "" : "btn-go"}`}
          disabled={working}
          onClick={() =>
            run(async () => props.onStart(await ipc.referenceAlign(set.id)))
          }
        >
          {working
            ? "맞추는 중"
            : done
              ? "다시 맞추기"
              : "크기와 발 위치 맞추기"}
        </button>
        <p className="flex-1 text-soft">
          {done
            ? "모두 키가 같고 발이 같은 줄에 있습니다. 배경이 덜 지워졌으면 그림을 눌러 배경을 지우고 다시 맞추세요."
            : "키를 같게 하고 발을 같은 줄에 놓습니다. 배경도 지웁니다. 원본은 그대로 남습니다."}
        </p>
      </div>
      <ErrorBox error={error} />
    </>
  );
}

/** 네 방향은 비어 있어도 자리를 보여 주고, 비스듬한 방향은 있을 때만 보여 준다. */
function Views({
  set,
  go,
  scores,
}: {
  set: ReferenceSet;
  go: Screen["go"];
  scores?: number[];
}) {
  const bySide = new Map(set.views.map((v) => [sideAt(v.azimuth_deg), v]));
  const ids = set.views.map((v) => v.asset_id);
  return (
    <ul className="grid grid-cols-[repeat(auto-fill,9rem)] gap-3">
      {SIDES.filter((s, i) => i < 4 || bySide.has(s)).map((side) => {
        const view = bySide.get(side);
        const score = view && scores?.[set.views.indexOf(view)];
        return (
          <li key={side}>
            {view ? (
              <button
                type="button"
                className="card w-full"
                onClick={() =>
                  go({
                    at: "asset",
                    ids,
                    index: ids.indexOf(view.asset_id),
                    review: false,
                  })
                }
              >
                <Thumb
                  key={view.revision_id}
                  revisionId={view.revision_id}
                  file={view}
                />
                <span className="block px-3 pt-2 pb-3">
                  <span className="block font-semibold">{SIDE[side]}</span>
                  <span className="block truncate text-soft">{view.name}</span>
                  {score !== undefined && (
                    <span className={score < 100 ? "text-warn" : "text-soft"}>
                      그림 점수 {score}
                    </span>
                  )}
                </span>
              </button>
            ) : (
              <div className="grid h-full min-h-48 place-items-center rounded-lg border border-edge border-dashed text-soft">
                {SIDE[side]} 없음
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
