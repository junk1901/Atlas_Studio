// 소리를 듣고, 고치고, OGG로 바꾼다.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { AppError } from "./bindings/AppError";
import type { AssetRow } from "./bindings/AssetRow";
import type { Project } from "./bindings/Project";
import type { Recipe } from "./bindings/Recipe";
import type { Revision } from "./bindings/Revision";
import type { SoundEdit } from "./bindings/SoundEdit";
import { useAction, useRevisionJob } from "./data";
import { ipc, soundUrl } from "./ipc";
import {
  audioText,
  editText,
  fileSize,
  loudPart,
  overlap,
  REPEAT,
  type Repeat,
  repeatOf,
  soundProblem,
} from "./logic";
import { Back, Choice, Dialog, Dock, ErrorBox, TextField } from "./ui";
import { channelsOf, useDecoded, usePlay, Wave } from "./wave";

/** Vorbis 품질. 0부터 10까지 가운데 차이를 알 수 있는 것만 고르게 한다. */
const QUALITY = { "2": "작은 용량", "5": "보통", "8": "좋은 음질" };
/** 맞출 크기(LUFS). 배경 음악은 효과음보다 작아야 묻히지 않는다. */
const LOUDNESS = {
  "": "원본 그대로",
  "-24": "작게 (배경 음악)",
  "-18": "보통 (효과음)",
  "-14": "크게 (꼭 들려야 하는 소리)",
};
const KEEP: SoundEdit = {
  start_ms: 0,
  end_ms: null,
  fade_in_ms: 0,
  fade_out_ms: 0,
  loudness: null,
  loop_ms: null,
};
/** 끝과 시작 사이에 남기는 가장 짧은 소리. */
const LEAST = 50;

/** 이미 압축된 소리를 다시 압축할 때 알릴 것. */
const LOSS =
  "MP3, M4A, OGG는 이미 압축된 소리라 다시 바꾸면 음질이 조금 더 떨어집니다. WAV나 FLAC 원본이 있으면 그것을 쓰세요.";
const lossy = (format: string) => !["wav", "flac"].includes(format);

const encoded = (recipe: Recipe | null | undefined) => {
  const node = recipe?.nodes[0];
  return node?.type === "ogg_encode" ? node.params : null;
};

/** 크기와 품질을 고르는 칸. FFmpeg가 없으면 설정으로 안내한다. */
function useSoundChoice(
  loss: boolean,
  error: AppError | null,
  made?: Recipe | null,
) {
  const was = encoded(made);
  const [quality, setQuality] = useState(String(was?.quality ?? 5));
  const [loudness, setLoudness] = useState(String(was?.edit?.loudness ?? ""));
  const { data } = useQuery({
    queryKey: ["settings"],
    queryFn: ipc.settingsGet,
  });
  const ready = data?.tools.some((t) => t.kind === "ffmpeg" && !t.problem);
  return {
    ready,
    quality: Number(quality),
    loudness: loudness === "" ? null : Number(loudness),
    fields: (
      <>
        <Choice
          label="소리 크기"
          value={loudness}
          options={LOUDNESS}
          onChange={setLoudness}
        />
        <Choice
          label="품질"
          value={quality}
          options={QUALITY}
          onChange={setQuality}
        />
      </>
    ),
    notes: (
      <>
        {loss && <p className="text-soft">{LOSS}</p>}
        {data && !ready && (
          <p className="text-bad">쓰려면 설정에서 FFmpeg를 먼저 골라 주세요.</p>
        )}
        <ErrorBox error={error} />
      </>
    ),
  };
}

