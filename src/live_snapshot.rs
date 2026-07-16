use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::settings::Settings;
use crate::types::{BashCategory, GitSubCommand, MetricsState, SessionPhase};

#[derive(Debug, Clone, Serialize)]
pub struct LiveSnapshot {
    pub summary: LiveSummary,
    pub sessions: Vec<LiveSessionRow>,
    pub projects: Vec<LiveProjectRow>,
    pub tools: Vec<LiveToolRow>,
    pub enrichment: Vec<LiveEnrichmentRow>,
    pub behavior: LiveBehaviorSection,
    pub files: LiveFilesSection,
    pub bash: LiveBashSection,
    pub conversation: LiveConversationSection,
    pub cost: LiveCostSection,
    pub chains: LiveChainsSection,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveSummary {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cached_input_tokens: u64,
    pub total_tokens: u64,
    pub total_messages: u64,
    pub active_sessions: usize,
    pub tracked_tools: usize,
    pub projects: usize,
    pub branches: usize,
    pub estimated_cost: f64,
    pub burn_rate_per_minute: f64,
    pub as_of: String,
    pub latest_activity: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveSessionRow {
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub branch: String,
    pub last_seen: String,
    pub total_tokens: u64,
    pub message_count: u64,
    pub user_messages: u64,
    pub tool_results: u64,
    pub tool_errors: u64,
    pub avg_response_chars: f64,
    pub avg_response_words: f64,
    pub avg_prompt_length: f64,
    pub turns: u64,
    pub idle_gaps: u64,
    pub current_phase: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveProjectRow {
    pub project: String,
    pub total_tokens: u64,
    pub cache_efficiency: f64,
    pub sessions: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveToolRow {
    pub name: String,
    pub call_count: u64,
    pub error_count: u64,
    pub avg_latency_ms: f64,
    pub total_cost_estimate: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveEnrichmentRow {
    pub session_id: String,
    pub timestamp: String,
    pub branch: String,
    pub files_changed: u64,
    pub additions: u64,
    pub deletions: u64,
    pub staged_files: u64,
    pub unstaged_files: u64,
    pub untracked_files: u64,
    pub head_commit: String,
    pub upstream: String,
    pub last_command: String,
    pub test_total: u64,
    pub test_passed: u64,
    pub test_failed: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveBehaviorSection {
    pub overview: LiveBehaviorOverview,
    pub sessions: Vec<LiveBehaviorRow>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveBehaviorOverview {
    pub avg_search_act_ratio: f64,
    pub avg_edit_precision: f64,
    pub retry_count: u64,
    pub error_retry_count: u64,
    pub tdd_cycles: u64,
    pub write_then_edit_count: u64,
    pub burst_count: usize,
    pub idle_rapid: u64,
    pub idle_normal: u64,
    pub idle_thinking: u64,
    pub idle_away: u64,
    pub subagent_count: u64,
    pub phase_counts: Vec<LiveCountRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveBehaviorRow {
    pub session_id: String,
    pub current_phase: String,
    pub search_act_ratio: f64,
    pub exploration_breadth: usize,
    pub edit_precision: f64,
    pub retries: u64,
    pub tree_depth: u32,
    pub branch_count: u32,
    pub tdd_cycles: u64,
    pub subagents: u64,
    pub last_test_failed: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveFilesSection {
    pub avg_path_depth: f64,
    pub top_files: Vec<LiveFileRow>,
    pub extensions: Vec<LiveCountRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveFileRow {
    pub path: String,
    pub reads: u64,
    pub writes: u64,
    pub edits: u64,
    pub greps: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveBashSection {
    pub categories: Vec<LiveCountRow>,
    pub git_subcommands: Vec<LiveCountRow>,
    pub total_commands: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveConversationSection {
    pub totals: LiveConversationTotals,
    pub sessions: Vec<LiveConversationRow>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveConversationTotals {
    pub turn_count: u64,
    pub question_count: u64,
    pub directive_count: u64,
    pub compaction_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveConversationRow {
    pub session_id: String,
    pub project: String,
    pub avg_prompt_length: f64,
    pub avg_response_chars: f64,
    pub avg_response_words: f64,
    pub turns: u64,
    pub idle_gaps: u64,
    pub question_count: u64,
    pub directive_count: u64,
    pub compactions: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveCostSection {
    pub estimated_total: f64,
    pub burn_rate_per_minute: f64,
    pub token_waste_events: u64,
    pub token_waste_tokens: u64,
    pub avg_cache_efficiency: f64,
    pub cost_per_tool: Vec<LiveCostToolRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveCostToolRow {
    pub tool: String,
    pub cost: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveChainsSection {
    pub cooccurrences: Vec<LivePairCountRow>,
    pub session_phase_paths: Vec<LivePhasePathRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LivePairCountRow {
    pub left: String,
    pub right: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LivePhasePathRow {
    pub session_id: String,
    pub phases: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveCountRow {
    pub label: String,
    pub count: u64,
}

pub fn build_snapshot(state: &MetricsState, settings: &Settings) -> LiveSnapshot {
    let summary = LiveSummary {
        input_tokens: state.total_input,
        output_tokens: state.total_output,
        reasoning_tokens: state.total_reasoning_output,
        cached_input_tokens: state.total_cache_read,
        total_tokens: state.total_input
            + state.total_output
            + state.total_reasoning_output
            + state.total_cache_creation
            + state.total_cache_read,
        total_messages: state.total_messages,
        active_sessions: state.active_session_count(settings),
        tracked_tools: state.tools.len(),
        projects: state.projects.len(),
        branches: state.branches.len(),
        estimated_cost: state.estimated_cost(settings),
        burn_rate_per_minute: state.burn_rate_per_minute(settings),
        as_of: chrono::Local::now().to_rfc3339(),
        latest_activity: state
            .last_updated
            .map(|value| value.to_rfc3339())
            .unwrap_or_default(),
    };

    let sessions = state
        .sessions_sorted()
        .into_iter()
        .take(10)
        .map(|session| {
            let behavior = state.session_behaviors.get(
                state.sessions
                    .iter()
                    .find(|(_, item)| std::ptr::eq(*item, session))
                    .map(|(id, _)| id.as_str())
                    .unwrap_or(""),
            );
            LiveSessionRow {
                session_id: state
                    .sessions
                    .iter()
                    .find(|(_, item)| std::ptr::eq(*item, session))
                    .map(|(id, _)| id.clone())
                    .unwrap_or_default(),
                project: session.project.clone(),
                model: session.model.clone(),
                branch: session.branch.clone(),
                last_seen: session.last_seen.to_rfc3339(),
                total_tokens: session.total_tokens(),
                message_count: session.message_count,
                user_messages: session.user_message_count,
                tool_results: session.tool_result_count,
                tool_errors: session.tool_error_count,
                avg_response_chars: session.avg_response_chars(),
                avg_response_words: session.avg_response_words(),
                avg_prompt_length: behavior.map(|item| item.avg_prompt_length()).unwrap_or(0.0),
                turns: session.turn_count,
                idle_gaps: session.idle_gap_count,
                current_phase: behavior
                    .map(|item| phase_label(item.current_phase))
                    .unwrap_or_else(|| "Unknown".to_string()),
            }
        })
        .collect();

    let projects = state
        .projects_sorted()
        .into_iter()
        .take(8)
        .map(|project| LiveProjectRow {
            project: project.name.clone(),
            total_tokens: project.total_tokens(),
            cache_efficiency: project.cache_efficiency(),
            sessions: project.session_count as usize,
        })
        .collect();

    let tools = state
        .tools_sorted()
        .into_iter()
        .take(10)
        .map(|(name, count)| {
            let latency = state.tool_latencies.get(name.as_str());
            LiveToolRow {
                name: name.clone(),
                call_count: *count,
                error_count: latency.map(|value| value.error_count).unwrap_or(0),
                avg_latency_ms: latency.map(|value| value.avg_ms()).unwrap_or(0.0),
                total_cost_estimate: state.cost_intel.cost_per_tool.get(name.as_str()).copied().unwrap_or(0.0),
            }
        })
        .collect();

    let mut enrichment: Vec<_> = state
        .enrichment_snapshots
        .values()
        .cloned()
        .collect();
    enrichment.sort_by_key(|item| Reverse(item.timestamp));
    let enrichment = enrichment
        .into_iter()
        .take(10)
        .map(|item| LiveEnrichmentRow {
            session_id: item.session_id,
            timestamp: item.timestamp.to_rfc3339(),
            branch: item.branch.unwrap_or_default(),
            files_changed: item.repo_files_changed.unwrap_or(0),
            additions: item.repo_additions.unwrap_or(0),
            deletions: item.repo_deletions.unwrap_or(0),
            staged_files: item.repo_staged_files.unwrap_or(0),
            unstaged_files: item.repo_unstaged_files.unwrap_or(0),
            untracked_files: item.repo_untracked_files.unwrap_or(0),
            head_commit: item.head_commit_short.unwrap_or_default(),
            upstream: item.upstream_name.unwrap_or_default(),
            last_command: item.last_command.unwrap_or_default(),
            test_total: item.test_total.unwrap_or(0),
            test_passed: item.test_passed.unwrap_or(0),
            test_failed: item.test_failed.unwrap_or(0),
        })
        .collect();

    let behavior = build_behavior_section(state);
    let files = build_files_section(state);
    let bash = build_bash_section(state);
    let conversation = build_conversation_section(state);
    let cost = build_cost_section(state, settings);
    let chains = build_chains_section(state);

    LiveSnapshot {
        summary,
        sessions,
        projects,
        tools,
        enrichment,
        behavior,
        files,
        bash,
        conversation,
        cost,
        chains,
    }
}

fn build_behavior_section(state: &MetricsState) -> LiveBehaviorSection {
    let mut ratios = Vec::new();
    let mut precisions = Vec::new();
    let mut retry_count = 0;
    let mut error_retry_count = 0;
    let mut tdd_cycles = 0;
    let mut write_then_edit = 0;
    let mut subagents = 0;
    let mut phase_counts: HashMap<String, u64> = HashMap::new();
    let mut rows = Vec::new();

    for (session_id, behavior) in &state.session_behaviors {
        ratios.push(behavior.search_act_ratio());
        if behavior.edit_op_count > 0 {
            precisions.push(behavior.edit_precision());
        }
        retry_count += behavior.retry_count;
        error_retry_count += behavior.error_retry_count;
        tdd_cycles += behavior.tdd_cycle_count;
        write_then_edit += behavior.write_then_edit_count;
        subagents += behavior.subagent_count;
        *phase_counts
            .entry(phase_label(behavior.current_phase))
            .or_insert(0) += 1;

        rows.push(LiveBehaviorRow {
            session_id: session_id.clone(),
            current_phase: phase_label(behavior.current_phase),
            search_act_ratio: behavior.search_act_ratio(),
            exploration_breadth: behavior.exploration_breadth(),
            edit_precision: behavior.edit_precision(),
            retries: behavior.retry_count,
            tree_depth: behavior.max_tree_depth,
            branch_count: behavior.branch_count,
            tdd_cycles: behavior.tdd_cycle_count,
            subagents: behavior.subagent_count,
            last_test_failed: behavior.last_test_failed.unwrap_or(0),
        });
    }

    rows.sort_by_key(|item| Reverse(item.retries));

    LiveBehaviorSection {
        overview: LiveBehaviorOverview {
            avg_search_act_ratio: average(&ratios),
            avg_edit_precision: average(&precisions),
            retry_count,
            error_retry_count,
            tdd_cycles,
            write_then_edit_count: write_then_edit,
            burst_count: state.temporal.bursts.len(),
            idle_rapid: state.temporal.idle_gap_buckets.rapid,
            idle_normal: state.temporal.idle_gap_buckets.normal,
            idle_thinking: state.temporal.idle_gap_buckets.thinking,
            idle_away: state.temporal.idle_gap_buckets.away,
            subagent_count: subagents,
            phase_counts: sorted_counts(phase_counts),
        },
        sessions: rows.into_iter().take(10).collect(),
    }
}

fn build_files_section(state: &MetricsState) -> LiveFilesSection {
    let mut top_files: Vec<_> = state.file_intel.global_file_touches.iter().collect();
    top_files.sort_by_key(|(_, item)| Reverse(item.read_count + item.write_count + item.edit_count + item.grep_count));

    let mut extensions: Vec<_> = state.file_intel.extension_counts.iter().collect();
    extensions.sort_by_key(|(_, count)| Reverse(**count));

    LiveFilesSection {
        avg_path_depth: state.file_intel.avg_path_depth(),
        top_files: top_files
            .into_iter()
            .take(12)
            .map(|(path, touch)| LiveFileRow {
                path: path.clone(),
                reads: touch.read_count,
                writes: touch.write_count,
                edits: touch.edit_count,
                greps: touch.grep_count,
            })
            .collect(),
        extensions: extensions
            .into_iter()
            .take(10)
            .map(|(ext, count)| LiveCountRow {
                label: ext.clone(),
                count: *count,
            })
            .collect(),
    }
}

fn build_bash_section(state: &MetricsState) -> LiveBashSection {
    let mut categories: HashMap<String, u64> = HashMap::new();
    let mut git_subcommands: HashMap<String, u64> = HashMap::new();
    let mut total_commands = 0;

    for behavior in state.session_behaviors.values() {
        total_commands += behavior.total_bash_commands;
        for (category, count) in &behavior.bash_categories {
            *categories.entry(bash_label(*category)).or_insert(0) += count;
        }
        for (subcommand, count) in &behavior.git_sub_counts {
            *git_subcommands.entry(git_label(*subcommand)).or_insert(0) += count;
        }
    }

    LiveBashSection {
        categories: sorted_counts(categories),
        git_subcommands: sorted_counts(git_subcommands),
        total_commands,
    }
}

fn build_conversation_section(state: &MetricsState) -> LiveConversationSection {
    let mut totals = LiveConversationTotals::default();
    let mut rows = Vec::new();

    for (session_id, session) in &state.sessions {
        let behavior = state.session_behaviors.get(session_id);
        totals.turn_count += session.turn_count;
        totals.question_count += behavior.map(|item| item.question_count).unwrap_or(0);
        totals.directive_count += behavior.map(|item| item.directive_count).unwrap_or(0);
        totals.compaction_count += behavior.map(|item| item.compaction_count).unwrap_or(0);

        rows.push(LiveConversationRow {
            session_id: session_id.clone(),
            project: session.project.clone(),
            avg_prompt_length: behavior.map(|item| item.avg_prompt_length()).unwrap_or(0.0),
            avg_response_chars: session.avg_response_chars(),
            avg_response_words: session.avg_response_words(),
            turns: session.turn_count,
            idle_gaps: session.idle_gap_count,
            question_count: behavior.map(|item| item.question_count).unwrap_or(0),
            directive_count: behavior.map(|item| item.directive_count).unwrap_or(0),
            compactions: behavior.map(|item| item.compaction_count).unwrap_or(0),
        });
    }

    rows.sort_by_key(|item| Reverse(item.turns));

    LiveConversationSection {
        totals,
        sessions: rows.into_iter().take(10).collect(),
    }
}

fn build_cost_section(state: &MetricsState, settings: &Settings) -> LiveCostSection {
    let mut cost_per_tool: Vec<_> = state.cost_intel.cost_per_tool.iter().collect();
    cost_per_tool.sort_by(|left, right| right.1.partial_cmp(left.1).unwrap_or(std::cmp::Ordering::Equal));

    let avg_cache_efficiency = if state.cost_intel.cache_efficiency_samples.is_empty() {
        0.0
    } else {
        state
            .cost_intel
            .cache_efficiency_samples
            .iter()
            .map(|(_, value)| *value)
            .sum::<f64>()
            / state.cost_intel.cache_efficiency_samples.len() as f64
    };

    LiveCostSection {
        estimated_total: state.estimated_cost(settings),
        burn_rate_per_minute: state.burn_rate_per_minute(settings),
        token_waste_events: state.cost_intel.token_waste_events,
        token_waste_tokens: state.cost_intel.token_waste_tokens,
        avg_cache_efficiency,
        cost_per_tool: cost_per_tool
            .into_iter()
            .take(10)
            .map(|(tool, cost)| LiveCostToolRow {
                tool: tool.clone(),
                cost: *cost,
            })
            .collect(),
    }
}

fn build_chains_section(state: &MetricsState) -> LiveChainsSection {
    let mut cooccurrence: HashMap<(String, String), u64> = HashMap::new();
    let mut phase_paths = Vec::new();

    for (session_id, behavior) in &state.session_behaviors {
        for ((left, right), count) in &behavior.tool_cooccurrence {
            *cooccurrence
                .entry((left.clone(), right.clone()))
                .or_insert(0) += *count;
        }

        let phases = if behavior.phase_transitions.is_empty() {
            phase_label(behavior.current_phase)
        } else {
            behavior
                .phase_transitions
                .iter()
                .map(|(_, phase)| phase_label(*phase))
                .collect::<Vec<_>>()
                .join(" -> ")
        };
        phase_paths.push(LivePhasePathRow {
            session_id: session_id.clone(),
            phases,
        });
    }

    let mut cooccurrences: Vec<_> = cooccurrence.into_iter().collect();
    cooccurrences.sort_by_key(|(_, count)| Reverse(*count));

    phase_paths.sort_by(|left, right| left.session_id.cmp(&right.session_id));

    LiveChainsSection {
        cooccurrences: cooccurrences
            .into_iter()
            .take(12)
            .map(|((left, right), count)| LivePairCountRow { left, right, count })
            .collect(),
        session_phase_paths: phase_paths,
    }
}

fn average(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

fn sorted_counts(map: HashMap<String, u64>) -> Vec<LiveCountRow> {
    let mut rows: Vec<_> = map.into_iter().collect();
    rows.sort_by_key(|(_, count)| Reverse(*count));
    rows.into_iter()
        .map(|(label, count)| LiveCountRow { label, count })
        .collect()
}

fn phase_label(phase: SessionPhase) -> String {
    match phase {
        SessionPhase::Unknown => "Unknown",
        SessionPhase::Explore => "Explore",
        SessionPhase::Plan => "Plan",
        SessionPhase::Implement => "Implement",
        SessionPhase::Verify => "Verify",
    }
    .to_string()
}

fn bash_label(category: BashCategory) -> String {
    format!("{category:?}")
}

fn git_label(subcommand: GitSubCommand) -> String {
    format!("{subcommand:?}")
}

pub fn snapshot_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".config/codex-usage-monitor/live-snapshot.json")
}

pub fn write_snapshot(snapshot: &LiveSnapshot) -> Result<(), String> {
    let path = snapshot_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp_path = path.with_extension("json.tmp");
    let payload = serde_json::to_vec_pretty(snapshot).map_err(|error| error.to_string())?;
    std::fs::write(&temp_path, payload).map_err(|error| error.to_string())?;
    std::fs::rename(&temp_path, &path).map_err(|error| error.to_string())?;
    Ok(())
}
