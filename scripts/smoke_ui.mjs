// 빌드한 앱의 화면을 사람처럼 눌러 가져오기부터 내보내기까지 확인한다.
// 사용법: node scripts/smoke_ui.mjs [실행 파일]
// 먼저 실행: npm --prefix apps/desktop run build
//           cargo build -p asset-studio --features tauri/custom-protocol
// STUDIO_SHOTS에 폴더를 주면 화면 사진을 남긴다.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, join } from "node:path";
import { check, png, sleep, withApp } from "./app_driver.mjs";

// 유료 서비스인 척하는 서버. 응답은 공식 문서의 예시를 따른다.
const orders = { free: 0, paid: 0, pixellab: 0 };
const fake = createServer(async (q, a) => {
  let body = "";
  for await (const part of q) body += part;
  const reply = (v) => a.end(JSON.stringify(v));
  if (q.url === "/balance") return reply({ credits: { type: "usd", usd: 0 }, subscription: { type: "generations", status: "trial", generations: 40, total: 40 } });
  if (q.url.startsWith("/background-jobs/")) return reply({ id: "t2", status: "completed", usage: { type: "generations", generations: 1 }, last_response: { image: { type: "base64", base64: png(48).toString("base64") } } });
  if (q.url === "/create-image-pixflux-background") {
    orders.pixellab++;
    return reply({ background_job_id: "t2", status: "processing" });
  }
  if (q.method === "GET") return reply({ status: "succeeded", result: { balance_cost: 0.05, model: "rd_lite", remaining_balance: 9.45, base64_images: [png(32).toString("base64")] } });
  if (JSON.parse(body).check_cost) {
    orders.free++;
    return reply({ balance_cost: 0.05, model: "check_cost", base64_images: [], remaining_balance: 9.5 });
  }
  orders.paid++;
  reply({ status: "accepted", task_id: "t1" });
});
await new Promise((r) => fake.listen(0, "127.0.0.1", r));

