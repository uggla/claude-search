use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool};
use sqlx::Row;
use walkdir::WalkDir;

use crate::parser::parse_session_file;
use crate::project_path::derive_project_path;
use crate::types::SessionRecord;

pub async fn open_db() -> Result<SqlitePool> {
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("claude-search");
    fs::create_dir_all(&cache_dir)?;

    let db_path = cache_dir.join("index.db");
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(5));

    let pool = SqlitePool::connect_with(options).await?;
    create_schema(&pool).await?;
    Ok(pool)
}

async fn create_schema(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS session_cache (
            session_id TEXT PRIMARY KEY,
            folder TEXT NOT NULL,
            project_path TEXT,
            summary TEXT,
            ai_title TEXT,
            custom_title TEXT,
            created TEXT,
            modified TEXT,
            message_count INTEGER DEFAULT 0
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_session_cache_folder ON session_cache(folder)")
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
            title, body, tokenize='trigram case_sensitive 0'
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS search_map (
            rowid INTEGER PRIMARY KEY,
            session_id TEXT NOT NULL,
            folder TEXT
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_search_map_session ON search_map(session_id)")
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS folder_meta (
            folder TEXT PRIMARY KEY,
            project_path TEXT,
            index_mtime_ms REAL
        )",
    )
    .execute(pool)
    .await?;

    Ok(())
}

fn claude_projects_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".claude").join("projects"))
}