/** 원본이나 결과를 들어 본다. `bare`면 파형을 아래 칸에서 그린다. */
export function SoundView(props: { revision: Revision; bare: boolean }) {
  const { revision, bare } = props;
  const { audio } = revision;
  const { data: buffer } = useDecoded(revision);
  const { at, play, stop } = usePlay(buffer);
  const edit = encoded(revision.recipe)?.edit;
  const looped = (edit?.loop_ms ?? null) !== null;
  return (
    <section className="panel space-y-2">
      <h2>{revision.file_name}</h2>
      {!bare && buffer && <Wave buffer={buffer} at={at} />}
      {/* biome-ignore lint/a11y/useMediaCaption: 게임에 쓸 효과음과 음악이라 자막이 없다 */}
      <audio
        key={revision.id}
        controls
        className="w-full"
        src={soundUrl(revision.id)}
        onPlay={stop}
      />
      <div className="flex items-center justify-between gap-3">
        <p>
          {audio
            ? audioText(audio)
            : "FFmpeg로 읽지 못해 길이와 채널 수를 모릅니다"}
          , {fileSize(revision.size)}
          {edit && <span className="block text-soft">{editText(edit)}</span>}
        </p>
        {looped && !bare && (
          <button
            type="button"
            className="btn"
            disabled={!buffer}
            onClick={() =>
              at === null ? play({ ...KEEP, loop_ms: 0 }) : stop()
            }
          >
            {at === null ? "반복해서 듣기" : "멈추기"}
          </button>
        )}
      </div>
    </section>
  );
}

/** 초로 적는 칸. 적는 도중의 "0."을 지우지 않는다. */
function Seconds(props: {
  label: string;
  ms: number;
  onChange: (ms: number) => void;
}) {
  const [text, setText] = useState("");
  const read = (s: string) => Math.max(0, Math.round(Number(s) * 1000) || 0);
  return (
    <TextField
      label={props.label}
      type="number"
      value={read(text) === props.ms && text ? text : String(props.ms / 1000)}
      onChange={(s) => {
        setText(s);
        props.onChange(read(s));
      }}
    />
  );
}

