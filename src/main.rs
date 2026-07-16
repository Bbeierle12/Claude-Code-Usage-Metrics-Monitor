mod aggregator;
mod alerts;
mod config;
mod enrichment;
mod live_snapshot;
mod parser;
mod sidecar;
mod settings;
mod storage;
mod tray;
mod types;
mod ui;
mod watcher;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use eframe::egui;
use enrichment::Enricher;
use settings::Settings;
use types::MetricsState;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let backfill = args.iter().any(|a| a == "--backfill");
    let collector_only = args.iter().any(|a| a == "--collector");
    let tray_mode = args.iter().any(|a| a == "--tray");

    let settings = Settings::load();

    let sessions_dir = match dirs::home_dir() {
        Some(home) => home.join(config::CODEX_SESSIONS_REL),
        None => {
            eprintln!("Could not determine home directory");
            std::process::exit(1);
        }
    };

    if !sessions_dir.exists() {
        eprintln!(
            "Codex sessions directory not found: {}",
            sessions_dir.display()
        );
        eprintln!("Make sure Codex has been used at least once.");
        std::process::exit(1);
    }

    // Open SQLite database
    let db = match storage::Storage::open_default() {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Failed to open database: {}", e);
            std::process::exit(1);
        }
    };
    let db = Arc::new(Mutex::new(db));

    // Backfill: rebuild SQLite from JSONL files on startup.
    // Uses rebuild_from_records() which clears existing data per-date before inserting,
    // preventing double-counting on repeated restarts.
    {
        println!("Backfilling database from JSONL files...");
        let mut bf_tracker = watcher::FileTracker::new();
        let mut enricher = Enricher::new();
        let mut scan_results = watcher::initial_scan(&sessions_dir, &mut bf_tracker);
        let mut snapshot_accumulator = Vec::new();
        for (_, records) in &mut scan_results {
            snapshot_accumulator.extend(enricher.enrich_records(records));
        }
        let db_lock = db.lock().unwrap_or_else(|e| e.into_inner());
        let mut total_records = 0u64;
        // Collect all records for a single rebuild call per date group
        let all_records: Vec<&crate::types::MessageRecord> = scan_results
            .iter()
            .flat_map(|(_, records)| records.iter())
            .collect();
        if !all_records.is_empty() {
            // Group by date to rebuild each date atomically
            let mut by_date: std::collections::HashMap<String, Vec<&crate::types::MessageRecord>> =
                std::collections::HashMap::new();
            for rec in &all_records {
                let date = rec.timestamp.format("%Y-%m-%d").to_string();
                by_date.entry(date).or_default().push(rec);
            }
            for recs in by_date.values() {
                let owned: Vec<crate::types::MessageRecord> =
                    recs.iter().map(|r| (*r).clone()).collect();
                if let Err(e) = db_lock.rebuild_from_records(&owned) {
                    eprintln!("  Error rebuilding records: {}", e);
                }
            }
            total_records = all_records.len() as u64;
        }
        if let Ok(Some((min, max))) = db_lock.date_range() {
            println!(
                "Backfill complete: {} records, date range {} to {}",
                total_records, min, max
            );
        } else {
            println!("Backfill complete: {} records", total_records);
        }
        let _ = db_lock.persist_enrichment_snapshots(&snapshot_accumulator);
        if backfill {
            std::process::exit(0);
        }
    }

    // Shared state between watcher thread and UI
    let state = Arc::new(Mutex::new(MetricsState::default()));
    let mut sidecar_publisher = sidecar::SidecarPublisher::from_env();

    // Always build today's live state from JSONL scan (authoritative source).
    // The DB backfill above handles historical data for sparklines.
    let mut tracker = watcher::FileTracker::new();
    {
        let mut enricher = Enricher::new();
        let mut scan_results = watcher::initial_scan(&sessions_dir, &mut tracker);
        let mut snapshots = Vec::new();
        for (_, records) in &mut scan_results {
            snapshots.extend(enricher.enrich_records(records));
        }
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        for (_path, records) in &scan_results {
            s.ingest(records, &settings);
        }
        s.ingest_enrichment_snapshots(&snapshots);
        let snapshot = live_snapshot::build_snapshot(&s, &settings);
        let _ = live_snapshot::write_snapshot(&snapshot);
        if let Some(publisher) = sidecar_publisher.as_mut() {
            for (_path, records) in &scan_results {
                publisher.publish_records(records);
            }
            publisher.publish_snapshots(&snapshots);
        }
        println!(
            "Initial scan: {} sessions, {} messages, ${:.2} estimated",
            s.sessions.len(),
            s.total_messages,
            s.estimated_cost(&settings)
        );
    }

    // Channel for new records from the file watcher
    let (tx, rx) = mpsc::channel();

    // Start filesystem watcher in background
    let _watcher = watcher::start_watcher(sessions_dir, tracker, tx)
        .expect("Failed to start filesystem watcher");

    // Spawn a thread that drains the channel and updates shared state + DB
    let state_writer = Arc::clone(&state);
    let db_writer = Arc::clone(&db);
    let writer_settings = settings.clone();
    let mut sidecar_writer = sidecar_publisher;
    std::thread::spawn(move || {
        let mut enricher = Enricher::new();
        while let Ok(records) = rx.recv() {
            let mut records = records;
            let snapshots = enricher.enrich_records(&mut records);

            let mut s = state_writer.lock().unwrap_or_else(|e| e.into_inner());
            s.ingest(&records, &writer_settings);
            s.ingest_enrichment_snapshots(&snapshots);
            let snapshot = live_snapshot::build_snapshot(&s, &writer_settings);
            let _ = live_snapshot::write_snapshot(&snapshot);

            // Write-through to SQLite
            if let Ok(db_lock) = db_writer.lock() {
                let _ = db_lock.persist(&records);
                let _ = db_lock.persist_enrichment_snapshots(&snapshots);
            }

            if let Some(publisher) = sidecar_writer.as_mut() {
                publisher.publish_records(&records);
                publisher.publish_snapshots(&snapshots);
            }
        }
    });

    if collector_only {
        println!("Collector mode active: ingesting Codex sessions without opening a window.");
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }

    // Launch egui window
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([settings.window_width, settings.window_height])
            .with_title("Codex Usage Monitor"),
        ..Default::default()
    };

    // Optionally spawn system tray
    let tray_state = if tray_mode {
        println!("Starting in system tray mode...");
        Some(tray::spawn_tray())
    } else {
        None
    };

    let sessions_dir_for_ui = dirs::home_dir()
        .unwrap_or_default()
        .join(config::CODEX_SESSIONS_REL);

    eframe::run_native(
        "Codex Usage Monitor",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(UsageApp {
                state,
                db,
                date_range_selection: DateRangeSelection::Today,
                prev_date_range: DateRangeSelection::Today,
                historical_data: None,
                alert_state: alerts::AlertState::new(),
                session_detail: ui::sessions::SessionDetailState::new(sessions_dir_for_ui),
                tray_state,
                settings,
                settings_modal: None,
                cached_state: MetricsState::default(),
                last_detail_persist: std::time::Instant::now(),
                selected_tab: AnalyticsTab::Overview,
            }))
        }),
    )
}

