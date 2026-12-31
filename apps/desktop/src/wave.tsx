// 소리의 모양을 그리고 고른 부분을 틀어 준다.
import { useQuery } from "@tanstack/react-query";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Revision } from "./bindings/Revision";
import type { SoundEdit } from "./bindings/SoundEdit";
import { soundUrl } from "./ipc";
import { peaksOf } from "./logic";

const COLUMNS = 600;
/** 이보다 길면 메모리를 아끼려고 성기게 푼다. 모양은 같지만 탁하게 들린다. */
const LONG_MS = 5 * 60_000;

export const channelsOf = (b: AudioBuffer) =>
  Array.from({ length: b.numberOfChannels }, (_, i) => b.getChannelData(i));

/** 화면에서 푼 소리. 표본율을 파일에 맞춰야 반복할 때 이음매가 생기지 않는다. */
export const useDecoded = ({ id, audio }: Revision) =>
  useQuery({
    queryKey: ["decoded", id],
    queryFn: async () => {
      const sent = await fetch(soundUrl(id));
      const own = Math.min(
        96_000,
        Math.max(8000, audio?.sample_rate ?? 44_100),
      );
      const rate = (audio?.duration_ms ?? 0) > LONG_MS ? 8000 : own;
      const context = new OfflineAudioContext(1, 1, rate);
      return context.decodeAudioData(await sent.arrayBuffer());
    },
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
    retry: false,
    structuralSharing: false,
  });

/** 고친 대로 틀어 본다. 크기는 맞추지 않는다. `at`은 지금 들리는 자리(ms)이고, 틀지 않으면 없다. */
export function usePlay(buffer: AudioBuffer | undefined) {
  const [at, setAt] = useState<number | null>(null);
  const halt = useRef<(() => void) | null>(null);
  const stop = useCallback(() => halt.current?.(), []);
  useEffect(() => stop, [stop]);
  const play = (e: SoundEdit) => {
    stop();
    if (!buffer) return;
    const from = e.start_ms / 1000;
    const end = e.end_ms === null ? buffer.duration : e.end_ms / 1000;
    const long = end - (e.loop_ms ?? 0) / 1000 - from;
    const context = new AudioContext();
    const source = context.createBufferSource();
    const volume = context.createGain();
    source.connect(volume).connect(context.destination);
    source.buffer = buffer;
    const now = context.currentTime;
    if (e.fade_in_ms) {
      volume.gain.setValueAtTime(0, now);
      volume.gain.linearRampToValueAtTime(1, now + e.fade_in_ms / 1000);
    }
    if (e.fade_out_ms) {
      volume.gain.setValueAtTime(1, now + long - e.fade_out_ms / 1000);
      volume.gain.linearRampToValueAtTime(0, now + long);
    }
    if (e.loop_ms === null) source.start(now, from, long);
    else {
      source.loop = true;
      source.loopStart = from;
      source.loopEnd = from + long;
      source.start(now, from);
    }
    const timer = setInterval(
      () => setAt((from + ((context.currentTime - now) % long)) * 1000),
      40,
    );
    halt.current = () => {
      halt.current = null;
      clearInterval(timer);
      source.onended = null;
      void context.close();
      setAt(null);
    };
    source.onended = halt.current;
    setAt(e.start_ms);
  };
  return { at, play, stop };
}

/** `from`과 `to`(ms) 바깥은 어둡게 보인다. */
export function Wave(props: {
  buffer: AudioBuffer;
  from?: number;
  to?: number;
  at: number | null;
  children?: ReactNode;
}) {
  const { buffer, at } = props;
  const all = buffer.duration * 1000;
  const line = useMemo(
    () =>
      peaksOf(channelsOf(buffer), COLUMNS)
        .map((p, x) => `M${x + 0.5} ${1 - Math.max(p, 0.01)}V${1 + p}`)
        .join(""),
    [buffer],
  );
  const part = (ms: number) => `${Math.min(100, (ms / all) * 100)}%`;
  return (
    <div className="relative h-24 rounded-md border border-line bg-ground">
      <div className="absolute inset-x-1 inset-y-2">
        <svg
          viewBox={`0 0 ${COLUMNS} 2`}
          preserveAspectRatio="none"
          className="size-full"
          role="img"
          aria-label="소리의 모양"
        >
          <path d={line} className="fill-none stroke-mid" />
        </svg>
        <div
          className="absolute inset-y-0 left-0 bg-ground/75"
          style={{ width: part(props.from ?? 0) }}
        />
        <div
          className="absolute inset-y-0 right-0 bg-ground/75"
          style={{ left: part(props.to ?? all) }}
        />
        {at !== null && (
          <div
            className="absolute inset-y-0 w-0.5 bg-good"
            style={{ left: part(at) }}
          />
        )}
      </div>
      {props.children}
    </div>
  );
}