export function OggPanel(props: {
  project: Project;
  original: Revision;
  /** 고쳐서 다시 만들 때, 앞에서 만든 방법. */
  made: Recipe | null;
  onSaved: (revisionId: string) => void;
  back: (() => void) | undefined;
}) {
  const { project, original, onSaved } = props;
  const { working, error, start } = useRevisionJob(onSaved);
  const { ready, quality, loudness, fields, notes } = useSoundChoice(
    lossy(original.format),
    error,
    props.made,
  );
  const was = encoded(props.made)?.edit ?? KEEP;
  const [edit, setEdit] = useState(was);
  const [repeat, setRepeat] = useState<Repeat>(repeatOf(was.loop_ms));
  const { data: buffer, isError } = useDecoded(original);
  const { at, play, stop } = usePlay(buffer);
  const all =
    original.audio?.duration_ms ?? Math.floor((buffer?.duration ?? 0) * 1000);
  const [from, to] = [edit.start_ms, edit.end_ms ?? all];
  const change = (more: Partial<SoundEdit>) => {
    stop();
    setEdit({ ...edit, ...more });
  };
  const cut = (ms: number) => change({ end_ms: ms === all ? null : ms });
  // 반복하는 소리는 처음과 끝이 이어져야 한다.
  const whole: SoundEdit =
    repeat === "none"
      ? { ...edit, loudness, loop_ms: null }
      : {
          ...edit,
          loudness,
          fade_in_ms: 0,
          fade_out_ms: 0,
          loop_ms: overlap(repeat, to - from),
        };
  const problem = all > 0 ? soundProblem(whole, all) : null;
  const loud = buffer && loudPart(channelsOf(buffer), buffer.sampleRate);
  const quiet =
    loud && (loud[0] > from + 20 || Math.min(loud[1], all) < to - 20);
  return (
    <Dock
      title="게임에 쓸 OGG로 바꿀까요?"
      about="필요하면 자르거나 크기를 맞추세요. 원본은 그대로 두고 새 결과를 만듭니다."
      actions={
        <>
          <button
            type="button"
            className="btn btn-go btn-big"
            disabled={working || !ready || problem !== null}
            onClick={() => {
              stop();
              start(() =>
                ipc.soundOgg(project.id, [original.id], quality, whole),
              );
            }}
          >
            {working ? "바꾸는 중" : "OGG로 바꾸기"}
          </button>
          <Back back={props.back} />
        </>
      }
    >
      {isError && (
        <p className="text-soft">
          이 소리는 모양을 그리지 못했습니다. 바꾸는 것은 할 수 있습니다.
        </p>
      )}
      {buffer && all > 0 && (
        <>
          <Wave buffer={buffer} from={from} to={to} at={at}>
            <input
              type="range"
              className="trim"
              aria-label="시작 자리"
              max={all}
              step={10}
              value={from}
              onChange={(e) =>
                change({
                  start_ms: Math.max(
                    0,
                    Math.min(Number(e.target.value), to - LEAST),
                  ),
                })
              }
            />
            <input
              type="range"
              className="trim"
              aria-label="끝 자리"
              max={all}
              step="any"
              value={to}
              onChange={(e) =>
                cut(
                  Math.min(
                    all,
                    Math.max(Math.round(Number(e.target.value)), from + LEAST),
                  ),
                )
              }
            />
          </Wave>
          <div className="flex flex-wrap items-end gap-2">
            <button
              type="button"
              className="btn"
              disabled={problem !== null}
              onClick={() => (at === null ? play(whole) : stop())}
            >
              {at === null ? "고른 부분 듣기" : "멈추기"}
            </button>
            <button
              type="button"
              className="btn"
              disabled={!quiet}
              onClick={() =>
                loud &&
                change({
                  start_ms: loud[0],
                  end_ms: loud[1] < all ? loud[1] : null,
                })
              }
            >
              앞뒤 조용한 곳 빼기
            </button>
          </div>
        </>
      )}
      <div className="grid grid-cols-3 gap-3">
        <Seconds
          label="시작(초)"
          ms={from}
          onChange={(start_ms) => change({ start_ms })}
        />
        <Seconds label="끝(초)" ms={to} onChange={cut} />
        <Choice
          label="반복"
          value={repeat}
          options={REPEAT}
          onChange={(next) => {
            stop();
            setRepeat(next);
          }}
        />
        {fields}
      </div>
      {repeat === "none" && (
        <details open={was.fade_in_ms + was.fade_out_ms > 0}>
          <summary>서서히 커지고 작아지게 하기</summary>
          <div className="grid grid-cols-3 gap-3 pt-2">
            <Seconds
              label="커지는 시간(초)"
              ms={edit.fade_in_ms}
              onChange={(fade_in_ms) => change({ fade_in_ms })}
            />
            <Seconds
              label="작아지는 시간(초)"
              ms={edit.fade_out_ms}
              onChange={(fade_out_ms) => change({ fade_out_ms })}
            />
          </div>
        </details>
      )}
      {problem && <p className="text-bad">{problem}</p>}
      {notes}
    </Dock>
  );
}

/** 고른 소리를 한꺼번에 바꾼다. 이미 바꾼 것도 원본에서 다시 만든다. */
export function OggDialog(props: {
  project: Project;
  rows: AssetRow[];
  onClose: () => void;
  onStarted: () => void;
}) {
  const { project, rows } = props;
  const { busy, error, run } = useAction();
  const { ready, quality, loudness, fields, notes } = useSoundChoice(
    rows.some((r) => lossy(r.format)),
    error,
  );
  return (
    <Dialog title="OGG로 바꾸기" onClose={props.onClose}>
      <div className="space-y-4">
        <p>
          소리 {rows.length}개의 원본에서 새 결과를 만듭니다. 전에 자르거나
          반복하게 한 것은 이어지지 않습니다.
        </p>
        <p className="text-soft">
          소리마다 크기가 들쭉날쭉하면 “소리 크기”를 하나로 고르세요.
        </p>
        <div className="grid grid-cols-2 gap-3">{fields}</div>
        {notes}
        <button
          type="button"
          className="btn btn-go"
          disabled={busy || !ready}
          onClick={() =>
            run(async () => {
              const ids = rows.map((r) => r.base_id);
              await ipc.soundOgg(project.id, ids, quality, {
                ...KEEP,
                loudness,
              });
              props.onStarted();
            })
          }
        >
          OGG로 바꾸기
        </button>
      </div>
    </Dialog>
  );
}
