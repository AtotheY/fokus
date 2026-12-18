//! Local, optional, privacy-preserving statistics and attempt counters.
//!
//! Never stores URLs, puzzle answers, or raw activity history. Optional app
//! usage stores local aggregates keyed by configured app identifiers. Statistics write failures must never weaken
//! blocking or prevent unlocking.

use crate::app_usage::{add_comparison, UsageComparison, UsageDay, UsageSampler};
use crate::gate::{GateEvent, TerminalOutcome};
use crate::{write_atomic, Action, GroupEdit, Step};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const STATS_SCHEMA_VERSION: u32 = 2;
pub const RETENTION_DAYS: i64 = 28;
pub const QUICK_RETURN_WINDOW_SECS: i64 = 300;
const MAX_SEEN_IDS: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollectionMode {
    #[default]
    Off,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    Attempts,
    Grants,
    GrantedSeconds,
    Cancellations,
    Failures,
    Expirations,
    Interruptions,
    QuickReturns,
    EarlySessionEnds,
    DisabledLimits,
    PuzzleOutcomes,
    PuzzleSolveTimes,
    PuzzleDifficultyBreakdowns,
    FeedbackReasons,
    AppUsage,
}

impl Metric {
    pub const ALL: [Self; 15] = [
        Self::Attempts,
        Self::Grants,
        Self::GrantedSeconds,
        Self::Cancellations,
        Self::Failures,
        Self::Expirations,
        Self::Interruptions,
        Self::QuickReturns,
        Self::EarlySessionEnds,
        Self::DisabledLimits,
        Self::PuzzleOutcomes,
        Self::PuzzleSolveTimes,
        Self::PuzzleDifficultyBreakdowns,
        Self::FeedbackReasons,
        Self::AppUsage,
    ];

