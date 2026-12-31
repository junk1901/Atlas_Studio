import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { Screen } from "./app";
import type { ExportEngine } from "./bindings/ExportEngine";
import type { ExportUsage } from "./bindings/ExportUsage";
import type { MapEditor } from "./bindings/MapEditor";
import type { Picked } from "./bindings/Picked";
import type { Rights } from "./bindings/Rights";
import { client, NO_FILTER, useAction, useAssets, useItems } from "./data";
import { ipc } from "./ipc";
import { errorAt, isFont, missingText } from "./logic";
import { SourceDialog } from "./source";
import { CheckBox, Choice, ErrorBox } from "./ui";

const USAGE: Record<ExportUsage, string> = {
  commercial: "상업용",
  non_commercial: "비상업용",
};

const ENGINE: Record<ExportEngine, string> = {
  godot: "Godot",
  unity: "Unity",
  unreal: "Unreal",
  generic: "그 밖",
};
/** 그림을 내보낼 때의 안내. */
const PICTURE_ABOUT: Record<ExportEngine, string> = {
  godot:
    "캐릭터와 움직이는 그림에는 장면 파일(.tscn)을 함께 둡니다. 폴더째 Godot 게임 폴더에 넣고 장면 파일을 끌어다 놓으면 바로 쓸 수 있습니다.",
  unity:
    "그림마다 Unity 설정을, 움직이는 그림에는 프리팹을 함께 둡니다. 폴더째 Unity의 Assets 폴더에 넣고 프리팹이나 PNG를 장면에 끌어다 놓으면 바로 쓸 수 있습니다.",
  unreal: "그림은 PNG로 나갑니다. 동작은 Unreal에서 직접 나눠야 합니다.",
  generic: "그림은 PNG로, 움직이는 그림의 정보는 JSON으로 나갑니다.",
};
/** 버튼, 창, 아이콘을 내보낼 때의 안내. */
const UI_ABOUT: Record<ExportEngine, string> = {
  godot:
    "늘어나는 부분을 정한 화면용 그림에는 장면 파일(.tscn)과 스타일 파일(.tres)을 함께 둡니다. 장면 파일은 끌어다 놓고 크기를 바꾸면 되고, 스타일 파일은 Button이나 Panel의 Theme Overrides > Styles에 넣습니다. 흐리게 보이면 CanvasItem > Texture > Filter를 Nearest로 바꾸세요.",
  unity:
    "화면용 그림에는 늘어나는 부분까지 적은 Unity 설정을 함께 둡니다. Image의 Source Image에 넣고 Image Type을 Sliced로 고르세요.",
  unreal:
    "화면용 그림은 PNG로 나갑니다. 늘어나는 부분은 함께 나오는 목록 파일에 적혀 있습니다.",
  generic:
    "화면용 그림은 PNG로 나갑니다. 늘어나는 부분은 함께 나오는 목록 파일에 적혀 있습니다.",
};
/** 폰트를 내보낼 때의 안내. */
const FONT_ABOUT: Record<ExportEngine, string> = {
  godot:
    "폰트는 원본 그대로 나갑니다. Label이나 Button의 Theme Overrides > Fonts에 끌어다 놓으세요.",
  unity:
    "폰트는 원본 그대로 나갑니다. Unity에서 폰트를 오른쪽 클릭해 TextMeshPro의 Font Asset을 만들어 쓰세요.",
  unreal: "폰트는 원본 그대로 나갑니다.",
  generic: "폰트는 원본 그대로 나갑니다.",
};
const SCALES = {
  "1": "원래 크기만",
  "2": "2배까지",
  "3": "3배까지",
  "4": "4배까지",
};
type Scale = keyof typeof SCALES;
/** 반복하게 만든 소리를 엔진에서 쓰는 방법. */
const LOOPS: Record<ExportEngine, string> = {
  generic: "반복하는 소리는 게임 엔진에서도 반복을 켜 주세요.",
  godot: "반복하는 소리는 Godot에서 저절로 반복하게 설정 파일도 함께 둡니다.",
  unreal: "반복하는 소리는 Unreal의 Sound Wave에서 Looping을 켜 주세요.",
  unity: "반복하는 소리는 Unity의 Audio Source에서 Loop를 켜 주세요.",
};

