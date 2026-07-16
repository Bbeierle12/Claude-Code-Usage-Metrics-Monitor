use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet, VecDeque};

/// The type of JSONL line this record was parsed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    /// Assistant-visible event such as agent output, usage snapshots, or tool calls.
    Assistant,
    /// Human prompt / user message.
    UserPrompt,
    /// Tool execution result / function call output.
    ToolResult,
}

/// Structured data extracted from tool_use input objects.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct ToolInputDetails {
    pub bash_commands: Vec<String>,
    pub file_paths: Vec<(String, String)>, // (file_path, tool_name)
    pub edit_sizes: Vec<(u64, u64)>,       // (old_string.len, new_string.len)
    pub search_patterns: Vec<String>,      // Grep/Glob input.pattern
    pub urls: Vec<String>,                 // WebFetch input.url
    pub web_queries: Vec<String>,          // WebSearch input.query
    pub subagent_spawns: Vec<SubagentSpawn>,
    pub todo_snapshots: Vec<String>,       // TodoWrite input JSON (serialized)
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SubagentSpawn {
    pub subagent_type: String,
    pub description: String,
    pub model: Option<String>,
}

/// Structured data extracted from toolUseResult output objects.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct ToolOutputDetails {
    pub bash_stdout: Option<String>,   // truncated to 500 chars
    pub bash_return_code: Option<i32>,
    pub write_type: Option<String>,    // "create" or "update"
    pub patch_additions: u64,
    pub patch_deletions: u64,
    pub command: Option<String>,
    pub repo_files_changed: u64,
    pub repo_additions: u64,
    pub repo_deletions: u64,
    pub repo_staged_files: u64,
    pub repo_unstaged_files: u64,
    pub repo_untracked_files: u64,
    pub head_commit_short: Option<String>,
    pub upstream_name: Option<String>,
    pub upstream_ahead: Option<u64>,
    pub upstream_behind: Option<u64>,
    pub test_total: Option<u64>,
    pub test_passed: Option<u64>,
    pub test_failed: Option<u64>,
}

/// A parsed record from a JSONL line (assistant, user prompt, or tool result).
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct MessageRecord {
    pub session_id: String,
    pub timestamp: DateTime<Utc>,
    pub cwd: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub cache_creation_tokens: u64,
    /// For Codex/OpenAI logs this stores cached input tokens.
    pub cache_read_tokens: u64,
    pub tool_names: Vec<String>,
    pub git_branch: String,
    /// Whether this record represents a user/assistant message rather than a pure usage/tool event.
    pub counts_as_message: bool,
    // ── Phase 1 additions ──
    pub message_type: MessageType,
    pub uuid: String,
    pub parent_uuid: String,
    /// Character count of text content (assistant text blocks or user prompt text).
    pub text_length: u64,
    /// Word count of text content.
    pub text_word_count: u64,
    /// tool_use block IDs (assistant) or tool_result tool_use_ids (tool result).
    pub tool_use_ids: Vec<String>,
    /// For tool_result lines: whether the tool reported an error.
    pub is_tool_error: Option<bool>,
    /// Structured data extracted from tool_use input objects.
    pub tool_input_details: Option<ToolInputDetails>,
    /// Structured data extracted from toolUseResult output objects.
    pub tool_output_details: Option<ToolOutputDetails>,
}

/// Aggregated metrics for a single session.
#[derive(Debug, Clone)]
pub struct SessionMetrics {
    pub project: String,
    pub model: String,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub message_count: u64,
    pub branch: String,
    // ── Phase 1 additions ──
    pub user_message_count: u64,
    pub tool_result_count: u64,
    pub tool_error_count: u64,
    pub assistant_text_length: u64,
    pub user_text_length: u64,
    // ── Phase 2 additions ──
    pub assistant_message_count: u64,
    /// Number of user→assistant turns (= user_message_count, each prompt starts a turn).
    pub turn_count: u64,
    /// Number of idle gaps (consecutive messages with delta > threshold).
    pub idle_gap_count: u64,
    /// Total idle time in seconds (sum of gaps exceeding threshold).
    pub total_idle_secs: i64,
    // ── Phase 3 additions ──
    pub assistant_word_count: u64,
    pub user_word_count: u64,
}

