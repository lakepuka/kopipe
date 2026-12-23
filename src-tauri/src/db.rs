// db.rs — SQLite 接続状態と起動時マイグレーション。

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

/// アプリ全体で共有する状態。
/// SQLite の `Connection` はスレッド間で同時に使えない（Sync でない）ため、
/// `Mutex` で包んで「同時に触るのは一人だけ」を保証する。
pub struct AppState {
    db: Mutex<Connection>,
}

impl AppState {
    /// 他モジュールから DB 接続を借りるためのアクセサ。
    pub fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.db.lock().map_err(|e| e.to_string())
    }
}

/// clips テーブルの列名一覧（PRAGMA table_info の 2 列目=index 1 が列名）。
fn clip_columns(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare("PRAGMA table_info(clips)")?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(cols)
}

/// 列が無ければ ALTER TABLE で追加する（既存 DB のマイグレーション用）。
fn ensure_column(conn: &Connection, col: &str, decl: &str) -> rusqlite::Result<()> {
    if !clip_columns(conn)?.iter().any(|name| name == col) {
        conn.execute(&format!("ALTER TABLE clips ADD COLUMN {col} {decl}"), [])?;
    }
    Ok(())
}

/// 旧列名が残っていて新列名が無ければ ALTER TABLE で改名する（マイグレーション用）。
fn rename_column_if_present(conn: &Connection, old: &str, new: &str) -> rusqlite::Result<()> {
    let cols = clip_columns(conn)?;
    if cols.iter().any(|c| c == old) && !cols.iter().any(|c| c == new) {
        conn.execute(
            &format!("ALTER TABLE clips RENAME COLUMN {old} TO {new}"),
            [],
        )?;
    }
    Ok(())
}

/// DB を開き、テーブルを用意して AppState を作る。
pub fn open_state(db_path: &Path) -> rusqlite::Result<AppState> {
    let conn = Connection::open(db_path)?;
    // clip_tags の ON DELETE CASCADE を効かせる（SQLite は既定で外部キーが無効）。
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    // 消した行の中身をゼロで上書きする。SQLite の既定では DELETE しても空きページに本文が
    // 残り、履歴から消したパスワード等を DB ファイルから読み出せてしまう。
    conn.execute_batch("PRAGMA secure_delete = ON;")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS clips (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            content      TEXT    NOT NULL,
            content_lower TEXT   NOT NULL,
            created_at   INTEGER NOT NULL,
            bookmark     INTEGER NOT NULL DEFAULT 0
        );",
    )?;
    // 旧列 favorite を bookmark へ改名（既存 DB のマイグレーション）。
    rename_column_if_present(&conn, "favorite", "bookmark")?;
    // 画像対応の列を（無ければ）追加する。
    ensure_column(&conn, "kind", "TEXT NOT NULL DEFAULT 'text'")?;
    ensure_column(&conn, "image_path", "TEXT")?;
    ensure_column(&conn, "hash", "TEXT")?;
    ensure_column(&conn, "html", "TEXT")?;
    // 説明（行に添えるメモ）。未設定は NULL。
    ensure_column(&conn, "note", "TEXT")?;
    // 一覧は常に「新しい順」で引く。索引が無いと条件なしの一覧（起動時・コピーのたびの
    // 再取得・スクロール）でも全行の本文を並べ替えることになり、5 万件で 100ms 超かかる。
    // 画像の重複判定（hash 一致）も、索引が無いと保存のたびに全行を走査する。
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_clips_recent ON clips(created_at DESC, id DESC);
         CREATE INDEX IF NOT EXISTS idx_clips_hash ON clips(hash) WHERE hash IS NOT NULL;",
    )?;
    // タグ。名前は大小文字を区別せず一意（NOCASE）。clips が消えれば紐付けも消える。
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tags (
            id   INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL COLLATE NOCASE UNIQUE
         );
         CREATE TABLE IF NOT EXISTS clip_tags (
            clip_id INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
            tag_id  INTEGER NOT NULL REFERENCES tags(id)  ON DELETE CASCADE,
            PRIMARY KEY (clip_id, tag_id)
         );
         CREATE INDEX IF NOT EXISTS idx_clip_tags_tag ON clip_tags(tag_id);",
    )?;
    // 既存データの重複を一度だけ整理する。
    dedupe_clips(&conn)?;
    // 廃止したブックマークを fav タグへ移す。重複整理が残す行へ印を寄せた後に行うこと。
    // bookmark 列は残す（列削除は避ける方針。旧版へ戻しても DB を開ける）。
    crate::tags::migrate_bookmarks(&conn)?;
    // 外部キーが無効なまま消えた行の残骸を掃除し、どこからも参照されないタグを落とす。
    crate::tags::prune_orphans(&conn)?;
    // secure_delete を入れる前に消された行の残骸を一掃する（初回だけ）。
    scrub_free_pages_once(&conn)?;
    // 設定テーブルを用意する。
    crate::settings::init(&conn)?;
    Ok(AppState {
        db: Mutex::new(conn),
    })
}

