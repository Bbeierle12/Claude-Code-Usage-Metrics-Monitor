use crate::types::{EnrichmentSnapshot, MessageRecord, MessageType, ToolOutputDetails};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
struct ToolCallContext {
    tool_name: String,
    command: Option<String>,
    cwd: String,
}

#[derive(Debug, Clone, Default)]
struct RepoSnapshot {
    branch: String,
    files_changed: u64,
    additions: u64,
    deletions: u64,
    staged_files: u64,
    unstaged_files: u64,
    untracked_files: u64,
    head_commit_short: Option<String>,
    upstream_name: Option<String>,
    upstream_ahead: Option<u64>,
    upstream_behind: Option<u64>,
}

#[derive(Debug, Clone)]
struct CachedRepoSnapshot {
    captured_at: Instant,
    snapshot: Option<RepoSnapshot>,
}

pub struct Enricher {
    call_contexts: HashMap<String, ToolCallContext>,
    repo_cache: HashMap<String, CachedRepoSnapshot>,
    repo_cache_ttl: Duration,
}

impl Default for Enricher {
    fn default() -> Self {
        Self::new()
    }
}

impl Enricher {
    pub fn new() -> Self {
        Self {
            call_contexts: HashMap::new(),
            repo_cache: HashMap::new(),
            repo_cache_ttl: Duration::from_secs(2),
        }
    }

    pub fn enrich_records(&mut self, records: &mut [MessageRecord]) -> Vec<EnrichmentSnapshot> {
        let mut snapshots = Vec::new();
        for rec in records {
            self.attach_repo_snapshot(rec);
            self.remember_tool_call(rec);
            self.attach_tool_result_context(rec);
            if let Some(snapshot) = snapshot_from_record(rec) {
                snapshots.push(snapshot);
            }
        }
        snapshots
    }

    fn remember_tool_call(&mut self, rec: &MessageRecord) {
        if rec.tool_use_ids.is_empty() || rec.tool_names.is_empty() {
            return;
        }

        let tool_name = rec.tool_names[0].clone();
        let command = rec
            .tool_input_details
            .as_ref()
            .and_then(|details| details.bash_commands.first().cloned());

        for call_id in &rec.tool_use_ids {
            self.call_contexts.insert(
                call_id.clone(),
                ToolCallContext {
                    tool_name: tool_name.clone(),
                    command: command.clone(),
                    cwd: rec.cwd.clone(),
                },
            );
        }
    }

    fn attach_repo_snapshot(&mut self, rec: &mut MessageRecord) {
        let snapshot = self.repo_snapshot_for(&rec.cwd);
        if let Some(snapshot) = snapshot {
            if rec.git_branch.is_empty() && !snapshot.branch.is_empty() {
                rec.git_branch = snapshot.branch.clone();
            }

            if should_attach_repo_snapshot(rec) {
                let details = rec.tool_output_details.get_or_insert_with(ToolOutputDetails::default);
                details.repo_files_changed = snapshot.files_changed;
                details.repo_additions = snapshot.additions;
                details.repo_deletions = snapshot.deletions;
                details.repo_staged_files = snapshot.staged_files;
                details.repo_unstaged_files = snapshot.unstaged_files;
                details.repo_untracked_files = snapshot.untracked_files;
                details.head_commit_short = snapshot.head_commit_short.clone();
                details.upstream_name = snapshot.upstream_name.clone();
                details.upstream_ahead = snapshot.upstream_ahead;
                details.upstream_behind = snapshot.upstream_behind;
            }
        }
    }

    fn attach_tool_result_context(&mut self, rec: &mut MessageRecord) {
        if rec.message_type != MessageType::ToolResult {
            return;
        }

        let contexts: Vec<ToolCallContext> = rec
            .tool_use_ids
            .iter()
            .filter_map(|id| self.call_contexts.get(id).cloned())
            .collect();
        if contexts.is_empty() {
            return;
        }

        let details = rec.tool_output_details.get_or_insert_with(ToolOutputDetails::default);
        if details.command.is_none() {
            details.command = contexts.iter().find_map(|ctx| ctx.command.clone());
        }

        let primary = &contexts[0];
        if should_sample_repo_for_tool(&primary.tool_name) {
            if let Some(snapshot) = self.repo_snapshot_for(&primary.cwd) {
                if rec.git_branch.is_empty() && !snapshot.branch.is_empty() {
                    rec.git_branch = snapshot.branch.clone();
                }
                details.repo_files_changed = snapshot.files_changed;
                details.repo_additions = snapshot.additions;
                details.repo_deletions = snapshot.deletions;
                details.repo_staged_files = snapshot.staged_files;
                details.repo_unstaged_files = snapshot.unstaged_files;
                details.repo_untracked_files = snapshot.untracked_files;
                details.head_commit_short = snapshot.head_commit_short.clone();
                details.upstream_name = snapshot.upstream_name.clone();
                details.upstream_ahead = snapshot.upstream_ahead;
                details.upstream_behind = snapshot.upstream_behind;
            }
        }

        if let Some(command) = details.command.clone() {
            if is_test_command(&command) {
                let output = details.bash_stdout.as_deref().unwrap_or_default();
                if let Some(summary) = parse_test_summary(&command, output, details.bash_return_code) {
                    details.test_total = summary.total;
                    details.test_passed = summary.passed;
                    details.test_failed = summary.failed;
                } else {
                    details.test_total = None;
                    details.test_passed = None;
                    details.test_failed = Some(details.bash_return_code.unwrap_or(0).ne(&0) as u64);
                }
            }
        }
    }