impl SessionMetrics {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            + self.output_tokens
            + self.reasoning_output_tokens
            + self.cache_creation_tokens
            + self.cache_read_tokens
    }

    pub fn duration_minutes(&self) -> i64 {
        (self.last_seen - self.first_seen).num_minutes()
    }

    pub fn is_active(&self, now: DateTime<Utc>, threshold_minutes: i64) -> bool {
        (now - self.last_seen).num_minutes() < threshold_minutes
    }

    /// Cache efficiency: fraction of input served from cache. 0.0 if no input.
    #[allow(dead_code)]
    pub fn cache_efficiency(&self) -> f64 {
        let denom = self.cache_read_tokens + self.input_tokens;
        if denom == 0 {
            return 0.0;
        }
        self.cache_read_tokens as f64 / denom as f64
    }

    /// Average character length per assistant response. 0.0 if no assistant messages.
    #[allow(dead_code)]
    pub fn avg_response_chars(&self) -> f64 {
        if self.assistant_message_count == 0 {
            return 0.0;
        }
        self.assistant_text_length as f64 / self.assistant_message_count as f64
    }

    /// Average word count per assistant response. 0.0 if no assistant messages.
    #[allow(dead_code)]
    pub fn avg_response_words(&self) -> f64 {
        if self.assistant_message_count == 0 {
            return 0.0;
        }
        self.assistant_word_count as f64 / self.assistant_message_count as f64
    }
}

/// Aggregated metrics for a project (decoded path).
#[derive(Debug, Clone, Default)]
pub struct ProjectMetrics {
    pub name: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub session_count: u64,
}

impl ProjectMetrics {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            + self.output_tokens
            + self.reasoning_output_tokens
            + self.cache_creation_tokens
            + self.cache_read_tokens
    }

    /// Cache efficiency: fraction of input served from cache. 0.0 if no input.
    #[allow(dead_code)]
    pub fn cache_efficiency(&self) -> f64 {
        let denom = self.cache_read_tokens + self.input_tokens;
        if denom == 0 {
            return 0.0;
        }
        self.cache_read_tokens as f64 / denom as f64
    }
}

/// Per-model token breakdown.
#[derive(Debug, Clone, Default)]
pub struct ModelMetrics {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub message_count: u64,
}

/// Per-branch token breakdown.
#[derive(Debug, Clone, Default)]
pub struct BranchMetrics {
    pub name: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub message_count: u64,
}

impl BranchMetrics {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            + self.output_tokens
            + self.reasoning_output_tokens
            + self.cache_creation_tokens
            + self.cache_read_tokens
    }
}

/// A pending tool_use waiting for its matching tool_result.
#[derive(Debug, Clone)]
#[allow(dead_code)] // session_id available for future per-session latency breakdown
pub struct PendingToolUse {
    pub timestamp: DateTime<Utc>,
    pub tool_name: String,
    pub session_id: String,
}

/// Accumulated latency statistics for a single tool name.
#[derive(Debug, Clone, Default)]
pub struct ToolLatencyStats {
    pub call_count: u64,
    pub total_ms: i64,
    pub error_count: u64,
    pub min_ms: Option<i64>,
    pub max_ms: Option<i64>,
}

#[allow(dead_code)] // consumed in Phase 3 UI
impl ToolLatencyStats {
    pub fn avg_ms(&self) -> f64 {
        if self.call_count == 0 {
            return 0.0;
        }
        self.total_ms as f64 / self.call_count as f64
    }

    pub fn error_rate(&self) -> f64 {
        if self.call_count == 0 {
            return 0.0;
        }
        self.error_count as f64 / self.call_count as f64
    }

    pub fn record(&mut self, latency_ms: i64, is_error: bool) {
        self.call_count += 1;
        self.total_ms += latency_ms;
        if is_error {
            self.error_count += 1;
        }
        self.min_ms = Some(self.min_ms.map_or(latency_ms, |m| m.min(latency_ms)));
        self.max_ms = Some(self.max_ms.map_or(latency_ms, |m| m.max(latency_ms)));
    }
}

/// Format a token count for display: 1234 -> "1.2K", 1234567 -> "1.2M".
pub fn format_tokens(n: u64) -> String {
    if n >= 999_950 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

// ── Behavioral analytics types ──

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(dead_code)]
pub enum BashCategory {
    Git,
    PackageManager,
    Test,
    Lint,
    Docker,
    Network,
    RuleViolation,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(dead_code)]
