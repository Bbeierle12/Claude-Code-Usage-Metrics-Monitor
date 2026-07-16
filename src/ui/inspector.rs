use eframe::egui::{self, Color32};

use crate::settings::Settings;
use crate::types::{format_tokens, EnrichmentSnapshot, MetricsState};

pub fn render(ui: &mut egui::Ui, state: &MetricsState, settings: &Settings) {
    let mut sessions: Vec<_> = state.sessions.iter().collect();
    sessions.sort_by_key(|(_, session)| std::cmp::Reverse(session.last_seen));

    let now = chrono::Utc::now();
    let active: Vec<_> = sessions
        .into_iter()
        .filter(|(_, session)| session.is_active(now, settings.active_session_threshold_minutes))
        .collect();

    if active.is_empty() {
        return;
    }

    ui.horizontal(|ui| {
        ui.strong(format!("Active Session Inspector ({})", active.len()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let history_points: usize = active
                .iter()
                .map(|(id, _)| state.enrichment_history.get(*id).map_or(0, |items| items.len()))
                .sum();
            ui.colored_label(
                Color32::from_rgb(160, 160, 160),
                format!("{} provenance snapshots", history_points),
            );
        });
    });
    ui.add_space(4.0);

    for (session_id, session) in active.into_iter().take(4) {
        let snapshot = state.enrichment_snapshots.get(session_id);
        let history = state.enrichment_history.get(session_id);
        let behavior = state.session_behaviors.get(session_id);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(&session.project);
                ui.label("·");
                ui.colored_label(model_color(&session.model), &session.model);
                ui.label("·");
                ui.label(format!("session {}", short_id(session_id)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.colored_label(
                        Color32::from_rgb(120, 210, 140),
                        format!("last seen {}", session.last_seen.format("%H:%M:%S")),
                    );
                });
            });

            ui.add_space(6.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    section_heading(ui, "Raw Codex");
                    metric_line(
                        ui,
                        "Messages",
                        &session.message_count.to_string(),
                        Color32::from_rgb(100, 180, 255),
                    );
                    metric_line(
                        ui,
                        "Total tokens",
                        &format_tokens(session.total_tokens()),
                        Color32::from_rgb(180, 130, 255),
                    );
                    metric_line(
                        ui,
                        "Cached input",
                        &format_tokens(session.cache_read_tokens),
                        Color32::from_rgb(120, 200, 210),
                    );
                    metric_line(
                        ui,
                        "Reasoning output",
                        &format_tokens(session.reasoning_output_tokens),
                        Color32::from_rgb(220, 180, 120),
                    );
                    metric_line(
                        ui,
                        "Turns",
                        &session.turn_count.to_string(),
                        Color32::from_rgb(160, 160, 160),
                    );
                });

                cols[1].vertical(|ui| {
                    section_heading(ui, "Recovered Local");
                    if let Some(snapshot) = snapshot {
                        metric_line(
                            ui,
                            "Branch",
                            snapshot.branch.as_deref().unwrap_or("-"),
                            Color32::from_rgb(100, 220, 180),
                        );
                        let dirty = snapshot.repo_files_changed.unwrap_or(0);
                        metric_line(
                            ui,
                            "Dirty files",
                            &dirty.to_string(),
                            Color32::from_rgb(255, 200, 90),
                        );
                        metric_line(
                            ui,
                            "Staged / Unstaged / Untracked",
                            &format!(
                                "{} / {} / {}",
                                snapshot.repo_staged_files.unwrap_or(0),
                                snapshot.repo_unstaged_files.unwrap_or(0),
                                snapshot.repo_untracked_files.unwrap_or(0)
                            ),
                            Color32::from_rgb(180, 180, 180),
                        );
                        metric_line(
                            ui,
                            "Diff + / -",
                            &format!(
                                "{} / {}",
                                snapshot.repo_additions.unwrap_or(0),
                                snapshot.repo_deletions.unwrap_or(0)
                            ),
                            Color32::from_rgb(180, 180, 180),
                        );
                        if let Some(commit) = snapshot.head_commit_short.as_deref() {
                            metric_line(
                                ui,
                                "HEAD",
                                commit,
                                Color32::from_rgb(180, 180, 180),
                            );
                        }
                        if let Some(upstream) = snapshot.upstream_name.as_deref() {
                            metric_line(
                                ui,
                                "Upstream",
                                &format!(
                                    "{} (ahead {} / behind {})",
                                    upstream,
                                    snapshot.upstream_ahead.unwrap_or(0),
                                    snapshot.upstream_behind.unwrap_or(0)
                                ),
                                Color32::from_rgb(180, 180, 180),
                            );
                        }
                        if let Some(cmd) = snapshot.last_command.as_deref() {
                            metric_line(
                                ui,
                                "Last command",
                                &truncate(cmd, 52),
                                Color32::from_rgb(140, 210, 255),
                            );
                        }
                        if let Some(total) = snapshot.test_total {
                            metric_line(
                                ui,
                                "Tests",
                                &format!(
                                    "{} passed / {} failed / {} total",
                                    snapshot.test_passed.unwrap_or(0),
                                    snapshot.test_failed.unwrap_or(0),
                                    total
                                ),
                                if snapshot.test_failed.unwrap_or(0) > 0 {
                                    Color32::from_rgb(255, 120, 120)
                                } else {
                                    Color32::from_rgb(120, 210, 140)
                                },
                            );
                        }
                    } else {
                        ui.colored_label(Color32::from_rgb(120, 120, 120), "No enrichment yet");
                    }
                });
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                pill(ui, "Raw", "Codex JSONL", Color32::from_rgb(100, 180, 255));
                pill(ui, "Recovered", "local_enricher", Color32::from_rgb(100, 220, 180));
                if let Some(behavior) = behavior {
                    pill(
                        ui,
                        "Retries",
                        &behavior.retry_count.to_string(),
                        Color32::from_rgb(200, 170, 90),
                    );
                    pill(
                        ui,
                        "Test runs",
                        &behavior.test_runs.to_string(),
                        Color32::from_rgb(200, 170, 90),
                    );
                    pill(
                        ui,
                        "Tool seqs",
                        &behavior.tool_sequences.len().to_string(),
                        Color32::from_rgb(200, 170, 90),
                    );
                }
            });

            if let Some(history) = history {
                ui.add_space(6.0);
                section_heading(ui, "Provenance Timeline");
                draw_history_strip(ui, history);
                ui.add_space(4.0);
                for snapshot in history.iter().rev().take(4) {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            Color32::from_rgb(160, 160, 160),
                            snapshot.timestamp.format("%H:%M:%S").to_string(),
                        );
                        if let Some(branch) = snapshot.branch.as_deref() {
                            ui.label(format!("branch {}", branch));
                        }
                        if let Some(files) = snapshot.repo_files_changed {
                            ui.label(format!(
                                "dirty {} (+{} / -{})",
                                files,
                                snapshot.repo_additions.unwrap_or(0),
                                snapshot.repo_deletions.unwrap_or(0)
                            ));
                        }
                        if let Some(total) = snapshot.test_total {
                            ui.label(format!(
                                "tests {} / {}",
                                total.saturating_sub(snapshot.test_failed.unwrap_or(0)),
                                total
                            ));
                        }
                        if let Some(cmd) = snapshot.last_command.as_deref() {
                            ui.label(truncate(cmd, 36));
                        }
                    });
                }
            }
        });

        ui.add_space(8.0);
    }
}