/// secure_delete 導入前の空きページに残った本文を、DB の詰め直し（VACUUM）で 1 度だけ消す。
/// 済み印は user_version に置く（settings だと「初期設定に戻す」で消え、毎回走ってしまう）。
fn scrub_free_pages_once(conn: &Connection) -> rusqlite::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version >= 1 {
        return Ok(());
    }
    // 空き容量不足などで失敗しても起動は止めない。印を付けず次回起動でやり直す。
    if let Err(e) = conn.execute_batch("VACUUM;") {
        eprintln!("db: VACUUM に失敗しました（次回起動で再試行）: {e}");
        return Ok(());
    }
    conn.execute_batch("PRAGMA user_version = 1;")
}

/// 既存データの重複を整理する（起動時に一度）。同一内容（テキスト/ファイルは content、
/// 画像は hash）の行は最新（id 最大）の 1 件だけ残す。
pub(crate) fn dedupe_clips(conn: &Connection) -> rusqlite::Result<()> {
    // --- テキスト/ファイル: (kind, content) でグループ化 ---
    // 残す行（グループ最大 id）にブックマークを引き継ぐ。
    // ※以前は「残す行ごとに clips 全体を EXISTS で走査」していて、履歴件数の二乗で遅くなり
    //   （5,000 件で数秒、10,000 件で数十秒）、起動が終わるまで画面もトレイも出なかった。
    //   グループ単位の HAVING で 1 回の集計に収めること。
    conn.execute(
        "UPDATE clips SET bookmark = 1
         WHERE bookmark = 0
           AND id IN (SELECT MAX(id) FROM clips WHERE kind IN ('text','files')
                      GROUP BY kind, content HAVING MAX(bookmark) = 1)",
        [],
    )?;
    conn.execute(
        "DELETE FROM clips
         WHERE kind IN ('text','files')
           AND id NOT IN (SELECT MAX(id) FROM clips WHERE kind IN ('text','files') GROUP BY kind, content)",
        [],
    )?;

    // --- 画像: hash でグループ化（同 hash は同じ PNG を指すのでファイルは消さない） ---
    conn.execute(
        "UPDATE clips SET bookmark = 1
         WHERE bookmark = 0
           AND id IN (SELECT MAX(id) FROM clips WHERE kind = 'image' AND hash IS NOT NULL
                      GROUP BY hash HAVING MAX(bookmark) = 1)",
        [],
    )?;
    conn.execute(
        "DELETE FROM clips
         WHERE kind = 'image' AND hash IS NOT NULL
           AND id NOT IN (SELECT MAX(id) FROM clips WHERE kind = 'image' AND hash IS NOT NULL GROUP BY hash)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DB ファイルの生バイト列に文字列が残っているか。
    fn file_contains(path: &Path, needle: &str) -> bool {
        let bytes = std::fs::read(path).unwrap();
        bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
    }

    /// ブックマーク時代の DB を開くと、重複整理を経ても印が fav タグとして残る。
    #[test]
    fn opening_old_db_turns_bookmarks_into_fav_tag() {
        let path = std::env::temp_dir().join(format!("kopipe_fav_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            // 最初期の列名（favorite）で、重複の古い方にだけ印がある状態。
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE clips (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT NOT NULL,
                    content_lower TEXT NOT NULL, created_at INTEGER NOT NULL,
                    favorite INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO clips (content, content_lower, created_at, favorite)
                 VALUES ('a', 'a', 1, 1), ('a', 'a', 2, 0), ('b', 'b', 3, 0);",
            )
            .unwrap();
        }
        // 2 回開いても結果は同じ（冪等）。
        for _ in 0..2 {
            let s = open_state(&path).unwrap();
            let conn = s.lock().unwrap();
            let all = crate::clip_search::query_clips(&conn, "", 100, 0, false, false).unwrap();
            assert_eq!(all.len(), 2);
            assert!(all[0].tags.is_empty()); // b
            assert_eq!(all[1].tags, vec!["fav"]); // a
        }
        std::fs::remove_file(&path).unwrap();
    }

    /// 消した本文が DB ファイルに残らない（導入前に消した分も、導入後に消した分も）。
    /// ファイルの中身を見るテストなので、ここだけは一時フォルダに実ファイルの DB を作る。
    #[test]
    fn deleted_content_does_not_remain_in_db_file() {
        let path = std::env::temp_dir().join(format!("kopipe_scrub_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let old = "OLD-SECRET-before-upgrade";
        let new = "NEW-SECRET-after-upgrade";

        // 旧バージョン相当: secure_delete なしで消した状態を作る。
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "PRAGMA secure_delete = OFF;
                 CREATE TABLE clips (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, content TEXT NOT NULL,
                    content_lower TEXT NOT NULL, created_at INTEGER NOT NULL,
                    bookmark INTEGER NOT NULL DEFAULT 0);",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO clips (content, content_lower, created_at) VALUES (?1, ?1, 1)",
                [old],
            )
            .unwrap();
            conn.execute("DELETE FROM clips", []).unwrap();
        }
        assert!(file_contains(&path, old)); // 前提: 旧動作では残っている

        {
            let s = open_state(&path).unwrap();
            assert!(!file_contains(&path, old));
            crate::clips::record_clip(&s, new).unwrap();
            assert!(file_contains(&path, new));
            s.lock().unwrap().execute("DELETE FROM clips", []).unwrap();
        }
        assert!(!file_contains(&path, new));
        std::fs::remove_file(&path).unwrap();
    }
}
