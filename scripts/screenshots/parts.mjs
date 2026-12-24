// parts.mjs — 画面の部品（背景・アプリの窓）。scenes.mjs と demo.mjs で共有する。
import fs from "node:fs";

export const DARK = { bg: "#0c2f29", back: "#123f37", front: "#17544a" };
export const TEAL = { bg: "#2dd4bf", back: "#25c2ae", front: "#5fe3d2" };

export const icon = fs
  .readFileSync(new URL("../../assets/icon.svg", import.meta.url), "utf8")
  .replace('width="1024" height="1024"', 'width="100%" height="100%"');

// アプリ本体。縦長のリストらしく見えるよう、幅は初期値（tauri.conf.json の 580）より細くしている。
// 窓は利用者が自由に縮められるので、実際に作れる見た目の範囲。
export function app({
  theme = "kopipe",
  lang = "en",
  view,
  reply,
  width = 440,
  height = 540,
  style = "",
} = {}) {
  const query = new URLSearchParams({
    theme,
    lang,
    ...(view && { view }),
    ...(reply && { reply }),
  });
  return `<div class="window" style="width:${width}px;height:${height}px;${style}">
    <iframe width="${width}" height="${height}" src="/index.html?${query}"></iframe>
  </div>`;
}

// 背景の模様。アプリアイコンの二重の弧を大きく敷く。
export function arcs({ back, front }, width, left, top) {
  const d = "M307 246C532 246 584 348 584 430C584 512 532 614 307 614";
  const attrs = 'fill="none" stroke-width="113" stroke-linecap="round"';
  return `<svg class="arcs" style="width:${width}px;left:${left}px;top:${top}px" viewBox="150 130 700 760">
    <path d="${d}" stroke="${back}" ${attrs}/>
    <path d="${d}" stroke="${front}" ${attrs} transform="translate(154,174)"/>
  </svg>`;
}

export const page = (background, body, css = "") => `<!doctype html><meta charset="utf-8"><style>
  * { box-sizing: border-box }
  html, body { margin: 0; height: 100%; overflow: hidden; background: ${background} }
  body { position: relative; display: grid; place-items: center;
    font-family: "Segoe UI Variable Display", "Segoe UI", "Yu Gothic UI", sans-serif }
  iframe { border: 0; display: block }
  .arcs { position: absolute }
  /* 角丸・影・細い枠は OS が付けるものなので、ここで再現する。 */
  .window { position: relative; overflow: hidden; border-radius: 9px;
    box-shadow: 0 0 0 1px #0003, 0 4px 10px #0003, 0 26px 60px #0007 }
  .window::after { content: ""; position: absolute; inset: 0; border-radius: inherit;
    box-shadow: inset 0 0 0 1px #ffffff24; pointer-events: none }
  ${css}
</style>${body}`;
