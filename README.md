<p align="center">
  <img src="assets/icon.png" alt="kopipe app icon" width="120" height="120">
</p>

# kopipe

[![CI](https://github.com/lakepuka/kopipe/actions/workflows/ci.yml/badge.svg)](https://github.com/lakepuka/kopipe/actions/workflows/ci.yml)

A **fast, sleek**, fully local clipboard‑history app for Windows. kopipe
sits quietly in the tray, instantly captures everything you copy (text,
files/folders, and images), and pastes any past item back in a snap. Double‑tap
**Ctrl** to summon it anywhere.

Your clipboard is sensitive, so kopipe keeps everything on your PC: no account,
no cloud, no telemetry. See [Privacy](#privacy).

kopipe（コピペ）は、**おしゃれでサクサク動く** Windows のクリップボード履歴アプリ。コピーしたテキスト・ファイル・画像を片っ端から自動で記録し、**Ctrl** 2回でパッと呼び出してサッと貼り付け。しかも全部あなたの PC の中だけで完結します。

> kopipe is Windows‑only (it relies on Win32 clipboard APIs).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/hero-dark.png">
    <img src="assets/screenshots/hero-light.png" alt="kopipe main window showing clipboard history" width="700">
  </picture>
</p>

## Features

- **Private by design**: history lives only on your machine — nothing is uploaded
- Automatic clipboard history: text, files/folders (`CF_HDROP`), images (PNG)
- Rich text: keeps HTML so links/formatting survive a paste; view Plain / HTML / Web
- Regex / keyword search, images‑only filter, deduplicated history
- Add a note and tags to any item; search matches them too (`tag:work,sql` to filter).
  Tagged images are never auto‑deleted by the image size limit; bookmarks from earlier
  versions become the `fav` tag
- Summon with a double‑tap of Ctrl (or Shift, or a custom shortcut)
- Themes, English / 日本語, optional launch at PC login (runs in the tray)

### Summon, search, paste

Double‑tap Ctrl, search your history, and click an item. It lands right where you were typing.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/screenshots/hero-dark.png">
  <img src="assets/screenshots/demo.webp" alt="Double-tapping Ctrl over a chat, searching the history for why, and pasting the result as a reply" width="860">
</picture>

### Paste just the part you need

Open any item, select some of the text, and paste only that.

<img src="assets/screenshots/feature-paste-selection.png" alt="A tracking number selected inside a copied message, with the Paste selection only button enabled" width="600">

### Find it by tag

Tag the items you reuse, then filter with one click or by typing `tag:sql`.

<img src="assets/screenshots/feature-search.png" alt="History filtered to three items tagged sql" width="600">

### Keep the formatting

Copied HTML keeps its links and tables. View it as plain text, HTML source, or a rendered page.

<img src="assets/screenshots/feature-rich-text.png" alt="Web view rendering a copied table with a link" width="600">

### Pick a theme

<img src="assets/screenshots/themes.png" alt="Six kopipe themes side by side: default, light, mint, grape, honey, and sky" width="860">

## Install

1. Download the latest `kopipe_x.y.z_x64-setup.exe` from the
   [Releases page](https://github.com/lakepuka/kopipe/releases).
2. Run the installer.
3. On first launch a short setup guide appears (language, welcome, optional
   auto‑start). After that kopipe stays in the tray — press **Ctrl twice** to open it.

Requirements: Windows 10/11 (x64 — Intel or AMD). The WebView2 runtime is preinstalled
on Windows 11 (the installer fetches it automatically if missing). There is no native
ARM64 build; on Windows 11 on ARM the x64 installer should run under emulation, but
that combination is untested.

> Windows 11 hides new tray icons by default. If you don't see kopipe in the
> tray, click the **^** chevron on the taskbar — you can drag the icon out to
> keep it visible.

> The installer isn't code‑signed yet, so Windows SmartScreen may warn
> "unknown publisher". Choose **More info → Run anyway**.

### Verify your download (optional)

Because the installer isn't signed, you can confirm it wasn't tampered with by
checking its SHA‑256 checksum against the value published in each release's notes:

```powershell
PS> (Get-FileHash .\kopipe_0.1.0_x64-setup.exe -Algorithm SHA256).Hash
A28367D24A0A13DEA73297C7608FA0E795559C57591DBC652FCF76FCA4BF393D
```

The output must match the `SHA‑256` listed for that release (the value above is
for v0.1.0).

## Usage

- **Ctrl × 2**: show / hide the window (configurable in Settings)
- **Click a row**: paste it into the app you were just using
- **Right‑click a row** (or the ⋮ button): view, copy, paste as plain text,
  edit note / tags, toggle tags, delete
- **Tray icon**: show window, open settings, quit
- **Launching kopipe again** (shortcut, Start menu): brings the window up
  instead of starting a second copy. Only the login auto‑start stays quietly in
  the tray without opening a window.

## Privacy

kopipe runs entirely on your computer. Your clipboard history is stored in a
local SQLite database at `%APPDATA%\io.github.lakepuka.kopipe\kopipe.db` and
never leaves the device. There are no accounts, no analytics, and no servers —
kopipe makes no network connections during normal use. Previewing copied HTML
("Web" view) never loads remote images or styles.

Content that an app marks as "do not record" (as many password managers do) is
skipped, following the same Windows convention as the built‑in Win+V history.
Anything else you copy — including a password copied from an app that doesn't set
that mark — is stored unencrypted, so delete such items if you don't want them kept.

> One exception: an **optional update check** (on by default, toggle in
> Settings → Updates) contacts GitHub once on launch to compare version numbers
> and shows a notice if a newer release exists. Nothing from your clipboard is
> ever transmitted, and you can turn it off.

## Contributing

Bug reports and pull requests are welcome. This project follows the
[Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). For
vulnerability reports, see [`SECURITY.md`](SECURITY.md) instead of opening a
public issue.

## Build from source

Prerequisites: [Node.js](https://nodejs.org/) + [pnpm](https://pnpm.io/),
[Rust](https://www.rust-lang.org/tools/install), and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for Windows
(MSVC build tools + WebView2).

```bash
pnpm install        # install JS deps
pnpm tauri dev      # run in development
pnpm tauri build    # build the installer
```

The installer is written to `src-tauri/target/release/bundle/nsis/`.

Frontend checks: `pnpm verify` runs format check, lint, TypeScript, and Vitest.
Rust checks: `cargo fmt --check`, `cargo check`, and `cargo test` in `src-tauri/`.

To fill the history with sample data while developing: `pnpm run seed [count]`
(defaults to 1000). It writes directly to the local DB above.

## Tech stack

Tauri 2 · React 19 + TypeScript · Rust · SQLite (rusqlite).

## License

[MIT](LICENSE) © 2026 lakepuka
