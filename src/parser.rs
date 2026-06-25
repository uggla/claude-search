use std::fs;
use std::path::Path;

use crate::project_path::resolve_worktree_path;
use crate::types::SessionRecord;

const MAX_TEXT_CONTENT: usize = 8000;
const MAX_SUMMARY_LEN: usize = 120;
const MAX_SLICE_PER_MSG: usize = 500;

pub fn parse_session_file(
    file_path: &Path,
    folder: &str,
    fallback_project_path: &str,
) -> Option<SessionRecord> {
    let session_id = file_path.file_stem()?.to_str()?.to_string();
    let metadata = fs::metadata(file_path).ok()?;
    let content = fs::read_to_string(file_path).ok()?;

    let mut summary = String::new();
    let mut message_count: i64 = 0;
    let mut text_content = String::new();
    let mut custom_title: Option<String> = None;
    let mut ai_title: Option<String> = None;
    let mut project_path: Option<String> = None;

    for line in content.lines() {
        if line.is_empty() {
            continue;
        }
        let entry: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let entry_type = entry.get("type").and_then(|v| v.as_str()).unwrap_or("");

        if entry_type == "custom-title" {
            if let Some(t) = entry.get("customTitle").and_then(|v| v.as_str()) {
                custom_title = Some(t.to_string());
            }
        }

        if entry_type == "ai-title" {
            if let Some(t) = entry.get("aiTitle").and_then(|v| v.as_str()) {
                ai_title = Some(t.to_string());
            }
        }

        let is_user = entry_type == "user"
            || (entry_type == "message"
                && entry.get("role").and_then(|v| v.as_str()) == Some("user"));
        let is_assistant = entry_type == "assistant"
            || (entry_type == "message"
                && entry.get("role").and_then(|v| v.as_str()) == Some("assistant"));

        if is_user || is_assistant {
            message_count += 1;
        }

        if project_path.is_none() {
            if let Some(cwd) = entry.get("cwd").and_then(|v| v.as_str()) {
                project_path = Some(resolve_worktree_path(cwd));
            }
        }

        let text = extract_message_text(&entry);

        if summary.is_empty() && is_user {
            if let Some(ref t) = text {
                if !t.contains("<bash-input>")
                    && !t.contains("<bash-stdout>")
                    && !t.contains("<local-command-caveat>")
                {
                    if let Some(task_name) = extract_scheduled_task_name(t) {
                        summary = format!("Scheduled: {task_name}");
                    } else {
                        let end = t
                            .char_indices()
                            .nth(MAX_SUMMARY_LEN)
                            .map(|(i, _)| i)
                            .unwrap_or(t.len());
                        summary = t[..end].to_string();
                    }
                }
            }
        }

        if let Some(ref t) = text {
            if text_content.len() < MAX_TEXT_CONTENT {
                let end = t
                    .char_indices()
                    .nth(MAX_SLICE_PER_MSG)
                    .map(|(i, _)| i)
                    .unwrap_or(t.len());
                text_content.push_str(&t[..end]);
                text_content.push('\n');
            }
        }
    }

    if summary.is_empty() || message_count < 1 {
        return None;
    }

    let created = metadata
        .created()
        .ok()
        .map(|t| {
            chrono::DateTime::<chrono::Utc>::from(t)
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string()
        })
        .unwrap_or_default();

    let modified = metadata
        .modified()
        .ok()
        .map(|t| {
            chrono::DateTime::<chrono::Utc>::from(t)
                .format("%Y-%m-%dT%H:%M:%S%.3fZ")
                .to_string()
        })
        .unwrap_or_default();

    Some(SessionRecord {
        session_id,
        folder: folder.to_string(),
        project_path: project_path.unwrap_or_else(|| fallback_project_path.to_string()),
        summary,
        ai_title,
        custom_title,
        created,
        modified,
        message_count,
        text_content,
    })
}

fn extract_message_text(entry: &serde_json::Value) -> Option<String> {
    let msg = entry.get("message")?;
    if let Some(s) = msg.as_str() {
        return Some(s.to_string());
    }
    let content = msg.get("content")?;
    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    if let Some(arr) = content.as_array() {
        if let Some(first) = arr.first() {
            if let Some(t) = first.get("text").and_then(|v| v.as_str()) {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn extract_scheduled_task_name(text: &str) -> Option<String> {
    let marker = "<scheduled-task name=\"";
    let start = text.find(marker)? + marker.len();
    let end = text[start..].find('"')? + start;
    Some(text[start..end].to_string())
}
