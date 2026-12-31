// Rust가 가진 데이터를 화면에 보관하고, 바뀌었을 때 다시 읽는다.
import {
  keepPreviousData,
  QueryClient,
  useInfiniteQuery,
  useQuery,
} from "@tanstack/react-query";
import { useCallback, useEffect, useState } from "react";
import type { AppError } from "./bindings/AppError";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetRow } from "./bindings/AssetRow";
import type { JobEvent } from "./bindings/JobEvent";
import type { JobOutput } from "./bindings/JobOutput";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { Revision } from "./bindings/Revision";
import type { Stance } from "./bindings/Stance";
import { ipc } from "./ipc";
import { isActive } from "./logic";

declare module "@tanstack/react-query" {
  interface Register {
    defaultError: AppError;
  }
}

// 데이터는 이 앱만 바꾼다. 시간이 지났다고 다시 읽지 않고, 바꾼 뒤에 `refresh`를 부른다.
// 답은 모두 이 PC 안에서 온다. 기본값대로 두면 인터넷이 끊긴 동안 목록이 말없이 멈춘다.
export const client = new QueryClient({
  defaultOptions: {
    queries: {
      networkMode: "always",
      retry: false,
      staleTime: Number.POSITIVE_INFINITY,
    },
  },
});
export async function refresh() {
  // 처음 읽는 중이던 것은 멈추고 다시 읽는다. 그대로 두면 바뀌기 전의 답이 새 답인 줄 알고 남는다.
  await client.cancelQueries();
  await client.invalidateQueries();
}

export const NO_FILTER: AssetFilter = {
  project_id: null,
  category: null,
  rights: null,
  state: null,
  text: null,
  deleted: false,
  approved: false,
};

export const useLibrary = () =>
  useQuery({ queryKey: ["library"], queryFn: ipc.libraryStatus });
export const useProjects = (enabled = true) =>
  useQuery({ queryKey: ["projects"], queryFn: ipc.projectList, enabled });
export const usePresets = () =>
  useQuery({ queryKey: ["presets"], queryFn: ipc.presetList });
export const useOrders = () =>
  useQuery({ queryKey: ["orders"], queryFn: ipc.orderList });
export const useJobs = (enabled = true) =>
  useQuery({ queryKey: ["jobs"], queryFn: ipc.jobList, enabled });
export const useProgress = () =>
  useQuery<JobEvent | null>({
    queryKey: ["progress"],
    queryFn: () => client.getQueryData<JobEvent>(["progress"]) ?? null,
  }).data;
export const useItems = (jobId: string | null) =>
  useQuery({
    queryKey: ["items", jobId],
    queryFn: () => ipc.jobItems(jobId ?? ""),
    enabled: jobId !== null,
  });
export const useAsset = (id: string | null) =>
  useQuery({
    queryKey: ["asset", id],
    queryFn: () => ipc.assetGet(id ?? ""),
    enabled: id !== null,
  });
export const useSets = (projectId: string) =>
  useQuery({
    queryKey: ["sets", projectId],
    queryFn: () => ipc.referenceList(projectId),
  });
export const useBases = (projectId: string) =>
  useQuery({
    queryKey: ["bases", projectId],
    queryFn: () => ipc.baseList(projectId),
  });
export const useMotions = (projectId: string) =>
  useQuery({
    queryKey: ["motions", projectId],
    queryFn: () => ipc.motionList(projectId),
  });
/** 묶음의 그림이 바뀌면 다시 본다. */
export const useSetCheck = (set: ReferenceSet) =>
  useQuery({
    queryKey: ["set-check", set.id, set.views.map((v) => v.revision_id)],
    queryFn: () => ipc.referenceCheck(set.id),
  });
/** 조건에 맞는 첫 쪽. 개수만 필요할 때도 쓴다. */
export const useAssets = (filter: AssetFilter) =>
  useQuery({
    queryKey: ["assets", "first", filter],
    queryFn: () => ipc.assetList(filter, null),
  });

/** 조건에 맞는 목록. 보이는 데까지만 이어 읽는다. */
export function useAssetPages(filter: AssetFilter) {
  const assets = useInfiniteQuery({
    queryKey: ["assets", "all", filter],
    queryFn: ({ pageParam }) => ipc.assetList(filter, pageParam),
    initialPageParam: null as string | null,
    getNextPageParam: (page) => page.next,
    // 글자를 칠 때마다 목록이 비었다 차지 않게 한다.
    placeholderData: keepPreviousData,
  });
  return {
    assets,
    rows: assets.data?.pages.flatMap((p) => p.rows) ?? [],
    total: assets.data?.pages[0]?.total ?? 0,
  };
}

