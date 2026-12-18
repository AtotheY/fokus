//! Versioned timing and difficulty policy for unlock challenges.
//!
//! All pilot timing values, final-wait thresholds, retry allowances, and math
//! progression bounds live here so both the helper gate and settings previews
//! derive from one pure source of truth.

use crate::{sudoku, Rules, Step};
use serde::{Deserialize, Serialize};

pub const POLICY_VERSION: u32 = 2;
pub const RETRY_PENALTY_SECS: u64 = 15;
pub const MAX_STEP_FAILURES: u8 = 2;
pub const CONFIRMATION_WINDOW_SECS: u64 = 60;
pub const LONG_SEQUENCE_MIN_SECS: u64 = 90;
pub const LONG_SEQUENCE_DEADLINE_SECS: u64 = 480;
pub const LONG_SEQUENCE_STEP_COUNT: usize = 6;
pub const MAX_PROFILE_STEPS: usize = 10;
pub const MAX_WAIT_SECS: u64 = 3600;
pub const DEFAULT_WAIT_ONLY_SECS: u64 = 15;
pub const MIGRATED_PROFILE_ID: &str = "migrated-default";
pub const MIGRATED_PROFILE_NAME: &str = "Standard unlock";
pub const QUICK_PAUSE_PROFILE_ID: &str = "quick-pause";
pub const GENTLE_CHECK_PROFILE_ID: &str = "gentle-check";
pub const COMPLETE_BAN_PROFILE_ID: &str = "complete-ban";