pub enum GitSubCommand {
    Diff,
    Status,
    Commit,
    Push,
    Branch,
    Log,
    Add,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(dead_code)]
pub enum SessionPhase {
    #[default]
    Unknown,
    Explore,
    Plan,
    Implement,
    Verify,
}

#[derive(Debug, Clone, Default)]
pub struct FileTouch {
    pub read_count: u64,
    pub write_count: u64,
    pub edit_count: u64,
    pub grep_count: u64,
}

/// Per-session behavioral analytics.
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct SessionBehavior {
    pub search_ops: u64,
    pub action_ops: u64,
    pub unique_files_searched: HashSet<String>,
    pub total_old_len: u64,
    pub total_new_len: u64,
    pub edit_op_count: u64,
    pub bash_categories: HashMap<BashCategory, u64>,
    pub git_sub_counts: HashMap<GitSubCommand, u64>,
    pub total_bash_commands: u64,
    pub recent_tool_calls: VecDeque<(String, String, DateTime<Utc>)>,
    pub retry_count: u64,
    pub tdd_sequence: VecDeque<char>,
    pub tdd_cycle_count: u64,
    pub current_turn_tools: Vec<String>,
    pub tool_sequences: Vec<Vec<String>>,
    pub tool_cooccurrence: HashMap<(String, String), u64>,
    pub file_touches: HashMap<String, FileTouch>,
    pub recently_written_files: HashSet<String>,
    pub write_then_edit_count: u64,
    pub current_phase: SessionPhase,
    pub phase_transitions: Vec<(DateTime<Utc>, SessionPhase)>,
    pub parent_to_children: HashMap<String, Vec<String>>,
    pub max_tree_depth: u32,
    pub branch_count: u32,
    pub compaction_count: u64,
    pub prompt_lengths: Vec<u64>,
    pub question_count: u64,
    pub directive_count: u64,
    pub subagent_count: u64,
    pub subagent_models: HashMap<String, u64>,
    pub error_retry_count: u64,
    pub last_repo_files_changed: u64,
    pub last_repo_additions: u64,
    pub last_repo_deletions: u64,
    pub last_repo_staged_files: u64,
    pub last_repo_unstaged_files: u64,
    pub last_repo_untracked_files: u64,
    pub last_head_commit_short: Option<String>,
    pub last_upstream_name: Option<String>,
    pub last_upstream_ahead: Option<u64>,
    pub last_upstream_behind: Option<u64>,
    pub test_runs: u64,
    pub test_failures: u64,
    pub last_test_total: Option<u64>,
    pub last_test_passed: Option<u64>,
    pub last_test_failed: Option<u64>,
    pub last_test_command: Option<String>,
}

impl SessionBehavior {
    pub fn search_act_ratio(&self) -> f64 {
        let total = self.search_ops + self.action_ops;
        if total == 0 {
            return 0.0;
        }
        self.search_ops as f64 / total as f64
    }

    pub fn exploration_breadth(&self) -> usize {
        self.unique_files_searched.len()
    }

    #[allow(dead_code)]
    pub fn edit_precision(&self) -> f64 {
        if self.total_old_len == 0 {
            return 1.0;
        }
        self.total_new_len as f64 / self.total_old_len as f64
    }

    #[allow(dead_code)]
    pub fn avg_prompt_length(&self) -> f64 {
        if self.prompt_lengths.is_empty() {
            return 0.0;
        }
        let sum: u64 = self.prompt_lengths.iter().sum();
        sum as f64 / self.prompt_lengths.len() as f64
    }

