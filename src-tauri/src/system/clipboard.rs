// clipboard.rs — クリップボードの監視・保存、貼り付け（テキスト/画像）、PNG 変換。

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// クリップボード監視のポーリング間隔。
const POLL_INTERVAL_MS: u64 = 700;
/// クリップボードへ載せてから Ctrl+V を送るまでの待ち（反映待ち）。
const PASTE_DELAY_MS: u64 = 120;

/// 選択した履歴を「元アプリへ貼り付け」する。
/// クリップボードへ載せ → kopipe を隠し → 記録した入力先へフォーカスを戻し → Ctrl+V。
/// `html` があればプレーンと HTML の両方を載せる（貼り付け先がリッチを扱えれば HTML）。
#[tauri::command]
pub fn paste_clip(content: String, html: Option<String>, app: AppHandle) -> Result<(), String> {
    set_clipboard_text(&app, &content, html.as_deref())?;

    // クリップボード監視の再検知（最大 POLL_INTERVAL_MS 遅延）を待たず、record_text を
    // その場で呼んで先頭へ昇格させる（自動保存と同じ「同一内容なら削除して入れ直す」ロジック）。
    let state = app.state::<crate::db::AppState>();
    if crate::clips::record_text(&state, &content, html.as_deref())? {
        let _ = app.emit("clips-changed", ());
    }

    finish_paste(&app);
    Ok(())
}

/// クリップボードへ載せた後の共通処理：必要なら main を隠し、記録した入力先へフォーカスを
/// 戻して Ctrl+V を送る。ピン留め中は main を隠さず前面に残す。
fn finish_paste(app: &AppHandle) {
    use std::{thread, time::Duration};

    if super::window::should_hide_after_paste(super::window::is_pinned()) {
        if let Some(win) = app.get_webview_window(super::window::MAIN) {
            let _ = win.hide();
        }
    }
    #[cfg(windows)]
    super::win32::restore_prev_focus();

    thread::sleep(Duration::from_millis(PASTE_DELAY_MS));
    super::win32::send_ctrl_v();
}

/// メニューの「コピー」。`html` があればプレーンと HTML の両方をクリップボードへ載せる。
#[tauri::command]
pub fn copy_text(content: String, html: Option<String>, app: AppHandle) -> Result<(), String> {
    set_clipboard_text(&app, &content, html.as_deref())
}

/// プレーン（＋あれば HTML）をクリップボードへ載せる共通処理。
fn set_clipboard_text(app: &AppHandle, content: &str, html: Option<&str>) -> Result<(), String> {
    #[cfg(windows)]
    if let Some(html) = html {
        return super::win32::set_clipboard_html(content, html);
    }
    #[cfg(not(windows))]
    let _ = html;
    app.clipboard()
        .write_text(content.to_string())
        .map_err(|e| e.to_string())
}

/// 画像履歴を「元アプリへ貼り付け」する。PNG を読み込んでクリップボードへ載せ、Ctrl+V。
#[tauri::command]
pub fn paste_image(id: i64, app: AppHandle) -> Result<(), String> {
    use tauri::image::Image;

    let state = app.state::<crate::db::AppState>();
    let (path, hash) = crate::image_storage::image_path_and_hash(&state, id)?;
    let (rgba, w, h) = crate::image_storage::decode_png(&path)?;

    app.clipboard()
        .write_image(&Image::new_owned(rgba, w, h))
        .map_err(|e| e.to_string())?;

    // クリップボード監視の再検知（最大 POLL_INTERVAL_MS 遅延）を待たず、record_image を
    // その場で呼んで先頭へ昇格させる（自動保存と同じ「同一ハッシュなら削除して入れ直す」ロジック）。
    crate::clips::record_image(&state, &path, &hash)?;
    let _ = app.emit("clips-changed", ());

    finish_paste(&app);
    Ok(())
}

/// ファイル一覧を CF_HDROP で書き戻し、元アプリ（エクスプローラー等）へ貼り付ける。
#[tauri::command]
pub fn paste_files(paths: Vec<String>, app: AppHandle) -> Result<(), String> {
    super::win32::set_clipboard_files(&paths)?;
    finish_paste(&app);
    Ok(())
}

/// ファイル一覧を CF_HDROP でクリップボードへ載せる（貼り付けはしない）。
#[tauri::command]
pub fn copy_files(paths: Vec<String>) -> Result<(), String> {
    super::win32::set_clipboard_files(&paths)
}

