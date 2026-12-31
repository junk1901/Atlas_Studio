// 몸 그림에 머리카락, 옷, 장비를 겹쳐 캐릭터 한 벌을 만든다.
import { useQuery } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, Trash2 } from "lucide-react";
import { useState } from "react";
import type { Screen } from "./app";
import type { AssetRow } from "./bindings/AssetRow";
import type { PartDepth } from "./bindings/PartDepth";
import type { PartLayer } from "./bindings/PartLayer";
import type { SheetLayers } from "./bindings/SheetLayers";
import { Compare } from "./compare";
import { NO_FILTER, useAssetPages, usePicked, useRevisionJob } from "./data";
import { ipc, previewUrl, thumbUrl } from "./ipc";
import { Grid } from "./library";
import { addParts, isImage, PART_SLOT, placePart, tagNames } from "./logic";
import { Player } from "./sheet";
import { Choice, Dock, ErrorBox, TextField } from "./ui";

const DEPTH: Record<PartDepth, string> = {
  auto: "알아서",
  front: "늘 몸 앞에",
  back: "늘 몸 뒤에",
};

export function PartsScreen({
  project,
  go,
  notify,
  start: given,
  assetId,
}: Screen & { start?: SheetLayers; assetId?: string }) {
  const [op, setOp] = useState<SheetLayers>(given ?? { body: "", layers: [] });
  const [name, setName] = useState("");
  const [adding, setAdding] = useState(!given);
  const [part, setPart] = useState("0");
  const shown = useQuery({
    queryKey: ["parts", project.id, project.preset_revision_id, op],
    queryFn: () => ipc.layersPreview(project.id, op),
    enabled: op.body !== "",
    // 고치는 동안 그림이 사라졌다 나오지 않게 한다. 미리 보는 그림은 오래 남지 않아 다시 쓰지 않는다.
    placeholderData: (old) => old,
    gcTime: 0,
  });
  const { working, error, start } = useRevisionJob((_, made) => {
    if (!made) return;
    go({ at: "asset", ids: [made], index: 0, review: false });
    notify(assetId ? "파츠를 바꿨습니다" : "캐릭터를 만들었습니다");
  });

  const { image, sheet, names } = shown.data ?? {};
  // 고친 뒤에 아직 다시 보지 않았으면 앞의 문제를 엉뚱한 파츠에 붙이지 않는다.
  const fresh = shown.data && !shown.isPlaceholderData ? shown.data : null;
  const change = (index: number, to: Partial<PartLayer>) =>
    setOp({
      ...op,
      layers: op.layers.map((l, i) => (i === index ? { ...l, ...to } : l)),
    });
  const move = (index: number, by: 1 | -1) => {
    const layer = op.layers[index];
    if (!layer) return;
    const rest = op.layers.toSpliced(index, 1);
    setOp({ ...op, layers: rest.toSpliced(index + by, 0, layer) });
  };
  const count = op.layers.length;
  const ready =
    fresh?.problems.length === 0 && count > 0 && (assetId || name.trim());

  if (adding)
    return (
      <Picker
        projectId={project.id}
        first={op.body === ""}
        onClose={op.body ? () => setAdding(false) : undefined}
        onAdd={(rows) => {
          setOp(addParts(op, rows));
          setAdding(false);
        }}
      />
    );
  return (
    <div className="work">
      <h1 className="sr-only">캐릭터 파츠</h1>
      <div className="view stage">
        <ErrorBox error={shown.error} />
        {image && sheet ? (
          <Player
            url={previewUrl(image.id)}
            meta={sheet}
            part={sheet.tags[Number(part)] ? part : "all"}
            onPart={setPart}
          >
            {null}
          </Player>
        ) : (
          image && (
            <Compare
              left={null}
              right={{
                url: previewUrl(image.id),
                label: `미리보기(저장 안 됨) ${image.width} × ${image.height}`,
                width: image.width,
                height: image.height,
                converted: true,
              }}
              diff={undefined}
              anchor={null}
              dot={1}
              spot={null}
            >
              {null}
            </Compare>
          )
        )}
      </div>
      <aside className="side" aria-label="겹친 파츠">
        <section className="panel space-y-3">
          <div className="flex items-center justify-between">
            <h2>겹친 파츠 {count}개</h2>
            <button
              type="button"
              className="btn"
              onClick={() => setAdding(true)}
            >
              파츠 더하기
            </button>
          </div>
          <p className="text-soft">
            위에 있는 것이 앞에 보입니다. 등에 멘 것과 손에 든 것은 보는 방향에
            따라 몸 뒤로도 갑니다.
          </p>
        </section>
        {op.layers
          .map((layer, i) => {
            const title = names?.[layer.item] ?? "";
            const problem = fresh?.problems.find((p) => p.layer === i);
            return (
              <section
                // 같은 그림을 두 번 겹칠 수도 있다.
                key={`${layer.item}${op.layers.slice(0, i).filter((l) => l.item === layer.item).length}`}
                className="panel space-y-2"
                aria-label={title}
              >
                <div className="flex items-center gap-2">
                  <Small id={layer.item} />
                  <strong className="min-w-0 flex-1 truncate" title={title}>
                    {title}
                  </strong>
                  <button
                    type="button"
                    className="btn btn-bare px-2"
                    aria-label={`${title} 앞으로`}
                    disabled={i === count - 1}
                    onClick={() => move(i, 1)}
                  >
                    <ArrowUp size={16} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className="btn btn-bare px-2"
                    aria-label={`${title} 뒤로`}
                    disabled={i === 0}
                    onClick={() => move(i, -1)}
                  >
                    <ArrowDown size={16} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className="btn btn-bare px-2"
                    aria-label={`${title} 빼기`}
                    onClick={() =>
                      setOp({ ...op, layers: op.layers.toSpliced(i, 1) })
                    }
                  >
                    <Trash2 size={16} aria-hidden />
                  </button>
                </div>
                {problem && (
                  <div role="alert" className="text-bad">
                    <p>{problem.message}</p>
                    {problem.missing.length > 0 && (
                      <p>빠진 것: {tagNames(problem.missing).join(", ")}</p>
                    )}
                  </div>
                )}
                <Choice
                  label="무엇인가요"
                  value={layer.slot}
                  options={PART_SLOT}
                  onChange={(slot) =>
                    setOp({ ...op, layers: placePart(op.layers, i, slot) })
                  }
                />
                <details>
                  <summary className="text-soft">자리와 앞뒤</summary>
                  <div className="mt-2 grid grid-cols-2 gap-2">
                    <TextField
                      label="오른쪽으로"
                      type="number"
                      value={String(layer.x)}
                      onChange={(s) => change(i, { x: whole(s) })}
                    />
                    <TextField
                      label="아래로"
                      type="number"
                      value={String(layer.y)}
                      onChange={(s) => change(i, { y: whole(s) })}
                    />
                    <Choice
                      label="몸의 앞뒤"
                      value={layer.depth}
                      options={DEPTH}
                      onChange={(depth) => change(i, { depth })}
                    />
                    <button
                      type="button"
                      className="btn self-end"
                      onClick={() =>
                        setOp({
                          body: layer.item,
                          layers: placePart(
                            op.layers.with(i, {
                              item: op.body,
                              slot: "clothes",
                              depth: "auto",
                              x: 0,
                              y: 0,
                            }),
                            i,
                            "clothes",
                          ),
                        })
                      }
                    >
                      몸으로 쓰기
                    </button>
                  </div>
                </details>
              </section>
            );
          })
          .reverse()}
        <section className="panel flex items-center gap-2" aria-label="몸">
          <Small id={op.body} />
          <strong className="min-w-0 flex-1 truncate">
            {names?.[op.body] ?? ""}
          </strong>
          <span className="text-soft">몸</span>
        </section>
      </aside>
      <Dock
        title={assetId ? "파츠 바꾸기" : "캐릭터 파츠 겹치기"}
        about={
          assetId
            ? "앞서 만든 것은 그대로 두고 새 결과를 만듭니다."
            : "겹친 그림을 새 에셋으로 만듭니다."
        }
        actions={
          <button
            type="button"
            className="btn btn-go btn-big"
            disabled={working || !ready}
            onClick={() =>
              start(() => ipc.layersMake(project.id, name, assetId ?? null, op))
            }
          >
            {working ? "만들고 있습니다" : "이대로 만들기"}
          </button>
        }
      >
        <ErrorBox error={error} />
        {!assetId && (
          <TextField
            label="캐릭터 이름"
            value={name}
            placeholder="예: 붉은 기사"
            onChange={setName}
          />
        )}
        {fresh && fresh.problems.length > 0 && (
          <p className="text-bad">
            맞지 않는 파츠 {fresh.problems.length}개는 빼고 보여 줍니다.
            고치거나 빼면 만들 수 있습니다.
          </p>
        )}
        {fresh?.image.findings.map((f) => (
          <p key={f.message} className="text-warn">
            {f.message}
          </p>
        ))}
        {fresh?.image.findings.some((f) => f.rule_id !== "parts.cut") && (
          <p className="text-soft">
            규격에 맞지 않는 것은 만든 뒤 “고치기”에서 맞출 수 있습니다.
          </p>
        )}
        {count === 0 && <p>몸에 겹칠 파츠를 더하세요.</p>}
      </Dock>
    </div>
  );
}

