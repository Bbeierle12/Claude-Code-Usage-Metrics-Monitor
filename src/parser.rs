use crate::types::{MessageRecord, MessageType, SubagentSpawn, ToolInputDetails, ToolOutputDetails};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ParseContext {
    pub session_id: String,
    pub cwd: String,
    pub model: String,
}

impl ParseContext {
    pub fn for_path(path: &Path) -> Self {
        Self {
            session_id: derive_session_id_from_path(path).unwrap_or_default(),
            cwd: String::new(),
            model: String::new(),
        }
    }

    fn session_id(&self) -> Option<&str> {
        if self.session_id.is_empty() {
            None
        } else {
            Some(&self.session_id)
        }
    }

    fn cwd<'a>(&'a self, v: &'a Value) -> String {
        v.get("cwd")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| (!self.cwd.is_empty()).then(|| self.cwd.clone()))
            .unwrap_or_else(|| "unknown".to_string())
    }

    fn model<'a>(&'a self, explicit: Option<&'a str>) -> String {
        explicit
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| (!self.model.is_empty()).then(|| self.model.clone()))
            .unwrap_or_else(|| "unknown".to_string())
    }
}

pub fn parse_line_with_context(line: &str, ctx: &mut ParseContext) -> Option<MessageRecord> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }

    let v: Value = serde_json::from_str(line).ok()?;
    let line_type = v.get("type")?.as_str()?;

    match line_type {
        "session_meta" => {
            let payload = v.get("payload")?;
            if let Some(id) = payload.get("id").and_then(Value::as_str) {
                ctx.session_id = id.to_string();
            }
            if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
                ctx.cwd = cwd.to_string();
            }
            None
        }
        "turn_context" => {
            let payload = v.get("payload")?;
            if let Some(cwd) = payload.get("cwd").and_then(Value::as_str) {
                ctx.cwd = cwd.to_string();
            }
            if let Some(model) = payload.get("model").and_then(Value::as_str) {
                ctx.model = model.to_string();
            }
            None
        }
        "event_msg" => parse_event_msg(&v, ctx),
        "response_item" => parse_response_item(&v, ctx),
        "compacted" => None,
        _ => None,
    }
}

#[allow(dead_code)]
pub fn parse_buffer(buf: &str) -> Vec<MessageRecord> {
    let mut ctx = ParseContext::default();
    buf.lines()
        .filter_map(|line| parse_line_with_context(line, &mut ctx))
        .collect()
}