/// エクスプローラーで開く。ディレクトリはそのまま開き、ファイルは親を開いて選択する。
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::path::Path;
        use std::process::Command;

        // 実在するパスだけを対象にする（削除・移動済みの古い履歴で誤った場所を開かない）。
        let p = Path::new(&path);
        if !p.exists() {
            return Err(format!("path not found: {path}"));
        }
        // explorer は成功時も非 0 を返すことがあるので spawn のみ（終了コードは見ない）。
        let arg = if p.is_dir() {
            path.clone()
        } else {
            format!("/select,{path}")
        };
        Command::new("explorer")
            .arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("reveal is only implemented on Windows".into())
    }
}

/// クリップボードを定期的に監視し、変化したテキスト/画像を自動で履歴に保存する。
/// 別スレッドでポーリングし、保存時はフロントへ "clips-changed" を emit してライブ更新させる。
pub(crate) fn setup_clipboard_monitor(app: &AppHandle) {
    use std::time::Duration;

    use crate::clips::record_text;
    use crate::db::AppState;

    let app = app.clone();
    std::thread::spawn(move || {
        // 起動時点の内容を「最後に見た値」として初期化（既存内容を即保存しないため）。
        let mut last_text = app.clipboard().read_text().unwrap_or_default();
        #[cfg(windows)]
        let mut last_files = super::win32::read_clipboard_files()
            .map(|f| f.join("\n"))
            .unwrap_or_default();
        let mut last_image = app
            .clipboard()
            .read_image()
            .ok()
            .map(|im| hash_bytes(im.rgba()))
            .unwrap_or_default();
        // 最後に読み終えた時点のクリップボード変更番号。
        let mut seen_seq = super::win32::clipboard_sequence();

        loop {
            std::thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));

            // ピン留め中は常駐したまま他アプリへ貼り付けるので、貼り付け先（直前のフォーカス）
            // を継続的に更新しておく。前面が自分（kopipe）のときは更新しない。
            #[cfg(windows)]
            if super::window::is_pinned() && !super::win32::foreground_is_ours() {
                super::win32::capture_prev_focus();
            }

            // 変更番号が前回のままなら中身は読まない。以前は毎回全形式を読み直しており、
            // 画像が載ったままだと 700ms ごとに全ピクセルの RGBA 変換とハッシュ計算
            // （4K で数十 MB）を延々と繰り返していた。
            // 読めた形式があった回だけ「読み終えた」とする（他アプリが開いていて読めなかった
            // 変更は次の周回で拾い直す）。
            let seq = super::win32::clipboard_sequence();
            if !clipboard_changed(seq, seen_seq) {
                continue;
            }

            // パスワードマネージャー等が「履歴に残すな」と印を付けた内容は読まずに捨てる。
            // 読んでいる最中に差し替わることもあるので、各形式を読んだ後・保存する前にも
            // 「いま読んだのが、印を確かめたのと同じ内容か」を確かめ直す（違えば seen_seq を
            // 進めず、次の周回で読み直す）。
            match super::win32::clipboard_opted_out() {
                Some(false) => {}
                Some(true) => {
                    seen_seq = seq;
                    continue;
                }
                None => continue, // 他アプリが開いていて判定できない → 次の周回で
            }
            let still_allowed = || {
                // 番号は最後に取る。印を見た後の差し替わりも拾うため。
                let opted_out = super::win32::clipboard_opted_out();
                may_record(opted_out, seq, super::win32::clipboard_sequence())
            };

            // まずテキストを試す。読めたらこのラウンドはテキストとして処理。
            if let Ok(text) = app.clipboard().read_text() {
                let is_new = !text.trim().is_empty() && text != last_text;
                // 同じクリップにリッチ形式(HTML)があれば併せて保存する。
                let html = if is_new {
                    super::win32::read_clipboard_html()
                } else {
                    None
                };
                if !still_allowed() {
                    continue;
                }
                seen_seq = seq;
                if is_new {
                    last_text = text.clone();
                    match record_text(&app.state::<AppState>(), &text, html.as_deref()) {
                        Ok(true) => {
                            let _ = app.emit("clips-changed", ());
                        }
                        Ok(false) => {}
                        Err(e) => eprintln!("record_text failed: {e}"),
                    }
                }
                continue;
            }

            // テキストが無ければファイル/フォルダ（CF_HDROP）を試す。
            #[cfg(windows)]
            {
                if let Some(files) = super::win32::read_clipboard_files() {
                    if !still_allowed() {
                        continue;
                    }
                    seen_seq = seq;
                    let joined = files.join("\n");
                    if !joined.is_empty() && joined != last_files {
                        last_files = joined.clone();
                        match crate::clips::record_files(&app.state::<AppState>(), &joined) {
                            Ok(true) => {
                                let _ = app.emit("clips-changed", ());
                            }
                            Ok(false) => {}
                            Err(e) => eprintln!("record_files failed: {e}"),
                        }
                    }
                    continue;
                }
            }

            // それも無ければ画像を試す。
            if let Ok(img) = app.clipboard().read_image() {
                if !still_allowed() {
                    continue;
                }
                seen_seq = seq;
                let rgba = img.rgba();
                if rgba.is_empty() {
                    continue;
                }
                let hash = hash_bytes(rgba);
                if hash == last_image {
                    continue; // 同じ画像が載りっぱなし → 何もしない
                }
                last_image = hash.clone();
                // 保存先は設定で変えられるので、保存のたびに解決して用意する。
                let dir = crate::image_storage::image_dir(&app);
                let _ = std::fs::create_dir_all(&dir);
                match save_image_clip(&app, &dir, rgba, img.width(), img.height(), &hash) {
                    Ok(()) => {
                        let _ = app.emit("clips-changed", ());
                        // 上限超過なら古い画像を自動削除。
                        let state = app.state::<AppState>();
                        let limit = crate::image_storage::image_limit_mb(&state)
                            .saturating_mul(1024 * 1024);
                        if let Ok(removed) =
                            crate::image_storage::enforce_image_limit(&state, limit)
                        {
                            if removed > 0 {
                                let _ = app.emit("clips-changed", ());
                            }
                        }
                    }
                    Err(e) => eprintln!("save_image_clip failed: {e}"),
                }
            }
        }
    });
}

