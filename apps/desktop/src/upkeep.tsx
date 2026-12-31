// 라이브러리를 바꾸고, 백업하고, 되살리고, 안 쓰는 파일을 정리한다.
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { Screen } from "./app";
import type { AppError } from "./bindings/AppError";
import type { BackupList } from "./bindings/BackupList";
import type { Cleaned } from "./bindings/Cleaned";
import type { CopyProgress } from "./bindings/CopyProgress";
import type { CopyReport } from "./bindings/CopyReport";
import type { LastBackup } from "./bindings/LastBackup";
import type { Picked } from "./bindings/Picked";
import type { Restored } from "./bindings/Restored";
import { client, refresh, useAction, useLibrary } from "./data";
import { ipc } from "./ipc";
import { dateText, fileSize, named } from "./logic";
import { CheckBox, Dialog, ErrorBox, Progress } from "./ui";

/** 복사하는 중이면 `at`, 끝나면 `made`나 `error`가 있다. 그만두면 모두 없다. */
type Copy<T> = { at?: CopyProgress; made?: T; error?: AppError };

async function copy<T>(
  set: (c: Copy<T>) => void,
  work: (onCopy: (p: CopyProgress) => void) => Promise<T>,
) {
  let done = false;
  set({ at: { done: 0, total: 0 } });
  try {
    // 진행을 알리는 말이 끝났다는 답보다 늦게 올 수 있다.
    const made = await work((at) => done || set({ at }));
    done = true;
    // 새로 읽은 값과 함께 바뀌어야 "백업하지 않았습니다"와 "백업했습니다"가 같이 보이지 않는다.
    await refresh();
    set({ made });
  } catch (e) {
    done = true;
    const error = e as AppError;
    set(error.code === "CANCELLED" ? {} : { error });
  }
}

function Copying({ at }: { at: CopyProgress }) {
  return (
    <div className="space-y-2">
      <p>
        {fileSize(at.done)} / {fileSize(at.total)}
      </p>
      <Progress done={at.done} total={at.total} label="복사한 양" />
      <button type="button" className="btn" onClick={() => ipc.backupCancel()}>
        그만두기
      </button>
    </div>
  );
}

function Damaged({ names, why }: { names: string[]; why: string }) {
  if (!names.length) return null;
  return (
    <p className="text-warn">
      {why} {named(names)}
    </p>
  );
}

export function Upkeep(props: {
  last: LastBackup | null;
  notify: Screen["notify"];
}) {
  const root = useLibrary().data?.root;
  const { busy, error, run } = useAction();
  const [open, setOpen] = useState<"restore" | "clean" | null>(null);
  // 다른 화면에 다녀와도 어디까지 됐는지와 결과를 볼 수 있게 화면 밖에 둔다.
  const key = ["backup", root];
  const { at, made, ...save } =
    useQuery({
      queryKey: key,
      queryFn: () => client.getQueryData<Copy<CopyReport>>(key) ?? {},
    }).data ?? {};
  const setSaving = (c: Copy<CopyReport>) => client.setQueryData(key, c);
  const change = () =>
    run(async () => {
      const folder = await ipc.libraryPick();
      if (folder) await ipc.libraryCreate(folder.token);
    });
  const again = () => copy(setSaving, (p) => ipc.backupSave(null, p));
  const other = () =>
    run(async () => {
      const folder = await ipc.backupPick();
      if (folder)
        // 기다리지 않는다. 진행은 `at`으로 본다.
        copy(setSaving, (p) => ipc.backupSave(folder.token, p));
    });
  return (
    <>
      <section className="panel space-y-3">
        <h2>라이브러리</h2>
        <p>에셋과 작업 기록이 모두 이 폴더에 있습니다.</p>
        <p className="select-text text-soft">{root}</p>
        <ErrorBox error={error} />
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className="btn"
            disabled={busy || Boolean(at)}
            onClick={change}
          >
            다른 라이브러리 열기
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => setOpen("clean")}
          >
            안 쓰는 파일 정리
          </button>
        </div>
      </section>
      <section className="panel space-y-3">
        <h2>백업</h2>
        <p>
          라이브러리를 통째로 다른 곳에 복사합니다. USB나 다른 드라이브에 두면
          이 PC가 고장 나도 되살릴 수 있습니다. 두 번째부터는 새로 생긴 것만
          복사합니다.
        </p>
        {props.last ? (
          <p>
            마지막 백업: {dateText(props.last.at)}
            <span className="block select-text text-soft">
              {props.last.folder}
            </span>
          </p>
        ) : (
          <p className="text-warn">이 라이브러리는 아직 백업하지 않았습니다.</p>
        )}
        {made && (
          <div role="status">
            <p>
              백업했습니다. 전체 {fileSize(made.size)} 가운데 새로 복사한 것은{" "}
              {fileSize(made.copied)}입니다.
            </p>
            <Damaged
              names={made.damaged}
              why="파일이 깨졌거나 없어서 백업하지 못한 에셋이 있습니다. 원본이 있으면 다시 가져와 주세요."
            />
            <Damaged
              names={made.editing}
              why="다른 프로그램으로 고치는 중인 에셋이 있습니다. 고친 내용은 앱으로 가져온 뒤에 백업됩니다."
            />
          </div>
        )}
        <ErrorBox error={save.error} />
        {at ? (
          <Copying at={at} />
        ) : (
          <div className="flex flex-wrap gap-2">
            {props.last && (
              <button type="button" className="btn btn-go" onClick={again}>
                지금 백업하기
              </button>
            )}
            <button
              type="button"
              className={props.last ? "btn" : "btn btn-go"}
              disabled={busy}
              onClick={other}
            >
              {props.last ? "다른 곳에 백업하기" : "백업할 폴더 고르기"}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => setOpen("restore")}
            >
              백업에서 되살리기
            </button>
          </div>
        )}
        <p className="text-soft">
          그림 생성 서비스의 키와 이 화면의 설정은 들어가지 않습니다.
        </p>
      </section>
      {open === "restore" && <Restore onClose={() => setOpen(null)} />}
      {open === "clean" && (
        <Clean onClose={() => setOpen(null)} notify={props.notify} />
      )}
    </>
  );
}

