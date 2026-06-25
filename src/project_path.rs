use std::fs;
use std::path::Path;

pub fn encode_project_path(project_path: &str) -> String {
    let sanitized: String = project_path
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();

    if sanitized.len() <= 200 {
        return sanitized;
    }

    let mut h: i32 = 0;
    for c in project_path.chars() {
        h = h.wrapping_shl(5).wrapping_sub(h).wrapping_add(c as i32);
    }
    let hash_str = format!("{}", radix_fmt(h.unsigned_abs()));
    format!("{}-{}", &sanitized[..200], hash_str)
}

fn radix_fmt(mut n: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = Vec::new();
    while n > 0 {
        buf.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    buf.reverse();
    String::from_utf8(buf).unwrap()
}

pub fn resolve_worktree_path(cwd: &str) -> String {
    let cwd_trimmed = cwd.trim_end_matches('/');
    let patterns = [
        "/.claude/worktrees/",
        "/.claude-worktrees/",
        "/.worktrees/",
    ];
    for pattern in &patterns {
        if let Some(idx) = cwd_trimmed.find(pattern) {
            let suffix = &cwd_trimmed[idx + pattern.len()..];
            if !suffix.contains('/') {
                let parent = &cwd_trimmed[..idx];
                if Path::new(parent).exists() {
                    return parent.to_string();
                }
            }
        }
    }
    cwd.to_string()
}

pub fn extract_cwd_from_jsonl(file_path: &Path) -> Option<String> {
    let content = fs::read_to_string(file_path).ok()?;
    for line in content.lines() {
        if line.is_empty() {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(cwd) = parsed.get("cwd").and_then(|v| v.as_str()) {
                return Some(cwd.to_string());
            }
        }
    }
    None
}

pub fn derive_project_path(folder_path: &Path) -> Option<String> {
    let entries = fs::read_dir(folder_path).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "jsonl") {
            if let Some(cwd) = extract_cwd_from_jsonl(&path) {
                return Some(resolve_worktree_path(&cwd));
            }
        }
    }
    None
}

pub fn shorten_home_path(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy();
        if path.starts_with(home_str.as_ref()) {
            return format!("~{}", &path[home_str.len()..]);
        }
    }
    path.to_string()
}