/** 고른 에셋의 지금 모습. 고른 뒤에 새 결과가 생겨 목록에서 빠진 것은 따로 읽는다. */
export function usePicked(selected: Map<string, AssetRow>, rows: AssetRow[]) {
  const seen = new Map(rows.map((r) => [r.id, r]));
  const hidden = [...selected.keys()].filter((id) => !seen.has(id));
  const { data } = useQuery({
    queryKey: ["assets", "picked", hidden],
    queryFn: () => ipc.assetRows(hidden),
    enabled: hidden.length > 0,
    placeholderData: keepPreviousData,
  });
  for (const r of data ?? []) if (!seen.has(r.id)) seen.set(r.id, r);
  return [...selected.values()].map((r) => seen.get(r.id) ?? r);
}

/** 조건에 맞는 에셋 ID 전부. */
export async function allIds(filter: AssetFilter): Promise<string[]> {
  const ids: string[] = [];
  let after: string | null = null;
  do {
    const page = await ipc.assetList(filter, after);
    ids.push(...page.rows.map((r) => r.id));
    after = page.next;
  } while (after);
  return ids;
}

/** 작업 진행을 받는다. 실행 중에는 목록을 0.5초에 한 번만 다시 읽는다. */
export function listenToJobs() {
  let waiting = false;
  return ipc.jobSubscribe((event) => {
    client.setQueryData(["progress"], event);
    if (!isActive(event.state)) {
      refresh();
    } else if (!waiting) {
      waiting = true;
      setTimeout(() => {
        waiting = false;
        client.invalidateQueries({ queryKey: ["jobs"] });
        client.invalidateQueries({ queryKey: ["items"] });
      }, 500);
    }
  });
}

/** 데이터를 바꾸는 동작 하나. 실행 중인지와 마지막 오류를 알려 준다. */
export function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const run = useCallback(async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(e as AppError);
    } finally {
      await refresh();
      setBusy(false);
    }
  }, []);
  return { busy, error, run };
}

const NO_STANCES: Stance[] = [];
const useBends = (r: Revision | undefined) =>
  useQuery({
    queryKey: ["stances", r?.id],
    queryFn: () => ipc.modelStances(r?.id ?? ""),
    enabled: r?.format === "glb" && Boolean(r.model?.bones),
    staleTime: Number.POSITIVE_INFINITY,
  }).data;
/** 사람 모양의 뼈대가 잘 구부러지는지 볼 자세. 볼 수 없으면 비어 있다. */
export const useStances = (r: Revision | undefined) =>
  useBends(r) ?? NO_STANCES;
/** 뼈는 있지만 어느 것이 팔이고 다리인지 몰라 동작을 입히거나 물건을 붙일 수 없는가. */
export const useStrangeBones = (r: Revision | undefined) =>
  useBends(r)?.length === 0;

type Made = Extract<JobOutput, { kind: "revision" }>;
/** 결과를 만드는 작업을 시작하고, 모두 저장되면 `onSaved`에 첫 결과의 리비전과 모든 결과를 한 번 알린다. */
export function useRevisionJob(
  onSaved: (revisionId: string, assetId: string | null, all: Made[]) => void,
) {
  const [jobId, setJobId] = useState<string | null>(null);
  const { busy, error, run } = useAction();
  const items = useItems(jobId).data;
  useEffect(() => {
    if (!items?.every((i) => i.state === "succeeded")) return;
    const all = items.flatMap(({ output }) =>
      output?.kind === "revision" ? [output] : [],
    );
    if (!all[0]) return;
    setJobId(null);
    onSaved(all[0].revision_id, all[0].asset_id, all);
  }, [items, onSaved]);
  const item = items?.find((i) => i.state !== "succeeded");
  const failed = item?.state === "failed";
  // 그만두었으면 처음으로 돌아가 다시 고를 수 있다.
  const stopped = item?.state === "skipped" || item?.state === "cancelled";
  useEffect(() => {
    if (stopped) setJobId(null);
  }, [stopped]);
  const waits = item?.state === "awaiting_review" ? item : null;
  return {
    jobId,
    /** 멈추고 사람을 기다릴 때, 보고 정할 결과. */
    waiting:
      waits?.output?.kind === "revision" ? waits.output.revision_id : null,
    /** 기다리던 것을 이어서 하거나 그만둔다. */
    decide: (go: boolean) =>
      run(async () => {
        if (jobId && waits) await ipc.jobDecide(jobId, go ? [] : [waits.key]);
      }),
    working: busy || (jobId !== null && !failed),
    error: error ?? (failed ? item.error : null),
    start: (submit: () => Promise<string>) =>
      run(async () => setJobId(await submit())),
  };
}
