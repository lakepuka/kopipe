// capture.mjs — README・紹介ページ用のスクリーンショットと動くデモを撮る。
//
//   pnpm screenshots                    全部撮り直す
//   pnpm screenshots hero-dark themes   名前を指定して撮る
//
// 本物のフロントエンドをビルドし、IPC だけ mock.js に差し替えてヘッドレスの Edge で描画する。
// kopipe 本体は起動しないので、常用アプリの履歴 DB・自動起動・ホットキーには触れない。
// ブラウザは DevTools プロトコルで直接操作する（撮影のためだけの依存を増やさない）。
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

import { scenes } from "./scenes.mjs";
import { createRecorder } from "./webp.mjs";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const OUT = path.join(ROOT, "assets/screenshots");
const PARALLEL = 4;
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const names = process.argv.slice(2);
const unknown = names.filter((n) => !scenes[n]);
if (unknown.length > 0) {
  console.error(`不明な名前: ${unknown.join(", ")}\n使える名前: ${Object.keys(scenes).join(", ")}`);
  process.exit(1);
}

// WebView2 と同じ描画エンジンの Edge を使う。別のブラウザを使うときは BROWSER_PATH で指定する。
function findBrowser() {
  const found = [
    process.env.BROWSER_PATH,
    ...[process.env["ProgramFiles(x86)"], process.env.ProgramFiles].map(
      (dir) => dir && path.join(dir, "Microsoft/Edge/Application/msedge.exe"),
    ),
  ].find((p) => p && fs.existsSync(p));
  if (!found) throw new Error("Edge が見つからない。BROWSER_PATH で実行ファイルを指定する。");
  return found;
}

function serve(appDir) {
  const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css" };
  const server = http.createServer((req, res) => {
    const { pathname } = new URL(req.url, "http://localhost");
    const scene = pathname.startsWith("/scene/") && scenes[pathname.slice("/scene/".length)];
    if (scene) return res.writeHead(200, { "content-type": "text/html" }).end(scene.html);
    const file = path.join(appDir, pathname);
    if (!fs.existsSync(file) || !fs.statSync(file).isFile()) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

async function launchBrowser(profileDir) {
  const child = spawn(findBrowser(), [
    "--headless=new",
    "--remote-debugging-port=0",
    `--user-data-dir=${profileDir}`,
    "--no-first-run",
    "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1", // 外部へ通信させない
    // 「Web」プレビューの sandbox iframe が別プロセスになると、2 倍の解像度指定が届かず縮んで写る。
    "--disable-features=IsolateSandboxedIframes",
    // 並列で開いた窓どうしが重なっても、隠れた側の描画を後回しにさせない（極端に遅くなる）。
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    "--disable-background-timer-throttling",
    "about:blank",
  ]);
  const url = await new Promise((resolve, reject) => {
    let log = "";
    const timer = setTimeout(() => reject(new Error(`ブラウザが起動しない:\n${log}`)), 20000);
    child.on("error", reject);
    child.stderr.on("data", (chunk) => {
      log += chunk;
      const match = log.match(/ws:\/\/\S+/);
      if (match) {
        clearTimeout(timer);
        resolve(match[0]);
      }
    });
  });

  const socket = new WebSocket(url);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  const pending = new Map();
  const errors = new Map(); // sessionId → ページ内で起きた例外
  let lastId = 0;
  socket.onmessage = ({ data }) => {
    const msg = JSON.parse(data);
    if (msg.id) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    } else if (msg.method === "Runtime.exceptionThrown") {
      const { exception, text } = msg.params.exceptionDetails;
      errors.get(msg.sessionId)?.push(exception?.description ?? text);
    }
  };
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      // 応答が返らないまま無言で止まらないよう、どの命令で詰まったかを出して失敗にする。
      const timer = setTimeout(() => reject(new Error(`応答がない: ${method}`)), 15000);
      const settle = (done) => (value) => {
        clearTimeout(timer);
        done(value);
      };
      pending.set(++lastId, { resolve: settle(resolve), reject: settle(reject) });
      socket.send(JSON.stringify({ id: lastId, method, params, sessionId }));
    });
  const close = async () => {
    const exited = new Promise((resolve) => child.once("exit", resolve));
    send("Browser.close").catch(() => {});
    await Promise.race([exited, sleep(5000)]);
    child.kill();
  };
  return { send, errors, close };
}

