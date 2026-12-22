// clips.rs — クリップ履歴の保存・検索・更新と、React から呼ぶコマンド一式。
//
// Rust メモ:
// - `pub` を付けた物だけが他モジュール（lib.rs など）から見える。
// - #[tauri::command] を付けた pub fn を lib.rs の generate_handler! に登録すると invoke できる。

use rusqlite::{Connection, OptionalExtension};
use tauri::{AppHandle, Emitter, State};

use crate::clip_model::{row_to_clip, Clip, CLIP_COLUMNS};
use crate::db::AppState;

/// プレーンテキストの自動保存（HTML なし）。テスト用の薄いラッパ。
#[cfg(test)]
pub fn record_clip(state: &AppState, content: &str) -> Result<bool, String> {
    record_text(state, content, None)
}

/// テキストの自動保存ヘルパー。同じ内容が既にあれば新規追加せず最新へ繰り上げる
/// （重複排除・ブックマークは維持）。`html` があればリッチ形式として併せて保存する。
/// 保存または繰り上げをしたら true。
pub fn record_text(state: &AppState, content: &str, html: Option<&str>) -> Result<bool, String> {
    if content.trim().is_empty() {
        return Ok(false);
    }
    let conn = state.lock()?;

    // 既存の同一内容を消してから入れ直す（新しい id で確実に最上段へ／重複排除）。
    // 元行のブックマーク・説明・タグは引き継ぐ。
    let carry = take_existing_meta(&conn, "content = ?1 AND kind = 'text'", content)?;
    let content_lower = content.to_lowercase();
    conn.execute(
        "INSERT INTO clips (content, content_lower, created_at, bookmark, kind, html)
         VALUES (?1, ?2, strftime('%s','now'), ?3, 'text', ?4)",
        rusqlite::params![content, content_lower, carry.bookmark, html],
    )
    .map_err(|e| e.to_string())?;
    restore_meta(&conn, conn.last_insert_rowid(), &carry)?;
    Ok(true)
}

/// 同じ内容を再コピーしたときに、消して入れ直す行から引き継ぐもの。
#[derive(Default)]
struct CarryOver {
    bookmark: i64,
    note: Option<String>,
    tags: Vec<i64>, // tags.id（名前で持つとタグ表記の揺れを増やすので id で持つ）
}

