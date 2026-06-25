use anyhow::Result;
use sqlx::sqlite::SqlitePool;
use sqlx::Row;

use crate::types::SearchResult;

pub async fn search(
    pool: &SqlitePool,
    query: &str,
    limit: i64,
    title_only: bool,
    project_filter: Option<&str>,
) -> Result<Vec<SearchResult>> {
    let escaped = format!("\"{}\"", query.replace('"', "\"\""));
    let match_expr = if title_only {
        format!("title:{escaped}")
    } else {
        escaped
    };

    let base_query = if project_filter.is_some() {
        "SELECT search_map.session_id,
                snippet(search_fts, 1, '<mark>', '</mark>', '...', 80) as snippet,
                search_map.folder
         FROM search_fts
         JOIN search_map ON search_fts.rowid = search_map.rowid
         JOIN session_cache ON session_cache.session_id = search_map.session_id
         WHERE search_fts MATCH ?
           AND session_cache.project_path LIKE ?
         ORDER BY session_cache.modified ASC
         LIMIT ?"
    } else {
        "SELECT search_map.session_id,
                snippet(search_fts, 1, '<mark>', '</mark>', '...', 80) as snippet,
                search_map.folder
         FROM search_fts
         JOIN search_map ON search_fts.rowid = search_map.rowid
         JOIN session_cache ON session_cache.session_id = search_map.session_id
         WHERE search_fts MATCH ?
         ORDER BY session_cache.modified ASC
         LIMIT ?"
    };

    let rows = if let Some(project) = project_filter {
        let like_pattern = format!("%{project}%");
        sqlx::query(base_query)
            .bind(&match_expr)
            .bind(&like_pattern)
            .bind(limit)
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query(base_query)
            .bind(&match_expr)
            .bind(limit)
            .fetch_all(pool)
            .await?
    };

    let mut results = Vec::new();
    for row in rows {
        let session_id: String = row.get("session_id");
        let snippet: String = row.get("snippet");

        let session = sqlx::query(
            "SELECT project_path, summary, ai_title, custom_title, modified, message_count
             FROM session_cache WHERE session_id = ?",
        )
        .bind(&session_id)
        .fetch_optional(pool)
        .await?;

        if let Some(s) = session {
            let project_path: String = s.get("project_path");
            let summary: String = s.get("summary");
            let ai_title: Option<String> = s.get("ai_title");
            let custom_title: Option<String> = s.get("custom_title");
            let modified: String = s.get("modified");
            let message_count: i64 = s.get("message_count");

            let title = custom_title
                .or(ai_title)
                .unwrap_or_else(|| summary.clone());

            let resume_command = format!(
                "cd {} && claude --resume {session_id}",
                crate::project_path::shorten_home_path(&project_path)
            );

            results.push(SearchResult {
                session_id: session_id.clone(),
                project_path,
                title,
                snippet,
                modified,
                message_count,
                resume_command,
            });
        }
    }

    Ok(results)
}
