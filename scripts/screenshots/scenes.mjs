// scenes.mjs — 撮影する画面の一覧（構図・背景・撮影前の操作）。
// キーが assets/screenshots/<名前>.png のファイル名になる（動画の demo だけ .webp）。
import { demo } from "./demo.mjs";
import { app, arcs, DARK, icon, page, TEAL } from "./parts.mjs";

const onArcs = (colors, body) => page(colors.bg, arcs(colors, 900, -20, -150) + body);

function ogImage(lang) {
  const ja = lang === "ja";
  const title = ja
    ? "Ctrl 2回で、<br>コピーしたもの全部。"
    : "Press Ctrl twice.<br>Paste anything you copied.";
  const sub = ja
    ? "Windows 用・完全ローカルのクリップボード履歴"
    : "Fully local clipboard history for Windows";
  return page(
    DARK.bg,
    `${arcs(DARK, 760, 520, -90)}
     <div class="copy"><div class="icon">${icon}</div><h1>kopipe</h1><p>${title}</p><small>${sub}</small></div>
     ${app({ lang, style: "position:absolute;left:690px;top:45px" })}`,
    `.copy { position: absolute; left: 64px; top: 118px; width: 590px; color: #e8f1ef }
     .icon { width: 84px; height: 84px }
     h1 { font-size: 68px; line-height: 1; margin: 22px 0 20px; letter-spacing: -.03em }
     p { font-size: ${ja ? 31 : 35}px; line-height: 1.35; margin: 0 0 24px; font-weight: 600 }
     small { font-size: 19px; color: #8fc9be }`,
  );
}

// 380px 以下ではタグが隠れる（clips/meta.css）ので、テーマの差し色が見える幅にする。
const themes = page(
  DARK.bg,
  `${arcs(DARK, 1150, 130, -190)}
   <div class="grid">${["kopipe", "light", "mint", "grape", "honey", "sky"]
     .map((theme) => app({ theme, width: 390, height: 330 }))
     .join("")}</div>`,
  `.grid { position: relative; display: grid; grid-template-columns: repeat(3, 390px); gap: 36px }
   .window { box-shadow: 0 6px 14px #0006 }`, // 隣の窓に影が落ちないよう短くする
);

// --- 撮影前の操作 ---
// ページ内で実行されるので、この外側の変数は参照できない。使えるのは引数のヘルパだけ
// （capture.mjs の pageHelpers）。

const filterByTag = ({ $, type }) => type($(".search"), "tag:sql");

const openTagMenu = async ({ $, row, openMenu, sleep }) => {
  openMenu(row("SELECT name"));
  await sleep(600);
  $(".submenu-trigger").click();
};

const editNote = async ({ $$, row, openMenu, sleep }) => {
  openMenu(row("SELECT name"));
  await sleep(600);
  $$(".context-menu button")
    .find((b) => /note|説明/.test(b.textContent))
    .click();
};

const openWebView = async ({ $$, row, sleep }) => {
  row("Team offsite").querySelector(".row-badge").click();
  // 直後のクリックは「窓を前面に出すクリック」として App が無視するので待つ。
  await sleep(600);
  $$(".source-tab")
    .find((b) => b.textContent === "Web")
    .click();
};

const selectPart = async ({ win, $, $$, row, sleep }) => {
  const part = "DEMO-1234-5678";
  row(part).querySelector(".row-badge").click();
  await sleep(600);
  const area = $("textarea");
  const start = area.value.indexOf(part);
  win.focus();
  area.focus();
  area.setSelectionRange(start, start + part.length);
  area.dispatchEvent(new win.MouseEvent("mouseup", { bubbles: true }));
  await sleep(200);
  if ($$(".source-modal-footer button").some((b) => b.disabled)) {
    throw new Error("選択がアプリに伝わっていない");
  }
};

// --- 一覧 ---

const hero = (colors, options, action) => ({
  size: [700, 660],
  html: onArcs(colors, app(options)),
  action,
});

export const scenes = {
  "hero-dark": hero(DARK),
  "hero-light": hero(TEAL, { theme: "light" }),
  "hero-dark-ja": hero(DARK, { lang: "ja" }),
  "hero-light-ja": hero(TEAL, { theme: "light", lang: "ja" }),

  "feature-search": { ...hero(DARK, { height: 240 }, filterByTag), size: [700, 360] },
  "feature-menu": hero(DARK, {}, openTagMenu),
  "feature-notes-tags": hero(DARK, {}, editNote),
  "feature-rich-text": hero(DARK, {}, openWebView),
  "feature-paste-selection": hero(DARK, {}, selectPart),
  "feature-paste-selection-ja": hero(DARK, { lang: "ja" }, selectPart),
  // 大きさは system/window.rs の設定ウィンドウと同じ。
  "feature-settings": {
    ...hero(DARK, { view: "settings", width: 440, height: 380 }),
    size: [700, 500],
  },

  // 動くデモ（アニメーション WebP）。
  demo: demo("en"),
  "demo-ja": demo("ja"),

  themes: { size: [1314, 780], html: themes },
  // OGP は 1200×630 が標準なので等倍で書き出す。
  "og-image": { size: [1200, 630], html: ogImage("en"), scale: 1 },
  "og-image-ja": { size: [1200, 630], html: ogImage("ja"), scale: 1 },

  // 背景透過（個人サイトなどで好きな背景に載せる用）。
  "window-dark": { size: [560, 660], html: page("transparent", app()) },
  "window-light": { size: [560, 660], html: page("transparent", app({ theme: "light" })) },
};
