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

        if entry_type == "custom-title"
            && let Some(t) = entry.get("customTitle").and_then(|v| v.as_str())
        {
            custom_title = Some(t.to_string());
        }

        if entry_type == "ai-title"
            && let Some(t) = entry.get("aiTitle").and_then(|v| v.as_str())
        {
            ai_title = Some(t.to_string());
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

        if project_path.is_none()
            && let Some(cwd) = entry.get("cwd").and_then(|v| v.as_str())
        {
            project_path = Some(resolve_worktree_path(cwd));
        }

        let text = extract_message_text(&entry);

        if summary.is_empty()
            && is_user
            && let Some(ref t) = text
            && !t.contains("<bash-input>")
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

        if let Some(ref t) = text
            && text_content.len() < MAX_TEXT_CONTENT
        {
            let end = t
                .char_indices()
                .nth(MAX_SLICE_PER_MSG)
                .map(|(i, _)| i)
                .unwrap_or(t.len());
            text_content.push_str(&t[..end]);
            text_content.push('\n');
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
    if let Some(arr) = content.as_array()
        && let Some(first) = arr.first()
        && let Some(t) = first.get("text").and_then(|v| v.as_str())
    {
        return Some(t.to_string());
    }
    None
}

fn extract_scheduled_task_name(text: &str) -> Option<String> {
    let marker = "<scheduled-task name=\"";
    let start = text.find(marker)? + marker.len();
    let end = text[start..].find('"')? + start;
    Some(text[start..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_jsonl(dir: &Path, name: &str, lines: &[&str]) -> std::path::PathBuf {
        let file = dir.join(format!("{name}.jsonl"));
        let mut f = fs::File::create(&file).unwrap();
        for line in lines {
            writeln!(f, "{line}").unwrap();
        }
        file
    }

    #[test]
    fn parse_basic_session() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "abc-123",
            &[
                r#"{"type":"user","message":{"role":"user","content":"hello world"},"cwd":"/tmp/proj"}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"hi there"}}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.session_id, "abc-123");
        assert_eq!(record.summary, "hello world");
        assert_eq!(record.message_count, 2);
        assert_eq!(record.project_path, "/tmp/proj");
        assert!(record.text_content.contains("hello world"));
        assert!(record.text_content.contains("hi there"));
    }

    #[test]
    fn parse_extracts_titles() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "sess-1",
            &[
                r#"{"type":"user","message":{"role":"user","content":"test"}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"ok"}}"#,
                r#"{"type":"ai-title","aiTitle":"My AI Title"}"#,
                r#"{"type":"custom-title","customTitle":"My Custom Title"}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.ai_title.as_deref(), Some("My AI Title"));
        assert_eq!(record.custom_title.as_deref(), Some("My Custom Title"));
    }

    #[test]
    fn parse_skips_meta_messages_for_summary() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "sess-2",
            &[
                r#"{"type":"user","message":{"role":"user","content":"<bash-input>ls</bash-input>"}}"#,
                r#"{"type":"user","message":{"role":"user","content":"real question here"}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"answer"}}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.summary, "real question here");
    }

    #[test]
    fn parse_returns_none_for_empty_session() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "empty",
            &[r#"{"type":"mode","mode":"normal"}"#],
        );
        assert!(parse_session_file(&file, "folder", "/fallback").is_none());
    }

    #[test]
    fn parse_returns_none_for_no_messages() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "no-msg",
            &[
                r#"{"type":"mode","mode":"normal"}"#,
                r#"{"type":"ai-title","aiTitle":"Some Title"}"#,
            ],
        );
        assert!(parse_session_file(&file, "folder", "/fallback").is_none());
    }

    #[test]
    fn parse_truncates_summary_at_120_chars() {
        let dir = tempfile::tempdir().unwrap();
        let long_msg = "a".repeat(200);
        let line = format!(
            r#"{{"type":"user","message":{{"role":"user","content":"{long_msg}"}}}}"#
        );
        let file = write_jsonl(dir.path(), "long", &[&line]);
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.summary.len(), 120);
    }

    #[test]
    fn parse_uses_fallback_project_path() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "no-cwd",
            &[
                r#"{"type":"user","message":{"role":"user","content":"hi"}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"ok"}}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/my/fallback").unwrap();
        assert_eq!(record.project_path, "/my/fallback");
    }

    #[test]
    fn parse_handles_content_array_format() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "arr-fmt",
            &[
                r#"{"type":"user","message":{"role":"user","content":[{"text":"array content"}]}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"ok"}}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.summary, "array content");
    }

    #[test]
    fn parse_scheduled_task() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_jsonl(
            dir.path(),
            "sched",
            &[
                r#"{"type":"user","message":{"role":"user","content":"<scheduled-task name=\"my-task\">do stuff</scheduled-task>"}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":"done"}}"#,
            ],
        );
        let record = parse_session_file(&file, "folder", "/fallback").unwrap();
        assert_eq!(record.summary, "Scheduled: my-task");
    }

    #[test]
    fn extract_message_text_string_content() {
        let entry: serde_json::Value =
            serde_json::from_str(r#"{"message":{"content":"hello"}}"#).unwrap();
        assert_eq!(extract_message_text(&entry), Some("hello".to_string()));
    }

    #[test]
    fn extract_message_text_array_content() {
        let entry: serde_json::Value =
            serde_json::from_str(r#"{"message":{"content":[{"text":"from array"}]}}"#).unwrap();
        assert_eq!(
            extract_message_text(&entry),
            Some("from array".to_string())
        );
    }

    #[test]
    fn extract_message_text_raw_string() {
        let entry: serde_json::Value =
            serde_json::from_str(r#"{"message":"raw string"}"#).unwrap();
        assert_eq!(
            extract_message_text(&entry),
            Some("raw string".to_string())
        );
    }

    #[test]
    fn extract_message_text_no_message() {
        let entry: serde_json::Value = serde_json::from_str(r#"{"type":"mode"}"#).unwrap();
        assert_eq!(extract_message_text(&entry), None);
    }

    #[test]
    fn extract_scheduled_task_name_found() {
        assert_eq!(
            extract_scheduled_task_name(r#"<scheduled-task name="check-ci">run</scheduled-task>"#),
            Some("check-ci".to_string())
        );
    }

    #[test]
    fn extract_scheduled_task_name_not_found() {
        assert_eq!(extract_scheduled_task_name("just some text"), None);
    }
}
