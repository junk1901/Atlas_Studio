// 앱에 들어 있는 오픈소스의 목록과 라이선스 전문을 한 파일로 모은다 (TC-M24-07).
// 의존성을 바꾸면 다시 만든다. `--check`는 저장된 파일이 지금 쓰는 것과 같은지만 본다.
// 사용법: node scripts/notices.mjs [--check]
import { execSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

const OUT = "apps/desktop/src/licenses.txt";
const UI = "apps/desktop";
const TARGET = "x86_64-pc-windows-msvc";
const LINE = "=".repeat(60);
const sh = (command) => execSync(command, { encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "pipe"] });
const read = (path) => readFileSync(path, "utf8");
const ours = (name) => read(`licenses/${name}.txt`);
const licenseFiles = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|copyright|unlicense|third.?party)/i.test(f.name))
    .map((f) => read(join(dir, f.name)));

/** 배포된 꾸러미에 라이선스 파일이 없는 것. 원본 저장소에서 확인해 `licenses/`에 두었다. */
const MISSING = {
  "ts-rs": "ts-rs",
  "ts-rs-macros": "ts-rs",
  "webview2-com": "webview2-rs",
  "webview2-com-macros": "webview2-rs",
  "webview2-com-sys": "webview2-rs",
  meshopt: "meshopt-rs",
  ufbx: "ufbx",
};
/** 같은 저장소에서 나온 다른 꾸러미에 전문이 있는 것. */
const SAME = { "alloc-stdlib": "alloc-no-stdlib", selectors: "cssparser" };

function crates() {
  const tree = sh(`cargo tree -p asset-studio -e normal --target ${TARGET} --prefix none --locked -f "{p}"`);
  const used = new Set(tree.split("\n").map((l) => l.trim().split(" ").slice(0, 2).join(" ")));
  const all = JSON.parse(sh(`cargo metadata --format-version 1 --locked --filter-platform ${TARGET}`)).packages;
  const dir = (name) => dirname(all.find((p) => p.name === name).manifest_path);
  return all
    .filter((p) => p.source && used.has(`${p.name} v${p.version}`))
    .map((p) => ({
      name: `${p.name} ${p.version}`,
      license: p.license ?? "파일 참고",
      url: `https://crates.io/crates/${p.name}/${p.version}`,
      texts: MISSING[p.name] ? [ours(MISSING[p.name])] : licenseFiles(SAME[p.name] ? dir(SAME[p.name]) : dirname(p.manifest_path)),
    }));
}

function npm() {
  // tailwindcss와 vite는 만들 때만 쓰지만 결과에 그들의 코드가 조금 들어간다.
  const dirs = sh(`npm --prefix ${UI} ls --omit=dev --all --parseable`).trim().split(/\r?\n/).slice(1);
  return [...dirs, `${UI}/node_modules/tailwindcss`, `${UI}/node_modules/vite`].map((dir) => {
    const p = JSON.parse(read(join(dir, "package.json")));
    return {
      name: `${p.name} ${p.version}`,
      license: p.license,
      url: `https://www.npmjs.com/package/${p.name}/v/${p.version}`,
      // vite의 파일에는 앱에 들어가지 않는 도구의 라이선스가 이어진다.
      texts: licenseFiles(dir).map((t) => t.split("# Licenses of bundled dependencies")[0]),
    };
  });
}

function others() {
  const docs = join(sh("rustc --print sysroot").trim(), "share/doc/rust/COPYRIGHT-library.html");
  const std = [...read(docs).matchAll(/<pre>([\s\S]*?)<\/pre>/g)].map((m) =>
    m[1].replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(n)).replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&"),
  );
  return [
    { name: `Rust 표준 라이브러리 ${sh("rustc --version").split(" ")[1]}`, license: "MIT OR Apache-2.0", url: "https://github.com/rust-lang/rust", texts: std },
    { name: "SQLite", license: "저작권 없음(Public Domain)", url: "https://sqlite.org/copyright.html", texts: [] },
    { name: "WebView2 로더", license: "BSD-3-Clause", url: "https://www.nuget.org/packages/Microsoft.Web.WebView2", texts: [ours("WebView2")] },
    { name: "meshoptimizer", license: "MIT", url: "https://github.com/zeux/meshoptimizer", texts: [ours("meshoptimizer")] },
    { name: "fflate", license: "MIT", url: "https://github.com/101arrowz/fflate", texts: [ours("fflate")] },
    { name: "PixelOE", license: "Apache-2.0", url: "https://github.com/KohakuBlueleaf/PixelOE", texts: [ours("PixelOE-Apache-2.0")] },
    { name: "xatlas", license: "MIT AND BSD-3-Clause", url: "https://github.com/jpcy/xatlas", texts: [ours("xatlas")] },
    { name: "NSIS(설치 프로그램)", license: "Zlib AND CPL-1.0 등", url: "https://nsis.sourceforge.io", texts: [ours("NSIS")] },
    { name: "nsis_tauri_utils(설치 프로그램)", license: "MIT OR Apache-2.0", url: "https://github.com/tauri-apps/nsis-tauri-utils", texts: [ours("nsis-tauri-utils")] },
  ];
}