/// 重複排除の共通処理。`where_clause`（`?1` に `key` を束縛）に一致する既存行が
/// あれば削除し、引き継ぐ情報を返す。無ければ既定値（引き継ぎなし）。
/// 「削除 → 入れ直し」で最新行に繰り上げるので、ユーザーが付けた情報だけ持ち越す。
fn take_existing_meta(
    conn: &Connection,
    where_clause: &str,
    key: &str,
) -> Result<CarryOver, String> {
    let found: Option<(i64, i64, Option<String>)> = conn
        .query_row(
            &format!(
                "SELECT id, bookmark, note FROM clips WHERE {where_clause} ORDER BY id DESC LIMIT 1"
            ),
            rusqlite::params![key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((id, bookmark, note)) = found else {
        return Ok(CarryOver::default());
    };
    // 削除すると clip_tags は ON DELETE CASCADE で消えるので、先に控える。
    let tags = crate::tags::tag_ids_of(conn, id)?;
    conn.execute("DELETE FROM clips WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(CarryOver {
        bookmark,
        note,
        tags,
    })
}

/// 入れ直した行へ、引き継いだ説明とタグを戻す（ブックマークは INSERT 時に渡している）。
fn restore_meta(conn: &Connection, new_id: i64, carry: &CarryOver) -> Result<(), String> {
    if let Some(note) = &carry.note {
        crate::tags::set_note(conn, new_id, note)?;
    }
    crate::tags::attach_tag_ids(conn, new_id, &carry.tags)
}

/// ファイル/フォルダのコピー（パス一覧）を保存する。同じ内容があれば最上段へ繰り上げ。
/// content は改行区切りのパス。kind = "files"。
pub fn record_files(state: &AppState, content: &str) -> Result<bool, String> {
    if content.trim().is_empty() {
        return Ok(false);
    }
    let conn = state.lock()?;
    let carry = take_existing_meta(&conn, "content = ?1 AND kind = 'files'", content)?;
    let content_lower = content.to_lowercase();
    conn.execute(
        "INSERT INTO clips (content, content_lower, created_at, bookmark, kind)
         VALUES (?1, ?2, strftime('%s','now'), ?3, 'files')",
        rusqlite::params![content, content_lower, carry.bookmark],
    )
    .map_err(|e| e.to_string())?;
    restore_meta(&conn, conn.last_insert_rowid(), &carry)?;
    Ok(true)
}

/// 画像の自動保存ヘルパー。PNG は既に保存済みの前提で、行だけ追加する。
/// 同じ画像（hash 一致）が既にあれば新規追加せず最上段へ繰り上げる。
pub fn record_image(state: &AppState, image_path: &str, hash: &str) -> Result<bool, String> {
    let conn = state.lock()?;
    let old_path: Option<String> = conn
        .query_row(
            "SELECT image_path FROM clips WHERE hash = ?1 AND kind = 'image' ORDER BY id DESC LIMIT 1",
            [hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    // 同じ画像（hash 一致）の既存行は消して入れ直す（最上段へ／重複排除）。
    // ブックマーク・説明・タグは引き継ぐ。
    let carry = take_existing_meta(&conn, "hash = ?1 AND kind = 'image'", hash)?;
    conn.execute(
        "INSERT INTO clips (content, content_lower, created_at, bookmark, kind, image_path, hash)
         VALUES ('', '', strftime('%s','now'), ?3, 'image', ?1, ?2)",
        rusqlite::params![image_path, hash, carry.bookmark],
    )
    .map_err(|e| e.to_string())?;
    restore_meta(&conn, conn.last_insert_rowid(), &carry)?;
    // 保存先フォルダを変えた後に同じ画像をコピーすると、旧フォルダの PNG はどの行からも
    // 参照されなくなり、「履歴を消す」でも消えずに残り続ける。ここで片付ける。
    if let Some(old) = old_path.filter(|old| is_different_file(old, image_path)) {
        if let Err(e) = crate::image_storage::remove_image_file(&old) {
            eprintln!("record_image: {e}");
        }
    }
    Ok(true)
}

/// 2 つのパスが別々の実在ファイルを指すか。大小文字や区切りの表記揺れで同じファイルを
/// 「別物」と誤認すると、保存したばかりの画像を消してしまうので正規化して比べる。
fn is_different_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a != b,
        _ => false,
    }
}

/// 新しい順に最大 `limit` 件返す。
/// 一覧・検索は async（ワーカースレッド）で実行する。同期コマンドは UI スレッドで走るので、
/// 履歴が多いときの検索（入力 1 文字ごとに走る）でウィンドウが固まらないように。
#[tauri::command(async)]
pub fn list_clips(limit: i64, state: State<'_, AppState>) -> Result<Vec<Clip>, String> {
    let conn = state.lock()?;
    let sql =
        format!("SELECT {CLIP_COLUMNS} FROM clips ORDER BY created_at DESC, id DESC LIMIT ?1");
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut clips = stmt
        .query_map([limit], row_to_clip)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<Clip>, _>>()
        .map_err(|e| e.to_string())?;
    crate::clip_model::attach_tags(&conn, &mut clips)?;
    Ok(clips)
}

/// 検索。通常はスペース区切り token の AND 部分一致。use_regex なら正規表現。
/// 画像行は content が空なのでテキスト検索には基本ヒットしない（検索が空なら全件に出る）。
#[tauri::command(async)]
pub fn search_clips(
    query: String,
    limit: i64,
    offset: i64,
    bookmarks_only: bool,
    use_regex: bool,
    state: State<'_, AppState>,
) -> Result<Vec<Clip>, String> {
    // コマンドは「ロックを取って純関数を呼ぶ」だけに薄く保つ（テストしやすさのため）。
    let conn = state.lock()?;
    crate::clip_search::query_clips(&conn, &query, limit, offset, bookmarks_only, use_regex)
}

/// 指定 id の履歴を削除する。画像行なら PNG ファイルも消す。
#[tauri::command]
pub fn delete_clip(id: i64, state: State<AppState>) -> Result<(), String> {
    let conn = state.lock()?;
    delete_clip_inner(&conn, id)
}

/// 削除のコア。画像行なら PNG ファイルを消してから行を消す（ファイルを消せなければ行も
/// 残してエラーにする）。テスト可能なよう Connection を受け取る。
fn delete_clip_inner(conn: &Connection, id: i64) -> Result<(), String> {
    // 画像ファイルがあれば消すためにパスを先に取得。
    let path: Option<String> = conn
        .query_row("SELECT image_path FROM clips WHERE id = ?1", [id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    if let Some(p) = path {
        crate::image_storage::remove_image_file(&p)?;
    }

    conn.execute("DELETE FROM clips WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    // この行だけが使っていたタグは、一覧からも消す。
    crate::tags::prune_orphans(conn).map_err(|e| e.to_string())?;
    Ok(())
}

/// 指定種別の履歴を削除する。kind = "text" | "image"。
/// image のときは DB が参照している画像ファイルだけを消す（保存先の無関係ファイルは触らない）。
#[tauri::command]
pub fn clear_clips(kind: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let result = {
        let conn = state.lock()?;
        clear_clips_inner(&conn, &kind)
    };
    // 一部だけ消せた場合も画面を実態に合わせる。
    let _ = app.emit("clips-changed", ());
    result
}

/// 種別ごとの全削除のコア。画像ファイルを消せなかった行は残し、最後にエラーで知らせる。
fn clear_clips_inner(conn: &Connection, kind: &str) -> Result<(), String> {
    let mut failed: Vec<i64> = Vec::new();
    let mut error = None;
    if kind == "image" {
        let mut stmt = conn
            .prepare(
                "SELECT id, image_path FROM clips WHERE kind = 'image' AND image_path IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let images = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<(i64, String)>, _>>()
            .map_err(|e| e.to_string())?;
        for (id, path) in images {
            if let Err(e) = crate::image_storage::remove_image_file(&path) {
                failed.push(id);
                error = Some(e);
            }
        }
    }
    // 埋め込むのは自分で引いた整数 id だけ（ユーザー入力は入らない）。
    let keep = failed
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    conn.execute(
        &format!("DELETE FROM clips WHERE kind = ?1 AND id NOT IN ({keep})"),
        [kind],
    )
    .map_err(|e| e.to_string())?;
    // 消えた行だけが使っていたタグは一覧からも消す。
    crate::tags::prune_orphans(conn).map_err(|e| e.to_string())?;
    error.map_or(Ok(()), Err)
}

/// 指定 id のブックマークフラグを反転し、反転後の状態を返す。
#[tauri::command]
pub fn toggle_bookmark(id: i64, state: State<AppState>) -> Result<bool, String> {
    let conn = state.lock()?;

    let changed = conn
        .execute(
            "UPDATE clips SET bookmark = 1 - bookmark WHERE id = ?1",
            [id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("clip {id} not found"));
    }

    let bookmarked: i64 = conn
        .query_row("SELECT bookmark FROM clips WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?;
    Ok(bookmarked != 0)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::clip_search::query_clips;
    use crate::db::{dedupe_clips, open_state};
    use crate::image_storage::enforce_image_limit;

    /// テスト用のインメモリ DB を開く（":memory:" は SQLite のメモリ DB）。
    fn mem() -> AppState {
        open_state(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn record_clip_skips_empty_and_dedupes_to_top() {
        let s = mem();
        assert!(!record_clip(&s, "   ").unwrap()); // 空白のみ → 保存しない
        assert!(record_clip(&s, "hello").unwrap()); // 新規
        record_clip(&s, "world").unwrap();
        // 既存と同じ内容を再コピー → 重複追加せず最上段へ繰り上げ。
        assert!(record_clip(&s, "hello").unwrap());

        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all.len(), 2); // hello は 1 件だけ（重複しない）
        assert_eq!(all[0].content, "hello"); // 繰り上がって先頭
    }

    #[test]
    fn record_text_stores_and_dedupes_html() {
        let s = mem();
        record_text(&s, "Tokyo", Some("<b>Tokyo</b>")).unwrap();
        {
            let conn = s.lock().unwrap();
            let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
            assert_eq!(all[0].html.as_deref(), Some("<b>Tokyo</b>"));
        }
        // 同じプレーン内容を別の HTML で再コピー → 1 件のまま、HTML は最新で上書き。
        record_text(&s, "Tokyo", Some("<i>Tokyo</i>")).unwrap();
        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].html.as_deref(), Some("<i>Tokyo</i>"));
    }

    #[test]
    fn record_clip_dedupe_keeps_bookmark() {
        let s = mem();
        record_clip(&s, "keep me").unwrap();
        {
            let conn = s.lock().unwrap();
            conn.execute(
                "UPDATE clips SET bookmark = 1 WHERE content = 'keep me'",
                [],
            )
            .unwrap();
        }
        record_clip(&s, "other").unwrap();
        record_clip(&s, "keep me").unwrap(); // 再コピー → 繰り上げ（ブックマーク維持）

        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].content, "keep me");
        assert!(all[0].bookmark); // ブックマークは保たれる
    }

    #[test]
    fn dedupe_clips_collapses_existing_duplicates() {
        let s = mem();
        // 旧ロジック相当の重複を直接作る（content が重複した行）。
        {
            let conn = s.lock().unwrap();
            for (i, content) in ["a", "b", "a", "a"].iter().enumerate() {
                conn.execute(
                    "INSERT INTO clips (content, content_lower, created_at, bookmark, kind)
                     VALUES (?1, ?1, ?2, 0, 'text')",
                    rusqlite::params![content, i as i64],
                )
                .unwrap();
            }
            // 途中の重複 "a" にブックマークを付ける（残す行へ引き継がれるべき）。
            conn.execute("UPDATE clips SET bookmark = 1 WHERE id = 3", [])
                .unwrap();
            dedupe_clips(&conn).unwrap();
        }
        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all.len(), 2); // a, b 各 1 件
        let a = all.iter().find(|c| c.content == "a").unwrap();
        assert!(a.bookmark); // ブックマークが残す行へ引き継がれる
    }

    #[test]
    fn dedupe_clips_carries_bookmark_for_images_and_files() {
        let s = mem();
        let conn = s.lock().unwrap();
        // (kind, content, hash, bookmark)。画像は hash、ファイルは content でグループ化される。
        let rows = [
            ("image", "", Some("h1"), 1), // 古い方にだけブックマーク → 新しい方へ移る
            ("image", "", Some("h1"), 0),
            ("image", "", Some("h2"), 0), // 重複なし・ブックマークなしのまま
            ("files", "C:\\a.txt", None, 0),
            ("files", "C:\\a.txt", None, 1),
            ("files", "C:\\a.txt", None, 0),
        ];
        for (i, (kind, content, hash, bm)) in rows.iter().enumerate() {
            conn.execute(
                "INSERT INTO clips (content, content_lower, created_at, bookmark, kind, hash)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![content, i as i64, bm, kind, hash],
            )
            .unwrap();
        }
        dedupe_clips(&conn).unwrap();

        let mut stmt = conn
            .prepare("SELECT kind, hash, bookmark FROM clips ORDER BY id")
            .unwrap();
        let left: Vec<(String, Option<String>, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        // h1 / h2 / a.txt 各 1 件。ブックマークは残した行（最大 id）へ移っている。
        assert_eq!(
            left,
            vec![
                ("image".to_string(), Some("h1".to_string()), 1),
                ("image".to_string(), Some("h2".to_string()), 0),
                ("files".to_string(), None, 1),
            ]
        );
    }

    /// 起動時の重複整理は履歴件数に対して線形でなければならない。
    /// 以前は件数の二乗で、数千件でも起動が数秒〜数十秒止まった（画面もトレイも出ない）。
    #[test]
    fn dedupe_clips_stays_fast_on_large_history() {
        let s = mem();
        let conn = s.lock().unwrap();
        conn.execute_batch("BEGIN").unwrap();
        for i in 0..20_000 {
            let content = format!("clip {i} {}", "x".repeat(200));
            conn.execute(
                "INSERT INTO clips (content, content_lower, created_at, bookmark, kind)
                 VALUES (?1, ?1, ?2, ?3, 'text')",
                rusqlite::params![content, i, i % 50 == 0],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT").unwrap();

        let t = std::time::Instant::now();
        dedupe_clips(&conn).unwrap();
        // 二乗版は 20,000 件で数分かかる。線形なら debug ビルドでも 1 秒未満。
        assert!(
            t.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            t.elapsed()
        );
    }

    /// 条件なしの一覧と画像の重複判定は索引で引く（全行走査・全行ソートにしない）。
    #[test]
    fn list_and_image_lookup_use_indexes() {
        let s = mem();
        let conn = s.lock().unwrap();
        let plan = |sql: &str| -> String {
            let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let rows: Vec<String> = stmt
                .query_map([], |r| r.get::<_, String>(3))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            rows.join(" / ")
        };
        // query_clips（条件なし）と同じ形。
        let list = plan(
            "SELECT id FROM clips WHERE 1=1 ORDER BY created_at DESC, id DESC LIMIT 100 OFFSET 0",
        );
        assert!(list.contains("idx_clips_recent"), "{list}");
        assert!(!list.contains("TEMP B-TREE"), "{list}");
        // record_image の take_existing_meta と同じ形。
        let image = plan(
            "SELECT id FROM clips WHERE hash = 'h' AND kind = 'image' ORDER BY id DESC LIMIT 1",
        );
        assert!(image.contains("idx_clips_hash"), "{image}");
    }

    #[test]
    fn search_token_and_is_case_insensitive() {
        let s = mem();
        record_clip(&s, "Hello World").unwrap();
        record_clip(&s, "hello there").unwrap();
        record_clip(&s, "goodbye").unwrap();
        let conn = s.lock().unwrap();

        // "hello" は大文字小文字無視で 2 件ヒット。
        assert_eq!(
            query_clips(&conn, "hello", 100, 0, false, false)
                .unwrap()
                .len(),
            2
        );
        // "hello world" は AND で 1 件のみ。
        let r = query_clips(&conn, "hello world", 100, 0, false, false).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "Hello World");
    }

    #[test]
    fn search_matches_note_and_tag_names() {
        let s = mem();
        record_clip(&s, "AAA").unwrap();
        record_clip(&s, "BBB").unwrap();
        let conn = s.lock().unwrap();
        let a: i64 = conn
            .query_row("SELECT id FROM clips WHERE content = 'AAA'", [], |r| {
                r.get(0)
            })
            .unwrap();
        crate::tags::set_note(&conn, a, "請求書のひな形").unwrap();
        crate::tags::set_tags(&conn, a, &["仕事".into()]).unwrap();

        // 本文に無い語でも、説明とタグ名で引ける。
        assert_eq!(
            query_clips(&conn, "ひな形", 100, 0, false, false)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            query_clips(&conn, "仕事", 100, 0, false, false)
                .unwrap()
                .len(),
            1
        );
        // 付いているタグは結果にも入る。
        let r = query_clips(&conn, "AAA", 100, 0, false, false).unwrap();
        assert_eq!(r[0].tags, vec!["仕事"]);
        assert_eq!(r[0].note.as_deref(), Some("請求書のひな形"));
    }

    #[test]
    fn search_tag_tokens_and_together() {
        let s = mem();
        for c in ["one", "two", "three"] {
            record_clip(&s, c).unwrap();
        }
        let conn = s.lock().unwrap();
        let id = |c: &str| -> i64 {
            conn.query_row("SELECT id FROM clips WHERE content = ?1", [c], |r| r.get(0))
                .unwrap()
        };
        crate::tags::set_tags(&conn, id("one"), &["仕事".into(), "SQL".into()]).unwrap();
        crate::tags::set_tags(&conn, id("two"), &["仕事".into()]).unwrap();

        // 1 つなら「仕事」が付いた 2 件。
        assert_eq!(
            query_clips(&conn, "tag:仕事", 100, 0, false, false)
                .unwrap()
                .len(),
            2
        );
        // カンマ区切りは AND（絞り込み）なので 1 件。
        let r = query_clips(&conn, "tag:仕事,SQL", 100, 0, false, false).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "one");
        // 本文の語と併用できる。
        assert!(
            query_clips(&conn, "two tag:仕事", 100, 0, false, false)
                .unwrap()
                .len()
                == 1
        );
        assert!(query_clips(&conn, "two tag:SQL", 100, 0, false, false)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn regex_search_keeps_tag_filter_and_matches_note() {
        let s = mem();
        record_clip(&s, "order-123").unwrap();
        record_clip(&s, "order-456").unwrap();
        let conn = s.lock().unwrap();
        let id: i64 = conn
            .query_row(
                "SELECT id FROM clips WHERE content = 'order-123'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        crate::tags::set_tags(&conn, id, &["経理".into()]).unwrap();
        crate::tags::set_note(&conn, id, "四月分").unwrap();

        // 正規表現とタグ絞り込みの併用。
        let r = query_clips(&conn, r"tag:経理 order-\d+", 100, 0, false, true).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "order-123");
        // 説明も正規表現の対象。
        assert_eq!(
            query_clips(&conn, "四.分", 100, 0, false, true)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn recopy_keeps_note_and_tags() {
        let s = mem();
        record_clip(&s, "keep me").unwrap();
        {
            let conn = s.lock().unwrap();
            let id: i64 = conn
                .query_row("SELECT id FROM clips WHERE content = 'keep me'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            crate::tags::set_note(&conn, id, "大事なメモ").unwrap();
            crate::tags::set_tags(&conn, id, &["仕事".into()]).unwrap();
        }
        record_clip(&s, "other").unwrap();
        // 同じ内容を再コピー → 行は作り直されるが、付けた情報は消えない。
        record_clip(&s, "keep me").unwrap();

        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all[0].content, "keep me");
        assert_eq!(all[0].note.as_deref(), Some("大事なメモ"));
        assert_eq!(all[0].tags, vec!["仕事"]);
        // 引き継ぎで孤児タグが増えていない。
        assert_eq!(crate::tags::all_tags(&conn).unwrap(), vec!["仕事"]);
    }

    #[test]
    fn search_empty_returns_all_newest_first() {
        let s = mem();
        record_clip(&s, "a").unwrap();
        record_clip(&s, "b").unwrap();
        let conn = s.lock().unwrap();
        let r = query_clips(&conn, "  ", 100, 0, false, false).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "b"); // 新しい順
    }

    #[test]
    fn search_limit_caps_results() {
        let s = mem();
        for i in 0..5 {
            record_clip(&s, &format!("item{i}")).unwrap();
        }
        let conn = s.lock().unwrap();
        assert_eq!(
            query_clips(&conn, "item", 3, 0, false, false)
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn search_offset_paginates() {
        let s = mem();
        for i in 0..5 {
            record_clip(&s, &format!("item{i}")).unwrap();
        }
        let conn = s.lock().unwrap();
        // 新しい順は item4,3,2,1,0。2 件ずつページング。
        let p0 = query_clips(&conn, "item", 2, 0, false, false).unwrap();
        let p1 = query_clips(&conn, "item", 2, 2, false, false).unwrap();
        let p2 = query_clips(&conn, "item", 2, 4, false, false).unwrap();
        assert_eq!(
            p0.iter().map(|c| c.content.clone()).collect::<Vec<_>>(),
            ["item4", "item3"]
        );
        assert_eq!(
            p1.iter().map(|c| c.content.clone()).collect::<Vec<_>>(),
            ["item2", "item1"]
        );
        assert_eq!(
            p2.iter().map(|c| c.content.clone()).collect::<Vec<_>>(),
            ["item0"]
        );
    }

    #[test]
    fn regex_matches_and_rejects_invalid() {
        let s = mem();
        record_clip(&s, "order-123").unwrap();
        record_clip(&s, "order-abc").unwrap();
        let conn = s.lock().unwrap();

        let r = query_clips(&conn, r"\d{3}", 100, 0, false, true).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "order-123");

        // 不正な正規表現は Err。
        assert!(query_clips(&conn, "(", 100, 0, false, true).is_err());
    }

    #[test]
    fn bookmarks_filter_only_returns_bookmarks() {
        let s = mem();
        record_clip(&s, "mark me").unwrap();
        record_clip(&s, "not marked").unwrap();
        {
            let conn = s.lock().unwrap();
            conn.execute(
                "UPDATE clips SET bookmark = 1 WHERE content = 'mark me'",
                [],
            )
            .unwrap();
        } // ロックを解放してから次の lock を取る

        let conn = s.lock().unwrap();
        assert_eq!(
            query_clips(&conn, "", 100, 0, false, false).unwrap().len(),
            2
        );
        let marked = query_clips(&conn, "", 100, 0, true, false).unwrap();
        assert_eq!(marked.len(), 1);
        assert_eq!(marked[0].content, "mark me");
    }

    #[test]
    fn image_rows_appear_in_list() {
        let s = mem();
        record_clip(&s, "hello").unwrap();
        record_image(&s, "C:/x/abc.png", "abc").unwrap();
        let conn = s.lock().unwrap();
        let all = query_clips(&conn, "", 100, 0, false, false).unwrap();
        assert_eq!(all.len(), 2);
        // 新しい順なので先頭が画像。
        assert_eq!(all[0].kind, "image");
        assert_eq!(all[0].image_path.as_deref(), Some("C:/x/abc.png"));
    }

    // テスト用に指定サイズのダミー画像ファイルを作り、画像行として登録してパスを返す。
    fn make_image(s: &AppState, dir: &std::path::Path, name: &str, bytes: usize) -> String {
        let p = dir.join(name);
        std::fs::write(&p, vec![0u8; bytes]).unwrap();
        let path = p.to_string_lossy().to_string();
        record_image(s, &path, name).unwrap();
        path
    }

    #[test]
    fn record_files_dedups_and_marks_kind() {
        let s = mem();
        assert!(record_files(&s, "C:/a\nC:/b").unwrap());
        assert!(record_files(&s, "C:/c").unwrap());
        // 同じパス一覧を再度 → 重複追加せず最上段へ繰り上げ。
        assert!(record_files(&s, "C:/a\nC:/b").unwrap());

        let conn = s.lock().unwrap();
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM clips WHERE kind = 'files'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(total, 2); // a\nb と c の 2 件（重複しない）
        let top: String = conn
            .query_row(
                "SELECT content FROM clips ORDER BY created_at DESC, id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(top, "C:/a\nC:/b"); // 繰り上がって先頭
    }

    #[test]
    fn enforce_image_limit_removes_oldest_non_bookmarks() {
        let s = mem();
        let dir = std::env::temp_dir().join("kopipe_test_limit_a");
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = make_image(&s, &dir, "a.png", 100);
        let p2 = make_image(&s, &dir, "b.png", 100);
        let p3 = make_image(&s, &dir, "c.png", 100);

        // 合計 300、上限 150 → 古い順に p1,p2 を削除して 100 に。
        let removed = enforce_image_limit(&s, 150).unwrap();
        assert_eq!(removed, 200);
        assert!(!std::path::Path::new(&p1).exists());
        assert!(!std::path::Path::new(&p2).exists());
        assert!(std::path::Path::new(&p3).exists());

        let conn = s.lock().unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM clips WHERE kind='image'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn enforce_image_limit_keeps_bookmarks() {
        let s = mem();
        let dir = std::env::temp_dir().join("kopipe_test_limit_b");
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = make_image(&s, &dir, "bookmarked.png", 100); // 最古
        let p2 = make_image(&s, &dir, "x.png", 100);
        // 最古をブックマークにする。
        s.lock()
            .unwrap()
            .execute("UPDATE clips SET bookmark = 1 WHERE image_path = ?1", [&p1])
            .unwrap();

        // 上限 50（合計 200）。ブックマークは消さないので、非ブックマークの p2 だけ削除。
        enforce_image_limit(&s, 50).unwrap();
        assert!(std::path::Path::new(&p1).exists()); // ブックマークは残る
        assert!(!std::path::Path::new(&p2).exists());
    }

    #[test]
    fn delete_removes_row_and_image_file() {
        let s = mem();
        // 一時ファイルを作って画像行として登録。
        let path = std::env::temp_dir().join("kopipe_test_delete.png");
        std::fs::write(&path, b"dummy").unwrap();
        let path_str = path.to_string_lossy().to_string();
        record_image(&s, &path_str, "deadbeef").unwrap();

        let id: i64 = {
            let conn = s.lock().unwrap();
            conn.query_row("SELECT id FROM clips WHERE hash = 'deadbeef'", [], |r| {
                r.get(0)
            })
            .unwrap()
        };

        {
            let conn = s.lock().unwrap();
            delete_clip_inner(&conn, id).unwrap();
            // 行が消えている。
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM clips WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(count, 0);
        }
        // PNG ファイルも消えている。
        assert!(!path.exists());
    }

    /// 保存先フォルダを変えた後の再コピーで、旧フォルダの PNG が孤児にならない。
    #[test]
    fn recopy_after_dir_change_removes_old_file() {
        let s = mem();
        let base = std::env::temp_dir().join("kopipe_test_dir_change");
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let old = make_image(&s, &a, "same.png", 10);
        let new = make_image(&s, &b, "same.png", 10); // hash はファイル名なので同一画像扱い
        assert!(!Path::new(&old).exists());
        assert!(Path::new(&new).exists());

        // 表記が違うだけの同じファイルは消さない。
        let respelled = new.to_uppercase();
        record_image(&s, &respelled, "same.png").unwrap();
        assert!(Path::new(&new).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// 画像ファイルを消せないときは行を残してエラーにする（消えたように見せない）。
    #[test]
    fn delete_keeps_row_when_file_cannot_be_removed() {
        let s = mem();
        let dir = std::env::temp_dir().join("kopipe_test_undeletable");
        // remove_file はフォルダに対して失敗するので「消せないファイル」の代わりに使う。
        let blocked = dir.join("blocked.png");
        std::fs::create_dir_all(&blocked).unwrap();
        record_image(&s, &blocked.to_string_lossy(), "blocked").unwrap();
        let ok = make_image(&s, &dir, "ok.png", 10);

        let conn = s.lock().unwrap();
        let id: i64 = conn
            .query_row("SELECT id FROM clips WHERE hash = 'blocked'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(delete_clip_inner(&conn, id).is_err());
        assert!(clear_clips_inner(&conn, "image").is_err());
        assert!(!Path::new(&ok).exists()); // 消せるものは消えている
        let left: Vec<String> = query_clips(&conn, "", 100, 0, false, false)
            .unwrap()
            .into_iter()
            .filter_map(|c| c.image_path)
            .collect();
        assert_eq!(left, vec![blocked.to_string_lossy().to_string()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
