// NOTE: Tunable values (thresholds, pricing, window size) have moved to
// `settings::Settings` which persists to ~/.config/codex-usage-monitor/settings.json.
// Only path constants remain here.

/// Subdirectory under home where Codex stores session JSONL files.
pub const CODEX_SESSIONS_REL: &str = ".codex/sessions";

/// Relative path under home for the SQLite database.
pub const DB_REL_PATH: &str = ".config/codex-usage-monitor/usage.db";
