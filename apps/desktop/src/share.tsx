// 다른 프로젝트에서 쓰기로 한 에셋을 골라 이 프로젝트로 가져온다.
import { useState } from "react";
import type { Screen } from "./app";
import type { AssetRow } from "./bindings/AssetRow";
import { NO_FILTER, useAction, useAssetPages, useProjects } from "./data";
import { ipc } from "./ipc";
import { Grid } from "./library";
import { isImage, sharedText } from "./logic";
import { Choice, ErrorBox } from "./ui";

export function ShareScreen({ project, go, notify }: Screen) {
  const projects = useProjects();
  const others = (projects.data ?? []).filter((p) => p.id !== project.id);
  const [chosen, setChosen] = useState<string>();
  const from = others.find((p) => p.id === chosen) ?? others[0];
  const [text, setText] = useState("");
  const [selected, setSelected] = useState<Map<string, AssetRow>>(new Map());
  const filter = {
    ...NO_FILTER,
    project_id: from?.id ?? "",
    approved: true,
    text: text || null,
  };
  const { assets, rows, total } = useAssetPages(filter);
  const { busy, error, run } = useAction();
  const picked = [...selected.values()];
  const differs =
    from?.preset_revision_id &&
    project.preset_revision_id &&
    from.preset_revision_id !== project.preset_revision_id;
  const take = () =>
    run(async () => {
      const made = await ipc.assetShare(
        project.id,
        picked.map((r) => r.id),
      );
      const said = sharedText(made.length, picked.length - made.length);
      setSelected(new Map());
      if (!made.length) return notify(said);
      go({ at: "library", only: { state: "approved" } });
      notify(said, () => ipc.assetDelete(made, true));
    });

  return (
    <div className="flex h-full flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-2">다른 프로젝트에서 가져오기</h1>
        <Choice
          inline
          label="가져올 프로젝트"
          value={from?.id ?? ""}
          options={Object.fromEntries(others.map((p) => [p.id, p.name]))}
          onChange={(id) => {
            setChosen(id);
            setSelected(new Map());
          }}
        />
        <input
          type="search"
          className="field w-56"
          aria-label="이름이나 태그 찾기"
          placeholder="이름이나 태그 찾기"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      </div>
      <p className="text-soft">
        쓰기로 한 에셋만 나옵니다. 가져온 뒤에는 어느 프로젝트에서 고치거나
        지워도 다른 쪽은 바뀌지 않고, 파일을 함께 써서 용량도 늘지 않습니다.
      </p>
      <ErrorBox error={error ?? assets.error} />
      {assets.data && total === 0 ? (
        <p className="py-20 text-center">
          {text
            ? "찾는 에셋이 없습니다."
            : "이 프로젝트에는 쓰기로 한 에셋이 없습니다."}
        </p>
      ) : (
        <Grid
          key={JSON.stringify(filter)}
          rows={rows}
          total={total}
          selected={selected}
          setSelected={setSelected}
          place={{ scroll: 0, focus: 0 }}
          open={(index) => {
            const row = rows[index];
            if (row) setSelected(new Map([[row.id, row]]));
          }}
          more={assets.hasNextPage && !assets.isFetching}
          loadMore={assets.fetchNextPage}
        />
      )}
      <div className="panel flex flex-wrap items-center gap-2 p-3">
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || picked.length === 0}
          onClick={take}
        >
          {picked.length ? `${picked.length}개 가져오기` : "가져오기"}
        </button>
        {picked.length === 0 && (
          <span className="text-soft">가져올 에셋을 누르세요.</span>
        )}
        {differs && picked.some(isImage) && (
          <span className="text-warn">
            두 프로젝트의 그림 규격이 다릅니다. 그림은 원래 크기 그대로 옵니다.
          </span>
        )}
        {picked.length > 0 && (
          <button
            type="button"
            className="link ml-auto"
            onClick={() => setSelected(new Map())}
          >
            선택 해제
          </button>
        )}
      </div>
    </div>
  );
}
