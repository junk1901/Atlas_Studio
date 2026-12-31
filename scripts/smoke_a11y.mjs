// 새 프로젝트부터 내보내기까지 키보드만으로 하면서 초점을 따라간다 (TC-M24-08).
// 사용법: node scripts/smoke_a11y.mjs [실행 파일]
import { mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { check, png, sleep, withApp } from "./app_driver.mjs";

await withApp(9338, async ({ temp, send, run, shot, pick, problems }) => {
  await send("Emulation.setFocusEmulationEnabled", { enabled: true });
  await run(`
    window.nameOf = (el) => (el.ariaLabel || el.labels?.[0]?.innerText || el.innerText || el.tagName).trim().split("\\n")[0];
    window.focused = () => {
      const el = document.activeElement; if (!el || el === document.body) return { name: "", ring: true, body: true };
      const at = el.getAttribute("aria-activedescendant"); const drawn = (at && document.getElementById(at)) || el; const s = getComputedStyle(drawn);
      return { name: nameOf(el), tag: el.tagName, option: at && document.getElementById(at)?.innerText, ring: s.outlineStyle !== "none" && parseFloat(s.outlineWidth) > 0, dialog: !!el.closest("dialog") };
    };`);

  const KEYS = { Tab: 9, Enter: 13, " ": 32, Escape: 27 };
  const key = async (name) => {
    const base = { key: name, code: name === " " ? "Space" : name, windowsVirtualKeyCode: KEYS[name] };
    await send("Input.dispatchKeyEvent", { type: "keyDown", ...base, ...(name === "Enter" ? { text: "\r" } : name === " " ? { text: " " } : {}) });
    await send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  };
  const rings = [];
  const steps = {};
  /** Tab으로 이름이 `name`인 것까지 간다. */
  const to = async (name) => {
    const passed = [];
    for (let i = 0; i < 90; i++) {
      const f = await run("return focused()");
      if (i && !f.ring) rings.push(f.name || f.tag);
      if (f.name === name) { steps[name] = i; return; }
      passed.push(f.name);
      await key("Tab");
    }
    throw new Error(`Tab으로 "${name}"에 가지 못했습니다: ${passed.slice(0, 40).join(" > ")}`);
  };
  const enter = async (name) => { await to(name); await key("Enter"); };
  const type = async (name, text) => { await to(name); await send("Input.insertText", { text }); };

  // 키보드만으로 새 프로젝트부터 내보내기까지. `at`은 화면이 바뀐 뒤 초점이 있는 곳이다.
  const file = join(temp, "나무.png");
  writeFileSync(file, png(96));
  const out = join(temp, "내보낸 곳");
  mkdirSync(out);
  const at = [];
  const lands = async (what, name) => {
    let f;
    for (let i = 0; i < 40; i++) {
      f = await run("return focused()");
      if (f.name === name || f.option?.includes(name)) break;
      await sleep(100);
    }
    if (f.name !== name && !f.option?.includes(name)) at.push(`${what}: ${f.body ? "없음" : f.name}, 바란 곳 ${name}`);
  };
  await run(`await press("처음으로"); document.activeElement.blur()`);
  await enter("새 프로젝트");
  await lands("창을 열면", "닫기");
  await key("Escape");
  await lands("Esc로 닫으면", "새 프로젝트");
  await run(`await wait("닫힘", () => !document.querySelector("dialog"))`);
  await enter("새 프로젝트");
  await type("프로젝트 이름", "키보드");
  await enter("프로젝트 만들기");
  await run(`await wait("새 프로젝트", () => document.querySelector("header select").selectedOptions[0].text === "키보드"); await see("규격 정하기")`);
  await lands("창에서 만들면", "새 프로젝트");
  await enter("규격 정하기");
  await enter("이 규격 쓰기");
  await run(`await see("128 × 128")`);
  await lands("규격을 정하면", "규격 바꾸기");
  pick(file);
  await enter("파일 가져오기");
  await lands("가져오기로 가면", "파일 1개");
  await enter("1개 가져오기");
  await run(`await heading("나무")`);
  await lands("가져오면", "나무");
  await run(`await wait("만들 수 있음", () => button("도트 그림 만들기"))`);
  await enter("도트 그림 만들기");
  await run(`await see("이 그림을 쓸까요?")`);
  await lands("그림을 만들면", "이 그림을 쓸까요?");
  const news = await run(`return document.querySelector("main [aria-live]").innerText`);
  check("작업이 끝나면 화면 낭독기에 알린다", news.includes("완료"), news);
  await shot("a11y-키보드-확인");
  for (const [i, name] of [[1, "중간"], [2, "밝은"], [0, "어두운"]]) {
    await run(`all("[data-chip]")[${i}].click()`);
    await shot(`a11y-${name} 바탕`);
  }
  await enter("이 그림 쓰기");
  await run(`await see("쓰기로 했습니다")`);
  await lands("쓰기로 하면", "이 그림을 쓰기로 했습니다");
  await enter("목록");
  await lands("목록으로 돌아오면", "나무");
  await key(" ");
  await run(`await see("1개 선택")`);
  await enter("1개 내보내기");
  await lands("내보내기로 가면", "게임으로 내보내기");
  pick(out);
  await enter("내보낼 폴더 고르기");
  await run(`await see("이 게임으로 돈을 버나요?")`);
  await lands("폴더를 고르면", "폴더 바꾸기");
  await enter("아니요, 취미나 연습입니다");
  await run(`await wait("내보낼 수 있음", () => button("1개 내보내기"))`);
  await enter("1개 내보내기");
  await run(`await see("폴더로 내보냈습니다")`);
  await shot("a11y-키보드-내보내기");
  check("키보드만으로 새 프로젝트부터 내보내기까지 한다", readdirSync(out, { recursive: true }).some((f) => String(f).endsWith(".png")), readdirSync(out));
  check("화면과 창이 바뀌어도 초점을 잃지 않는다", at.length === 0, at);
  check("키보드로 간 곳이 모두 테두리로 보인다", rings.length === 0, [...new Set(rings)]);
  console.log("Tab을 누른 횟수", JSON.stringify(steps));
  check("화면 오류가 없다", problems.length === 0, problems);
});
