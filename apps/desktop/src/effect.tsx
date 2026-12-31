// 이펙트를 게임에서 보여 줄 방법을 정하거나, Effekseer로 고친다.
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { BlendMode } from "./bindings/BlendMode";
import type { PictureAlpha } from "./bindings/PictureAlpha";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import type { SheetMeta } from "./bindings/SheetMeta";
import { useAction, useRevisionJob } from "./data";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import { Choice, Dialog, Dock, ErrorBox, StageChips, TextField } from "./ui";

const SAMPLES: Record<PictureAlpha, string> = {
  straight: "그대로가 맞습니다",
  premultiplied: "밝게 고친 쪽이 맞습니다",
};

export function EffectDialog(props: {
  project: Project;
  revision: Revision;
  onClose: () => void;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision } = props;
  const look = useQuery({
    queryKey: ["effect", revision.id],
    queryFn: () => ipc.effectLook(revision.id),
  });
  const node = revision.recipe?.nodes[0];
  const before = node?.type === "sheet_effect" ? node.params : null;
  const [alpha, setAlpha] = useState(before?.alpha ?? null);
  const [blend, setBlend] = useState<BlendMode | null>(before?.blend ?? null);
  const [looped, setLooped] = useState(before?.looped ?? false);
  const [ms, setMs] = useState(before?.duration_ms ?? null);
  const { working, error, start } = useRevisionJob(props.onSaved);
  const data = look.data;
  const way = blend ?? (data?.on_black ? "add" : "normal");
  // 그림만 보고 알 수 있으면 묻지 않는다.
  const chosen = data?.fixed ? alpha : "straight";
  const url = {
    straight: data && thumbUrl(data.revision_id, "full"),
    premultiplied: data?.fixed && previewUrl(data.fixed.id),
  };
  const time = (i: number) => ms ?? data?.sheet.frames[i]?.duration_ms ?? 100;
  // 거뭇한 가장자리는 밝은 바탕에서만 보이므로, 묻는 그림은 늘 밝은 바탕에 그대로 겹친다.
  const sample = (kind: PictureAlpha, asking: boolean) =>
    data &&
    url[kind] && (
      <Moving
        url={url[kind]}
        sheet={[revision.width ?? 1, revision.height ?? 1]}
        meta={data.sheet}
        time={time}
        looped={looped}
        glow={!asking && way === "add"}
        light={asking}
        name={asking ? SAMPLES[kind] : "게임에서 보일 모습"}
      />
    );
  return (
    <Dialog title="이펙트로 맞추기" onClose={props.onClose}>
      <div className="space-y-4">
        {data?.fixed && (
          <fieldset className="space-y-2">
            <legend>
              어느 쪽이 맞아 보이나요? 파일마다 색을 적는 방식이 달라 그림만
              보고는 알 수 없습니다. 가장자리가 거뭇하지 않은 쪽을 고르세요.
            </legend>
            <div className="grid grid-cols-2 gap-3">
              {(Object.keys(SAMPLES) as PictureAlpha[]).map((kind) => (
                <label key={kind} className="space-y-2">
                  {sample(kind, true)}
                  <span className="flex gap-2">
                    <input
                      type="radio"
                      name="alpha"
                      className="accent-key"
                      checked={alpha === kind}
                      onChange={() => setAlpha(kind)}
                    />
                    {SAMPLES[kind]}
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {chosen && (
          <div className="space-y-2">
            {sample(chosen, false)}
            <div className="flex items-center justify-between gap-3">
              <p className="text-soft">
                게임에서 보일 모습입니다. 바탕을 바꿔 가며 확인하세요.
              </p>
              <StageChips />
            </div>
          </div>
        )}
        <div className="grid grid-cols-2 gap-3">
          <Choice
            label="겹치는 방법"
            value={way}
            options={{
              normal: "보통 (연기, 먼지, 핏자국)",
              add: "빛나게 (불꽃, 번개, 마법)",
            }}
            onChange={setBlend}
          />
          <Choice
            label="되풀이"
            value={looped ? "loop" : "once"}
            options={{
              once: "한 번만 (타격, 폭발)",
              loop: "계속 (횃불, 오라)",
            }}
            onChange={(v) => setLooped(v === "loop")}
          />
          <TextField
            label="한 장을 보여 줄 시간(밀리초)"
            type="number"
            value={String(time(0))}
            onChange={(s) => setMs(Math.max(0, Math.trunc(Number(s)) || 0))}
          />
        </div>
        {data?.on_black && way === "add" && (
          <p className="text-soft">
            검은 바탕에 그린 그림입니다. 빛나게 겹치면 검은 곳은 보이지
            않습니다.
          </p>
        )}
        {!looped && (
          <p className="text-soft">
            게임에서는 마지막 장에서 멈춥니다. 다 보여 준 뒤에 지우는 것은
            게임에서 정하세요.
          </p>
        )}
        <ErrorBox error={error ?? look.error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={working || !data || !chosen || ms === 0}
          onClick={() =>
            chosen &&
            start(() =>
              ipc.sheetEffect(project.id, revision.id, {
                alpha: chosen,
                blend: way,
                looped,
                duration_ms: ms,
              }),
            )
          }
        >
          이대로 정하기
        </button>
      </div>
    </Dialog>
  );
}

/** 정한 대로 움직이는 모습. 한 번만 보여 주는 것은 잠깐 쉬었다가 다시 보여 준다. */
function Moving(props: {
  url: string;
  /** 시트 전체의 크기. */
  sheet: [number, number];
  meta: SheetMeta;
  time: (frame: number) => number;
  looped: boolean;
  glow: boolean;
  /** 고른 바탕과 상관없이 밝은 바탕에 놓는다. */
  light: boolean;
  name: string;
}) {
  const { url, meta, time, looped } = props;
  const [at, setAt] = useState(0);
  const last = at === meta.frames.length - 1;
  const wait = Math.max(time(at), 16) + (last && !looped ? 700 : 0);
  useEffect(() => {
    const timer = setTimeout(() => setAt(last ? 0 : at + 1), wait);
    return () => clearTimeout(timer);
  }, [at, last, wait]);
  const frame = meta.frames[at];
  if (!frame) return null;
  const { rect, source, width, height } = frame;
  return (
    <div
      className={
        props.light
          ? "grid h-28 place-items-center bg-[#e4e4e7]"
          : "stage checker grid h-28 place-items-center"
      }
    >
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className={`size-full min-h-0 ${props.glow ? "mix-blend-plus-lighter" : ""}`}
        role="img"
        aria-label={props.name}
      >
        <svg
          x={source.x}
          y={source.y}
          width={rect.w}
          height={rect.h}
          viewBox={`${rect.x} ${rect.y} ${rect.w} ${rect.h}`}
          aria-hidden
        >
          <image
            href={url}
            width={props.sheet[0]}
            height={props.sheet[1]}
            className="pixels"
          />
        </svg>
      </svg>
    </div>
  );
}

/** Effekseer 파일. 사본을 열어 고치고, 저장한 것을 새 결과로 가져온다. */
export function EditPanel(props: {
  revision: Revision;
  onSaved: (revisionId: string) => void;
  onSettings: () => void;
}) {
  const { revision } = props;
  const [sure, setSure] = useState(false);
  const { busy, error, run } = useAction();
  const tool = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  }).data?.tools.find((t) => t.kind === "effekseer");
  const edit = useQuery({
    queryKey: ["edit", revision.asset_id],
    queryFn: () => ipc.editState(revision.asset_id),
    refetchInterval: 2000,
  });
  const now = edit.data;
  const open = (label: string, go: boolean) => (
    <button
      type="button"
      className={go ? "btn btn-go btn-big" : "btn"}
      disabled={busy || !tool || Boolean(tool.problem)}
      onClick={() => run(() => ipc.editStart(revision.id))}
    >
      {label}
    </button>
  );
  const end = (discard: boolean) =>
    run(() => ipc.editEnd(revision.asset_id, discard));
  return (
    <Dock
      title={
        now?.changed
          ? "저장한 내용이 있습니다. 가져올까요?"
          : now
            ? "Effekseer에서 고치는 중입니다"
            : "Effekseer로 고칠까요?"
      }
      about={
        now?.changed
          ? "새 결과로 가져옵니다. 원본은 그대로 남습니다."
          : now
            ? "Effekseer에서 저장(Ctrl+S)하면 여기서 알아봅니다."
            : "사본을 열어 드립니다. 원본은 바뀌지 않습니다."
      }
      actions={
        now ? (
          <>
            <button
              type="button"
              className="btn btn-go btn-big"
              disabled={busy || !now.changed}
              onClick={() =>
                run(async () =>
                  props.onSaved(await ipc.editTake(revision.asset_id)),
                )
              }
            >
              {busy ? "가져오는 중" : "저장한 것 가져오기"}
            </button>
            {open("다시 열기", false)}
            <button
              type="button"
              className="btn"
              disabled={busy}
              onClick={() => (now.changed ? setSure(true) : end(false))}
            >
              고치기 끝내기
            </button>
          </>
        ) : edit.error ? (
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => end(false)}
          >
            고치기 끝내기
          </button>
        ) : (
          open("Effekseer로 열기", true)
        )
      }
    >
      <ErrorBox error={error ?? edit.error} />
      {tool?.problem && (
        <div className="flex items-center justify-between gap-3">
          <p className="text-warn">
            Effekseer가 어디에 있는지 설정에서 골라 주세요. 무료 프로그램이고
            effekseer.github.io에서 받을 수 있습니다.
          </p>
          <button
            type="button"
            className="btn shrink-0"
            onClick={props.onSettings}
          >
            설정 열기
          </button>
        </div>
      )}
      {now && now.missing.length > 0 && (
        <p className="text-warn">
          함께 보관하지 못하는 파일이 있습니다: {now.missing.join(", ")}. 아래
          폴더에 복사해 넣고 Effekseer에서 다시 고른 뒤 저장하세요.
        </p>
      )}
      {now && (
        <p className="select-text break-all text-soft">
          고치는 폴더: {now.folder}
        </p>
      )}
      {sure && (
        <Dialog title="가져오지 않고 끝낼까요?" onClose={() => setSure(false)}>
          <div className="space-y-4">
            <p>
              Effekseer에서 저장했지만 가져오지 않은 내용이 사라집니다. 이미
              가져온 결과와 원본은 그대로 남습니다.
            </p>
            <button
              type="button"
              className="btn"
              onClick={() => {
                setSure(false);
                end(true);
              }}
            >
              버리고 끝내기
            </button>
          </div>
        </Dialog>
      )}
    </Dock>
  );
}
