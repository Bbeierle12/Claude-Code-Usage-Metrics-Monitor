use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Subscription plan tier, determines default usage limits.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum PlanTier {
    Pro,
    Max5x,
    Max20x,
}

impl PlanTier {
    pub const ALL: [PlanTier; 3] = [PlanTier::Pro, PlanTier::Max5x, PlanTier::Max20x];

    pub fn label(self) -> &'static str {
        match self {
            PlanTier::Pro => "Pro",
            PlanTier::Max5x => "Max 5x",
            PlanTier::Max20x => "Max 20x",
        }
    }

    /// Default output token limits per 5-hour window for each tier.
    /// Returns (opus, sonnet, haiku).
    pub fn default_limits(self) -> (u64, u64, u64) {
        match self {
            PlanTier::Pro => (100_000, 400_000, 800_000),
            PlanTier::Max5x => (500_000, 2_000_000, 4_000_000),
            PlanTier::Max20x => (2_000_000, 8_000_000, 16_000_000),
        }
    }
}

impl Default for PlanTier {
    fn default() -> Self {
        PlanTier::Max20x
    }
}

/// Per-model pricing in USD per million tokens.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelPricing {
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_write_per_m: f64,
    pub cache_read_per_m: f64,
}

/// Validation errors collected by `Settings::validate()`.
#[derive(Debug, Clone, Default)]
pub struct ValidationErrors {
    pub errors: Vec<String>,
}

impl ValidationErrors {
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Runtime-editable settings with JSON persistence.
/// All fields default to the same values as `config.rs` constants.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    // Alert thresholds (USD)
    pub daily_cost_warn: f64,
    pub daily_cost_critical: f64,

    // Burn rate
    pub burn_rate_window_minutes: i64,
    pub burn_rate_low: f64,
    pub burn_rate_high: f64,

    // Session timing
    pub active_session_threshold_minutes: i64,
    /// Gaps longer than this between consecutive messages are counted as idle.
    pub idle_gap_minutes: i64,

    // Window size
    pub window_width: f32,
    pub window_height: f32,

    // Model pricing
    pub gpt5_pricing: ModelPricing,
    pub gpt5_mini_pricing: ModelPricing,
    pub gpt5_nano_pricing: ModelPricing,

    // Plan usage limits
    pub plan_tier: PlanTier,
    pub usage_window_hours: f64,
    pub gpt5_output_limit: u64,
    pub gpt5_mini_output_limit: u64,
    pub gpt5_nano_output_limit: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            daily_cost_warn: 10.0,
            daily_cost_critical: 25.0,
            burn_rate_window_minutes: 10,
            burn_rate_low: 500.0,
            burn_rate_high: 2000.0,
            active_session_threshold_minutes: 5,
            idle_gap_minutes: 5,
            window_width: 600.0,
            window_height: 720.0,
            gpt5_pricing: ModelPricing {
                input_per_m: 1.25,
                output_per_m: 10.0,
                cache_write_per_m: 0.0,
                cache_read_per_m: 0.125,
            },
            gpt5_mini_pricing: ModelPricing {
                input_per_m: 0.25,
                output_per_m: 2.0,
                cache_write_per_m: 0.0,
                cache_read_per_m: 0.025,
            },
            gpt5_nano_pricing: ModelPricing {
                input_per_m: 0.05,
                output_per_m: 0.4,
                cache_write_per_m: 0.0,
                cache_read_per_m: 0.005,
            },
            plan_tier: PlanTier::default(),
            usage_window_hours: 5.0,
            gpt5_output_limit: 2_000_000,
            gpt5_mini_output_limit: 8_000_000,
            gpt5_nano_output_limit: 16_000_000,
        }
    }
}

impl Settings {
    /// Returns (input_per_m, output_per_m, cache_write_per_m, cache_read_per_m) for a model.
    pub fn cost_rates(&self, model: &str) -> (f64, f64, f64, f64) {
        let p = if model.contains("nano") {
            &self.gpt5_nano_pricing
        } else if model.contains("mini") {
            &self.gpt5_mini_pricing
        } else {
            &self.gpt5_pricing
        };
        (p.input_per_m, p.output_per_m, p.cache_write_per_m, p.cache_read_per_m)
    }

    /// Estimate cost in USD for a set of token counts at the given model's rates.
    pub fn estimate_cost(
        &self,
        model: &str,
        input: u64,
        output: u64,
        reasoning_output: u64,
        cache_creation: u64,
        cache_read: u64,
    ) -> f64 {
        let (inp_rate, out_rate, cw_rate, cr_rate) = self.cost_rates(model);
        let uncached_input = input.saturating_sub(cache_read);
        (uncached_input as f64 * inp_rate
            + (output + reasoning_output) as f64 * out_rate
            + cache_creation as f64 * cw_rate
            + cache_read as f64 * cr_rate)
            / 1_000_000.0
    }