/** 타일셋을 내보낼 때의 안내. */
const TILE_ABOUT: Record<ExportEngine, string> = {
  godot:
    "타일에는 바로 칠할 수 있는 장면 파일(.tscn)을 함께 둡니다. 장면에 끌어다 놓고 화면 아래의 타일맵 칸에서 타일을 골라 칠하세요.",
  unity:
    "타일 그림은 폴더째 Assets에 넣고 Tile Palette 창에 끌어다 놓으면 바로 칠할 수 있습니다. 캐릭터가 타일보다 너무 작으면 캐릭터 그림의 Pixels Per Unit을 타일 너비와 같게 바꾸세요.",
  unreal: "타일 그림은 PNG로 나갑니다. Unreal에서 직접 나눠야 합니다.",
  generic: "타일 그림은 PNG로, 타일의 자리는 JSON으로 나갑니다.",
};
const MAPS: Record<MapEditor, string> = {
  engine: "게임 엔진 안에서 (쉬움)",
  tiled: "Tiled",
  ldtk: "LDtk",
};
const MAPS_ABOUT: Record<MapEditor, string> = {
  engine: "따로 깔 것이 없습니다.",
  tiled:
    "Tiled에서 여는 타일셋 파일(.tsx)도 함께 둡니다. 다 그린 맵을 게임에 넣으려면 엔진에 Tiled용 추가 기능을 깔아야 합니다.",
  ldtk: "LDtk에서 여는 프로젝트 파일(.ldtk)도 함께 둡니다. 다 그린 맵을 게임에 넣으려면 엔진에 LDtk용 추가 기능을 깔아야 합니다.",
};
/** 모델을 내보낼 때의 안내. */
const MODEL_ABOUT: Record<ExportEngine, string> = {
  godot: "모델은 GLB 파일을 그대로 끌어다 넣으면 됩니다.",
  generic:
    "모델은 텍스처가 GLB 파일 안에 들어 있어 그대로 끌어다 넣으면 됩니다.",
  unity:
    "Unity가 읽는 방식으로 나눈 텍스처를 모델 옆에 함께 둡니다. Unity에서 GLB를 열려면 glTFast 패키지를 먼저 설치하세요.",
  unreal:
    "Unreal이 읽는 방식으로 나눈 텍스처를 모델 옆에 함께 둡니다. 모델은 GLB를 그대로 가져오면 됩니다.",
};