    pub const fn bit(self) -> u16 {
        match self {
            Self::Attempts => 1 << 0,
            Self::Grants => 1 << 1,
            Self::GrantedSeconds => 1 << 2,
            Self::Cancellations => 1 << 3,
            Self::Failures => 1 << 4,
            Self::Expirations => 1 << 5,
            Self::Interruptions => 1 << 6,
            Self::QuickReturns => 1 << 7,
            Self::EarlySessionEnds => 1 << 8,
            Self::DisabledLimits => 1 << 9,
            Self::PuzzleOutcomes => 1 << 10,
            Self::PuzzleSolveTimes => 1 << 11,
            Self::PuzzleDifficultyBreakdowns => 1 << 12,
            Self::FeedbackReasons => 1 << 13,
            Self::AppUsage => 1 << 14,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetricSelection {
    pub attempts: bool,
    pub grants: bool,
    pub granted_seconds: bool,
    pub cancellations: bool,
    pub failures: bool,
    pub expirations: bool,
    pub interruptions: bool,
    pub quick_returns: bool,
    pub early_session_ends: bool,
    pub disabled_limits: bool,
    pub puzzle_outcomes: bool,
    pub puzzle_solve_times: bool,
    pub puzzle_difficulty_breakdowns: bool,
    pub feedback_reasons: bool,
    pub app_usage: bool,
}

impl MetricSelection {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn all() -> Self {
        Self {
            attempts: true,
            grants: true,
            granted_seconds: true,
            cancellations: true,
            failures: true,
            expirations: true,
            interruptions: true,
            quick_returns: true,
            early_session_ends: true,
            disabled_limits: true,
            puzzle_outcomes: true,
            puzzle_solve_times: true,
            puzzle_difficulty_breakdowns: true,
            feedback_reasons: true,
            app_usage: true,
        }
    }

    pub fn get(&self, metric: Metric) -> bool {
        match metric {
            Metric::Attempts => self.attempts,
            Metric::Grants => self.grants,
            Metric::GrantedSeconds => self.granted_seconds,
            Metric::Cancellations => self.cancellations,
            Metric::Failures => self.failures,
            Metric::Expirations => self.expirations,
            Metric::Interruptions => self.interruptions,
            Metric::QuickReturns => self.quick_returns,
            Metric::EarlySessionEnds => self.early_session_ends,
            Metric::DisabledLimits => self.disabled_limits,
            Metric::PuzzleOutcomes => self.puzzle_outcomes,
            Metric::PuzzleSolveTimes => self.puzzle_solve_times,
            Metric::PuzzleDifficultyBreakdowns => self.puzzle_difficulty_breakdowns,
            Metric::FeedbackReasons => self.feedback_reasons,
            Metric::AppUsage => self.app_usage,
        }
    }

    pub fn set(&mut self, metric: Metric, enabled: bool) {
        match metric {
            Metric::Attempts => self.attempts = enabled,
            Metric::Grants => self.grants = enabled,
            Metric::GrantedSeconds => self.granted_seconds = enabled,
            Metric::Cancellations => self.cancellations = enabled,
            Metric::Failures => self.failures = enabled,
            Metric::Expirations => self.expirations = enabled,
            Metric::Interruptions => self.interruptions = enabled,
            Metric::QuickReturns => self.quick_returns = enabled,
            Metric::EarlySessionEnds => self.early_session_ends = enabled,
            Metric::DisabledLimits => self.disabled_limits = enabled,
            Metric::PuzzleOutcomes => self.puzzle_outcomes = enabled,
            Metric::PuzzleSolveTimes => self.puzzle_solve_times = enabled,
            Metric::PuzzleDifficultyBreakdowns => self.puzzle_difficulty_breakdowns = enabled,
            Metric::FeedbackReasons => self.feedback_reasons = enabled,
            Metric::AppUsage => self.app_usage = enabled,
        }
    }

    pub fn any(&self) -> bool {
        Metric::ALL.iter().any(|&m| self.get(m))
    }

    pub fn to_mask(&self) -> u16 {
        Metric::ALL
            .iter()
            .filter(|&&m| self.get(m))
            .fold(0u16, |acc, &m| acc | m.bit())
    }

    pub fn apply_patch(&mut self, patch: &MetricSelectionPatch) {
        if let Some(v) = patch.attempts { self.attempts = v; }
        if let Some(v) = patch.grants { self.grants = v; }
        if let Some(v) = patch.granted_seconds { self.granted_seconds = v; }
        if let Some(v) = patch.cancellations { self.cancellations = v; }
        if let Some(v) = patch.failures { self.failures = v; }
        if let Some(v) = patch.expirations { self.expirations = v; }
        if let Some(v) = patch.interruptions { self.interruptions = v; }
        if let Some(v) = patch.quick_returns { self.quick_returns = v; }
        if let Some(v) = patch.early_session_ends { self.early_session_ends = v; }
        if let Some(v) = patch.disabled_limits { self.disabled_limits = v; }
        if let Some(v) = patch.puzzle_outcomes { self.puzzle_outcomes = v; }
        if let Some(v) = patch.puzzle_solve_times { self.puzzle_solve_times = v; }
        if let Some(v) = patch.puzzle_difficulty_breakdowns {
            self.puzzle_difficulty_breakdowns = v;
        }
        if let Some(v) = patch.feedback_reasons { self.feedback_reasons = v; }
        if let Some(v) = patch.app_usage { self.app_usage = v; }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetricSelectionPatch {
    pub attempts: Option<bool>,
    pub grants: Option<bool>,
    pub granted_seconds: Option<bool>,
    pub cancellations: Option<bool>,
    pub failures: Option<bool>,
    pub expirations: Option<bool>,
    pub interruptions: Option<bool>,
    pub quick_returns: Option<bool>,
    pub early_session_ends: Option<bool>,
    pub disabled_limits: Option<bool>,
    pub puzzle_outcomes: Option<bool>,
    pub puzzle_solve_times: Option<bool>,
    pub puzzle_difficulty_breakdowns: Option<bool>,
    pub feedback_reasons: Option<bool>,
    pub app_usage: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StatsPreferencesPatch {
    pub collection_mode: Option<CollectionMode>,
    pub paused: Option<bool>,
    pub confirm_choice: Option<bool>,
    pub metrics: Option<MetricSelectionPatch>,
    pub show_attempt_warnings: Option<bool>,
    pub collect_statistics: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeleteSelectedRequest {
    pub metrics: MetricSelection,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportKind {
    #[default]
    DeveloperReport,
    Personal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportFormat {
    #[default]
    Json,
    Csv,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportRequest {
    pub kind: ExportKind,
    pub format: ExportFormat,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub metrics: MetricSelection,
    pub include_relative_days: bool,
    pub include_dates: bool,
    pub include_time_zone: bool,
    pub time_zone: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedExport {
    pub kind: ExportKind,
    pub format: ExportFormat,
    pub default_filename: String,
    pub is_empty: bool,
    pub privacy_revision: u64,
    pub period_days: u64,
    pub included_metrics: Vec<String>,
    pub content: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PuzzleOutcomesSummary {
    pub attempts: u64,
    pub solved: u64,
    pub timeouts: u64,
    pub wrong_answers: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PuzzleBucket {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solved: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_solve_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeouts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrong_answers: Option<u64>,
}

impl PuzzleBucket {
    pub fn is_empty(&self) -> bool {
        self.attempts.is_none()
            && self.solved.is_none()
            && self.total_solve_seconds.is_none()
            && self.timeouts.is_none()
            && self.wrong_answers.is_none()
    }

    pub fn has_outcomes(&self) -> bool {
        self.attempts.is_some()
            || self.solved.is_some()
            || self.timeouts.is_some()
            || self.wrong_answers.is_some()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DailySummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_cancellations: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failures: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expirations: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted_unknown: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grants: Option<u64>,
    /// Actual granted duration in seconds after session-end clipping.
    /// Always labeled "access granted", never screen time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_seconds: Option<u64>,
    /// Accepted requests within 5 minutes of a previous grant ending.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_returns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub early_session_ends: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_limits: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puzzle_outcomes: Option<PuzzleOutcomesSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub puzzle_solve_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub puzzles: BTreeMap<String, PuzzleBucket>,
}

impl DailySummary {
    pub fn is_empty(&self) -> bool {
        self.accepted_requests.is_none()
            && self.explicit_cancellations.is_none()
            && self.failures.is_none()
            && self.expirations.is_none()
            && self.interrupted_unknown.is_none()
            && self.grants.is_none()
            && self.granted_seconds.is_none()
            && self.quick_returns.is_none()
            && self.early_session_ends.is_none()
            && self.disabled_limits.is_none()
            && self.puzzle_outcomes.is_none()
            && self.puzzle_solve_seconds.is_none()
            && self.puzzles.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_requests: Option<u64>,
    pub last_activity: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequestMeta {
    pub date_key: String,
    pub generation: u64,
    #[serde(default = "default_all_mask")]
    pub allowed_mask: u16,
}

fn default_all_mask() -> u16 {
    MetricSelection::all().to_mask()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackEntry {
    pub date: String,
    pub context: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub collection_mode: CollectionMode,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub needs_collection_choice: bool,
    #[serde(default)]
    pub metrics: MetricSelection,
    #[serde(default = "default_true")]
    pub show_attempt_warnings: bool,
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub privacy_revision: u64,
    #[serde(default)]
    pub daily: BTreeMap<String, DailySummary>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub app_usage: BTreeMap<String, UsageDay>,
    #[serde(skip)]
    pub usage_sampler: UsageSampler,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sessions: BTreeMap<String, SessionSummary>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub open_requests: BTreeMap<String, OpenRequestMeta>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub seen_accepted: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub seen_terminal: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_grant_ended_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feedback: Vec<FeedbackEntry>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawStatsStore {
    schema_version: Option<u32>,
    collection_mode: Option<CollectionMode>,
    paused: Option<bool>,
    needs_collection_choice: Option<bool>,
    metrics: Option<MetricSelection>,
    collect_statistics: Option<bool>,
    show_attempt_warnings: Option<bool>,
    generation: u64,
    privacy_revision: u64,
    daily: BTreeMap<String, DailySummary>,
    app_usage: BTreeMap<String, UsageDay>,
    sessions: BTreeMap<String, SessionSummary>,
    open_requests: BTreeMap<String, OpenRequestMeta>,
    seen_accepted: BTreeSet<String>,
    seen_terminal: BTreeSet<String>,
    last_grant_ended_at: Option<i64>,
    feedback: Vec<FeedbackEntry>,
}

impl Default for RawStatsStore {
    fn default() -> Self {
        Self {
            schema_version: None,
            collection_mode: None,
            paused: None,
            needs_collection_choice: None,
            metrics: None,
            collect_statistics: None,
            show_attempt_warnings: None,
            generation: 0,
            privacy_revision: 0,
            daily: BTreeMap::new(),
            app_usage: BTreeMap::new(),
            sessions: BTreeMap::new(),
            open_requests: BTreeMap::new(),
            seen_accepted: BTreeSet::new(),
            seen_terminal: BTreeSet::new(),
            last_grant_ended_at: None,
            feedback: Vec::new(),
        }
    }
}

fn default_schema_version() -> u32 {
    STATS_SCHEMA_VERSION
}
fn default_true() -> bool {
    true
}

impl Default for StatsStore {
    fn default() -> Self {
        Self {
            schema_version: STATS_SCHEMA_VERSION,
            collection_mode: CollectionMode::Off,
            paused: false,
            needs_collection_choice: false,
            metrics: MetricSelection::none(),
            show_attempt_warnings: true,
            generation: 0,
            privacy_revision: 0,
            daily: BTreeMap::new(),
            app_usage: BTreeMap::new(),
            usage_sampler: UsageSampler::default(),
            sessions: BTreeMap::new(),
            open_requests: BTreeMap::new(),
            seen_accepted: BTreeSet::new(),
            seen_terminal: BTreeSet::new(),
            last_grant_ended_at: None,
            feedback: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateRange {
    pub min_date: String,
    pub max_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsView {
    pub schema_version: u32,
    pub collection_mode: CollectionMode,
    pub paused: bool,
    pub needs_collection_choice: bool,
    pub collect_statistics: bool,
    pub any_metric_enabled: bool,
    pub metrics: MetricSelection,
    pub show_attempt_warnings: bool,
    pub privacy_revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_attempts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub today_attempts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub today_grants: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub today_granted_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_grant_ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feedback_count: Option<usize>,
    pub weekly: Vec<WeeklyDayView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_date_range: Option<DateRange>,
    pub saved_metrics: MetricSelection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyDayView {
    pub date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted_requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grants: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_returns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub early_session_ends: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_limits: Option<u64>,
}

pub fn puzzle_bucket_key(step: Step, math_level: Option<u8>, sudoku_blanks: Option<u8>) -> String {
    match step {
        Step::Math => format!("math:L{}", math_level.unwrap_or(1).clamp(1, 10)),
        Step::Sudoku => format!("sudoku4:{}", sudoku_blanks.unwrap_or(8)),
        Step::Sudoku6 => format!("sudoku6:{}", sudoku_blanks.unwrap_or(8)),
        Step::Sudoku9 => format!("sudoku9:{}", sudoku_blanks.unwrap_or(8)),
    }
}

pub fn local_date_key<T: TimeZone>(at: &DateTime<T>) -> String {
    at.date_naive().format("%Y-%m-%d").to_string()
}

impl StatsStore {
    pub fn with_all_metrics() -> Self {
        Self {
            collection_mode: CollectionMode::Custom,
            paused: false,
            needs_collection_choice: false,
            metrics: MetricSelection::all(),
            ..Self::default()
        }
    }

    pub fn is_collection_active(&self) -> bool {
        self.collection_mode == CollectionMode::Custom
            && !self.paused
            && !self.needs_collection_choice
    }

    pub fn can_record(&self, metric: Metric) -> bool {
        self.is_collection_active() && self.metrics.get(metric)
    }

    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        let Ok(raw) = serde_json::from_slice::<RawStatsStore>(&bytes) else {
            return Self::default();
        };
        let is_v1 = raw.schema_version.unwrap_or(1) < 2 || raw.collection_mode.is_none();
        let mut store = if is_v1 {
            let legacy_collect = raw.collect_statistics.unwrap_or(true);
            let mut migrated_daily = BTreeMap::new();
            for (date, mut day) in raw.daily {
                let nz = |v: Option<u64>| v.filter(|&x| x > 0);
                day.accepted_requests = nz(day.accepted_requests);
                day.explicit_cancellations = nz(day.explicit_cancellations);
                day.failures = nz(day.failures);
                day.expirations = nz(day.expirations);
                day.interrupted_unknown = nz(day.interrupted_unknown);
                day.grants = nz(day.grants);
                day.granted_seconds = nz(day.granted_seconds);
                day.quick_returns = nz(day.quick_returns);
                day.early_session_ends = nz(day.early_session_ends);
                day.disabled_limits = nz(day.disabled_limits);
                day.puzzle_solve_seconds = nz(day.puzzle_solve_seconds);
                if !day.puzzles.is_empty() {
                    let mut p_attempts = 0u64;
                    let mut p_solved = 0u64;
                    let mut p_timeouts = 0u64;
                    let mut p_wrong = 0u64;
                    let mut p_secs = 0u64;
                    let mut has_outcomes = false;
                    let mut has_secs = false;
                    for bucket in day.puzzles.values() {
                        if bucket.has_outcomes() {
                            has_outcomes = true;
                            p_attempts = p_attempts.saturating_add(bucket.attempts.unwrap_or(0));
                            p_solved = p_solved.saturating_add(bucket.solved.unwrap_or(0));
                            p_timeouts = p_timeouts.saturating_add(bucket.timeouts.unwrap_or(0));
                            p_wrong = p_wrong.saturating_add(bucket.wrong_answers.unwrap_or(0));
                        }
                        if let Some(s) = bucket.total_solve_seconds.filter(|&x| x > 0) {
                            has_secs = true;
                            p_secs = p_secs.saturating_add(s);
                        }
                    }
                    if day.puzzle_outcomes.is_none() && has_outcomes && p_attempts > 0 {
                        day.puzzle_outcomes = Some(PuzzleOutcomesSummary {
                            attempts: p_attempts,
                            solved: p_solved,
                            timeouts: p_timeouts,
                            wrong_answers: p_wrong,
                        });
                    }
                    if day.puzzle_solve_seconds.is_none() && has_secs {
                        day.puzzle_solve_seconds = Some(p_secs);
                    }
                }
                if !day.is_empty() {
                    migrated_daily.insert(date, day);
                }
            }
            let mut migrated_sessions = raw.sessions;
            migrated_sessions.retain(|_, s| s.accepted_requests.is_some_and(|n| n > 0));
            Self {
                schema_version: STATS_SCHEMA_VERSION,
                // Preserve v1 opt-outs as Off; pause v1 collectors and ask them to choose before recording new data.
                collection_mode: CollectionMode::Off,
                paused: false,
                needs_collection_choice: legacy_collect,
                metrics: MetricSelection::none(),
                show_attempt_warnings: raw.show_attempt_warnings.unwrap_or(true),
                generation: raw.generation,
                privacy_revision: raw.privacy_revision,
                daily: migrated_daily,
                app_usage: BTreeMap::new(),
                usage_sampler: UsageSampler::default(),
                sessions: migrated_sessions,
                open_requests: raw.open_requests,
                seen_accepted: raw.seen_accepted,
                seen_terminal: raw.seen_terminal,
                last_grant_ended_at: raw.last_grant_ended_at,
                feedback: raw.feedback,
            }
        } else {
            Self {
                schema_version: STATS_SCHEMA_VERSION,
                collection_mode: raw.collection_mode.unwrap_or(CollectionMode::Off),
                paused: raw.paused.unwrap_or(false),
                needs_collection_choice: raw.needs_collection_choice.unwrap_or(false),
                metrics: raw.metrics.unwrap_or_default(),
                show_attempt_warnings: raw.show_attempt_warnings.unwrap_or(true),
                generation: raw.generation,
                privacy_revision: raw.privacy_revision,
                daily: raw.daily,
                app_usage: raw.app_usage,
                usage_sampler: UsageSampler::default(),
                sessions: raw.sessions,
                open_requests: raw.open_requests,
                seen_accepted: raw.seen_accepted,
                seen_terminal: raw.seen_terminal,
                last_grant_ended_at: raw.last_grant_ended_at,
                feedback: raw.feedback,
            }
        };
        // Any request still marked open when the helper restarted was interrupted.
        store.reconcile_interrupted_on_restart();
        store
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        write_atomic(path, &bytes).map_err(|e| e.to_string())
    }

    pub fn reconcile_interrupted_on_restart(&mut self) -> bool {
        let open = std::mem::take(&mut self.open_requests);
        if open.is_empty() {
            return false;
        }
        for (req_id, meta) in open {
            if meta.generation == self.generation && !self.seen_terminal.contains(&req_id) {
                if self.can_record(Metric::Interruptions)
                    && (meta.allowed_mask & Metric::Interruptions.bit()) != 0
                {
                    self.seen_terminal.insert(req_id);
                    let day = self.daily.entry(meta.date_key).or_default();
                    *day.interrupted_unknown.get_or_insert(0) += 1;
                }
            }
        }
        true
    }

    pub fn set_preferences(&mut self, collect: Option<bool>, show_warnings: Option<bool>) {
        self.apply_preferences_patch(&StatsPreferencesPatch {
            collect_statistics: collect,
            show_attempt_warnings: show_warnings,
            ..Default::default()
        });
    }

    pub fn apply_preferences_patch(&mut self, patch: &StatsPreferencesPatch) {
        if let Some(mode) = patch.collection_mode {
            self.collection_mode = mode;
            self.needs_collection_choice = false;
            if mode == CollectionMode::Off {
                self.paused = false;
            }
        }
        if let Some(paused) = patch.paused {
            self.paused = paused;
        }
        if patch.confirm_choice == Some(true) {
            self.needs_collection_choice = false;
        }
        if let Some(ref m_patch) = patch.metrics {
            self.metrics.apply_patch(m_patch);
        }
        if let Some(collect) = patch.collect_statistics {
            self.needs_collection_choice = false;
            if collect {
                self.collection_mode = CollectionMode::Custom;
                self.paused = false;
            } else if self.collection_mode == CollectionMode::Custom {
                self.paused = true;
            } else {
                self.collection_mode = CollectionMode::Off;
            }
        }
        if let Some(w) = patch.show_attempt_warnings {
            self.show_attempt_warnings = w;
        }
        self.usage_sampler = UsageSampler::default();
        if !self.is_collection_active() {
            self.open_requests.clear();
        } else {
            let active_mask = self.metrics.to_mask();
            self.open_requests.retain(|_, meta| {
                meta.allowed_mask &= active_mask;
                meta.allowed_mask != 0
            });
        }
        self.privacy_revision = self.privacy_revision.saturating_add(1);
    }

    /// Permanently deletes all stored summaries, active session counters,
    /// feedback, and outstanding request references while keeping preferences
    /// and advancing `generation` so pre-deletion requests cannot repopulate history.
    pub fn delete_all(&mut self) {
        self.generation = self.generation.saturating_add(1);
        self.privacy_revision = self.privacy_revision.saturating_add(1);
        self.daily.clear();
        self.app_usage.clear();
        self.usage_sampler = UsageSampler::default();
        self.sessions.clear();
        self.open_requests.clear();
        self.seen_accepted.clear();
        self.seen_terminal.clear();
        self.last_grant_ended_at = None;
        self.feedback.clear();
    }

    pub fn delete_selected(&mut self, req: &DeleteSelectedRequest) -> Result<bool, String> {
        if !req.metrics.any() {
            return Err("Select at least one statistic to delete.".into());
        }
        let start = req
            .start_date
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| "Invalid start date.".to_string()))
            .transpose()?;
        let end = req
            .end_date
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| "Invalid end date.".to_string()))
            .transpose()?;
        if let (Some(s), Some(e)) = (start, end) {
            if s > e {
                return Err("Start date must be on or before end date.".into());
            }
        }
        let in_range = |date_str: &str| -> bool {
            let Ok(d) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
                return start.is_none() && end.is_none();
            };
            start.is_none_or(|s| d >= s) && end.is_none_or(|e| d <= e)
        };

        self.generation = self.generation.saturating_add(1);
        self.privacy_revision = self.privacy_revision.saturating_add(1);
        self.open_requests.clear();
        self.seen_accepted.clear();
        self.seen_terminal.clear();

        let mut changed = false;
        let sel = &req.metrics;
        self.usage_sampler = UsageSampler::default();
        if sel.app_usage {
            let before = self.app_usage.len();
            self.app_usage.retain(|date, _| !in_range(date));
            changed |= self.app_usage.len() != before;
        }
        for (date, day) in &mut self.daily {
            if !in_range(date) {
                continue;
            }
            if sel.attempts && day.accepted_requests.take().is_some() { changed = true; }
            if sel.grants && day.grants.take().is_some() { changed = true; }
            if sel.granted_seconds && day.granted_seconds.take().is_some() { changed = true; }
            if sel.cancellations && day.explicit_cancellations.take().is_some() { changed = true; }
            if sel.failures && day.failures.take().is_some() { changed = true; }
            if sel.expirations && day.expirations.take().is_some() { changed = true; }
            if sel.interruptions && day.interrupted_unknown.take().is_some() { changed = true; }
            if sel.quick_returns && day.quick_returns.take().is_some() { changed = true; }
            if sel.early_session_ends && day.early_session_ends.take().is_some() { changed = true; }
            if sel.disabled_limits && day.disabled_limits.take().is_some() { changed = true; }
            if sel.puzzle_outcomes && day.puzzle_outcomes.take().is_some() { changed = true; }
            if sel.puzzle_solve_times && day.puzzle_solve_seconds.take().is_some() { changed = true; }
            if sel.puzzle_difficulty_breakdowns && !day.puzzles.is_empty() {
                day.puzzles.clear();
                changed = true;
            } else if sel.puzzle_outcomes || sel.puzzle_solve_times {
                for bucket in day.puzzles.values_mut() {
                    if sel.puzzle_outcomes {
                        if bucket.attempts.take().is_some() { changed = true; }
                        if bucket.solved.take().is_some() { changed = true; }
                        if bucket.timeouts.take().is_some() { changed = true; }
                        if bucket.wrong_answers.take().is_some() { changed = true; }
                    }
                    if sel.puzzle_solve_times && bucket.total_solve_seconds.take().is_some() {
                        changed = true;
                    }
                }
                day.puzzles.retain(|_, b| !b.is_empty());
            }
        }
        self.daily.retain(|_, day| !day.is_empty());

        if sel.attempts && !self.sessions.is_empty() {
            if start.is_none() && end.is_none() {
                self.sessions.clear();
                changed = true;
            } else {
                let before = self.sessions.len();
                self.sessions.retain(|_, s| {
                    Local
                        .timestamp_opt(s.last_activity, 0)
                        .single()
                        .is_none_or(|dt| !in_range(&local_date_key(&dt)))
                });
                if self.sessions.len() != before {
                    changed = true;
                }
            }
        }
        if sel.quick_returns {
            if let Some(ts) = self.last_grant_ended_at {
                let matches = Local
                    .timestamp_opt(ts, 0)
                    .single()
                    .is_none_or(|dt| in_range(&local_date_key(&dt)));
                if (start.is_none() && end.is_none()) || matches {
                    self.last_grant_ended_at = None;
                    changed = true;
                }
            }
        }
        if sel.feedback_reasons && !self.feedback.is_empty() {
            let before = self.feedback.len();
            self.feedback.retain(|entry| !in_range(&entry.date));
            if self.feedback.len() != before {
                changed = true;
            }
        }
        Ok(changed)
    }

    pub fn prune<T: TimeZone>(&mut self, now: &DateTime<T>) -> bool {
        let today = now.date_naive();
        let cutoff = today - Duration::days(RETENTION_DAYS - 1);
        let before_daily = self.daily.len();
        self.daily.retain(|date_str, _| {
            NaiveDate::parse_from_str(date_str, "%Y-%m-%d").is_ok_and(|d| d >= cutoff)
        });
        let before_app_usage = self.app_usage.len();
        self.app_usage.retain(|date, _| {
            NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok_and(|d| d >= cutoff)
        });
        let before_feedback = self.feedback.len();
        self.feedback.retain(|entry| {
            NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d").is_ok_and(|d| d >= cutoff)
        });
        let cutoff_ts = now.timestamp() - RETENTION_DAYS * 86_400;
        let before_sessions = self.sessions.len();
        self.sessions.retain(|_, s| s.last_activity >= cutoff_ts);
        let mut changed = self.app_usage.len() != before_app_usage
            || self.daily.len() != before_daily
            || self.feedback.len() != before_feedback
            || self.sessions.len() != before_sessions;
        if self.last_grant_ended_at.is_some_and(|ts| ts < cutoff_ts) {
            self.last_grant_ended_at = None;
            changed = true;
        }
        while self.seen_accepted.len() > MAX_SEEN_IDS {
            if let Some(first) = self.seen_accepted.iter().next().cloned() {
                self.seen_accepted.remove(&first);
                changed = true;
            } else {
                break;
            }
        }
        while self.seen_terminal.len() > MAX_SEEN_IDS {
            if let Some(first) = self.seen_terminal.iter().next().cloned() {
                self.seen_terminal.remove(&first);
                changed = true;
            } else {
                break;
            }
        }
        changed
    }

    pub fn record_gate_event<T: TimeZone>(&mut self, event: &GateEvent, at: &DateTime<T>) {
        if !self.is_collection_active() {
            return;
        }
        let date_key = local_date_key(at);
        match event {
            GateEvent::RequestAccepted {
                request_id,
                session_id,
                timestamp,
                ..
            } => {
                let record_attempts = self.can_record(Metric::Attempts);
                let record_quick = self.can_record(Metric::QuickReturns);
                let track_open = self.any_request_followup_metric_enabled();
                if !record_attempts && !record_quick && !track_open {
                    return;
                }
                if (record_attempts || record_quick) && !self.seen_accepted.insert(request_id.clone()) {
                    return;
                }
                if record_attempts {
                    let day = self.daily.entry(date_key.clone()).or_default();
                    *day.accepted_requests.get_or_insert(0) += 1;
                    let sess = self.sessions.entry(session_id.clone()).or_default();
                    *sess.accepted_requests.get_or_insert(0) += 1;
                    sess.last_activity = *timestamp;
                }
                if record_quick {
                    if let Some(prev_end) = self.last_grant_ended_at {
                        let delta = *timestamp - prev_end;
                        if (0..=QUICK_RETURN_WINDOW_SECS).contains(&delta) {
                            let day = self.daily.entry(date_key.clone()).or_default();
                            *day.quick_returns.get_or_insert(0) += 1;
                        }
                    }
                }
                if track_open {
                    self.open_requests.insert(
                        request_id.clone(),
                        OpenRequestMeta {
                            date_key,
                            generation: self.generation,
                            allowed_mask: self.metrics.to_mask(),
                        },
                    );
                }
            }
            GateEvent::StepResult {
                request_id,
                step,
                math_level,
                sudoku_blanks,
                solve_secs,
                timed_out,
                wrong_answer,
                succeeded,
                ..
            } => {
                // Only record steps for requests created in the current generation
                // (prevents pre-deletion in-flight requests from repopulating history).
                let Some(meta) = self.open_requests.get(request_id) else {
                    return;
                };
                if meta.generation != self.generation {
                    return;
                }
                let record_outcomes = self.can_record(Metric::PuzzleOutcomes)
                    && (meta.allowed_mask & Metric::PuzzleOutcomes.bit()) != 0;
                let record_times = self.can_record(Metric::PuzzleSolveTimes)
                    && (meta.allowed_mask & Metric::PuzzleSolveTimes.bit()) != 0;
                let record_breakdowns = self.can_record(Metric::PuzzleDifficultyBreakdowns)
                    && (meta.allowed_mask & Metric::PuzzleDifficultyBreakdowns.bit()) != 0;
                if !record_outcomes && !(record_times && *succeeded) {
                    return;
                }
                let day = self.daily.entry(meta.date_key.clone()).or_default();
                if record_outcomes {
                    let agg = day.puzzle_outcomes.get_or_insert_with(Default::default);
                    agg.attempts += 1;
                    if *succeeded {
                        agg.solved += 1;
                    }
                    if *timed_out {
                        agg.timeouts += 1;
                    }
                    if *wrong_answer {
                        agg.wrong_answers += 1;
                    }
                }
                if record_times && *succeeded {
                    let prev = day.puzzle_solve_seconds.unwrap_or(0);
                    day.puzzle_solve_seconds = Some(prev.saturating_add(*solve_secs));
                }
                if record_breakdowns {
                    let bucket_key = puzzle_bucket_key(*step, *math_level, *sudoku_blanks);
                    let bucket = day.puzzles.entry(bucket_key).or_default();
                    if record_outcomes {
                        *bucket.attempts.get_or_insert(0) += 1;
                        let solved = bucket.solved.get_or_insert(0);
                        if *succeeded {
                            *solved += 1;
                        }
                        let timeouts = bucket.timeouts.get_or_insert(0);
                        if *timed_out {
                            *timeouts += 1;
                        }
                        let wrong = bucket.wrong_answers.get_or_insert(0);
                        if *wrong_answer {
                            *wrong += 1;
                        }
                    }
                    if record_times && *succeeded {
                        let prev = bucket.total_solve_seconds.unwrap_or(0);
                        bucket.total_solve_seconds = Some(prev.saturating_add(*solve_secs));
                    }
                }
            }
            GateEvent::RequestTerminal {
                request_id,
                outcome,
                granted_secs,
                timestamp,
                ..
            } => {
                let Some(meta) = self.open_requests.remove(request_id) else {
                    return;
                };
                if meta.generation != self.generation {
                    return;
                }
                let effective_mask = if self.is_collection_active() {
                    self.metrics.to_mask() & meta.allowed_mask
                } else {
                    0
                };
                let allowed = |m: Metric| (effective_mask & m.bit()) != 0;
                let any_terminal = [
                    Metric::Grants,
                    Metric::GrantedSeconds,
                    Metric::Cancellations,
                    Metric::Failures,
                    Metric::Expirations,
                    Metric::Interruptions,
                    Metric::QuickReturns,
                ]
                .into_iter()
                .any(allowed);
                if !any_terminal || !self.seen_terminal.insert(request_id.clone()) {
                    return;
                }
                match outcome {
                    TerminalOutcome::Granted => {
                        if allowed(Metric::Grants) {
                            let day = self.daily.entry(meta.date_key.clone()).or_default();
                            *day.grants.get_or_insert(0) += 1;
                        }
                        if allowed(Metric::GrantedSeconds) {
                            let day = self.daily.entry(meta.date_key).or_default();
                            let prev = day.granted_seconds.unwrap_or(0);
                            day.granted_seconds = Some(prev.saturating_add(*granted_secs));
                        }
                        if allowed(Metric::QuickReturns) {
                            self.last_grant_ended_at =
                                Some(timestamp.saturating_add(*granted_secs as i64));
                        }
                    }
                    TerminalOutcome::Cancelled if allowed(Metric::Cancellations) => {
                        let day = self.daily.entry(meta.date_key).or_default();
                        *day.explicit_cancellations.get_or_insert(0) += 1;
                    }
                    TerminalOutcome::Failed if allowed(Metric::Failures) => {
                        let day = self.daily.entry(meta.date_key).or_default();
                        *day.failures.get_or_insert(0) += 1;
                    }
                    TerminalOutcome::Expired if allowed(Metric::Expirations) => {
                        let day = self.daily.entry(meta.date_key).or_default();
                        *day.expirations.get_or_insert(0) += 1;
                    }
                    TerminalOutcome::Invalidated if allowed(Metric::Interruptions) => {
                        let day = self.daily.entry(meta.date_key).or_default();
                        *day.interrupted_unknown.get_or_insert(0) += 1;
                    }
                    _ => {}
                }
            }
        }
        self.prune(at);
    }

    fn any_request_followup_metric_enabled(&self) -> bool {
        [
            Metric::Grants,
            Metric::GrantedSeconds,
            Metric::Cancellations,
            Metric::Failures,
            Metric::Expirations,
            Metric::Interruptions,
            Metric::QuickReturns,
            Metric::PuzzleOutcomes,
            Metric::PuzzleSolveTimes,
        ]
        .iter()
        .any(|&m| self.can_record(m))
    }

    pub fn record_rule_action<T: TimeZone>(
        &mut self,
        action: &Action,
        was_focusing: bool,
        at: &DateTime<T>,
    ) {
        if !self.is_collection_active() {
            return;
        }
        let date_key = local_date_key(at);
        match action {
            Action::EndFocus | Action::FinishEarly if was_focusing => {
                if self.can_record(Metric::EarlySessionEnds) {
                    let day = self.daily.entry(date_key).or_default();
                    *day.early_session_ends.get_or_insert(0) += 1;
                }
            }
            Action::Strict { enabled: false }
            | Action::Remove { .. }
            | Action::Group {
                change:
                    GroupEdit::Delete { .. }
                    | GroupEdit::Toggle { enabled: false, .. }
                    | GroupEdit::SetDefault { enabled: false, .. }
                    | GroupEdit::RemoveSite { .. }
                    | GroupEdit::RemoveApp { .. },
            } => {
                if self.can_record(Metric::DisabledLimits) {
                    let day = self.daily.entry(date_key).or_default();
                    *day.disabled_limits.get_or_insert(0) += 1;
                }
            }
            Action::Schedule { schedule } if !schedule.enabled => {
                if self.can_record(Metric::DisabledLimits) {
                    let day = self.daily.entry(date_key).or_default();
                    *day.disabled_limits.get_or_insert(0) += 1;
                }
            }
            Action::Resume { .. } => {
                // Early manual return updates last_grant_ended_at to now so quick-return
                // detection measures from when access actually ended.
                if self.can_record(Metric::QuickReturns)
                    && self
                        .last_grant_ended_at
                        .is_some_and(|end| end > at.timestamp())
                {
                    self.last_grant_ended_at = Some(at.timestamp());
                }
            }
            _ => {}
        }
        self.prune(at);
    }

    pub fn record_feedback<T: TimeZone>(
        &mut self,
        context: &str,
        reason: &str,
        at: &DateTime<T>,
    ) -> Result<(), String> {
        if !self.can_record(Metric::FeedbackReasons) {
            return Ok(());
        }
        let allowed = [
            "too_easy_to_continue",
            "puzzle_too_hard",
            "waited_too_long",
            "needed_blocked_tool",
            "break_ran_too_long",
            "blocker_malfunctioned",
        ];
        if !allowed.contains(&reason) {
            return Err("Unknown feedback option.".into());
        }
        let ctx = match context {
            "session_end" | "limit_disabled" => context,
            _ => return Err("Unknown feedback context.".into()),
        };
        self.feedback.push(FeedbackEntry {
            date: local_date_key(at),
            context: ctx.to_owned(),
            reason: reason.to_owned(),
        });
        self.prune(at);
        Ok(())
    }

    pub fn saved_metrics(&self) -> MetricSelection {
        let mut saved = MetricSelection { app_usage: !self.app_usage.is_empty(), ..MetricSelection::none() };
        for day in self.daily.values() {
            if day.accepted_requests.is_some() { saved.attempts = true; }
            if day.grants.is_some() { saved.grants = true; }
            if day.granted_seconds.is_some() { saved.granted_seconds = true; }
            if day.explicit_cancellations.is_some() { saved.cancellations = true; }
            if day.failures.is_some() { saved.failures = true; }
            if day.expirations.is_some() { saved.expirations = true; }
            if day.interrupted_unknown.is_some() { saved.interruptions = true; }
            if day.quick_returns.is_some() { saved.quick_returns = true; }
            if day.early_session_ends.is_some() { saved.early_session_ends = true; }
            if day.disabled_limits.is_some() { saved.disabled_limits = true; }
            if day.puzzle_outcomes.is_some() { saved.puzzle_outcomes = true; }
            if day.puzzle_solve_seconds.is_some() { saved.puzzle_solve_times = true; }
            if !day.puzzles.is_empty() { saved.puzzle_difficulty_breakdowns = true; }
        }
        if !self.feedback.is_empty() {
            saved.feedback_reasons = true;
        }
        saved
    }

    pub fn available_date_range(&self) -> Option<DateRange> {
        let mut dates: BTreeSet<&str> = self.daily.keys().map(|s| s.as_str()).collect();
        dates.extend(self.app_usage.keys().map(String::as_str));
        for entry in &self.feedback {
            dates.insert(entry.date.as_str());
        }
        let min_date = (*dates.iter().next()?).to_owned();
        let max_date = (*dates.iter().next_back()?).to_owned();
        Some(DateRange { min_date, max_date })
    }

    pub fn view<T: TimeZone>(&self, session_id: Option<&str>, at: &DateTime<T>) -> StatsView {
        let active = self.is_collection_active();
        let today_key = local_date_key(at);
        let today_summary = self.daily.get(&today_key);
        let session_attempts = (active && self.can_record(Metric::Attempts)).then(|| {
            session_id
                .and_then(|id| self.sessions.get(id))
                .and_then(|s| s.accepted_requests)
                .unwrap_or(0)
        });
        let today_attempts = (active && self.can_record(Metric::Attempts))
            .then(|| today_summary.and_then(|d| d.accepted_requests).unwrap_or(0));
        let today_grants = (active && self.can_record(Metric::Grants))
            .then(|| today_summary.and_then(|d| d.grants).unwrap_or(0));
        let today_granted_seconds = (active && self.can_record(Metric::GrantedSeconds))
            .then(|| today_summary.and_then(|d| d.granted_seconds).unwrap_or(0));

        let today_naive = at.date_naive();
        let mut weekly = Vec::with_capacity(7);
        for offset in (0..7).rev() {
            let day = today_naive - Duration::days(offset);
            let key = day.format("%Y-%m-%d").to_string();
            let entry = self.daily.get(&key);
            weekly.push(WeeklyDayView {
                date: key,
                accepted_requests: entry
                    .and_then(|d| d.accepted_requests)
                    .or_else(|| self.can_record(Metric::Attempts).then_some(0)),
                grants: entry
                    .and_then(|d| d.grants)
                    .or_else(|| self.can_record(Metric::Grants).then_some(0)),
                granted_seconds: entry
                    .and_then(|d| d.granted_seconds)
                    .or_else(|| self.can_record(Metric::GrantedSeconds).then_some(0)),
                quick_returns: entry
                    .and_then(|d| d.quick_returns)
                    .or_else(|| self.can_record(Metric::QuickReturns).then_some(0)),
                early_session_ends: entry.and_then(|d| d.early_session_ends)
                    .or_else(|| self.can_record(Metric::EarlySessionEnds).then_some(0)),
                disabled_limits: entry.and_then(|d| d.disabled_limits)
                    .or_else(|| self.can_record(Metric::DisabledLimits).then_some(0)),
            });
        }

        let feedback_count = (self.can_record(Metric::FeedbackReasons) || !self.feedback.is_empty())
            .then_some(self.feedback.len());

        StatsView {
            schema_version: self.schema_version,
            collection_mode: self.collection_mode,
            paused: self.paused,
            needs_collection_choice: self.needs_collection_choice,
            collect_statistics: active,
            any_metric_enabled: self.metrics.any(),
            metrics: self.metrics.clone(),
            show_attempt_warnings: self.show_attempt_warnings,
            privacy_revision: self.privacy_revision,
            session_attempts,
            today_attempts,
            today_grants,
            today_granted_seconds,
            last_grant_ended_at: self
                .can_record(Metric::QuickReturns)
                .then_some(self.last_grant_ended_at)
                .flatten(),
            feedback_count,
            weekly,
            available_date_range: self.available_date_range(),
            saved_metrics: self.saved_metrics(),
        }
    }

    pub fn export_json_at<T: TimeZone>(
        &mut self,
        tz_name: &str,
        now: &DateTime<T>,
    ) -> serde_json::Value {
        self.prune(now);
        self.export_json(tz_name)
    }

    pub fn export_csv_at<T: TimeZone>(&mut self, tz_name: &str, now: &DateTime<T>) -> String {
        self.prune(now);
        self.export_csv(tz_name)
    }

    /// Exports versioned, privacy-safe JSON containing local dates, time zone,
    /// metric definitions/units, counts, granted seconds, puzzle buckets, and feedback.
    /// Excludes target names, URLs, identifying data, and raw activity.
    pub fn export_json(&self, tz_name: &str) -> serde_json::Value {
        serde_json::json!({
            "schemaVersion": self.schema_version,
            "exportedAt": Local::now().to_rfc3339(),
            "timeZone": tz_name,
            "retentionDays": RETENTION_DAYS,
            "units": {
                "grantedSeconds": "seconds of access granted (after session-end clipping; not screen time)",
                "totalSolveSeconds": "seconds spent solving puzzles in each tier bucket",
                "quickReturns": "accepted requests within 300 seconds of a previous grant ending"
            },
            "daily": self.daily,
            "feedback": self.feedback,
        })
    }

    /// Exports privacy-safe CSV with matching daily totals, puzzle tier buckets, and local feedback.
    pub fn export_csv(&self, tz_name: &str) -> String {
        let mut out = String::from(
            "date,time_zone,accepted_requests,grants,access_granted_seconds,explicit_cancellations,failures,expirations,interrupted_unknown,quick_returns,early_session_ends,disabled_limits,puzzle_attempts,puzzle_solved,puzzle_solve_seconds,puzzle_timeouts,puzzle_buckets,feedback_reasons\n",
        );
        let safe_tz = tz_name.replace(',', "_");
        let mut dates: BTreeSet<String> = self.daily.keys().cloned().collect();
        for f in &self.feedback {
            dates.insert(f.date.clone());
        }
        let empty = DailySummary::default();
        let opt = |v: Option<u64>| v.map_or_else(String::new, |n| n.to_string());
        for date in dates {
            let d = self.daily.get(&date).unwrap_or(&empty);
            let p_attempts = d.puzzle_outcomes.as_ref().map(|p| p.attempts);
            let p_solved = d.puzzle_outcomes.as_ref().map(|p| p.solved);
            let p_timeouts = d.puzzle_outcomes.as_ref().map(|p| p.timeouts);
            let p_secs = d.puzzle_solve_seconds;
            let buckets = d
                .puzzles
                .iter()
                .map(|(k, b)| {
                    let mut parts = Vec::new();
                    if let (Some(a), Some(s), Some(to)) = (b.attempts, b.solved, b.timeouts) {
                        parts.push(format!("{a}a/{s}s/{to}to"));
                    }
                    if let Some(sec) = b.total_solve_seconds {
                        parts.push(format!("{sec}sec"));
                    }
                    format!("{k}={}", parts.join("/"))
                })
                .collect::<Vec<_>>()
                .join(";");
            let feedback = self
                .feedback
                .iter()
                .filter(|f| f.date == date)
                .map(|f| format!("{}:{}", f.context, f.reason))
                .collect::<Vec<_>>()
                .join(";");
            out.push_str(&format!(
                "{date},{safe_tz},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{buckets},{feedback}\n",
                opt(d.accepted_requests),
                opt(d.grants),
                opt(d.granted_seconds),
                opt(d.explicit_cancellations),
                opt(d.failures),
                opt(d.expirations),
                opt(d.interrupted_unknown),
                opt(d.quick_returns),
                opt(d.early_session_ends),
                opt(d.disabled_limits),
                opt(p_attempts),
                opt(p_solved),
                opt(p_secs),
                opt(p_timeouts),
            ));
        }
        out
    }

    pub fn prepare_export_at<T: TimeZone>(
        &mut self,
        req: &ExportRequest,
        now: &DateTime<T>,
    ) -> Result<(PreparedExport, bool), String> {
        let pruned = self.prune(now);
        let prepared = self.build_export(req, now)?;
        Ok((prepared, pruned))
    }

    fn build_export<T: TimeZone>(
        &self,
        req: &ExportRequest,
        now: &DateTime<T>,
    ) -> Result<PreparedExport, String> {
        let start = req
            .start_date
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| "Invalid start date.".to_string()))
            .transpose()?;
        let end = req
            .end_date
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| "Invalid end date.".to_string()))
            .transpose()?;
        if let (Some(s), Some(e)) = (start, end) {
            if s > e {
                return Err("Start date must be on or before end date.".into());
            }
        }
        let is_dev = req.kind == ExportKind::DeveloperReport;
        let ext = match req.format {
            ExportFormat::Json => "json",
            ExportFormat::Csv => "csv",
        };
        let default_filename = if is_dev {
            format!("nomore-pilot-report.{ext}")
        } else if req.include_dates {
            format!("nomore-statistics-{}.{ext}", local_date_key(now))
        } else {
            format!("nomore-statistics.{ext}")
        };

        // Effective metric allowlist: puzzleDifficultyBreakdowns requires puzzleOutcomes or puzzleSolveTimes.
        let sel = &req.metrics;
        let allow_breakdowns =
            sel.puzzle_difficulty_breakdowns && (sel.puzzle_outcomes || sel.puzzle_solve_times);

        let mut candidate_dates = BTreeSet::new();
        for d in self.daily.keys() {
            candidate_dates.insert(d.clone());
        }
        if sel.app_usage {
            candidate_dates.extend(self.app_usage.keys().cloned());
        }
        if sel.feedback_reasons {
            for f in &self.feedback {
                candidate_dates.insert(f.date.clone());
            }
        }
        let filtered_dates: Vec<(String, NaiveDate)> = candidate_dates
            .into_iter()
            .filter_map(|ds| {
                let d = NaiveDate::parse_from_str(&ds, "%Y-%m-%d").ok()?;
                if start.is_none_or(|s| d >= s) && end.is_none_or(|e| d <= e) {
                    Some((ds, d))
                } else {
                    None
                }
            })
            .collect();

        let range_start = start.or_else(|| filtered_dates.first().map(|(_, d)| *d));
        let range_end = end.or_else(|| filtered_dates.last().map(|(_, d)| *d));
        let period_days = match (range_start, range_end) {
            (Some(s), Some(e)) if e >= s => (e - s).num_days() as u64 + 1,
            _ => 0,
        };

        struct AllowDay {
            date_str: String,
            naive_date: NaiveDate,
            accepted_requests: Option<u64>,
            grants: Option<u64>,
            granted_seconds: Option<u64>,
            explicit_cancellations: Option<u64>,
            failures: Option<u64>,
            expirations: Option<u64>,
            interrupted_unknown: Option<u64>,
            quick_returns: Option<u64>,
            early_session_ends: Option<u64>,
            disabled_limits: Option<u64>,
            puzzle_outcomes: Option<PuzzleOutcomesSummary>,
            puzzle_solve_seconds: Option<u64>,
            puzzle_buckets: BTreeMap<String, PuzzleBucket>,
            feedback: Vec<(String, String)>,
            app_usage: Option<UsageComparison>,
        }

        let mut active_days: Vec<AllowDay> = Vec::new();
        for (date_str, naive_date) in &filtered_dates {
            let d = self.daily.get(date_str);
            let accepted_requests = sel.attempts.then(|| d.and_then(|x| x.accepted_requests)).flatten();
            let grants = sel.grants.then(|| d.and_then(|x| x.grants)).flatten();
            let granted_seconds = sel.granted_seconds.then(|| d.and_then(|x| x.granted_seconds)).flatten();
            let explicit_cancellations = sel.cancellations.then(|| d.and_then(|x| x.explicit_cancellations)).flatten();
            let failures = sel.failures.then(|| d.and_then(|x| x.failures)).flatten();
            let expirations = sel.expirations.then(|| d.and_then(|x| x.expirations)).flatten();
            let interrupted_unknown = sel.interruptions.then(|| d.and_then(|x| x.interrupted_unknown)).flatten();
            let quick_returns = sel.quick_returns.then(|| d.and_then(|x| x.quick_returns)).flatten();
            let early_session_ends = sel.early_session_ends.then(|| d.and_then(|x| x.early_session_ends)).flatten();
            let disabled_limits = sel.disabled_limits.then(|| d.and_then(|x| x.disabled_limits)).flatten();
            let puzzle_outcomes = sel
                .puzzle_outcomes
                .then(|| d.and_then(|x| x.puzzle_outcomes.clone()))
                .flatten();
            let puzzle_solve_seconds = sel
                .puzzle_solve_times
                .then(|| d.and_then(|x| x.puzzle_solve_seconds))
                .flatten();
            let mut puzzle_buckets = BTreeMap::new();
            if allow_breakdowns {
                if let Some(day) = d {
                    for (key, b) in &day.puzzles {
                        let filtered_b = PuzzleBucket {
                            attempts: sel.puzzle_outcomes.then_some(b.attempts).flatten(),
                            solved: sel.puzzle_outcomes.then_some(b.solved).flatten(),
                            timeouts: sel.puzzle_outcomes.then_some(b.timeouts).flatten(),
                            wrong_answers: sel.puzzle_outcomes.then_some(b.wrong_answers).flatten(),
                            total_solve_seconds: sel
                                .puzzle_solve_times
                                .then_some(b.total_solve_seconds)
                                .flatten(),
                        };
                        if !filtered_b.is_empty() {
                            puzzle_buckets.insert(key.clone(), filtered_b);
                        }
                    }
                }
            }
            let feedback: Vec<(String, String)> = if sel.feedback_reasons {
                self.feedback
                    .iter()
                    .filter(|f| &f.date == date_str)
                    .map(|f| (f.context.clone(), f.reason.clone()))
                    .collect()
            } else {
                Vec::new()
            };

            let app_usage = self.app_usage.get(date_str).filter(|_| sel.app_usage).map(|d| d.comparison);
            let has_any = app_usage.is_some() || accepted_requests.is_some()
                || grants.is_some()
                || granted_seconds.is_some()
                || explicit_cancellations.is_some()
                || failures.is_some()
                || expirations.is_some()
                || interrupted_unknown.is_some()
                || quick_returns.is_some()
                || early_session_ends.is_some()
                || disabled_limits.is_some()
                || puzzle_outcomes.is_some()
                || puzzle_solve_seconds.is_some()
                || !puzzle_buckets.is_empty()
                || !feedback.is_empty();

            if has_any {
                active_days.push(AllowDay {
                    date_str: date_str.clone(),
                    naive_date: *naive_date,
                    accepted_requests,
                    grants,
                    granted_seconds,
                    explicit_cancellations,
                    failures,
                    expirations,
                    interrupted_unknown,
                    quick_returns,
                    early_session_ends,
                    disabled_limits,
                    puzzle_outcomes,
                    puzzle_solve_seconds,
                    puzzle_buckets,
                    feedback,
                    app_usage,
                });
            }
        }

        if active_days.is_empty() {
            return Ok(PreparedExport {
                kind: req.kind,
                format: req.format,
                default_filename,
                is_empty: true,
                privacy_revision: self.privacy_revision,
                period_days,
                included_metrics: Vec::new(),
                content: String::new(),
            });
        }

        // Determine exactly which selected metrics actually have data.
        let mut included_metrics: Vec<String> = Vec::new();
        let has_attempts = active_days.iter().any(|d| d.accepted_requests.is_some());
        let has_grants = active_days.iter().any(|d| d.grants.is_some());
        let has_granted_secs = active_days.iter().any(|d| d.granted_seconds.is_some());
        let has_cancellations = active_days.iter().any(|d| d.explicit_cancellations.is_some());
        let has_failures = active_days.iter().any(|d| d.failures.is_some());
        let has_expirations = active_days.iter().any(|d| d.expirations.is_some());
        let has_interruptions = active_days.iter().any(|d| d.interrupted_unknown.is_some());
        let has_quick = active_days.iter().any(|d| d.quick_returns.is_some());
        let has_early = active_days.iter().any(|d| d.early_session_ends.is_some());
        let has_disabled = active_days.iter().any(|d| d.disabled_limits.is_some());
        let has_p_outcomes = active_days.iter().any(|d| d.puzzle_outcomes.is_some());
        let has_p_times = active_days.iter().any(|d| d.puzzle_solve_seconds.is_some());
        let has_p_buckets = active_days.iter().any(|d| !d.puzzle_buckets.is_empty());
        let has_feedback = active_days.iter().any(|d| !d.feedback.is_empty());
        let has_app_usage = active_days.iter().any(|d| d.app_usage.is_some());

        for (flag, name) in [
            (has_attempts, "attempts"),
            (has_grants, "grants"),
            (has_granted_secs, "grantedSeconds"),
            (has_cancellations, "cancellations"),
            (has_failures, "failures"),
            (has_expirations, "expirations"),
            (has_interruptions, "interruptions"),
            (has_quick, "quickReturns"),
            (has_early, "earlySessionEnds"),
            (has_disabled, "disabledLimits"),
            (has_p_outcomes, "puzzleOutcomes"),
            (has_p_times, "puzzleSolveTimes"),
            (has_p_buckets, "puzzleDifficultyBreakdowns"),
            (has_feedback, "feedbackReasons"),
            (has_app_usage, "appUsage"),
        ] {
            if flag {
                included_metrics.push(name.to_owned());
            }
        }

        let mut units = serde_json::Map::new();
        if has_app_usage {
            units.insert("appUsage".into(), serde_json::json!(
                "Active observation and configured-app foreground time in milliseconds, plus foreground visits. App protection includes permitted breaks during a block. Observation requires Nomore running."
            ));
        }
        if has_granted_secs {
            units.insert(
                "accessGrantedSeconds".into(),
                serde_json::json!("seconds of access granted (after session-end clipping; not screen time)"),
            );
        }
        if has_p_times {
            units.insert(
                "puzzleSolveSeconds".into(),
                serde_json::json!("seconds spent solving completed puzzles"),
            );
        }
        if has_quick {
            units.insert(
                "quickReturns".into(),
                serde_json::json!("accepted requests within 300 seconds of a previous grant ending"),
            );
        }

        let format_buckets_csv = |buckets: &BTreeMap<String, PuzzleBucket>| -> String {
            buckets
                .iter()
                .map(|(k, b)| {
                    let mut parts = Vec::new();
                    if let (Some(a), Some(s), Some(to), Some(wa)) =
                        (b.attempts, b.solved, b.timeouts, b.wrong_answers)
                    {
                        parts.push(format!("{a}a/{s}s/{to}to/{wa}wa"));
                    }
                    if let Some(sec) = b.total_solve_seconds {
                        parts.push(format!("{sec}sec"));
                    }
                    format!("{k}={}", parts.join("/"))
                })
                .collect::<Vec<_>>()
                .join(";")
        };

        let app_usage_totals = active_days.iter().filter_map(|day| day.app_usage).fold(
            UsageComparison::default(),
            |mut totals, day| { add_comparison(&mut totals, day); totals },
        );
        let app_usage_json = |usage: UsageComparison| serde_json::json!({
            "withoutAppProtection": usage[0],
            "withAppProtection": usage[1],
        });
        let aggregate_totals = || -> serde_json::Map<String, serde_json::Value> {
            let mut m = serde_json::Map::new();
            if has_app_usage { m.insert("appUsage".into(), app_usage_json(app_usage_totals)); }
            let sum_opt = |f: fn(&AllowDay) -> Option<u64>| -> Option<u64> {
                let vals: Vec<u64> = active_days.iter().filter_map(f).collect();
                (!vals.is_empty()).then(|| vals.into_iter().fold(0u64, u64::saturating_add))
            };
            if let Some(v) = sum_opt(|d| d.accepted_requests) { m.insert("acceptedRequests".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.grants) { m.insert("grants".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.granted_seconds) { m.insert("accessGrantedSeconds".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.explicit_cancellations) { m.insert("explicitCancellations".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.failures) { m.insert("failures".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.expirations) { m.insert("expirations".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.interrupted_unknown) { m.insert("interruptedUnknown".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.quick_returns) { m.insert("quickReturns".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.early_session_ends) { m.insert("earlySessionEnds".into(), serde_json::json!(v)); }
            if let Some(v) = sum_opt(|d| d.disabled_limits) { m.insert("disabledLimits".into(), serde_json::json!(v)); }
            if has_p_outcomes {
                let mut agg = PuzzleOutcomesSummary::default();
                for d in &active_days {
                    if let Some(ref po) = d.puzzle_outcomes {
                        agg.attempts = agg.attempts.saturating_add(po.attempts);
                        agg.solved = agg.solved.saturating_add(po.solved);
                        agg.timeouts = agg.timeouts.saturating_add(po.timeouts);
                        agg.wrong_answers = agg.wrong_answers.saturating_add(po.wrong_answers);
                    }
                }
                m.insert("puzzleOutcomes".into(), serde_json::json!(agg));
            }
            if let Some(v) = sum_opt(|d| d.puzzle_solve_seconds) {
                m.insert("puzzleSolveSeconds".into(), serde_json::json!(v));
            }
            if has_p_buckets {
                let mut combined: BTreeMap<String, PuzzleBucket> = BTreeMap::new();
                for d in &active_days {
                    for (k, b) in &d.puzzle_buckets {
                        let entry = combined.entry(k.clone()).or_default();
                        if let Some(a) = b.attempts {
                            entry.attempts = Some(entry.attempts.unwrap_or(0).saturating_add(a));
                        }
                        if let Some(s) = b.solved {
                            entry.solved = Some(entry.solved.unwrap_or(0).saturating_add(s));
                        }
                        if let Some(to) = b.timeouts {
                            entry.timeouts = Some(entry.timeouts.unwrap_or(0).saturating_add(to));
                        }
                        if let Some(wa) = b.wrong_answers {
                            entry.wrong_answers = Some(entry.wrong_answers.unwrap_or(0).saturating_add(wa));
                        }
                        if let Some(sec) = b.total_solve_seconds {
                            entry.total_solve_seconds =
                                Some(entry.total_solve_seconds.unwrap_or(0).saturating_add(sec));
                        }
                    }
                }
                m.insert("puzzleBuckets".into(), serde_json::json!(combined));
            }
            if has_feedback {
                let mut counts: BTreeMap<String, u64> = BTreeMap::new();
                for d in &active_days {
                    for (ctx, reason) in &d.feedback {
                        *counts.entry(format!("{ctx}:{reason}")).or_insert(0) += 1;
                    }
                }
                m.insert("feedbackReasons".into(), serde_json::json!(counts));
            }
            m
        };

        let day_to_json = |d: &AllowDay| -> serde_json::Map<String, serde_json::Value> {
            let mut m = serde_json::Map::new();
            if let Some(usage) = d.app_usage { m.insert("appUsage".into(), app_usage_json(usage)); }
            if let Some(v) = d.accepted_requests { m.insert("acceptedRequests".into(), serde_json::json!(v)); }
            if let Some(v) = d.grants { m.insert("grants".into(), serde_json::json!(v)); }
            if let Some(v) = d.granted_seconds { m.insert("accessGrantedSeconds".into(), serde_json::json!(v)); }
            if let Some(v) = d.explicit_cancellations { m.insert("explicitCancellations".into(), serde_json::json!(v)); }
            if let Some(v) = d.failures { m.insert("failures".into(), serde_json::json!(v)); }
            if let Some(v) = d.expirations { m.insert("expirations".into(), serde_json::json!(v)); }
            if let Some(v) = d.interrupted_unknown { m.insert("interruptedUnknown".into(), serde_json::json!(v)); }
            if let Some(v) = d.quick_returns { m.insert("quickReturns".into(), serde_json::json!(v)); }
            if let Some(v) = d.early_session_ends { m.insert("earlySessionEnds".into(), serde_json::json!(v)); }
            if let Some(v) = d.disabled_limits { m.insert("disabledLimits".into(), serde_json::json!(v)); }
            if let Some(ref po) = d.puzzle_outcomes { m.insert("puzzleOutcomes".into(), serde_json::json!(po)); }
            if let Some(v) = d.puzzle_solve_seconds { m.insert("puzzleSolveSeconds".into(), serde_json::json!(v)); }
            if !d.puzzle_buckets.is_empty() { m.insert("puzzleBuckets".into(), serde_json::json!(d.puzzle_buckets)); }
            if !d.feedback.is_empty() {
                let mut counts: BTreeMap<String, u64> = BTreeMap::new();
                for (ctx, reason) in &d.feedback {
                    *counts.entry(format!("{ctx}:{reason}")).or_insert(0) += 1;
                }
                m.insert("feedbackReasons".into(), serde_json::json!(counts));
            }
            m
        };

        let content = match (req.kind, req.format) {
            (ExportKind::DeveloperReport, ExportFormat::Json) => {
                let mut root = serde_json::Map::new();
                root.insert("reportType".into(), serde_json::json!("nomore-pilot-developer-report"));
                root.insert("schemaVersion".into(), serde_json::json!(self.schema_version));
                root.insert(
                    "granularity".into(),
                    serde_json::json!(if req.include_relative_days { "relative_days" } else { "totals" }),
                );
                root.insert("periodDays".into(), serde_json::json!(period_days));
                root.insert("includedMetrics".into(), serde_json::json!(included_metrics));
                if !units.is_empty() {
                    root.insert("units".into(), serde_json::Value::Object(units));
                }
                if req.include_relative_days {
                    let origin = range_start.unwrap_or_else(|| active_days[0].naive_date);
                    let days: Vec<serde_json::Value> = active_days
                        .iter()
                        .map(|d| {
                            let idx = (d.naive_date - origin).num_days().max(0) + 1;
                            let mut obj = serde_json::Map::new();
                            obj.insert("day".into(), serde_json::json!(format!("Day {idx}")));
                            obj.extend(day_to_json(d));
                            serde_json::Value::Object(obj)
                        })
                        .collect();
                    root.insert("days".into(), serde_json::Value::Array(days));
                } else {
                    root.insert("totals".into(), serde_json::Value::Object(aggregate_totals()));
                }
                serde_json::to_string_pretty(&serde_json::Value::Object(root))
                    .map_err(|e| e.to_string())?
            }
            (ExportKind::Personal, ExportFormat::Json) => {
                let mut root = serde_json::Map::new();
                root.insert("schemaVersion".into(), serde_json::json!(self.schema_version));
                if req.include_time_zone {
                    let tz = req.time_zone.as_deref().filter(|s| !s.is_empty()).unwrap_or("Local");
                    root.insert("timeZone".into(), serde_json::json!(tz));
                }
                root.insert("retentionDays".into(), serde_json::json!(RETENTION_DAYS));
                root.insert("includedMetrics".into(), serde_json::json!(included_metrics));
                if !units.is_empty() {
                    root.insert("units".into(), serde_json::Value::Object(units));
                }
                if req.include_dates {
                    let mut daily_map = serde_json::Map::new();
                    for d in &active_days {
                        let mut day_obj = day_to_json(d);
                        day_obj.remove("feedbackReasons");
                        if !day_obj.is_empty() {
                            daily_map.insert(d.date_str.clone(), serde_json::Value::Object(day_obj));
                        }
                    }
                    if !daily_map.is_empty() {
                        root.insert("daily".into(), serde_json::Value::Object(daily_map));
                    }
                    if has_feedback {
                        let fb: Vec<serde_json::Value> = active_days
                            .iter()
                            .flat_map(|d| {
                                d.feedback.iter().map(move |(ctx, reason)| {
                                    serde_json::json!({
                                        "date": d.date_str,
                                        "context": ctx,
                                        "reason": reason,
                                    })
                                })
                            })
                            .collect();
                        root.insert("feedback".into(), serde_json::Value::Array(fb));
                    }
                } else {
                    root.insert("periodDays".into(), serde_json::json!(period_days));
                    root.insert("totals".into(), serde_json::Value::Object(aggregate_totals()));
                }
                serde_json::to_string_pretty(&serde_json::Value::Object(root))
                    .map_err(|e| e.to_string())?
            }
            (_, ExportFormat::Csv) => {
                let per_day = if is_dev { req.include_relative_days } else { req.include_dates };
                let include_tz = !is_dev && req.include_time_zone;
                let safe_tz = req
                    .time_zone
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Local")
                    .replace([',', '\r', '\n'], "_");

                let mut cols: Vec<&str> = Vec::new();
                cols.push(if per_day { if is_dev { "day" } else { "date" } } else { "period_days" });
                if include_tz {
                    cols.push("time_zone");
                }
                if has_attempts { cols.push("accepted_requests"); }
                if has_grants { cols.push("grants"); }
                if has_granted_secs { cols.push("access_granted_seconds"); }
                if has_cancellations { cols.push("explicit_cancellations"); }
                if has_failures { cols.push("failures"); }
                if has_expirations { cols.push("expirations"); }
                if has_interruptions { cols.push("interrupted_unknown"); }
                if has_quick { cols.push("quick_returns"); }
                if has_early { cols.push("early_session_ends"); }
                if has_disabled { cols.push("disabled_limits"); }
                if has_p_outcomes {
                    cols.push("puzzle_attempts");
                    cols.push("puzzle_solved");
                    cols.push("puzzle_timeouts");
                    cols.push("puzzle_wrong_answers");
                }
                if has_p_times { cols.push("puzzle_solve_seconds"); }
                if has_p_buckets { cols.push("puzzle_buckets"); }
                if has_feedback { cols.push("feedback_reasons"); }

                if has_app_usage {
                    cols.extend([
                        "without_app_protection_observed_ms", "without_app_protection_app_ms",
                        "without_app_protection_visits", "with_app_protection_observed_ms",
                        "with_app_protection_app_ms", "with_app_protection_visits",
                    ]);
                }
                let append_usage = |row: &mut Vec<String>, usage: Option<UsageComparison>| {
                    if let Some(usage) = usage {
                        for mode in usage {
                            row.extend([mode.observed_ms, mode.app_ms, mode.visits].map(|n| n.to_string()));
                        }
                    } else {
                        row.extend(std::iter::repeat_n(String::new(), 6));
                    }
                };
                let mut csv = cols.join(",");
                csv.push('\n');

                let opt = |v: Option<u64>| v.map_or_else(String::new, |n| n.to_string());
                if per_day {
                    let origin = range_start.unwrap_or_else(|| active_days[0].naive_date);
                    for d in &active_days {
                        let mut row: Vec<String> = Vec::with_capacity(cols.len());
                        if is_dev {
                            let idx = (d.naive_date - origin).num_days().max(0) + 1;
                            row.push(format!("Day {idx}"));
                        } else {
                            row.push(d.date_str.clone());
                        }
                        if include_tz { row.push(safe_tz.clone()); }
                        if has_attempts { row.push(opt(d.accepted_requests)); }
                        if has_grants { row.push(opt(d.grants)); }
                        if has_granted_secs { row.push(opt(d.granted_seconds)); }
                        if has_cancellations { row.push(opt(d.explicit_cancellations)); }
                        if has_failures { row.push(opt(d.failures)); }
                        if has_expirations { row.push(opt(d.expirations)); }
                        if has_interruptions { row.push(opt(d.interrupted_unknown)); }
                        if has_quick { row.push(opt(d.quick_returns)); }
                        if has_early { row.push(opt(d.early_session_ends)); }
                        if has_disabled { row.push(opt(d.disabled_limits)); }
                        if has_p_outcomes {
                            row.push(opt(d.puzzle_outcomes.as_ref().map(|p| p.attempts)));
                            row.push(opt(d.puzzle_outcomes.as_ref().map(|p| p.solved)));
                            row.push(opt(d.puzzle_outcomes.as_ref().map(|p| p.timeouts)));
                            row.push(opt(d.puzzle_outcomes.as_ref().map(|p| p.wrong_answers)));
                        }
                        if has_p_times { row.push(opt(d.puzzle_solve_seconds)); }
                        if has_p_buckets { row.push(format_buckets_csv(&d.puzzle_buckets)); }
                        if has_feedback {
                            let mut counts: BTreeMap<String, u64> = BTreeMap::new();
                            for (ctx, reason) in &d.feedback {
                                *counts.entry(format!("{ctx}:{reason}")).or_insert(0) += 1;
                            }
                            let fb = counts
                                .into_iter()
                                .map(|(k, c)| if c > 1 { format!("{k}={c}") } else { k })
                                .collect::<Vec<_>>()
                                .join(";");
                            row.push(fb);
                        }
                        if has_app_usage { append_usage(&mut row, d.app_usage); }
                        csv.push_str(&row.join(","));
                        csv.push('\n');
                    }
                } else {
                    let totals = aggregate_totals();
                    let mut row: Vec<String> = Vec::with_capacity(cols.len());
                    row.push(period_days.to_string());
                    if include_tz { row.push(safe_tz); }
                    if has_attempts { row.push(totals.get("acceptedRequests").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_grants { row.push(totals.get("grants").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_granted_secs { row.push(totals.get("accessGrantedSeconds").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_cancellations { row.push(totals.get("explicitCancellations").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_failures { row.push(totals.get("failures").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_expirations { row.push(totals.get("expirations").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_interruptions { row.push(totals.get("interruptedUnknown").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_quick { row.push(totals.get("quickReturns").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_early { row.push(totals.get("earlySessionEnds").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_disabled { row.push(totals.get("disabledLimits").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_p_outcomes {
                        let po = totals.get("puzzleOutcomes");
                        row.push(po.and_then(|v| v["attempts"].as_u64()).map_or_else(String::new, |n| n.to_string()));
                        row.push(po.and_then(|v| v["solved"].as_u64()).map_or_else(String::new, |n| n.to_string()));
                        row.push(po.and_then(|v| v["timeouts"].as_u64()).map_or_else(String::new, |n| n.to_string()));
                        row.push(po.and_then(|v| v["wrongAnswers"].as_u64()).map_or_else(String::new, |n| n.to_string()));
                    }
                    if has_p_times { row.push(totals.get("puzzleSolveSeconds").and_then(|v| v.as_u64()).map_or_else(String::new, |n| n.to_string())); }
                    if has_p_buckets {
                        let buckets: BTreeMap<String, PuzzleBucket> = totals
                            .get("puzzleBuckets")
                            .and_then(|v| serde_json::from_value(v.clone()).ok())
                            .unwrap_or_default();
                        row.push(format_buckets_csv(&buckets));
                    }
                    if has_feedback {
                        let fb = totals
                            .get("feedbackReasons")
                            .and_then(|v| v.as_object())
                            .map(|obj| {
                                obj.iter()
                                    .map(|(k, c)| format!("{k}={}", c.as_u64().unwrap_or(0)))
                                    .collect::<Vec<_>>()
                                    .join(";")
                            })
                            .unwrap_or_default();
                        row.push(fb);
                    }
                    if has_app_usage { append_usage(&mut row, Some(app_usage_totals)); }
                    csv.push_str(&row.join(","));
                    csv.push('\n');
                }
                csv
            }
        };

        Ok(PreparedExport {
            kind: req.kind,
            format: req.format,
            default_filename,
            is_empty: false,
            privacy_revision: self.privacy_revision,
            period_days,
            included_metrics,
            content,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pomodoro, Rules, Schedule};
    use chrono::FixedOffset;

    fn accepted(req: &str, sess: &str, ts: i64) -> GateEvent {
        GateEvent::RequestAccepted {
            request_id: req.into(),
            session_id: sess.into(),
            target_kind: "site".into(),
            requested_minutes: 5,
            timestamp: ts,
        }
    }

    fn terminal(req: &str, sess: &str, outcome: TerminalOutcome, granted_secs: u64, ts: i64) -> GateEvent {
        GateEvent::RequestTerminal {
            request_id: req.into(),
            session_id: sess.into(),
            outcome,
            granted_secs,
            timestamp: ts,
        }
    }

    #[test]
    fn overnight_session_keeps_session_count_across_midnight_while_today_resets() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let before_midnight = tz.with_ymd_and_hms(2026, 11, 10, 23, 55, 0).unwrap();
        let after_midnight = tz.with_ymd_and_hms(2026, 11, 11, 0, 5, 0).unwrap();

        let mut store = StatsStore::with_all_metrics();
        store.record_gate_event(&accepted("r1", "manual:100", before_midnight.timestamp()), &before_midnight);
        store.record_gate_event(&accepted("r2", "manual:100", before_midnight.timestamp() + 30), &before_midnight);

        let v1 = store.view(Some("manual:100"), &before_midnight);
        assert_eq!(v1.session_attempts, Some(2));
        assert_eq!(v1.today_attempts, Some(2));

        // After midnight: same overnight session keeps 2 + 1 = 3, today resets to 1.
        store.record_gate_event(&accepted("r3", "manual:100", after_midnight.timestamp()), &after_midnight);
        let v2 = store.view(Some("manual:100"), &after_midnight);
        assert_eq!(v2.session_attempts, Some(3));
        assert_eq!(v2.today_attempts, Some(1));
    }

    #[test]
    fn dst_shift_uses_local_calendar_date_at_request_time() {
        // Simulate a timezone offset change (e.g., UTC-4 EDT -> UTC-5 EST around DST fallback).
        let edt = FixedOffset::west_opt(4 * 3600).unwrap();
        let est = FixedOffset::west_opt(5 * 3600).unwrap();
        let t1 = edt.with_ymd_and_hms(2026, 11, 1, 1, 30, 0).unwrap();
        let t2 = est.with_ymd_and_hms(2026, 11, 1, 1, 30, 0).unwrap();
        assert_eq!(t2.timestamp() - t1.timestamp(), 3600);

        let mut store = StatsStore::with_all_metrics();
        store.record_gate_event(&accepted("r1", "sched:999", t1.timestamp()), &t1);
        store.record_gate_event(&accepted("r2", "sched:999", t2.timestamp()), &t2);
        assert_eq!(store.daily["2026-11-01"].accepted_requests, Some(2));
        assert_eq!(store.view(Some("sched:999"), &t2).today_attempts, Some(2));
    }

    #[test]
    fn overlapping_schedules_and_pomodoro_rests_use_one_stable_session_id() {
        let t = Local.with_ymd_and_hms(2026, 11, 9, 10, 0, 0).unwrap();
        let mut r = Rules::default();
        r.schedule = Schedule {
            enabled: true,
            days: vec![0],
            start: 9 * 60,
            end: 17 * 60,
        };
        // Schedule only -> sched:...
        let sched_id = r.active_session_id(t).unwrap();
        assert!(sched_id.starts_with("sched:"));

        // Start Pomodoro overlapping the schedule -> Pomodoro takes precedence across focus & rest!
        r.pomodoro = Some(Pomodoro {
            started_at: t.timestamp(),
            focus_minutes: 25,
            break_minutes: 5,
            sessions: 2,
            block_during_rest: true,
        });
        let pomo_focus_id = r.active_session_id(t).unwrap();
        let pomo_rest_id = r.active_session_id(t + Duration::minutes(26)).unwrap();
        let pomo_focus2_id = r.active_session_id(t + Duration::minutes(31)).unwrap();
        assert!(pomo_focus_id.starts_with("pomo:"));
        assert_eq!(pomo_focus_id, pomo_rest_id);
        assert_eq!(pomo_focus_id, pomo_focus2_id);

        // Manual focus overlapping schedule -> manual takes precedence.
        r.pomodoro = None;
        r.focus_started_at = t.timestamp();
        r.focus_until = (t + Duration::minutes(30)).timestamp();
        assert_eq!(
            r.active_session_id(t).unwrap(),
            format!("manual:{}", t.timestamp())
        );
    }

    #[test]
    fn deduplicates_events_tracks_puzzle_buckets_quick_returns_and_limits() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 11, 12, 10, 0, 0).unwrap();
        let mut store = StatsStore::with_all_metrics();

        // Duplicate accepted events count once.
        store.record_gate_event(&accepted("r1", "manual:1", t0.timestamp()), &t0);
        store.record_gate_event(&accepted("r1", "manual:1", t0.timestamp() + 1), &t0);
        assert_eq!(store.daily["2026-11-12"].accepted_requests, Some(1));

        // Puzzle bucket recorded by size & tier.
        store.record_gate_event(
            &GateEvent::StepResult {
                request_id: "r1".into(),
                session_id: "manual:1".into(),
                step: Step::Sudoku,
                math_level: None,
                sudoku_blanks: Some(8),
                solve_secs: 14,
                timed_out: false,
                wrong_answer: false,
                succeeded: true,
                timestamp: t0.timestamp() + 14,
            },
            &t0,
        );
        // Grant 120s (clipped), duplicate terminal ignored.
        store.record_gate_event(&terminal("r1", "manual:1", TerminalOutcome::Granted, 120, t0.timestamp() + 30), &t0);
        store.record_gate_event(&terminal("r1", "manual:1", TerminalOutcome::Granted, 120, t0.timestamp() + 31), &t0);
        assert_eq!(store.daily["2026-11-12"].grants, Some(1));
        assert_eq!(store.daily["2026-11-12"].granted_seconds, Some(120));
        assert_eq!(store.daily["2026-11-12"].puzzles["sudoku4:8"].solved, Some(1));
        assert_eq!(store.daily["2026-11-12"].puzzles["sudoku4:8"].total_solve_seconds, Some(14));

        // Request accepted within 5 minutes of previous grant ending (ended at t0 + 150) -> quick return!
        let t_quick = t0 + Duration::seconds(200);
        store.record_gate_event(&accepted("r2", "manual:1", t_quick.timestamp()), &t_quick);
        assert_eq!(store.daily["2026-11-12"].quick_returns, Some(1));
        store.record_gate_event(&terminal("r2", "manual:1", TerminalOutcome::Cancelled, 0, t_quick.timestamp() + 5), &t_quick);
        assert_eq!(store.daily["2026-11-12"].explicit_cancellations, Some(1));

        // Early session end & disabled limits.
        store.record_rule_action(&Action::EndFocus, true, &t_quick);
        store.record_rule_action(&Action::Strict { enabled: false }, false, &t_quick);
        assert_eq!(store.daily["2026-11-12"].early_session_ends, Some(1));
        assert_eq!(store.daily["2026-11-12"].disabled_limits, Some(1));
    }

    #[test]
    fn disabled_collection_restart_interrupted_deletion_and_write_failure_resilience() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 11, 12, 12, 0, 0).unwrap();
        let tmp = std::env::temp_dir().join(format!("nomore-stats-test-{}.json", fastrand::u64(..)));

        let mut store = StatsStore::with_all_metrics();
        store.record_gate_event(&accepted("in-flight", "manual:5", t0.timestamp()), &t0);
        store.save(&tmp).unwrap();

        // Restart reconciles orphaned open request as interrupted_unknown.
        let mut reloaded = StatsStore::load(&tmp);
        assert_eq!(reloaded.daily["2026-11-12"].accepted_requests, Some(1));
        assert_eq!(reloaded.daily["2026-11-12"].interrupted_unknown, Some(1));

        // Deletion during an active request prevents that request from repopulating history.
        reloaded.record_gate_event(&accepted("pre-del", "manual:5", t0.timestamp() + 10), &t0);
        reloaded.delete_all();
        assert!(reloaded.daily.is_empty());
        assert!(reloaded.sessions.is_empty());
        reloaded.record_gate_event(&terminal("pre-del", "manual:5", TerminalOutcome::Granted, 300, t0.timestamp() + 40), &t0);
        assert!(reloaded.daily.is_empty(), "pre-deletion request must not repopulate history");

        // Disabled collection stops new storage and hides counters while keeping existing data.
        reloaded.record_gate_event(&accepted("kept", "manual:5", t0.timestamp() + 50), &t0);
        reloaded.set_preferences(Some(false), None);
        reloaded.record_gate_event(&accepted("ignored", "manual:5", t0.timestamp() + 60), &t0);
        assert_eq!(reloaded.daily["2026-11-12"].accepted_requests, Some(1));
        let view = reloaded.view(Some("manual:5"), &t0);
        assert_eq!(view.session_attempts, None);
        assert_eq!(view.today_attempts, None);

        // Write failure to nonexistent directory returns Err without panic.
        assert!(reloaded.save(Path::new("/nonexistent-nomore-dir/stats.json")).is_err());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn csv_and_json_exports_match_ui_exclude_targets_work_when_off_and_survive_opt_out_upgrade() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 11, 12, 14, 0, 0).unwrap();
        let tmp = std::env::temp_dir().join(format!("nomore-stats-export-{}.json", fastrand::u64(..)));

        let mut store = StatsStore::with_all_metrics();
        store.record_gate_event(&accepted("req-1", "manual:9", t0.timestamp()), &t0);
        store.record_gate_event(
            &GateEvent::StepResult {
                request_id: "req-1".into(),
                session_id: "manual:9".into(),
                step: Step::Math,
                math_level: Some(7),
                sudoku_blanks: None,
                solve_secs: 11,
                timed_out: false,
                wrong_answer: false,
                succeeded: true,
                timestamp: t0.timestamp() + 11,
            },
            &t0,
        );
        store.record_gate_event(&terminal("req-1", "manual:9", TerminalOutcome::Granted, 180, t0.timestamp() + 26), &t0);
        store.record_feedback("session_end", "needed_blocked_tool", &t0).unwrap();

        // Turn collection off — existing data must remain exportable and opt-out must survive save/reload.
        store.set_preferences(Some(false), Some(false));
        store.save(&tmp).unwrap();

        let reloaded = StatsStore::load(&tmp);
        assert!(!reloaded.is_collection_active());
        assert!(!reloaded.show_attempt_warnings);

        let view = reloaded.view(Some("manual:9"), &t0);
        let day_row = view.weekly.iter().find(|d| d.date == "2026-11-12").unwrap();
        assert_eq!(day_row.accepted_requests, Some(1));
        assert_eq!(day_row.grants, Some(1));
        assert_eq!(day_row.granted_seconds, Some(180));

        let json_export = reloaded.export_json("America/New_York");
        let json_str = serde_json::to_string(&json_export).unwrap();
        assert_eq!(json_export["timeZone"], "America/New_York");
        assert_eq!(json_export["daily"]["2026-11-12"]["acceptedRequests"], 1);
        assert_eq!(json_export["daily"]["2026-11-12"]["grants"], 1);
        assert_eq!(json_export["daily"]["2026-11-12"]["grantedSeconds"], 180);
        assert_eq!(json_export["daily"]["2026-11-12"]["puzzles"]["math:L7"]["solved"], 1);
        assert_eq!(json_export["feedback"][0]["reason"], "needed_blocked_tool");
        assert!(json_str.contains("access granted"));
        assert!(!json_str.contains("x.com") && !json_str.contains("reddit.com"));

        let csv_export = reloaded.export_csv("America/New_York");
        assert!(csv_export.starts_with("date,time_zone,accepted_requests,grants,access_granted_seconds,"));
        assert!(csv_export.contains(
            "2026-11-12,America/New_York,1,1,180,,,,,,,,1,1,11,0,math:L7=1a/1s/0to/11sec,session_end:needed_blocked_tool"
        ));
        assert!(!csv_export.contains("x.com") && !csv_export.contains("reddit.com"));

        // Turning collection off ignores new feedback submissions without failing.
        let mut opt_out = reloaded.clone();
        opt_out.record_feedback("limit_disabled", "waited_too_long", &t0).unwrap();
        assert_eq!(opt_out.feedback.len(), 1);
        assert!(opt_out.record_feedback("limit_disabled", "invalid_reason", &t0).is_ok()); // no-op when collection off

        // Delete stays deleted after restart; empty export stays valid.
        let mut after_delete = reloaded;
        after_delete.delete_all();
        after_delete.save(&tmp).unwrap();
        let restarted = StatsStore::load(&tmp);
        assert!(restarted.daily.is_empty());
        assert!(restarted.feedback.is_empty());
        assert_eq!(restarted.view(Some("manual:9"), &t0).feedback_count, None);
        assert!(!restarted.is_collection_active(), "opt-out survives deletion and restart");
        assert_eq!(restarted.export_csv("UTC").lines().count(), 1);
        assert!(restarted.export_json("UTC")["daily"].as_object().unwrap().is_empty());
        assert!(restarted.export_json("UTC")["feedback"].as_array().unwrap().is_empty());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn prune_enforces_28_day_retention_and_reports_changes() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let now = tz.with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap();
        let boundary_keep = now - Duration::days(RETENTION_DAYS - 1);
        let expired = now - Duration::days(RETENTION_DAYS);

        let mut store = StatsStore::default();
        store.daily.insert(local_date_key(&expired), DailySummary { accepted_requests: Some(5), ..Default::default() });
        store.daily.insert(local_date_key(&boundary_keep), DailySummary { accepted_requests: Some(2), ..Default::default() });
        store.feedback.push(FeedbackEntry { date: local_date_key(&expired), context: "session_end".into(), reason: "waited_too_long".into() });
        store.feedback.push(FeedbackEntry { date: local_date_key(&boundary_keep), context: "session_end".into(), reason: "puzzle_too_hard".into() });
        store.sessions.insert("old".into(), SessionSummary { accepted_requests: Some(3), last_activity: now.timestamp() - RETENTION_DAYS * 86_400 - 1 });
        store.sessions.insert("recent".into(), SessionSummary { accepted_requests: Some(1), last_activity: now.timestamp() - 60 });
        store.last_grant_ended_at = Some(now.timestamp() - RETENTION_DAYS * 86_400 - 1);

        assert!(store.prune(&now));
        assert!(!store.daily.contains_key(&local_date_key(&expired)));
        assert!(store.daily.contains_key(&local_date_key(&boundary_keep)));
        assert_eq!(store.feedback.len(), 1);
        assert_eq!(store.feedback[0].date, local_date_key(&boundary_keep));
        assert!(!store.sessions.contains_key("old"));
        assert!(store.sessions.contains_key("recent"));
        assert!(store.last_grant_ended_at.is_none());
        assert!(!store.prune(&now));

        // export_*_at also enforces retention before emitting output.
        store.daily.insert(local_date_key(&expired), DailySummary { accepted_requests: Some(9), ..Default::default() });
        let json_out = store.export_json_at("UTC", &now);
        assert!(json_out["daily"].get(local_date_key(&expired)).is_none());
        assert!(json_out["daily"].get(local_date_key(&boundary_keep)).is_some());

        store.daily.insert(local_date_key(&expired), DailySummary { accepted_requests: Some(9), ..Default::default() });
        let csv_out = store.export_csv_at("UTC", &now);
        assert!(!csv_out.contains(&local_date_key(&expired)));
        assert!(csv_out.contains(&local_date_key(&boundary_keep)));
    }

    #[test]
    fn new_store_starts_off_and_v1_migration_preserves_opt_out_or_pauses_collectors() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap();
        let tmp = std::env::temp_dir().join(format!("nomore-stats-v1-{}.json", fastrand::u64(..)));

        // New users start with collection off and all metrics disabled.
        let mut fresh = StatsStore::default();
        assert_eq!(fresh.collection_mode, CollectionMode::Off);
        assert!(!fresh.is_collection_active());
        assert!(!fresh.needs_collection_choice);
        assert!(!fresh.metrics.any());
        fresh.record_gate_event(&accepted("r-fresh", "manual:1", t0.timestamp()), &t0);
        assert!(fresh.daily.is_empty());

        // Legacy v1 store with collectStatistics: false preserves opt-out without prompting.
        fs::write(
            &tmp,
            serde_json::json!({
                "schemaVersion": 1,
                "collectStatistics": false,
                "showAttemptWarnings": false,
                "daily": { "2026-12-17": { "acceptedRequests": 4 } }
            })
            .to_string(),
        )
        .unwrap();
        let opted_out = StatsStore::load(&tmp);
        assert_eq!(opted_out.collection_mode, CollectionMode::Off);
        assert!(!opted_out.needs_collection_choice);
        assert!(!opted_out.is_collection_active());
        assert!(!opted_out.show_attempt_warnings);
        assert_eq!(opted_out.daily["2026-12-17"].accepted_requests, Some(4));

        // Legacy v1 store with collectStatistics: true preserves history and pauses new recording until chosen.
        fs::write(
            &tmp,
            serde_json::json!({
                "schemaVersion": 1,
                "collectStatistics": true,
                "showAttemptWarnings": true,
                "daily": { "2026-12-17": { "acceptedRequests": 3, "grants": 1, "failures": 0 } },
                "feedback": [{ "date": "2026-12-17", "context": "session_end", "reason": "puzzle_too_hard" }]
            })
            .to_string(),
        )
        .unwrap();
        let mut migrated = StatsStore::load(&tmp);
        assert!(migrated.needs_collection_choice);
        assert!(!migrated.is_collection_active());
        assert!(!migrated.metrics.any());
        assert_eq!(migrated.daily["2026-12-17"].accepted_requests, Some(3));
        assert_eq!(migrated.daily["2026-12-17"].failures, None, "v1 zero padding must not look like active metric");
        migrated.record_gate_event(&accepted("r-paused", "manual:2", t0.timestamp()), &t0);
        assert!(!migrated.daily.contains_key("2026-12-18"));

        // Choosing Custom with only PuzzleOutcomes does NOT silently enable PuzzleSolveTimes or PuzzleDifficultyBreakdowns.
        migrated.apply_preferences_patch(&StatsPreferencesPatch {
            collection_mode: Some(CollectionMode::Custom),
            confirm_choice: Some(true),
            metrics: Some(MetricSelectionPatch {
                puzzle_outcomes: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
        assert!(!migrated.needs_collection_choice);
        assert!(migrated.is_collection_active());
        assert!(migrated.metrics.puzzle_outcomes);
        assert!(!migrated.metrics.puzzle_solve_times);
        assert!(!migrated.metrics.puzzle_difficulty_breakdowns);
        assert!(!migrated.metrics.attempts);

        // Master pause stops recording without clearing metric selections.
        migrated.apply_preferences_patch(&StatsPreferencesPatch {
            paused: Some(true),
            ..Default::default()
        });
        assert!(!migrated.is_collection_active());
        assert!(migrated.metrics.puzzle_outcomes);
        migrated.record_gate_event(&accepted("r-master-paused", "manual:2", t0.timestamp()), &t0);
        assert!(!migrated.daily.contains_key("2026-12-18"));

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn enforces_no_skipped_values_inflight_opt_out_unavailable_vs_zero_and_selective_deletion() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap();
        let t_day2 = tz.with_ymd_and_hms(2026, 12, 19, 10, 0, 0).unwrap();

        // 1. Track ONLY puzzleSolveTimes (no attempts, no outcomes, no breakdowns, no quickReturns).
        let mut store = StatsStore::default();
        store.apply_preferences_patch(&StatsPreferencesPatch {
            collection_mode: Some(CollectionMode::Custom),
            confirm_choice: Some(true),
            metrics: Some(MetricSelectionPatch {
                puzzle_solve_times: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
        store.record_gate_event(&accepted("r1", "manual:1", t0.timestamp()), &t0);
        store.record_gate_event(
            &GateEvent::StepResult {
                request_id: "r1".into(),
                session_id: "manual:1".into(),
                step: Step::Math,
                math_level: Some(4),
                sudoku_blanks: None,
                solve_secs: 15,
                timed_out: false,
                wrong_answer: false,
                succeeded: true,
                timestamp: t0.timestamp() + 15,
            },
            &t0,
        );
        store.record_gate_event(&terminal("r1", "manual:1", TerminalOutcome::Granted, 300, t0.timestamp() + 30), &t0);

        // No skipped values, identifiers, or supporting timestamps stored!
        assert!(store.sessions.is_empty(), "attempts off must not store session entries");
        assert!(store.last_grant_ended_at.is_none(), "quickReturns off must not store break-end timestamp");
        let day1 = &store.daily["2026-12-18"];
        assert_eq!(day1.accepted_requests, None);
        assert_eq!(day1.grants, None);
        assert_eq!(day1.puzzle_outcomes, None);
        assert!(day1.puzzles.is_empty(), "difficulty breakdowns off must not store math:L4 key");
        assert_eq!(day1.puzzle_solve_seconds, Some(15));
        let serialized = serde_json::to_string(&store).unwrap();
        assert!(!serialized.contains("math:L4"));
        assert!(!serialized.contains("acceptedRequests"));
        assert!(!serialized.contains("lastGrantEndedAt"));

        // Disabled metrics are unavailable (None) in StatsView, never 0!
        let view = store.view(Some("manual:1"), &t0);
        assert_eq!(view.session_attempts, None);
        assert_eq!(view.today_attempts, None);
        assert_eq!(view.today_grants, None);
        assert_eq!(view.today_granted_seconds, None);
        assert_eq!(view.last_grant_ended_at, None);
        assert_eq!(view.weekly.last().unwrap().accepted_requests, None);

        // 2. Opting out mid-request stops recording for that in-flight request even if re-enabled!
        store.apply_preferences_patch(&StatsPreferencesPatch {
            metrics: Some(MetricSelectionPatch {
                attempts: Some(true),
                grants: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
        store.record_gate_event(&accepted("r-inflight", "manual:2", t_day2.timestamp()), &t_day2);
        // Disable grants mid-request, then re-enable grants before terminal arrives.
        store.apply_preferences_patch(&StatsPreferencesPatch {
            metrics: Some(MetricSelectionPatch {
                grants: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        });
        store.apply_preferences_patch(&StatsPreferencesPatch {
            metrics: Some(MetricSelectionPatch {
                grants: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
        store.record_gate_event(&terminal("r-inflight", "manual:2", TerminalOutcome::Granted, 120, t_day2.timestamp() + 20), &t_day2);
        assert_eq!(store.daily["2026-12-19"].accepted_requests, Some(1));
        assert_eq!(store.daily["2026-12-19"].grants, None, "metric opted-out mid-request must not record on completion");

        // 3. Selective deletion deletes only selected metric/date scope and prevents repopulation.
        store.record_gate_event(&accepted("r-keep", "manual:2", t_day2.timestamp() + 30), &t_day2);
        store.record_gate_event(&terminal("r-keep", "manual:2", TerminalOutcome::Granted, 60, t_day2.timestamp() + 50), &t_day2);
        store.record_gate_event(&accepted("r-pre-sel-del", "manual:2", t_day2.timestamp() + 60), &t_day2);
        let changed = store
            .delete_selected(&DeleteSelectedRequest {
                metrics: MetricSelection {
                    attempts: true,
                    ..Default::default()
                },
                start_date: Some("2026-12-19".into()),
                end_date: Some("2026-12-19".into()),
            })
            .unwrap();
        assert!(changed);
        assert_eq!(store.daily["2026-12-19"].accepted_requests, None);
        assert_eq!(store.daily["2026-12-19"].grants, Some(1));
        assert_eq!(store.daily["2026-12-18"].puzzle_solve_seconds, Some(15));
        assert!(store.sessions.is_empty());
        // In-flight pre-deletion request cannot repopulate history.
        store.record_gate_event(&terminal("r-pre-sel-del", "manual:2", TerminalOutcome::Granted, 60, t_day2.timestamp() + 90), &t_day2);
        assert_eq!(store.daily["2026-12-19"].grants, Some(1));
    }

    #[test]
    fn each_metric_alone_records_only_its_own_fields_and_ignores_others() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let t0 = tz.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap();

        for metric in Metric::ALL {
            let mut sel = MetricSelection::none();
            sel.set(metric, true);
            let mut store = StatsStore {
                collection_mode: CollectionMode::Custom,
                metrics: sel,
                ..StatsStore::default()
            };

            // Drive every event type!
            store.record_gate_event(&accepted("r-grant", "manual:1", t0.timestamp()), &t0);
            store.record_gate_event(
                &GateEvent::StepResult {
                    request_id: "r-grant".into(),
                    session_id: "manual:1".into(),
                    step: Step::Math,
                    math_level: Some(3),
                    sudoku_blanks: None,
                    solve_secs: 9,
                    timed_out: false,
                    wrong_answer: false,
                    succeeded: true,
                    timestamp: t0.timestamp() + 9,
                },
                &t0,
            );
            store.record_gate_event(&terminal("r-grant", "manual:1", TerminalOutcome::Granted, 120, t0.timestamp() + 25), &t0);
            // Quick return + cancel, fail, expire, invalidate
            store.record_gate_event(&accepted("r-cancel", "manual:1", t0.timestamp() + 160), &t0);
            store.record_gate_event(&terminal("r-cancel", "manual:1", TerminalOutcome::Cancelled, 0, t0.timestamp() + 165), &t0);
            store.record_gate_event(&accepted("r-fail", "manual:1", t0.timestamp() + 170), &t0);
            store.record_gate_event(&terminal("r-fail", "manual:1", TerminalOutcome::Failed, 0, t0.timestamp() + 175), &t0);
            store.record_gate_event(&accepted("r-exp", "manual:1", t0.timestamp() + 180), &t0);
            store.record_gate_event(&terminal("r-exp", "manual:1", TerminalOutcome::Expired, 0, t0.timestamp() + 185), &t0);
            store.record_gate_event(&accepted("r-inv", "manual:1", t0.timestamp() + 190), &t0);
            store.record_gate_event(&terminal("r-inv", "manual:1", TerminalOutcome::Invalidated, 0, t0.timestamp() + 195), &t0);
            store.record_rule_action(&Action::EndFocus, true, &t0);
            store.record_rule_action(&Action::Strict { enabled: false }, false, &t0);
            store.record_feedback("session_end", "puzzle_too_hard", &t0).unwrap();

            let day = store.daily.get("2026-12-18");
            assert_eq!(day.and_then(|d| d.accepted_requests).is_some(), metric == Metric::Attempts);
            assert_eq!(day.and_then(|d| d.grants).is_some(), metric == Metric::Grants);
            assert_eq!(day.and_then(|d| d.granted_seconds).is_some(), metric == Metric::GrantedSeconds);
            assert_eq!(day.and_then(|d| d.explicit_cancellations).is_some(), metric == Metric::Cancellations);
            assert_eq!(day.and_then(|d| d.failures).is_some(), metric == Metric::Failures);
            assert_eq!(day.and_then(|d| d.expirations).is_some(), metric == Metric::Expirations);
            assert_eq!(day.and_then(|d| d.interrupted_unknown).is_some(), metric == Metric::Interruptions);
            assert_eq!(day.and_then(|d| d.quick_returns).is_some(), metric == Metric::QuickReturns);
            assert_eq!(day.and_then(|d| d.early_session_ends).is_some(), metric == Metric::EarlySessionEnds);
            assert_eq!(day.and_then(|d| d.disabled_limits).is_some(), metric == Metric::DisabledLimits);
            assert_eq!(day.and_then(|d| d.puzzle_outcomes.as_ref()).is_some(), metric == Metric::PuzzleOutcomes);
            assert_eq!(day.and_then(|d| d.puzzle_solve_seconds).is_some(), metric == Metric::PuzzleSolveTimes);
            assert!(day.is_none_or(|d| d.puzzles.is_empty()), "breakdown alone must store nothing");
            assert_eq!(!store.feedback.is_empty(), metric == Metric::FeedbackReasons);
            assert_eq!(!store.sessions.is_empty(), metric == Metric::Attempts);
            assert_eq!(store.last_grant_ended_at.is_some(), metric == Metric::QuickReturns);
        }
    }

    #[test]
    fn app_usage_reports_exclude_app_identity_and_hour_buckets() {
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 14, 14, 0, 0).unwrap();
        let mut store = StatsStore::with_all_metrics();
        let target = "app:example.personal";
        for tick in [0, 2_000] {
            store.usage_sampler.record(
                &mut store.app_usage,
                now + Duration::milliseconds(tick as i64),
                tick,
                true,
                false,
                Some(target.into()),
            );
        }
        let selected = MetricSelection { app_usage: true, ..MetricSelection::none() };
        let request = ExportRequest {
            metrics: selected.clone(),
            include_relative_days: true,
            ..ExportRequest::default()
        };
        let (export, _) = store.prepare_export_at(&request, &now).unwrap();
        assert_eq!(export.included_metrics, ["appUsage"]);
        assert!(!export.content.contains(target));
        assert!(!export.content.contains("2026-12-14"));
        let report: serde_json::Value = serde_json::from_str(&export.content).unwrap();
        let usage = &report["days"][0]["appUsage"];
        assert_eq!(usage["withoutAppProtection"]["observedMs"], 2_000);
        assert_eq!(usage["withoutAppProtection"]["appMs"], 2_000);
        assert_eq!(usage["withoutAppProtection"]["visits"], 1);
        assert!(usage.get("hours").is_none());

        assert!(store.delete_selected(&DeleteSelectedRequest {
            metrics: selected,
            start_date: Some("2026-12-14".into()),
            end_date: Some("2026-12-14".into()),
        }).unwrap());
        assert!(!store.saved_metrics().app_usage);
        assert_eq!(store.usage_sampler, UsageSampler::default());
    }

    #[test]
    fn developer_report_and_personal_export_allowlists_and_acceptance_cases() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let d1 = tz.with_ymd_and_hms(2026, 12, 12, 10, 0, 0).unwrap();
        let d2 = tz.with_ymd_and_hms(2026, 12, 13, 10, 0, 0).unwrap(); // attempts ONLY, no puzzle solve time!
        let d3 = tz.with_ymd_and_hms(2026, 12, 14, 10, 0, 0).unwrap();
        let expired = tz.with_ymd_and_hms(2026, 11, 1, 10, 0, 0).unwrap();

        // Acceptance case 1: Volunteer tracks attempts and puzzle time locally,
        // exports ONLY puzzle time for the last week, and keeps attempts private.
        let mut store = StatsStore {
            collection_mode: CollectionMode::Custom,
            metrics: MetricSelection {
                attempts: true,
                puzzle_solve_times: true,
                ..Default::default()
            },
            ..StatsStore::default()
        };
        // Day 1 (2026-12-12): attempt + 12s puzzle solve.
        store.record_gate_event(&accepted("r1", "manual:1", d1.timestamp()), &d1);
        store.record_gate_event(
            &GateEvent::StepResult {
                request_id: "r1".into(),
                session_id: "manual:1".into(),
                step: Step::Math,
                math_level: Some(2),
                sudoku_blanks: None,
                solve_secs: 12,
                timed_out: false,
                wrong_answer: false,
                succeeded: true,
                timestamp: d1.timestamp() + 12,
            },
            &d1,
        );
        // Day 2 (2026-12-13): ONLY attempt (cancelled before solving puzzle).
        store.record_gate_event(&accepted("r2", "manual:2", d2.timestamp()), &d2);
        // Day 3 (2026-12-14): attempt + 20s puzzle solve.
        store.record_gate_event(&accepted("r3", "manual:3", d3.timestamp()), &d3);
        store.record_gate_event(
            &GateEvent::StepResult {
                request_id: "r3".into(),
                session_id: "manual:3".into(),
                step: Step::Sudoku,
                math_level: None,
                sudoku_blanks: Some(8),
                solve_secs: 20,
                timed_out: false,
                wrong_answer: false,
                succeeded: true,
                timestamp: d3.timestamp() + 20,
            },
            &d3,
        );

        // Inject an expired entry right before export to confirm prepare_export_at enforces 28-day retention.
        store.daily.insert(
            local_date_key(&expired),
            DailySummary {
                puzzle_solve_seconds: Some(999),
                ..Default::default()
            },
        );

        // Totals-only Developer Report with ONLY puzzleSolveTimes selected.
        let (dev_totals_json, pruned) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::DeveloperReport,
                    format: ExportFormat::Json,
                    start_date: Some("2026-12-12".into()),
                    end_date: Some("2026-12-18".into()),
                    metrics: MetricSelection {
                        puzzle_solve_times: true,
                        ..Default::default()
                    },
                    include_relative_days: false,
                    include_dates: true,     // ignored for developer reports!
                    include_time_zone: true, // ignored for developer reports!
                    time_zone: Some("America/New_York".into()),
                },
                &d3,
            )
            .unwrap();
        assert!(pruned, "expired entry must be pruned before export");
        assert!(!dev_totals_json.is_empty);
        assert_eq!(dev_totals_json.default_filename, "nomore-pilot-report.json");
        assert_eq!(dev_totals_json.period_days, 7);
        assert_eq!(dev_totals_json.included_metrics, vec!["puzzleSolveTimes"]);
        let parsed: serde_json::Value = serde_json::from_str(&dev_totals_json.content).unwrap();
        assert_eq!(parsed["granularity"], "totals");
        assert_eq!(parsed["totals"]["puzzleSolveSeconds"], 32);
        assert!(parsed["totals"].get("acceptedRequests").is_none());
        assert!(parsed["totals"].get("puzzleOutcomes").is_none());
        assert!(parsed["totals"].get("puzzleBuckets").is_none());
        assert!(parsed.get("timeZone").is_none());
        assert!(parsed.get("exportedAt").is_none());
        assert!(!dev_totals_json.content.contains("2026-12"));
        assert!(!dev_totals_json.content.contains("America/New_York"));
        assert!(!dev_totals_json.content.contains("manual:"));
        assert!(!dev_totals_json.content.contains("999"));

        // Relative-days Developer Report (CSV & JSON): must emit Day 1 and Day 3,
        // and MUST OMIT Day 2 (2026-12-13) which only had excluded `attempts`!
        let (dev_days_json, _) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::DeveloperReport,
                    format: ExportFormat::Json,
                    start_date: Some("2026-12-12".into()),
                    end_date: Some("2026-12-18".into()),
                    metrics: MetricSelection {
                        puzzle_solve_times: true,
                        ..Default::default()
                    },
                    include_relative_days: true,
                    ..Default::default()
                },
                &d3,
            )
            .unwrap();
        let days_parsed: serde_json::Value = serde_json::from_str(&dev_days_json.content).unwrap();
        let days_arr = days_parsed["days"].as_array().unwrap();
        assert_eq!(days_arr.len(), 2, "Day 2 with only excluded attempts must be omitted");
        assert_eq!(days_arr[0]["day"], "Day 1");
        assert_eq!(days_arr[0]["puzzleSolveSeconds"], 12);
        assert_eq!(days_arr[1]["day"], "Day 3");
        assert_eq!(days_arr[1]["puzzleSolveSeconds"], 20);
        assert!(!dev_days_json.content.contains("2026-12"));

        let (dev_days_csv, _) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::DeveloperReport,
                    format: ExportFormat::Csv,
                    start_date: Some("2026-12-12".into()),
                    end_date: Some("2026-12-18".into()),
                    metrics: MetricSelection {
                        puzzle_solve_times: true,
                        ..Default::default()
                    },
                    include_relative_days: true,
                    ..Default::default()
                },
                &d3,
            )
            .unwrap();
        assert_eq!(dev_days_csv.default_filename, "nomore-pilot-report.csv");
        assert_eq!(
            dev_days_csv.content,
            "day,puzzle_solve_seconds\nDay 1,12\nDay 3,20\n"
        );

        // Empty selection produces is_empty = true.
        let (empty_rep, _) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::DeveloperReport,
                    format: ExportFormat::Json,
                    metrics: MetricSelection::none(),
                    ..Default::default()
                },
                &d3,
            )
            .unwrap();
        assert!(empty_rep.is_empty);

        // PuzzleDifficultyBreakdowns alone produces is_empty = true.
        let (bd_alone, _) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::DeveloperReport,
                    format: ExportFormat::Json,
                    metrics: MetricSelection {
                        puzzle_difficulty_breakdowns: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                &d3,
            )
            .unwrap();
        assert!(bd_alone.is_empty);

        // Personal export includes dates & timeZone only when explicitly chosen.
        let (personal_json, _) = store
            .prepare_export_at(
                &ExportRequest {
                    kind: ExportKind::Personal,
                    format: ExportFormat::Json,
                    start_date: Some("2026-12-12".into()),
                    end_date: Some("2026-12-14".into()),
                    metrics: MetricSelection {
                        attempts: true,
                        ..Default::default()
                    },
                    include_dates: true,
                    include_time_zone: true,
                    time_zone: Some("UTC".into()),
                    ..Default::default()
                },
                &d3,
            )
            .unwrap();
        assert_eq!(personal_json.default_filename, "nomore-statistics-2026-12-14.json");
        let p_val: serde_json::Value = serde_json::from_str(&personal_json.content).unwrap();
        assert_eq!(p_val["timeZone"], "UTC");
        assert_eq!(p_val["daily"]["2026-12-13"]["acceptedRequests"], 1);
        assert!(p_val["daily"]["2026-12-12"].get("puzzleSolveSeconds").is_none());
    }
}
