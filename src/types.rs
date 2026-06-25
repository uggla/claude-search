use serde::Serialize;

pub struct SessionRecord {
    pub session_id: String,
    pub folder: String,
    pub project_path: String,
    pub summary: String,
    pub ai_title: Option<String>,
    pub custom_title: Option<String>,
    pub created: String,
    pub modified: String,
    pub message_count: i64,
    pub text_content: String,
}

#[derive(Serialize)]
pub struct SearchResult {
    pub session_id: String,
    pub project_path: String,
    pub title: String,
    pub snippet: String,
    pub modified: String,
    pub message_count: i64,
    pub resume_command: String,
}
