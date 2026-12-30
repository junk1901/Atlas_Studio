import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Route } from "./app";
import type { Job } from "./bindings/Job";
import type { JobItem } from "./bindings/JobItem";
import { useAction, useItems, useJobs, useProgress } from "./data";
import { ipc, previewUrl } from "./ipc";
import {
  hints,
  ITEM_STATE,
  isActive,
  jobProgress,
  jobStatus,
  jobTitle,
  retryLabel,
  timeAgo,
} from "./logic";
import { ErrorBox, Progress } from "./ui";

export function Jobs(props: {
  jobId: string | null;
  go: (r: Route) => void;
  open: (assetId: string) => void;
  notify: (text: string) => void;
}) {
  const jobs = useJobs();
  const [picked, pick] = useState(props.jobId);
  const { busy, error, run } = useAction();
  const list = jobs.data ?? [];
  const shown =
    list.find((j) => j.id === picked) ??
    list.find((j) => j.state === "awaiting_review") ??
    list.find((j) => retryLabel(j)) ??
    list[0];
  return (
    <div className="space-y-4">
      <h1>작업</h1>
      <ErrorBox error={error ?? jobs.error} />
      {shown?.state === "awaiting_review" && (
        <Waiting
          key={`waiting ${shown.id}`}
          job={shown}
          open={props.open}
          // 정한 뒤에도 이 작업을 계속 보여 준다.
          onDecide={(goes) => {
            pick(shown.id);
            if (goes)
              props.notify("이어서 합니다. 끝나면 결과는 확인하기에 모입니다.");
          }}
        />
      )}
      {list.length === 0 ? (
        <p>
          아직 실행한 작업이 없습니다.{" "}
          <button
            type="button"
            className="link"
            onClick={() => props.go({ at: "import" })}
          >
            파일 가져오기
          </button>
        </p>
      ) : (
        <div className="panel max-h-80 overflow-y-auto p-0">
          <table className="table">
            <thead className="sticky top-0 bg-panel">
              <tr>
                <th>작업</th>
                <th>상태</th>
                <th className="w-48">진행</th>
                <th>시작</th>
                <th aria-label="할 수 있는 일" />
              </tr>
            </thead>
            <tbody>
              {list.map((job) => (
                <JobLine
                  key={job.id}
                  job={job}
                  on={job.id === shown?.id}
                  busy={busy}
                  pick={() => pick(job.id)}
                  run={run}
                />
              ))}
            </tbody>
          </table>
        </div>
      )}
      {shown && <Items key={shown.id} job={shown} open={props.open} />}
    </div>
  );
}

function JobLine(props: {
  job: Job;
  on: boolean;
  busy: boolean;
  pick: () => void;
  run: (action: () => Promise<unknown>) => void;
}) {
  const { job } = props;
  const progress = useProgress();
  const active = isActive(job.state);
  const { done, total } = jobProgress(job, progress);
  const retry = retryLabel(job);
  return (
    <tr className={props.on ? "bg-raised" : ""}>
      <td>
        <button
          type="button"
          className="font-medium underline underline-offset-2"
          aria-pressed={props.on}
          onClick={props.pick}
        >
          {jobTitle(job)}
        </button>
      </td>
      <td>{jobStatus(job)}</td>
      <td>
        {done} / {total}
        {active && <Progress done={done} total={total} label={jobTitle(job)} />}
        {active && progress?.job_id === job.id && progress.step && (
          <p>{progress.step}</p>
        )}
      </td>
      <td>{timeAgo(job.created_at)}</td>
      <td className="text-right">
        {active && (
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={() => props.run(() => ipc.jobCancel(job.id))}
          >
            취소
          </button>
        )}
        {retry && (
          <button
            type="button"
            className="btn"
            disabled={props.busy}
            onClick={() => props.run(() => ipc.jobRetry(job.id))}
          >
            {retry}
          </button>
        )}
      </td>
    </tr>
  );
}

/** 한 번에 보여 주는 그림. 앱이 미리보기를 몇 장만 기억하므로 나눠 보여 준다. */
const PAGE = 24;

