// 폰트로 글자를 써 본다.
import { useEffect, useState } from "react";
import type { FontInfo } from "./bindings/FontInfo";
import { modelUrl } from "./ipc";
import { fontFacts } from "./logic";
import { StageChips } from "./ui";

const LATIN = "The quick brown fox\n0123456789 !?";
const KOREAN = `다람쥐 헌 쳇바퀴에 타고파\n${LATIN}`;

export function FontView(props: { revisionId: string; font: FontInfo }) {
  const { revisionId, font } = props;
  const [text, setText] = useState(font.hangul ? KOREAN : LATIN);
  const [state, setState] = useState<"loading" | "ready" | "broken">("loading");
  const family = `f${revisionId}`;
  useEffect(() => {
    let face: FontFace | null = null;
    let here = true;
    fetch(modelUrl(revisionId))
      .then((r) => r.arrayBuffer())
      .then((bytes) => new FontFace(family, bytes).load())
      .then((made) => {
        if (!here) return;
        face = made;
        document.fonts.add(made);
        setState("ready");
      })
      .catch(() => here && setState("broken"));
    return () => {
      here = false;
      if (face) document.fonts.delete(face);
    };
  }, [revisionId, family]);
  const facts = Object.fromEntries(fontFacts(font));
  return (
    <div className="grid size-full grid-rows-[minmax(0,1fr)_auto] gap-3 p-6 pb-20">
      {state === "broken" ? (
        <p className="m-auto text-center">
          이 폰트로 글자를 그리지 못했습니다. 게임에서도 보이지 않을 수
          있습니다.
        </p>
      ) : (
        <textarea
          aria-label="써 볼 글자"
          className="size-full resize-none bg-transparent text-4xl/normal outline-none"
          style={{ fontFamily: state === "ready" ? family : undefined }}
          spellCheck={false}
          value={state === "ready" ? text : ""}
          onChange={(e) => setText(e.target.value)}
        />
      )}
      <div className="flex items-end justify-between gap-3">
        <p className="float">
          글자를 눌러 고쳐 쓸 수 있습니다. 폰트에 없는 글자는 다른 글씨로
          보입니다. 한글 {facts.한글}. 게임에 넣기 {facts["게임에 넣기"]}.
        </p>
        <StageChips />
      </div>
    </div>
  );
}