const whole = (s: string) => Math.trunc(Number(s)) || 0;

const Small = ({ id }: { id: string }) => (
  <img
    src={thumbUrl(id, 128)}
    alt=""
    className="checker pixels size-11 shrink-0 rounded object-contain"
  />
);

/** 겹칠 그림을 프로젝트의 에셋에서 고른다. */
function Picker(props: {
  projectId: string;
  /** 아직 몸도 없다. */
  first: boolean;
  onAdd: (rows: AssetRow[]) => void;
  onClose?: () => void;
}) {
  const [text, setText] = useState("");
  const [selected, setSelected] = useState<Map<string, AssetRow>>(new Map());
  const filter = {
    ...NO_FILTER,
    project_id: props.projectId,
    text: text || null,
  };
  const { assets, rows, total } = useAssetPages(filter);
  const images = usePicked(selected, rows).filter(isImage);
  const enough = images.length >= (props.first ? 2 : 1);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 px-7 py-5">
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-2">
          {props.first ? "몸과 파츠 고르기" : "더할 파츠 고르기"}
        </h1>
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
        머리카락, 옷, 장비를 따로 그린 그림을 몸에 겹쳐 캐릭터 한 벌을 만듭니다.
        한 장의 크기가 몸과 같아야 하고, 시트면 몸과 같은 방향이 모두 있어야
        합니다.
      </p>
      <ErrorBox error={assets.error} />
      {assets.data && total === 0 ? (
        <p className="py-20 text-center">
          {text ? "찾는 에셋이 없습니다." : "아직 에셋이 없습니다."}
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
          disabled={!enough}
          onClick={() => props.onAdd(images)}
        >
          {images.length ? `${images.length}개 겹치기` : "겹치기"}
        </button>
        {props.onClose && (
          <button type="button" className="btn" onClick={props.onClose}>
            그만두기
          </button>
        )}
        {!enough && (
          <span className="text-soft">
            {props.first
              ? "몸 하나와 파츠를 하나 넘게 누르세요."
              : "더할 그림을 누르세요."}
          </span>
        )}
        {images.length < selected.size && (
          <span className="text-warn">그림만 겹칠 수 있습니다.</span>
        )}
      </div>
    </div>
  );
}
