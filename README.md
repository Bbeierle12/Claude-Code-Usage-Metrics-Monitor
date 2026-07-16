# Claude Code Usage Card (CCU)

A desktop widget that watches how much Claude Code is costing you. In real-time. Because ignorance was bliss, but your wallet disagreed.

![Rust](https://img.shields.io/badge/Built%20with-Rust-orange)
![License](https://img.shields.io/badge/License-MIT-blue)
![Vibes](https://img.shields.io/badge/Vibes-Fiscally%20Responsible-green)

## What is this

A native desktop application that silently monitors your Claude Code sessions, counts every token, estimates every dollar, and presents you with a dashboard you never asked for but absolutely need.

It watches the JSONL files Claude Code writes to `~/.claude/projects/`, parses them, shoves the data into a SQLite database, and renders it all in a GUI that refreshes every 2 seconds — because you deserve to watch your money leave in real-time.

## Features

### The Basics
- **Live token tracking** — Input, output, cache read, cache write. All the numbers you were happier not knowing.
- **Cost estimation** — Per-model pricing for Opus, Sonnet, and Haiku. Accurate to the penny. You're welcome.
- **Session detection** — Knows when you're active, idle, or in denial.
- **Desktop notifications** — Configurable alerts when you cross cost thresholds. The app will politely tap you on the shoulder at $10 and scream at $25.

### Analytics Tabs
Because one number wasn't anxiety-inducing enough, there are seven tabs:

| Tab | What it shows |
|---|---|
| **Overview** | Sessions, projects, tool usage, git branches. The executive summary of your spending habits. |
| **Behavior** | How you actually use Claude. Patterns you didn't know you had. |
| **Files** | Which files Claude has been reading, writing, and editing. A paper trail. |
| **Bash** | Every terminal command Claude ran, categorized. Yes, all of them. |
| **Conversation** | Message-level metrics. How wordy you are vs. how wordy Claude is. |
| **Cost** | Cache efficiency gauges, cost-per-tool breakdowns, burn rate. The financial crimes tab. |
| **Chains** | Tool call chains and subagent spawns. The "what is it even doing" tab. |

### Historical Data
- **Today** — The damage so far.
- **Last 7 Days** — The damage this week.
- **Last 30 Days** — The damage this month.
- **All Time** — The total damage. For masochists.

Sparklines included. They always go up.

### Plan Tier Support
Supports Pro, Max 5x, and Max 20x tiers with per-model output token limits and a usage window gauge so you can see exactly how close you are to hitting the rate limit before your next meeting.

### System Tray Mode
Run with `--tray` and it hides in your system tray, quietly judging. The tray icon updates with your running cost and session count. Show/hide from the menu. Quit when you've seen enough.

## Requirements

- **Linux** with GTK3 (for the GUI and system tray)
- **Rust** (2021 edition)
- **Claude Code** installed and used at least once (it needs something to watch)

## Installation

```bash
git clone https://github.com/Bbeierle12/CCU.git
cd CCU
cargo build --release
```

The binary lands in `target/release/claude-usage-card`. Put it wherever you keep your coping mechanisms.

## Usage

```bash
# Normal mode — opens the dashboard window
./claude-usage-card

# Tray mode — starts minimized in system tray
./claude-usage-card --tray

# Backfill only — rebuild the database from JSONL files and exit
./claude-usage-card --backfill
```

## Configuration

Settings live at `~/.config/claude-usage-card/settings.json` and are editable from the gear icon in the app. Everything is configurable:

- **Alert thresholds** — When to worry ($10) and when to panic ($25)
- **Burn rate window** — How many minutes of spending to average
- **Model pricing** — Per-million-token rates for input, output, cache write, cache read
- **Plan tier** — Pro / Max 5x / Max 20x with automatic limit defaults
- **Usage window** — Hours for the rate limit gauge (default: 5h)
- **Session timeout** — How long before a session is considered idle
- **Window size** — Because you might want it bigger. Or smaller. No judgment.

### Default Pricing (USD per million tokens)

| Model | Input | Output | Cache Write | Cache Read |
|-------|------:|-------:|------------:|-----------:|
| Opus | $15.00 | $75.00 | $18.75 | $1.50 |
| Sonnet | $3.00 | $15.00 | $3.75 | $0.30 |
| Haiku | $0.80 | $4.00 | $1.00 | $0.08 |

## Data Storage

- **Live state** — Parsed from JSONL files in `~/.claude/projects/` on startup and watched for changes via filesystem events.
- **Historical data** — SQLite database at `~/.config/claude-usage-card/usage.db`. Rebuilt on every launch to stay in sync.
- **Settings** — JSON at `~/.config/claude-usage-card/settings.json`.

Nothing leaves your machine. The only thing phoning home is Claude itself, and that's not our problem.

## Architecture

```
┌─────────────┐     ┌──────────┐     ┌───────────┐
│  File Watcher│────▶│  Parser  │────▶│ Aggregator│
│  (notify)    │     │  (JSONL) │     │           │
└─────────────┘     └──────────┘     └─────┬─────┘
                                           │
                              ┌────────────┼────────────┐
                              ▼            ▼            ▼
                        ┌──────────┐ ┌──────────┐ ┌──────────┐
                        │  SQLite  │ │  Shared  │ │  Alerts  │
                        │ Storage  │ │  State   │ │  System  │
                        └──────────┘ └────┬─────┘ └──────────┘
                                          │
                                          ▼
                                    ┌──────────┐
                                    │  egui UI │
                                    │ (eframe) │
                                    └──────────┘
```

Written in Rust. Uses `eframe`/`egui` for rendering, `notify` for filesystem watching, `rusqlite` for storage, and `notify-rust` for desktop notifications. No Electron. No web server. No 400MB memory footprint. Just a binary that does one thing.

## FAQ

**Q: Why does this exist?**
A: Curiosity turned into a project turned into a coping mechanism.

**Q: Is this affiliated with Anthropic?**
A: No. This is a third-party tool that reads local log files Claude Code already writes.

**Q: Will this slow down Claude Code?**
A: No. It only reads log files. Claude doesn't know it's being watched.

**Q: The cost number is making me uncomfortable.**
A: That's not a question, but yes, that's the intended effect.

**Q: Can I change the pricing?**
A: Yes. Click the gear icon. Adjust the numbers. Save. The cost will update. It will not go down.

## Contributing

Issues and PRs welcome. If you find a bug, it's probably in the parser. It's always in the parser.

## License

MIT — Do what you want. Just don't blame me when you see the numbers.
