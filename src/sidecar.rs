use crate::types::{EnrichmentSnapshot, MessageRecord, MessageType, ToolInputDetails, ToolOutputDetails};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum CodexEventStatus {
    Pending,
    InProgress,
    Completed,
    Blocked,
    Failed,
    Info,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CodexTestSummary {
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CodexDiffSummary {
    pub files_changed: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insertions: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deletions: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CodexDerivedTask {
    pub title: String,
    pub notes: String,
    pub priority: String,
    pub kind: String,
    pub route_to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CodexEvent {
    pub session_id: String,
    pub event_id: String,
    pub timestamp: String,
    pub source: String,
    pub r#type: String,
    pub title: String,
    pub detail: String,
    pub status: CodexEventStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_paths: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test_summary: Option<CodexTestSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_summary: Option<CodexDiffSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived_tasks: Option<Vec<CodexDerivedTask>>,
}

#[derive(Debug, Clone, Default)]
struct PendingToolCall {
    tool_name: String,
    command: Option<String>,
    file_paths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct SnapshotFingerprint {
    branch: Option<String>,
    repo_files_changed: Option<u64>,
    repo_additions: Option<u64>,
    repo_deletions: Option<u64>,
    test_total: Option<u64>,
    test_passed: Option<u64>,
    test_failed: Option<u64>,
}

pub struct SidecarPublisher {
    base_url: String,
    client: ureq::Agent,
    seen_sessions: HashSet<String>,
    pending_calls: HashMap<(String, String), PendingToolCall>,
    last_snapshots: HashMap<String, SnapshotFingerprint>,
    logged_error: bool,
}

impl SidecarPublisher {
    pub fn from_env() -> Option<Self> {
        let raw = std::env::var("CODEX_SIDECAR_URL").ok()?;
        let base_url = raw.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return None;
        }

        Some(Self {
            base_url,
            client: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(2))
                .build(),
            seen_sessions: HashSet::new(),
            pending_calls: HashMap::new(),
            last_snapshots: HashMap::new(),
            logged_error: false,
        })
    }

    pub fn publish_records(&mut self, records: &[MessageRecord]) {
        for rec in records {
            for event in translate_record(rec, &mut self.seen_sessions, &mut self.pending_calls) {
                self.post_event(&event);
            }
        }
    }

    pub fn publish_snapshots(&mut self, snapshots: &[EnrichmentSnapshot]) {
        for snapshot in snapshots {
            for event in translate_snapshot(snapshot, &mut self.seen_sessions, &mut self.last_snapshots) {
                self.post_event(&event);
            }
        }
    }

    fn post_event(&mut self, event: &CodexEvent) {
        let response = self
            .client
            .post(&format!("{}/api/codex/event", self.base_url))
            .send_json(event);

        if let Err(error) = response {
            if !self.logged_error {
                eprintln!("Sidecar publish disabled or unavailable at {}: {}", self.base_url, error);
                self.logged_error = true;
            }
        } else {
            self.logged_error = false;
        }
    }
}

fn translate_record(
    rec: &MessageRecord,
    seen_sessions: &mut HashSet<String>,
    pending_calls: &mut HashMap<(String, String), PendingToolCall>,
) -> Vec<CodexEvent> {
    let mut events = Vec::new();

    if seen_sessions.insert(rec.session_id.clone()) {
        events.push(session_started_event(rec, None));
    }

    let call_id = rec
        .tool_use_ids
        .first()
        .cloned()
        .unwrap_or_else(|| rec.uuid.clone());

    if rec.message_type == MessageType::Assistant && !rec.tool_names.is_empty() {
        let pending = PendingToolCall {
            tool_name: rec.tool_names[0].clone(),
            command: rec
                .tool_input_details
                .as_ref()
                .and_then(|details| details.bash_commands.first().cloned()),
            file_paths: editable_file_paths(rec.tool_input_details.as_ref()),
        };
        pending_calls.insert((rec.session_id.clone(), call_id.clone()), pending.clone());

        if let Some(command) = pending.command.clone() {
            events.push(CodexEvent {
                session_id: rec.session_id.clone(),
                event_id: format!("{}:command_started", stable_event_prefix(rec, &call_id)),
                timestamp: rec.timestamp.to_rfc3339(),
                source: "codex".to_string(),
                r#type: "command.started".to_string(),
                title: format!("Run {}", summarize_command(&command)),
                detail: command.clone(),
                status: CodexEventStatus::InProgress,
                branch: None,
                file_paths: None,
                command: Some(command),
                exit_code: None,
                test_summary: None,
                diff_summary: None,
                derived_tasks: None,
            });
        }

        if let Some(derived_tasks) = derive_plan_tasks(rec.tool_input_details.as_ref()) {
            events.push(CodexEvent {
                session_id: rec.session_id.clone(),
                event_id: format!("{}:plan_updated", stable_event_prefix(rec, &call_id)),
                timestamp: rec.timestamp.to_rfc3339(),
                source: "codex".to_string(),
                r#type: "plan.updated".to_string(),
                title: "Codex updated the execution plan".to_string(),
                detail: format!("{} planned step(s) are now tracked.", derived_tasks.len()),
                status: CodexEventStatus::InProgress,
                branch: None,
                file_paths: None,
                command: None,
                exit_code: None,
                test_summary: None,
                diff_summary: None,
                derived_tasks: Some(derived_tasks),
            });
        }

        if !pending.file_paths.is_empty() {
            events.push(CodexEvent {
                session_id: rec.session_id.clone(),
                event_id: format!("{}:file_edit", stable_event_prefix(rec, &call_id)),
                timestamp: rec.timestamp.to_rfc3339(),
                source: "codex".to_string(),
                r#type: "file.edited".to_string(),
                title: format!("Updated {}", summarize_paths(&pending.file_paths)),
                detail: pending.file_paths.join(", "),
                status: CodexEventStatus::InProgress,
                branch: None,
                file_paths: Some(pending.file_paths.clone()),
                command: None,
                exit_code: None,
                test_summary: None,
                diff_summary: None,
                derived_tasks: None,
            });
        }
    }

    if rec.message_type == MessageType::ToolResult {
        let pending = pending_calls
            .remove(&(rec.session_id.clone(), call_id.clone()))
            .unwrap_or_default();
        events.extend(result_events(rec, &call_id, &pending));
    }

    events
}

fn result_events(rec: &MessageRecord, call_id: &str, pending: &PendingToolCall) -> Vec<CodexEvent> {
    let mut events = Vec::new();
    let details = rec.tool_output_details.as_ref().cloned().unwrap_or_default();
    let command = details.command.clone().or_else(|| pending.command.clone());

    if let Some(command) = command.clone() {
        let exit_code = details.bash_return_code.unwrap_or(0);
        events.push(CodexEvent {
            session_id: rec.session_id.clone(),
            event_id: format!("{}:command_completed", stable_event_prefix(rec, call_id)),
            timestamp: rec.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "command.completed".to_string(),
            title: if exit_code == 0 {
                format!("Completed {}", summarize_command(&command))
            } else {
                format!("Failed {}", summarize_command(&command))
            },
            detail: details
                .bash_stdout
                .clone()
                .unwrap_or_else(|| command.clone()),
            status: if exit_code == 0 {
                CodexEventStatus::Completed
            } else {
                CodexEventStatus::Failed
            },
            branch: None,
            file_paths: if pending.file_paths.is_empty() {
                None
            } else {
                Some(pending.file_paths.clone())
            },
            command: Some(command.clone()),
            exit_code: Some(exit_code),
            test_summary: None,
            diff_summary: None,
            derived_tasks: None,
        });
    }

    if let Some(test_summary) = to_test_summary(&details) {
        events.push(CodexEvent {
            session_id: rec.session_id.clone(),
            event_id: format!("{}:tests_completed", stable_event_prefix(rec, call_id)),
            timestamp: rec.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "tests.completed".to_string(),
            title: if test_summary.failed > 0 {
                "Tests reported failures".to_string()
            } else {
                "Tests passed".to_string()
            },
            detail: format!(
                "{} passed, {} failed, {} total",
                test_summary.passed, test_summary.failed, test_summary.total
            ),
            status: if test_summary.failed > 0 {
                CodexEventStatus::Failed
            } else {
                CodexEventStatus::Completed
            },
            branch: None,
            file_paths: None,
            command: command.clone(),
            exit_code: details.bash_return_code,
            test_summary: Some(test_summary.clone()),
            diff_summary: None,
            derived_tasks: None,
        });

        if test_summary.failed > 0 {
            events.push(CodexEvent {
                session_id: rec.session_id.clone(),
                event_id: format!("{}:tests_blocked", stable_event_prefix(rec, call_id)),
                timestamp: rec.timestamp.to_rfc3339(),
                source: "codex".to_string(),
                r#type: "task.blocked".to_string(),
                title: "Fix failing tests".to_string(),
                detail: format!("{} test(s) are failing in the active Codex session.", test_summary.failed),
                status: CodexEventStatus::Blocked,
                branch: None,
                file_paths: None,
                command: command.clone(),
                exit_code: details.bash_return_code,
                test_summary: Some(test_summary),
                diff_summary: None,
                derived_tasks: Some(vec![CodexDerivedTask {
                    title: "Investigate failing tests".to_string(),
                    notes: "Inspect the latest failing command output and resolve the blocker.".to_string(),
                    priority: "high".to_string(),
                    kind: "test".to_string(),
                    route_to: "blocked".to_string(),
                    source: Some("codex-log-monitor".to_string()),
                    progress: Some(0),
                }]),
            });
        }
    }

    if let Some(diff_summary) = to_diff_summary(&details) {
        events.push(CodexEvent {
            session_id: rec.session_id.clone(),
            event_id: format!("{}:diff_generated", stable_event_prefix(rec, call_id)),
            timestamp: rec.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "diff.generated".to_string(),
            title: "Repository diff changed".to_string(),
            detail: diff_summary
                .lines
                .clone()
                .unwrap_or_else(|| format!("{} file(s) changed", diff_summary.files_changed)),
            status: CodexEventStatus::Info,
            branch: None,
            file_paths: if pending.file_paths.is_empty() {
                None
            } else {
                Some(pending.file_paths.clone())
            },
            command: command.clone(),
            exit_code: details.bash_return_code,
            test_summary: None,
            diff_summary: Some(diff_summary),
            derived_tasks: None,
        });
    }

    if details.bash_return_code.unwrap_or(0) != 0 {
        let command_label = command.unwrap_or_else(|| pending.tool_name.clone());
        events.push(CodexEvent {
            session_id: rec.session_id.clone(),
            event_id: format!("{}:execution_blocked", stable_event_prefix(rec, call_id)),
            timestamp: rec.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "task.blocked".to_string(),
            title: "Command failure blocked progress".to_string(),
            detail: format!("`{}` exited with {}", command_label, details.bash_return_code.unwrap_or(-1)),
            status: CodexEventStatus::Blocked,
            branch: None,
            file_paths: None,
            command: Some(command_label),
            exit_code: details.bash_return_code,
            test_summary: None,
            diff_summary: None,
            derived_tasks: Some(vec![CodexDerivedTask {
                title: "Resolve command failure".to_string(),
                notes: "Rerun the failed command, inspect stderr/stdout, and unblock the session.".to_string(),
                priority: "high".to_string(),
                kind: "shell".to_string(),
                route_to: "blocked".to_string(),
                source: Some("codex-log-monitor".to_string()),
                progress: Some(0),
            }]),
        });
    }

    events
}

fn translate_snapshot(
    snapshot: &EnrichmentSnapshot,
    seen_sessions: &mut HashSet<String>,
    last_snapshots: &mut HashMap<String, SnapshotFingerprint>,
) -> Vec<CodexEvent> {
    let mut events = Vec::new();

    if seen_sessions.insert(snapshot.session_id.clone()) {
        events.push(session_started_from_snapshot(snapshot));
    }

    let next = SnapshotFingerprint {
        branch: snapshot.branch.clone(),
        repo_files_changed: snapshot.repo_files_changed,
        repo_additions: snapshot.repo_additions,
        repo_deletions: snapshot.repo_deletions,
        test_total: snapshot.test_total,
        test_passed: snapshot.test_passed,
        test_failed: snapshot.test_failed,
    };

    let previous = last_snapshots.get(&snapshot.session_id).cloned().unwrap_or_default();
    last_snapshots.insert(snapshot.session_id.clone(), next.clone());

    if next.repo_files_changed.is_some()
        && (previous.repo_files_changed != next.repo_files_changed
            || previous.repo_additions != next.repo_additions
            || previous.repo_deletions != next.repo_deletions
            || previous.branch != next.branch)
    {
        events.push(CodexEvent {
            session_id: snapshot.session_id.clone(),
            event_id: format!("snapshot:{}:{}:diff", snapshot.session_id, snapshot.timestamp.to_rfc3339()),
            timestamp: snapshot.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "diff.generated".to_string(),
            title: "Observed repository changes".to_string(),
            detail: format!(
                "{} file(s) changed, +{} / -{}",
                snapshot.repo_files_changed.unwrap_or(0),
                snapshot.repo_additions.unwrap_or(0),
                snapshot.repo_deletions.unwrap_or(0)
            ),
            status: CodexEventStatus::Info,
            branch: snapshot.branch.clone(),
            file_paths: None,
            command: snapshot.last_command.clone(),
            exit_code: None,
            test_summary: None,
            diff_summary: Some(CodexDiffSummary {
                files_changed: snapshot.repo_files_changed.unwrap_or(0),
                insertions: snapshot.repo_additions,
                deletions: snapshot.repo_deletions,
                lines: Some(format!(
                    "+{} / -{}",
                    snapshot.repo_additions.unwrap_or(0),
                    snapshot.repo_deletions.unwrap_or(0)
                )),
            }),
            derived_tasks: None,
        });
    }

    if next.test_total.is_some()
        && (previous.test_total != next.test_total
            || previous.test_passed != next.test_passed
            || previous.test_failed != next.test_failed)
    {
        let failed = snapshot.test_failed.unwrap_or(0);
        events.push(CodexEvent {
            session_id: snapshot.session_id.clone(),
            event_id: format!("snapshot:{}:{}:tests", snapshot.session_id, snapshot.timestamp.to_rfc3339()),
            timestamp: snapshot.timestamp.to_rfc3339(),
            source: "codex".to_string(),
            r#type: "tests.completed".to_string(),
            title: if failed > 0 {
                "Recovered test failure summary".to_string()
            } else {
                "Recovered test summary".to_string()
            },
            detail: format!(
                "{} passed, {} failed, {} total",
                snapshot.test_passed.unwrap_or(0),
                failed,
                snapshot.test_total.unwrap_or(0)
            ),
            status: if failed > 0 {
                CodexEventStatus::Failed
            } else {
                CodexEventStatus::Completed
            },
            branch: snapshot.branch.clone(),
            file_paths: None,
            command: snapshot.last_command.clone(),
            exit_code: None,
            test_summary: Some(CodexTestSummary {
                total: snapshot.test_total.unwrap_or(0),
                passed: snapshot.test_passed.unwrap_or(0),
                failed,
            }),
            diff_summary: None,
            derived_tasks: None,
        });
    }

    events
}

fn session_started_event(rec: &MessageRecord, branch: Option<String>) -> CodexEvent {
    CodexEvent {
        session_id: rec.session_id.clone(),
        event_id: format!("session:{}:started", rec.session_id),
        timestamp: rec.timestamp.to_rfc3339(),
        source: "codex".to_string(),
        r#type: "session.started".to_string(),
        title: "Codex session attached".to_string(),
        detail: format!("Tracking Codex activity in {}.", rec.cwd),
        status: CodexEventStatus::InProgress,
        branch,
        file_paths: None,
        command: None,
        exit_code: None,
        test_summary: None,
        diff_summary: None,
        derived_tasks: None,
    }
}

fn session_started_from_snapshot(snapshot: &EnrichmentSnapshot) -> CodexEvent {
    CodexEvent {
        session_id: snapshot.session_id.clone(),
        event_id: format!("session:{}:started", snapshot.session_id),
        timestamp: snapshot.timestamp.to_rfc3339(),
        source: "codex".to_string(),
        r#type: "session.started".to_string(),
        title: "Codex session attached".to_string(),
        detail: format!("Tracking Codex activity in {}.", snapshot.cwd),
        status: CodexEventStatus::InProgress,
        branch: snapshot.branch.clone(),
        file_paths: None,
        command: None,
        exit_code: None,
        test_summary: None,
        diff_summary: None,
        derived_tasks: None,
    }
}

fn derive_plan_tasks(details: Option<&ToolInputDetails>) -> Option<Vec<CodexDerivedTask>> {
    let details = details?;
    let snapshot = details.todo_snapshots.first()?;
    let value: Value = serde_json::from_str(snapshot).ok()?;
    let explanation = value
        .get("explanation")
        .and_then(Value::as_str)
        .unwrap_or("Codex updated its execution plan.");
    let plan = value.get("plan")?.as_array()?;

    let tasks: Vec<CodexDerivedTask> = plan
        .iter()
        .filter_map(|item| {
            let step = item.get("step")?.as_str()?.trim();
            if step.is_empty() {
                return None;
            }
            let status = item
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("pending");
            let route_to = match status {
                "completed" => "completed",
                "in_progress" => "active",
                _ => "queued",
            };
            Some(CodexDerivedTask {
                title: step.to_string(),
                notes: explanation.to_string(),
                priority: "medium".to_string(),
                kind: "planner".to_string(),
                route_to: route_to.to_string(),
                source: Some("update_plan".to_string()),
                progress: (status == "completed").then_some(100),
            })
        })
        .collect();

    (!tasks.is_empty()).then_some(tasks)
}

fn editable_file_paths(details: Option<&ToolInputDetails>) -> Vec<String> {
    let Some(details) = details else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for (path, tool_name) in &details.file_paths {
        if matches!(tool_name.as_str(), "apply_patch" | "Write" | "Edit") && !paths.contains(path) {
            paths.push(path.clone());
        }
    }
    paths
}

fn to_test_summary(details: &ToolOutputDetails) -> Option<CodexTestSummary> {
    Some(CodexTestSummary {
        total: details.test_total?,
        passed: details.test_passed.unwrap_or(0),
        failed: details.test_failed.unwrap_or(0),
    })
}

fn to_diff_summary(details: &ToolOutputDetails) -> Option<CodexDiffSummary> {
    let files_changed = details.repo_files_changed;
    if files_changed == 0 {
        return None;
    }

    Some(CodexDiffSummary {
        files_changed,
        insertions: Some(details.repo_additions),
        deletions: Some(details.repo_deletions),
        lines: Some(format!("+{} / -{}", details.repo_additions, details.repo_deletions)),
    })
}

fn stable_event_prefix(rec: &MessageRecord, call_id: &str) -> String {
    format!("session:{}:{}:{}", rec.session_id, call_id, rec.timestamp.to_rfc3339())
}

fn summarize_command(command: &str) -> String {
    command
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

fn summarize_paths(paths: &[String]) -> String {
    if paths.len() == 1 {
        return paths[0].clone();
    }
    format!("{} files", paths.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    fn tool_call(tool_name: &str, call_id: &str) -> MessageRecord {
        MessageRecord {
            session_id: "session-1".to_string(),
            timestamp: parse_ts("2026-03-06T12:00:00Z"),
            cwd: "/repo".to_string(),
            model: "gpt-5".to_string(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            tool_names: vec![tool_name.to_string()],
            git_branch: String::new(),
            counts_as_message: false,
            message_type: MessageType::Assistant,
            uuid: call_id.to_string(),
            parent_uuid: String::new(),
            text_length: 0,
            text_word_count: 0,
            tool_use_ids: vec![call_id.to_string()],
            is_tool_error: None,
            tool_input_details: None,
            tool_output_details: None,
        }
    }

    fn tool_result(call_id: &str) -> MessageRecord {
        MessageRecord {
            session_id: "session-1".to_string(),
            timestamp: parse_ts("2026-03-06T12:00:10Z"),
            cwd: "/repo".to_string(),
            model: "gpt-5".to_string(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            tool_names: Vec::new(),
            git_branch: String::new(),
            counts_as_message: false,
            message_type: MessageType::ToolResult,
            uuid: call_id.to_string(),
            parent_uuid: String::new(),
            text_length: 0,
            text_word_count: 0,
            tool_use_ids: vec![call_id.to_string()],
            is_tool_error: Some(false),
            tool_input_details: None,
            tool_output_details: None,
        }
    }

    fn parse_ts(value: &str) -> DateTime<Utc> {
        value.parse().unwrap()
    }

    #[test]
    fn translates_plan_updates_into_plan_event() {
        let mut seen = HashSet::new();
        let mut pending = HashMap::new();
        let mut record = tool_call("update_plan", "call-plan");
        record.tool_input_details = Some(ToolInputDetails {
            todo_snapshots: vec![r#"{"explanation":"Bridge rollout","plan":[{"step":"Wire publisher","status":"in_progress"},{"step":"Verify live replay","status":"pending"}]}"#.to_string()],
            ..Default::default()
        });

        let events = translate_record(&record, &mut seen, &mut pending);
        assert!(events.iter().any(|event| event.r#type == "plan.updated"));
        let plan_event = events.iter().find(|event| event.r#type == "plan.updated").unwrap();
        assert_eq!(plan_event.derived_tasks.as_ref().unwrap().len(), 2);
        assert_eq!(plan_event.derived_tasks.as_ref().unwrap()[0].route_to, "active");
    }

    #[test]
    fn translates_command_results_into_command_test_and_blocker_events() {
        let mut seen = HashSet::new();
        let mut pending = HashMap::new();
        let mut call = tool_call("exec_command", "call-test");
        call.tool_input_details = Some(ToolInputDetails {
            bash_commands: vec!["cargo test".to_string()],
            ..Default::default()
        });
        translate_record(&call, &mut seen, &mut pending);

        let mut result = tool_result("call-test");
        result.tool_output_details = Some(ToolOutputDetails {
            command: Some("cargo test".to_string()),
            bash_return_code: Some(1),
            bash_stdout: Some("test suite failed".to_string()),
            test_total: Some(8),
            test_passed: Some(6),
            test_failed: Some(2),
            repo_files_changed: 2,
            repo_additions: 10,
            repo_deletions: 4,
            ..Default::default()
        });

        let events = translate_record(&result, &mut seen, &mut pending);
        assert!(events.iter().any(|event| event.r#type == "command.completed" && event.exit_code == Some(1)));
        assert!(events.iter().any(|event| event.r#type == "tests.completed"));
        assert!(events.iter().any(|event| event.r#type == "task.blocked"));
        assert!(events.iter().any(|event| event.r#type == "diff.generated"));
    }

    #[test]
    fn translates_snapshots_into_diff_and_test_events() {
        let mut seen = HashSet::new();
        let mut last = HashMap::new();
        let snapshot = EnrichmentSnapshot {
            session_id: "session-2".to_string(),
            timestamp: parse_ts("2026-03-06T12:15:00Z"),
            cwd: "/repo".to_string(),
            source: "local_enricher".to_string(),
            branch: Some("main".to_string()),
            repo_files_changed: Some(3),
            repo_additions: Some(20),
            repo_deletions: Some(7),
            repo_staged_files: Some(1),
            repo_unstaged_files: Some(1),
            repo_untracked_files: Some(1),
            head_commit_short: Some("abc1234".to_string()),
            upstream_name: Some("origin/main".to_string()),
            upstream_ahead: Some(1),
            upstream_behind: Some(0),
            last_command: Some("cargo test".to_string()),
            test_total: Some(5),
            test_passed: Some(5),
            test_failed: Some(0),
        };

        let events = translate_snapshot(&snapshot, &mut seen, &mut last);
        assert!(events.iter().any(|event| event.r#type == "session.started"));
        assert!(events.iter().any(|event| event.r#type == "diff.generated"));
        assert!(events.iter().any(|event| event.r#type == "tests.completed"));
    }
}