fn default_profile_revision() -> u64 {
    1
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockerMode {
    #[default]
    Reducer,
    CompleteBan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SudokuSize {
    #[serde(rename = "4x4", alias = "mini", alias = "Mini")]
    Mini,
    #[serde(rename = "6x6", alias = "medium", alias = "Medium")]
    Medium,
    #[serde(rename = "9x9", alias = "classic", alias = "Classic")]
    Classic,
}

impl SudokuSize {
    pub const fn to_sudoku_size(self) -> sudoku::Size {
        match self {
            Self::Mini => sudoku::Size::Mini,
            Self::Medium => sudoku::Size::Medium,
            Self::Classic => sudoku::Size::Classic,
        }
    }

    pub const fn from_step(step: Step) -> Option<Self> {
        match step {
            Step::Math => None,
            Step::Sudoku => Some(Self::Mini),
            Step::Sudoku6 => Some(Self::Medium),
            Step::Sudoku9 => Some(Self::Classic),
        }
    }

    pub const fn to_step(self) -> Step {
        match self {
            Self::Mini => Step::Sudoku,
            Self::Medium => Step::Sudoku6,
            Self::Classic => Step::Sudoku9,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mini => "4×4",
            Self::Medium => "6×6",
            Self::Classic => "9×9",
        }
    }
}

pub const fn sudoku_tier_label(tier: u8) -> &'static str {
    match tier {
        6 => "Easy",
        8 => "Medium",
        10 => "Hard",
        _ => "Custom",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProfileStepKind {
    Math {
        level: u8,
    },
    Sudoku {
        size: SudokuSize,
        tier: u8,
    },
    #[serde(rename_all = "camelCase")]
    Wait {
        duration_secs: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStep {
    pub id: String,
    #[serde(flatten)]
    pub kind: ProfileStepKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockerProfile {
    pub id: String,
    pub name: String,
    #[serde(default = "default_profile_revision")]
    pub revision: u64,
    #[serde(default)]
    pub mode: BlockerMode,
    #[serde(default)]
    pub steps: Vec<ProfileStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_wait_secs: Option<u64>,
    #[serde(default)]
    pub archived: bool,
}

impl BlockerProfile {
    pub fn is_complete_ban(&self) -> bool {
        self.mode == BlockerMode::CompleteBan
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStepPreview {
    pub id: String,
    pub step_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<SudokuSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blanks: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u64>,
    pub minimum_secs: u64,
    pub deadline_secs: u64,
    pub is_final_wait: bool,
    pub is_required_wait: bool,
    pub merged: bool,
    pub floor_raised: bool,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePreview {
    pub policy_version: u32,
    pub profile_id: String,
    pub revision: u64,
    pub mode: BlockerMode,
    pub steps: Vec<ProfileStepPreview>,
    pub puzzle_minimum_secs: u64,
    pub puzzle_deadline_secs: u64,
    pub extra_wait_secs: u64,
    pub required_final_wait_secs: u64,
    pub final_wait_secs: u64,
    pub final_wait_merged: bool,
    pub total_minimum_secs: u64,
    pub total_max_solve_secs: u64,
    pub confirmation_window_secs: u64,
    pub retry_penalty_secs: u64,
    pub max_step_failures: u8,
    pub max_challenge_lifetime_secs: u64,
    pub long_sequence: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_sequence_warning: Option<String>,
    pub summary: String,
}

pub fn valid_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

pub fn valid_display_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 60 || trimmed.chars().any(char::is_control) {
        return Err("Use a name of 1–60 characters.".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_profile(profile: &BlockerProfile) -> Result<(), String> {
    if !valid_identifier(&profile.id) {
        return Err("Invalid profile identifier.".into());
    }
    valid_display_name(&profile.name)?;
    if profile.revision == 0 {
        return Err("Profile revision must be at least 1.".into());
    }
    if profile.mode == BlockerMode::CompleteBan {
        return Ok(());
    }
    if profile.steps.len() > MAX_PROFILE_STEPS {
        return Err("A profile can have at most 10 configured steps.".into());
    }
    if profile.steps.is_empty() && profile.final_wait_secs.is_none() {
        return Err("A reducer profile needs at least one step or an active wait.".into());
    }

    let mut seen_ids = std::collections::BTreeSet::new();
    let mut puzzle_minimum_secs = 0u64;
    for step in &profile.steps {
        if !valid_identifier(&step.id) {
            return Err("Invalid step identifier.".into());
        }
        if !seen_ids.insert(step.id.as_str()) {
            return Err(format!("Duplicate step identifier: {}.", step.id));
        }
        match step.kind {
            ProfileStepKind::Math { level } => {
                let timing = math_timing(level)?;
                puzzle_minimum_secs = puzzle_minimum_secs.saturating_add(timing.minimum_secs);
            }
            ProfileStepKind::Sudoku { size, tier } => {
                let timing = sudoku_timing(size.to_sudoku_size(), tier)?;
                puzzle_minimum_secs = puzzle_minimum_secs.saturating_add(timing.minimum_secs);
            }
            ProfileStepKind::Wait { duration_secs } => {
                if duration_secs == 0 || duration_secs > MAX_WAIT_SECS {
                    return Err(format!(
                        "Active wait must be between 1 and {MAX_WAIT_SECS} seconds."
                    ));
                }
            }
        }
    }

    let required_final_wait = final_wait_secs(puzzle_minimum_secs);
    let last_is_wait = matches!(
        profile.steps.last().map(|s| s.kind),
        Some(ProfileStepKind::Wait { .. })
    );
    if puzzle_minimum_secs == 0 && last_is_wait {
        if let Some(ProfileStep {
            kind: ProfileStepKind::Wait { duration_secs },
            ..
        }) = profile.steps.last()
        {
            if *duration_secs < DEFAULT_WAIT_ONLY_SECS {
                return Err(format!(
                    "A wait-only profile requires at least {DEFAULT_WAIT_ONLY_SECS} seconds."
                ));
            }
        }
    }
    if let Some(custom_final) = profile.final_wait_secs {
        if custom_final < required_final_wait || custom_final > MAX_WAIT_SECS {
            return Err(format!(
                "Final active wait must be between {required_final_wait} and {MAX_WAIT_SECS} seconds."
            ));
        }
    }
    Ok(())
}

pub fn preview_profile(profile: &BlockerProfile) -> Result<ProfilePreview, String> {
    validate_profile(profile)?;

    if profile.mode == BlockerMode::CompleteBan {
        return Ok(ProfilePreview {
            policy_version: POLICY_VERSION,
            profile_id: profile.id.clone(),
            revision: profile.revision,
            mode: BlockerMode::CompleteBan,
            steps: vec![],
            puzzle_minimum_secs: 0,
            puzzle_deadline_secs: 0,
            extra_wait_secs: 0,
            required_final_wait_secs: 0,
            final_wait_secs: 0,
            final_wait_merged: false,
            total_minimum_secs: 0,
            total_max_solve_secs: 0,
            confirmation_window_secs: 0,
            retry_penalty_secs: 0,
            max_step_failures: 0,
            max_challenge_lifetime_secs: 0,
            long_sequence: false,
            long_sequence_warning: None,
            summary: "Complete ban".into(),
        });
    }

    let mut puzzle_minimum_secs = 0u64;
    let mut puzzle_deadline_secs = 0u64;
    let mut extra_wait_secs = 0u64;
    let mut step_lifetime_secs = 0u64;
    let mut previews = Vec::with_capacity(profile.steps.len() + 1);
    let last_index = profile.steps.len().checked_sub(1);
    let last_is_wait = matches!(
        profile.steps.last().map(|s| s.kind),
        Some(ProfileStepKind::Wait { .. })
    );

    // First pass: sum puzzle minimums only to derive the mandatory final wait floor.
    for step in &profile.steps {
        match step.kind {
            ProfileStepKind::Math { level } => {
                puzzle_minimum_secs =
                    puzzle_minimum_secs.saturating_add(math_timing(level)?.minimum_secs);
            }
            ProfileStepKind::Sudoku { size, tier } => {
                puzzle_minimum_secs = puzzle_minimum_secs
                    .saturating_add(sudoku_timing(size.to_sudoku_size(), tier)?.minimum_secs);
            }
            ProfileStepKind::Wait { .. } => {}
        }
    }
    let required_final_wait = final_wait_secs(puzzle_minimum_secs);

    let mut effective_final_wait = required_final_wait;
    let mut final_wait_merged = false;

    for (idx, step) in profile.steps.iter().enumerate() {
        let is_last = last_index == Some(idx);
        match step.kind {
            ProfileStepKind::Math { level } => {
                let timing = math_timing(level)?;
                puzzle_deadline_secs = puzzle_deadline_secs.saturating_add(timing.deadline_secs);
                let per_step_budget = timing
                    .deadline_secs
                    .saturating_mul(u64::from(MAX_STEP_FAILURES))
                    .saturating_add(
                        RETRY_PENALTY_SECS
                            .saturating_mul(u64::from(MAX_STEP_FAILURES.saturating_sub(1))),
                    );
                step_lifetime_secs = step_lifetime_secs.saturating_add(per_step_budget);
                previews.push(ProfileStepPreview {
                    id: step.id.clone(),
                    step_type: "math".into(),
                    level: Some(level),
                    size: None,
                    tier: None,
                    blanks: None,
                    duration_secs: None,
                    minimum_secs: timing.minimum_secs,
                    deadline_secs: timing.deadline_secs,
                    is_final_wait: false,
                    is_required_wait: false,
                    merged: false,
                    floor_raised: false,
                    label: format!("Math level {level} ({}s)", timing.minimum_secs),
                });
            }
            ProfileStepKind::Sudoku { size, tier } => {
                let timing = sudoku_timing(size.to_sudoku_size(), tier)?;
                let blanks = size
                    .to_sudoku_size()
                    .checked_target_blanks(tier)
                    .ok_or_else(|| format!("Invalid Sudoku tier {tier}."))?;
                puzzle_deadline_secs = puzzle_deadline_secs.saturating_add(timing.deadline_secs);
                let per_step_budget = timing
                    .deadline_secs
                    .saturating_mul(u64::from(MAX_STEP_FAILURES))
                    .saturating_add(
                        RETRY_PENALTY_SECS
                            .saturating_mul(u64::from(MAX_STEP_FAILURES.saturating_sub(1))),
                    );
                step_lifetime_secs = step_lifetime_secs.saturating_add(per_step_budget);
                previews.push(ProfileStepPreview {
                    id: step.id.clone(),
                    step_type: "sudoku".into(),
                    level: None,
                    size: Some(size),
                    tier: Some(tier),
                    blanks: Some(blanks),
                    duration_secs: None,
                    minimum_secs: timing.minimum_secs,
                    deadline_secs: timing.deadline_secs,
                    is_final_wait: false,
                    is_required_wait: false,
                    merged: false,
                    floor_raised: false,
                    label: format!(
                        "{} {} ({}s)",
                        size.label(),
                        sudoku_tier_label(tier),
                        timing.minimum_secs
                    ),
                });
            }
            ProfileStepKind::Wait { duration_secs } => {
                if is_last && last_is_wait {
                    let effective = duration_secs.max(required_final_wait);
                    let floor_raised = duration_secs < required_final_wait;
                    effective_final_wait = effective;
                    final_wait_merged = true;
                    previews.push(ProfileStepPreview {
                        id: step.id.clone(),
                        step_type: "wait".into(),
                        level: None,
                        size: None,
                        tier: None,
                        blanks: None,
                        duration_secs: Some(effective),
                        minimum_secs: effective,
                        deadline_secs: effective,
                        is_final_wait: true,
                        is_required_wait: true,
                        merged: true,
                        floor_raised,
                        label: format!("Active wait ({effective}s)"),
                    });
                } else {
                    extra_wait_secs = extra_wait_secs.saturating_add(duration_secs);
                    step_lifetime_secs =
                        step_lifetime_secs.saturating_add(duration_secs.saturating_mul(3));
                    previews.push(ProfileStepPreview {
                        id: step.id.clone(),
                        step_type: "wait".into(),
                        level: None,
                        size: None,
                        tier: None,
                        blanks: None,
                        duration_secs: Some(duration_secs),
                        minimum_secs: duration_secs,
                        deadline_secs: duration_secs,
                        is_final_wait: false,
                        is_required_wait: false,
                        merged: false,
                        floor_raised: false,
                        label: format!("Active wait ({duration_secs}s)"),
                    });
                }
            }
        }
    }

    if !last_is_wait {
        let effective = profile
            .final_wait_secs
            .unwrap_or(required_final_wait)
            .max(required_final_wait);
        effective_final_wait = effective;
        previews.push(ProfileStepPreview {
            id: "required-final-wait".into(),
            step_type: "wait".into(),
            level: None,
            size: None,
            tier: None,
            blanks: None,
            duration_secs: Some(effective),
            minimum_secs: effective,
            deadline_secs: effective,
            is_final_wait: true,
            is_required_wait: true,
            merged: false,
            floor_raised: false,
            label: format!("Active wait ({effective}s)"),
        });
    }

    let total_minimum_secs = puzzle_minimum_secs
        .saturating_add(extra_wait_secs)
        .saturating_add(effective_final_wait);
    let total_max_solve_secs = puzzle_deadline_secs
        .saturating_add(extra_wait_secs)
        .saturating_add(effective_final_wait);
    let max_challenge_lifetime_secs = step_lifetime_secs
        .saturating_add(effective_final_wait.saturating_mul(3))
        .saturating_add(CONFIRMATION_WINDOW_SECS);

    let long_sequence = total_minimum_secs >= LONG_SEQUENCE_MIN_SECS
        || puzzle_deadline_secs >= LONG_SEQUENCE_DEADLINE_SECS
        || previews.len() >= LONG_SEQUENCE_STEP_COUNT + 1;
    let long_sequence_warning = long_sequence.then(|| {
        format!(
            "Long unlock sequence: at least {} to unlock (up to {} across puzzles). Keep larger boards optional if you need quick legitimate access.",
            format_duration(total_minimum_secs),
            format_duration(total_max_solve_secs)
        )
    });

    let chain = previews
        .iter()
        .map(|s| s.label.as_str())
        .collect::<Vec<_>>()
        .join(" → ");
    let summary = format!("{chain} · Minimum {}", format_duration(total_minimum_secs));

    Ok(ProfilePreview {
        policy_version: POLICY_VERSION,
        profile_id: profile.id.clone(),
        revision: profile.revision,
        mode: BlockerMode::Reducer,
        steps: previews,
        puzzle_minimum_secs,
        puzzle_deadline_secs,
        extra_wait_secs,
        required_final_wait_secs: required_final_wait,
        final_wait_secs: effective_final_wait,
        final_wait_merged,
        total_minimum_secs,
        total_max_solve_secs,
        confirmation_window_secs: CONFIRMATION_WINDOW_SECS,
        retry_penalty_secs: RETRY_PENALTY_SECS,
        max_step_failures: MAX_STEP_FAILURES,
        max_challenge_lifetime_secs,
        long_sequence,
        long_sequence_warning,
        summary,
    })
}

pub fn migrate_legacy_sequence(
    sequence: &[Step],
    starting_difficulty: u8,
    blanks_tier: u8,
    id: &str,
    name: &str,
) -> BlockerProfile {
    let mut math_level = starting_difficulty.clamp(1, 10);
    let tier = if valid_sudoku_tier(blanks_tier) {
        blanks_tier
    } else {
        8
    };
    let steps: Vec<ProfileStep> = sequence
        .iter()
        .enumerate()
        .map(|(i, &step)| {
            let kind = match SudokuSize::from_step(step) {
                Some(size) => ProfileStepKind::Sudoku { size, tier },
                None => {
                    let level = math_level;
                    math_level = (math_level + 1).min(10);
                    ProfileStepKind::Math { level }
                }
            };
            ProfileStep {
                id: format!("step-{}", i + 1),
                kind,
            }
        })
        .collect();
    BlockerProfile {
        id: id.to_owned(),
        name: name.to_owned(),
        revision: 1,
        mode: BlockerMode::Reducer,
        steps,
        final_wait_secs: None,
        archived: false,
    }
}

pub fn starter_profiles() -> Vec<BlockerProfile> {
    vec![
        BlockerProfile {
            id: QUICK_PAUSE_PROFILE_ID.into(),
            name: "Simple blocker".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![ProfileStep {
                id: "wait-1".into(),
                kind: ProfileStepKind::Wait {
                    duration_secs: DEFAULT_WAIT_ONLY_SECS,
                },
            }],
            final_wait_secs: None,
            archived: false,
        },
        BlockerProfile {
            id: GENTLE_CHECK_PROFILE_ID.into(),
            name: "Gentle check".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![ProfileStep {
                id: "step-1".into(),
                kind: ProfileStepKind::Sudoku {
                    size: SudokuSize::Mini,
                    tier: SUGGESTED_NEW_USER_BLANKS,
                },
            }],
            final_wait_secs: None,
            archived: false,
        },
        BlockerProfile {
            id: COMPLETE_BAN_PROFILE_ID.into(),
            name: "No scrolling".into(),
            revision: 1,
            mode: BlockerMode::CompleteBan,
            steps: vec![],
            final_wait_secs: None,
            archived: false,
        },
    ]
}

pub const SUGGESTED_NEW_USER_BLANKS: u8 = 8;
pub const SUGGESTED_NEW_USER_DIFFICULTY: u8 = 7;

pub fn suggested_new_user_sequence() -> Vec<Step> {
    vec![Step::Sudoku]
}

const MATH_MINIMUMS: [u64; 10] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const MATH_DEADLINES: [u64; 10] = [12, 15, 18, 22, 26, 30, 35, 40, 45, 50];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepTiming {
    pub minimum_secs: u64,
    pub deadline_secs: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathForm {
    Add,
    Mul,
    MulSub,
    MulAddSquare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MathBounds {
    pub level: u8,
    pub form: MathForm,
    pub a_min: i64,
    pub a_max: i64,
    pub b_min: i64,
    pub b_max: i64,
    pub c_min: i64,
    pub c_max: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepPreview {
    pub kind: Step,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blanks: Option<usize>,
    pub minimum_secs: u64,
    pub deadline_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequencePreview {
    pub policy_version: u32,
    pub steps: Vec<StepPreview>,
    pub puzzle_minimum_secs: u64,
    pub puzzle_deadline_secs: u64,
    pub final_wait_secs: u64,
    pub total_minimum_secs: u64,
    pub total_max_solve_secs: u64,
    pub confirmation_window_secs: u64,
    pub retry_penalty_secs: u64,
    pub max_step_failures: u8,
    pub max_challenge_lifetime_secs: u64,
    pub long_sequence: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_sequence_warning: Option<String>,
}

pub fn valid_sudoku_tier(tier: u8) -> bool {
    matches!(tier, 6 | 8 | 10)
}

pub fn math_timing(level: u8) -> Result<StepTiming, String> {
    if !(1..=10).contains(&level) {
        return Err(format!("Math level must be between 1 and 10 (got {level})."));
    }
    let idx = usize::from(level - 1);
    Ok(StepTiming {
        minimum_secs: MATH_MINIMUMS[idx],
        deadline_secs: MATH_DEADLINES[idx],
    })
}

pub fn sudoku_timing(size: sudoku::Size, tier: u8) -> Result<StepTiming, String> {
    if !valid_sudoku_tier(tier) {
        return Err(format!(
            "Sudoku tier must be 6 (light), 8 (standard), or 10 (hard) (got {tier})."
        ));
    }
    let (minimum_secs, deadline_secs) = match (size, tier) {
        (sudoku::Size::Mini, 6) => (8, 30),
        (sudoku::Size::Mini, 8) => (12, 45),
        (sudoku::Size::Mini, 10) => (16, 60),
        (sudoku::Size::Medium, 6) => (20, 90),
        (sudoku::Size::Medium, 8) => (30, 150),
        (sudoku::Size::Medium, 10) => (45, 240),
        (sudoku::Size::Classic, 6) => (45, 300),
        (sudoku::Size::Classic, 8) => (75, 480),
        (sudoku::Size::Classic, 10) => (120, 720),
        _ => unreachable!(),
    };
    Ok(StepTiming {
        minimum_secs,
        deadline_secs,
    })
}

pub fn step_timing(step: Step, math_level: u8, blanks_tier: u8) -> Result<StepTiming, String> {
    match step.sudoku_size() {
        Some(size) => sudoku_timing(size, blanks_tier),
        None => math_timing(math_level),
    }
}

/// Mandatory uninterrupted foreground wait after the last puzzle completes.
///
/// Sum of minimums of successfully completed steps:
/// - Under 15 seconds: 15-second wait
/// - 15–44 seconds: 12-second wait
/// - 45 seconds or more: 10-second wait
pub const fn final_wait_secs(completed_minimum_secs: u64) -> u64 {
    if completed_minimum_secs < 15 {
        15
    } else if completed_minimum_secs < 45 {
        12
    } else {
        10
    }
}

/// Progressive bounds for math levels 1–10.
///
/// Within each expression family both lower and upper operand bounds increase
/// strictly with level, and families advance from addition -> multiplication ->
/// multiply-subtract -> multiply-plus-square.
pub fn math_bounds(level: u8) -> Result<MathBounds, String> {
    let b = match level {
        1 => MathBounds {
            level,
            form: MathForm::Add,
            a_min: 12,
            a_max: 28,
            b_min: 4,
            b_max: 9,
            c_min: 0,
            c_max: 0,
        },
        2 => MathBounds {
            level,
            form: MathForm::Add,
            a_min: 29,
            a_max: 58,
            b_min: 12,
            b_max: 29,
            c_min: 0,
            c_max: 0,
        },
        3 => MathBounds {
            level,
            form: MathForm::Mul,
            a_min: 12,
            a_max: 24,
            b_min: 4,
            b_max: 8,
            c_min: 0,
            c_max: 0,
        },
        4 => MathBounds {
            level,
            form: MathForm::Mul,
            a_min: 16,
            a_max: 36,
            b_min: 6,
            b_max: 12,
            c_min: 0,
            c_max: 0,
        },
        5 => MathBounds {
            level,
            form: MathForm::Mul,
            a_min: 22,
            a_max: 48,
            b_min: 9,
            b_max: 16,
            c_min: 0,
            c_max: 0,
        },
        6 => MathBounds {
            level,
            form: MathForm::MulSub,
            a_min: 14,
            a_max: 28,
            b_min: 6,
            b_max: 12,
            c_min: 11,
            c_max: 39,
        },
        7 => MathBounds {
            level,
            form: MathForm::MulSub,
            a_min: 18,
            a_max: 42,
            b_min: 8,
            b_max: 16,
            c_min: 15,
            c_max: 49,
        },
        8 => MathBounds {
            level,
            form: MathForm::MulSub,
            a_min: 24,
            a_max: 56,
            b_min: 11,
            b_max: 22,
            c_min: 19,
            c_max: 69,
        },
        9 => MathBounds {
            level,
            form: MathForm::MulAddSquare,
            a_min: 18,
            a_max: 44,
            b_min: 9,
            b_max: 18,
            c_min: 11,
            c_max: 29,
        },
        10 => MathBounds {
            level,
            form: MathForm::MulAddSquare,
            a_min: 26,
            a_max: 64,
            b_min: 12,
            b_max: 24,
            c_min: 15,
            c_max: 39,
        },
        _ => return Err(format!("Math level must be between 1 and 10 (got {level}).")),
    };
    Ok(b)
}

pub fn generate_math(level: u8) -> Result<(String, i64), String> {
    let bounds = math_bounds(level)?;
    let a = fastrand::i64(bounds.a_min..=bounds.a_max);
    let b = fastrand::i64(bounds.b_min..=bounds.b_max);
    let c = if bounds.c_max > 0 {
        fastrand::i64(bounds.c_min..=bounds.c_max)
    } else {
        0
    };
    let pair = match bounds.form {
        MathForm::Add => (format!("{a} + {b}"), a + b),
        MathForm::Mul => (format!("{a} × {b}"), a * b),
        MathForm::MulSub => (format!("({a} × {b}) − {c}"), a * b - c),
        MathForm::MulAddSquare => (format!("({a} × {b}) + {c}²"), a * b + c * c),
    };
    Ok(pair)
}

pub fn preview_sequence(
    sequence: &[Step],
    starting_difficulty: u8,
    blanks_tier: u8,
) -> Result<SequencePreview, String> {
    if !(1..=10).contains(&sequence.len()) {
        return Err("Choose between 1 and 10 unlock steps.".into());
    }
    if !(1..=10).contains(&starting_difficulty) {
        return Err(format!(
            "Math starting level must be between 1 and 10 (got {starting_difficulty})."
        ));
    }
    if !valid_sudoku_tier(blanks_tier) {
        return Err(format!(
            "Sudoku tier must be 6 (light), 8 (standard), or 10 (hard) (got {blanks_tier})."
        ));
    }

    let mut steps = Vec::with_capacity(sequence.len());
    let mut math_level = starting_difficulty;
    let mut puzzle_minimum_secs = 0u64;
    let mut puzzle_deadline_secs = 0u64;
    let mut step_lifetime_secs = 0u64;

    for &kind in sequence {
        let timing = step_timing(kind, math_level, blanks_tier)?;
        let (level, blanks) = match kind.sudoku_size() {
            Some(size) => {
                let target = size
                    .checked_target_blanks(blanks_tier)
                    .ok_or_else(|| format!("Invalid Sudoku tier {blanks_tier}."))?;
                (None, Some(target))
            }
            None => {
                let current = math_level;
                math_level = (math_level + 1).min(10);
                (Some(current), None)
            }
        };
        puzzle_minimum_secs = puzzle_minimum_secs.saturating_add(timing.minimum_secs);
        puzzle_deadline_secs = puzzle_deadline_secs.saturating_add(timing.deadline_secs);
        // Accommodate up to MAX_STEP_FAILURES attempts and the retry penalty between them.
        let per_step_budget = timing
            .deadline_secs
            .saturating_mul(u64::from(MAX_STEP_FAILURES))
            .saturating_add(
                RETRY_PENALTY_SECS.saturating_mul(u64::from(MAX_STEP_FAILURES.saturating_sub(1))),
            );
        step_lifetime_secs = step_lifetime_secs.saturating_add(per_step_budget);
        steps.push(StepPreview {
            kind,
            level,
            blanks,
            minimum_secs: timing.minimum_secs,
            deadline_secs: timing.deadline_secs,
        });
    }

    let final_wait_secs = final_wait_secs(puzzle_minimum_secs);
    let total_minimum_secs = puzzle_minimum_secs.saturating_add(final_wait_secs);
    let total_max_solve_secs = puzzle_deadline_secs.saturating_add(final_wait_secs);
    // Allow room for the configured steps, retry penalties, interrupted wait restarts, and confirmation.
    let max_challenge_lifetime_secs = step_lifetime_secs
        .saturating_add(final_wait_secs.saturating_mul(3))
        .saturating_add(CONFIRMATION_WINDOW_SECS);

    let long_sequence = total_minimum_secs >= LONG_SEQUENCE_MIN_SECS
        || puzzle_deadline_secs >= LONG_SEQUENCE_DEADLINE_SECS
        || sequence.len() >= LONG_SEQUENCE_STEP_COUNT;
    let long_sequence_warning = long_sequence.then(|| {
        format!(
            "Long unlock sequence: at least {} to unlock (up to {} across puzzles). Keep larger boards optional if you need quick legitimate access.",
            format_duration(total_minimum_secs),
            format_duration(total_max_solve_secs)
        )
    });

    Ok(SequencePreview {
        policy_version: POLICY_VERSION,
        steps,
        puzzle_minimum_secs,
        puzzle_deadline_secs,
        final_wait_secs,
        total_minimum_secs,
        total_max_solve_secs,
        confirmation_window_secs: CONFIRMATION_WINDOW_SECS,
        retry_penalty_secs: RETRY_PENALTY_SECS,
        max_step_failures: MAX_STEP_FAILURES,
        max_challenge_lifetime_secs,
        long_sequence,
        long_sequence_warning,
    })
}

pub fn preview_rules(rules: &Rules) -> Result<SequencePreview, String> {
    let steps = rules.steps();
    let difficulty = rules.difficulty.clamp(1, 10);
    let blanks = if valid_sudoku_tier(rules.blanks) {
        rules.blanks
    } else {
        8
    };
    preview_sequence(&steps, difficulty, blanks)
}

fn format_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs % 60 == 0 {
        format!("{}m", secs / 60)
    } else {
        format!("{}m {}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_timing_table_matches_specification() {
        let cases = [
            (1, 3, 12),
            (2, 4, 15),
            (3, 5, 18),
            (4, 6, 22),
            (5, 7, 26),
            (6, 8, 30),
            (7, 9, 35),
            (8, 10, 40),
            (9, 11, 45),
            (10, 12, 50),
        ];
        for (level, expected_min, expected_deadline) in cases {
            let timing = math_timing(level).unwrap();
            assert_eq!(timing.minimum_secs, expected_min, "level {level} min");
            assert_eq!(
                timing.deadline_secs, expected_deadline,
                "level {level} deadline"
            );
            assert!(timing.minimum_secs < timing.deadline_secs);
        }
        assert!(math_timing(0).is_err());
        assert!(math_timing(11).is_err());
        assert!(math_timing(255).is_err());
    }

    #[test]
    fn sudoku_timing_table_covers_all_nine_combinations_and_invalid_tiers() {
        let cases = [
            (sudoku::Size::Mini, 6, 6, 8, 30),
            (sudoku::Size::Mini, 8, 8, 12, 45),
            (sudoku::Size::Mini, 10, 10, 16, 60),
            (sudoku::Size::Medium, 6, 16, 20, 90),
            (sudoku::Size::Medium, 8, 20, 30, 150),
            (sudoku::Size::Medium, 10, 24, 45, 240),
            (sudoku::Size::Classic, 6, 38, 45, 300),
            (sudoku::Size::Classic, 8, 46, 75, 480),
            (sudoku::Size::Classic, 10, 54, 120, 720),
        ];
        for (size, tier, expected_blanks, expected_min, expected_deadline) in cases {
            assert_eq!(size.checked_target_blanks(tier), Some(expected_blanks));
            let timing = sudoku_timing(size, tier).unwrap();
            assert_eq!(timing.minimum_secs, expected_min, "{size:?} tier {tier}");
            assert_eq!(
                timing.deadline_secs, expected_deadline,
                "{size:?} tier {tier}"
            );
        }
        for bad_tier in [0, 1, 5, 7, 9, 11, 12, 255] {
            for size in [sudoku::Size::Mini, sudoku::Size::Medium, sudoku::Size::Classic] {
                assert!(size.checked_target_blanks(bad_tier).is_none());
                assert!(sudoku_timing(size, bad_tier).is_err());
            }
        }
    }

    #[test]
    fn final_wait_thresholds_at_14_15_44_45() {
        let cases = [
            (0, 15),
            (12, 15),
            (14, 15),
            (15, 12),
            (19, 12),
            (44, 12),
            (45, 10),
            (120, 10),
            (600, 10),
        ];
        for (sum, expected_wait) in cases {
            assert_eq!(final_wait_secs(sum), expected_wait, "sum {sum}");
        }
    }

    #[test]
    fn mixed_sequences_and_spec_examples() {
        // Example 1: Medium 4x4 => 12s min + 15s wait = 27s.
        let p1 = preview_sequence(&[Step::Sudoku], 7, 8).unwrap();
        assert_eq!(p1.policy_version, POLICY_VERSION);
        assert_eq!(p1.puzzle_minimum_secs, 12);
        assert_eq!(p1.puzzle_deadline_secs, 45);
        assert_eq!(p1.final_wait_secs, 15);
        assert_eq!(p1.total_minimum_secs, 27);
        assert!(!p1.long_sequence);

        // Example 2: Medium 4x4 + level 5 math => 12 + 7 = 19s min + 12s wait = 31s.
        let p2 = preview_sequence(&[Step::Sudoku, Step::Math], 5, 8).unwrap();
        assert_eq!(p2.puzzle_minimum_secs, 19);
        assert_eq!(p2.puzzle_deadline_secs, 45 + 26);
        assert_eq!(p2.final_wait_secs, 12);
        assert_eq!(p2.total_minimum_secs, 31);
        assert_eq!(p2.steps[0].blanks, Some(8));
        assert_eq!(p2.steps[0].level, None);
        assert_eq!(p2.steps[1].level, Some(5));
        assert_eq!(p2.steps[1].blanks, None);

        // Example 3: Hard 9x9 => 120s min + 10s wait = 130s, triggers long warning.
        let p3 = preview_sequence(&[Step::Sudoku9], 7, 10).unwrap();
        assert_eq!(p3.puzzle_minimum_secs, 120);
        assert_eq!(p3.puzzle_deadline_secs, 720);
        assert_eq!(p3.final_wait_secs, 10);
        assert_eq!(p3.total_minimum_secs, 130);
        assert!(p3.long_sequence);
        assert!(p3.long_sequence_warning.is_some());

        // Mixed sequence with math level advancement across Sudoku steps (math caps at 10).
        let p4 = preview_sequence(
            &[Step::Math, Step::Sudoku6, Step::Math, Step::Math],
            9,
            6,
        )
        .unwrap();
        assert_eq!(p4.steps[0].level, Some(9));
        assert_eq!(p4.steps[0].minimum_secs, 11);
        assert_eq!(p4.steps[1].blanks, Some(16));
        assert_eq!(p4.steps[1].minimum_secs, 20);
        assert_eq!(p4.steps[2].level, Some(10));
        assert_eq!(p4.steps[2].minimum_secs, 12);
        assert_eq!(p4.steps[3].level, Some(10));
        assert_eq!(p4.steps[3].minimum_secs, 12);
        assert_eq!(p4.puzzle_minimum_secs, 11 + 20 + 12 + 12);
        assert_eq!(p4.final_wait_secs, 10);

        // Exact boundary combinations:
        // 14s = level 5 (7s) + level 6 (8s)? That's 15s. Level 4 (6s) + level 5 (7s) = 13s.
        // Light 4x4 (8s) + level 4 (6s) = 14s -> 15s wait.
        let p14 = preview_sequence(&[Step::Sudoku, Step::Math], 4, 6).unwrap();
        assert_eq!(p14.puzzle_minimum_secs, 14);
        assert_eq!(p14.final_wait_secs, 15);
        // Light 4x4 (8s) + level 5 (7s) = 15s -> 12s wait.
        let p15 = preview_sequence(&[Step::Sudoku, Step::Math], 5, 6).unwrap();
        assert_eq!(p15.puzzle_minimum_secs, 15);
        assert_eq!(p15.final_wait_secs, 12);
        // Light 6x6 (20s) + light 6x6 (20s) + level 2 (4s) = 44s -> 12s wait.
        let p44 = preview_sequence(&[Step::Sudoku6, Step::Sudoku6, Step::Math], 2, 6).unwrap();
        assert_eq!(p44.puzzle_minimum_secs, 44);
        assert_eq!(p44.final_wait_secs, 12);
        // Light 9x9 (45s) -> 10s wait.
        let p45 = preview_sequence(&[Step::Sudoku9], 1, 6).unwrap();
        assert_eq!(p45.puzzle_minimum_secs, 45);
        assert_eq!(p45.final_wait_secs, 10);
    }

    #[test]
    fn preview_rejects_invalid_inputs_and_preserves_legacy_rules() {
        assert!(preview_sequence(&[], 7, 8).is_err());
        assert!(preview_sequence(&[Step::Math; 11], 7, 8).is_err());
        assert!(preview_sequence(&[Step::Math], 0, 8).is_err());
        assert!(preview_sequence(&[Step::Math], 11, 8).is_err());
        assert!(preview_sequence(&[Step::Sudoku], 7, 7).is_err());
        assert!(preview_sequence(&[Step::Sudoku6], 7, 9).is_err());
        assert!(preview_sequence(&[Step::Sudoku9], 7, 12).is_err());

        // Legacy rules JSON with no sequence, blanks, strictMode, or pomodoro fields.
        let legacy: Rules = serde_json::from_str(
            r#"{
                "sites": ["x.com"],
                "schedule": {"enabled": false, "days": [0], "start": 540, "end": 1020},
                "focusUntil": 0,
                "breakUntil": 0,
                "siteBreaks": {}
            }"#,
        )
        .unwrap();
        assert!(legacy.sequence.is_empty());
        assert_eq!(legacy.steps(), vec![Step::Math, Step::Math, Step::Math]);
        let preview = preview_rules(&legacy).unwrap();
        // Default difficulty 7 -> levels 7, 8, 9 => minimums 9 + 10 + 11 = 30s, wait 12s.
        assert_eq!(preview.puzzle_minimum_secs, 30);
        assert_eq!(preview.final_wait_secs, 12);
        assert_eq!(preview.total_minimum_secs, 42);
    }

    #[test]
    fn math_expressions_progress_monotonically_within_each_band() {
        let mut prev: Option<MathBounds> = None;
        for level in 1..=10 {
            let b = math_bounds(level).unwrap();
            assert!(b.a_min < b.a_max);
            assert!(b.b_min < b.b_max);
            if let Some(p) = prev {
                if p.form == b.form {
                    assert!(b.a_min > p.a_min, "level {level} a_min");
                    assert!(b.a_max > p.a_max, "level {level} a_max");
                    assert!(b.b_min > p.b_min, "level {level} b_min");
                    assert!(b.b_max > p.b_max, "level {level} b_max");
                    if b.c_max > 0 {
                        assert!(b.c_min > p.c_min, "level {level} c_min");
                        assert!(b.c_max > p.c_max, "level {level} c_max");
                    }
                }
            }
            for _ in 0..30 {
                let (expr, ans) = generate_math(level).unwrap();
                assert!(!expr.is_empty());
                assert!(ans > 0, "level {level} expr {expr} = {ans}");
            }
            prev = Some(b);
        }
        assert!(generate_math(0).is_err());
        assert!(generate_math(11).is_err());
    }

    #[test]
    fn profile_preview_handles_spec_example_independent_steps_and_final_wait_merging() {
        // Spec example: 4×4 Medium (12s) → Math level 5 (7s) → Active wait (12s) · Minimum 31s
        let p = BlockerProfile {
            id: "study".into(),
            name: "Study".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![
                ProfileStep {
                    id: "s1".into(),
                    kind: ProfileStepKind::Sudoku {
                        size: SudokuSize::Mini,
                        tier: 8,
                    },
                },
                ProfileStep {
                    id: "s2".into(),
                    kind: ProfileStepKind::Math { level: 5 },
                },
            ],
            final_wait_secs: None,
            archived: false,
        };
        let preview = preview_profile(&p).unwrap();
        assert_eq!(preview.puzzle_minimum_secs, 19);
        assert_eq!(preview.required_final_wait_secs, 12);
        assert_eq!(preview.final_wait_secs, 12);
        assert!(!preview.final_wait_merged);
        assert_eq!(preview.total_minimum_secs, 31);
        assert_eq!(
            preview.summary,
            "4×4 Medium (12s) → Math level 5 (7s) → Active wait (12s) · Minimum 31s"
        );

        // Two Sudoku steps preserve independent sizes and tiers after reorder.
        let two_sudoku = BlockerProfile {
            id: "two-sudoku".into(),
            name: "Two Sudoku".into(),
            revision: 2,
            mode: BlockerMode::Reducer,
            steps: vec![
                ProfileStep {
                    id: "big".into(),
                    kind: ProfileStepKind::Sudoku {
                        size: SudokuSize::Medium,
                        tier: 10,
                    },
                },
                ProfileStep {
                    id: "small".into(),
                    kind: ProfileStepKind::Sudoku {
                        size: SudokuSize::Mini,
                        tier: 6,
                    },
                },
            ],
            final_wait_secs: None,
            archived: false,
        };
        let p2 = preview_profile(&two_sudoku).unwrap();
        assert_eq!(p2.steps[0].size, Some(SudokuSize::Medium));
        assert_eq!(p2.steps[0].tier, Some(10));
        assert_eq!(p2.steps[0].blanks, Some(24));
        assert_eq!(p2.steps[1].size, Some(SudokuSize::Mini));
        assert_eq!(p2.steps[1].tier, Some(6));
        assert_eq!(p2.steps[1].blanks, Some(6));
        assert_eq!(p2.puzzle_minimum_secs, 45 + 8);
        assert_eq!(p2.final_wait_secs, 10);

        // Middle wait is additional and never reduces the final wait floor.
        let middle_wait = BlockerProfile {
            id: "mid-wait".into(),
            name: "Middle wait".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![
                ProfileStep {
                    id: "w1".into(),
                    kind: ProfileStepKind::Wait { duration_secs: 20 },
                },
                ProfileStep {
                    id: "s1".into(),
                    kind: ProfileStepKind::Sudoku {
                        size: SudokuSize::Mini,
                        tier: 8,
                    },
                },
            ],
            final_wait_secs: None,
            archived: false,
        };
        let pm = preview_profile(&middle_wait).unwrap();
        assert_eq!(pm.puzzle_minimum_secs, 12);
        assert_eq!(pm.extra_wait_secs, 20);
        assert_eq!(pm.required_final_wait_secs, 15);
        assert_eq!(pm.final_wait_secs, 15);
        assert!(!pm.final_wait_merged);
        assert_eq!(pm.total_minimum_secs, 47);

        // Trailing custom wait shorter than floor merges and raises to floor.
        let short_trailing = BlockerProfile {
            id: "trail".into(),
            name: "Trailing wait".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![
                ProfileStep {
                    id: "s1".into(),
                    kind: ProfileStepKind::Sudoku {
                        size: SudokuSize::Mini,
                        tier: 8,
                    },
                },
                ProfileStep {
                    id: "w1".into(),
                    kind: ProfileStepKind::Wait { duration_secs: 10 },
                },
            ],
            final_wait_secs: None,
            archived: false,
        };
        let pt = preview_profile(&short_trailing).unwrap();
        assert!(pt.final_wait_merged);
        assert!(pt.steps.last().unwrap().floor_raised);
        assert_eq!(pt.final_wait_secs, 15);
        assert_eq!(pt.total_minimum_secs, 27);
        assert_eq!(pt.steps.len(), 2);

        // Wait-only profile requires at least 15s.
        let wait_ok = BlockerProfile {
            id: "quick".into(),
            name: "Quick pause".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![ProfileStep {
                id: "w1".into(),
                kind: ProfileStepKind::Wait { duration_secs: 15 },
            }],
            final_wait_secs: None,
            archived: false,
        };
        assert_eq!(preview_profile(&wait_ok).unwrap().total_minimum_secs, 15);

        let wait_short = BlockerProfile {
            steps: vec![ProfileStep {
                id: "w1".into(),
                kind: ProfileStepKind::Wait { duration_secs: 14 },
            }],
            ..wait_ok.clone()
        };
        assert!(validate_profile(&wait_short).is_err());

        // Empty reducer rejected; complete ban with empty steps accepted.
        let empty_reducer = BlockerProfile {
            steps: vec![],
            final_wait_secs: None,
            ..wait_ok.clone()
        };
        assert!(validate_profile(&empty_reducer).is_err());

        let ban = BlockerProfile {
            id: "ban".into(),
            name: "No scrolling".into(),
            revision: 1,
            mode: BlockerMode::CompleteBan,
            steps: vec![],
            final_wait_secs: None,
            archived: false,
        };
        assert_eq!(preview_profile(&ban).unwrap().summary, "Complete ban");

        // Duplicate step IDs and >10 steps rejected.
        let dup = BlockerProfile {
            steps: vec![
                ProfileStep {
                    id: "dup".into(),
                    kind: ProfileStepKind::Math { level: 3 },
                },
                ProfileStep {
                    id: "dup".into(),
                    kind: ProfileStepKind::Math { level: 4 },
                },
            ],
            ..wait_ok.clone()
        };
        assert!(validate_profile(&dup).is_err());

        let too_many = BlockerProfile {
            steps: (0..11)
                .map(|i| ProfileStep {
                    id: format!("s-{i}"),
                    kind: ProfileStepKind::Math { level: 1 },
                })
                .collect(),
            ..wait_ok
        };
        assert!(validate_profile(&too_many).is_err());
    }

    #[test]
    fn migrate_legacy_sequence_preserves_progressive_levels_and_tiers() {
        let profile = migrate_legacy_sequence(
            &[Step::Math, Step::Sudoku6, Step::Math, Step::Math],
            9,
            6,
            MIGRATED_PROFILE_ID,
            MIGRATED_PROFILE_NAME,
        );
        let preview = preview_profile(&profile).unwrap();
        assert_eq!(preview.steps[0].level, Some(9));
        assert_eq!(preview.steps[1].size, Some(SudokuSize::Medium));
        assert_eq!(preview.steps[1].tier, Some(6));
        assert_eq!(preview.steps[2].level, Some(10));
        assert_eq!(preview.steps[3].level, Some(10));
        assert_eq!(preview.final_wait_secs, 10);
    }
}