/** 줄바꿈이나 따옴표만 다른 같은 글은 한 번만 싣는다. 이름을 채우지 않은 Apache-2.0은 모두 같은 글로 본다. */
const key = (text) => {
  const words = text.toLowerCase().replace(/[^a-z0-9]+/g, "");
  const plain = words.startsWith("apachelicenseversion20") && (/yyyynameofcopyrightowner/.test(words) || words.endsWith("endoftermsandconditions"));
  return plain ? "apache-2.0" : words;
};

function body() {
  const groups = [["Rust", crates()], ["화면", npm()], ["그 밖에", others()]];
  const list = [];
  const texts = new Map();
  for (const [title, items] of groups) {
    list.push(`[${title}]`);
    for (const { name, license, url, texts: found } of items.sort((a, b) => (a.name < b.name ? -1 : 1))) {
      if (!found.length && name !== "SQLite") throw new Error(`${name}: 라이선스 전문이 없습니다`);
      list.push(`${name}  (${license})  ${url}`);
      for (const text of found) {
        const entry = texts.get(key(text)) ?? { text, names: new Set() };
        texts.set(key(text), { ...entry, names: entry.names.add(name) });
      }
    }
    list.push("");
  }
  const parts = [...texts.values()].map(({ text, names }) => `${LINE}\n쓰는 것: ${[...names].join(", ")}\n${LINE}\n\n${text.trim()}\n`);
  return [
    LINE,
    "목록",
    LINE,
    "",
    "MPL-2.0인 것은 고치지 않고 썼습니다. 소스는 적어 둔 주소에서 받을 수 있습니다.",
    "Blender 안에서 도는 blender/run.py는 이 앱과 따로인 GPL-3.0-or-later 파일입니다. 전문은 옆의 COPYING.txt에 있습니다.",
    "",
    ...list,
    LINE,
    read("THIRD_PARTY_NOTICES.md").trim(),
    "",
    ...parts,
  ].join("\n").replace(/\r\n?/g, "\n").replace(/[ \t\f]+$/gm, "");
}

/** 알려진 보안 문제와 허용하지 않은 라이선스가 있으면 명령이 실패해 여기서 멈춘다. */
function audit() {
  sh("cargo deny check");
  sh(`npm --prefix ${UI} audit --omit=dev`);
  return [
    "ATLAS STUDIO에 들어 있는 오픈소스",
    "",
    `검사한 날: ${new Date().toLocaleDateString("sv-SE")}`,
    `- cargo deny check (${sh("cargo deny --version").trim()}): 알려진 보안 문제, 허용하지 않은 라이선스, 모르는 출처 없음`,
    "- npm audit --omit=dev: 알려진 보안 문제 없음",
    "",
    "",
  ].join("\n");
}

const made = body();
if (process.argv.includes("--check")) {
  const saved = existsSync(OUT) ? read(OUT).replace(/\r\n/g, "\n") : "";
  if (saved.slice(saved.indexOf(LINE)) !== made) {
    console.error(`${basename(OUT)}가 지금 쓰는 것과 다릅니다. node scripts/notices.mjs를 실행하세요`);
    process.exit(1);
  }
  console.log("고지 파일이 지금 쓰는 것과 같음");
} else {
  writeFileSync(OUT, audit() + made);
  console.log(`${OUT}: ${Math.round(made.length / 1024)}K자`);
}
