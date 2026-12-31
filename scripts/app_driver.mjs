// 빌드한 앱을 예제 라이브러리로 띄우고 디버깅 포트로 조작하는 공통 부분.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";

const shots = process.env.STUDIO_SHOTS;

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
export function check(name, ok, detail = "") {
  console.log(`${ok ? "통과" : "실패"}  ${name}${ok ? "" : `: ${JSON.stringify(detail)}`}`);
  if (!ok) failed++;
}

/** 가운데에 반투명한 원이 있는 정사각형 PNG. */
/** 둥근 그림. `paint`를 주면 자리마다 그 색을 칠한다. */
export function png(size, paint) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head.set([8, 6], 8);
  const rows = Buffer.alloc((size * 4 + 1) * size);
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) {
      const far = Math.hypot(x - size / 2, y - size / 2) / (size / 2);
      rows.set(paint?.(x, y, far) ?? [200, x, y, far < 0.7 ? 255 : far < 0.9 ? 150 : 0], y * (size * 4 + 1) + 1 + x * 4);
    }
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  return Buffer.concat([signature, chunk("IHDR", head), chunk("IDAT", deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

/**
 * `body`에 앱을 다루는 함수들을 넘긴다. 끝나면 앱과 임시 폴더를 정리하고 결과 코드로 끝낸다.
 * `libraryIn(temp)`이 라이브러리 폴더를 정하면 예제를 만들지 않고 빈 라이브러리로 시작한다.
 */
export async function withApp(port, body, { exe = "target/debug/asset-studio.exe", libraryIn, testServer = "http://127.0.0.1:9" } = {}) {
  exe = process.argv[2] ?? exe;
  const temp = mkdtempSync(join(tmpdir(), "asset-studio-smoke-"));
  const library = libraryIn ? libraryIn(temp) : join(temp, "예제 라이브러리");
  const pickFile = join(temp, "pick.txt");
  if (!libraryIn)
    execFileSync(
      "cargo",
      ["test", "-q", "-p", "studio-workflow", "make_demo_library", "--", "--ignored"],
      { env: { ...process.env, STUDIO_DEMO_DIR: library }, stdio: ["ignore", "ignore", "inherit"] },
    );
  const pick = (...paths) => writeFileSync(pickFile, paths.join("\n"));
  const args = ["--library", library, "--settings", join(temp, "settings.json"), "--test-server", testServer];
  const env = { STUDIO_TEST_PICK: pickFile, WEBVIEW2_USER_DATA_FOLDER: join(temp, "webview") };
  await launch(port, exe, args, env, (tools) => body({ ...tools, exe, library, temp, pick }));
  await discard(temp);
  finish();
}

/** 확인한 것 가운데 하나라도 틀렸으면 실패로 끝낸다. */
export const finish = () => process.exit(failed ? 1 : 0);

/** WebView2 프로세스가 앱보다 조금 늦게 파일을 놓으므로 지울 수 있을 때까지 기다린다. */
export async function discard(temp) {
  for (let i = 0; i < 20; i++) {
    await sleep(500);
    try {
      rmSync(temp, { recursive: true, force: true });
      return;
    } catch (e) {
      if (i === 19) console.log(`임시 폴더를 지우지 못했습니다: ${temp} (${e.code})`);
    }
  }
}

/** 값을 넣거나 누를 수 있는 것. 화면 낭독기가 이것들의 이름을 읽는다. */
const CONTROLS = new Set(["button", "link", "textbox", "searchbox", "combobox", "checkbox", "radio", "slider", "spinbutton", "listbox", "option", "progressbar", "image", "dialog", "Date", "DisclosureTriangle"]);

/** 앱을 한 번 켜서 `body`에 다루는 함수들을 넘기고, 끝나면 닫는다. */
export async function launch(port, exe, args, env, body) {
  const app = spawn(exe, args, {
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, ...env },
  });
  const exited = new Promise((r) => app.on("exit", r));
  try {
    let page;
    // 전체 점검은 컴파일과 함께 앱을 띄워 첫 화면이 늦을 수 있다. 60초까지 기다린다.
    for (let i = 0; i < 300 && !page; i++) {
      await sleep(200);
      const list = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json(), () => []);
      page = list.find((t) => t.type === "page" && t.url.includes("tauri.localhost"));
    }
    if (!page) throw new Error("앱 화면이 뜨지 않았습니다");
    const socket = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r, x) => Object.assign(socket, { onopen: r, onerror: x }));
    const waiting = new Map();
    const problems = [];
    socket.onmessage = (m) => {
      const message = JSON.parse(m.data);
      if (message.id) return waiting.get(message.id)?.(message);
      // 화면 코드의 오류와 CSP 위반을 모은다.
      const { exceptionDetails, entry } = message.params ?? {};
      if (exceptionDetails) problems.push(exceptionDetails.exception?.description ?? exceptionDetails.text);
      if (entry?.level === "error") problems.push(`${entry.text} ${entry.url ?? ""}`);
    };
    let next = 0;
    const send = async (method, params = {}) => {
      const id = ++next;
      const reply = new Promise((r) => waiting.set(id, r));
      socket.send(JSON.stringify({ id, method, params }));
      const { result, error } = await reply;
      if (error) throw new Error(JSON.stringify(error));
      return result;
    };
    const run = async (code) => {
      const expression = `(async () => { ${code} })()`;
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    };
    await send("Runtime.enable");
    await send("Log.enable");
    // 첫 화면이 뜨는 동안에는 실행 환경이 바뀌므로, 제목이 보일 때까지 기다린다.
    const ready = () => run(`return document.readyState === "complete" && !!document.querySelector("h1")`);
    for (let i = 0; !(await ready().catch(() => false)); i++) {
      if (i === 100) throw new Error("첫 화면이 그려지지 않았습니다");
      await sleep(100);
    }
    await run(`
      const all = (css, root = document) => [...root.querySelectorAll(css)];
      window.cmd = (name, args) => window.__TAURI_INTERNALS__.invoke(name, args);
      window.wait = async (what, f) => {
        // 설정 화면은 Blender 같은 프로그램을 실행해 확인하느라 몇 초씩 걸린다.
        for (let i = 0; i < 200; i++) {
          const v = await f();
          if (v) return v;
          await new Promise((r) => setTimeout(r, 100));
        }
        throw new Error("기다리다 멈춤: " + what + " (인터넷 " + (navigator.onLine ? "연결됨" : "끊김") + ")\\n" + document.body.innerText.slice(0, 1500));
      };
      window.scope = () => document.querySelector("dialog[open]") ?? document.body;
      // 칸 전체가 잠긴 동안에는 그 안의 단추도 눌리지 않는다. disabled 값만 보면 모른다.
      window.button = (text) => all("button", scope()).find((b) => (b.ariaLabel || b.innerText.trim()) === text && !b.matches(":disabled"));
      window.press = async (text) => (await wait("버튼 " + text, () => button(text))).click();
      window.see = (text) => wait("글 " + text, () => scope().textContent.includes(text));
      window.heading = (text) => wait("제목 " + text, () => all("h1").some((h) => h.textContent === text));
      window.control = (name) => wait("입력 " + name, () => all("input,select,textarea", scope()).find((el) =>
        el.ariaLabel === name || el.labels?.[0]?.textContent.startsWith(name)));
      window.fill = async (name, value) => {
        const el = await control(name);
        if (el.tagName === "SELECT" && ![...el.options].some((o) => o.value === value))
          value = [...el.options].find((o) => o.text === value || o.text.endsWith(": " + value)).value;
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set.call(el, value);
        el.dispatchEvent(new Event(el.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
        el.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      };
      window.unfold = async (text) => { const s = await wait("접힌 칸 " + text, () => all("summary", scope()).find((s) => s.textContent === text)); if (!s.parentElement.open) s.click(); };
      window.tick = async (name) => (await control(name)).click();
      // 목록은 보이는 줄만 그린다. 찾는 것이 없으면 내려 보고, 끝까지 갔으면 처음부터 다시 본다.
      const further = () => { const list = document.querySelector('[role="listbox"]'); if (!list) return; const at = list.scrollTop; list.scrollTop += list.clientHeight / 2; if (list.scrollTop === at) list.scrollTop = 0; };
      window.tile = (name) => wait("에셋 " + name, () => { const tiles = all('[role="option"]'); return tiles.find((t) => t.innerText.split("\\n").some((line) => line.trim() === name)) ?? tiles.find((t) => t.innerText.includes(name)) ?? further(); });
      window.openTile = async (name) => (await tile(name)).click();
      // 목록에서 고르기만 한다.
      window.mark = async (name) => (await tile(name)).querySelector("[data-pick]").click();
      // 에셋 화면 오른쪽의 "정보와 출처"나 "자세한 설정"을 연다.
      window.openSide = async (name) => { const b = await wait("버튼 " + name, () => button(name)); if (b.ariaExpanded !== "true") b.click(); await see(name); };
      window.all = all;`);
    await run(`
      const box = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
      const rgba = (color) => { box.clearRect(0, 0, 1, 1); box.fillStyle = color; box.fillRect(0, 0, 1, 1); const [r, g, b, a] = box.getImageData(0, 0, 1, 1).data; return [r, g, b, a / 255]; };
      const over = ([r, g, b, a], [x, y, z]) => [r * a + x * (1 - a), g * a + y * (1 - a), b * a + z * (1 - a), 1];
      const light = (c) => { const [r, g, b] = c.map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
      window.ratio = (a, b) => { const [x, y] = [light(a), light(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
      /** 겹쳐진 바탕색을 아래부터 칠한다. 그림이 깔린 곳은 잴 수 없어 건너뛴다. */
      window.ground = (el) => { const up = []; for (let e = el; e; e = e.parentElement) up.push(getComputedStyle(e)); let c = [11, 13, 16, 1]; for (const s of up.reverse()) { if (s.backgroundImage !== "none") return null; c = over(rgba(s.backgroundColor), c); } return c; };
      window.seen = (el) => { const b = el.getBoundingClientRect(); return b.width > 1 && b.height > 1 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true }); };
      window.faint = () => {
        const bad = []; const root = scope(); const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        while (walk.nextNode()) {
          const el = walk.currentNode.parentElement; const text = walk.currentNode.data.trim();
          if (!text || !seen(el) || el.closest(":disabled, option, script, style")) continue;
          const back = ground(el); if (!back) continue;
          const s = getComputedStyle(el); let alpha = 1; for (let e = el; e; e = e.parentElement) alpha *= getComputedStyle(e).opacity;
          const [r, g, b, a] = rgba(s.color); const size = parseFloat(s.fontSize); const big = size >= 24 || (size >= 18.66 && s.fontWeight >= 700);
          const now = ratio(over([r, g, b, a * alpha], back), back);
          if (now < (big ? 3 : 4.5)) bad.push(text.slice(0, 40) + " " + now.toFixed(2));
        }
        return [...new Set(bad)];
      };
      /** 글을 적는 칸은 테두리가 보여야 어디를 눌러야 하는지 안다. */
      window.edges = () => [...new Set(all("input:not([type=checkbox], [type=range], [type=radio]), select, textarea", scope()).filter((el) => seen(el) && !el.disabled).map((el) => {
        const back = el.parentElement && ground(el.parentElement); if (!back) return null;
        const now = ratio(over(rgba(getComputedStyle(el).borderTopColor), back), back); return now < 3 ? (el.ariaLabel ?? el.labels?.[0]?.textContent ?? el.tagName) + " " + now.toFixed(2) : null; }).filter(Boolean))];`);
    const found = { nameless: [], faint: [], edges: [], h1: [] };
    let audited = 0;
    /** 지금 보이는 화면을 잰다. */
    const audit = async (screen) => {
      audited++;
      const { nodes } = await send("Accessibility.getFullAXTree");
      for (const n of nodes) {
        if (n.ignored || !CONTROLS.has(n.role?.value) || n.name?.value?.trim()) continue;
        const { node } = await send("DOM.describeNode", { backendNodeId: n.backendDOMNodeId }).catch(() => ({ node: {} }));
        found.nameless.push(`${screen}: ${n.role.value} ${node.localName} ${(node.attributes ?? []).join(" ").slice(0, 100)}`);
      }
      const seen = await run(`return { faint: faint(), edges: edges(), h1: all("h1", scope()).length }`);
      found.faint.push(...seen.faint.map((t) => `${screen}: ${t}`));
      found.edges.push(...seen.edges.map((t) => `${screen}: ${t}`));
      if (seen.h1 !== 1) found.h1.push(`${screen}: ${seen.h1}`);
    };
    const shot = async (name) => {
      await audit(name);
      if (!shots) return;
      await sleep(400);
      const { data } = await send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
    };
    await body({ app, exited, send, run, shot, problems });
    if (audited) {
      check(`화면 ${audited}곳에서 누르고 고르는 것에 모두 이름이 있다`, !found.nameless.length, found.nameless);
      check(`화면 ${audited}곳에서 글자가 바탕보다 4.5배 넘게 밝거나 어둡다`, !found.faint.length, found.faint);
      check(`화면 ${audited}곳에서 글을 적는 칸의 테두리가 3배 넘게 밝다`, !found.edges.length, found.edges);
      check(`화면 ${audited}곳에 큰 제목이 하나씩 있다`, !found.h1.length, found.h1);
    }
    socket.close();
  } catch (e) {
    check("실행", false, String(e));
  } finally {
    if (app.exitCode === null) app.kill();
    await exited;
  }
}