fn section_heading(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(Color32::from_rgb(180, 180, 180), text);
}

fn metric_line(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.colored_label(color, value);
        });
    });
}

fn pill(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(color, label);
                ui.label(value);
            });
        });
}

fn draw_history_strip(ui: &mut egui::Ui, history: &[EnrichmentSnapshot]) {
    let width = ui.available_width().min(360.0);
    let height = 24.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(28, 28, 34));

    if history.len() <= 1 {
        return;
    }

    let first = history.first().map(|s| s.timestamp).unwrap();
    let last = history.last().map(|s| s.timestamp).unwrap();
    let span_secs = (last - first).num_seconds().max(1) as f32;

    for snapshot in history {
        let x = rect.left()
            + ((snapshot.timestamp - first).num_seconds() as f32 / span_secs) * rect.width();
        let severity = if snapshot.test_failed.unwrap_or(0) > 0 {
            Color32::from_rgb(255, 120, 120)
        } else if snapshot.repo_files_changed.unwrap_or(0) > 0 {
            Color32::from_rgb(255, 200, 90)
        } else {
            Color32::from_rgb(100, 220, 180)
        };
        painter.circle_filled(egui::pos2(x, rect.center().y), 4.0, severity);
    }
}

fn model_color(model: &str) -> Color32 {
    if model.contains("nano") {
        Color32::from_rgb(100, 220, 180)
    } else if model.contains("mini") {
        Color32::from_rgb(100, 180, 255)
    } else {
        Color32::from_rgb(180, 130, 255)
    }
}

fn short_id(session_id: &str) -> String {
    session_id.chars().take(8).collect()
}

fn truncate(text: &str, max_len: usize) -> String {
    if text.len() <= max_len {
        return text.to_string();
    }
    let mut end = max_len;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &text[..end])
}
