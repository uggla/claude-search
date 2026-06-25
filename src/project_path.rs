use std::fs;
use std::path::Path;

#[allow(dead_code)]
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
    format!("{}-{}", &sanitized[..200], radix_fmt(h.unsigned_abs()))
}

#[allow(dead_code)]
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
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(line)
            && let Some(cwd) = parsed.get("cwd").and_then(|v| v.as_str())
        {
            return Some(cwd.to_string());
        }
    }
    None
}

pub fn derive_project_path(folder_path: &Path) -> Option<String> {
    let entries = fs::read_dir(folder_path).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path.extension().is_some_and(|e| e == "jsonl")
            && let Some(cwd) = extract_cwd_from_jsonl(&path)
        {
            return Some(resolve_worktree_path(&cwd));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn encode_simple_path() {
        assert_eq!(
            encode_project_path("/home/user/project"),
            "-home-user-project"
        );
    }

    #[test]
    fn encode_preserves_alphanumeric() {
        assert_eq!(encode_project_path("/a1/B2/c3"), "-a1-B2-c3");
    }

    #[test]
    fn encode_replaces_special_chars() {
        assert_eq!(
            encode_project_path("/home/user/my project (copy)"),
            "-home-user-my-project--copy-"
        );
    }

    #[test]
    fn encode_long_path_truncates_with_hash() {
        let long_path = "/".to_string() + &"a".repeat(250);
        let encoded = encode_project_path(&long_path);
        assert!(encoded.len() < 250);
        assert!(encoded.starts_with('-'));
        assert!(encoded.contains('-'));
    }

    #[test]
    fn radix_fmt_zero() {
        assert_eq!(radix_fmt(0), "0");
    }

    #[test]
    fn radix_fmt_small() {
        assert_eq!(radix_fmt(35), "z");
        assert_eq!(radix_fmt(36), "10");
    }

    #[test]
    fn resolve_worktree_no_match() {
        assert_eq!(
            resolve_worktree_path("/home/user/project"),
            "/home/user/project"
        );
    }

    #[test]
    fn resolve_worktree_strips_trailing_slash() {
        assert_eq!(
            resolve_worktree_path("/home/user/project/"),
            "/home/user/project/"
        );
    }

    #[test]
    fn shorten_home() {
        let home = dirs::home_dir().unwrap();
        let path = format!("{}/workspace/project", home.display());
        assert_eq!(shorten_home_path(&path), "~/workspace/project");
    }

    #[test]
    fn shorten_non_home_path() {
        assert_eq!(shorten_home_path("/opt/something"), "/opt/something");
    }

    #[test]
    fn extract_cwd_from_jsonl_finds_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.jsonl");
        let mut f = fs::File::create(&file).unwrap();
        writeln!(f, r#"{{"type":"mode","mode":"normal"}}"#).unwrap();
        writeln!(
            f,
            r#"{{"type":"user","cwd":"/home/user/proj","message":{{"role":"user","content":"hi"}}}}"#
        )
        .unwrap();
        assert_eq!(
            extract_cwd_from_jsonl(&file),
            Some("/home/user/proj".to_string())
        );
    }

    #[test]
    fn extract_cwd_from_jsonl_no_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.jsonl");
        let mut f = fs::File::create(&file).unwrap();
        writeln!(f, r#"{{"type":"mode","mode":"normal"}}"#).unwrap();
        assert_eq!(extract_cwd_from_jsonl(&file), None);
    }

    #[test]
    fn derive_project_path_from_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("abc-123.jsonl");
        let mut f = fs::File::create(&file).unwrap();
        writeln!(
            f,
            r#"{{"type":"user","cwd":"/tmp/myproject","message":{{"role":"user","content":"hello"}}}}"#
        )
        .unwrap();
        assert_eq!(
            derive_project_path(dir.path()),
            Some("/tmp/myproject".to_string())
        );
    }
}