// scenes.mjs の操作に渡すヘルパ。文字列にしてページ内で実行するので、外側の変数は使えない。
function pageHelpers() {
  const win = document.querySelector("iframe").contentWindow;
  const $ = (selector) => win.document.querySelector(selector);
  const $$ = (selector) => [...win.document.querySelectorAll(selector)];
  return {
    win,
    $,
    $$,
    sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
    row: (text) => $$(".clip-row").find((r) => r.textContent.includes(text)),
    // React が値の変化に気づくよう、素の setter で入れてから input を飛ばす。
    type(input, value) {
      const proto = win.HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(input, value);
      input.dispatchEvent(new win.Event("input", { bubbles: true }));
    },
    openMenu(row) {
      const { left, top } = row.getBoundingClientRect();
      const at = { clientX: left + 60, clientY: top + 14 };
      row.dispatchEvent(
        new win.MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...at }),
      );
    },
  };
}

async function capture({ send, errors }, origin, mock, name) {
  const { size, action, record, scale = 2 } = scenes[name];
  // 裏に回ったタブは入力や撮影に応答しなくなることがあるので、別々のウィンドウで開く。
  const { targetId } = await send("Target.createTarget", { url: "about:blank", newWindow: true });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const tab = (method, params) => send(method, params, sessionId);
  errors.set(sessionId, []);

  await tab("Page.enable");
  await tab("Runtime.enable");
  await tab("Page.addScriptToEvaluateOnNewDocument", { source: mock });
  // 並列で撮っても、どのタブも前面にある扱いにする（選択範囲の色などが変わるため）。
  await tab("Emulation.setFocusEmulationEnabled", { enabled: true });
  await tab("Emulation.setDeviceMetricsOverride", {
    width: size[0],
    height: size[1],
    deviceScaleFactor: scale,
    mobile: false,
  });
  await tab("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  await tab("Page.navigate", { url: `${origin}/scene/${name}` });
  await sleep(1500);

  const { exceptionDetails } = await tab("Runtime.evaluate", {
    expression: `(async () => {
      const helpers = (${pageHelpers})();
      for (let i = 0; i < 50 && !helpers.$(".container"); i++) await helpers.sleep(100);
      if (!helpers.$(".container")) throw new Error("アプリが描画されていない");
      // 裏のタブでは CSS の遷移が進まず、途中の色のまま写るので切っておく。
      const style = helpers.win.document.createElement("style");
      style.textContent = "*, ::before, ::after { transition: none !important }";
      helpers.win.document.head.append(style);
      await (${action ?? (() => {})})(helpers);
      await helpers.sleep(600);
    })()`,
    awaitPromise: true,
  });
  const failures = errors.get(sessionId);
  let image;
  if (record && !exceptionDetails) {
    const recorder = await createRecorder(send, tab, size, scale);
    await record({ tab, shot: recorder.shot });
    image = await recorder.finish();
  }
  if (exceptionDetails) failures.push(exceptionDetails.exception?.description);
  // 崩れた画面で既存の画像を上書きしないよう、エラーがあれば保存しない。
  if (failures.length > 0) throw new Error(failures.join("\n"));

  if (record) {
    fs.writeFileSync(path.join(OUT, `${name}.webp`), image);
  } else {
    const { data } = await tab("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(OUT, `${name}.png`), Buffer.from(data, "base64"));
  }
  await send("Target.closeTarget", { targetId });
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "kopipe-shots-"));
let server;
let browser;
try {
  // dist/ は tauri build の成果物なので触らず、一時フォルダへビルドする。
  const appDir = path.join(tmp, "app");
  await build({ root: ROOT, logLevel: "warn", build: { outDir: appDir, emptyOutDir: true } });
  server = await serve(appDir);
  browser = await launchBrowser(path.join(tmp, "profile"));
  fs.mkdirSync(OUT, { recursive: true });

  const origin = `http://127.0.0.1:${server.address().port}`;
  const mock = fs.readFileSync(new URL("./mock.js", import.meta.url), "utf8");
  const queue = names.length > 0 ? names : Object.keys(scenes);
  const worker = async () => {
    for (let name = queue.shift(); name; name = queue.shift()) {
      try {
        await capture(browser, origin, mock, name);
        console.log(`ok   ${name}`);
      } catch (e) {
        console.error(`FAIL ${name}\n${e.message}`);
        process.exitCode = 1;
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
} finally {
  await browser?.close();
  server?.close();
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
