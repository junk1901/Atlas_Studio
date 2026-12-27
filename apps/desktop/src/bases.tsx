// 다른 모델의 출발점으로 쓸 기본 모델을 등록하고 모아 본다.
import { useState } from "react";
import type { Screen } from "./app";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { BaseKind } from "./bindings/BaseKind";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import type { Skeleton } from "./bindings/Skeleton";
import { useAction, useBases, useRevisionJob } from "./data";
import { ipc } from "./ipc";
import {
  baseNext,
  bonesText,
  guessKind,
  KIND,
  RIGHTS,
  revisionName,
} from "./logic";
import { Converting, useBlender } from "./model";
import { Choice, Dock, ErrorBox, Thumb } from "./ui";

/** 에셋을 기본 모델로 등록하거나 종류를 바꾼다. */
export function BasePanel(
  props: Pick<Screen, "go" | "notify"> & {
    detail: AssetDetail;
    skeleton: Skeleton | null | undefined;
  },
) {
  const { row, base } = props.detail;
  const [kind, setKind] = useState(
    base ?? guessKind(row.category, props.skeleton),
  );
  const { busy, error, run } = useAction();
  const save = (to: BaseKind | null, text: string) =>
    run(async () => {
      await ipc.baseSet(row.id, to);
      props.notify(text, () => ipc.baseSet(row.id, base));
    });
  return (
    <section className="panel space-y-3">
      <h2>기본 모델</h2>
      <p>
        {base
          ? "기본 모델로 등록했습니다."
          : "캐릭터나 옷을 만들 때 출발점으로 쓸 모델이면 등록해 두세요. 파일은 바뀌지 않습니다."}
      </p>
      <Choice
        label="무엇인가요?"
        value={kind}
        options={KIND}
        onChange={(to) => {
          setKind(to);
          if (base) save(to, `종류를 "${KIND[to]}"로 바꿨습니다`);
        }}
      />
      <ErrorBox error={error} />
      {base ? (
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="btn"
            onClick={() => props.go({ at: "bases" })}
          >
            기본 모델 모두 보기
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() =>
              save(null, "등록을 풀었습니다. 모델은 그대로 있습니다")
            }
          >
            등록 풀기
          </button>
        </div>
      ) : (
        <button
          type="button"
          className="btn btn-go"
          disabled={busy}
          onClick={() => save(kind, "기본 모델로 등록했습니다")}
        >
          기본 모델로 등록
        </button>
      )}
    </section>
  );
}

/** Blender 작업 파일을 GLB로 바꾼다. */
export function BlendPanel(props: {
  project: Project;
  revision: Revision;
  onSaved: (revisionId: string) => void;
  onSettings: () => void;
}) {
  const { jobId, working, error, start } = useRevisionJob(props.onSaved);
  const blender = useBlender();
  return (
    <Dock
      title="GLB로 바꿀까요?"
      about="Blender 화면에 보이는 모델로 GLB를 새로 만듭니다. 원본은 그대로 둡니다."
      actions={
        blender === false ? (
          <button
            type="button"
            className="btn btn-go btn-big"
            onClick={props.onSettings}
          >
            Blender 고르러 가기
          </button>
        ) : (
          <button
            type="button"
            className="btn btn-go btn-big"
            disabled={working || !blender}
            onClick={() =>
              start(() =>
                ipc.modelNormalize(props.project.id, props.revision.id, {
                  scale: 1,
                  up: "y",
                  turn: 0,
                  center: false,
                  blender: null,
                }),
              )
            }
          >
            {working ? "바꾸는 중" : "GLB로 바꾸기"}
          </button>
        )
      }
    >
      {working && <Converting jobId={jobId} />}
      {blender === false && (
        <p>바꾸려면 설정에서 Blender를 먼저 골라 주세요.</p>
      )}
      <ErrorBox error={error} />
    </Dock>
  );
}

export function BasesScreen({ project, go }: Screen) {
  const bases = useBases(project.id);
  const ids = bases.data?.map((b) => b.asset_id) ?? [];
  const choose = (
    <button
      type="button"
      className="btn"
      onClick={() => go({ at: "library", only: {} })}
    >
      모델 고르러 가기
    </button>
  );
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <h1>기본 모델</h1>
        <p className="flex-1 text-soft">
          캐릭터나 옷을 만들 때 출발점으로 쓸 모델을 모아 둡니다.
        </p>
        {ids.length > 0 && choose}
      </div>
      <ErrorBox error={bases.error} />
      {bases.data?.length === 0 && (
        <div className="grid place-items-center gap-3 py-20 text-center">
          <p>
            아직 기본 모델이 없습니다. GLB나 BLEND를 가져와 열고, "정보와
            출처"에서 "기본 모델로 등록"을 누르세요.
          </p>
          {choose}
        </div>
      )}
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-3">
        {bases.data?.map((b, index) => {
          const shown = b.ready ?? b.latest;
          const next = baseNext(b);
          return (
            <li key={b.asset_id}>
              <button
                type="button"
                className="card w-full"
                onClick={() => go({ at: "asset", ids, index, review: false })}
              >
                <Thumb key={shown.id} revisionId={shown.id} file={shown} wide />
                <span className="block space-y-0.5 px-3 pt-2 pb-3">
                  <span className="block truncate font-semibold">{b.name}</span>
                  <span className="block text-soft">
                    {KIND[b.kind]}, {revisionName(shown)}
                  </span>
                  <span className="block text-soft">
                    뼈 {shown.model ? bonesText(shown.model) : "아직 모름"}
                  </span>
                  <span className="block text-soft">
                    권리 {RIGHTS[b.rights]}
                  </span>
                  <span
                    className={`block ${next.ready ? "text-good" : "text-warn"}`}
                  >
                    {next.text}
                  </span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