    fn repo_snapshot_for(&mut self, cwd: &str) -> Option<RepoSnapshot> {
        if cwd.is_empty() || !Path::new(cwd).exists() {
            return None;
        }

        if let Some(cached) = self.repo_cache.get(cwd) {
            if cached.captured_at.elapsed() < self.repo_cache_ttl {
                return cached.snapshot.clone();
            }
        }

        let snapshot = sample_repo_snapshot(cwd);
        self.repo_cache.insert(
            cwd.to_string(),
            CachedRepoSnapshot {
                captured_at: Instant::now(),
                snapshot: snapshot.clone(),
            },
        );
        snapshot
    }
}

fn should_attach_repo_snapshot(rec: &MessageRecord) -> bool {
    rec.message_type == MessageType::Assistant
        && rec
            .tool_names
            .iter()
            .any(|tool| should_sample_repo_for_tool(tool))
}

fn should_sample_repo_for_tool(tool_name: &str) -> bool {
    matches!(
        tool_name,
        "exec_command" | "write_stdin" | "apply_patch" | "Write" | "Edit" | "Bash"
    )
}

fn snapshot_from_record(rec: &MessageRecord) -> Option<EnrichmentSnapshot> {
    let details = rec.tool_output_details.as_ref()?;
    let has_repo = details.repo_files_changed > 0
        || details.repo_additions > 0
        || details.repo_deletions > 0
        || !rec.git_branch.is_empty();
    let has_test = details.test_total.is_some()
        || details.test_passed.is_some()
        || details.test_failed.is_some();
    let has_command = details.command.is_some();

    if !(has_repo || has_test || has_command) {
        return None;
    }

    Some(EnrichmentSnapshot {
        session_id: rec.session_id.clone(),
        timestamp: rec.timestamp,
        cwd: rec.cwd.clone(),
        source: "local_enricher".to_string(),
        branch: (!rec.git_branch.is_empty()).then_some(rec.git_branch.clone()),
        repo_files_changed: (details.repo_files_changed > 0).then_some(details.repo_files_changed),
        repo_additions: (details.repo_additions > 0).then_some(details.repo_additions),
        repo_deletions: (details.repo_deletions > 0).then_some(details.repo_deletions),
        repo_staged_files: (details.repo_staged_files > 0).then_some(details.repo_staged_files),
        repo_unstaged_files: (details.repo_unstaged_files > 0)
            .then_some(details.repo_unstaged_files),
        repo_untracked_files: (details.repo_untracked_files > 0)
            .then_some(details.repo_untracked_files),
        head_commit_short: details.head_commit_short.clone(),
        upstream_name: details.upstream_name.clone(),
        upstream_ahead: details.upstream_ahead,
        upstream_behind: details.upstream_behind,
        last_command: details.command.clone(),
        test_total: details.test_total,
        test_passed: details.test_passed,
        test_failed: details.test_failed,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TestSummary {
    total: Option<u64>,
    passed: Option<u64>,
    failed: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PorcelainStatusSummary {
    files_changed: u64,
    staged_files: u64,
    unstaged_files: u64,
    untracked_files: u64,
}

fn sample_repo_snapshot(cwd: &str) -> Option<RepoSnapshot> {
    let branch = run_git(cwd, &["branch", "--show-current"])?;
    let branch = branch.trim().to_string();

    let status_output = run_git(cwd, &["status", "--porcelain"]).unwrap_or_default();
    let status = parse_porcelain_status(&status_output);

    let diff_output = run_git(cwd, &["diff", "--shortstat", "HEAD", "--"]).unwrap_or_default();
    let (additions, deletions) = parse_diff_shortstat(&diff_output);
    let head_commit_short = run_git(cwd, &["rev-parse", "--short", "HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let upstream_name = run_git(cwd, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (upstream_ahead, upstream_behind) = parse_upstream_counts(
        &run_git(cwd, &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"])
            .unwrap_or_default(),
    );

    Some(RepoSnapshot {
        branch,
        files_changed: status.files_changed,
        additions,
        deletions,
        staged_files: status.staged_files,
        unstaged_files: status.unstaged_files,
        untracked_files: status.untracked_files,
        head_commit_short,
        upstream_name,
        upstream_ahead,
        upstream_behind,
    })
}

fn run_git(cwd: &str, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout).ok()
}

fn parse_diff_shortstat(text: &str) -> (u64, u64) {
    let mut additions = 0;
    let mut deletions = 0;

    for part in text.split(',') {
        let part = part.trim();
        if part.contains("insertion") {
            additions = part
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0);
        } else if part.contains("deletion") {
            deletions = part
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }

    (additions, deletions)
}

fn parse_porcelain_status(text: &str) -> PorcelainStatusSummary {
    let mut summary = PorcelainStatusSummary::default();

    for line in text.lines() {
        if line.len() < 2 {
            continue;
        }

        summary.files_changed += 1;
        let x = line.chars().next().unwrap_or(' ');
        let y = line.chars().nth(1).unwrap_or(' ');

        if x == '?' && y == '?' {
            summary.untracked_files += 1;
            continue;
        }
        if x != ' ' {
            summary.staged_files += 1;
        }
        if y != ' ' {
            summary.unstaged_files += 1;
        }
    }

    summary
}

fn parse_upstream_counts(text: &str) -> (Option<u64>, Option<u64>) {
    let mut parts = text.split_whitespace();
    let behind = parts.next().and_then(|n| n.parse::<u64>().ok());
    let ahead = parts.next().and_then(|n| n.parse::<u64>().ok());
    (ahead, behind)
}

fn is_test_command(command: &str) -> bool {
    let command = command.trim();
    command.contains("cargo test")
        || command.contains("cargo nextest")
        || command.contains("pytest")
        || command.contains("python -m pytest")
        || command.contains("npm test")
        || command.contains("pnpm test")
        || command.contains("yarn test")
        || command.contains("bun test")
        || command.contains("vitest")
        || command.contains("jest")
        || command.contains("go test")
        || command.contains("playwright test")
        || command.contains("deno test")
}

fn parse_test_summary(command: &str, output: &str, exit_code: Option<i32>) -> Option<TestSummary> {
    if command.contains("cargo test") || command.contains("cargo nextest") {
        return parse_cargo_test_summary(output, exit_code);
    }
    if command.contains("pytest") {
        return parse_pytest_summary(output, exit_code);
    }
    if command.contains("go test") {
        return parse_go_test_summary(output, exit_code);
    }
    if command.contains("vitest")
        || command.contains("jest")
        || command.contains("npm test")
        || command.contains("pnpm test")
        || command.contains("yarn test")
        || command.contains("bun test")
        || command.contains("playwright test")
        || command.contains("deno test")
    {
        return parse_js_test_summary(output, exit_code);
    }
    None
}

fn parse_cargo_test_summary(output: &str, exit_code: Option<i32>) -> Option<TestSummary> {
    for line in output.lines().rev() {
        let line = line.trim();
        if !line.starts_with("test result:") {
            continue;
        }

        let passed = extract_number_before_word(line, "passed");
        let failed = extract_number_before_word(line, "failed");
        let ignored = extract_number_before_word(line, "ignored");
        let measured = extract_number_before_word(line, "measured");
        let filtered_out = extract_number_before_phrase(line, "filtered out");
        let total = passed
            .zip(failed)
            .map(|(ok, fail)| ok + fail + ignored.unwrap_or(0) + measured.unwrap_or(0) + filtered_out.unwrap_or(0));

        return Some(TestSummary {
            total,
            passed,
            failed,
        });
    }

    exit_code.map(|code| TestSummary {
        total: None,
        passed: None,
        failed: Some((code != 0) as u64),
    })
}

fn parse_pytest_summary(output: &str, exit_code: Option<i32>) -> Option<TestSummary> {
    for line in output.lines().rev() {
        let line = line.trim();
        if !(line.contains(" passed") || line.contains(" failed")) {
            continue;
        }
        let passed = extract_number_before_word(line, "passed");
        let failed = extract_number_before_word(line, "failed");
        let skipped = extract_number_before_word(line, "skipped");
        let total = Some(passed.unwrap_or(0) + failed.unwrap_or(0) + skipped.unwrap_or(0));
        return Some(TestSummary {
            total,
            passed,
            failed,
        });
    }

    exit_code.map(|code| TestSummary {
        total: None,
        passed: None,
        failed: Some((code != 0) as u64),
    })
}

fn parse_js_test_summary(output: &str, exit_code: Option<i32>) -> Option<TestSummary> {
    for line in output.lines().rev() {
        let line = line.trim();
        if !(line.contains("passed") || line.contains("failed")) {
            continue;
        }
        if let Some(summary) = parse_pipe_separated_summary(line) {
            return Some(summary);
        }
        let passed = extract_number_before_word(line, "passed");
        let failed = extract_number_before_word(line, "failed");
        if passed.is_some() || failed.is_some() {
            return Some(TestSummary {
                total: Some(passed.unwrap_or(0) + failed.unwrap_or(0)),
                passed,
                failed,
            });
        }
    }

    exit_code.map(|code| TestSummary {
        total: None,
        passed: None,
        failed: Some((code != 0) as u64),
    })
}

fn parse_go_test_summary(output: &str, exit_code: Option<i32>) -> Option<TestSummary> {
    let mut passed = 0u64;
    let mut failed = 0u64;
    let mut saw_package_line = false;

    for line in output.lines() {
        let line = line.trim();
        if line.starts_with("ok ") {
            passed += 1;
            saw_package_line = true;
        } else if line.starts_with("FAIL ") {
            failed += 1;
            saw_package_line = true;
        }
    }

    if saw_package_line {
        return Some(TestSummary {
            total: Some(passed + failed),
            passed: Some(passed),
            failed: Some(failed),
        });
    }

    exit_code.map(|code| TestSummary {
        total: None,
        passed: None,
        failed: Some((code != 0) as u64),
    })
}

fn parse_pipe_separated_summary(line: &str) -> Option<TestSummary> {
    let passed = extract_number_before_word(line, "passed");
    let failed = extract_number_before_word(line, "failed");
    let skipped = extract_number_before_word(line, "skipped");
    if passed.is_none() && failed.is_none() && skipped.is_none() {
        return None;
    }
    Some(TestSummary {
        total: Some(passed.unwrap_or(0) + failed.unwrap_or(0) + skipped.unwrap_or(0)),
        passed,
        failed,
    })
}

fn extract_number_before_word(line: &str, word: &str) -> Option<u64> {
    let idx = line.find(word)?;
    let prefix = &line[..idx];
    prefix
        .split_whitespace()
        .last()
        .and_then(|n| n.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().ok())
}

fn extract_number_before_phrase(line: &str, phrase: &str) -> Option<u64> {
    let idx = line.find(phrase)?;
    let prefix = &line[..idx];
    prefix
        .split_whitespace()
        .last()
        .and_then(|n| n.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_diff_shortstat() {
        let (adds, dels) = parse_diff_shortstat(" 3 files changed, 12 insertions(+), 4 deletions(-)");
        assert_eq!((adds, dels), (12, 4));
    }

    #[test]
    fn parses_porcelain_status_summary() {
        let summary = parse_porcelain_status("M  src/main.rs\n M src/lib.rs\n?? temp.txt\nA  Cargo.toml\n");
        assert_eq!(summary.files_changed, 4);
        assert_eq!(summary.staged_files, 2);
        assert_eq!(summary.unstaged_files, 1);
        assert_eq!(summary.untracked_files, 1);
    }

    #[test]
    fn parses_upstream_counts() {
        assert_eq!(parse_upstream_counts("3\t2\n"), (Some(2), Some(3)));
    }

    #[test]
    fn detects_test_commands() {
        assert!(is_test_command("cargo test"));
        assert!(is_test_command("pnpm test --runInBand"));
        assert!(is_test_command("go test ./..."));
        assert!(is_test_command("playwright test"));
        assert!(!is_test_command("git status"));
    }

    #[test]
    fn parses_cargo_test_summary_line() {
        let summary = parse_cargo_test_summary(
            "running 2 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;",
            Some(0),
        )
        .unwrap();
        assert_eq!(
            summary,
            TestSummary {
                total: Some(2),
                passed: Some(2),
                failed: Some(0),
            }
        );
    }

    #[test]
    fn parses_pytest_summary_line() {
        let summary =
            parse_pytest_summary("=== 5 passed, 1 failed, 2 skipped in 1.23s ===", Some(1))
                .unwrap();
        assert_eq!(summary.total, Some(8));
        assert_eq!(summary.passed, Some(5));
        assert_eq!(summary.failed, Some(1));
    }

    #[test]
    fn parses_js_test_summary_line() {
        let summary = parse_js_test_summary("Test Files  3 passed | 1 failed", Some(1)).unwrap();
        assert_eq!(summary.total, Some(4));
        assert_eq!(summary.passed, Some(3));
        assert_eq!(summary.failed, Some(1));
    }

    #[test]
    fn parses_go_test_summary_line() {
        let summary = parse_go_test_summary(
            "ok   github.com/acme/pkg/a 0.012s\nFAIL github.com/acme/pkg/b 0.030s\n",
            Some(1),
        )
        .unwrap();
        assert_eq!(summary.total, Some(2));
        assert_eq!(summary.passed, Some(1));
        assert_eq!(summary.failed, Some(1));
    }
}