fn parse_event_msg(v: &Value, ctx: &mut ParseContext) -> Option<MessageRecord> {
    let payload = v.get("payload")?;
    let event_type = payload.get("type")?.as_str()?;
    let timestamp: DateTime<Utc> = v.get("timestamp")?.as_str()?.parse().ok()?;
    let session_id = ctx.session_id()?.to_string();
    let cwd = ctx.cwd(payload);

    match event_type {
        "user_message" => {
            let message = payload.get("message")?;
            let (text_length, text_word_count) = extract_text_stats(message);
            Some(MessageRecord {
                session_id,
                timestamp,
                cwd,
                model: ctx.model(None),
                input_tokens: 0,
                output_tokens: 0,
                reasoning_output_tokens: 0,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
                tool_names: Vec::new(),
                git_branch: String::new(),
                counts_as_message: true,
                message_type: MessageType::UserPrompt,
                uuid: payload
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                parent_uuid: String::new(),
                text_length,
                text_word_count,
                tool_use_ids: Vec::new(),
                is_tool_error: None,
                tool_input_details: None,
                tool_output_details: None,
            })
        }
        "agent_message" => {
            let message = payload.get("message")?;
            let (text_length, text_word_count) = extract_text_stats(message);
            Some(MessageRecord {
                session_id,
                timestamp,
                cwd,
                model: ctx.model(None),
                input_tokens: 0,
                output_tokens: 0,
                reasoning_output_tokens: 0,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
                tool_names: Vec::new(),
                git_branch: String::new(),
                counts_as_message: true,
                message_type: MessageType::Assistant,
                uuid: payload
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                parent_uuid: String::new(),
                text_length,
                text_word_count,
                tool_use_ids: Vec::new(),
                is_tool_error: None,
                tool_input_details: None,
                tool_output_details: None,
            })
        }
        "token_count" => {
            let info = payload.get("info")?;
            let usage = info
                .get("last_token_usage")
                .or_else(|| info.get("total_token_usage"))?;

            Some(MessageRecord {
                session_id,
                timestamp,
                cwd,
                model: ctx.model(
                    info.get("model")
                        .and_then(Value::as_str)
                        .or_else(|| payload.get("model").and_then(Value::as_str)),
                ),
                input_tokens: usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
                output_tokens: usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0),
                reasoning_output_tokens: usage
                    .get("reasoning_output_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                cache_creation_tokens: 0,
                cache_read_tokens: usage
                    .get("cached_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                tool_names: Vec::new(),
                git_branch: String::new(),
                counts_as_message: false,
                message_type: MessageType::Assistant,
                uuid: payload
                    .get("turn_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                parent_uuid: String::new(),
                text_length: 0,
                text_word_count: 0,
                tool_use_ids: Vec::new(),
                is_tool_error: None,
                tool_input_details: None,
                tool_output_details: None,
            })
        }
        _ => None,
    }
}

fn parse_response_item(v: &Value, ctx: &mut ParseContext) -> Option<MessageRecord> {
    let payload = v.get("payload")?;
    let response_type = payload.get("type")?.as_str()?;
    let timestamp: DateTime<Utc> = v.get("timestamp")?.as_str()?.parse().ok()?;
    let session_id = ctx.session_id()?.to_string();
    let cwd = ctx.cwd(payload);

    match response_type {
        "function_call" => parse_tool_call(
            payload,
            ctx,
            session_id,
            cwd,
            timestamp,
            payload.get("arguments").cloned(),
        ),
        "custom_tool_call" => parse_tool_call(
            payload,
            ctx,
            session_id,
            cwd,
            timestamp,
            payload.get("input").cloned(),
        ),
        "web_search_call" => parse_web_search_call(payload, ctx, session_id, cwd, timestamp),
        "function_call_output" | "custom_tool_call_output" => {
            parse_tool_result(payload, ctx, session_id, cwd, timestamp)
        }
        "message" | "reasoning" => None,
        _ => None,
    }
}

fn parse_tool_call(
    payload: &Value,
    ctx: &ParseContext,
    session_id: String,
    cwd: String,
    timestamp: DateTime<Utc>,
    raw_input: Option<Value>,
) -> Option<MessageRecord> {
    let tool_name = payload.get("name")?.as_str()?.to_string();
    let call_id = payload
        .get("call_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let parsed_input = parse_tool_input_value(&tool_name, raw_input.as_ref());

    Some(MessageRecord {
        session_id,
        timestamp,
        cwd,
        model: ctx.model(None),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_output_tokens: 0,
        cache_creation_tokens: 0,
        cache_read_tokens: 0,
        tool_names: vec![tool_name],
        git_branch: String::new(),
        counts_as_message: false,
        message_type: MessageType::Assistant,
        uuid: call_id.clone(),
        parent_uuid: String::new(),
        text_length: 0,
        text_word_count: 0,
        tool_use_ids: (!call_id.is_empty()).then_some(call_id).into_iter().collect(),
        is_tool_error: None,
        tool_input_details: parsed_input,
        tool_output_details: None,
    })
}

fn parse_web_search_call(
    payload: &Value,
    ctx: &ParseContext,
    session_id: String,
    cwd: String,
    timestamp: DateTime<Utc>,
) -> Option<MessageRecord> {
    let call_id = payload
        .get("call_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut details = ToolInputDetails::default();
    if let Some(query) = payload.get("query").and_then(Value::as_str) {
        details.web_queries.push(query.to_string());
    }

    Some(MessageRecord {
        session_id,
        timestamp,
        cwd,
        model: ctx.model(None),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_output_tokens: 0,
        cache_creation_tokens: 0,
        cache_read_tokens: 0,
        tool_names: vec!["web_search".to_string()],
        git_branch: String::new(),
        counts_as_message: false,
        message_type: MessageType::Assistant,
        uuid: call_id.clone(),
        parent_uuid: String::new(),
        text_length: 0,
        text_word_count: 0,
        tool_use_ids: (!call_id.is_empty()).then_some(call_id).into_iter().collect(),
        is_tool_error: None,
        tool_input_details: Some(details),
        tool_output_details: None,
    })
}

fn parse_tool_result(
    payload: &Value,
    ctx: &ParseContext,
    session_id: String,
    cwd: String,
    timestamp: DateTime<Utc>,
) -> Option<MessageRecord> {
    let call_id = payload
        .get("call_id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let output = payload.get("output")?;
    let output_details = extract_tool_output(output);
    let output_text = serde_json::to_string(output).unwrap_or_default();

    Some(MessageRecord {
        session_id,
        timestamp,
        cwd,
        model: ctx.model(None),
        input_tokens: 0,
        output_tokens: 0,
        reasoning_output_tokens: 0,
        cache_creation_tokens: 0,
        cache_read_tokens: 0,
        tool_names: Vec::new(),
        git_branch: String::new(),
        counts_as_message: false,
        message_type: MessageType::ToolResult,
        uuid: call_id.clone(),
        parent_uuid: String::new(),
        text_length: output_text.len() as u64,
        text_word_count: output_text.split_whitespace().count() as u64,
        tool_use_ids: (!call_id.is_empty()).then_some(call_id).into_iter().collect(),
        is_tool_error: output_details
            .as_ref()
            .and_then(|details| details.bash_return_code)
            .map(|code| code != 0),
        tool_input_details: None,
        tool_output_details: output_details,
    })
}

fn parse_tool_input_value(tool_name: &str, raw_input: Option<&Value>) -> Option<ToolInputDetails> {
    let raw_input = raw_input?;
    let input_value = normalize_tool_input(raw_input);
    let input_value = input_value.as_ref()?;

    let mut details = ToolInputDetails::default();
    extract_tool_input(tool_name, input_value, &mut details);
    has_tool_input_details(&details).then_some(details)
}

fn normalize_tool_input(raw_input: &Value) -> Option<Value> {
    if raw_input.is_object() || raw_input.is_array() {
        return Some(raw_input.clone());
    }

    let text = raw_input.as_str()?;
    serde_json::from_str(text)
        .ok()
        .or_else(|| Some(Value::String(text.to_string())))
}

fn has_tool_input_details(details: &ToolInputDetails) -> bool {
    !details.bash_commands.is_empty()
        || !details.file_paths.is_empty()
        || !details.edit_sizes.is_empty()
        || !details.search_patterns.is_empty()
        || !details.urls.is_empty()
        || !details.web_queries.is_empty()
        || !details.subagent_spawns.is_empty()
        || !details.todo_snapshots.is_empty()
}

fn extract_tool_input(tool_name: &str, input: &Value, details: &mut ToolInputDetails) {
    match tool_name {
        "exec_command" | "write_stdin" => {
            if let Some(cmd) = input.get("cmd").and_then(Value::as_str) {
                details.bash_commands.push(cmd.to_string());
            }
        }
        "apply_patch" => {
            if let Some(patch) = input.as_str() {
                for line in patch.lines() {
                    let prefix = ["*** Update File: ", "*** Add File: ", "*** Delete File: ", "*** Move to: "];
                    for p in prefix {
                        if let Some(path) = line.strip_prefix(p) {
                            details.file_paths.push((path.to_string(), "apply_patch".to_string()));
                        }
                    }
                }
            }
        }
        "update_plan" => {
            if let Ok(json) = serde_json::to_string(input) {
                details.todo_snapshots.push(json);
            }
        }
        "spawn_agent" => {
            let subagent_type = input
                .get("agent_type")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string();
            let description = input
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            details.subagent_spawns.push(SubagentSpawn {
                subagent_type,
                description,
                model: None,
            });
        }
        "open" | "click" | "find" => {
            if let Some(ref_id) = input.get("ref_id").and_then(Value::as_str) {
                details.urls.push(ref_id.to_string());
            }
        }
        "search_query" | "image_query" => {
            if let Some(q) = input.get("q").and_then(Value::as_str) {
                details.web_queries.push(q.to_string());
            }
        }
        "view_image" => {
            if let Some(path) = input.get("path").and_then(Value::as_str) {
                details.file_paths.push((path.to_string(), "view_image".to_string()));
            }
        }
        _ => {
            if let Some(path) = input.get("path").and_then(Value::as_str) {
                details.file_paths.push((path.to_string(), tool_name.to_string()));
            }
        }
    }
}

fn extract_tool_output(output: &Value) -> Option<ToolOutputDetails> {
    let mut details = ToolOutputDetails::default();
    let mut has_data = false;

    if let Some(text) = output.as_str() {
        let truncated = truncate_to_char_boundary(text, 500);
        if !truncated.is_empty() {
            details.bash_stdout = Some(truncated.to_string());
            has_data = true;
        }
    }

    if let Some(obj) = output.as_object() {
        if let Some(stdout) = obj.get("stdout").and_then(Value::as_str) {
            let truncated = truncate_to_char_boundary(stdout, 500);
            if !truncated.is_empty() {
                details.bash_stdout = Some(truncated.to_string());
                has_data = true;
            }
        }
        if let Some(exit_code) = obj.get("exit_code").and_then(Value::as_i64) {
            details.bash_return_code = Some(exit_code as i32);
            has_data = true;
        }
        if let Some(return_code) = obj.get("returnCode").and_then(Value::as_i64) {
            details.bash_return_code = Some(return_code as i32);
            has_data = true;
        }
        if let Some(status) = obj.get("status").and_then(Value::as_str) {
            details.write_type = Some(status.to_string());
            has_data = true;
        }
    }

    has_data.then_some(details)
}

fn truncate_to_char_boundary(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        return s;
    }

    let mut end = max_len;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn extract_text_stats(content: &Value) -> (u64, u64) {
    if let Some(s) = content.as_str() {
        return (s.len() as u64, s.split_whitespace().count() as u64);
    }
    if let Some(arr) = content.as_array() {
        let mut chars: u64 = 0;
        let mut words: u64 = 0;
        for item in arr {
            if item.get("type").and_then(Value::as_str) == Some("text") {
                if let Some(txt) = item.get("text").and_then(Value::as_str) {
                    chars += txt.len() as u64;
                    words += txt.split_whitespace().count() as u64;
                }
            }
        }
        return (chars, words);
    }
    (0, 0)
}

pub fn derive_session_id_from_path(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if stem.len() < 36 {
        return None;
    }
    let candidate = &stem[stem.len() - 36..];
    candidate
        .chars()
        .all(|ch| ch.is_ascii_hexdigit() || ch == '-')
        .then(|| candidate.to_string())
}

/// Cached home directory path to avoid repeated OS calls.
fn cached_home_dir() -> &'static str {
    use std::sync::OnceLock;
    static HOME: OnceLock<String> = OnceLock::new();
    HOME.get_or_init(|| {
        dirs::home_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    })
}

/// Extract a short project name from a cwd path.
pub fn short_project_name(cwd: &str) -> String {
    let home = cached_home_dir();

    if cwd == home {
        return "~".to_string();
    }

    cwd.strip_prefix(home)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(cwd)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_path() -> PathBuf {
        PathBuf::from(
            "/tmp/rollout-2026-03-06T11-57-51-019cc4ba-52cf-7482-b16e-696cdb66193d.jsonl",
        )
    }

    #[test]
    fn derives_session_id_from_path() {
        let session_id = derive_session_id_from_path(&sample_path()).unwrap();
        assert_eq!(session_id, "019cc4ba-52cf-7482-b16e-696cdb66193d");
    }

    #[test]
    fn parses_session_meta_then_event_messages() {
        let mut ctx = ParseContext::for_path(&sample_path());

        assert!(parse_line_with_context(
            r#"{"timestamp":"2026-03-06T19:57:51Z","type":"session_meta","payload":{"id":"019cc4ba-52cf-7482-b16e-696cdb66193d","cwd":"/home/bbeierle12/project","model_provider":"openai"}}"#,
            &mut ctx,
        )
        .is_none());

        assert!(parse_line_with_context(
            r#"{"timestamp":"2026-03-06T19:57:52Z","type":"turn_context","payload":{"cwd":"/home/bbeierle12/project","model":"gpt-5.4"}}"#,
            &mut ctx,
        )
        .is_none());

        let user = parse_line_with_context(
            r#"{"timestamp":"2026-03-06T19:58:00Z","type":"event_msg","payload":{"type":"user_message","message":"Inspect this repo and summarize the current build status."}}"#,
            &mut ctx,
        )
        .unwrap();
        assert_eq!(user.message_type, MessageType::UserPrompt);
        assert_eq!(user.session_id, "019cc4ba-52cf-7482-b16e-696cdb66193d");
        assert!(user.counts_as_message);
        assert_eq!(user.model, "gpt-5.4");
        assert_eq!(user.cwd, "/home/bbeierle12/project");

        let usage = parse_line_with_context(
            r#"{"timestamp":"2026-03-06T19:58:05Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":1200,"cached_input_tokens":300,"output_tokens":220,"reasoning_output_tokens":40,"total_tokens":1460}}}}"#,
            &mut ctx,
        )
        .unwrap();
        assert_eq!(usage.message_type, MessageType::Assistant);
        assert!(!usage.counts_as_message);
        assert_eq!(usage.input_tokens, 1200);
        assert_eq!(usage.cache_read_tokens, 300);
        assert_eq!(usage.output_tokens, 220);
        assert_eq!(usage.reasoning_output_tokens, 40);
    }

    #[test]
    fn parses_function_call_and_output() {
        let mut ctx = ParseContext {
            session_id: "s1".to_string(),
            cwd: "/repo".to_string(),
            model: "gpt-5.4".to_string(),
        };

        let call = parse_line_with_context(
            r#"{"timestamp":"2026-03-06T20:00:00Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","call_id":"call_1","arguments":"{\"cmd\":\"cargo test\"}"}}"#,
            &mut ctx,
        )
        .unwrap();
        assert_eq!(call.tool_names, vec!["exec_command"]);
        assert_eq!(call.tool_use_ids, vec!["call_1"]);
        let details = call.tool_input_details.unwrap();
        assert_eq!(details.bash_commands, vec!["cargo test"]);

        let output = parse_line_with_context(
            r#"{"timestamp":"2026-03-06T20:00:05Z","type":"response_item","payload":{"type":"function_call_output","call_id":"call_1","output":{"stdout":"ok","exit_code":0}}}"#,
            &mut ctx,
        )
        .unwrap();
        assert_eq!(output.message_type, MessageType::ToolResult);
        assert_eq!(output.tool_use_ids, vec!["call_1"]);
        assert_eq!(output.is_tool_error, Some(false));
        assert_eq!(
            output.tool_output_details.unwrap().bash_return_code,
            Some(0)
        );
    }

    #[test]
    fn parses_custom_apply_patch_call() {
        let mut ctx = ParseContext {
            session_id: "s1".to_string(),
            cwd: "/repo".to_string(),
            model: "gpt-5.4".to_string(),
        };
        let patch = "*** Begin Patch\n*** Update File: src/main.rs\n+fn main() {}\n*** End Patch";
        let line = format!(
            r#"{{"timestamp":"2026-03-06T20:00:00Z","type":"response_item","payload":{{"type":"custom_tool_call","name":"apply_patch","call_id":"patch_1","input":{}}}}}"#,
            serde_json::to_string(patch).unwrap()
        );
        let rec = parse_line_with_context(&line, &mut ctx).unwrap();
        let details = rec.tool_input_details.unwrap();
        assert_eq!(
            details.file_paths,
            vec![("src/main.rs".to_string(), "apply_patch".to_string())]
        );
    }

    #[test]
    fn short_project_name_uses_home_relative_form() {
        let home = dirs::home_dir().unwrap().to_string_lossy().to_string();
        assert_eq!(short_project_name(&home), "~");
        assert_eq!(
            short_project_name(&format!("{}/Downloads/codex-usage-monitor", home)),
            "Downloads/codex-usage-monitor"
        );
    }
}