export function ExportScreen(
  props: Screen & {
    revisionIds: string[];
    folder: Picked | null;
    setFolder: (folder: Picked) => void;
  },
) {
  const { project, go, notify, folder, setFolder } = props;
  const approved = useAssets({
    ...NO_FILTER,
    project_id: project.id,
    state: "approved",
  });
  const memory = `usage:${project.id}`;
  const [usage, setUsage] = useState<ExportUsage>(
    localStorage.getItem(memory) === "non_commercial"
      ? "non_commercial"
      : "commercial",
  );
  const changeUsage = (next: ExportUsage) => {
    localStorage.setItem(memory, next);
    setUsage(next);
    setJobId(null);
  };
  const engineMemory = `engine:${project.id}`;
  const [engine, setEngine] = useState<ExportEngine>(() => {
    const kept = localStorage.getItem(engineMemory);
    return kept !== null && kept in ENGINE ? (kept as ExportEngine) : "godot";
  });
  const mapsMemory = `maps:${project.id}`;
  const [maps, setMaps] = useState<MapEditor>(() => {
    const kept = localStorage.getItem(mapsMemory);
    return kept !== null && kept in MAPS ? (kept as MapEditor) : "engine";
  });
  const scaleMemory = `uiscale:${project.id}`;
  const [scale, setScale] = useState<Scale>(() => {
    const kept = localStorage.getItem(scaleMemory);
    return kept !== null && kept in SCALES ? (kept as Scale) : "1";
  });
  const choice = { usage, engine, maps, ui_scale: Number(scale) };
  /** 출처를 고칠 에셋. */
  const [fixing, setFixing] = useState<string[] | null>(null);
  const [off, setOff] = useState<Set<string>>(new Set());
  const [names, setNames] = useState<Record<string, string>>({});
  // 확인한 목록의 해시. 목록이 달라지면 저절로 풀린다.
  const [agreed, setAgreed] = useState("");
  const [jobId, setJobId] = useState<string | null>(null);
  const usesMaps = engine === "unity" || engine === "unreal";
  const { busy, error, run } = useAction();

  const planOf = (items: { revision_id: string; path: string | null }[]) => ({
    queryKey: ["export", project.id, folder?.token, choice, items],
    queryFn: () =>
      ipc.exportPlan({
        projectId: project.id,
        folder: folder?.token ?? "",
        choice: { ...choice, items },
      }),
    placeholderData: keepPreviousData,
    // 대상 폴더는 앱 밖에서도 바뀌므로 볼 때마다 다시 확인한다.
    staleTime: 0,
  });
  const base = useQuery({
    ...planOf(props.revisionIds.map((id) => ({ revision_id: id, path: null }))),
    enabled: folder !== null,
  });
  const rows = base.data?.items ?? [];
  const chosen = rows.filter((r) => !off.has(r.revision_id));
  const isModel = (path: string) => path.toLowerCase().endsWith(".glb");
  const about = [
    rows.some(
      (r) => r.path.endsWith(".png") && !r.tile && r.ui_scale === null,
    ) && PICTURE_ABOUT[engine],
    rows.some((r) => r.ui_scale !== null) && UI_ABOUT[engine],
    rows.some((r) => r.tile) && TILE_ABOUT[engine],
    rows.some((r) => isModel(r.path)) && MODEL_ABOUT[engine],
    rows.some((r) => fontRow(r)) && FONT_ABOUT[engine],
    rows.some((r) => r.looped) && LOOPS[engine],
  ].filter(Boolean);
  const items = chosen.map((r) => ({
    revision_id: r.revision_id,
    path: names[r.revision_id] ?? null,
  }));
  const planned = useQuery({
    ...planOf(items),
    enabled: folder !== null && items.length > 0,
  });
  const plan = planned.isPlaceholderData || planned.error ? null : planned.data;
  const item = useItems(jobId).data?.[0];
  const done = item?.state === "succeeded";
  const running =
    jobId !== null && item?.error == null && item?.state !== "succeeded";
  const nameError =
    planned.error &&
    rows.some((r) => errorAt(planned.error, names[r.revision_id] ?? null));
  const conflicts = plan?.conflicts ?? [];
  const unsure = chosen.filter((r) => r.rights.state !== "cleared");
  const fonts = unsure.filter(fontRow);
  const ready =
    plan &&
    chosen.length > 0 &&
    !plan.blocked &&
    (conflicts.length === 0 || agreed === plan.plan_hash);

  const pick = () =>
    run(async () => {
      const picked = await ipc.exportPick();
      if (picked) {
        setFolder(picked);
        setJobId(null);
      }
    });
  const start = () =>
    run(async () => {
      if (!plan || !folder) return;
      setJobId(
        await ipc.exportRun({
          projectId: project.id,
          folder: folder.token,
          choice: { ...choice, items },
          planHash: plan.plan_hash,
          overwrite: conflicts.length > 0,
        }),
      );
    });
  const forget = () => {
    setJobId(null);
    client.invalidateQueries({ queryKey: ["export"] });
  };

  if (approved.data?.total === 0 && props.revisionIds.length === 0)
    return (
      <div className="space-y-4">
        <h1>게임으로 내보내기</h1>
        <p>
          쓰기로 한 에셋이 아직 없습니다. 마음에 드는 것을 먼저 골라 주세요.{" "}
          <button
            type="button"
            className="link"
            onClick={() => go({ at: "library", only: { state: "in_review" } })}
          >
            확인하러 가기
          </button>
        </p>
      </div>
    );
  return (
    <div className="space-y-4">
      <h1>게임으로 내보내기</h1>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={folder ? "btn" : "btn btn-go"}
          disabled={busy || running}
          onClick={pick}
        >
          {folder ? "폴더 바꾸기" : "내보낼 폴더 고르기"}
        </button>
        {folder && <span className="select-text">{folder.names[0]}</span>}
        <span className="ml-auto" />
        <Choice
          inline
          label="용도"
          value={usage}
          options={USAGE}
          onChange={changeUsage}
        />
      </div>
      <p className="text-soft">
        {usage === "commercial"
          ? "게임으로 돈을 벌 때 고릅니다. 출처와 허락이 모두 확인된 에셋만 내보냅니다. 취미나 연습이면 비상업용을 고르세요."
          : "출처를 모르는 에셋도 내보낼 수 있습니다. 어떤 것인지는 함께 나오는 목록 파일에 적어 둡니다. 게임을 팔기 전에는 용도를 상업용으로 바꿔 확인하세요."}
      </p>
      {about.length > 0 && (
        <div className="space-y-2">
          <Choice
            inline
            label="쓸 게임 엔진"
            value={engine}
            options={ENGINE}
            onChange={(next) => {
              localStorage.setItem(engineMemory, next);
              setEngine(next);
              setJobId(null);
            }}
          />
          <p className="text-soft">{about.join(" ")}</p>
        </div>
      )}
      {rows.some((r) => r.tile) && (
        <div className="space-y-2">
          <Choice
            inline
            label="맵을 그릴 곳"
            value={maps}
            options={MAPS}
            onChange={(next) => {
              localStorage.setItem(mapsMemory, next);
              setMaps(next);
              setJobId(null);
            }}
          />
          <p className="text-soft">{MAPS_ABOUT[maps]}</p>
        </div>
      )}
      {rows.some((r) => r.ui_scale !== null) && (
        <div className="space-y-2">
          <Choice
            inline
            label="화면용 그림 크기"
            value={scale}
            options={SCALES}
            onChange={(next) => {
              localStorage.setItem(scaleMemory, next);
              setScale(next);
              setJobId(null);
            }}
          />
          <p className="text-soft">
            버튼이나 아이콘을 큰 화면에서도 또렷하게 쓰려면 키운 그림을 함께
            둡니다. 잘 모르겠으면 원래 크기만 고르세요.
          </p>
        </div>
      )}
      <ErrorBox
        error={error ?? base.error ?? (nameError ? null : planned.error)}
      />
      {done && (
        <p
          role="status"
          className="rounded-lg border border-good/40 bg-good/12 px-3 py-2"
        >
          {folder?.names[0]} 폴더로 내보냈습니다.
        </p>
      )}
      {item?.error && (
        <div className="space-y-2">
          <ErrorBox error={item.error} />
          <button type="button" className="btn" onClick={forget}>
            다시 확인하기
          </button>
        </div>
      )}
      {plan?.blocked && fonts.length > 0 && (
        <section className="panel space-y-3 border-warn/50">
          <h2>폰트의 라이선스를 확인해 주세요</h2>
          <p>
            라이선스가 확인되지 않은 폰트가 {fonts.length}개 있습니다. 폰트는
            취미로 만드는 게임에도 허락 없이 넣을 수 없어 내보내지 않습니다.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              className="btn"
              onClick={() => setFixing(sourcesOf(fonts))}
            >
              라이선스 적기
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => {
                setOff(new Set([...off, ...fonts.map((r) => r.revision_id)]));
                setJobId(null);
              }}
            >
              폰트 빼고 내보내기
            </button>
          </div>
        </section>
      )}
      {plan?.blocked && fonts.length === 0 && (
        <section className="panel space-y-3 border-warn/50">
          <h2>이 게임으로 돈을 버나요?</h2>
          <p>
            출처나 허락이 확인되지 않은 에셋이 {unsure.length}개 있습니다. 허락
            없이 팔면 문제가 될 수 있어 상업용으로는 내보내지 않습니다.
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              className="btn"
              onClick={() => changeUsage("non_commercial")}
            >
              아니요, 취미나 연습입니다
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => setFixing(sourcesOf(unsure))}
            >
              네, 출처를 채우겠습니다
            </button>
          </div>
          <p className="text-soft">
            팔거나 광고를 붙이면 돈을 버는 것입니다. 나중에 오른쪽 위의
            “용도”에서 바꿀 수 있습니다.
          </p>
        </section>
      )}
      {rows.length > 0 && (
        <table className="table">
          <thead>
            <tr>
              <th aria-label="내보내기" />
              <th>에셋</th>
              <th className="w-2/5">파일 이름</th>
              <th>출처</th>
              <th>폴더</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const id = r.revision_id;
              const on = !off.has(id);
              const own = names[id] ?? null;
              const now = plan?.items.find((i) => i.revision_id === id);
              const path = own ?? now?.path ?? r.path;
              return (
                <tr key={id}>
                  <td>
                    <input
                      type="checkbox"
                      className="size-4 accent-key"
                      aria-label={`${r.asset_name} 내보내기`}
                      checked={on}
                      onChange={() => {
                        const next = new Set(off);
                        if (on) next.add(id);
                        else next.delete(id);
                        setOff(next);
                        setJobId(null);
                      }}
                    />
                  </td>
                  <td>{r.asset_name}</td>
                  <td>
                    <PathField
                      key={path}
                      name={r.asset_name}
                      path={path}
                      wrong={
                        planned.error !== null && errorAt(planned.error, own)
                      }
                      onChange={(value) => {
                        const { [id]: _, ...rest } = names;
                        setNames(value ? { ...rest, [id]: value } : rest);
                        setJobId(null);
                      }}
                    />
                    {now?.tile && (
                      <span className="block text-soft">
                        타일 하나 {now.tile[0]} × {now.tile[1]}
                        {now.engine_paths.length > 0 &&
                          `, 함께 두는 파일: ${ends(now.engine_paths)}`}
                        {now.kept_paths.length > 0 && (
                          <span className="block">
                            이미 있는 {ends(now.kept_paths)} 파일은 그 안에 만든
                            것이 지워지지 않게 그대로 둡니다. 타일 크기를
                            바꿨다면 그 파일을 지우고 다시 내보내세요.
                          </span>
                        )}
                        {maps === "ldtk" && now.tile[0] !== now.tile[1] && (
                          <span className="block text-warn">
                            LDtk는 정사각형 타일만 써서 .ldtk 파일은 만들지
                            않습니다.
                          </span>
                        )}
                      </span>
                    )}
                    {now && now.ui_scale !== null && (
                      <span className="block text-soft">
                        {now.scale_paths.length > 0 &&
                          `${now.scale_paths.map((_, i) => `${i + 2}배`).join(", ")} 그림도 함께 둡니다. `}
                        {now.engine_paths.length > 0 &&
                          (engine === "godot"
                            ? "늘려 쓰는 Godot 파일도 함께 둡니다."
                            : "Unity 설정 파일도 함께 둡니다.")}
                        {now.ui_scale < Number(scale) && (
                          <span className="block text-warn">
                            {now.ui_scale === 1
                              ? "크고 부드러운 그림이라 키우면 흐려져 원래 크기만 둡니다."
                              : `더 키우면 너무 커져 ${now.ui_scale}배까지만 둡니다.`}
                          </span>
                        )}
                      </span>
                    )}
                    {now &&
                      !now.tile &&
                      now.ui_scale === null &&
                      !now.looped &&
                      now.engine_paths.length > 0 && (
                        <span className="block text-soft">
                          {engine === "godot"
                            ? "Godot 장면 파일도 함께 둡니다."
                            : now.engine_paths.length > 1
                              ? "Unity 프리팹과 동작도 함께 둡니다."
                              : "Unity 설정 파일도 함께 둡니다."}
                        </span>
                      )}
                    {now?.looped && (
                      <span className="block text-soft">
                        반복하는 소리입니다.
                      </span>
                    )}
                    {now && isModel(path) && usesMaps && (
                      <span className="block text-soft">
                        {now.map_paths.length
                          ? `함께 두는 텍스처 ${now.map_paths.length}장`
                          : "따로 둘 텍스처가 없습니다. 모델의 자세한 설정에서 “텍스처 만들기”를 하면 생깁니다."}
                      </span>
                    )}
                  </td>
                  <td>
                    <RightsText
                      rights={r.rights}
                      onFix={() => setFixing(sourcesOf([r]))}
                    />
                  </td>
                  <td>
                    {!on || !plan
                      ? ""
                      : done
                        ? "저장함"
                        : conflicts.includes(path)
                          ? "이미 있음"
                          : "새 파일"}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {folder && rows.length > 0 && !done && (
        <div className="flex items-start justify-between gap-4">
          {plan && conflicts.length > 0 ? (
            <CheckBox
              checked={agreed === plan.plan_hash}
              onChange={(on) => setAgreed(on ? plan.plan_hash : "")}
            >
              기존 파일 {conflicts.length}개를 바꿉니다: {conflicts.join(", ")}
            </CheckBox>
          ) : (
            <span />
          )}
          <button
            type="button"
            className="btn btn-go"
            disabled={busy || running || !ready}
            onClick={start}
          >
            {chosen.length
              ? `${chosen.length}개 내보내기`
              : "하나 이상 고르세요"}
          </button>
        </div>
      )}
      {fixing && (
        <SourceDialog
          assetIds={fixing}
          onClose={() => setFixing(null)}
          onSaved={(text) => {
            setFixing(null);
            notify(text);
          }}
        />
      )}
    </div>
  );
}

/** 파일 이름의 끝만 모은다. */
const ends = (paths: string[]) =>
  paths.map((p) => p.slice(p.lastIndexOf("."))).join(", ");

const fontRow = (r: { path: string }) =>
  isFont(r.path.slice(r.path.lastIndexOf(".") + 1).toLowerCase());

/** 권리가 막힌 까닭이 된 에셋. 다른 에셋에서 만든 것이면 그 원본이다. */
const sourcesOf = (rows: { rights: Rights }[]) => [
  ...new Set(rows.flatMap((r) => r.rights.problems.map((p) => p.asset_id))),
];

function PathField(props: {
  name: string;
  path: string;
  wrong: boolean;
  onChange: (path: string) => void;
}) {
  const [text, setText] = useState(props.path);
  const save = () => {
    if (text !== props.path) props.onChange(text.trim());
  };
  return (
    <>
      <input
        className={`field ${props.wrong ? "border-bad" : ""}`}
        aria-label={`${props.name} 파일 이름`}
        aria-invalid={props.wrong}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      {props.wrong && (
        <span role="alert" className="text-bad">
          쓸 수 없는 이름입니다. 그림은 .png, 소리는 .ogg, 모델은 .glb, 폰트는
          .ttf나 .otf로 끝나야 하고, 폴더 밖을 가리키거나 Windows가 금지한
          글자를 쓰거나 다른 줄과 겹칠 수 없습니다.
        </span>
      )}
    </>
  );
}

function RightsText({ rights, onFix }: { rights: Rights; onFix: () => void }) {
  if (rights.state === "cleared") return "확인됨";
  return (
    <>
      {rights.problems.map((p) => (
        <span key={p.asset_id} className="block text-warn">
          {p.asset_name}:{" "}
          {p.missing.length
            ? `${missingText(p.missing)} 없음`
            : "라이선스가 금지함"}
        </span>
      ))}
      <button type="button" className="link" onClick={onFix}>
        고치기
      </button>
    </>
  );
}
