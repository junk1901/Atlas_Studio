// 버튼이나 창에서 늘어나는 부분을 정한다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { NineSlice } from "./bindings/NineSlice";
import type { Project } from "./bindings/Project";
import type { Revision } from "./bindings/Revision";
import { useRevisionJob } from "./data";
import { ipc, thumbUrl } from "./ipc";
import { sliceProblem } from "./logic";
import { Dialog, ErrorBox, TextField } from "./ui";

const EDGES = { left: "왼쪽", right: "오른쪽", top: "위", bottom: "아래" };

export function NineDialog(props: {
  project: Project;
  revision: Revision;
  onClose: () => void;
  onSaved: (revisionId: string) => void;
}) {
  const { project, revision } = props;
  const [w, h] = [revision.width ?? 1, revision.height ?? 1];
  const guess = useQuery({
    queryKey: ["nine", revision.id],
    queryFn: () => ipc.nineSliceSuggest(revision.id),
  });
  const [edited, setEdited] = useState<NineSlice | null>(null);
  const { working, error, start } = useRevisionJob(props.onSaved);
  const slice = edited ?? guess.data;
  const problem = slice && sliceProblem(w, h, slice);
  const url = thumbUrl(revision.id, "full");
  // 작은 도트 단추도 보이게 키우고, 큰 그림은 칸에 맞게 줄인다.
  const zoom = Math.min(
    220 / (w * 2),
    110 / (h * 1.5),
    Math.max(w, h) > 64 ? 1 : 4,
  );
  const edges = slice && [slice.top, slice.right, slice.bottom, slice.left];
  return (
    <Dialog title="늘어나는 부분 정하기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>
          버튼이나 창을 게임에서 크게 늘려도 모서리가 뭉개지지 않게 합니다.
          모서리 장식이 선 바깥에 오게 맞추세요. 처음 값은 그림을 보고
          짐작했습니다.
        </p>
        <div className="grid grid-cols-2 items-center gap-4">
          <svg
            viewBox={`0 0 ${w} ${h}`}
            className="checker max-h-48 w-full"
            role="img"
            aria-label="늘어나는 부분"
          >
            <image href={url} width={w} height={h} className="pixels" />
            {slice && (
              <path
                d={`M${slice.left} 0V${h}M${w - slice.right} 0V${h}M0 ${slice.top}H${w}M0 ${h - slice.bottom}H${w}`}
                className="fill-none stroke-key"
                strokeWidth={Math.max(w, h) / 200}
              />
            )}
          </svg>
          <div className="checker grid h-48 place-items-center">
            {edges && !problem && (
              <div
                role="img"
                aria-label="크게 늘린 모습"
                className="pixels box-border"
                style={{
                  width: w * 2 * zoom,
                  height: h * 1.5 * zoom,
                  borderStyle: "solid",
                  borderWidth: edges.map((n) => `${n * zoom}px`).join(" "),
                  borderImage: `url("${url}") ${edges.join(" ")} fill stretch`,
                }}
              />
            )}
          </div>
          <p className="text-center text-soft">선 안쪽만 늘어납니다</p>
          <p className="text-center text-soft">게임에서 늘렸을 때</p>
        </div>
        {slice && (
          <div className="grid grid-cols-4 gap-3">
            {(Object.keys(EDGES) as (keyof NineSlice)[]).map((key) => (
              <TextField
                key={key}
                label={EDGES[key]}
                type="number"
                value={String(slice[key])}
                onChange={(s) =>
                  setEdited({
                    ...slice,
                    [key]: Math.max(0, Math.trunc(Number(s)) || 0),
                  })
                }
              />
            ))}
          </div>
        )}
        {problem && <p className="text-bad">{problem}</p>}
        <ErrorBox error={error ?? guess.error} />
        <button
          type="button"
          className="btn btn-go"
          disabled={working || !slice || problem !== null}
          onClick={() =>
            slice && start(() => ipc.nineSlice(project.id, revision.id, slice))
          }
        >
          이대로 정하기
        </button>
      </div>
    </Dialog>
  );
}