    /// Returns the output token limit for a model within the usage window.
    #[allow(dead_code)]
    pub fn output_limit_for_model(&self, model: &str) -> u64 {
        if model.contains("nano") {
            self.gpt5_nano_output_limit
        } else if model.contains("mini") {
            self.gpt5_mini_output_limit
        } else {
            self.gpt5_output_limit
        }
    }

    /// Apply default limits from the current plan tier.
    pub fn apply_tier_defaults(&mut self) {
        let (gpt5, gpt5_mini, gpt5_nano) = self.plan_tier.default_limits();
        self.gpt5_output_limit = gpt5;
        self.gpt5_mini_output_limit = gpt5_mini;
        self.gpt5_nano_output_limit = gpt5_nano;
    }

    /// Validate settings. Returns errors for invalid combinations.
    pub fn validate(&self) -> ValidationErrors {
        let mut errors = ValidationErrors::default();

        if self.daily_cost_warn >= self.daily_cost_critical {
            errors
                .errors
                .push("Warning threshold must be less than critical".to_string());
        }
        if self.burn_rate_low >= self.burn_rate_high {
            errors
                .errors
                .push("Burn rate low must be less than high".to_string());
        }
        if self.active_session_threshold_minutes < 1 {
            errors
                .errors
                .push("Active session threshold must be >= 1 minute".to_string());
        }
        if self.burn_rate_window_minutes < 1 {
            errors
                .errors
                .push("Burn rate window must be >= 1 minute".to_string());
        }

        // Pricing must be non-negative
        for (name, p) in [
            ("GPT-5", &self.gpt5_pricing),
            ("GPT-5 mini", &self.gpt5_mini_pricing),
            ("GPT-5 nano", &self.gpt5_nano_pricing),
        ] {
            if p.input_per_m < 0.0
                || p.output_per_m < 0.0
                || p.cache_write_per_m < 0.0
                || p.cache_read_per_m < 0.0
            {
                errors
                    .errors
                    .push(format!("{} pricing values must be >= 0", name));
            }
        }

        // Window size minimums
        if self.window_width < 200.0 || self.window_height < 200.0 {
            errors
                .errors
                .push("Window size must be at least 200x200".to_string());
        }

        errors
    }

    /// Path to the settings JSON file.
    pub fn path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".config/codex-usage-monitor/settings.json")
    }

    /// Load settings from disk, falling back to defaults.
    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// Save settings to disk as pretty JSON.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {}", e))?;
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("Serialize error: {}", e))?;
        std::fs::write(&path, json).map_err(|e| format!("Write error: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid() {
        let s = Settings::default();
        assert!(s.validate().is_empty());
    }

    #[test]
    fn validate_warn_gte_critical() {
        let mut s = Settings::default();
        s.daily_cost_warn = 30.0;
        s.daily_cost_critical = 25.0;
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn validate_burn_rate() {
        let mut s = Settings::default();
        s.burn_rate_low = 3000.0;
        s.burn_rate_high = 2000.0;
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn validate_negative_pricing() {
        let mut s = Settings::default();
        s.gpt5_pricing.input_per_m = -1.0;
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn validate_zero_threshold() {
        let mut s = Settings::default();
        s.active_session_threshold_minutes = 0;
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn validate_small_window() {
        let mut s = Settings::default();
        s.window_width = 100.0;
        assert!(!s.validate().is_empty());
    }

    #[test]
    fn estimate_cost_gpt5_mini() {
        let s = Settings::default();
        let cost = s.estimate_cost("gpt-5-mini", 1_000_000, 0, 0, 0, 0);
        assert!((cost - 0.25).abs() < 0.001);
    }

    #[test]
    fn estimate_cost_gpt5_output() {
        let s = Settings::default();
        let cost = s.estimate_cost("gpt-5", 0, 1_000_000, 0, 0, 0);
        assert!((cost - 10.0).abs() < 0.001);
    }

    #[test]
    fn estimate_cost_accounts_for_cached_input_and_reasoning() {
        let s = Settings::default();
        let cost = s.estimate_cost("gpt-5", 1_000_000, 100_000, 50_000, 0, 250_000);
        // (750k uncached * 1.25 + 150k output * 10 + 250k cached * 0.125) / 1M
        assert!((cost - 2.46875).abs() < 0.0001);
    }

    #[test]
    fn cost_rates_unknown() {
        let s = Settings::default();
        let (inp, _, _, _) = s.cost_rates("unknown-model");
        assert!((inp - 1.25).abs() < 0.001);
    }

    #[test]
    fn roundtrip_serialize() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        let s2: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, s2);
    }

    #[test]
    fn load_missing_file() {
        // When file doesn't exist, should return defaults
        let s = Settings::load();
        assert_eq!(s, Settings::default());
    }
}
