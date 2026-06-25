use colored::Colorize;

use crate::project_path::shorten_home_path;
use crate::types::SearchResult;

pub fn print_results(results: &[SearchResult], query: &str) {
    if results.is_empty() {
        println!("{}", format!("No results for \"{query}\"").dimmed());
        return;
    }

    println!(
        "{}",
        format!(" {} result{}", results.len(), if results.len() == 1 { "" } else { "s" }).dimmed()
    );
    println!();

    for (i, r) in results.iter().enumerate() {
        let idx = format!(" [{}]", i + 1).bold();
        let title = r.title.bold();
        println!("{idx} {title}");

        let date = r.modified.split('T').next().unwrap_or(&r.modified);
        let project = shorten_home_path(&r.project_path);
        let meta = format!(
            "     {} · {} · {} msgs",
            project.dimmed(),
            date.dimmed(),
            r.message_count.to_string().dimmed()
        );
        println!("{meta}");

        if !r.snippet.is_empty() {
            let clean = r.snippet.replace('\n', " ");
            for line in split_snippet(&clean, 80) {
                println!("     {}", render_snippet(&line));
            }
        }

        println!("     {}", format!("> {}", r.resume_command).cyan());
        println!();
    }
}

pub fn print_results_json(results: &[SearchResult]) {
    let json = serde_json::to_string_pretty(results).unwrap_or_else(|_| "[]".to_string());
    println!("{json}");
}

fn split_snippet(snippet: &str, max_width: usize) -> Vec<String> {
    let plain: String = snippet.replace("<mark>", "").replace("</mark>", "");
    if plain.len() <= max_width {
        return vec![snippet.to_string()];
    }

    let mid = plain.len() / 2;
    let break_pos = plain[..mid]
        .rfind(' ')
        .unwrap_or(mid);

    let mut char_count = 0;
    let mut split_byte = 0;
    let mut in_tag = false;
    for (i, c) in snippet.char_indices() {
        if snippet[i..].starts_with("<mark>") {
            in_tag = true;
        }
        if snippet[i..].starts_with("</mark>") {
            in_tag = true;
        }
        if !in_tag {
            if char_count == break_pos {
                split_byte = i;
                break;
            }
            char_count += 1;
        }
        if c == '>' && in_tag {
            in_tag = false;
        }
    }

    if split_byte == 0 {
        return vec![snippet.to_string()];
    }

    let first = snippet[..split_byte].trim_end().to_string();
    let second = snippet[split_byte..].trim_start().to_string();

    if second.is_empty() {
        vec![first]
    } else {
        vec![first, second]
    }
}

fn render_snippet(snippet: &str) -> String {
    let mut out = String::new();
    let mut in_mark = false;
    let mut rest = snippet;

    while !rest.is_empty() {
        if !in_mark {
            if let Some(pos) = rest.find("<mark>") {
                out.push_str(&rest[..pos].dimmed().to_string());
                rest = &rest[pos + 6..];
                in_mark = true;
            } else {
                out.push_str(&rest.dimmed().to_string());
                break;
            }
        } else if let Some(pos) = rest.find("</mark>") {
            out.push_str(&rest[..pos].yellow().bold().to_string());
            rest = &rest[pos + 7..];
            in_mark = false;
        } else {
            out.push_str(&rest.yellow().bold().to_string());
            break;
        }
    }

    out
}