    #[allow(dead_code)]
    pub fn top_cooccurrences(&self, n: usize) -> Vec<((String, String), u64)> {
        let mut sorted: Vec<_> = self.tool_cooccurrence.iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        sorted.sort_by_key(|(_, v)| std::cmp::Reverse(*v));
        sorted.truncate(n);
        sorted
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct IdleGapBuckets {
    pub rapid: u64,
    pub normal: u64,
    pub thinking: u64,
    pub away: u64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Burst {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub message_count: u64,
    pub tool_count: u64,
}

#[derive(Debug, Clone, Default)]
pub struct TemporalPatterns {
    pub idle_gap_buckets: IdleGapBuckets,
    pub bursts: Vec<Burst>,
    pub hour_distribution: [u64; 24],
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct CostIntelligence {
    pub cost_per_tool: HashMap<String, f64>,
    pub cache_efficiency_samples: VecDeque<(DateTime<Utc>, f64)>,
    pub token_waste_events: u64,
    pub token_waste_tokens: u64,
    pub last_assistant_input: u64,
}

#[derive(Debug, Clone, Default)]
pub struct FileIntelligence {
    pub global_file_touches: HashMap<String, FileTouch>,
    pub extension_counts: HashMap<String, u64>,
    pub total_path_depth: u64,
    pub path_count: u64,
}

impl FileIntelligence {
    pub fn avg_path_depth(&self) -> f64 {
        if self.path_count == 0 {
            return 0.0;
        }
        self.total_path_depth as f64 / self.path_count as f64
    }
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct TodoIntelligence {
    pub last_todo_input: HashMap<String, String>,
    pub scope_changes: u64,
    pub completions: u64,
    pub todo_calls: u64,
    pub total_todo_writes: u64,
    pub total_edit_write_bash: u64,
}

#[derive(Debug, Clone)]
pub struct EnrichmentSnapshot {
    pub session_id: String,
    pub timestamp: DateTime<Utc>,
    pub cwd: String,
    pub source: String,
    pub branch: Option<String>,
    pub repo_files_changed: Option<u64>,
    pub repo_additions: Option<u64>,
    pub repo_deletions: Option<u64>,
    pub repo_staged_files: Option<u64>,
    pub repo_unstaged_files: Option<u64>,
    pub repo_untracked_files: Option<u64>,
    pub head_commit_short: Option<String>,
    pub upstream_name: Option<String>,
    pub upstream_ahead: Option<u64>,
    pub upstream_behind: Option<u64>,
    pub last_command: Option<String>,
    pub test_total: Option<u64>,
    pub test_passed: Option<u64>,
    pub test_failed: Option<u64>,
}

impl Default for EnrichmentSnapshot {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            timestamp: Utc::now(),
            cwd: String::new(),
            source: String::new(),
            branch: None,
            repo_files_changed: None,
            repo_additions: None,
            repo_deletions: None,
            repo_staged_files: None,
            repo_unstaged_files: None,
            repo_untracked_files: None,
            head_commit_short: None,
            upstream_name: None,
            upstream_ahead: None,
            upstream_behind: None,
            last_command: None,
            test_total: None,
            test_passed: None,
            test_failed: None,
        }
    }
}

/// The full metrics state, updated by the aggregator.
#[derive(Debug, Clone, Default)]
pub struct MetricsState {
    pub sessions: HashMap<String, SessionMetrics>,
    pub projects: HashMap<String, ProjectMetrics>,
    pub models: HashMap<String, ModelMetrics>,
    pub tools: HashMap<String, u64>,
    pub branches: HashMap<String, BranchMetrics>,
    pub burn_window: VecDeque<(DateTime<Utc>, u64)>,
    /// Rolling window of (timestamp, model_name, output_tokens) for plan usage tracking.
    pub model_usage_window: VecDeque<(DateTime<Utc>, String, u64)>,
    pub total_input: u64,
    pub total_output: u64,
    pub total_reasoning_output: u64,
    pub total_cache_creation: u64,
    pub total_cache_read: u64,
    pub total_messages: u64,
    pub last_updated: Option<DateTime<Utc>>,
    pub enrichment_snapshots: HashMap<String, EnrichmentSnapshot>,
    pub enrichment_history: HashMap<String, Vec<EnrichmentSnapshot>>,
    // ── Phase 2 additions ──
    /// Pending tool_use blocks waiting for matching tool_result. Keyed by tool_use_id.
    pub pending_tool_uses: HashMap<String, PendingToolUse>,
    /// Per-tool-name latency and error statistics.
    pub tool_latencies: HashMap<String, ToolLatencyStats>,
    /// Set to true when data changes; cleared by the UI after cloning.
    pub dirty: bool,
    // ── Derived analytics ──
    pub session_behaviors: HashMap<String, SessionBehavior>,
    pub temporal: TemporalPatterns,
    pub cost_intel: CostIntelligence,
    pub file_intel: FileIntelligence,
    pub todo_intel: TodoIntelligence,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_tokens_small() {
        assert_eq!(format_tokens(0), "0");
        assert_eq!(format_tokens(999), "999");
    }

    #[test]
    fn test_format_tokens_thousands() {
        assert_eq!(format_tokens(1_000), "1.0K");
        assert_eq!(format_tokens(1_500), "1.5K");
        assert_eq!(format_tokens(999_949), "999.9K");
        assert_eq!(format_tokens(999_999), "1.0M");
    }

    #[test]
    fn test_format_tokens_millions() {
        assert_eq!(format_tokens(1_000_000), "1.0M");
        assert_eq!(format_tokens(2_500_000), "2.5M");
    }

    #[test]
    fn test_session_duration() {
        let s = SessionMetrics {
            project: "proj".into(),
            model: "sonnet".into(),
            first_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            last_seen: "2026-03-03T11:30:00Z".parse().unwrap(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            message_count: 0,
            branch: String::new(),
            user_message_count: 0,
            tool_result_count: 0,
            tool_error_count: 0,
            assistant_text_length: 0,
            user_text_length: 0,
            assistant_message_count: 0,
            turn_count: 0,
            idle_gap_count: 0,
            total_idle_secs: 0,
            assistant_word_count: 0,
            user_word_count: 0,
        };
        assert_eq!(s.duration_minutes(), 90);
        assert_eq!(s.total_tokens(), 0);
    }

    #[test]
    fn test_cache_efficiency_session() {
        let mut s = SessionMetrics {
            project: "p".into(),
            model: "s".into(),
            first_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            last_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            input_tokens: 800,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 200,
            message_count: 1,
            branch: String::new(),
            user_message_count: 0,
            tool_result_count: 0,
            tool_error_count: 0,
            assistant_text_length: 0,
            user_text_length: 0,
            assistant_message_count: 0,
            turn_count: 0,
            idle_gap_count: 0,
            total_idle_secs: 0,
            assistant_word_count: 0,
            user_word_count: 0,
        };
        // 200 / (200 + 800) = 0.2
        assert!((s.cache_efficiency() - 0.2).abs() < 0.001);

        s.input_tokens = 0;
        s.cache_read_tokens = 0;
        assert_eq!(s.cache_efficiency(), 0.0); // zero guard
    }

    #[test]
    fn test_avg_response_metrics() {
        let s = SessionMetrics {
            project: "p".into(),
            model: "s".into(),
            first_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            last_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            message_count: 5,
            branch: String::new(),
            user_message_count: 0,
            tool_result_count: 0,
            tool_error_count: 0,
            assistant_text_length: 1000,
            user_text_length: 0,
            assistant_message_count: 4,
            turn_count: 0,
            idle_gap_count: 0,
            total_idle_secs: 0,
            assistant_word_count: 200,
            user_word_count: 0,
        };
        assert!((s.avg_response_chars() - 250.0).abs() < 0.001);
        assert!((s.avg_response_words() - 50.0).abs() < 0.001);
    }

    #[test]
    fn test_avg_response_zero_messages() {
        let s = SessionMetrics {
            project: "p".into(),
            model: "s".into(),
            first_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            last_seen: "2026-03-03T10:00:00Z".parse().unwrap(),
            input_tokens: 0,
            output_tokens: 0,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
            message_count: 0,
            branch: String::new(),
            user_message_count: 0,
            tool_result_count: 0,
            tool_error_count: 0,
            assistant_text_length: 0,
            user_text_length: 0,
            assistant_message_count: 0,
            turn_count: 0,
            idle_gap_count: 0,
            total_idle_secs: 0,
            assistant_word_count: 0,
            user_word_count: 0,
        };
        assert_eq!(s.avg_response_chars(), 0.0);
        assert_eq!(s.avg_response_words(), 0.0);
    }

    #[test]
    fn test_cache_efficiency_project() {
        let p = ProjectMetrics {
            name: "proj".into(),
            input_tokens: 600,
            output_tokens: 100,
            reasoning_output_tokens: 0,
            cache_creation_tokens: 0,
            cache_read_tokens: 400,
            session_count: 1,
        };
        // 400 / (400 + 600) = 0.4
        assert!((p.cache_efficiency() - 0.4).abs() < 0.001);
    }
}