/** 백업한 때를 골라 새 폴더에 되살린다. 라이브러리가 열려 있지 않아도 쓴다. */
export function Restore({ onClose }: { onClose: () => void }) {
  const { busy, error, run } = useAction();
  const [from, setFrom] = useState<(BackupList & { token: string }) | null>(
    null,
  );
  const [id, setId] = useState("");
  const [to, setTo] = useState<Picked | null>(null);
  const [state, setState] = useState<Copy<Restored>>({});
  const { at, made } = state;
  const copying = Boolean(at);
  // 창을 닫으면 만들던 것을 남기지 않고 멈춘다.
  useEffect(() => {
    if (!copying) return;
    return () => {
      ipc.backupCancel();
    };
  }, [copying]);
  const pick = () =>
    run(async () => {
      const folder = await ipc.backupPick();
      if (!folder) return;
      const list = await ipc.backupList(folder.token);
      setFrom({ ...list, token: folder.token });
      setId(list.points[0]?.id ?? "");
    });
  const place = () => run(async () => setTo(await ipc.libraryPick()));
  const start = () =>
    from &&
    copy(setState, (p) =>
      ipc.backupRestore({ token: from.token, id, to: to?.token ?? null }, p),
    );
  const body = () => {
    if (at) return <Copying at={at} />;
    if (made)
      return (
        <>
          <p>
            되살렸습니다. 파일 {made.report.files.toLocaleString()}개,{" "}
            {fileSize(made.report.size)}입니다.
          </p>
          <p className="select-text text-soft">{made.library.names[0]}</p>
          <Damaged
            names={made.report.damaged}
            why="백업에 있는 파일이 깨졌거나 없어서 되살리지 못한 에셋이 있습니다."
          />
          <button
            type="button"
            className="btn btn-go"
            disabled={busy}
            onClick={() => run(() => ipc.libraryOpen(made.library.token))}
          >
            되살린 라이브러리 열기
          </button>
        </>
      );
    if (!from)
      return (
        <>
          <p>
            백업할 때 고른 폴더를 골라 주세요. 지금 쓰는 라이브러리는 그대로
            두고, 새 폴더에 되살립니다.
          </p>
          <button
            type="button"
            className="btn btn-go"
            disabled={busy}
            onClick={pick}
          >
            백업 폴더 고르기
          </button>
        </>
      );
    return (
      <>
        <fieldset className="space-y-2">
          <legend className="mb-1">언제로 되살릴까요?</legend>
          <div className="max-h-60 space-y-2 overflow-y-auto">
            {from.points.map((p) => (
              <label key={p.id} className="flex items-start gap-2">
                <input
                  type="radio"
                  name="point"
                  className="mt-0.5 size-4 shrink-0 accent-key"
                  checked={p.id === id}
                  onChange={() => setId(p.id)}
                />
                <span>
                  {dateText(p.at)}
                  <span className="block text-soft">
                    에셋 {p.assets.toLocaleString()}개, {fileSize(p.size)}.
                    프로젝트 {named(p.projects)}
                  </span>
                </span>
              </label>
            ))}
          </div>
        </fieldset>
        <div className="flex items-end justify-between gap-3">
          <p>
            되살릴 곳
            <span className="block select-text break-all text-soft">
              {to?.names[0] ?? from.to}
            </span>
          </p>
          <button
            type="button"
            className="btn shrink-0"
            disabled={busy}
            onClick={place}
          >
            다른 빈 폴더 고르기
          </button>
        </div>
        <button
          type="button"
          className="btn btn-go"
          disabled={busy}
          onClick={start}
        >
          되살리기
        </button>
      </>
    );
  };
  return (
    <Dialog title="백업에서 되살리기" onClose={onClose}>
      <div className="space-y-4">
        {body()}
        <ErrorBox error={error ?? state.error} />
      </div>
    </Dialog>
  );
}

