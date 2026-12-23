//! Has Claude started replying yet? Read from the session logs Claude Code keeps in
//! ~/.claude/projects. Read-only, and anything unexpected counts as "not yet".

use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Never read more than this from one log.
const MAX_READ: u64 = 8 * 1024 * 1024;
/// The session just whipped is among the most recently written logs.
const RECENT: usize = 8;

/// The length of every log just before a message is sent, so only newer lines count.
#[derive(Default)]
pub struct Mark(HashMap<PathBuf, u64>);

pub fn default_dir() -> Option<PathBuf> {
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
        Some(PathBuf::from(home).join(".claude"))
    })?;
    Some(claude.join("projects"))
}

/// Every `<project>/<session>.jsonl` with its length, newest first. Only the newest few
/// are opened to ask their true length (Windows' directory listing can lag behind a busy
/// file); opening all of them would delay the whip on a PC with hundreds of sessions.
fn logs(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut found: Vec<(SystemTime, PathBuf, u64)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|project| fs::read_dir(project.path()).into_iter().flatten().flatten())
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|entry| {
            let listed = entry.metadata().ok()?;
            Some((listed.modified().ok()?, entry.path(), listed.len()))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found
        .into_iter()
        .enumerate()
        .map(|(i, (_, path, listed))| {
            let length = match i < RECENT {
                true => fs::metadata(&path).map_or(listed, |m| m.len()),
                false => listed,
            };
            (path, length)
        })
        .collect()
}

pub fn mark(dir: &Path) -> Mark {
    Mark(logs(dir).into_iter().collect())
}

/// True once the session that received `phrase` shows a reply to its newest message.
pub fn replied(dir: &Path, mark: &Mark, phrase: &str) -> bool {
    logs(dir).into_iter().take(RECENT).any(|(path, length)| {
        let from = mark.0.get(&path).copied().unwrap_or(0);
        length > from && read_from(&path, from).is_some_and(|new| scan(&new, phrase) == Some(true))
    })
}

fn read_from(path: &Path, from: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_READ).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// None if `phrase` was not sent in these lines; otherwise whether the newest message
/// has had a reply. Thinking alone does not count: the app can still take it back.
fn scan(lines: &str, phrase: &str) -> Option<bool> {
    let (mut ours, mut replied) = (false, false);
    for line in lines.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if entry["isSidechain"] == true || entry["isMeta"] == true {
            continue;
        }
        let content = &entry["message"]["content"];
        match entry["type"].as_str() {
            Some("user") => {
                if let Some(text) = prompt_text(content) {
                    ours |= text.trim_end().ends_with(phrase);
                    replied = false;
                }
            }
            Some("assistant") => {
                replied |= content.as_array().is_some_and(|blocks| {
                    blocks.iter().any(|b| b["type"] == "text" || b["type"] == "tool_use")
                });
            }
            _ => {}
        }
    }
    ours.then_some(replied)
}

/// What the person sent, or None for tool results and "interrupted" notes.
fn prompt_text(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) if !blocks.iter().any(|b| b["type"] == "tool_result") => {
            blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(" ")
        }
        _ => return None,
    };
    (!text.starts_with("[Request interrupted")).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PROMPT: &str = r#"{"type":"user","message":{"content":"FASTER"}}"#;
    const THINKING: &str = r#"{"type":"assistant","message":{"content":[{"type":"thinking"}]}}"#;
    const TEXT: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"ok"}]}}"#;
    const TOOL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use"}]}}"#;
    const RESULT: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#;
    const STOPPED: &str =
        r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
    const NEXT: &str = r#"{"type":"user","message":{"content":"and another thing"}}"#;

    fn check(lines: &[&str]) -> Option<bool> {
        scan(&lines.join("\n"), "FASTER")
    }

    #[test]
    fn only_visible_output_counts_as_a_reply() {
        assert_eq!(check(&[PROMPT]), Some(false));
        assert_eq!(check(&[PROMPT, THINKING]), Some(false));
        assert_eq!(check(&[PROMPT, THINKING, TEXT]), Some(true));
        assert_eq!(check(&[PROMPT, TOOL, RESULT, STOPPED]), Some(true));
        assert_eq!(check(&[PROMPT, TEXT, NEXT]), Some(false), "a newer message is waiting");
        assert_eq!(check(&[NEXT, TEXT]), None);
        assert_eq!(check(&["half a li", PROMPT]), Some(false));
    }

    #[test]
    fn an_older_identical_phrase_is_not_mistaken_for_this_one() {
        let dir = std::env::temp_dir().join(format!("openwhip-logs-{}", std::process::id()));
        fs::create_dir_all(dir.join("project")).unwrap();
        let log = dir.join("project").join("session.jsonl");
        fs::write(&log, format!("{PROMPT}\n{TEXT}\n")).unwrap();

        let before = mark(&dir);
        assert!(!replied(&dir, &before, "FASTER"), "nothing new yet");
        let mut file = fs::OpenOptions::new().append(true).open(&log).unwrap();
        writeln!(file, "{PROMPT}").unwrap();
        assert!(!replied(&dir, &before, "FASTER"));
        writeln!(file, "{TEXT}").unwrap();
        assert!(replied(&dir, &before, "FASTER"));
        let _ = fs::remove_dir_all(dir);
    }
}
