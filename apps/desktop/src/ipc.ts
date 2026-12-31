// Rust 명령을 타입과 함께 부르는 유일한 통로. 명령 이름은 src-tauri의 테스트가 대조한다.
import {
  Channel,
  type InvokeArgs,
  type InvokeOptions,
  invoke,
} from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppError } from "./bindings/AppError";
import type { AssetDetail } from "./bindings/AssetDetail";
import type { AssetFilter } from "./bindings/AssetFilter";
import type { AssetPage } from "./bindings/AssetPage";
import type { AssetRow } from "./bindings/AssetRow";
import type { BackupList } from "./bindings/BackupList";
import type { BaseKind } from "./bindings/BaseKind";
import type { BaseMesh } from "./bindings/BaseMesh";
import type { BodyShape } from "./bindings/BodyShape";
import type { Category } from "./bindings/Category";
import type { CharacterPlan } from "./bindings/CharacterPlan";
import type { Cleaned } from "./bindings/Cleaned";
import type { Cleanup } from "./bindings/Cleanup";
import type { Comparison } from "./bindings/Comparison";
import type { CopyProgress } from "./bindings/CopyProgress";
import type { CopyReport } from "./bindings/CopyReport";
import type { DecisionRequest } from "./bindings/DecisionRequest";
import type { EffectLook } from "./bindings/EffectLook";
import type { ExportChoice } from "./bindings/ExportChoice";
import type { ExportPlan } from "./bindings/ExportPlan";
import type { ExternalEdit } from "./bindings/ExternalEdit";
import type { Finding } from "./bindings/Finding";
import type { GeneratePrice } from "./bindings/GeneratePrice";
import type { GenerateRequest } from "./bindings/GenerateRequest";
import type { HandoffFolder } from "./bindings/HandoffFolder";
import type { HandoffResult } from "./bindings/HandoffResult";
import type { ImportOptions } from "./bindings/ImportOptions";
import type { Job } from "./bindings/Job";
import type { JobEvent } from "./bindings/JobEvent";
import type { JobItem } from "./bindings/JobItem";
import type { LibraryInfo } from "./bindings/LibraryInfo";
import type { License } from "./bindings/License";
import type { LicenseTerms } from "./bindings/LicenseTerms";
import type { MapInfo } from "./bindings/MapInfo";
import type { ModelAttach } from "./bindings/ModelAttach";
import type { ModelNormalize } from "./bindings/ModelNormalize";
import type { Motion } from "./bindings/Motion";
import type { NineSlice } from "./bindings/NineSlice";
import type { Order } from "./bindings/Order";
import type { OrderPreview } from "./bindings/OrderPreview";
import type { PartsPreview } from "./bindings/PartsPreview";
import type { Picked } from "./bindings/Picked";
import type { PresetRevision } from "./bindings/PresetRevision";
import type { PreviewInfo } from "./bindings/PreviewInfo";
import type { Project } from "./bindings/Project";
import type { ProjectChange } from "./bindings/ProjectChange";
import type { Recipe } from "./bindings/Recipe";
import type { ReferenceCheck } from "./bindings/ReferenceCheck";
import type { ReferencePlace } from "./bindings/ReferencePlace";
import type { ReferenceSet } from "./bindings/ReferenceSet";
import type { RenderChoice } from "./bindings/RenderChoice";
import type { RenderLook } from "./bindings/RenderLook";
import type { ResourceLimits } from "./bindings/ResourceLimits";
import type { Restored } from "./bindings/Restored";
import type { Revision } from "./bindings/Revision";
import type { Rights } from "./bindings/Rights";
import type { Service } from "./bindings/Service";
import type { ServiceInfo } from "./bindings/ServiceInfo";
import type { SettingsView } from "./bindings/SettingsView";
import type { SheetEffect } from "./bindings/SheetEffect";
import type { SheetLayers } from "./bindings/SheetLayers";
import type { SheetMeta } from "./bindings/SheetMeta";
import type { SheetPack } from "./bindings/SheetPack";
import type { SheetSplit } from "./bindings/SheetSplit";
import type { SoundEdit } from "./bindings/SoundEdit";
import type { SourceInfo } from "./bindings/SourceInfo";
import type { Stance } from "./bindings/Stance";
import type { StylePreset } from "./bindings/StylePreset";
import type { ToolKind } from "./bindings/ToolKind";
import type { TurnPick } from "./bindings/TurnPick";
import type { Turntable } from "./bindings/Turntable";
import type { Unpacked } from "./bindings/Unpacked";