function Clean(props: { onClose: () => void; notify: Screen["notify"] }) {
  const { data, error } = useQuery({
    queryKey: ["cleanup"],
    queryFn: ipc.cleanupPlan,
    // 닫았다 열면 다시 찾는다.
    gcTime: 0,
  });
  const [deleted, setDeleted] = useState(false);
  const [left, setLeft] = useState<Cleaned | null>(null);
  const action = useAction();
  const files = data
    ? data.spare.files + (deleted ? data.deleted.files : 0)
    : 0;
  const size = data ? data.spare.size + (deleted ? data.deleted.size : 0) : 0;
  const sum = `파일 ${files.toLocaleString()}개(${fileSize(size)})`;
  const clean = () =>
    action.run(async () => {
      const done = await ipc.cleanupRun(data?.token ?? "", deleted);
      if (done.folder) return setLeft(done);
      props.notify(
        `${sum}를 휴지통으로 보냈습니다. 휴지통을 비우면 드라이브에 자리가 생깁니다`,
      );
      props.onClose();
    });
  const body = () => {
    if (left)
      return (
        <>
          <p>
            이 드라이브의 휴지통에 넣을 수 없어서, 정리한 파일{" "}
            {left.pile.files.toLocaleString()}개를 한 폴더에 모아 두었습니다.
            필요 없으면 이 폴더를 직접 지워 주세요.
          </p>
          <p className="select-text break-all text-soft">{left.folder}</p>
        </>
      );
    if (!data) return error ? null : <p>찾는 중입니다.</p>;
    if (!data.spare.files && !data.deleted.files)
      return <p>정리할 것이 없습니다. 모든 파일을 쓰고 있습니다.</p>;
    return (
      <>
        <p>
          {data.spare.files
            ? `쓰다 남은 중간 파일이 ${data.spare.files.toLocaleString()}개(${fileSize(data.spare.size)}) 있습니다. 정리해도 에셋은 그대로이고, 필요하면 앱이 다시 만듭니다.`
            : "쓰다 남은 중간 파일은 없습니다."}
        </p>
        {data.deleted.files > 0 && (
          <CheckBox checked={deleted} onChange={setDeleted}>
            지운 에셋과 지운 결과의 파일도 정리하기:{" "}
            {data.deleted.files.toLocaleString()}개(
            {fileSize(data.deleted.size)})
            <span className="block text-warn">
              정리하면 앱에서 되살릴 수 없습니다. {named(data.names)}
            </span>
          </CheckBox>
        )}
        <button
          type="button"
          className="btn btn-go"
          disabled={action.busy || !files}
          onClick={clean}
        >
          {files ? `${sum} 휴지통으로 보내기` : "휴지통으로 보내기"}
        </button>
      </>
    );
  };
  return (
    <Dialog title="안 쓰는 파일 정리" onClose={props.onClose}>
      <div className="space-y-4">
        {body()}
        <ErrorBox error={action.error ?? error} />
      </div>
    </Dialog>
  );
}