/// Date range presets for the selector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DateRangeSelection {
    Today,
    Last7,
    Last30,
    AllTime,
}

impl DateRangeSelection {
    pub fn label(&self) -> &str {
        match self {
            Self::Today => "Today",
            Self::Last7 => "Last 7 Days",
            Self::Last30 => "Last 30 Days",
            Self::AllTime => "All Time",
        }
    }

    /// (start_date_str, end_date_str)
    pub fn date_range(&self) -> (String, String) {
        let end = storage::today_str();
        let start = match self {
            Self::Today => end.clone(),
            Self::Last7 => storage::days_ago(7),
            Self::Last30 => storage::days_ago(30),
            Self::AllTime => "2020-01-01".to_string(),
        };
        (start, end)
    }
}

/// Cached historical data for sparklines and analytics.
#[derive(Debug, Clone)]
pub struct HistoricalData {
    /// (date, total_tokens, messages) per day
    pub daily_totals: Vec<(String, u64, f64)>,
    /// Per-project: project_name -> Vec<(date, total_tokens)>
    pub project_trends: std::collections::HashMap<String, Vec<(String, u64)>>,
    /// Per-tool: tool_name -> Vec<(date, call_count)>
    pub tool_detail_trends: std::collections::HashMap<String, Vec<(String, u64)>>,
    /// Per-bash-category: category -> Vec<(date, count)>
    pub bash_category_trends: std::collections::HashMap<String, Vec<(String, u64)>>,
    /// Top files: (file_path, read, write, edit, grep)
    pub file_activity_top: Vec<(String, u64, u64, u64, u64)>,
}