/** 실패하면 항상 `AppError`를 던진다. */
async function call<T>(
  command: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
): Promise<T> {
  try {
    return await invoke<T>(command, args, options);
  } catch (e) {
    if (typeof e === "object" && e !== null && "code" in e) throw e as AppError;
    throw {
      code: "INTERNAL",
      message: "예상하지 못한 오류가 발생했습니다",
      detail: String(e),
      retriable: false,
      actions: [],
    } satisfies AppError;
  }
}

type ExportArgs = {
  projectId: string;
  /** `exportPick`이 돌려준 토큰 */
  folder: string;
  choice: ExportChoice;
};

export const ipc = {
  libraryStatus: () => call<LibraryInfo>("library_status"),
  libraryPick: () => call<Picked | null>("library_pick"),
  libraryOpen: (token: string) => call<LibraryInfo>("library_open", { token }),
  libraryCreate: (token: string | null) =>
    call<LibraryInfo>("library_create", { token }),

  backupPick: () => call<Picked | null>("backup_pick"),
  /** 토큰이 없으면 지난번에 백업한 곳에 한다. */
  backupSave: (token: string | null, onCopy: (p: CopyProgress) => void) =>
    call<CopyReport>("backup_save", { token, channel: new Channel(onCopy) }),
  backupList: (token: string) => call<BackupList>("backup_list", { token }),
  /** `to`가 없으면 `backupList`가 알려 준 곳에 되살린다. */
  backupRestore: (
    args: { token: string; id: string; to: string | null },
    onCopy: (p: CopyProgress) => void,
  ) =>
    call<Restored>("backup_restore", { ...args, channel: new Channel(onCopy) }),
  backupCancel: () => call<null>("backup_cancel"),
  cleanupPlan: () => call<Cleanup>("cleanup_plan"),
  cleanupRun: (token: string, deleted: boolean) =>
    call<Cleaned>("cleanup_run", { token, deleted }),

  projectList: () => call<Project[]>("project_list"),
  projectCreate: (name: string, description: string) =>
    call<Project>("project_create", { name, description }),
  projectUpdate: (id: string, change: ProjectChange) =>
    call<Project>("project_update", { id, change }),

  pickFiles: () => call<Picked | null>("pick_files"),
  /** 가져올 것을 고른다. 폴더와 ZIP은 안에 든 것이 하나씩 나온다. */
  pickImport: (folder: boolean) =>
    call<Picked | null>("pick_import", { folder }),
  importStart: (token: string, options: ImportOptions) =>
    call<string>("import_start", { token, options }),

  assetList: (filter: AssetFilter, after: string | null) =>
    call<AssetPage>("asset_list", { filter, after }),
  assetRows: (ids: string[]) => call<AssetRow[]>("asset_rows", { ids }),
  assetGet: (id: string) => call<AssetDetail>("asset_get", { id }),
  assetRename: (id: string, name: string) =>
    call<null>("asset_rename", { id, name }),
  assetCategory: (id: string, category: Category) =>
    call<null>("asset_category", { id, category }),
  /** 다른 프로젝트에서 쓰기로 한 에셋을 가져와 새로 생긴 에셋을 돌려준다. 이미 있는 것은 빠진다. */
  assetShare: (projectId: string, ids: string[]) =>
    call<string[]>("asset_share", { projectId, ids }),
  assetDelete: (ids: string[], deleted: boolean) =>
    call<null>("asset_delete", { ids, deleted }),
  revisionDelete: (id: string, deleted: boolean) =>
    call<null>("revision_delete", { id, deleted }),
  referenceList: (projectId: string) =>
    call<ReferenceSet[]>("reference_list", { projectId }),
  baseList: (projectId: string) => call<BaseMesh[]>("base_list", { projectId }),
  /** `kind`가 없으면 등록을 푼다. */
  baseSet: (assetId: string, kind: BaseKind | null) =>
    call<null>("base_set", { assetId, kind }),
  /** `id`가 없으면 새로 만들고, 있으면 이름과 그림을 통째로 바꾼다. */
  referenceSave: (
    id: string | null,
    projectId: string,
    name: string,
    places: ReferencePlace[],
  ) => call<ReferenceSet>("reference_save", { id, projectId, name, places }),
  /** 묶음의 그림을 같은 키와 발 위치로 맞춘다. */
  referenceAlign: (id: string) => call<string>("reference_align", { id }),
  /** 맞춘 묶음의 그림이 쓸 만한지, 서로 맞는지 본다. */
  referenceCheck: (id: string) =>
    call<ReferenceCheck>("reference_check", { id }),
  /** 올릴 그림과 안내 글을 폴더에 넣는다. 폴더를 고르지 않으면 null이다. */
  handoffExport: (setId: string) =>
    call<HandoffFolder | null>("handoff_export", { setId }),
  /** 받은 모델을 올린 그림에 이어 등록한다. */
  handoffReceive: (token: string, result: HandoffResult) =>
    call<string>("handoff_receive", { token, result }),
  licenseProve: (licenseId: string, proof: string) =>
    call<null>("license_prove", { licenseId, proof }),
  referenceDelete: (id: string, deleted: boolean) =>
    call<null>("reference_delete", { id, deleted }),
  settingsGet: () => call<SettingsView>("settings_get"),
  settingsLimits: (limits: ResourceLimits) =>
    call<null>("settings_limits", { limits }),
  modelDownload: (approved: string[], depth: boolean) =>
    call<string>("model_download", { approved, depth }),
  depthEstimate: (projectId: string, revisionId: string, look: RenderLook) =>
    call<string>("depth_estimate", { projectId, revisionId, look }),
  backgroundRemove: (projectId: string, revisionIds: string[]) =>
    call<string>("background_remove", { projectId, revisionIds }),
  serviceList: () => call<ServiceInfo[]>("service_list"),
  serviceKeySave: (service: Service, key: string) =>
    call<null>("service_key_save", { service, key }),
  serviceKeyRemove: (service: Service) =>
    call<null>("service_key_remove", { service }),
  generatePrice: (request: GenerateRequest) =>
    call<GeneratePrice>("generate_price", { request }),
  generateStart: (
    projectId: string,
    category: Category,
    request: GenerateRequest,
    approvedMicros: number,
  ) =>
    call<string>("generate_start", {
      projectId,
      category,
      request,
      approvedMicros,
    }),
  toolPick: (kind: ToolKind) => call<null>("tool_pick", { kind }),
  toolReset: (kind: ToolKind) => call<null>("tool_reset", { kind }),
  tagList: () => call<string[]>("tag_list"),
  tagChange: (assetIds: string[], add: string[], remove: string[]) =>
    call<null>("tag_change", { assetIds, add, remove }),

  sourceSet: (assetId: string, source: SourceInfo) =>
    call<null>("source_set", { assetId, source }),
  licenseList: () => call<License[]>("license_list"),
  licenseAdd: (terms: LicenseTerms, proof: string | null, assetIds: string[]) =>
    call<License>("license_add", { terms, proof, assetIds }),
  licenseAttach: (assetId: string, licenseId: string) =>
    call<null>("license_attach", { assetId, licenseId }),
  licenseDetach: (assetId: string, licenseId: string) =>
    call<null>("license_detach", { assetId, licenseId }),
  rightsGet: (revisionId: string) => call<Rights>("rights_get", { revisionId }),

  presetList: () => call<PresetRevision[]>("preset_list"),
  presetSave: (name: string, spec: StylePreset) =>
    call<PresetRevision>("preset_save", { name, spec }),
  orderList: () => call<Order[]>("order_list"),
  orderSave: (id: string | null, name: string, recipe: Recipe) =>
    call<Order>("order_save", { id, name, recipe }),
  orderDelete: (id: string) => call<null>("order_delete", { id }),
  orderPreview: (revisionId: string, recipe: Recipe) =>
    call<OrderPreview>("order_preview", { revisionId, recipe }),
  /** 보낸 파일의 이름. 자리를 고르다 그만두면 null이다. */
  exchangeSend: (
    name: string,
    orderId: string | null,
    presetRevisionId: string | null,
  ) =>
    call<string | null>("exchange_send", { name, orderId, presetRevisionId }),
  exchangeReceive: (projectId: string) =>
    call<Unpacked | null>("exchange_receive", { projectId }),
  pipelineRecipe: (presetRevisionId: string) =>
    call<Recipe>("pipeline_recipe", { presetRevisionId }),
  pipelinePreview: (revisionId: string, recipe: Recipe) =>
    call<PreviewInfo>("pipeline_preview", { revisionId, recipe }),
  pipelineRun: (projectId: string, revisionIds: string[], recipe: Recipe) =>
    call<string>("pipeline_run", { projectId, revisionIds, recipe }),

  /** 맵이나 타일셋 파일에 든 것. 그런 파일이 아니면 없다. */
  mapInfo: (revisionId: string) =>
    call<MapInfo | null>("map_info", { revisionId }),
  sheetInfo: (revisionId: string) =>
    call<SheetMeta | null>("sheet_info", { revisionId }),
  /** 여러 그림을 시트 한 장으로 묶어 새 에셋으로 만든다. */
  sheetPack: (
    projectId: string,
    revisionIds: string[],
    name: string,
    options: SheetPack,
  ) => call<string>("sheet_pack", { projectId, revisionIds, name, options }),
  sheetSplit: (projectId: string, revisionId: string, options: SheetSplit) =>
    call<string>("sheet_split", { projectId, revisionId, options }),
  /** 파츠를 겹친 모습. 저장하지 않는다. */
  layersPreview: (projectId: string, layers: SheetLayers) =>
    call<PartsPreview>("layers_preview", { projectId, layers }),
  /** 파츠를 겹쳐 새 에셋을 만든다. `assetId`를 주면 그 에셋의 새 결과로 만든다. */
  layersMake: (
    projectId: string,
    name: string,
    assetId: string | null,
    layers: SheetLayers,
  ) => call<string>("layers_make", { projectId, name, assetId, layers }),
  /** 늘릴 때 그대로 둘 테두리. 정한 것이 없으면 그림을 보고 짐작한다. */
  nineSliceSuggest: (revisionId: string) =>
    call<NineSlice>("nine_slice_suggest", { revisionId }),
  nineSlice: (projectId: string, revisionId: string, slice: NineSlice) =>
    call<string>("nine_slice", { projectId, revisionId, slice }),
  /** 이펙트로 정하기 전에 볼 것. 색을 적은 방식을 그림으로 알 수 없으면 고친 그림을 함께 준다. */
  effectLook: (revisionId: string) =>
    call<EffectLook>("effect_look", { revisionId }),
  sheetEffect: (projectId: string, revisionId: string, effect: SheetEffect) =>
    call<string>("sheet_effect", { projectId, revisionId, effect }),
  /** 이펙트의 사본을 Effekseer로 연다. 고치던 것이 있으면 이어서 연다. */
  editStart: (revisionId: string) =>
    call<ExternalEdit>("edit_start", { revisionId }),
  editState: (assetId: string) =>
    call<ExternalEdit | null>("edit_state", { assetId }),
  /** 저장한 것을 새 결과로 가져온다. */
  editTake: (assetId: string) => call<string>("edit_take", { assetId }),
  /** 사본을 지운다. 가져오지 않은 내용은 `discard`일 때만 버린다. */
  editEnd: (assetId: string, discard: boolean) =>
    call<null>("edit_end", { assetId, discard }),
  sheetUnfold: (projectId: string, revisionId: string) =>
    call<string>("sheet_unfold", { projectId, revisionId }),
  sheetAseprite: (projectId: string, revisionId: string) =>
    call<string>("sheet_aseprite", { projectId, revisionId }),
  modelNormalize: (
    projectId: string,
    revisionId: string,
    options: ModelNormalize,
  ) => call<string>("model_normalize", { projectId, revisionId, options }),
  modelReduce: (projectId: string, revisionId: string, triangles: number[]) =>
    call<string>("model_reduce", { projectId, revisionId, triangles }),
  modelRetopo: (projectId: string, revisionId: string, triangles: number) =>
    call<string>("model_retopo", { projectId, revisionId, triangles }),
  modelStances: (revisionId: string) =>
    call<Stance[]>("model_stances", { revisionId }),
  modelUnwrap: (projectId: string, revisionId: string) =>
    call<string>("model_unwrap", { projectId, revisionId }),
  modelTexture: (projectId: string, revisionId: string, side: number) =>
    call<string>("model_texture", { projectId, revisionId, side }),
  motionList: (projectId: string) =>
    call<Motion[]>("motion_list", { projectId }),
  modelMotion: (
    projectId: string,
    revisionId: string,
    motionId: string,
    clip: number,
  ) => call<string>("model_motion", { projectId, revisionId, motionId, clip }),
  modelAttach: (projectId: string, revisionId: string, to: ModelAttach) =>
    call<string>("model_attach", { projectId, revisionId, to }),
  characterMake: (projectId: string, revisionId: string, plan: CharacterPlan) =>
    call<string>("character_make", { projectId, revisionId, plan }),
  bodyMake: (projectId: string, shape: BodyShape) =>
    call<string>("body_make", { projectId, shape }),
  modelDrawn: (revision: string, png: ArrayBuffer) =>
    call<null>("model_drawn", png, { headers: { revision } }),
  modelRender: (projectId: string, revisionId: string, how: RenderChoice) =>
    call<string>("model_render", { projectId, revisionId, how }),
  soundOgg: (
    projectId: string,
    revisionIds: string[],
    quality: number,
    edit: SoundEdit,
  ) => call<string>("sound_ogg", { projectId, revisionIds, quality, edit }),
  /** 영상의 그림마다 본 방향을 짐작한다. 몇 초 걸린다. */
  turntableRead: (revisionId: string) =>
    call<Turntable>("turntable_read", { revisionId }),
  turntableSplit: (projectId: string, revisionId: string, picks: TurnPick[]) =>
    call<string>("turntable_split", { projectId, revisionId, picks }),
  svgRaster: (projectId: string, revisionId: string, side: number) =>
    call<string>("svg_raster", { projectId, revisionId, side }),

  revisionFindings: (revisionId: string) =>
    call<Finding[]>("revision_findings", { revisionId }),
  modelCheck: (revisionId: string, projectId: string) =>
    call<Finding[]>("model_check", { revisionId, projectId }),
  revisionCompare: (a: string, b: string) =>
    call<Comparison>("revision_compare", { a, b }),
  revisionDecide: (request: DecisionRequest) =>
    call<Revision>("revision_decide", { request }),

  jobList: () => call<Job[]>("job_list"),
  jobItems: (id: string) => call<JobItem[]>("job_items", { id }),
  jobCancel: (id: string) => call<null>("job_cancel", { id }),
  jobRetry: (id: string) => call<null>("job_retry", { id }),
  jobDecide: (id: string, rejected: string[]) =>
    call<null>("job_decide", { id, rejected }),
  jobPicture: (id: string, key: string) =>
    call<PreviewInfo | null>("job_picture", { id, key }),
  jobSubscribe: (onEvent: (event: JobEvent) => void) =>
    call<null>("job_subscribe", { channel: new Channel<JobEvent>(onEvent) }),

  exportPick: () => call<Picked | null>("export_pick"),
  exportPlan: (args: ExportArgs) => call<ExportPlan>("export_plan", args),
  exportRun: (args: ExportArgs & { planHash: string; overwrite: boolean }) =>
    call<string>("export_run", args),
};

/** 창에 끌어다 놓은 파일을 받는다. 돌려받은 함수를 부르면 멈춘다. */
export const onFilesDropped = (handle: (picked: Picked) => void) =>
  listen<Picked>("files-dropped", (e) => handle(e.payload));

/** 리비전 이미지 주소. `full`은 원본 파일이다. */
export const thumbUrl = (revisionId: string, size: 128 | 256 | 512 | "full") =>
  `http://thumb.localhost/${revisionId}/${size}`;
/** 소리나 영상 */
export const soundUrl = (revisionId: string) =>
  `http://sound.localhost/${revisionId}`;
/**
 * 3D 모델이나, `name`을 주면 모델과 함께 보관한 파일의 주소. 이름의 `/`는 주소의 칸이 아니다.
 * glTF에 적힌 이름은 이미 `%20`처럼 바뀌어 있다.
 */
export const modelUrl = (revisionId: string, name = "", escaped = false) =>
  `http://model.localhost/${revisionId}/${
    escaped
      ? name.replace(/[^%\w.-]/gu, encodeURIComponent)
      : encodeURIComponent(name)
  }`;
export const previewUrl = (id: string) => `http://preview.localhost/${id}`;