await withApp(9334, async ({ temp, send, run, shot, pick, problems, library, exe }) => {
  const key = async (name, code) => {
    for (const type of ["keyDown", "keyUp"])
      await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: code });
  };

  // 홈
  // 인터넷이 끊겨도 앱 안의 목록은 나온다 (판단 157).
  await run(`window.dispatchEvent(new Event("offline")); await fill("프로젝트", "시험"); await see("마음에 드는지 봐 주세요, 2개"); window.dispatchEvent(new Event("online"))`);
  check("처음 화면에 확인할 개수가 보인다", true);
  await shot("home");

  // 1만 건 목록 (TC-M03-01). 예제는 네 개 가운데 하나를 타일로 만든다.
  await run(`await fill("프로젝트", "대량 목록"); await see("출처를 확인할 에셋"); await press("확인 안 됨 10,000개 보기"); await heading("에셋 10,000개"); await see("조건 지우기"); await press("조건 지우기")`);
  check("1만 건 목록이 열린다", true);
  check("보이는 줄만 그린다", (await run(`await tile("대량"); return all('[role="option"]').length`)) < 200);
  await run(`await press("타일"); await heading("에셋 2,500개")`);
  check("TC-M03-01 필터 결과 수가 맞다", true);
  await run(`await fill("이름이나 태그 찾기", "대량 0123"); await heading("에셋 2개"); await see("대량 01232"); await fill("이름이나 태그 찾기", ""); await heading("에셋 2,500개")`);
  check("1만 건에서 글자로 찾는다", true);
  await run(`(await tile("대량")).parentElement.parentElement.focus()`);
  await key("End", 35);
  const end = await run(`return (await wait("마지막 에셋", () => {
    const id = document.querySelector('[role="listbox"]').getAttribute("aria-activedescendant");
    return id && document.getElementById(id);
  })).innerText`);
  // 목록은 최근 것부터이므로 마지막은 가장 먼저 만든 타일이다.
  check("End 키로 마지막 에셋까지 간다", end.includes("대량 00000"), end);
  await key("Enter", 13);
  await run(`await heading("대량 00000"); await press("목록"); await heading("에셋 2,500개"); await tile("대량 00000")`);
  check("상세에서 돌아오면 필터와 자리가 그대로다", true);
  await run(`await press("조건 지우기"); await heading("에셋 10,000개")`);
  await run(`await mark("대량"); await see("1개 선택")`);
  await shot("library-10000");

  // 여러 에셋의 출처를 한 번에. 예제에는 제작자가 없어 상업용으로 쓸 수 없다.
  await run(`await fill("프로젝트", "시험"); await press("모든 에셋"); await openTile("예제 2"); await openSide("정보와 출처"); await see("상업용으로 내보낼 수 없음"); await press("팔레트"); await heading("팔레트"); await press("목록")`);
  check("권리를 막는 다른 에셋으로 갈 수 있다", true);
  await run(`await tile("예제 0"); const tiles = all('[role="option"]'); tiles[0].querySelector("[data-pick]").click();
    tiles.at(-1).dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    await see("4개 선택"); await press("출처 적기"); await tick("고른 4개"); await fill("얻은 방법", "직접 제작"); await fill("제작자", "시험하는 사람"); await press("저장"); await see("에셋 4개의 출처와 권리를 저장했습니다")`);
  check("고른 에셋의 출처를 한 번에 바꾼다", true);

  // 상세 (TC-M03-03)
  await run(`await openTile("예제 2"); await heading("예제 2"); await openSide("정보와 출처"); `);
  const row = await run(`
    const project = (await cmd("project_list")).find((p) => p.name === "시험");
    const page = await cmd("asset_list", { filter: { project_id: project.id, category: null, rights: null, state: null }, after: null });
    return cmd("asset_get", { id: page.rows.find((r) => r.name === "예제 2").id });`);
  const [made, original] = row.revisions;
  await run(`await see("상업용으로 쓸 수 있음")`);
  const text = await run(`return document.querySelector("main").innerText`);
  for (const [what, value] of [["원본 해시", original.hash], ["원본 리비전", "원본\n"], ["결과 리비전", "2번 결과"], ["출처", "직접 제작, 제작자"], ["권리", "확인됨"]])
    check(`TC-M03-03 상세에 ${what}가 있다`, text.includes(value), text);
  check("결과의 기준점이 보인다", await run(`return !!document.querySelector('[title="기준점 (64, 116)"]')`));
  await shot("asset-side");

  // 픽셀 차이 (TC-M21-03)
  const { stats } = await run(`return cmd("revision_compare", { a: "${original.id}", b: "${made.id}" })`);
  const shown = await run(`await press("차이만"); return Number((await wait("차이 수", () => document.querySelector("[data-changed]"))).dataset.changed)`);
  check("TC-M21-03 화면의 차이 수가 엔진 계산과 같다", shown === stats.changed && shown > 0, { shown, stats });
  const mask = await run(`return wait("차이 그림", () => { const i = document.querySelector('img[alt="달라진 픽셀의 위치"]'); return i?.complete && [i.naturalWidth, i.naturalHeight]; })`);
  check("달라진 위치가 그림으로 보인다", mask[0] > 0, mask);
  await shot("asset-diff");
  await run(`await press("겹쳐 보기")`);
  await shot("asset-over");
  await run(`await press("나란히")`);

  // 가짜 도트 격자 맞추기 (REQ-M06-03). 예제는 격자가 없는 그림이라 칸 크기를 직접 적어야 한다.
  await run(`await press("고치기"); await openSide("자세한 설정"); await tick("가짜 도트"); await press("미리보기"); await see("격자를 뚜렷하게 찾지 못했습니다"); await see("후보 없음")`);
  check("격자가 없으면 이유를 보여 준다", true);
  await shot("snap");
  // 미리보기를 켜 두면 설정을 바꿀 때마다 다시 그린다.
  await run(`const src = () => document.querySelector('img[alt^="미리보기(저장 안 됨)"]')?.src;
    window.renewed = async (act) => { const old = src(); await act(); await wait("새 미리보기", () => src() && src() !== old); };
    await fill("칸 크기 (비우면 자동)", "2.5"); await press("미리보기"); await see("미리보기(저장 안 됨)"); await renewed(() => tick("가짜 도트"))`);
  check("칸 크기를 직접 적으면 맞춘다", true);
  await run(`await renewed(() => fill("줄이는 방법", "가장 많은 색 (점이 덜 남음)"))`);
  check("가장 많은 색으로 줄인 미리보기가 보인다", true);
  await shot("mode");
  await run(`await renewed(() => fill("줄이는 방법", "얼굴용 (눈과 입이 덜 사라짐)"))`);
  check("얼굴용으로 줄인 미리보기가 보인다", true);
  await shot("face");
  await run(`await renewed(() => fill("줄이는 방법", "대비 살리기 (가는 윤곽선 유지)"))`);
  check("대비를 살려 줄인 미리보기가 보인다", true);
  await shot("contrast");
  await run(`await renewed(() => fill("줄이는 방법", "가장 가까운 픽셀 (빠름)"))`);

  // 미리보기와 새 결과
  await run(`await renewed(() => fill("투명도 임계값", "200"))`);
  check("미리보기는 리비전을 만들지 않는다", (await run(`return (await cmd("asset_get", { id: "${row.row.id}" })).revisions.length`)) === 2);
  await run(`await press("도트 그림 만들기"); await see("3번 결과"); await wait("새 결과 선택", () => all('[aria-label="만든 결과"] button[aria-pressed]').at(-1).ariaPressed === "true")`);
  check("새 결과가 저장되고 바로 보인다", true);
  // 저장하지 않은 미리보기를 보면서 저장된 그림을 승인하면 안 된다. 돌아온 뒤에 늦게 온 것도 버린다.
  const ghosts = await run(`const ghost = () => !!document.querySelector('img[alt^="미리보기(저장 안 됨)"]'); const left = [];
    await press("고치기"); await press("미리보기"); await see("미리보기(저장 안 됨)"); await press("돌아가기"); await see("이 그림을 쓸까요?"); left.push(ghost());
    await press("고치기"); if (button("미리보기 끄기")) await press("미리보기 끄기"); await press("미리보기"); await press("돌아가기"); await see("이 그림을 쓸까요?"); await new Promise((r) => setTimeout(r, 1500)); left.push(ghost()); return left`);
  check("승인할 때는 미리보기가 아니라 저장된 그림이 보인다", ghosts.join() === "false,false", ghosts);

  // 확인하고 쓰기로 정한다. 확인할 것은 예제 1의 결과와 예제 2의 새 결과다.
  await run(`await press("처음으로"); await press("하나씩 확인하기"); await see("확인 1 / 2"); await see("이 그림을 쓸까요?")`);
  await shot("review");
  await run(`const first = document.querySelector("h1").textContent;
    await press("이 그림 쓰기"); await see("확인 2 / 2"); await see("쓰기로 했습니다");
    await press("이 그림 쓰기"); await heading("지금 할 일"); await see("게임으로 보낼 준비가 됐어요, 2개"); await wait("확인할 것이 없음", () => !document.body.textContent.includes("마음에 드는지 봐 주세요"))`);
  check("쓰기로 하면 다음 에셋으로 넘어가고 끝나면 처음 화면으로 간다", true);

  // 내보내기
  const out = join(temp, "내보낸 곳");
  mkdirSync(out);
  pick(out);
  await run(`await press("내보내기"); await press("내보낼 폴더 고르기"); await wait("줄", () => all("tbody tr").length === 2)`);
  await run(`await see("Godot 장면 파일도 함께 둡니다"); await fill("예제 1 파일 이름", "../밖.png"); await see("쓸 수 없는 이름입니다")`);
  check("폴더 밖을 가리키는 이름은 막는다", await run(`return !button("2개 내보내기")`));
  await run(`await fill("예제 1 파일 이름", "영웅/걷기.png"); await press("2개 내보내기"); await see("폴더로 내보냈습니다")`);
  const files = readdirSync(out, { recursive: true }).map(String);
  check("고친 이름으로 파일이 생긴다", existsSync(join(out, "영웅", "걷기.png")), files);
  // 캐릭터는 Godot가 바로 여는 장면도 함께 나간다 (REQ-M23-04).
  const scene = join(out, "영웅", "걷기.tscn");
  check("TC-M23-04 그림 옆에 Godot 장면이 생긴다", existsSync(scene) && readFileSync(scene, "utf8").includes('path="걷기.png"'), files);
  const manifest = files.find((f) => f.endsWith(".json"));
  check("manifest가 함께 생긴다", manifest && readFileSync(join(out, manifest), "utf8").includes("걷기.png"), files);
  await run(`await see("저장함"); await press("처음으로"); await press("내보내기"); await see("폴더 바꾸기"); await fill("예제 1 파일 이름", "영웅/걷기.png"); await see("기존 파일")`);
  await run(`await wait("덮어쓰기 확인", () => all("label").some((l) => l.innerText.startsWith("기존 파일")))`);
  check("있는 파일은 확인해야 바꾼다", await run(`return !button("2개 내보내기")`));
  await shot("export");
  await run(`await tick("기존 파일"); await press("2개 내보내기"); await see("폴더로 내보냈습니다")`);
  check("확인하면 다시 내보낸다", true);
  await run(`await fill("쓸 게임 엔진", "Unity"); await see("Unity 설정 파일도 함께 둡니다"); await see("Assets 폴더에 넣고"); await fill("쓸 게임 엔진", "Godot"); await see("Godot 장면 파일도 함께 둡니다")`);
  check("TC-M23-05 엔진을 바꾸면 함께 둘 파일도 바뀐다", true);

  // 가져오기: 새 그림, 이미 있는 그림, 깨진 그림, 팔레트
  const file = (name, bytes) => (writeFileSync(join(temp, name), bytes), join(temp, name));
  const picture = png(200);
  pick(file("새 그림.png", picture), file("같은 그림.png", picture), file("깨짐.png", picture.subarray(0, 300)), file("색.hex", "ff0000\n00ff00\n"));
  await run(`await press("가져오기"); await press("파일 고르기"); await heading("파일 4개"); await press("4개 가져오기"); await press("모든 에셋 보기")`).catch(async (e) => {
    await shot("import-error");
    throw e;
  });
  await run(`await press("가져오기"); await see("실패")`);
  const results = await run(`return all("tbody tr").map((r) => r.cells[1].innerText)`);
  check("가져온 결과가 파일마다 보인다", results.join() === "등록됨. 변환 가능,이미 있음,실패,등록됨. 규격에서 쓸 수 있음", results);
  await shot("import");
  await run(`await press("작업"); await see("깨짐.png")`);
  check("작업 화면에 실패한 항목과 이유가 있다", await run(`return document.body.innerText.includes("손상되었습니다")`));
  await shot("jobs");

  // 출처가 없는 에셋: 승인은 되지만 상업용으로 못 내보낸다. 출처를 채우면 풀린다.
  await run(`await press("모든 에셋"); await mark("새 그림"); await press("도트로 바꾸기"); await see("1개를 도트로 바꿉니다");
    await wait("변환 끝", async () => all('[role="option"]').some((t) => t.innerText.includes("새 그림") && t.innerText.includes("확인 전")));
    await openTile("새 그림"); await heading("새 그림")`);
  await run(`await press("이 그림 쓰기"); await see("이 그림을 쓰기로 했습니다"); await press("목록"); await mark("새 그림"); await press("1개 내보내기"); await see("새 그림")`);
  pick(out);
  await run(`await press("처음으로"); await press("내보내기"); await see("이 게임으로 돈을 버나요?")`);
  await shot("export-blocked");
  check("권리를 모르는 에셋은 상업용으로 못 내보낸다", await run(`return !button("3개 내보내기")`));
  await run(`await press("아니요, 취미나 연습입니다"); await wait("풀림", () => button("3개 내보내기") || (!document.body.textContent.includes("돈을 버나요") && /기존 파일 \\d+개를 바꿉니다/.test(document.body.textContent))); await press("처음으로"); await press("내보내기"); await wait("기억한 용도", async () => (await control("용도")).value === "non_commercial")`);
  check("취미라고 답하면 바로 내보낼 수 있고 다음에도 기억한다", true);
  await run(`await fill("용도", "상업용"); await press("네, 출처를 채우겠습니다"); await fill("얻은 방법", "직접 제작"); await fill("제작자", "시험하는 사람")`);
  await shot("source-dialog");
  await run(`await press("저장"); await wait("풀림", () => button("3개 내보내기") || (!document.body.textContent.includes("돈을 버나요") && /기존 파일 \\d+개를 바꿉니다/.test(document.body.textContent))); await press("모든 에셋"); await openTile("새 그림"); await heading("새 그림"); await openSide("정보와 출처"); await see("상업용으로 쓸 수 있음")`);
  check("출처를 채우면 권리가 확인된다", true);

  // 시트로 묶기 (REQ-M12-01)
  await run(`await press("목록"); await press("모든 에셋"); await mark("예제 1"); await mark("예제 2"); await press("시트로 묶기"); await fill("새 에셋 이름", "예제 모음"); await fill("한 줄의 칸 수", "2")`);
  await shot("sheet-pack");
  await run(`await press("시트 만들기"); await see("시트로 묶습니다"); await openTile("예제 모음"); await heading("예제 모음"); await see("이 그림을 쓸까요?"); await press("고치기"); await openSide("자세한 설정"); await see("2개, 한 프레임 128 × 128")`);
  check("고른 그림을 시트 한 장으로 묶는다", true);
  await shot("sheet");
  // 다시 나누기 (REQ-M12-02)
  await run(`await press("다시 나누기"); await fill("줄마다 붙일 이름", "walk 북쪽 2"); await see("읽을 수 없습니다"); await fill("줄마다 붙일 이름", "walk N 2"); await see("2칸씩 1줄로 나눕니다")`);
  await shot("sheet-split");
  await run(`await press("나누기"); await see("walk_N: 1~2번")`);
  check("줄마다 이름을 붙여 프레임으로 나눈다", true);
  await run(`await press("도트 그림 만들기"); await see("3번 결과"); await see("이 그림을 쓸까요?"); await see("walk_N: 1~2번"); await press("시트 전체 보기"); await see("3번 결과 256 × 128")`);
  check("시트를 변환해도 프레임이 남는다", true);

  // 움직이는 그림 (REQ-M12-04)
  pick(join(process.cwd(), "tests/fixtures/anim/blink.gif"));
  // MCP로 만든 파일처럼 서비스 버튼으로 출처를 채워 가져온다 (TC-M18-12).
  await run(`await press("가져오기"); await press("PixelLab에서 만든 그림"); await fill("모델이나 버전", "create_character (MCP)"); await press("파일 고르기"); await press("1개 가져오기"); await heading("blink"); await press("모든 에셋")`);
  check("파일 하나만 가져오면 바로 열린다", true);
  await run(`await openTile("blink"); await heading("blink"); await openSide("정보와 출처"); await see("PixelLab, create_character (MCP)"); await see("https://www.pixellab.ai"); await openSide("자세한 설정"); await press("모든 프레임 펼치기"); await see("3개, 한 프레임 128 × 128"); await press("멈춤"); await see("다음 프레임")`);
  const frame = async () => {
    const box = await run(`const c = document.querySelector("canvas[aria-label]"); c.scrollIntoView({ block: "center" }); await new Promise((r) => setTimeout(r, 300)); const { x, y, width, height } = c.getBoundingClientRect(); return { x: x + scrollX, y: y + scrollY, width, height }`);
    return (await send("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 1 } })).data;
  };
  // 프레임은 큰 칸에 나오고, 화면 가득 볼 수 있다.
  const wide = await run(`return document.querySelector("canvas[aria-label]").getBoundingClientRect().width`);
  const full = await run(`return JSON.stringify(button("화면 가득 보기").getBoundingClientRect())`).then(JSON.parse);
  for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: full.x + 9, y: full.y + 9, button: "left", buttons: 1, clickCount: 1 });
  const filled = await run(`await wait("화면 가득", () => button("작게 보기")); await new Promise((r) => setTimeout(r, 500)); return { width: document.querySelector("canvas[aria-label]").getBoundingClientRect().width, box: document.querySelector("section[aria-label='움직이는 모습']").clientHeight - innerHeight }`);
  await shot("anim-full");
  await run(`await press("작게 보기"); await wait("돌아옴", () => !document.fullscreenElement)`);
  check("프레임을 큰 화면으로 본다", wide >= 256 && filled.width > wide && filled.box === 0, { wide, filled });
  // 전체 화면을 거절당해도 창 안을 채운다.
  const refused = await run(`const real = Element.prototype.requestFullscreen; Element.prototype.requestFullscreen = () => Promise.reject(new TypeError("not granted"));
    await press("화면 가득 보기"); await wait("창 가득", () => button("작게 보기")); await new Promise((r) => setTimeout(r, 300));
    const { width, height } = document.querySelector("section[aria-label='움직이는 모습']").getBoundingClientRect(); const fills = width === innerWidth && height === innerHeight;
    await press("작게 보기"); await wait("작게", () => button("화면 가득 보기")); Element.prototype.requestFullscreen = real; return fills`);
  check("전체 화면을 거절당해도 창을 가득 채운다", refused);
  const before = await frame();
  await run(`await press("다음 프레임")`);
  await sleep(200);
  check("움직이는 그림을 펼치고 프레임을 넘겨 본다", before !== (await frame()));
  await shot("anim");
  // 다듬기 (REQ-M06-05, 06)
  await run(`await openSide("자세한 설정"); await tick("외곽선 두르기"); await tick("혼자 있는 픽셀 없애기"); await tick("프레임 사이의 깜빡임 줄이기"); await press("미리보기")`);
  await sleep(1500);
  await shot("finish");
  await run(`await press("도트 그림 만들기"); await see("3번 결과")`);
  check("다듬는 단계를 켜고 저장한다", true);

  // ASE, PSD, SVG (REQ-M02-08, REQ-M05-05)
  const add = async (file, note) => {
    pick(join(process.cwd(), "tests/fixtures/layered", file));
    await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); ${note ? `await see("${note}"); await press("모든 에셋 보기")` : `await heading("${file.split(".")[0]}"); await press("모든 에셋")`}`);
  };
  await add("slime.aseprite");
  await run(`await openTile("slime"); await heading("slime"); await openSide("자세한 설정"); await press("모든 프레임 펼치기"); await see("4개, 한 프레임 64 × 64"); await see("walk: 3~4번")`);
  await shot("ase");
  check("ASE의 프레임과 태그를 시트로 펼친다", true);
  await add("ball.psd");
  await run(`await openTile("ball"); await heading("ball"); await see("64 × 64")`);
  await sleep(800);
  await shot("psd");
  check("PSD를 연다", true);
  await add("badge.svg", "never.png");
  await run(`await openTile("badge"); await heading("badge"); await openSide("자세한 설정"); await fill("긴 변(픽셀)", "300"); await press("이 크기로 그리기"); await see("300 × 300"); await see("SVG를 그린 그림에서")`);
  await sleep(800);
  await shot("svg");
  check("SVG를 고른 크기로 그린다", true);

  // 태그와 검색 (REQ-M03-02)
  await run(`await press("목록"); await mark("slime"); await mark("ball"); await see("2개 선택"); await press("태그"); await fill("붙일 태그", "한복, 밤 풍경"); await press("저장"); await see("에셋 2개의 태그를 바꿨습니다")`);
  await run(`await fill("이름이나 태그 찾기", "한복"); await heading("에셋 2개")`);
  await shot("search");
  await run(`await openTile("slime"); await heading("slime"); await openSide("정보와 출처"); await see("밤 풍경, 한복"); await press("목록"); await press("조건 지우기")`);
  check("태그를 붙이고 두 글자로 찾는다", true);

  // 설정과 외부 프로그램 (REQ-M18-01, REQ-M24-03). Aseprite 대신 시험용 실행 파일을 쓴다.
  execFileSync("cargo", ["build", "-q", "-p", "studio-adapters", "--example", "fake_tool"], { stdio: "inherit" });
  const broken = join(temp, "tiles.aseprite");
  writeFileSync(broken, "broken");
  pick(broken);
  await run(`await press("가져오기"); await tick("읽지 못한 파일도 보관하기"); await press("파일 고르기"); await press("1개 가져오기"); await see("보관만"); await tick("읽지 못한 파일도 보관하기"); await press("모든 에셋 보기"); await openTile("tiles"); await heading("tiles"); await see("Aseprite로 펼치기")`);
  pick(join(process.cwd(), "Cargo.toml"));
  await run(`await press("설정"); await press("Aseprite 고르기"); await see("exe 파일이 아닙니다")`);
  pick(join(process.cwd(), "target/debug/examples/fake_tool.exe"));
  await run(`await press("Aseprite 고르기"); await see("버전 1.3.0-시험"); await fill("동시에 쓸 코어 수", "0"); await press("저장"); await see("1부터"); await fill("동시에 쓸 코어 수", "2"); await press("저장"); await see("설정을 저장했습니다")`);
  await shot("settings");
  const saved = JSON.parse(readFileSync(join(temp, "settings.json"), "utf8"));
  check("프로그램과 자원 상한을 확인하고 저장한다", saved.limits.threads === 2 && saved.tools.aseprite.endsWith("fake_tool.exe"));

  // API 키 (REQ-M18-06). 시험에서는 Windows에 저장하지 않고 앱이 켜져 있는 동안만 기억한다.
  const secret = "smoke-secret-0123456789";
  await run(`await fill("Retro Diffusion API 키", "짧음"); await press("Retro Diffusion 키 저장"); await see("API 키의 모양이 아닙니다"); await fill("Retro Diffusion API 키", ${JSON.stringify(secret)}); await press("Retro Diffusion 키 저장"); await see("Retro Diffusion: 키를 저장했습니다")`);
  await shot("services");
  const holds = (path) => readFileSync(path).includes(secret);
  const all = (dir) => readdirSync(dir, { recursive: true, withFileTypes: true }).filter((f) => f.isFile()).map((f) => join(f.parentPath, f.name));
  check("키가 화면과 파일에 남지 않는다", !(await run(`return document.documentElement.outerHTML.includes(${JSON.stringify(secret)})`)) && !all(temp).filter((p) => !p.includes("webview") && !p.endsWith("library.lock")).some(holds));

  // 유료 생성 (REQ-M18-04, REQ-M18-11). 시험용 서버로만 보낸다.
  await run(`await press("처음으로"); await press("AI로 그림 만들기"); await heading("AI로 그림 만들기"); await fill("설명", "blue knight"); await press("비용 확인하기"); await see("$0.05가 듭니다"); await see("남은 돈: $9.50")`);
  await shot("generate");
  await run(`await fill("너비", "64"); await wait("비용이 사라짐", () => !document.body.innerText.includes("$0.05"))`);
  check("비용을 보고 내용을 바꾸면 다시 확인해야 한다", orders.free === 1 && orders.paid === 0, orders);
  await run(`await press("비용 확인하기"); await press("$0.05 쓰고 만들기"); await press("에셋 열기"); await heading("blue knight"); await openSide("정보와 출처"); await see("Retro Diffusion, rd_lite"); await see("https://retrodiffusion.ai"); await see("설명: blue knight"); await see("비용: $0.05")`);
  await shot("generated");
  check("허락한 뒤에 한 번만 보내고 비용을 남긴다", orders.paid === 1, orders);
  // 서비스 약관을 버튼으로 채우고 사본만 넣으면 상업용으로 쓸 수 있다.
  await run(`await see("상업용으로 내보낼 수 없음"); await press("출처 고치기"); await fill("라이선스 추가", "새 라이선스 입력"); await press("Retro Diffusion 약관으로 채우기"); await see("PDF로 저장한 뒤"); await press("저장"); await see("증빙 파일 없음"); await see("상업용으로 내보낼 수 없음")`);
  const proof = join(temp, "terms.pdf");
  writeFileSync(proof, "%PDF-1.7 terms");
  pick(proof);
  await run(`await press("출처 고치기"); await press("연결 끊기"); await fill("라이선스 추가", "새 라이선스 입력"); await press("Retro Diffusion 약관으로 채우기"); await press("증빙 파일 고르기"); await see("terms.pdf")`);
  await shot("service-terms");
  await run(`await press("저장"); await see("상업용으로 쓸 수 있음"); await see("(증빙 있음)")`);
  check("서비스 약관은 사본을 넣어야 확인된다", true);
  await run(`await press("설정"); await fill("PixelLab API 키", ${JSON.stringify(secret)}); await press("PixelLab 키 저장"); await see("PixelLab: 키를 저장했습니다"); await press("처음으로"); await press("AI로 그림 만들기"); await fill("서비스", "PixelLab"); await fill("설명", "red knight"); await press("비용 확인하기"); await see("많아야 약 $0.01가 듭니다"); await see("가격표로 어림했습니다"); await see("남은 횟수: 40번")`);
  await shot("generate-pixellab");
  await run(`await press("$0.01 쓰고 만들기"); await press("에셋 열기"); await heading("red knight"); await openSide("정보와 출처"); await see("PixelLab, pixflux"); await see("https://www.pixellab.ai"); await see("비용: $0.00 (무료나 구독 횟수를 씀)")`);
  check("견적이 없는 서비스는 어림한 금액이라고 알린다", orders.pixellab === 1 && orders.paid === 1, orders);
  await run(`await press("설정"); await press("PixelLab 키 지우기"); await press("Retro Diffusion 키 지우기"); await see("Retro Diffusion API 키"); await press("처음으로"); await press("AI로 그림 만들기"); await see("API 키가 필요합니다"); await press("설정에서 넣기")`);

  // 배경 제거 (REQ-M18-09). 목록만 보고 닫는다. 승인하지 않았으므로 아무것도 받지 않아야 한다.
  await run(`await press("깊이 뽑기에 쓸 AI 모델 보기"); await see("Depth Anything V2 Small"); await see("라이선스 Apache-2.0"); await press("닫기"); await press("배경 제거에 쓸 AI 모델 보기"); await see("BiRefNet lite"); await see("라이선스 MIT"); await see("huggingface.co")`);
  await shot("models");
  await run(`await press("닫기"); await press("모든 에셋"); await openTile("예제 0"); await heading("예제 0"); await openSide("자세한 설정"); await see("설정에서 모델을 먼저 받아 주세요"); await see("깊이 뽑기에 쓸 AI 모델을 먼저 받아 주세요")`);
  check("승인하기 전에는 모델을 받지 않는다", (await run(`return !button("배경 지우기") && !button("깊이 그림 만들기")`)) && !existsSync(join(temp, "models")));

  await run(`await press("모든 에셋"); await openTile("tiles"); await heading("tiles"); await press("Aseprite로 펼치기"); await see("프레임으로 나눈 시트에서 바꿉니다")`);
  await shot("aseprite");
  check("앱이 읽지 못한 파일을 외부 프로그램으로 펼친다", true);

  // 소리 (REQ-M16-03, 04). FFmpeg 대신 시험용 실행 파일을 쓴다. 소리는 실제 파일이다.
  const bin = join(temp, "ffmpeg");
  mkdirSync(bin);
  for (const name of ["ffmpeg.exe", "ffprobe.exe"]) copyFileSync(join(process.cwd(), "target/debug/examples/fake_tool.exe"), join(bin, name));
  pick(join(bin, "ffmpeg.exe"));
  await run(`await press("설정"); await press("FFmpeg 고르기"); await see("버전 9.1-시험 (GPLv3)")`);
  await shot("settings-ffmpeg");
  pick(join(process.cwd(), "tests/fixtures/audio/tone.wav"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("tone"); await see("0.5초, 모노, 22,050Hz")`);
  const plays = `await wait("소리를 읽음", () => document.querySelector("audio")?.readyState >= 1); const a = document.querySelector("audio"); a.muted = true; a.currentTime = 0.2; await a.play(); return [a.src.split("/").pop(), a.duration, a.currentTime]`;
  const [first, length, at] = await run(plays);
  check("소리를 들어 볼 수 있고 자리를 옮긴다", Math.abs(length - 0.5) < 0.1 && at >= 0.2, [length, at]);
  await run(`await fill("품질", "좋은 음질"); await press("OGG로 바꾸기"); await see("이 소리를 쓸까요?")`);
  await shot("sound");
  const [second] = await run(plays);
  check("OGG로 바꾼 결과를 듣고 쓰기로 한다", second !== first && (await run(`await press("이 소리 쓰기"); await see("이 소리를 쓰기로 했습니다"); return true`)));
  await run(`await press("목록"); await mark("tone"); await see("1개 선택"); await press("소리 1개를 OGG로"); await see("소리 1개의 원본에서")`);
  await shot("sound-many");
  await run(`await press("닫기"); await press("선택 해제")`);
  check("목록에서 고른 소리를 한꺼번에 바꿀 수 있다", true);

  // 폴더와 ZIP (REQ-M02-06, 07)
  pick(join(process.cwd(), "tests/fixtures/bundle"));
  await run(`await press("가져오기"); await press("폴더 고르기"); await see("bundle/maps/town.tmx 외 2개"); await press("2개 가져오기"); await see("보관만"); await see("변환 가능"); await press("모든 에셋 보기")`);
  await run(`await openTile("town"); await heading("town"); await openSide("정보와 출처"); await unfold("함께 보관한 파일 2개"); await see("tiles/town.tsx")`);
  await shot("bundle");
  check("폴더의 지도와 타일 그림이 한 에셋이 된다", true);
  await run(`await press("목록"); await openTile("hero"); await heading("hero"); await openSide("자세한 설정"); await see("4개, 한 프레임 32 × 32"); await see("walk: 1~4번")`);
  check("시트 옆의 JSON에서 프레임을 읽는다", true);
  pick(join(process.cwd(), "tests/fixtures/escape.zip"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await see("바깥을 가리키는 이름")`);
  await shot("bad-zip");
  check("폴더 밖에 파일을 만들려는 ZIP을 거부한다", !existsSync(join(process.cwd(), "tests/escaped.txt")));

  // 3D 모델 (REQ-M07-01)
  pick(...["robot.gltf", "robot.bin", "robot.png"].map((f) => join(process.cwd(), "tests/fixtures/model", f)));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("robot.gltf 외 2개"); await press("1개 가져오기"); await heading("robot"); await see("무엇을 만들까요?"); await openSide("정보와 출처"); await see("가로 1m, 높이 1.7m, 깊이 1m"); await see("walk 1.2초"); await see("문제가 없습니다.")`);
  await shot("model");
  check("3D 모델의 크기와 애니메이션을 보여 준다", true);
  // 동작이 든 모델은 열면 움직이고, 멈추거나 처음 자세로 되돌릴 수 있다. (TC-M07-12)
  const moving = await run(`const view = () => document.querySelector("[data-size]"); await wait("모양", () => view()?.dataset.size);
    const look = () => { const to = new OffscreenCanvas(256, 128).getContext("2d"); to.drawImage(view().querySelector("canvas"), 0, 0, 256, 128); return to.getImageData(0, 0, 256, 128).data; };
    const later = () => new Promise((r) => setTimeout(r, 300)); const differ = (a, b) => a.reduce((n, v, i) => n + (Math.abs(v - b[i]) > 20), 0);
    const a = look(); await later(); const b = look(); await press("멈춤"); const c = look(); await later(); const d = look();
    await fill("동작", "동작: 멈춘 자세"); await later(); const e = look(); await fill("동작", "동작: walk 1.2초"); await press("재생"); await later(); const f = look(); await fill("동작", "동작: 멈춘 자세"); await later();
    return { played: differ(a, b), paused: differ(c, d), moved: differ(e, f), restored: differ(e, look()) }`);
  check("TC-M07-12 동작을 재생하고 멈추고 멈춘 자세로 되돌린다", moving.played > 20 && moving.paused === 0 && moving.moved > 20 && moving.restored === 0, moving);

  // 모델을 돌려 본다. (TC-M07-09)
  const drawn = `const view = () => document.querySelector("[data-size]");
    // 지금 그려진 그림의 가운데를 128칸 높이로 줄인 것. 옆 칸을 여닫아 너비가 달라져도 같다.
    const look = () => {
      const from = view().querySelector("canvas"), to = new OffscreenCanvas(128, 128).getContext("2d");
      const side = Math.min(from.width, from.height);
      to.drawImage(from, (from.width - side) / 2, (from.height - side) / 2, side, side, 0, 0, 128, 128);
      return to.getImageData(0, 0, 128, 128).data;
    };
    // 빈 곳인지 아닌지가 다른 칸의 비율
    const apart = (a, b) => { let n = 0; for (let i = 3; i < a.length; i += 4) n += (a[i] > 127) !== (b[i] > 127); return n / (a.length / 4); };
    await wait("모양", () => view()?.dataset.size);
    const still = document.querySelector('[aria-label="동작"]'); if (still && still.value !== "still") await fill("동작", "동작: 멈춘 자세");
    await new Promise((r) => setTimeout(r, 500));`;
  const robot = await run(`${drawn} window.first = look(); const p = first; let brown = 0;
    for (let i = 0; i < p.length; i += 4) brown += p[i + 3] > 200 && p[i] > p[i + 2] * 1.8;
    return { size: view().dataset.size, brown, filled: apart(p, new Uint8ClampedArray(p.length)) }`);
  check("TC-M07-09 모델이 실제 크기로 그려진다", robot.size === "1.000 1.700 1.000" && robot.filled > 0.05, robot);
  check("함께 둔 그림이 입혀진다", robot.brown > 200, robot);
  const mid = await run(`const b = document.querySelector("[data-size]").getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }`);
  const mouse = (type, x, y, more) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: 1, ...more });
  await mouse("mousePressed", mid.x, mid.y, { clickCount: 1 });
  await mouse("mouseMoved", mid.x + 120, mid.y + 30);
  await mouse("mouseReleased", mid.x + 120, mid.y + 30, { clickCount: 1 });
  const turned = await run(`${drawn} window.second = look(); return apart(first, second)`);
  await mouse("mouseWheel", mid.x, mid.y, { button: "none", buttons: 0, deltaX: 0, deltaY: -300 });
  const near = await run(`${drawn} return apart(second, look())`);
  await shot("model-turned");
  await run(`document.querySelector("[data-size]").focus()`);
  await send("Input.dispatchKeyEvent", { type: "keyDown", key: "ArrowLeft", code: "ArrowLeft", windowsVirtualKeyCode: 37, modifiers: 8 });
  const back = await run(`${drawn} const before = look(); await press("확대"); const zoomed = apart(before, look()); await press("처음 위치로"); return { zoomed, home: apart(first, look()) }`);
  check("모델을 돌리고 확대하고 처음으로 되돌린다", turned > 0.01 && near > 0.01 && back.zoomed > 0.01 && back.home === 0, { turned, near, back });
  check("모델을 닫으면 GPU 자원을 놓는다", await run(`const gl = document.querySelector("[data-size] canvas").getContext("webgl2"); const open = gl.isContextLost(); await press("목록"); await tile("robot"); return !open && gl.isContextLost()`));

  // 목록에는 모델을 그린 작은 그림이 보인다. (TC-M03-06)
  const small3d = await run(`let picture; await wait("작은 그림", async () => (picture = (await tile("robot")).querySelector("img"))?.naturalWidth === 256); return (await tile("robot")).innerText`);
  await shot("library-model");
  check("TC-M03-06 목록에서 3D 모델을 작은 그림으로 보여 준다", !small3d.includes("GLTF"), small3d);

  // 배경은 캐릭터 칸에 맞춰 줄이지 않는다.
  pick(join(process.cwd(), "tests/fixtures/pixeloe/town.png"));
  await run(`await press("가져오기"); await fill("분류", "배경"); await press("파일 고르기"); await press("1개 가져오기"); await heading("town"); await see("원본 크기 그대로 (384 × 256)")`);
  await shot("whole");
  await run(`await press("도트 그림 만들기"); await see("2번 결과 384 × 256"); await see("바로 쓸 수 있습니다.")`);
  check("배경은 원본 크기 그대로 도트가 된다", await run(`await press("고치기"); return (await control("결과 크기")).value === "whole" && (await control("도트 크기")).value === "2"`));
  await shot("whole-made");

  // 지우고 되살린다. (TC-M21-06, TC-M03-07)
  await run(`await press("2번 결과 지우기"); await see("2번 결과를 지웠습니다."); await wait("원본만", () => !button("2번 결과 지우기") && !document.body.textContent.includes("2번 결과 384"))`);
  await shot("result-deleted");
  await run(`await press("되돌리기"); await see("2번 결과 384 × 256")`);
  check("결과 하나만 지우고 되돌린다", true);
  const newest = `await wait("새 목록", () => /^2D\\s+town\\s+확인 전/.test(all('[role="option"]')[0]?.innerText.trim()))`;
  const total = `Number(document.querySelector("h1").textContent.replace(/\\D/g, ""))`;
  const gone = await run(`await press("목록"); ${newest}; const before = ${total}; await mark("town"); await see("1개 선택"); document.querySelector('[role="listbox"]').dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); await heading("town"); await openSide("정보와 출처"); await press("에셋 지우기"); await see("에셋 1개를 지웠습니다."); await wait("줄어듦", () => ${total} === before - 1); await wait("선택에서 빠짐", () => !document.body.innerText.includes("개 선택"));
    await fill("상태", "지운 것"); await see("지운 에셋 1개"); return before`);
  await shot("library-deleted");
  await run(`await openTile("town"); await see("지운 에셋입니다."); await press("되살리기"); await see("에셋을 되살렸습니다"); await press("목록"); await see("지운 에셋 0개"); await press("조건 지우기"); await wait("돌아옴", () => ${total} === ${gone}); ${newest}`);
  check("에셋을 지우면 목록에서 빠지고 지운 것에서 되살린다", true);
  await run(`await mark("town"); await mark("robot"); await see("2개 선택"); await press("지우기"); await see("에셋 2개를 지웠습니다."); await wait("줄어듦", () => ${total} === ${gone} - 2); await press("되돌리기"); await see("되돌렸습니다"); await wait("돌아옴", () => ${total} === ${gone}); ${newest}; await openTile("town"); await heading("town"); await see("2번 결과 384 × 256")`);
  check("고른 에셋을 한꺼번에 지우고 되돌린다", true);

  await run(`await press("고치기"); await fill("결과 크기", "규격에 맞추기 (128 × 128)"); await press("미리보기"); await see("미리보기(저장 안 됨) 128 × 128"); await press("가져오기"); await fill("분류", "캐릭터")`);

  // 규격
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "직접 정하기"); await fill("너비", "0"); await fill("너비", "3"); await fill("너비", "384")`);
  check("너비를 지웠다 다시 써도 기준점이 가운데다", await run(`return (await control("가로 위치")).value === "192"`), await run(`return (await control("가로 위치")).value`));
  await shot("preset-own");
  await run(`document.querySelector("dialog[open] button").click(); await wait("창 닫힘", () => !document.querySelector("dialog")); await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "옆모습 캐릭터 128"); await see("옆으로 걷고 뛰는 게임에 맞습니다")`);
  await shot("preset-ready");
  await run(`await press("이 규격 쓰기"); await see("옆모습 캐릭터 128: 128 × 128")`);
  check("준비된 규격을 이름만 보고 고른다", true);
  await run(`await press("규격 바꾸기"); await fill("규격", "직접 정하기"); await fill("이름", "작은 캐릭터"); await fill("너비", "64"); await fill("높이", "64"); await fill("3D 삼각형 상한", "20"); await fill("3D 카메라 각도", "30도 (2:1 쿼터뷰)"); await fill("3D 방향 수", "4방향"); await fill("1m의 픽셀 수", "24")`);
  await shot("preset-dialog");
  await run(`await press("이 규격 쓰기"); await see("작은 캐릭터: 64 × 64")`);
  check("새 규격을 만들어 쓴다", true);

  // 규격을 어긴 3D 모델은 예외 사유가 있어야 쓸 수 있다. (REQ-M07-02, REQ-M20-06)
  await run(`await press("모든 에셋"); await openTile("robot"); await heading("robot"); await openSide("정보와 출처"); await see("고칠 것이 있음. 오류 1개"); await see("오류: 삼각형이 24개로 상한 20개보다 많습니다")`);
  await shot("model-check");
  await run(`await openSide("자세한 설정"); await press("그대로 쓸지 정하기"); await see("오류를 고치거나 예외로 허용해야 쓸 수 있습니다.")`);
  check("규격을 어긴 모델은 쓰기로 정할 수 없다", await run(`return !button("이 모델 쓰기")`));

  // 규격에 맞지 않는 원본은 예외 사유가 있어야 쓸 수 있다.
  await run(`await press("모든 에셋"); await openTile("예제 0"); await heading("예제 0"); await openSide("자세한 설정"); await press("그대로 쓸지 정하기"); await see("누르면 검사합니다"); await press("이 그림 쓰기"); await see("예외로 허용")`);
  check("검사 오류가 있으면 쓰기로 정할 수 없다", await run(`return !button("이 그림 쓰기")`));
  await run(`all("label input[type=checkbox]").filter((c) => c.labels[0].innerText.includes("예외로 허용")).forEach((c) => c.click());
    await fill("사유", "참고용 원본"); await press("이 그림 쓰기"); await see("이 그림을 쓰기로 했습니다")`);
  check("예외와 사유를 적으면 쓸 수 있다", true);

  // 같은 로봇이면 형식이 달라도 같은 크기와 방향으로 보인다. FBX는 cm 단위에 Z축이 위다.
  const models = join(process.cwd(), "tests/fixtures/model");
  const holed = readFileSync(join(models, "robot-text.fbx"), "utf8").replace(",1,5,7,-4", "").replace("PolygonVertexIndex: *24", "PolygonVertexIndex: *20");
  writeFileSync(join(temp, "구멍.fbx"), holed);
  // 버퍼와 그림을 글로 품은 glTF. 몸은 밝은 회색이고, VRM처럼 마음대로 더한 정점 속성이 있다.
  const inline = JSON.parse(readFileSync(join(models, "robot.gltf"), "utf8"));
  const inside = (type, f) => `data:${type};base64,${readFileSync(join(models, f), "base64")}`;
  inline.buffers[0].uri = inside("application/octet-stream", "robot.bin");
  inline.images[0].uri = inside("image/png", "robot.png");
  inline.materials[0].pbrMetallicRoughness = { baseColorFactor: [0.8, 0.8, 0.8, 1], metallicFactor: 0 };
  for (const { primitives: [p] } of inline.meshes) p.attributes._OUTLINE = p.attributes.POSITION;
  writeFileSync(join(temp, "robot gltf.gltf"), JSON.stringify(inline));
  for (const [name, ...others] of [["robot.gltf"], ["robot.glb"], ["robot.fbx", "robot.png"], ["robot.obj", "robot.mtl", "robot.png"]]) {
    const title = name.replace(".", " ");
    const main = join(temp, `${title}.${name.split(".")[1]}`);
    if (!existsSync(main)) copyFileSync(join(models, name), main);
    for (const f of others) copyFileSync(join(models, f), join(temp, f));
    pick(main, ...others.map((f) => join(temp, f)));
    await run(`await press("가져오기"); await press("파일 고르기"); await see("${title}"); await press("1개 가져오기"); await heading("${title}")`);
    const same = await run(`${drawn} const now = look(); let brown = 0; for (let i = 0; i < now.length; i += 4) brown += now[i + 3] > 200 && now[i] > now[i + 2] * 1.8; let burnt = 0; for (let i = 0; i < now.length; i += 4) burnt += now[i + 3] === 255 && now[i] + now[i + 1] + now[i + 2] === 765; return { size: view().dataset.size, apart: apart(first, now), brown, burnt }`);
    await shot(`model-${name.split(".")[1]}`);
    check(`${title}도 처음 glTF와 같은 모양으로 보인다`, same.size === "1.000 1.700 1.000" && same.apart < 0.01 && same.brown > 200, same);
    check(`${title}의 밝은 곳이 하얗게 타지 않는다`, same.burnt < 100, same);
  }

  // 표준 좌표로 맞추기 (REQ-M07-03, REQ-M10-01). Blender 대신 시험용 실행 파일을 쓴다.
  const blender = join(temp, "blender.exe");
  copyFileSync(join(process.cwd(), "target/debug/examples/fake_tool.exe"), blender);
  pick(blender);
  await run(`await press("설정"); await press("Blender 고르기"); await see(${JSON.stringify(blender)}); await see("버전 5.2.6 LTS")`);
  await shot("settings-blender");
  await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await openSide("자세한 설정"); await press("맞춘 GLB 만들기"); await wait("새 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 결과"))); await openSide("정보와 출처"); await see("GLB, ")`);
  const rebuilt = await run(`${drawn} return { size: view().dataset.size, apart: apart(first, look()) }`);
  check("FBX를 Blender로 바꾼 GLB가 같은 모양으로 보인다", rebuilt.size === "1.000 1.700 1.000" && rebuilt.apart < 0.01, rebuilt);
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("자세한 설정"); await press("맞춘 GLB 만들기"); await see("이미 표준 좌표에 맞습니다")`);
  await run(`await fill("파일의 1이 뜻하는 길이", "키를 정해서 맞추기"); await fill("키(m)", "0"); await see("키는 0보다 커야 합니다."); if (button("맞춘 GLB 만들기")) throw new Error("키가 0인데 누를 수 있다"); await fill("키(m)", "0.85"); await see("맞춘 뒤: 가로 50cm, 높이 85cm, 깊이 50cm"); await press("맞춘 GLB 만들기"); await wait("새 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 결과")))`);
  await run(`all("h2").find((h) => h.textContent === "표준 좌표로 맞추기").scrollIntoView()`);
  await shot("model-normalize");
  const small = await run(`${drawn} return view().dataset.size`);
  check("TC-M07-03 GLB의 키를 정해 맞춘다", small === "0.500 0.850 0.500", small);
  // 방향마다 그려 시트로 만든다 (REQ-M10-02).
  await run(`await see("4방향, 카메라 각도 30도, 1m에 24픽셀, 한 장 64 × 64"); await see("멈춘 자세를 그립니다"); await press("도트 그림 만들기"); await heading("robot glb 4방향"); await see("왼쪽")`);
  await shot("model-render");
  check("TC-M10-02 모델을 규격의 네 방향으로 그린 시트가 새 에셋이 된다", await run(`await press("시트 전체 보기"); await see("64 × 256"); return true`));
  // 동작을 골라 프레임으로 나눈다 (REQ-M10-04). 1.2초를 초당 12장으로 나누면 14장이다.
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await see("지금 보이는 동작(idle 0.5초)"); await fill("동작", "walk 1.2초"); await see("지금 보이는 동작(walk 1.2초)을 4방향으로 그립니다."); await openSide("자세한 설정"); await see("초당 12장으로 나누어")`);
  await shot("model-motion");
  await run(`await press("도트 그림 만들기"); await heading("robot glb walk 4방향"); await see("왼쪽")`);
  await shot("model-motion-made");
  check("고른 동작이 방향마다 한 줄에 놓인 시트가 새 에셋이 된다", await run(`await press("시트 전체 보기"); await see("896 × 256"); return true`));
  // 동작이 없는 모델에는 없다고 적는다 (REQ-M09-04).
  pick(join(models, "marker.glb"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("marker"); await press("1개 가져오기"); await heading("marker"); await see("파일에 동작이 없어 멈춘 자세만 그릴 수 있습니다.")`);
  check("동작이 없는 모델에서는 동작을 고를 수 없다", await run(`return !document.querySelector('[aria-label="동작"]')`));
  // 참고 그림은 크게 그려 값과 뜻을 함께 보이고, 도트로 바꾸는 칸은 없다 (REQ-M10-06).
  await run(`await press("깊이"); await see("참고 그림은 멈춘 자세만 그립니다.");`);
  await shot("model-look");
  await run(`await press("참고 그림 만들기"); await heading("marker 깊이 4방향"); await see("왼쪽"); await openSide("정보와 출처"); await see("앞뒤로 1.00m 떨어져"); await see("AI가 짐작한 것이 아닙니다")`);
  await shot("model-depth");
  check("TC-M10-06 참고 그림은 무엇을 잰 것인지 적고 도트로 바꾸지 않는다", await run(`await press("시트 전체 보기"); await see("1024 × 4096"); return !button("도트 그림 만들기") && !button("고치기")`));
  // 필요 없는 물체 빼기 (REQ-M07-13). 몸에 매달린 팔은 몸을 꺼도 남는다.
  pick(join(models, "walker.glb"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("walker"); await press("1개 가져오기"); await heading("walker"); await openSide("자세한 설정"); await see("필요 없는 물체 빼기")`);
  const off = await run(`${drawn} const seen = () => { const p = look(); let n = 0; for (let i = 3; i < p.length; i += 4) n += p[i] > 200; return n; };
    const all_ = seen(); await tick("몸"); await see("꺼 둔 물체 1개는 뺍니다."); await new Promise((r) => setTimeout(r, 200)); const arm = seen();
    await tick("팔"); await see("물체를 하나는 남겨야 합니다."); const blocked = !button("도트 그림 만들기") && !button("물체 2개 빼고 만들기"); await tick("팔"); return { all_, arm, blocked }`);
  await shot("model-parts");
  check("TC-M07-13 끈 물체만 화면에서 사라지고, 다 끄면 만들 수 없다", off.arm > 0 && off.arm < off.all_ * 0.8 && off.blocked, off);
  const less = await run(`await press("물체 1개 빼고 만들기"); await wait("새 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 결과"))); await openSide("자세한 설정"); await see("표준 좌표로 맞추기"); ${drawn} return { size: view().dataset.size, more: document.body.innerText.includes("필요 없는 물체 빼기") }`);
  await shot("model-parts-made");
  // 원본에서 팔을 끄고 바로 그림을 만든다. 뺀 모델도 남는다.
  await run(`await press("원본"); await openSide("자세한 설정"); await see("필요 없는 물체 빼기"); await tick("팔"); await press("도트 그림 만들기"); await see("왼쪽"); await press("모든 에셋"); await openTile("walker"); await heading("walker"); await see("3번 결과")`);
  const torso = await run(`${drawn} return view().dataset.size`);
  check("TC-M07-13 뺀 것을 새 결과로 남기고, 보이는 대로 그림을 만든다", !less.more && less.size !== torso, { less, torso });
  // 면 줄이기 (REQ-M07-04, REQ-M07-10). 줄인 모델은 줄이기 전과 나란히 보이고 함께 돌아간다.
  pick(join(models, "ball.glb"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("ball"); await press("1개 가져오기"); await heading("ball"); await openSide("자세한 설정"); await see("모델 가볍게 하기")`);
  await run(`await see("지금 면이 9,216개입니다."); await fill("얼마나 줄일까요?", "4분의 1 (2,304개)")`);
  await run(`await press("가벼운 모델 만들기"); await wait("줄인 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 25% 결과"))); await openSide("자세한 설정"); await see("줄였습니다"); await wait("두 모양", () => all("[data-size]").length === 2 && all("[data-size]").every((v) => v.dataset.size))`);
  await shot("model-reduced");
  const light = await run(`const text = document.body.innerText; const counts = all("p").map((p) => /^(.+), 면 ([\\d,]+)개$/.exec(p.innerText)).filter(Boolean).map((m) => Number(m[2].replace(",", "")));
    const shots = () => all("[data-size]").map((v) => { const c = v.querySelector("canvas"), to = new OffscreenCanvas(64, 64).getContext("2d"); to.drawImage(c, 0, 0, 64, 64); return to.getImageData(0, 0, 64, 64).data; });
    const apart = (a, b) => { let n = 0; for (let i = 3; i < a.length; i += 4) n += (a[i] > 200) !== (b[i] > 200); return n / (a.length / 4); };
    await new Promise((r) => setTimeout(r, 300)); const [right, left] = shots(); await press("확대"); await press("확대"); await new Promise((r) => setTimeout(r, 300)); const [right2, left2] = shots();
    return { report: /겉모양은 평균 .+ 달라졌고, 가장 많이 달라진 물체의 윤곽은 원래와 \\d+% 겹칩니다/.test(text), counts, same: apart(left, right), moved: apart(left, left2), together: apart(left2, right2) }`);
  check("TC-M07-04 고른 만큼 면이 줄고 원본은 그대로 남는다", light.counts.length === 2 && light.counts.includes(9216) && Math.abs(Math.min(...light.counts) / 2304 - 1) <= 0.05, light);
  check("TC-M07-10 줄이기 전과 나란히 함께 움직이고, 얼마나 달라졌는지 적혀 있다", light.report && light.same < 0.03 && light.moved > 0.03 && light.together < 0.03, light);
  const many = await run(`await fill("얼마나 줄일까요?", "위의 세 가지를 한꺼번에"); await press("가벼운 모델 만들기"); await wait("세 결과", () => all('section[aria-label="만든 결과"] button[aria-pressed]').length === 5); const names = all('section[aria-label="만든 결과"] button[aria-pressed]').map((b) => b.innerText);
    await press("원본"); await wait("혼자 보기", () => all("[data-size]").length === 1); return names`);
  await shot("model-lods");
  check("TC-M07-04 세 가지 무게를 한 번에 만든다", ["50%", "25%", "10%"].every((p) => many.some((n) => n.includes(p))), many);
  // UV 펼치기 (REQ-M08-03). 끝나면 바둑판으로 보이고, 끄면 원래 색으로 돌아온다.
  const laid = await run(`await openSide("자세한 설정"); await see("몇 초면 끝나고"); await press("UV 펼치기"); await wait("펼친 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("UV 펼친 결과"))); await openSide("자세한 설정"); await wait("모양", () => document.querySelector("[data-size]")?.dataset.size); await wait("바둑판", () => button("바둑판")?.getAttribute("aria-pressed") === "true");
    // 밝기가 옆 점과 크게 다른 점의 수. 바둑판이면 많다.
    const edges = () => { const c = document.querySelector("[data-size] canvas"), to = new OffscreenCanvas(c.width, c.height).getContext("2d"); to.drawImage(c, 0, 0); const d = to.getImageData(0, c.height >> 1, c.width, 1).data; let n = 0; for (let i = 4; i < d.length; i += 4) n += Math.abs(d[i] - d[i - 4]) > 25; return n; };
    await new Promise((r) => setTimeout(r, 300)); return { text: /겉면을 조각 \\d+개로 나눠 그림 한 장에 펼쳤습니다/.test(document.body.innerText), on: edges() }`);
  await shot("model-uv");
  const plain = await run(`const edges = () => { const c = document.querySelector("[data-size] canvas"), to = new OffscreenCanvas(c.width, c.height).getContext("2d"); to.drawImage(c, 0, 0); const d = to.getImageData(0, c.height >> 1, c.width, 1).data; let n = 0; for (let i = 4; i < d.length; i += 4) n += Math.abs(d[i] - d[i - 4]) > 25; return n; }; await press("바둑판"); await new Promise((r) => setTimeout(r, 300)); return edges()`);
  check("TC-M08-03 펼친 모델이 바둑판으로 보이고, 끄면 원래대로 보인다", laid.text && laid.on > 10 && plain < laid.on / 2, { laid, plain });
  // 텍스처 만들기와 엔진별 내보내기 (REQ-M08-04, REQ-M08-06). 모델째 승인해 Unity용으로 내보낸다.
  const baked = await run(`await openSide("자세한 설정"); await see("10초쯤 걸리고"); await fill("텍스처 크기", all("option").find((o) => o.text.startsWith("작게 (1024)")).text); await press("텍스처 만들기"); await wait("텍스처 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("텍스처 결과"))); await press("그림 만들기"); await openSide("자세한 설정"); await wait("모양", () => document.querySelector("[data-size]")?.dataset.size); return { text: /면이 9,216개인 모델의 색을 가로세로 1,024 텍스처 한 벌에 옮겼습니다/.test(document.body.innerText), again: Boolean(button("텍스처 만들기")) }`);
  await shot("model-texture");
  check("TC-M08-04 원래 모델의 색을 텍스처로 옮긴 결과가 열린다", baked.text && !baked.again, baked);
  const game = join(temp, "유니티");
  mkdirSync(game);
  pick(game);
  await run(`await press("돌아가기"); await tick('"삼각형이 9216개'); await tick('"발이 바닥'); await fill("사유", "공이라 떠 있습니다"); await press("이 모델 쓰기"); await press("폴더로 내보내기"); await press(button("폴더 바꾸기") ? "폴더 바꾸기" : "내보낼 폴더 고르기"); await fill("쓸 게임 엔진", "Unity"); await fill("용도", "비상업용"); await see("함께 두는 텍스처 3장"); await see("glTFast")`);
  await shot("export-model");
  await run(`await press("1개 내보내기"); await see("폴더로 내보냈습니다")`);
  const sent = readdirSync(game, { recursive: true }).map((f) => basename(String(f)));
  check("TC-M08-06 모델과 Unity가 읽는 텍스처가 함께 나간다", ["ball.glb", "ball_BaseMap.png", "ball_MetallicSmoothness.png", "ball_Occlusion.png"].every((f) => sent.includes(f)), sent);
  // 면 다시 짜기 (REQ-M07-05). 결과는 원래 모델과 나란히 열리고, 쓰기로 하기 전에는 다음 일을 고를 수 없다.
  // 이름이 같은 그림(ball.psd)이 있어 3D인 것을 골라 연다.
  const woven = await run(`await press("모든 에셋"); await fill("이름이나 태그 찾기", "ball"); const solid = await wait("3D인 ball", () => all('[role="option"]').find((t) => /^3D$/m.test(t.innerText) && /^ball$/m.test(t.innerText))); solid.click(); await heading("ball"); await press("원본"); await openSide("자세한 설정"); await see("이미 가벼운 모델입니다"); await fill("면을 몇 개쯤으로 할까요?", "직접 적기"); await fill("면의 수", "100"); await see("200부터 100,000 사이만"); if (button("면 다시 짜기")) throw new Error("너무 적은데 누를 수 있다"); await fill("면의 수", "2000"); await press("면 다시 짜기"); await wait("다시 짠 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("면 다시 짠 결과"))); await wait("두 모양", () => all("[data-size]").length === 2 && all("[data-size]").every((v) => v.dataset.size)); await see("이 모델을 쓸까요?"); await see("왼쪽의 원래 모델과 견주어"); await openSide("자세한 설정"); await see("살펴보고 “이 모델 쓰기”를 눌러야"); return { next: ["그림 만들기", "텍스처 만들기", "UV 펼치기", "가벼운 모델 만들기", "맞춘 GLB 만들기"].filter((b) => button(b)), again: all("h2").some((h) => h.textContent === "면 다시 짜기") }`);
  await shot("model-retopo");
  check("TC-M07-05 면을 다시 짠 결과는 사람이 보기 전에 다음 일을 할 수 없다", woven.next.length === 0 && woven.again, woven);
  const wires = await run(`const dark = () => { const c = document.querySelector("[data-size] canvas"), to = new OffscreenCanvas(c.width, c.height).getContext("2d"); to.drawImage(c, 0, 0); const d = to.getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 3; i < d.length; i += 4) n += d[i] > 200; return n; }; const full = dark(); await press("면 보기"); await new Promise((r) => setTimeout(r, 300)); const lines = dark(); return { full, lines }`);
  await shot("model-wires");
  check("면의 모서리만 볼 수 있다", wires.lines > 100 && wires.lines < wires.full * 0.9, wires);
  const ready = await run(`if (document.body.innerText.includes('"삼각형이')) await tick('"삼각형이'); await tick('"발이 바닥'); await fill("사유", "공이라 떠 있습니다"); await press("이 모델 쓰기"); await see("이 모델을 쓰기로 했습니다"); await see("원래 모델의 그림이 옮겨집니다"); await press("그림 만들기"); await openSide("자세한 설정"); await see("UV 펼치기"); return ["텍스처 만들기", "UV 펼치기"].filter((b) => button(b))`);
  check("TC-M07-05 쓰기로 하면 다음 일을 할 수 있다", ready.length === 2, ready);
  // 가져올 때 잘못 고른 종류는 나중에 바꾼다. 사람이 아니면 발이 뜬 것은 잘못이 아니다.
  const kind = await run(`await openSide("정보와 출처"); await see("발이 바닥(높이 0)에 있지 않습니다. 사람이 아니라면"); await fill("종류", "소품"); await wait("다시 검사함", () => !document.body.innerText.includes("발이 바닥(높이 0)")); return { now: document.querySelector(".side").innerText.includes("소품,"), names: [...all("select").find((s) => s.labels[0]?.innerText.includes("종류")).options].map((o) => o.text) }`);
  await shot("category");
  check("가져온 뒤에 종류를 바꾸면 그 종류로 다시 검사한다", kind.now && !kind.names.includes("소리"), kind);
  // 뼈대를 알아보지 못하면 눌러 보기 전에 알린다.
  const strange = await run(`await press("모든 에셋"); await fill("이름이나 태그 찾기", ""); await openTile("robot glb"); await heading("robot glb"); await openSide("자세한 설정"); await see("뼈의 이름을 알아볼 수 없어"); return all("h2").map((h) => h.textContent)`);
  await shot("strange-bones");
  check("뼈대를 알아보지 못한 모델에는 동작과 옷 칸이 없다", !strange.includes("동작 입히기") && !strange.includes("머리카락, 옷, 장비 붙이기") && strange.includes("여러 일을 한 번에 하기"), strange);
  // 동작 입히기 (REQ-M09-03). 받은 동작이 없으면 받는 법을 알리고, 있으면 골라 입힌다.
  pick(join(models, "person.glb"));
  await run(`await press("모든 에셋"); await fill("이름이나 태그 찾기", ""); await press("가져오기"); await press("파일 고르기"); await see("person"); await press("1개 가져오기"); await heading("person"); await see("동작은 자세한 설정에서 입힙니다."); await openSide("자세한 설정"); await see("동작 입히기"); await see("Without Skin")`);
  await shot("motion-guide");
  const bent = await run(`${drawn} const before = look(); const names = [...document.querySelector('[aria-label="동작"]').options].map((o) => o.text); await fill("동작", "앉기 자세"); await new Promise((r) => setTimeout(r, 300)); const now = look(); await fill("동작", "멈춘 자세"); await new Promise((r) => setTimeout(r, 300)); return { names, bent: apart(before, now), back: apart(before, look()) }`);
  check("사람 모양의 모델을 자세마다 구부려 보고 되돌린다", bent.names.length === 5 && bent.bent > 0.01 && bent.back < 0.002, bent);
  pick(join(models, "motion.fbx"));
  await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await see("motion"); await press("1개 가져오기"); await heading("motion"); await see("모양 없이 동작만 든 파일입니다."); await see("다른 모델에 입히는 동작입니다")`);
  await shot("motion-only");
  const worn = await run(`await press("모든 에셋"); await openTile("person"); await heading("person"); ${drawn} await openSide("자세한 설정"); const before = look(); await wait("고를 동작", () => all("option").some((o) => o.text === "motion: mixamo.com 1초")); await fill("어떤 동작을 입힐까요?", "motion: mixamo.com 1초"); await press("이 동작 입히기"); await wait("입힌 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("2번 motion 결과"))); await see("지금 보이는 동작(motion 1초)"); await press("멈춤"); await new Promise((r) => setTimeout(r, 200)); const now = look(); let n = 0; for (let i = 3; i < now.length; i += 4) n += (now[i] > 200) !== (before[i] > 200); return n`);
  await shot("motion-worn");
  check("TC-M09-03 고른 동작을 입힌 모델이 새 결과로 열리고 움직인다", worn > 100, worn);
  // FBX도 한 번 눌러 시트까지 만든다. 맞춘 GLB는 원래 에셋에 남는다 (REQ-M10-05).
  await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await press("원본"); await openSide("자세한 설정");  await see("그리기 전에 GLB로 맞추고"); await fill("동작", "walk 1.2초"); await fill("모델의 높이(m)", "0"); await see("높이는 0보다 커야 합니다."); if (button("도트 그림 만들기")) throw new Error("높이가 0인데 누를 수 있다"); await fill("모델의 높이(m)", "0.85")`);
  await shot("model-at-once");
  await run(`await press("도트 그림 만들기"); await heading("robot fbx walk 4방향"); await see("왼쪽"); await press("시트 전체 보기"); await see("896 × 256")`);
  const sheet = true;
  const kept = await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); await see("3번 결과"); ${drawn} return view().dataset.size`);
  check("TC-M10-05 FBX에서 시트까지 한 번에 만들고 맞춘 모델도 남긴다", sheet && kept === "0.500 0.850 0.500", { sheet, kept });

  pick(join(temp, "구멍.fbx"));
  await run(`await press("가져오기"); await press("파일 고르기"); await see("구멍"); await press("1개 가져오기"); await see("함께 쓰는 파일이 없거나 열리지 않습니다"); await press("열기"); await heading("구멍"); await openSide("정보와 출처"); await see("고칠 것이 있음. 오류 1개, 주의 1개"); await see("구멍이나 열린 가장자리 1개")`);
  const opened = await run(`return all("details").some((d) => d.open && d.textContent.startsWith("고칠 것이 있음"))`);
  const spots = await run(`${drawn} const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i++) n += Math.abs(a[i] - b[i]) > 20; return n; };
    const plain = look(); await press("모양에서 보기"); await wait("표시", () => button("표시 지우기")); await new Promise((r) => setTimeout(r, 100)); return differ(plain, look())`);
  await shot("model-spots");
  const cleared = await run(`${drawn} const with_ = look(); await press("표시 지우기"); await wait("지움", () => button("모양에서 보기")); await new Promise((r) => setTimeout(r, 100)); let n = 0; const b = look(); for (let i = 0; i < b.length; i++) n += Math.abs(b[i] - with_[i]) > 20; return n`);
  check("검사에서 찾은 구멍을 모양에서 짚어 준다", spots > 10 && cleared > 10, { spots, cleared });
  // 삼각형 상한이 없는 규격으로 바꾸면 주의만 남는다.
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "옆모습 캐릭터 128 (1판)"); await press("이 규격 쓰기"); await see("옆모습 캐릭터 128: "); await press("모든 에셋"); await openTile("구멍"); await heading("구멍"); await openSide("정보와 출처"); await see("쓸 수 있음. 주의 1개")`);
  const folded = await run(`const d = all("details").find((d) => d.textContent.startsWith("쓸 수 있음")); const before = d.open; d.querySelector("summary").click(); return [before, d.open]`);
  check("검사 결과는 고칠 것이 있을 때만 펼쳐 두고, 아니면 한 줄로 접는다", opened && !folded[0] && folded[1], { opened, folded });
  // 그림을 일부러 함께 넣지 않았다. 그림이 없어도 모양은 보인다.
  const lost = problems.findIndex((p) => p.includes("404") && p.endsWith("/robot.png"));
  check("그림이 빠진 모델도 새까맣지 않게 보인다", lost >= 0 && (await run(`${drawn} const p = look(); let blue = 0; for (let i = 0; i < p.length; i += 4) blue += p[i + 3] > 200 && p[i + 2] > 120; return blue`)) > 1000);
  // 처음 화면과 목록이 작은 그림을 그릴 때도 같은 그림을 찾는다. 그 모델의 요청만 뺀다.
  const known = problems[lost];
  await run(`await press("처음으로"); await press("규격 바꾸기"); await fill("규격", "작은 캐릭터 (1판)"); await press("이 규격 쓰기"); await see("작은 캐릭터: 64 × 64")`);

  // 방향별 묶음 (REQ-M21-04). 묶음은 도트로 줄이기 전의 그림을 가리킨다.
  await run(`await press("모든 에셋"); await press("만들기"); await press("방향별 묶음"); await see("아직 묶음이 없습니다"); await press("그림 고르러 가기"); await mark("예제 1"); await mark("예제 2"); await press("방향별로 묶기"); await see("그림마다 방향을 고르세요")`);
  await shot("set-new");
  await run(`await fill("묶음 이름", "소녀"); await fill("예제 1", "앞"); await fill("예제 2", "앞"); await see("'앞'을 고른 그림이 둘입니다")`);
  check("한 방향에 그림이 둘이면 묶지 않고 이유를 알린다", await run(`return !button("묶음 만들기")`));
  await run(`await fill("예제 2", "왼쪽"); await press("묶음 만들기"); await heading("방향별 묶음"); await see('"소녀"에 그림 2개를 묶었습니다'); await see("뒤 없음"); await see("모두 키가 같고 발이 같은 줄에 있습니다")`);
  check("같은 캐릭터의 그림을 방향별로 묶는다", await run(`return document.querySelector('nav [aria-current="step"]').ariaLabel === "만들기"`));
  await shot("sets");
  await run(`await press("그림 고르러 가기"); await mark("예제 0"); await press("방향별로 묶기"); await fill("어디에 넣을까요?", "소녀"); await wait("있던 그림", () => all("select", scope()).length === 4); await fill("예제 0", "뒤"); await press("묶음 저장"); await see("그림 3개를 묶었습니다"); await wait("뒤", () => !document.body.innerText.includes("뒤 없음")); await see("모두 키가 같고 발이 같은 줄에 있습니다")`);
  const views = await run(`const id = (await cmd("project_list")).find((p) => p.name === "시험").id; const [set] = await cmd("reference_list", { projectId: id }); return set.views.map((v) => [v.azimuth_deg, v.name])`);
  check("있는 묶음에 다른 방향을 더한다", views.join() === "0,예제 1,90,예제 2,180,예제 0", views);
  await shot("sets-three");
  // 묶으면 키와 발 위치 맞추기까지 이어서 한다 (REQ-M05-07, REQ-M05-08, REQ-M17-07)
  await shot("sets-aligned");
  const aligned = await run(`const id = (await cmd("project_list")).find((p) => p.name === "시험").id; const [set] = await cmd("reference_list", { projectId: id }); return Promise.all(set.views.map(async (v) => [v.width, v.aligned, (await cmd("asset_get", { id: v.asset_id })).row.revision_id !== v.revision_id]))`);
  // 어긋난 곳 찾기 (REQ-M20-03, REQ-M20-04)
  const checked = await run(`await see("살펴볼 곳"); return [...document.querySelectorAll("main li b")].map((b) => b.parentElement.textContent)`);
  check("작은 그림과 다른 색을 한 번씩 알리고 점수를 낮춘다", checked.length === 2 && checked[0].startsWith("앞, 왼쪽, 뒤: 그림 속 대상이 작습니다") && checked[1].startsWith("앞, 왼쪽, 뒤: 다른 그림에 없는 색") && (await run(`return all(".card").every((c) => c.textContent.includes("그림 점수 50"))`)), checked);
  await shot("sets-checked");
  // Tripo가 받는 그림 고르기 (REQ-M18-03)
  await run(`await see("Tripo에 올릴 그림 3장: 앞, 왼쪽, 뒤"); await press("고치기"); await fill("예제 0", "앞 왼쪽"); await press("묶음 저장"); await see("Tripo에 올릴 그림 2장: 앞, 왼쪽")`);
  const left = await run(`return [...document.querySelectorAll('main [aria-label="Tripo에 올릴 그림"] li')].map((l) => l.textContent)`);
  check("TC-M18-03 Tripo가 받지 않는 방향은 이유와 함께 뺀다", left.join() === "앞 왼쪽: Tripo는 앞, 왼쪽, 뒤, 오른쪽 그림만 받아서 뺐습니다.", left);
  await shot("sets-tripo");
  await run(`await press("고치기"); await fill("예제 0", "뒤"); await press("묶음 저장"); await see("Tripo에 올릴 그림 3장")`);
  check("TC-M05-07 묶은 그림을 맞추고 목록의 그림은 그대로 둔다", aligned.join() === "2048,true,true,2048,true,true,2048,true,true", aligned);
  await run(`await press("지우기"); await see("아직 묶음이 없습니다"); await press("되돌리기"); await see("오른쪽 없음"); await press("고치기"); await fill("예제 0", "넣지 않기"); await press("묶음 저장"); await see("뒤 없음")`);
  check("묶음을 지우고 되살리고, 그림을 뺀다", true);

  // Windows가 밝은 화면이어도 어둡게 보인다 (판단 147).
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
  await run(`await press("처음으로"); await heading("지금 할 일"); await see("마음에 드는지 봐 주세요")`);
  check("Windows가 밝은 화면이어도 어두운 화면이다", (await run(`return getComputedStyle(document.body).backgroundColor`)) === "rgb(11, 13, 16)");
  await shot("home-last");
  // 위쪽의 순서는 보고 있는 에셋을 따라간다.
  const step = () => run(`return wait("순서", () => document.querySelector('nav [aria-current="step"]')?.ariaLabel)`);
  await run(`await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2"); await see("이 그림을 쓰기로 했습니다")`);
  const steps = [await step()];
  await run(`await press("고치기"); await see("도트 그림으로 바꿀까요?")`);
  steps.push(await step());
  await shot("asset-last");
  await run(`await press("만들기"); await see("하나를 열면 무엇을 만들지 물어봅니다")`);
  steps.push(await step());
  await shot("library-make");
  await run(`await press("내보내기"); await see("게임으로 내보내기")`);
  steps.push(await step());
  check("위쪽 순서가 지금 하는 일을 짚는다", steps.join() === "확인하기,만들기,만들기,내보내기", steps);
  // 에셋을 넘겨도 오른쪽 단추가 제자리에 있다 (판단 155). 자세한 설정이 저절로 열리는 원본만 다르다.
  const places = await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("정보와 출처"); await press("정보와 출처"); await press("모든 에셋"); await wait("첫 에셋", () => all('[role="option"]')[0]).then((t) => t.click());
    const found = { "다음": new Set(), "밝은 바탕": new Set(), "큰 단추": new Set() };
    const at = (b) => { const r = b.getBoundingClientRect(); return Math.round(r.left) + "," + Math.round(r.top); };
    let seen = 0;
    const tall = [];
    for (;;) {
      await wait("에셋 " + seen, () => document.querySelector(".dock") && document.body.innerText.includes((seen + 1) + " / "));
      await new Promise((r) => setTimeout(r, 250));
      if (!document.querySelector(".side")) {
        for (const name of ["다음", "밝은 바탕"]) { const b = all("button").find((b) => (b.ariaLabel || b.innerText.trim()) === name); if (b) found[name].add(at(b)); }
        const go = document.querySelector(".dock .btn-go"); if (go) found["큰 단추"].add(at(go));
        const dock = document.querySelector(".dock"); if (dock.offsetHeight !== 148) tall.push(document.querySelector("h1").innerText + " " + dock.offsetHeight + ": " + dock.innerText.slice(0, 200));
      }
      seen++;
      if (!button("다음")) break;
      await press("다음");
    }
    return { seen, tall, ...Object.fromEntries(Object.entries(found).map(([k, v]) => [k, [...v]])) }`);
  check("에셋을 넘겨도 오른쪽 단추가 움직이지 않는다", places.seen > 10 && [places["다음"], places["밝은 바탕"], places["큰 단추"]].every((p) => p.length === 1), places);
  await run(`await press("모든 에셋"); await openTile("robot glb"); await heading("robot glb"); await openSide("정보와 출처"); await press("다음"); await wait("다음 에셋", () => document.querySelector("h1").innerText !== "robot glb")`);
  check("열어 둔 정보와 출처가 다음 에셋에서도 열려 있다", await run(`return !!(await wait("정보", () => document.querySelector(".side"))).innerText.includes("정보와 출처")`));
  await run(`await press("정보와 출처")`);
  // 바탕을 밝게 하면 어두운 그림이 드러난다. 다른 에셋을 열어도 그대로다.
  await run(`await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2"); await press("밝은 바탕"); await press("모든 에셋"); await openTile("robot"); await see("무엇을 만들까요?"); await wait("모양", () => document.querySelector("[data-size]")?.dataset.size)`);
  check("고른 바탕이 다른 에셋에서도 그대로다", (await run(`return getComputedStyle(document.querySelector(".stage")).backgroundColor`)) === "rgb(228, 228, 231)");
  await shot("stage-light");
  await run(`await press("어두운 바탕"); await press("모든 에셋"); await openTile("예제 2"); await heading("예제 2")`);
  check("규격을 바꿔도 지난 결과의 기준점은 그대로다", await run(`return !!document.querySelector('[title="기준점 (64, 116)"]')`));
  // 빙 돌려 찍은 영상 (REQ-M02-09, REQ-M20-05). 영상은 진짜라 재생되고, 그림은 시험용 실행 파일이 꺼낸다.
  pick(join(process.cwd(), "tests/fixtures/video/turn.mp4"));
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("turn"); await see("2초, 128 × 128")`);
  check("영상을 볼 수 있다", (await run(`await wait("영상을 읽음", () => document.querySelector("video")?.readyState >= 1); return document.querySelector("video").videoWidth`)) === 128);
  await run(`await press("방향별 그림 고르기"); await see("그림 49장을 살펴보았습니다. 흐린 그림 1장, 똑같은 그림 1장은 뺐습니다."); await see("1. 앞모습을 누르세요")`);
  check("얼굴의 방향을 답하기 전에는 묶을 수 없다", !(await run(`return document.querySelector("dialog").innerText.includes("묶음 만들기")`)));
  await run(`await press("왼쪽을 봅니다"); await see("그림 4개로 묶음 만들기"); await press("뒤: 다음 그림으로")`);
  await shot("turntable");
  await run(`await press("그림 4개로 묶음 만들기"); await heading("방향별 묶음"); for (const s of ["앞", "왼쪽", "뒤", "오른쪽"]) await see("turn " + s); const id = (await cmd("project_list")).find((p) => p.name === "시험").id; await wait("맞춘 그림", async () => (await cmd("reference_list", { projectId: id }))[0].views.every((v) => v.aligned)); await see("Tripo에 올릴 그림 4장")`);
  await shot("turntable-set");
  check("영상에서 고른 네 방향이 맞춘 묶음이 된다", true);
  // Tripo에 올릴 자료와 받은 모델 (REQ-M18-10, REQ-M22-04)
  const handed = join(temp, "Tripo");
  mkdirSync(handed);
  pick(handed);
  await run(`await wait("소녀 묶음", () => [...(document.querySelector('[aria-label="소녀"]')?.querySelectorAll("button") ?? [])].find((b) => b.innerText.trim() === "폴더에 담기")).then((b) => b.click()); await see("그림 2장과 올리는 방법을 넣었습니다"); await see("받은 모델 넣기")`);
  const [folder] = readdirSync(handed);
  check("올릴 그림과 안내 글을 폴더에 담는다", folder === "소녀 Tripo에 올리기" && readdirSync(join(handed, folder)).sort().join() === "1 앞.png,2 왼쪽.png,읽어 주세요.txt", folder);
  await shot("handoff");
  pick(join(models, "ball.glb"));
  await run(`await press("받은 모델 넣기"); await press("모델 파일 고르기"); await see("ball.glb"); await fill("어떤 요금제로 만들었나요?", "유료 요금제, 비공개"); await see("약관 PDF 고르기")`);
  await shot("handoff-receive");
  await run(`await press("모델 넣기"); await heading("ball"); await openSide("정보와 출처"); await see('"소녀" 묶음의 앞, 왼쪽 그림으로 '); await see("유료 요금제, 비공개"); await see("상업용으로 내보낼 수 없음"); await see("(증빙 없음)")`);
  check("TC-M18-10 받은 모델에 올린 그림과 요금제가 남는다", true);
  const paper = join(temp, "약관.pdf");
  writeFileSync(paper, "%PDF-1.7");
  pick(paper);
  await run(`await press("출처 고치기"); await press("증빙 넣기"); await wait("증빙", () => scope().innerText.includes("(증빙 있음)")); await press("닫기"); await see("(증빙 있음)")`);
  check("TC-M22-04 약관 사본을 넣으면 그 부족함이 풀린다", !(await run(`return document.querySelector(".side").innerText.includes("증빙 없음")`)));
  await shot("handoff-asset");
  // 그림 한 장으로 시작하기와 순서 표시 (REQ-M17-07)
  await run(`await press("모든 에셋"); await openTile("예제 1"); await heading("예제 1"); await press("고치기"); await openSide("자세한 설정"); await press("이 그림으로 시작하기"); await heading("방향별 묶음"); await see("Tripo에 올릴 그림 1장")`);
  const paths = await run(`return Object.fromEntries(["예제 1", "소녀"].map((n) => { const panel = document.querySelector('[aria-label="' + n + '"]'); return [n, [panel.querySelector('[aria-current="step"]')?.innerText.trim() ?? "", panel.innerText.includes("받은 모델 1개 보기")]]; }))`);
  check("TC-M17-07 그림 한 장으로 시작해 올릴 준비까지 하고, 묶음마다 다음 할 일을 짚는다", paths["예제 1"][0].includes("폴더에 담기") && !paths["예제 1"][1] && paths["소녀"][0] === "" && paths["소녀"][1], paths);
  await shot("template");
  // 만드는 칸이 열려 있지 않아도 새 결과가 열린다. 옛 결과를 골라 보는 중이면 그대로 둔다.
  await run(`await press("모든 에셋"); await fill("이름이나 태그 찾기", "예제 0"); await openTile("예제 0"); await heading("예제 0")`);
  const cut = (width, height) => `const project = (await cmd("project_list")).find((p) => p.name === "시험").id;
    const page = await cmd("asset_list", { filter: { project_id: project, category: null, rights: null, state: null }, after: null });
    const { revisions } = await cmd("asset_get", { id: page.rows.find((r) => r.name === "예제 0").id });
    await cmd("sheet_split", { projectId: project, revisionId: revisions.at(-1).id, options: { width: ${width}, height: ${height}, margin: 0, spacing: 0, duration_ms: 100, rows: [] } });
    const results = () => all('[aria-label="만든 결과"] button[aria-pressed]').map((b) => b.ariaPressed);
    await wait("새 결과", () => results().length > revisions.length); await new Promise((r) => setTimeout(r, 1000));`;
  const followed = await run(`${cut(50, 80)} return results().at(-1)`);
  check("보고 있는 동안 생긴 결과가 저절로 열린다", followed === "true", followed);
  const stayed = await run(`all('[aria-label="만든 결과"] button[aria-pressed]')[0].click(); ${cut(25, 40)} return results()`);
  check("옛 결과를 보는 중에는 그대로 둔다", stayed[0] === "true" && stayed.at(-1) === "false", stayed);
  await shot("followed");
  // 작업 목록에는 모든 프로젝트의 작업이 있다.
  const chosen = await run(`await fill("프로젝트", "대량 목록"); await press("작업"); (await wait("맨 위 작업", () => document.querySelector("tbody button"))).click(); await press("에셋 열기"); await heading("예제 0"); return document.querySelector('[aria-label="프로젝트"]').selectedOptions[0].text`);
  check("작업에서 연 에셋은 그 프로젝트에서 보인다", chosen === "시험", chosen);
  // 다른 프로젝트에서 가져오기 (REQ-M03-05). 쓰기로 한 것만 나오고, 가져오면 바로 쓸 수 있다.
  await run(`await fill("프로젝트", "대량 목록"); await see("출처를 확인할 에셋"); await press("가져오기"); await press("다른 프로젝트에서 가져오기"); await heading("다른 프로젝트에서 가져오기"); await fill("가져올 프로젝트", "시험"); await tile("")`);
  const offered = await run(`return { names: all('[role="option"]').map((o) => o.innerText), step: document.querySelector('[aria-current="step"]').ariaLabel, ready: !!button("가져오기") }`);
  check("TC-M03-05 다른 프로젝트에서 쓰기로 한 에셋만 고를 수 있다", offered.names.length > 0 && offered.names.every((t) => t.includes("쓰기로 함")) && offered.step === "가져오기", offered);
  const wanted = await run(`const card = all('[role="option"]')[0]; const name = card.querySelector(".font-semibold").innerText; card.click(); await press("1개 가져오기"); await see("에셋 1개를 가져왔습니다"); await heading("에셋 1개"); return name`);
  await shot("shared");
  const came = await run(`all('[role="option"]')[0].click(); await see("쓰기로 했습니다"); await openSide("정보와 출처"); await see("출처와 권리"); return document.querySelector("main").innerText`);
  check("TC-M03-05 가져온 에셋은 쓰기로 한 채로 오고 어디서 왔는지 보인다", came.includes(`시험 프로젝트의 ${wanted}에서 가져온 것`) && !came.includes("원본은 그대로 쓸 때만"), { wanted, came });
  await shot("shared-info");
  // 출처를 고치러 원래 에셋을 열면 그 프로젝트로 옮겨 간다. 이쪽 규격으로 저쪽 에셋을 고치지 않게 한다.
  const origin = await run(`await press("${wanted}"); await see("쓰기로 했습니다"); await new Promise((r) => setTimeout(r, 500)); return document.querySelector('[aria-label="프로젝트"]').selectedOptions[0].text`);
  check("TC-M03-05 원래 에셋은 원래 프로젝트에서 열린다", origin === "시험", origin);
  await run(`await fill("프로젝트", "대량 목록"); await see("출처를 확인할 에셋")`);
  await run(`await press("가져오기"); await press("다른 프로젝트에서 가져오기"); await fill("가져올 프로젝트", "시험"); (await tile("")).parentElement; all('[role="option"]')[0].click(); await press("1개 가져오기"); await see("이미 모두 가져온 에셋입니다")`);
  await shot("share");
  check("TC-M03-05 같은 것을 두 번 가져오지 않는다", true);
  await run(`await fill("프로젝트", "시험"); await see("모든 에셋")`);
  // 기본 모델 (REQ-M07-06, TC-M07-06). 화면을 보는 시험이라 BLEND의 내용은 시험용 실행 파일이 읽지 않는다.
  const body = join(temp, "몸.blend");
  writeFileSync(body, "BLENDER-v502");
  pick(body);
  await run(`await press("모든 에셋"); await press("만들기"); await press("기본 모델"); await heading("기본 모델"); await see("아직 기본 모델이 없습니다")`);
  await shot("bases-empty");
  await run(`await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("몸"); await see("GLB로 바꿀까요?"); await openSide("정보와 출처"); await fill("무엇인가요?", "몸 전체"); await press("기본 모델로 등록"); await see("기본 모델 모두 보기")`);
  await shot("blend");
  const bases = (version) => run(`await press("기본 모델 모두 보기"); await heading("기본 모델"); return (await wait("몸", () => all("main .card").find((c) => c.innerText.includes("몸 전체, ${version}")))).innerText`);
  const asBlend = await bases("원본");
  check("TC-M07-06 등록한 BLEND의 종류, 버전, 권리와 다음 할 일이 보인다", ["몸 전체, 원본", "아직 모름", "권리 확인 안 됨", "GLB로 바꿔 주세요"].every((t) => asBlend.includes(t)), asBlend);
  await run(`all("main .card")[0].click(); await heading("몸"); await press("GLB로 바꾸기"); await see("이 모델을 쓸까요?"); await tick('"삼각형이 24개로'); await fill("사유", "시험용 모델"); await press("이 모델 쓰기"); await see("이 모델을 쓰기로 했습니다"); await openSide("정보와 출처")`);
  const made3d = await bases("2번 결과");
  check("TC-M07-06 쓰기로 한 GLB의 뼈와 버전이 보이고 출처를 채우라고 한다", ["몸 전체, 2번 결과", "뼈 2개", "출처와 권리를 채워 주세요"].every((t) => made3d.includes(t)), made3d);
  await shot("bases");
  await run(`all("main .card")[0].click(); await heading("몸"); await openSide("정보와 출처"); await press("등록 풀기"); await see("기본 모델로 등록"); await press("되돌리기"); await see("기본 모델 모두 보기")`);
  check("등록을 풀었다가 되돌릴 수 있다", (await bases("2번 결과")).includes("뼈 2개"));
  // 몸 만들기 (REQ-M07-07). 시험용 실행 파일은 체형과 상관없이 같은 모델을 준다.
  await run(`await press("몸 만들기"); await see("눈, 머리카락, 옷은 없습니다")`);
  const tall = await run(`await fill("성별", "남성"); return document.querySelector("dialog input[type=number]").value`);
  check("몸의 키는 성별을 따라 정해진다", tall === "175", tall);
  await shot("body");
  await run(`await fill("키(cm)", "16"); await see("키는 140에서 210 사이로 적어 주세요")`);
  await run(`await fill("키(cm)", "182"); await press("이 몸 만들기"); await heading("남성 청년 182cm"); await openSide("정보와 출처"); await see("남성, 청년, 키 182cm")`);
  await shot("body-made");
  const maker = await bases("1번 결과");
  check("REQ-M07-07 만든 몸이 권리와 함께 기본 모델에 들어간다", ["남성 청년 182cm", "뼈 2개", "권리 확인됨"].every((t) => maker.includes(t)), maker);
  // 붙이기 (REQ-M07-08). 등록한 것이 없으면 하는 법을 알리고, 붙인 뒤에는 몸이 뚫고 나온 곳을 알린다.
  await run(`await press("모든 에셋"); await openTile("person"); await heading("person"); if (button("원본")) await press("원본"); await openSide("자세한 설정"); await see("머리카락, 옷, 장비 붙이기"); await see("그러면 여기에 나옵니다."); if (button("붙이기")) throw new Error("붙일 것이 없는데 누를 수 있다")`);
  await shot("attach-guide");
  for (const [name, kind] of [["hat", "장비"], ["shirt", "옷"]]) {
    pick(join(models, `${name}.glb`));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await see("${name}"); await press("1개 가져오기"); await heading("${name}"); await openSide("정보와 출처"); await fill("무엇인가요?", "${kind}"); await press("기본 모델로 등록"); await see("기본 모델 모두 보기")`);
  }
  const attached = await run(`await press("모든 에셋"); await openTile("person"); await heading("person"); if (button("원본")) await press("원본"); ${drawn} await openSide("자세한 설정"); const before = look();
    await wait("붙일 것", () => all("option").some((o) => o.text === "hat")); await fill("무엇을 붙일까요?", "hat"); await fill("어디에 붙일까요?", "머리"); await press("붙이기");
    await wait("붙인 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("hat 붙인 결과"))); await new Promise((r) => setTimeout(r, 500)); return apart(before, look())`);
  await shot("attach-hat");
  check("TC-M07-08 고른 자리에 붙인 모델이 새 결과로 열린다", attached > 0.002, attached);
  const moved = await run(`await openSide("자세한 설정"); await see("방금 붙인 것 고치기 (hat)"); ${drawn} const before = look(); await fill("위로(cm)", "20"); await press("고쳐서 다시 붙이기"); await wait("고친 결과가 열림", () => all('section[aria-label="만든 결과"] button[aria-pressed]').filter((b) => b.innerText.includes("hat 붙인 결과")).length === 2 && !document.body.innerText.includes("붙이는 중")); await new Promise((r) => setTimeout(r, 800)); await openSide("자세한 설정"); return { change: apart(before, look()), up: (await control("위로(cm)")).value }`);
  await shot("attach-moved");
  check("TC-M07-08 붙인 자리를 고쳐서 다시 붙인다", moved.change > 0.002 && moved.up === "20", moved);
  const pierced = await run(`await fill("무엇을 할까요?", "다른 것 더 붙이기"); await fill("무엇을 붙일까요?", "shirt"); await press("붙이기"); await wait("옷 입은 결과가 열림", () => all('[aria-pressed="true"]').some((b) => b.innerText.includes("shirt 붙인 결과"))); await openSide("자세한 설정"); await see("밖으로 몸이 나옵니다"); await press("모양에서 보기"); await see("표시 지우기"); return { text: all("li").find((l) => l.innerText.includes("밖으로 몸이")).innerText, over: document.documentElement.scrollHeight - innerHeight }`);
  await shot("attach-pierced");
  check("TC-M07-08 여러 자세에서 몸이 옷을 뚫고 나온 곳을 알린다", ["기본", "앉기", "웅크리기"].every((p) => pierced.text.includes(p)) && pierced.over <= 0, pierced);
  // 여러 일을 한 번에 (REQ-M07-11). 원본에서 옷, 동작, 면 줄이기, 그림까지 이어서 하고 그린 시트를 연다.
  await run(`await press("원본"); await openSide("자세한 설정"); await see("여러 일을 한 번에 하기"); await wait("고를 것", () => all("label").some((l) => l.innerText.startsWith("shirt: "))); await tick("shirt: "); await tick("motion: mixamo.com"); await fill("모델을 가볍게 할까요?", "면을 절반으로"); await see("할 일: shirt 붙이기 → 동작 1개 입히기 → 2분의 1로 가볍게 하기 → 검사하기 → 그림 그리기")`);
  await shot("chain-ready");
  const steps5 = await run(`await press("한 번에 하기"); const seen = new Set(); const look5 = setInterval(() => { const t = document.querySelector(".side")?.innerText.match(/5단계 중 (\\d)단계/); if (t) seen.add(t[1]); }, 20); await wait("그린 시트", () => document.querySelector("h1")?.innerText.startsWith("person motion")); clearInterval(look5); await see('그림 1개를 만들었습니다. 모델은 "person"에 있습니다'); return [...seen]`);
  await shot("chain-sheet");
  check("TC-M07-11 옷부터 그림까지 한 번에 이어서 하고 몇 번째 단계인지 보인다", steps5.length > 1, steps5);
  const chained = await run(`await press("모든 에셋"); await openTile("person"); await heading("person"); return all('section[aria-label="만든 결과"] button[aria-pressed]').map((b) => b.innerText.trim())`);
  check("TC-M07-11 단계마다 결과가 남는다", ["shirt 붙인 결과", "motion 결과", "50% 결과"].every((n, i) => chained.at(i - 3)?.includes(n)), chained);
  await shot("chain-model");
  // 그리기 전에 멈추고 모델을 본다 (T4-04). 앞의 단계는 위에서 한 것과 같아 다시 하지 않는다.
  const model5 = await run(`const list = 'section[aria-label="만든 결과"] button[aria-pressed]'; const had = all(list).length; await press("원본"); await openSide("자세한 설정"); await wait("고를 것", () => all("label").some((l) => l.innerText.startsWith("shirt: "))); await tick("shirt: "); await tick("motion: mixamo.com"); await fill("모델을 가볍게 할까요?", "면을 절반으로"); await tick("그리기 전에 멈추고 모델 보기"); await see("→ 멈추고 모델 보기 →"); await press("한 번에 하기"); await see("그릴 모델이 준비됐습니다"); const go = button("이대로 그리기").getBoundingClientRect(); return { shown: go.bottom <= document.querySelector(".side").getBoundingClientRect().bottom, had, now: all(list).length, on: all(list).find((b) => b.getAttribute("aria-pressed") === "true").innerText.trim() }`);
  await shot("chain-pause");
  check("TC-M17-05 그리기 전에 멈춰 모델을 보여 주고, 같은 단계는 다시 하지 않는다", model5.shown && model5.had === model5.now && model5.on.includes("50% 결과"), model5);
  await run(`await press("이대로 그리기"); await wait("그린 시트", () => document.querySelector("h1")?.innerText.startsWith("person motion")); await press("모든 에셋"); await openTile("person"); await heading("person")`);
  check("TC-M17-05 이대로 그리면 시트를 연다", true);
  // 사람 모양이 아닌 뼈대에는 동작을 입힐 수 없다. 앞 단계의 결과는 남고, 까닭과 할 일이 나온다.
  const halted = await run(`await press("모든 에셋"); await openTile("robot fbx"); await heading("robot fbx"); if (button("원본")) await press("원본"); await openSide("자세한 설정"); await wait("고를 것", () => all("label").some((l) => l.innerText.startsWith("motion: "))); const last = () => all('section[aria-label="만든 결과"] button[aria-pressed]').at(-1)?.innerText; const had = last(); await tick("motion: mixamo.com"); await press("한 번에 하기"); await see("끝낸 단계의 결과는 남아 있습니다"); const side = document.querySelector(".side").innerText; await wait("남은 결과", () => last() !== had && last()?.includes("번 결과")); return side`);
  await shot("chain-halted");
  check("TC-M07-11 중간에 멈추면 까닭을 알리고 앞 단계의 결과를 남긴다", halted.includes("뼈"), halted.slice(0, 600));
  // 작업 순서 (T4-01). 단계마다 그림이 보이고, 저장했다가 다시 열면 똑같고, 다른 그림에도 그대로 한다.
  {
    const flat = (at) => png(96, (x, y, far) => (far < 0.7 ? [200, x * 2, y * 2, 255] : at(x, y)));
    writeFileSync(join(temp, "공 하나.png"), flat(() => [20, 90, 160, 255]));
    writeFileSync(join(temp, "공 둘.png"), flat(() => [240, 240, 240, 255]));
    writeFileSync(join(temp, "얼룩 배경.png"), flat((x, y) => [(x * 37 + y * 91) % 255, (x * 53) % 255, (y * 71) % 255, 255]));
    pick(join(temp, "공 하나.png"), join(temp, "공 둘.png"), join(temp, "얼룩 배경.png"));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("3개 가져오기"); await see("모든 에셋 보기"); await press("작업 순서"); await see("아직 저장한 순서가 없습니다"); await press("새 순서 만들기"); await see("도트로 줄이기 다음");
      window.strip = () => all('section[aria-label="하는 순서"] button[aria-pressed]').map((b) => b.innerText.trim());
      window.drawn2 = () => wait("단계마다 그림", () => { const pics = all('section[aria-label="하는 순서"] img'); return pics.length === strip().length && pics.every((i) => i.complete && i.naturalWidth); });
      window.view = async (name) => { await press("다른 그림으로 보기"); await press(name); await wait("고른 그림", () => !document.querySelector("dialog[open]")); };
      await view("공 하나"); await drawn2()`);
    const plain = await run(`return strip()`);
    await run(`await press("도트로 줄이기 뒤에 단계 넣기"); await see("어떤 단계를 넣을까요?"); all("dialog button").find((b) => b.innerText.startsWith("외곽선 두르기")).click(); await see("외곽선 두르기 다음"); await drawn2()`);
    const lined = await run(`return strip()`);
    await shot("order-edit");
    check("TC-M17-06 누른 자리에 단계를 넣고 단계마다 그림이 보인다", plain[1] === "배경 지우기" && lined.indexOf("외곽선 두르기") === lined.indexOf("도트로 줄이기") + 2, { plain, lined });
    const taken = await run(`await press("빼기"); await see("단계를 뺐습니다"); const out = strip(); await press("되돌리기"); await see("되돌렸습니다"); return { out, back: strip() }`);
    check("TC-M17-06 단계를 빼고 되돌린다", taken.out.join() === plain.join() && taken.back.join() === lined.join(), taken);
    await run(`await view("얼룩 배경"); await wait("멈춘 단계", () => strip()[1].startsWith("멈췄습니다")); all('section[aria-label="하는 순서"] button[aria-pressed]')[1].click(); await see("배경이 한 가지 색이 아니라"); await see("설정에서 받은 AI 모델로 지웁니다"); all('section[aria-label="하는 순서"] button[aria-pressed]')[2].click(); await see("앞의 “배경 지우기”에서 멈춰")`);
    await shot("order-stopped");
    check("TC-M17-06 미리 볼 수 없는 단계는 까닭을 알린다", true);
    const kept = await run(`await view("공 하나"); await drawn2(); const first = (await cmd("order_list"))[0]; const name = await control("순서의 이름"); name.focus(); await fill("순서의 이름", "공 도트"); name.blur(); await press("작업 순서 목록으로"); await press("공 도트 열기"); await drawn2(); const again = (await cmd("order_list"))[0]; return { first, again, strip: strip() }`);
    check("TC-M17-06 저장한 순서를 다시 열면 똑같다", JSON.stringify(kept.first.recipe) === JSON.stringify(kept.again.recipe) && kept.again.name === "공 도트" && kept.strip.join() === lined.join(), kept);
    const nodes = JSON.stringify(kept.again.recipe.nodes);
    const latest = (name) => run(`const p = (await cmd("project_list")).find((p) => p.name === "시험"); const page = await cmd("asset_list", { filter: { project_id: p.id, category: null, rights: null, state: null, text: "${name}" }, after: null }); return (await cmd("asset_get", { id: page.rows[0].id })).revisions[0].recipe`);
    await run(`await press("이 그림에 하기"); await see("이 그림을 쓸까요?"); await press("이 순서 저장하기"); await wait("단계 그림", () => all("dialog img").length === ${lined.length - 1}); await fill("이름", "결과에서 저장")`);
    await shot("order-save");
    const twin = await run(`await press("저장"); await see("순서를 저장했습니다"); return (await cmd("order_list")).find((o) => o.name === "결과에서 저장").recipe`);
    check("TC-M17-06 만든 그림에서 저장한 순서도 같다", JSON.stringify(twin.nodes) === nodes && JSON.stringify((await latest("공 하나")).nodes) === nodes, twin);
    await run(`await press("모든 에셋"); await mark("공 둘"); await mark("얼룩 배경"); await press("저장한 순서로 하기"); await see("그림 2개에 할 순서를 고르세요")`);
    await shot("order-use");
    const outcome = await run(`all("dialog button").find((b) => b.innerText.startsWith("공 도트")).click(); await see("끝나면 확인하기에 모입니다"); const job = await wait("끝난 작업", async () => { const j = (await cmd("job_list"))[0]; return j.state !== "queued" && j.state !== "running" && j; }); return (await cmd("job_items", { id: job.id })).map((i) => [i.state, i.error?.detail ?? ""])`);
    check("TC-M17-06 다른 그림에 똑같이 하고, 못 한 그림은 할 일을 알린다", JSON.stringify((await latest("공 둘")).nodes) === nodes && outcome.some(([s]) => s === "succeeded") && outcome.some(([s, why]) => s === "failed" && why.includes("AI 모델을 받은 뒤")), outcome);
    await run(`await press("작업 순서"); await press("공 도트 지우기"); await see('"공 도트" 순서를 지웠습니다'); await wait("지워짐", () => !button("공 도트 열기")); await press("되돌리기"); await wait("돌아옴", () => button("공 도트 열기"))`);
    await shot("order-list");
    check("TC-M17-06 지운 순서를 되돌린다", true);
  }
  // 순서와 규격을 파일로 주고받기 (T4-02). 있던 것은 그대로 두고, 이름이 겹치면 번호를 붙인다.
  {
    const file = join(temp, "공 도트.atlas.json");
    pick(file);
    await run(`await press("작업 순서"); await press("공 도트 파일로 보내기"); await see("이 프로젝트의 규격도 함께 넣기")`);
    await shot("order-send");
    await run(`await press("저장할 곳 고르기"); await see('"공 도트.atlas.json" 파일을 만들었습니다')`);
    const sent = JSON.parse(readFileSync(file, "utf8"));
    const counts = () => run(`return [(await cmd("order_list")).length, (await cmd("preset_list")).length]`);
    const before = await counts();
    await run(`await press("파일에서 가져오기"); await see("가져왔습니다: 순서 “공 도트”, 규격")`);
    const same = await counts();
    check("TC-M04-04 보낸 파일을 다시 열어도 늘지 않는다", sent.orders[0].name === "공 도트" && sent.presets.length === 1 && String(before) === String(same), { sent, before, same });
    // 다른 PC에서 온 것처럼 내용과 팔레트를 바꾼다.
    sent.orders[0].value.nodes.find((n) => n.type === "outline").params.color = [9, 9, 9];
    for (const n of sent.orders[0].value.nodes) if (n.type === "palette_map") n.params.palette_revision_id = "다른 PC";
    sent.presets[0].value.palette_revision_id = "다른 PC";
    sent.palettes = { "다른 PC": { file: "친구의 색.hex", text: "102030\nfafafa\n" } };
    writeFileSync(file, JSON.stringify(sent));
    await run(`await press("파일에서 가져오기"); await see("순서 “공 도트 2”"); await see("팔레트 1개"); await wait("새 순서", () => button("공 도트 2 열기"))`);
    await shot("order-receive");
    const got = await run(`const p = (await cmd("preset_list")).find((p) => p.name === ${JSON.stringify(`${sent.presets[0].name} 2`)}); const page = await cmd("asset_list", { filter: { project_id: (await cmd("project_list")).find((p) => p.name === "시험").id, category: "palette", rights: null, state: null, text: "친구의 색" }, after: null }); return { palette: p?.spec.palette_revision_id, made: page.rows.map((r) => [r.revision_id, r.name]) }`);
    check("TC-M04-04 이름이 겹치면 따로 두고 팔레트를 이어 준다", got.made.length === 1 && got.palette === got.made[0][0], got);
    writeFileSync(file, '{"frames":{}}');
    await run(`await press("파일에서 가져오기"); await see("ATLAS STUDIO에서 보낸 파일이 아닙니다")`);
    check("TC-M04-04 다른 파일은 까닭을 알리고 가져오지 않는다", String(await counts()) === String([before[0] + 1, before[1] + 1]));
    // 규격 창에서도 주고받는다. 가져온 규격이 바로 골라진다.
    sent.presets[0].name = "친구의 규격";
    sent.presets[0].value.anchor.x += 1;
    writeFileSync(file, JSON.stringify({ ...sent, orders: [] }));
    await run(`await press("처음으로"); await press("규격 바꾸기"); await press("파일에서 가져오기"); await see("가져왔습니다: 규격 “친구의 규격”")`);
    await shot("preset-receive");
    const back = await run(`await press("이 규격을 파일로 보내기"); await see('"공 도트.atlas.json" 파일을 만들었습니다'); const s = await control("규격"); return s.selectedOptions[0].text`);
    const again = JSON.parse(readFileSync(file, "utf8"));
    check("TC-M04-04 규격 창에서도 주고받는다", back.startsWith("친구의 규격") && again.presets[0].name === "친구의 규격" && Object.keys(again.palettes).length === 1, { back, again });
    await run(`document.querySelector("dialog[open]").close()`);
  }
  // 멈추고 확인하기 (T4-04). 배경을 지운 뒤에 멈추고, 마음에 안 드는 것을 빼고 이어서 한다.
  {
    const ball = (blue) => png(96, (x, y, far) => (far < 0.7 ? [200, x * 2, y * 2, 255] : [20, 200, blue, 255]));
    const names = ["첫 공", "가운데 공", "끝 공"];
    names.forEach((n, i) => { writeFileSync(join(temp, `${n}.png`), ball(40 + i)); });
    pick(...names.map((n) => join(temp, `${n}.png`)));
    const strip = `all('section[aria-label="하는 순서"] button[aria-pressed]').map((b) => b.innerText.trim())`;
    const paused = await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("3개 가져오기"); await see("모든 에셋 보기"); await press("작업 순서"); await press("새 순서 만들기"); await see("도트로 줄이기 다음"); const name = await control("순서의 이름"); name.focus(); await fill("순서의 이름", "보고 하기"); name.blur(); await press("배경 지우기 뒤에 단계 넣기"); await see("어떤 단계를 넣을까요?"); all("dialog button").find((b) => b.innerText.startsWith("멈추고 확인하기")).click(); await see("멈추고 확인하기 다음"); await wait("단계마다 그림", () => { const pics = all('section[aria-label="하는 순서"] img'); return pics.length === ${strip}.length && pics.every((i) => i.complete && i.naturalWidth); }); return ${strip}`);
    await shot("pause-order");
    check("TC-M17-05 순서에 멈추는 곳을 넣는다", paused[2] === "멈추고 확인하기", paused);
    const follow = (count) => `await press("저장한 순서로 하기"); await see("그림 ${count}개에 할 순서를 고르세요"); all("dialog button").find((b) => b.innerText.startsWith("보고 하기")).click(); await see("멈추면 “작업”에서 보고 이어서 하세요");`;
    const seen = await run(`await press("모든 에셋"); for (const n of ${JSON.stringify(names)}) await mark(n); ${follow(3)} await wait("점", () => document.querySelector('[aria-label="확인을 기다리는 작업이 있습니다"]')); await press("처음으로"); await see("멈춰서 기다리는 작업 1개"); await press("보고 정하기"); await see("여기까지 했습니다. 이어서 할까요?"); await wait("그림", () => { const pics = all('section[aria-label="보고 정하기"] img'); return pics.length === 3 && pics.every((i) => i.complete && i.naturalWidth); }); return all('section[aria-label="보고 정하기"] li').map((l) => l.innerText.trim())`);
    await shot("pause-look");
    await run(`all('section[aria-label="보고 정하기"] li button').find((b) => b.innerText.includes("가운데 공")).click(); await see("뺌: 가운데 공.png"); await see("1개 빼고 계속")`);
    await shot("pause-pick");
    const ended = await run(`const id = (await cmd("job_list"))[0].id; await press("1개 빼고 계속"); await wait("끝", async () => (await cmd("job_list")).find((j) => j.id === id).state === "succeeded"); await see("끝나면 결과는 확인하기에 모입니다"); await wait("정하는 칸이 닫힘", () => !document.querySelector('section[aria-label="보고 정하기"]')); return { items: (await cmd("job_items", { id })).map((i) => [i.label, i.state]), row: all("tr").find((r) => r.innerText.includes("변환")).innerText.replace(/\\s+/g, " ") }`);
    await shot("pause-done");
    const state = (label) => ended.items.find(([l]) => l === label)?.[1];
    check("TC-M17-05 멈춘 그림을 보고 고른 것만 이어서 한다", String(seen) === String(names.map((n) => `${n}.png`)) && state("첫 공.png") === "succeeded" && state("가운데 공.png") === "skipped", { seen, ended });
    check("TC-M17-05 멈춘 작업도 그림 수대로 센다", ended.items.length === 3 && ended.row.includes("변환 3개") && ended.row.includes("2 / 3"), ended);
    // 뒤의 단계만 고치면 이미 본 그림은 다시 묻지 않는다.
    const again = await run(`await press("작업 순서"); await press("보고 하기 열기"); await see("하는 순서"); await press("도트로 줄이기 뒤에 단계 넣기"); all("dialog button").find((b) => b.innerText.startsWith("외곽선 두르기")).click(); await see("외곽선 두르기 다음"); await press("모든 에셋"); await mark("첫 공"); ${follow(1)} const job = await wait("끝난 작업", async () => { const j = (await cmd("job_list"))[0]; return j.state !== "queued" && j.state !== "running" && j; }); return [job.state, job.total]`);
    check("TC-M17-05 뒤의 단계만 고치면 다시 묻지 않는다", String(again) === "succeeded,1", again);
    // 순서 화면에서 하나만 해도 정하는 화면으로 간다. 그만두면 만들지 않는다.
    const quit = await run(`await press("작업 순서"); await press("보고 하기 열기"); await see("하는 순서"); await press("다른 그림으로 보기"); await press("끝 공"); await wait("고른 그림", () => !document.querySelector("dialog[open]")); await press("배경 지우기 뒤에 단계 넣기"); all("dialog button").find((b) => b.innerText.startsWith("튀는 점 지우기")).click(); await see("튀는 점 지우기 다음"); await press("이 그림에 하기"); await see("앱을 껐다 켜도 정할 때까지 기다립니다"); await wait("그림", () => document.querySelector('section[aria-label="보고 정하기"] img')?.naturalWidth)`);
    await shot("pause-one");
    const stopped = await run(`await press("그만두기"); return await wait("취소", async () => { const j = (await cmd("job_list"))[0]; return j.state !== "queued" && j.state !== "running" && j.state !== "awaiting_review" && j.state; })`);
    check("TC-M17-05 그만두면 이어서 하지 않는다", stopped === "cancelled", { stopped, quit });
  }
  // 타일셋과 맵 (T5-02). 타일로 나누고, 엔진과 맵 편집기의 파일을 함께 내보낸다. 사람이 고친 파일은 덮지 않는다.
  {
    // 16픽셀 타일 다섯 칸씩 다섯 줄. 끝에 3픽셀이 남고, 마지막 칸은 비었다.
    const picture = png(83, (x, y) => {
      const [c, r, a, b] = [x >> 4, y >> 4, x & 15, y & 15];
      return c > 4 || r > 4 || (c === 4 && r === 4) ? [0, 0, 0, 0] : [c * 50, r * 50, 40 + a * 6 + b * 6, 255];
    });
    writeFileSync(join(temp, "마을 타일.png"), picture);
    pick(join(temp, "마을 타일.png"));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await fill("분류", "타일"); await press("1개 가져오기"); await heading("마을 타일"); await press("타일로 나누기"); await fill("타일 너비", "200"); await see("타일이 그림보다 큽니다"); await fill("타일 너비", "16"); await see("타일 25개로 나눕니다. 한 줄에 5개씩 5줄입니다."); await see("오른쪽 3픽셀, 아래 3픽셀이 남아 뺍니다")`);
    await shot("tile-split");
    await run(`await press("나누기"); await see("이 그림을 쓸까요?"); await openSide("정보와 출처"); await see("빈 칸 1개는 타일로 쓰지 않습니다")`);
    await shot("tile-done");
    check("TC-M13-01 타일로 나누면 남은 곳과 빈 칸을 알린다", true);
    const made = await run(`await press("고치기"); await see("타일로 나눈 그림에서 바꿉니다"); const dot = await control("도트 크기"); return { dot: dot.value, dots: [...dot.options].map((o) => o.value), size: all("select").some((s) => s.labels[0]?.innerText.includes("결과 크기")) }`);
    await shot("tile-make");
    check("TC-M13-01 타일의 크기는 바꾸지 않는다", !made.size && made.dots.every((d) => 16 % d === 0), made);
    const game = join(temp, "타일 게임");
    mkdirSync(game);
    pick(game);
    await run(`await press("도트 그림 만들기"); await see("이 그림을 쓸까요?"); await openSide("정보와 출처"); await wait("검사 통과", () => button("이 그림 쓰기")); await press("이 그림 쓰기"); await press("폴더로 내보내기"); await press(button("폴더 바꾸기") ? "폴더 바꾸기" : "내보낼 폴더 고르기"); await fill("용도", "비상업용"); await fill("쓸 게임 엔진", "Godot"); await see("함께 두는 파일: .tres, .tscn"); await fill("맵을 그릴 곳", "LDtk"); await see("함께 두는 파일: .tres, .tscn, .ldtk")`);
    await shot("tile-export");
    await run(`await press("1개 내보내기"); await see("폴더로 내보냈습니다")`);
    const files = readdirSync(join(game, "tile")).sort();
    check("TC-M13-03 고른 맵 편집기의 파일이 함께 나간다", [".ldtk", ".png", ".tres", ".tscn"].every((e) => files.includes(`마을 타일${e}`)), files);
    const map = join(game, "tile", "마을 타일.ldtk");
    writeFileSync(map, "사람이 그린 맵");
    await run(`await press("처음으로"); await press("모든 에셋"); await mark("마을 타일"); await press("1개 내보내기"); await see("이미 있는 .tres, .tscn, .ldtk 파일은"); await tick("기존 파일"); await press("1개 내보내기"); await see("폴더로 내보냈습니다")`);
    await shot("tile-again");
    check("TC-M13-03 사람이 고친 맵은 다시 내보내도 남는다", readFileSync(map, "utf8") === "사람이 그린 맵");
    writeFileSync(join(temp, "들판.tmx"), '<map version="1.10" tiledversion="1.12.2" width="30" height="20" tilewidth="16" tileheight="16"><properties><property name="배경음" value="a"/></properties><tileset firstgid="1" source="없는 것.tsx"/><layer name="바닥"/><objectgroup name="사람"/><future/></map>');
    pick(join(temp, "들판.tmx"));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await press("모든 에셋 보기"); await openTile("들판"); await heading("들판"); await see("30 × 20칸"); await see("바닥 (타일), 사람 (물체)"); await see("배경음"); await see("없는 것.tsx"); await see("future"); await see("원본에는 그대로 남아 있습니다")`);
    await shot("map");
    check("TC-M13-02 맵에 든 것과 모르는 항목, 빠진 파일을 보여 준다", true);
  }
  // 화면용 그림과 폰트 (T5-03). 늘어나는 부분을 정하고, 큰 그림과 폰트를 함께 내보낸다. 라이선스를 모르는 폰트는 막는다.
  {
    // 테두리가 왼쪽 3, 위 2, 오른쪽 5, 아래 4픽셀인 단추.
    writeFileSync(join(temp, "시작 단추.png"), png(24, (x, y) => (x < 3 || y < 2 || x > 18 || y > 19 ? [30, 30, 40, 255] : [200, 80, 60, 255])));
    pick(join(temp, "시작 단추.png"));
    const guess = await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await fill("분류", "UI"); await press("1개 가져오기"); await heading("시작 단추"); await fill("도트 크기", "1픽셀 (이미 도트인 그림)"); await press("도트 그림 만들기"); await see("이 그림을 쓸까요?"); await press("늘어나는 부분 정하기"); await see("선 안쪽만 늘어납니다"); await wait("짐작한 값", () => control("왼쪽")); return Promise.all(["왼쪽", "위", "오른쪽", "아래"].map(async (n) => (await control(n)).value))`);
    check("TC-M14-01 늘어나는 부분을 그림에서 짐작한다", guess.join() === "3,2,5,4", guess);
    await shot("nine");
    await run(`await fill("왼쪽", "20"); await see("늘어나는 가운데가 없습니다"); if (button("이대로 정하기")) throw new Error("잘못된 값을 막지 않는다"); await fill("왼쪽", "3"); await press("이대로 정하기"); await see("이 그림을 쓸까요?"); await see("늘어나는 부분 고치기"); await wait("검사 통과", () => button("이 그림 쓰기")); await press("이 그림 쓰기"); await see("이 그림을 쓰기로 했습니다")`);
    await shot("nine-done");
    pick(join(process.cwd(), "tests/fixtures/font/tiny.ttf"));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("tiny"); await see("한글 3자 (모두 11,172자). 게임에 넣기 허용."); await wait("글자", () => all("textarea").find((t) => t.value.includes("다람쥐")))`);
    const drawn = await run(`const box = all("textarea").find((t) => t.value.includes("다람쥐")); const pen = document.createElement("canvas").getContext("2d"); const wide = (font) => { pen.font = "40px " + font; return pen.measureText("Wi").width; }; const name = getComputedStyle(box).fontFamily; return { name, own: wide(name), other: wide("sans-serif") }`);
    await shot("font");
    check("TC-M14-02 폰트로 글자를 그려 보인다", drawn.own !== drawn.other, drawn);
    const game = join(temp, "화면 게임");
    mkdirSync(game);
    pick(game);
    await run(`await see("내보내려면 라이선스도 적어야 합니다"); await press("이 폰트 쓰기"); await see("이 폰트를 쓰기로 했습니다"); await openSide("정보와 출처"); await see("폰트 정보"); await press("모든 에셋"); await mark("시작 단추"); await mark("tiny"); await press("2개 내보내기"); await press(button("폴더 바꾸기") ? "폴더 바꾸기" : "내보낼 폴더 고르기"); await fill("용도", "비상업용"); await fill("쓸 게임 엔진", "Godot"); await fill("화면용 그림 크기", "3배까지"); await see("2배, 3배 그림도 함께 둡니다."); await see("늘려 쓰는 Godot 파일도 함께 둡니다."); await see("폰트의 라이선스를 확인해 주세요")`);
    await shot("ui-export-blocked");
    check("TC-M14-02 라이선스를 모르는 폰트는 취미 게임으로도 내보내지 않는다", await run(`return !button("2개 내보내기")`));
    pick(join(process.cwd(), "tests/fixtures/font/make.py"));
    await run(`await press("라이선스 적기"); await fill("얻은 방법", "스토어·무료 배포"); await fill("라이선스 추가", "새 라이선스 입력"); await press("폰트에 적힌 OFL로 채우기"); await see("폰트만 따로 팔 수는 없습니다"); await press("증빙 파일 고르기"); await see("make.py")`);
    await shot("font-license");
    await run(`await press("저장"); await wait("막힘이 풀림", () => !document.body.innerText.includes("폰트의 라이선스를 확인해 주세요") && button("2개 내보내기")); await press("2개 내보내기"); await see("폴더로 내보냈습니다")`);
    await shot("ui-export");
    const files = [readdirSync(join(game, "ui")), readdirSync(join(game, "font"))].flat().sort();
    check("TC-M14-01 배율별 그림과 폰트가 함께 나간다", ["시작 단추.png", "시작 단추@2x.png", "시작 단추@3x.png", "시작 단추.tscn", "시작 단추@3x.tres", "tiny.ttf"].every((f) => files.includes(f)), files);
  }
  // 소리 고치기 (T5-05). 파형을 보며 자르고, 크기와 반복을 정하고, Godot에서 저절로 반복하게 내보낸다.
  {
    // 0.5초 가운데 0.1초부터 0.4초까지만 소리가 난다.
    const wav = Buffer.alloc(44 + 22_050);
    wav.write("RIFF", 0); wav.writeUInt32LE(36 + 22_050, 4); wav.write("WAVEfmt ", 8);
    [[16, 16], [1, 20, 2], [1, 22, 2], [22_050, 24], [44_100, 28], [2, 32, 2], [16, 34, 2]].forEach(([v, at, size = 4]) => { wav.writeUIntLE(v, at, size); });
    wav.write("data", 36); wav.writeUInt32LE(22_050, 40);
    for (let i = 2205; i < 8820; i++) wav.writeInt16LE(Math.round(Math.sin(i / 7) * 9000), 44 + i * 2);
    writeFileSync(join(temp, "바람 소리.wav"), wav);
    pick(join(temp, "바람 소리.wav"));
    const shape = await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("바람 소리"); const line = await wait("파형", () => document.querySelector('svg[aria-label="소리의 모양"] path')); return line.getAttribute("d").split("M").slice(1).map((s) => Number(s.split("V")[1]) - 1)`);
    const loud = shape.map((v, i) => (v > 0.5 ? i / shape.length : -1)).filter((v) => v >= 0);
    check("TC-M16-01 파형이 소리가 나는 자리를 보여 준다", Math.abs(loud[0] - 0.2) < 0.02 && Math.abs(loud.at(-1) - 0.8) < 0.02, [loud[0], loud.at(-1)]);
    const cut = await run(`await press("앞뒤 조용한 곳 빼기"); return [(await control("시작(초)")).value, (await control("끝(초)")).value]`);
    check("TC-M16-02 앞뒤의 조용한 곳을 한 번에 뺀다", cut.join() === "0.09,0.41", cut);
    await run(`await fill("시작(초)", "0.45"); await see("끝은 시작보다 뒤이고"); if (button("OGG로 바꾸기")) throw new Error("잘못된 자리를 막지 않는다"); await fill("시작(초)", "0.1"); await fill("반복", "반복 (음악)"); await fill("소리 크기", "크게 (꼭 들려야 하는 소리)"); await press("고른 부분 듣기"); await see("멈추기"); await wait("들리는 자리", () => document.querySelector("section.dock .bg-good"))`);
    await shot("sound-edit");
    await run(`await press("멈추기"); await press("OGG로 바꾸기"); await see("이 소리를 쓸까요?"); await see("0.1초부터 0.41초까지 자름, 크기 맞춤, 반복"); await press("반복해서 듣기"); await press("멈추기")`);
    await shot("sound-edited");
    const kept = await run(`await press("고치기"); await wait("앞에서 고른 값", () => control("시작(초)")); return Promise.all(["시작(초)", "끝(초)", "반복", "소리 크기"].map(async (n) => (await control(n)).value))`);
    check("TC-M16-02 고친 것을 기억해 원본에서 다시 만든다", kept.join() === "0.1,0.41,tight,-14", kept);
    const game = join(temp, "소리 게임");
    mkdirSync(game);
    pick(game);
    await run(`await press("돌아가기"); await press("이 소리 쓰기"); await see("이 소리를 쓰기로 했습니다"); await press("모든 에셋"); await mark("바람 소리"); await press("1개 내보내기"); await press(button("폴더 바꾸기") ? "폴더 바꾸기" : "내보낼 폴더 고르기"); await fill("용도", "비상업용"); await fill("쓸 게임 엔진", "Godot"); await see("Godot에서 저절로 반복하게"); await see("반복하는 소리입니다."); await press("1개 내보내기"); await see("폴더로 내보냈습니다")`);
    await shot("sound-export");
    const sent = readdirSync(join(game, "audio")).sort();
    check("TC-M16-02 반복할 소리는 Godot 설정과 함께 나간다", sent.join() === "바람 소리.ogg,바람 소리.ogg.import", sent);
  }
  // 캐릭터 파츠 (T5-01). 몸에 망토, 머리카락, 칼을 겹치고, 방향이 빠진 파츠를 막고, 만든 뒤에 파츠를 바꾼다.
  {
    // 한 칸이 32픽셀이고 앞, 오른쪽, 뒤, 왼쪽을 네 장씩 그린 시트. 걷는 동안 한 픽셀씩 오르내린다.
    const doll = (color, boxes) => png(128, (x, y) => {
      const [cx, cy] = [x % 32, (y % 32) - (Math.floor(x / 32) % 2)];
      return boxes[Math.floor(y / 32)]?.some(([l, t, r, b]) => cx >= l && cx < r && cy >= t && cy < b) ? color : [0, 0, 0, 0];
    });
    const parts = {
      "기사 body": doll([224, 172, 132, 255], Array(4).fill([[11, 5, 21, 14], [10, 14, 22, 24], [11, 24, 15, 30], [17, 24, 21, 30]])),
      "초록 망토": doll([46, 140, 87, 255], [[[8, 14, 24, 27]], [[7, 14, 15, 27]], [[8, 14, 24, 27]], [[17, 14, 25, 27]]]),
      "붉은 머리카락": doll([178, 58, 46, 255], [[[10, 3, 22, 8]], [[10, 3, 18, 12]], [[10, 3, 22, 13]], [[14, 3, 22, 12]]]),
      "짧은 칼": doll([190, 200, 215, 255], [[[7, 12, 9, 26]], [[20, 12, 22, 26]]]),
    };
    const files = Object.entries(parts).map(([n, bytes]) => { const path = join(temp, `${n}.png`); writeFileSync(path, bytes); return path; });
    pick(...files);
    const split = (name, ways) => `{ const project = (await cmd("project_list")).find((p) => p.name === document.querySelector('[aria-label="프로젝트"]').selectedOptions[0].text).id;
      const page = await cmd("asset_list", { filter: { project_id: project, category: null, rights: null, state: null, text: "${name}" }, after: null });
      await cmd("sheet_split", { projectId: project, revisionId: page.rows[0].revision_id, options: { width: 32, height: 32, margin: 0, spacing: 0, duration_ms: 120, rows: ${JSON.stringify(ways)}.map((direction) => ({ action: "걷기", direction, frames: null })) } });
      await wait("나눈 시트 ${name}", async () => (await cmd("asset_get", { id: page.rows[0].id })).revisions.length === 2); }`;
    // 망토와 머리카락은 나누지 않는다. 몸과 크기가 같아 몸과 똑같이 나뉜다. 칼은 앞과 오른쪽만 있다.
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("4개 가져오기"); await press("모든 에셋 보기"); await tile("짧은 칼"); ${split("기사 body", ["S", "E", "N", "W"])} ${split("짧은 칼", ["S", "E", null, null])}`);
    await run(`await press("처음으로"); await press("모든 에셋"); for (const n of ["기사 body", "짧은 칼"]) await wait("새로 읽은 목록", async () => (await tile(n)).innerText.includes("확인 전")); for (const n of ${JSON.stringify(Object.keys(parts))}) await mark(n); await press("캐릭터 파츠로 겹치기"); await see("겹친 파츠 3개"); await see("몸에 있는 방향이나 동작이 이 그림에 없습니다")`);
    await shot("parts-missing");
    const first = await run(`await see("빠진 것: 뒤, 왼쪽"); await fill("캐릭터 이름", "붉은 기사"); return { names: all(".side section strong").map((s) => s.innerText), slots: all(".side section select").map((s) => s.value).filter((v) => v !== "auto"), ready: !!button("이대로 만들기") }`);
    check("TC-M11-02 빠진 방향을 늘어놓고 만들기 전에 막는다", !first.ready && first.slots.join() === "right_hand,hair,back" && first.names.join() === "짧은 칼,붉은 머리카락,초록 망토,기사 body", first);
    // `way` 쪽의 첫 프레임에서 몸통, 머리, 망토 자리의 색을 화면을 찍어 읽는다. 멈춘 채로 부른다.
    const dots = async (way) => {
      const box = await run(`await fill("구간", "${way}"); await new Promise((r) => setTimeout(r, 400)); const { x, y, width, height } = document.querySelector("canvas[aria-label]").getBoundingClientRect(); return { x, y, width, height }`);
      const { data } = await send("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 1 } });
      return run(`const im = await createImageBitmap(new Blob([Uint8Array.from(atob("${data}"), (c) => c.charCodeAt(0))])); const c = Object.assign(document.createElement("canvas"), { width: im.width, height: im.height }).getContext("2d"); c.drawImage(im, 0, 0);
        return [[16, 18], [16, 6], [8, 20]].map(([x, y]) => { const [r, g, b] = c.getImageData(Math.round((x + 0.5) * im.width / 32), Math.round((y + 0.5) * im.height / 32), 1, 1).data; return r > 200 ? "몸" : r > 130 ? "머리카락" : g > 100 ? "망토" : "없음"; }).join()`);
    };
    await run(`(await wait("빼기", () => button("짧은 칼 빼기"))).click(); await wait("만들 수 있음", () => button("이대로 만들기")); await press("멈춤")`);
    const seen = [await dots("앞"), await dots("뒤")];
    await shot("parts");
    check("TC-M11-01 앞을 보면 망토가 몸 뒤에, 뒤를 보면 몸 앞에 있다", seen.join("|") === "몸,머리카락,망토|망토,머리카락,망토", seen);
    await run(`await press("이대로 만들기"); await see("캐릭터를 만들었습니다"); await heading("붉은 기사"); await see("이 그림을 쓸까요?")`);
    await shot("parts-made");
    await run(`await press("파츠 바꾸기"); await see("겹친 파츠 2개"); if (all("label").some((l) => l.innerText.includes("캐릭터 이름"))) throw new Error("이름을 다시 묻는다"); all("details", await wait("망토", () => document.querySelector('[aria-label="초록 망토"]'))).forEach((d) => { d.open = true; d.querySelector("select").setAttribute("aria-label", "망토의 앞뒤"); }); await fill("망토의 앞뒤", "늘 몸 뒤에"); await new Promise((r) => setTimeout(r, 300)); await wait("만들 수 있음", () => button("이대로 만들기")); await press("멈춤")`);
    const again = await dots("뒤");
    await shot("parts-change");
    await run(`await press("이대로 만들기"); await see("파츠를 바꿨습니다"); await heading("붉은 기사"); await see("2번 파츠 겹친 결과")`);
    await shot("parts-again");
    check("TC-M11-01 만든 뒤에도 파츠를 바꿔 새 결과를 만든다", again === "몸,머리카락,망토", again);
  }
  // 이펙트 (T5-04). 알파를 곱해 둔 시트를 바르게 되돌리고, 겹치는 방법과 되풀이를 정한다. Effekseer 파일은 사본을 열어 고친다.
  {
    // 한 칸이 32픽셀인 둥근 불꽃 네 장. 색에 투명도를 미리 곱해 두어, 그대로 쓰면 가장자리가 거뭇하다.
    const fire = join(temp, "폭발.png");
    writeFileSync(fire, png(64, (x, y) => {
      const size = 8 + 2 * (Math.floor(x / 32) + 2 * Math.floor(y / 32));
      const a = Math.max(0, Math.round(255 * (1 - Math.hypot(x % 32 - 15.5, y % 32 - 15.5) / size)));
      return [a, Math.round(a * 0.6), Math.round(a * 0.2), a];
    }));
    pick(fire);
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await fill("분류", "이펙트"); await press("1개 가져오기"); await heading("폭발");
      const project = (await cmd("project_list")).find((p) => p.name === document.querySelector('[aria-label="프로젝트"]').selectedOptions[0].text).id;
      const { rows } = await cmd("asset_list", { filter: { project_id: project, category: "vfx", rights: null, state: null, text: "폭발" }, after: null });
      await cmd("sheet_split", { projectId: project, revisionId: rows[0].revision_id, options: { width: 32, height: 32, margin: 0, spacing: 0, duration_ms: 100, rows: [] } });
      await wait("나눈 이펙트", async () => (await cmd("asset_get", { id: rows[0].id })).revisions.length === 2);
      await press("처음으로"); await press("모든 에셋"); await openTile("폭발"); await see("이 그림을 쓸까요?"); await press("이펙트로 맞추기"); await see("어느 쪽이 맞아 보이나요?")`);
    const asked = await run(`return { ready: !!button("이대로 정하기"), picked: all('input[name="alpha"]').filter((i) => i.checked).length }`);
    check("TC-M15-01 색을 적은 방식을 알 수 없으면 고를 때까지 정하지 않는다", !asked.ready && asked.picked === 0, asked);
    await run(`all('input[name="alpha"]')[1].click(); await fill("겹치는 방법", "빛나게 (불꽃, 번개, 마법)"); await fill("한 장을 보여 줄 시간(밀리초)", "60")`);
    await shot("effect");
    const made = await run(`await press("이대로 정하기"); await see("빛나게 겹치고 한 번만 보여 줍니다."); await see("3번 이펙트"); await wait("마지막에서 멈춤", () => button("재생"));
      return getComputedStyle(document.querySelector("canvas[aria-label]")).mixBlendMode`);
    await shot("effect-made");
    check("TC-M15-01 빛나게 겹쳐 한 번만 보여 준다", made === "plus-lighter", made);
    const again = await run(`await press("이펙트 고치기"); await see("어느 쪽이 맞아 보이나요?"); const old = [all('input[name="alpha"]')[1].checked, (await control("되풀이")).value, (await control("한 장을 보여 줄 시간(밀리초)")).value];
      await fill("되풀이", "계속 (횃불, 오라)"); await press("이대로 정하기"); await see("빛나게 겹치고 계속 되풀이합니다."); return old`);
    check("TC-M15-01 앞에서 정한 것을 기억한다", again.join() === "true,once,60", again);

    // 창을 띄우는 진짜 프로그램 대신, 받은 파일 끝에 덩어리를 붙여 저장하는 시험용 프로그램을 쓴다.
    const tool = join(temp, "Effekseer", "Tool");
    mkdirSync(join(tool, "bin"), { recursive: true });
    writeFileSync(join(tool, "Effekseer.exe"), Buffer.concat([Buffer.from("MZ"), Buffer.from("ProductName\0\0Effekseer\0\0ProductVersion\0" + "1.80.8\0", "utf16le")]));
    copyFileSync("target/debug/examples/fake_tool.exe", join(tool, "bin", "Effekseer.exe"));
    const number = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };
    const link = Buffer.from("별.png\0", "utf16le");
    const info = Buffer.concat([number(1800), number(1), number(0), number(1), number(link.length / 2), link]);
    const spark = join(temp, "불꽃.efkefc");
    writeFileSync(spark, Buffer.concat([Buffer.from("EFKE\0\0\0\0INFO"), number(info.length), info]));
    writeFileSync(join(temp, "별.png"), png(8, () => [255, 220, 90, 255]));
    pick(spark, join(temp, "별.png"));
    await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("불꽃"); await see("Effekseer로 고칠까요?"); await see("설정에서 골라 주세요")`);
    await shot("effekseer-none");
    pick(join(tool, "Effekseer.exe"));
    await run(`await press("설정 열기"); await press("Effekseer 고르기"); await see("버전 1.80.8"); await press("모든 에셋"); await openTile("불꽃"); await press("Effekseer로 열기"); await see("저장한 내용이 있습니다. 가져올까요?")`);
    await shot("effekseer-saved");
    await run(`await press("고치기 끝내기"); await see("가져오지 않고 끝낼까요?"); await press("닫기"); await press("저장한 것 가져오기"); await see("2번 고친 파일"); await see("Effekseer에서 고치는 중입니다")`);
    await shot("effekseer-taken");
    const files = await run(`const { rows } = await cmd("asset_list", { filter: { project_id: null, category: "vfx", rights: null, state: null, text: "불꽃" }, after: null }); const { revisions } = await cmd("asset_get", { id: rows[0].id }); await press("고치기 끝내기"); await see("Effekseer로 고칠까요?"); return { how: revisions.map((r) => r.origin), left: await cmd("edit_state", { assetId: rows[0].id }) }`);
    check("TC-M15-02 저장한 것을 새 결과로 가져오고 원본은 남긴다", files.how.join() === "external_edit,original" && files.left === null, files);
  }
  // 백업과 되살리기, 안 쓰는 파일 정리 (T6-01). 백업한 뒤에 바꾼 것은 되살린 라이브러리에 없어야 한다.
  {
    const count = `(await cmd("asset_list", { filter: { project_id: null, category: null, rights: null, state: null, text: null, deleted: false, approved: false }, after: null })).total`;
    for (const [name, blue] of [["남길 그림", 40], ["버릴 그림", 200]]) {
      const file = join(temp, `${name}.png`);
      writeFileSync(file, png(24, (x, y) => [x * 9, y * 9, blue, 255]));
      pick(file);
      await run(`await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("1개 가져오기"); await heading("${name}")`);
    }
    const drive = join(temp, "다른 드라이브");
    mkdirSync(drive);
    pick(drive);
    await run(`await press("설정"); await see("아직 백업하지 않았습니다")`);
    await shot("backup-none");
    const before = await run(`await press("백업할 폴더 고르기"); await see("백업했습니다."); await see("마지막 백업"); return ${count}`);
    await shot("backup-made");
    await run(`await press("지금 백업하기"); await see("새로 복사한 것은 0B입니다")`);
    const saved = readdirSync(join(drive, "ATLAS STUDIO 백업", "catalogs"));
    check("TC-M24-06 두 번째 백업은 새로 생긴 파일만 복사한다", saved.length === 2, saved);

    const id = await run(`const { rows } = await cmd("asset_list", { filter: { project_id: null, category: null, rights: null, state: null, text: "버릴 그림", deleted: false, approved: false }, after: null });
      await cmd("asset_delete", { ids: [rows[0].id], deleted: true }); return rows[0].id`);
    const asked = await run(`await press("안 쓰는 파일 정리"); await see("지운 에셋과 지운 결과의 파일도 정리하기"); await see("버릴 그림");
      return { checked: document.querySelector("dialog input[type=checkbox]").checked, plan: await cmd("cleanup_plan") }`);
    await shot("cleanup");
    check("TC-M21-05 지운 에셋의 파일은 따로 고르기 전에는 정리하지 않는다", !asked.checked && asked.plan.names.includes("버릴 그림") && !asked.plan.names.includes("남길 그림"), asked);
    await run(`await tick("지운 에셋과 지운 결과의 파일도 정리하기"); [...document.querySelectorAll("dialog button")].find((b) => b.textContent.endsWith("휴지통으로 보내기")).click(); await see("한 폴더에 모아 두었습니다")`);
    await shot("cleanup-kept");
    const refused = await run(`await press("닫기"); const e = await cmd("asset_delete", { ids: ["${id}"], deleted: false }).then(() => null, (e) => e.detail);
      await press("안 쓰는 파일 정리"); await see("정리할 것이 없습니다"); await press("닫기"); return e`);
    check("TC-M21-05 파일을 정리한 에셋은 되살릴 수 없다고 알려 준다", refused?.includes("되살릴 수 없습니다"), refused);

    await run(`await press("백업에서 되살리기"); await press("백업 폴더 고르기"); await see("언제로 되살릴까요?")`);
    await shot("restore");
    const place = join(temp, "되살린 것");
    pick(place);
    await run(`await press("다른 빈 폴더 고르기"); await wait("고른 폴더", () => document.querySelector("dialog").textContent.includes("되살린 것")); await press("되살리기"); await see("되살렸습니다.")`);
    await shot("restore-made");
    const after = await run(`await press("되살린 라이브러리 열기"); await wait("되살린 라이브러리", async () => (await cmd("library_status")).root?.endsWith("되살린 것"));
      return { count: ${count}, page: (await cmd("asset_list", { filter: { project_id: null, category: null, rights: null, state: null, text: "버릴 그림", deleted: false, approved: false }, after: null })).rows.length }`);
    check("TC-M24-06 백업한 때의 에셋이 그대로 돌아온다", after.count === before && after.page === 1, { before, after });
    const lost = join(process.env.LOCALAPPDATA, `io.github.junk1901.assetstudio${exe.includes("smoke") ? ".smoke" : ""}`, "에셋");
    pick(lost);
    await run(`await press("설정"); await see("ATLAS STUDIO 버전 "); await press("다른 라이브러리 열기"); await see("앱을 지울 때 함께 지워질 수 있습니다")`);
    check("TC-M01-04 앱을 지울 때 지워질 수 있는 폴더에는 라이브러리를 만들지 않는다", !existsSync(lost), lost);
    pick(library);
    await run(`await press("다른 라이브러리 열기"); await wait("전에 쓰던 라이브러리", async () => (await cmd("library_status")).root?.endsWith("예제 라이브러리"))`);
  }
  {
    // 고지문 (TC-M24-07)
    const text = await run(`await press("설정"); await press("목록과 라이선스 보기"); await see("검사한 날"); return document.querySelector("dialog pre").textContent`);
    await shot("open-source");
    check("TC-M24-07 앱에서 오픈소스 목록, 감사 결과, 라이선스 전문을 본다", text === readFileSync("apps/desktop/src/licenses.txt", "utf8").replace(/\r\n/g, "\n"), text.slice(0, 200));
    await run(`await press("닫기"); await press("처음으로")`);
  }
  {
    // 고른 뒤에 새 결과가 생겨 목록에서 빠져도, 고른 것은 새 결과를 따라간다.
    const names = ["묶을 가", "묶을 나", "겹칠 가", "겹칠 나"];
    pick(...names.map((n, i) => { const path = join(temp, `${n}.png`); writeFileSync(path, png(256, (x, y) => (x > 60 && x < 196 && y > 40 + i * 9 ? [200 - i * 40, 90, 60 + i * 30, 255] : [0, 0, 0, 0]))); return path; }));
    const make = (pair) => `{ const project = (await cmd("project_list")).find((p) => p.name === "시험");
      const rows = (await cmd("asset_list", { filter: { project_id: project.id, category: null, rights: null, state: null, text: "${pair}", deleted: false, approved: false }, after: null })).rows;
      await cmd("pipeline_run", { projectId: project.id, revisionIds: rows.map((r) => r.base_id), recipe: await cmd("pipeline_recipe", { presetRevisionId: project.preset_revision_id }) }); }`;
    const now = (text) => `(await cmd("asset_list", { filter: { project_id: null, category: null, rights: null, state: null, text: "${text}", deleted: false, approved: false }, after: null })).rows`;
    await run(`await fill("프로젝트", "시험"); await press("모든 에셋"); await press("가져오기"); await press("파일 고르기"); await press("4개 가져오기"); await press("모든 에셋 보기"); await fill("상태", "원본"); await mark("묶을 가"); await mark("묶을 나"); await see("2개 선택"); ${make("묶을")}
      await wait("목록에서 빠짐", () => !all('[role="option"]').some((t) => t.innerText.includes("묶을")))`);
    await shot("picked-hidden");
    const sheet = await run(`await press("시트로 묶기"); await fill("새 에셋 이름", "따라간 시트"); await press("시트 만들기"); const [made] = await wait("시트", async () => { const rows = ${now("따라간 시트")}; return rows.length && rows; }); return { sheet: made.width, one: (${now("묶을 가")})[0].width }`);
    check("고른 뒤에 바뀐 그림은 새 결과로 시트를 묶는다", sheet.sheet === sheet.one * 2, sheet);
    const layers = await run(`await press("처음으로"); await press("모든 에셋"); await fill("상태", "원본"); await press("캐릭터 파츠"); await fill("이름이나 태그 찾기", "겹칠"); await mark("겹칠 가"); await mark("겹칠 나"); await fill("이름이나 태그 찾기", "묶을"); await tile("묶을 가"); ${make("겹칠")}
      await wait("새 결과", async () => (${now("겹칠")}).every((r) => r.revision_count === 2)); await wait("새로 읽은 선택", async () => { await new Promise((r) => setTimeout(r, 500)); return true; });
      await press("2개 겹치기"); await see("겹친 파츠 1개"); return { used: all(".side section img").map((i) => i.src), want: (${now("겹칠")}).map((r) => r.revision_id) }`);
    check("고른 뒤에 바뀐 그림은 새 결과로 겹친다", layers.used.length === 2 && layers.want.every((id) => layers.used.some((src) => src.includes(id))), layers);
    await run(`await press("처음으로")`);
  }
  const unknown = problems.filter((p) => p !== known);
  check("화면 오류와 막힌 요청이 없다", unknown.length === 0, unknown);
}, { testServer: `http://127.0.0.1:${fake.address().port}` });