pub async fn refresh_index(pool: &SqlitePool, force: bool) -> Result<IndexStats> {
    let projects_dir = claude_projects_dir().ok_or_else(|| anyhow::anyhow!("cannot find home"))?;
    if !projects_dir.exists() {
        return Ok(IndexStats {
            total_sessions: 0,
            updated: 0,
            duration_ms: 0,
        });
    }

    let start = std::time::Instant::now();
    let mut updated = 0u64;

    let folders: Vec<_> = fs::read_dir(&projects_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .collect();

    for folder_entry in &folders {
        let folder_name = folder_entry.file_name().to_string_lossy().to_string();
        let folder_path = folder_entry.path();

        let folder_max_mtime = max_mtime_in_folder(&folder_path);

        if !force {
            let row = sqlx::query("SELECT index_mtime_ms FROM folder_meta WHERE folder = ?")
                .bind(&folder_name)
                .fetch_optional(pool)
                .await?;
            if let Some(row) = row {
                let cached_mtime: f64 = row.get("index_mtime_ms");
                if (folder_max_mtime - cached_mtime).abs() < 1.0 {
                    continue;
                }
            }
        }

        let project_path = derive_project_path(&folder_path).unwrap_or_default();
        updated += refresh_folder(pool, &folder_path, &folder_name, &project_path).await?;

        sqlx::query(
            "INSERT INTO folder_meta (folder, project_path, index_mtime_ms)
             VALUES (?, ?, ?)
             ON CONFLICT(folder) DO UPDATE SET
               project_path = excluded.project_path,
               index_mtime_ms = excluded.index_mtime_ms",
        )
        .bind(&folder_name)
        .bind(&project_path)
        .bind(folder_max_mtime)
        .execute(pool)
        .await?;
    }

    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM session_cache")
        .fetch_one(pool)
        .await?;

    Ok(IndexStats {
        total_sessions: total.0 as u64,
        updated,
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

async fn refresh_folder(
    pool: &SqlitePool,
    folder_path: &Path,
    folder_name: &str,
    project_path: &str,
) -> Result<u64> {
    let mut updated = 0u64;

    let cached_sessions: Vec<(String, String)> =
        sqlx::query_as("SELECT session_id, modified FROM session_cache WHERE folder = ?")
            .bind(folder_name)
            .fetch_all(pool)
            .await?;

    let cached_map: std::collections::HashMap<String, String> =
        cached_sessions.into_iter().collect();

    let mut seen = std::collections::HashSet::new();

    for entry in WalkDir::new(folder_path)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if !path.is_file() || path.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        let session_id = match path.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        seen.insert(session_id.clone());

        let file_modified = path
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(|t| {
                chrono::DateTime::<chrono::Utc>::from(t)
                    .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                    .to_string()
            })
            .unwrap_or_default();

        if let Some(cached_modified) = cached_map.get(&session_id) {
            if cached_modified == &file_modified {
                continue;
            }
        }

        if let Some(record) = parse_session_file(path, folder_name, project_path) {
            upsert_session(pool, &record).await?;
            updated += 1;
        }
    }

    for (session_id, _) in &cached_map {
        if !seen.contains(session_id) {
            delete_session(pool, session_id).await?;
        }
    }

    Ok(updated)
}

async fn upsert_session(pool: &SqlitePool, record: &SessionRecord) -> Result<()> {
    sqlx::query(
        "INSERT INTO session_cache (session_id, folder, project_path, summary, ai_title, custom_title, created, modified, message_count)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(session_id) DO UPDATE SET
           folder = excluded.folder, project_path = excluded.project_path,
           summary = excluded.summary, ai_title = excluded.ai_title,
           custom_title = excluded.custom_title,
           created = excluded.created, modified = excluded.modified,
           message_count = excluded.message_count",
    )
    .bind(&record.session_id)
    .bind(&record.folder)
    .bind(&record.project_path)
    .bind(&record.summary)
    .bind(&record.ai_title)
    .bind(&record.custom_title)
    .bind(&record.created)
    .bind(&record.modified)
    .bind(record.message_count)
    .execute(pool)
    .await?;

    delete_search_entry(pool, &record.session_id).await?;

    let title = build_search_title(record);

    sqlx::query("INSERT INTO search_map (session_id, folder) VALUES (?, ?)")
        .bind(&record.session_id)
        .bind(&record.folder)
        .execute(pool)
        .await?;

    let rowid: (i64,) = sqlx::query_as("SELECT rowid FROM search_map WHERE session_id = ?")
        .bind(&record.session_id)
        .fetch_one(pool)
        .await?;

    sqlx::query("INSERT INTO search_fts(rowid, title, body) VALUES (?, ?, ?)")
        .bind(rowid.0)
        .bind(&title)
        .bind(&record.text_content)
        .execute(pool)
        .await?;

    Ok(())
}

async fn delete_session(pool: &SqlitePool, session_id: &str) -> Result<()> {
    delete_search_entry(pool, session_id).await?;
    sqlx::query("DELETE FROM session_cache WHERE session_id = ?")
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn delete_search_entry(pool: &SqlitePool, session_id: &str) -> Result<()> {
    sqlx::query(
        "DELETE FROM search_fts WHERE rowid IN (SELECT rowid FROM search_map WHERE session_id = ?)",
    )
    .bind(session_id)
    .execute(pool)
    .await?;

    sqlx::query("DELETE FROM search_map WHERE session_id = ?")
        .bind(session_id)
        .execute(pool)
        .await?;

    Ok(())
}

fn build_search_title(record: &SessionRecord) -> String {
    let mut title = String::new();
    if let Some(ref ct) = record.custom_title {
        title.push_str(ct);
        title.push(' ');
    }
    if let Some(ref at) = record.ai_title {
        title.push_str(at);
        title.push(' ');
    }
    title.push_str(&record.summary);
    title
}

fn max_mtime_in_folder(folder: &Path) -> f64 {
    let mut max = 0.0f64;
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if let Ok(mtime) = meta.modified() {
                    let ms = mtime
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs_f64()
                        * 1000.0;
                    if ms > max {
                        max = ms;
                    }
                }
            }
        }
    }
    max
}

pub async fn drop_index(pool: &SqlitePool) -> Result<()> {
    sqlx::query("DELETE FROM session_cache")
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM search_map").execute(pool).await?;
    sqlx::query("DELETE FROM search_fts").execute(pool).await?;
    sqlx::query("DELETE FROM folder_meta").execute(pool).await?;
    Ok(())
}

pub struct IndexStats {
    pub total_sessions: u64,
    pub updated: u64,
    pub duration_ms: u64,
}
