// Tiled와 LDtk로 만든 맵과 타일셋 파일에 든 것.
import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { MapLayerKind } from "./bindings/MapLayerKind";
import type { Revision } from "./bindings/Revision";
import { ipc } from "./ipc";
import { ErrorBox } from "./ui";

export const isMap = (format: string) =>
  ["tmx", "tsx", "ldtk"].includes(format);

const KIND: Record<MapLayerKind, string> = {
  tiles: "타일",
  objects: "물체",
  image: "그림",
};

/** 맵은 그리지 않고 무엇이 들었는지 알려 준다. */
export function MapView(props: { revision: Revision; missing: string[] }) {
  const { revision, missing } = props;
  const { data, error } = useQuery({
    queryKey: ["map", revision.id],
    queryFn: () => ipc.mapInfo(revision.id),
  });
  if (error) return <ErrorBox error={error} />;
  if (!data) return null;
  const line = (name: string, value: ReactNode) =>
    value && (
      <div className="flex gap-3">
        <dt className="w-24 shrink-0 text-soft">{name}</dt>
        <dd className="min-w-0 break-words">{value}</dd>
      </div>
    );
  const size = (of: [number, number] | null) => of && `${of[0]} × ${of[1]}`;
  return (
    <section className="panel max-h-full space-y-3 overflow-y-auto">
      <h2>
        {data.program}
        {revision.format === "tsx" ? " 타일셋" : " 맵"}
      </h2>
      <dl className="space-y-1">
        {line("만든 버전", data.version)}
        {line("맵 크기", data.size && `${size(data.size)}칸`)}
        {line("한 칸", data.tile && `${size(data.tile)}픽셀`)}
        {line("레벨", data.levels.join(", "))}
        {line(
          "층",
          data.layers.map((l) => `${l.name} (${KIND[l.kind]})`).join(", "),
        )}
        {line(
          "타일셋",
          data.tilesets
            .map(
              (t) =>
                `${t.name || t.file}${t.count ? ` (타일 ${t.count}개)` : ""}`,
            )
            .join(", "),
        )}
        {line("붙인 속성", data.properties.join(", "))}
        {line(
          "빠진 파일",
          missing.length > 0 && (
            <span className="text-bad">{missing.join(", ")}</span>
          ),
        )}
        {line("모르는 항목", data.unknown.join(", "))}
      </dl>
      <p className="text-soft">
        {data.unknown.length > 0 &&
          "이 앱이 모르는 항목도 원본에는 그대로 남아 있습니다. "}
        맵은 {data.program}에서 고치세요. 여기서는 원본을 바꾸지 않고
        보관합니다.
      </p>
    </section>
  );
}