struct UsageApp {
    state: Arc<Mutex<MetricsState>>,
    db: Arc<Mutex<storage::Storage>>,
    date_range_selection: DateRangeSelection,
    prev_date_range: DateRangeSelection,
    historical_data: Option<HistoricalData>,
    alert_state: alerts::AlertState,
    session_detail: ui::sessions::SessionDetailState,
    tray_state: Option<tray::TrayState>,
    settings: Settings,
    settings_modal: Option<ui::settings_modal::SettingsModal>,
    /// Cached clone of MetricsState, only refreshed when dirty flag is set.
    cached_state: MetricsState,
    /// Timer for periodic detail table persistence (30s interval).
    last_detail_persist: std::time::Instant,
    /// Selected analytics tab.
    selected_tab: AnalyticsTab,
}

/// Analytics tab selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnalyticsTab {
    Overview,
    Behavior,
    Files,
    Bash,
    Conversation,
    Cost,
    Chains,
}

impl UsageApp {
    fn refresh_historical(&mut self) {
        if self.date_range_selection == DateRangeSelection::Today {
            self.historical_data = None;
            return;
        }

        let (start, end) = self.date_range_selection.date_range();
        let db_lock = match self.db.lock() {
            Ok(db) => db,
            Err(_) => return,
        };

        let daily_totals = db_lock.daily_totals(&start, &end).unwrap_or_default();

        // Get project names from current state
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let project_names: Vec<String> = state.projects.keys().cloned().collect();
        drop(state);

        let mut project_trends = std::collections::HashMap::new();
        for proj in &project_names {
            if let Ok(trend) = db_lock.project_daily_totals(proj, &start, &end) {
                if !trend.is_empty() {
                    project_trends.insert(proj.clone(), trend);
                }
            }
        }

        let tool_detail_trends = db_lock
            .daily_tool_details_range(&start, &end)
            .unwrap_or_default();
        let bash_category_trends = db_lock
            .daily_bash_categories_range(&start, &end)
            .unwrap_or_default();
        let file_activity_top = db_lock
            .daily_file_activity_top(&start, &end, 20)
            .unwrap_or_default();

        self.historical_data = Some(HistoricalData {
            daily_totals,
            project_trends,
            tool_detail_trends,
            bash_category_trends,
            file_activity_top,
        });
    }
}

impl eframe::App for UsageApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Request repaint every 2 seconds to reflect watcher updates
        ctx.request_repaint_after(std::time::Duration::from_secs(2));

        // Handle tray signals
        if let Some(ref tray) = self.tray_state {
            use std::sync::atomic::Ordering;

            if tray.want_quit.load(Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }

            let visible = tray.want_visible.load(Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(!visible));
            if visible {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        // Prune burn window and refresh cached state only when dirty
        {
            let mut s = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            s.prune_burn_window(self.settings.burn_rate_window_minutes);
            s.prune_model_usage_window(self.settings.usage_window_hours);
            if s.dirty {
                self.cached_state = s.clone();
                s.dirty = false;
            }
        }

        // Persist detail tables every 30 seconds
        if self.last_detail_persist.elapsed() >= std::time::Duration::from_secs(30) {
            let today = storage::today_str();
            if let Ok(db_lock) = self.db.lock() {
                let _ = db_lock.persist_details(&today, &self.cached_state);
            }
            self.last_detail_persist = std::time::Instant::now();
        }

        let state = &self.cached_state;

        // Check cost alert thresholds
        let cost = state.estimated_cost(&self.settings);
        self.alert_state.check(cost, &self.settings);

        // Update tray title with summary
        if let Some(ref tray) = self.tray_state {
            let sessions = state.sessions.len();
            let _ = tray
                .title_tx
                .send(format!("${:.2} | {} sess", cost, sessions));
        }

        let gear_clicked = ui::render(
            ctx,
            state,
            &self.settings,
            &mut self.date_range_selection,
            &self.historical_data,
            &mut self.session_detail,
            &mut self.selected_tab,
        );

        // Open settings modal on gear click
        if gear_clicked && self.settings_modal.is_none() {
            self.settings_modal = Some(ui::settings_modal::SettingsModal::new(&self.settings));
        }

        // Render settings modal if open
        if let Some(ref mut modal) = self.settings_modal {
            if !modal.render(ctx, &mut self.settings) {
                self.settings_modal = None;
            }
        }

        // Detect date range change and refresh historical data
        if self.date_range_selection != self.prev_date_range {
            self.prev_date_range = self.date_range_selection;
            self.refresh_historical();
        }
    }
}