/// RGBA を PNG にエンコードして保存し、DB に画像行を追加する。
fn save_image_clip(
    app: &AppHandle,
    dir: &std::path::Path,
    rgba: &[u8],
    width: u32,
    height: u32,
    hash: &str,
) -> Result<(), String> {
    let png = crate::image_storage::encode_png(rgba, width, height)?;
    let path = dir.join(format!("{hash}.png"));
    std::fs::write(&path, &png).map_err(|e| e.to_string())?;
    let path_str = path.to_string_lossy().to_string();
    crate::clips::record_image(&app.state::<crate::db::AppState>(), &path_str, hash)?;
    Ok(())
}

/// バイト列の安定ハッシュ（重複画像の検出とファイル名に使う）。
fn hash_bytes(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// 前回読み終えてからクリップボードが変わったか。変更番号が取れない環境では
/// 判定できないので、従来どおり毎回読む（＝変わったとみなす）。（テスト対象）
fn clipboard_changed(seq: Option<u32>, seen: Option<u32>) -> bool {
    seq.is_none() || seq != seen
}

/// 読み終えた内容を保存してよいか。印だけを見ると「普通 → 秘密（ここを読む）→ 普通」と
/// 素早く入れ替わったときに秘密を保存してしまうので、読む前から変更番号が動いていない
/// ことも求める。（テスト対象）
fn may_record(opted_out: Option<bool>, seq_before: Option<u32>, seq_after: Option<u32>) -> bool {
    opted_out == Some(false) && seq_before == seq_after
}

#[cfg(test)]
mod tests {
    use super::{clipboard_changed, may_record};

    #[test]
    fn records_only_the_content_that_was_checked() {
        assert!(may_record(Some(false), Some(5), Some(5)));
        // 読んでいる間に差し替わった → 今の内容に印が無くても保存しない。
        assert!(!may_record(Some(false), Some(5), Some(7)));
        assert!(!may_record(Some(true), Some(5), Some(5)));
        assert!(!may_record(None, Some(5), Some(5))); // 判定できない
        assert!(may_record(Some(false), None, None)); // 番号が取れない環境では印だけで判断
    }

    #[test]
    fn reads_only_when_sequence_moved() {
        assert!(!clipboard_changed(Some(5), Some(5))); // 変化なし → 読まない
        assert!(clipboard_changed(Some(6), Some(5))); // 変化あり
        assert!(clipboard_changed(Some(5), None)); // 起動時に取れなかった → 読む
        assert!(clipboard_changed(None, None)); // 取れない環境 → 毎回読む（従来動作）
    }
}
