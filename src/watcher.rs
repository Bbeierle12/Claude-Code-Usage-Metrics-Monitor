use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::parser::{self, ParseContext};
use crate::types::MessageRecord;

#[derive(Default)]
struct TrackedFileState {
    offset: u64,
    context: ParseContext,
}

/// Tracks byte offsets and parser context for incremental reads.
pub struct FileTracker {
    files: HashMap<PathBuf, TrackedFileState>,
}

impl FileTracker {
    pub fn new() -> Self {
        Self {
            files: HashMap::new(),
        }
    }

    /// Read new complete lines from a file starting at the last known offset.
    /// Incomplete trailing JSON fragments are left unread until the terminating newline arrives.
    pub fn read_new_lines(&mut self, path: &Path) -> Vec<MessageRecord> {
        let mut records = Vec::new();

        let file = match File::open(path) {
            Ok(f) => f,
            Err(_) => return records,
        };

        let metadata = match file.metadata() {
            Ok(m) => m,
            Err(_) => return records,
        };

        let file_len = metadata.len();
        let state = self
            .files
            .entry(path.to_path_buf())
            .or_insert_with(|| TrackedFileState {
                offset: 0,
                context: ParseContext::for_path(path),
            });

        if state.offset > file_len {
            state.offset = 0;
            state.context = ParseContext::for_path(path);
        }

        let mut reader = BufReader::new(file);
        if reader.seek(SeekFrom::Start(state.offset)).is_err() {
            return records;
        }

        let mut current_pos = state.offset;
        let mut buf = Vec::new();

        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let has_newline = buf.last().copied() == Some(b'\n');
                    if !has_newline {
                        break;
                    }

                    current_pos += n as u64;
                    if let Ok(line) = std::str::from_utf8(&buf) {
                        if let Some(rec) = parser::parse_line_with_context(line, &mut state.context)
                        {
                            records.push(rec);
                        }
                    }
                }
                Err(_) => break,
            }
        }

        state.offset = current_pos;
        records
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn mark_fully_read(&mut self, path: &Path) {
        if let Ok(meta) = std::fs::metadata(path) {
            self.files.insert(
                path.to_path_buf(),
                TrackedFileState {
                    offset: meta.len(),
                    context: ParseContext::for_path(path),
                },
            );
        }
    }
}

pub fn initial_scan(
    sessions_dir: &Path,
    tracker: &mut FileTracker,
) -> Vec<(PathBuf, Vec<MessageRecord>)> {
    let mut results = Vec::new();
    scan_dir_recursive(sessions_dir, tracker, &mut results);
    results
}

fn scan_dir_recursive(
    dir: &Path,
    tracker: &mut FileTracker,
    results: &mut Vec<(PathBuf, Vec<MessageRecord>)>,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir_recursive(&path, tracker, results);
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            let records = tracker.read_new_lines(&path);
            if !records.is_empty() {
                results.push((path, records));
            }
        }
    }
}

pub fn start_watcher(
    sessions_dir: PathBuf,
    tracker: FileTracker,
    tx: mpsc::Sender<Vec<MessageRecord>>,
) -> notify::Result<RecommendedWatcher> {
    let tracker = std::sync::Mutex::new(tracker);

    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        let event = match res {
            Ok(e) => e,
            Err(_) => return,
        };

        match event.kind {
            EventKind::Create(_) | EventKind::Modify(_) => {}
            _ => return,
        }

        let mut tracker = match tracker.lock() {
            Ok(t) => t,
            Err(_) => return,
        };

        for path in &event.paths {
            if path.extension().is_some_and(|e| e == "jsonl") {
                let records = tracker.read_new_lines(path);
                if !records.is_empty() {
                    let _ = tx.send(records);
                }
            }
        }
    })?;

    watcher.watch(&sessions_dir, RecursiveMode::Recursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn temp_jsonl(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("codex_usage_monitor_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn session_meta_line(session_id: &str) -> String {
        format!(
            r#"{{"timestamp":"2026-03-06T20:00:00Z","type":"session_meta","payload":{{"id":"{}","cwd":"/tmp/proj"}}}}"#,
            session_id
        )
    }

    fn turn_context_line(model: &str) -> String {
        format!(
            r#"{{"timestamp":"2026-03-06T20:00:01Z","type":"turn_context","payload":{{"cwd":"/tmp/proj","model":"{}"}}}}"#,
            model
        )
    }

    fn token_line(input: u64, cached: u64, output: u64, reasoning: u64) -> String {
        format!(
            r#"{{"timestamp":"2026-03-06T20:00:02Z","type":"event_msg","payload":{{"type":"token_count","info":{{"last_token_usage":{{"input_tokens":{},"cached_input_tokens":{},"output_tokens":{},"reasoning_output_tokens":{},"total_tokens":{}}}}}}}}}"#,
            input,
            cached,
            output,
            reasoning,
            input + output + reasoning
        )
    }

    #[test]
    fn reads_complete_codex_lines() {
        let path = temp_jsonl("complete-019cc4ba-52cf-7482-b16e-696cdb66193d.jsonl");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "{}", session_meta_line("019cc4ba-52cf-7482-b16e-696cdb66193d")).unwrap();
        writeln!(f, "{}", turn_context_line("gpt-5.4")).unwrap();
        writeln!(f, "{}", token_line(100, 20, 50, 10)).unwrap();

        let mut tracker = FileTracker::new();
        let recs = tracker.read_new_lines(&path);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].input_tokens, 100);
        assert_eq!(recs[0].cache_read_tokens, 20);
        assert_eq!(recs[0].reasoning_output_tokens, 10);

        fs::remove_file(&path).ok();
    }

    #[test]
    fn does_not_advance_past_partial_line() {
        let path = temp_jsonl("partial-019cc4ba-52cf-7482-b16e-696cdb66193d.jsonl");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "{}", session_meta_line("019cc4ba-52cf-7482-b16e-696cdb66193d")).unwrap();
        writeln!(f, "{}", turn_context_line("gpt-5.4")).unwrap();
        write!(f, "{}", token_line(100, 20, 50, 10)).unwrap();
        drop(f);

        let mut tracker = FileTracker::new();
        let recs = tracker.read_new_lines(&path);
        assert!(recs.is_empty());

        let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
        writeln!(f).unwrap();
        drop(f);

        let recs = tracker.read_new_lines(&path);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].output_tokens, 50);

        fs::remove_file(&path).ok();
    }

    #[test]
    fn resets_context_after_truncate() {
        let path = temp_jsonl("truncate-019cc4ba-52cf-7482-b16e-696cdb66193d.jsonl");
        let mut f = fs::File::create(&path).unwrap();
        writeln!(f, "{}", session_meta_line("019cc4ba-52cf-7482-b16e-696cdb66193d")).unwrap();
        writeln!(f, "{}", turn_context_line("gpt-5.4")).unwrap();
        writeln!(f, "{}", token_line(100, 20, 50, 10)).unwrap();
        drop(f);

        let mut tracker = FileTracker::new();
        assert_eq!(tracker.read_new_lines(&path).len(), 1);

        fs::write(
            &path,
            format!(
                "{}\n{}\n{}\n",
                session_meta_line("019cc4ba-52cf-7482-b16e-696cdb66193d"),
                turn_context_line("gpt-5"),
                token_line(7, 1, 2, 3)
            ),
        )
        .unwrap();

        let recs = tracker.read_new_lines(&path);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].model, "gpt-5");
        assert_eq!(recs[0].reasoning_output_tokens, 3);

        fs::remove_file(&path).ok();
    }
}
