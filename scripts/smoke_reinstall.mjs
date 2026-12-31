// 설치, 업데이트, 제거, 재설치를 실제로 하고 에셋과 설정이 남는지 확인한다 (TC-M01-04).
// 쓰고 있는 앱을 건드리지 않도록 이름과 앱 ID가 다른 시험용 설치 파일을 만들어 쓴다.
// 먼저 시험용 앱을 만들어 둔다:
//   npm --prefix apps/desktop run tauri build -- --no-bundle --config '{"identifier":"io.github.junk1901.assetstudio.reinstalltest"}'
// 사용법: node scripts/smoke_reinstall.mjs <라이브러리 폴더>   (사본을 만들어 쓴다)
import { execFile, execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { promisify } from "node:util";
import { check, discard, finish, launch, sleep } from "./app_driver.mjs";

const ID = "io.github.junk1901.assetstudio.reinstalltest";
const OLD = "Asset Studio 시험";
const NEW = "ATLAS STUDIO 시험";
const local = process.env.LOCALAPPDATA;
const data = join(local, ID);
const folder = (name) => join(local, name);
const exe = join(folder(NEW), "asset-studio.exe");

const ps = (line) => execFileSync("pwsh", ["-NoProfile", "-Command", `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${line}`], { encoding: "utf8" }).trim();
const desktop = ps("[Environment]::GetFolderPath('Desktop')");
const links = (name) => [desktop, join(process.env.APPDATA, "Microsoft/Windows/Start Menu/Programs")].filter((d) => existsSync(join(d, `${name}.lnk`))).length;
const uninstallKey = (name) => `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${name}`;
const listed = (name) => spawnSync("reg", ["query", uninstallKey(name), "/v", "DisplayVersion"], { encoding: "utf8" }).stdout?.match(/REG_SZ\s+(\S+)/)?.[1] ?? null;
const present = (name) => ({ folder: existsSync(folder(name)), links: links(name), version: listed(name) });
const gone = (name) => JSON.stringify(present(name)) === JSON.stringify({ folder: false, links: 0, version: null });
const until = async (f) => { for (let i = 0; i < 150 && !f(); i++) await sleep(200); return f(); };

const source = resolve(process.argv[2] ?? "");
if (!existsSync(join(source, "catalog.db"))) throw new Error("라이브러리 폴더를 적어 주세요");
if (!gone(OLD) || !gone(NEW) || existsSync(data)) throw new Error("지난번 시험이 남긴 것이 있습니다. 살펴보고 치운 뒤 다시 해 주세요");
/** 진짜 앱의 설정. 시험이 끝난 뒤에도 그대로여야 한다. */
const mine = () => ["io.github.junk1901.assetstudio/settings.json", "Asset Studio/asset-studio.exe", "ATLAS STUDIO/asset-studio.exe"]
  .map((f) => join(local, f)).map((f) => (existsSync(f) ? createHash("sha256").update(readFileSync(f)).digest("hex") : null)).join();
const mineBefore = mine();

const temp = mkdtempSync(join(tmpdir(), "asset-studio-reinstall-"));
const library = join(temp, "내 에셋");
cpSync(source, library, { recursive: true });

/** 모든 파일의 이름과 내용을 읽고, 목록에 적힌 파일이 다 있는지 센다. */
function audit() {
  const db = new DatabaseSync(join(library, "catalog.db"));
  const one = (sql) => Object.values(db.prepare(sql).get())[0];
  const schema = one("PRAGMA user_version");
  const wanted = db.prepare(`SELECT hash FROM blob ${schema >= 9 ? "WHERE removed_at IS NULL" : ""}`).all().map((r) => r.hash);
  const counts = [one("SELECT count(*) FROM asset"), one("SELECT count(*) FROM revision")].join();
  db.close();
  const files = readdirSync(join(library, "blobs"), { recursive: true, withFileTypes: true }).filter((f) => f.isFile());
  const names = new Set(files.map((f) => f.name));
  const all = createHash("sha256");
  for (const f of files.sort((a, b) => (a.name < b.name ? -1 : 1))) all.update(f.name).update(createHash("sha256").update(readFileSync(join(f.parentPath, f.name))).digest());
  return { counts, files: files.length, content: all.digest("hex"), missing: wanted.filter((h) => !names.has(h)).length, schema };
}
const first = audit();
const kept = () => { const now = audit(); return [now.missing === 0 && now.counts === first.counts && now.content === first.content, { first, now }]; };

// 설치 파일 셋. 옛 이름의 0.1.0, 새 이름의 지금 버전, 그다음 버전.
const hooks = join(temp, "hooks.nsh");
writeFileSync(hooks, readFileSync("apps/desktop/src-tauri/nsis/hooks.nsh", "utf8").replace('!define OLDNAME "Asset Studio"', `!define OLDNAME "${OLD}"`));
function pack(name, version, hook) {
  const config = { identifier: ID, productName: name, version, bundle: { publisher: name, windows: { nsis: { installerHooks: hook, compression: "none" } } } };
  const file = join(temp, "config.json");
  writeFileSync(file, JSON.stringify(config));
  execFileSync("node", ["node_modules/@tauri-apps/cli/tauri.js", "bundle", "--config", file], { cwd: "apps/desktop", stdio: ["ignore", "ignore", "pipe"] });
  return resolve(`target/release/bundle/nsis/${name}_${version}_x64-setup.exe`);
}
const now = readFileSync("Cargo.toml", "utf8").match(/^version = "(.+)"/m)[1];
const next = now.replace(/\d+$/, (n) => Number(n) + 1);
const setup = { old: pack(OLD, "0.1.0", null), now: pack(NEW, now, hooks), next: pack(NEW, next, hooks) };
const install = (file) => spawnSync(file, ["/S"]).status;
/** 제거 프로그램은 자신을 임시 폴더로 옮겨 놓고 먼저 끝난다. */
const uninstall = async (...more) => { spawnSync(join(folder(NEW), "uninstall.exe"), ["/S", ...more]); return until(() => gone(NEW)); };

/** 설치한 앱을 평소처럼 아무 인자 없이 켠다. */
const open = (body) => launch(9337, exe, [], {}, async (tools) => {
  await body(tools);
  check("  화면 오류가 없다", tools.problems.length === 0, tools.problems);
});
const state = `const s = await cmd("library_status"); const v = await cmd("settings_get");
  return { root: s.root, threads: v.limits.threads, version: v.version, h1: document.querySelector("h1").textContent }`;
const same = (s) => s.root === library && s.threads === 1;

check("옛 이름의 앱을 설치한다", install(setup.old) === 0 && listed(OLD) === "0.1.0" && links(OLD) === 2, present(OLD));
// 0.1.0이 쓰던 모양의 설정.
mkdirSync(data);
writeFileSync(join(data, "settings.json"), JSON.stringify({ schema_version: 1, library, tools: {}, limits: { threads: 1, memory_gb: null }, approved: [] }));

check("새 앱을 설치하면 옛 이름의 앱이 사라진다", install(setup.now) === 0 && gone(OLD) && listed(NEW) === now && links(NEW) === 2, { old: present(OLD), new: present(NEW) });
const { resources } = JSON.parse(readFileSync("apps/desktop/src-tauri/tauri.conf.json", "utf8")).bundle;
const lacking = Object.entries(resources).filter(([from, to]) => {
  const put = join(folder(NEW), to);
  return !existsSync(put) || !readFileSync(put).equals(readFileSync(join("apps/desktop/src-tauri", from)));
});
check("TC-M24-07 설치한 폴더에 오픈소스 고지와 GPL 전문이 있다", lacking.length === 0, lacking);
await open(async ({ run, app, exited }) => {
  const s = await run(state);
  check("쓰던 라이브러리와 설정으로 바로 열린다", same(s) && s.version === now, s);
  check("켜 둔 채로 다음 버전을 설치하면 앱을 닫고 바꾼다", install(setup.next) === 0 && listed(NEW) === next && (await Promise.race([exited.then(() => true), sleep(5000)])) === true, { status: present(NEW), exit: app.exitCode });
});
check("업데이트한 뒤 모든 파일의 내용이 그대로다", ...kept());
check("이전 버전으로는 덮어쓰지 못한다", install(setup.now) !== 0 && listed(NEW) === next, present(NEW));
await open(async ({ run }) => { const s = await run(state); check("업데이트한 앱도 그대로 열린다", same(s), s); });

check("앱을 제거한다", await uninstall(), present(NEW));
check("제거해도 설정과 에셋이 남는다", existsSync(join(data, "settings.json")) && kept()[0], kept()[1]);
install(setup.next);
await open(async ({ run }) => { const s = await run(state); check("다시 설치하면 이어서 쓴다", same(s), s); });

check("설정까지 지우며 제거한다", (await uninstall("/DELETEAPPDATA")) && (await until(() => !existsSync(data))), present(NEW));
check("설정을 지워도 에셋은 그대로다", ...kept());
install(setup.next);
await open(async ({ run, app, shot }) => {
  const s = await run(state);
  check("설정 없이 설치하면 첫 화면이 나온다", s.root === null && s.h1 === "에셋을 보관할 폴더를 정하세요", s);
  const list = join(temp, "dialog.txt");
  const choose = async (path) => {
    writeFileSync(list, path);
    await run(`await press("다른 폴더 선택")`);
    return promisify(execFile)("pwsh", ["-NoProfile", "-File", "scripts/file_dialog.ps1", "-ProcessId", String(app.pid), "-ListFile", list]).then(() => null, (e) => e.stderr || String(e));
  };
  const lost = join(data, "에셋");
  mkdirSync(lost);
  const refused = await choose(lost);
  await run(`await see("앱을 지울 때 함께 지워질 수 있습니다")`);
  check("앱 데이터 폴더에는 라이브러리를 만들지 않는다", !refused && readdirSync(lost).length === 0, refused);
  const problem = await choose(library);
  await run(`await wait("라이브러리", async () => (await cmd("library_status")).root !== null); await heading("지금 할 일")`);
  await shot("reinstalled");
  check("첫 화면에서 쓰던 폴더를 고르면 다시 열린다", !problem && (await run(state)).root === library, problem);
});
check("마지막에도 모든 파일의 내용이 그대로다", ...kept());

await uninstall("/DELETEAPPDATA");
check("시험이 남긴 것이 없고 진짜 앱은 그대로다", gone(NEW) && gone(OLD) && (await until(() => !existsSync(data))) && mine() === mineBefore);
console.log(`라이브러리 ${basename(source)}: 형식 ${first.schema} → ${audit().schema}, 에셋,결과 ${first.counts}, 파일 ${first.files}`);
await discard(temp);
finish();