/** 멈춘 곳까지 한 것을 보고, 마음에 안 드는 것을 빼고 이어서 한다. */
function Waiting(props: {
  job: Job;
  open: (asset: string) => void;
  /** 하나라도 이어서 하면 `goes`다. */
  onDecide: (goes: boolean) => void;
}) {
  const { job } = props;
  const items = useItems(job.id);
  const list = (items.data ?? []).filter((i) => i.state === "awaiting_review");
  const [out, setOut] = useState<string[]>([]);
  const [count, setCount] = useState(PAGE);
  const { busy, error, run } = useAction();
  const decide = (rejected: string[]) => {
    run(async () => {
      await ipc.jobDecide(job.id, rejected);
      props.onDecide(rejected.length < list.length);
    });
  };
  if (!list.length) return null;
  const many = list.length > 1;
  return (
    <section className="panel space-y-3" aria-label="보고 정하기">
      <div className="flex flex-wrap items-center gap-2">
        <div className="mr-auto">
          <h2>여기까지 했습니다. 이어서 할까요?</h2>
          <p className="text-soft">
            {many
              ? "마음에 안 드는 것을 누르면 빠집니다. 나머지만 이어서 합니다."
              : "앱을 껐다 켜도 정할 때까지 기다립니다."}
          </p>
        </div>
        <button
          type="button"
          className="btn"
          disabled={busy}
          onClick={() => decide(list.map((i) => i.key))}
        >
          그만두기
        </button>
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || out.length === list.length}
          onClick={() => decide(out)}
        >
          {out.length ? `${out.length}개 빼고 계속` : "이대로 계속"}
        </button>
      </div>
      <ErrorBox error={error ?? items.error} />
      <ul className={many ? "grid grid-cols-6 gap-3" : "max-w-sm"}>
        {list.slice(0, count).map((item) => (
          <li key={item.key}>
            <WaitingItem
              jobId={job.id}
              item={item}
              open={props.open}
              out={out.includes(item.key)}
              toggle={
                many
                  ? () =>
                      setOut(
                        out.includes(item.key)
                          ? out.filter((k) => k !== item.key)
                          : [...out, item.key],
                      )
                  : null
              }
            />
          </li>
        ))}
      </ul>
      {list.length > count && (
        <button
          type="button"
          className="link"
          onClick={() => setCount(count + PAGE)}
        >
          {list.length - count}개 더 보기
        </button>
      )}
    </section>
  );
}

function WaitingItem(props: {
  jobId: string;
  item: JobItem;
  open: (asset: string) => void;
  out: boolean;
  /** 하나뿐이면 뺄 것을 고르지 않는다. */
  toggle: (() => void) | null;
}) {
  const { item, out, toggle } = props;
  const picture = useQuery({
    queryKey: ["waiting", props.jobId, item.key],
    queryFn: () => ipc.jobPicture(props.jobId, item.key),
    // 앱이 오래된 미리보기를 버리므로 여기에도 남겨 두지 않는다.
    gcTime: 0,
  });
  const asset = item.output?.kind === "revision" ? item.output.asset_id : null;
  if (picture.error) return <ErrorBox error={picture.error} />;
  // 모델은 돌려 보아야 하므로 에셋 화면에서 본다.
  if (picture.data === null)
    return (
      <button
        type="button"
        className="btn"
        onClick={() => asset && props.open(asset)}
      >
        만든 모델 보기
      </button>
    );
  const body = (
    <>
      <span
        className={`checker flex aspect-square w-full overflow-hidden ${out ? "opacity-30" : ""}`}
      >
        {picture.data && (
          <img
            src={previewUrl(picture.data.id)}
            alt=""
            draggable={false}
            className={`size-full object-contain ${picture.data.width <= 256 ? "pixels" : ""}`}
          />
        )}
      </span>
      <span className="block truncate px-2.5 py-1.5">
        {out ? `뺌: ${item.label}` : item.label}
      </span>
    </>
  );
  return toggle ? (
    <button
      type="button"
      className="tile block w-full overflow-hidden text-left"
      aria-pressed={!out}
      onClick={toggle}
    >
      {body}
    </button>
  ) : (
    <div className="tile overflow-hidden">{body}</div>
  );
}

const SHOWN = 200;

function Items({ job, open }: { job: Job; open: (asset: string) => void }) {
  const items = useItems(job.id);
  const [all, setAll] = useState(false);
  const list = items.data ?? [];
  const done = list.filter((i) => i.state === "succeeded");
  const rest = list.filter((i) => i.state !== "succeeded");
  // 손대야 할 항목을 먼저 보여 준다.
  const shown = (all || rest.length === 0 ? [...rest, ...done] : rest).slice(
    0,
    SHOWN,
  );
  return (
    <section className="panel space-y-3">
      <h2>{jobTitle(job)}의 항목</h2>
      <ErrorBox error={items.error} />
      <table className="table">
        <thead>
          <tr>
            <th>항목</th>
            <th>상태</th>
            <th>이유와 할 일</th>
          </tr>
        </thead>
        <tbody>
          {shown.map((item) => (
            <tr key={item.key}>
              <td>{item.label}</td>
              <td className="whitespace-nowrap">
                {ITEM_STATE[item.state]}
                {item.state === "failed" && `, 시도 ${item.attempts}회`}
              </td>
              <td>
                <ItemNote item={item} open={open} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {list.length > SHOWN && (
        <p className="text-soft">
          {list.length}개 가운데 {shown.length}개를 보여 줍니다.
        </p>
      )}
      {rest.length > 0 && done.length > 0 && (
        <button type="button" className="link" onClick={() => setAll(!all)}>
          {all ? "성공한 항목 숨기기" : `성공한 ${done.length}개 보기`}
        </button>
      )}
    </section>
  );
}

function ItemNote(props: { item: JobItem; open: (asset: string) => void }) {
  const { item, open } = props;
  if (item.state !== "succeeded" && item.error)
    return `${item.error.message}. ${hints(item.error)}`;
  const made = item.output;
  const id =
    made?.kind === "import" || made?.kind === "revision" ? made.asset_id : null;
  if (!id) return item.reused ? "저장된 결과를 다시 썼습니다." : null;
  return (
    <button type="button" className="link" onClick={() => open(id)}>
      에셋 열기
    </button>
  );
}
