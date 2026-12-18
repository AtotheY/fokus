//! Persistent protected-edit revision lifecycle.
//!
//! Whenever a requested change would weaken an active protection (finite or
//! continuous, Normal or Strict, Reducer or Complete ban, or an enabled daily
//! limit for the current day), the current rules stay in force and a staged
//! draft is returned for an explicit user choice:
//! - Keep current limits (Cancel — starts nothing)
//! - Wait until the current block ends (finite coverage only — no countdown)
//! - Start a background countdown (30m Normal / 24h Strict)
//!
//! No edit ever applies automatically when a timer finishes or a notification fires.

use crate::policy::{self, BlockerMode, BlockerProfile};
use crate::timeline::{self, CoverageState};
use crate::{write_atomic, Action, FocusTime, GroupEdit, Rules};
use chrono::{Duration, Local, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const NORMAL_COUNTDOWN_SECS: i64 = 1800; // 30 minutes
pub const NORMAL_CONFIRM_WINDOW_SECS: i64 = 600; // 10 minutes
pub const STRICT_COUNTDOWN_SECS: i64 = 86_400; // 24 hours
pub const STRICT_CONFIRM_WINDOW_SECS: i64 = 86_400; // 24 hours

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingChoice {
    Draft,
    WaitUntilEnd,
    Countdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PendingState {
    Waiting,
    Ready,
    Expired,
    Stale,
    ClockRollback,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedRow {
    pub focus_time_id: String,
    pub focus_time_name: String,
    pub group_id: u32,
    pub group_name: String,
    pub current_profile_id: String,
    pub current_profile_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_profile_name: Option<String>,
    pub coverage: CoverageState,
    pub strict: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingEdit {
    pub id: String,
    pub scope_key: String,
    pub action: Value,
    /// When editing a single assignment row, store the exact assignment patch
    /// so unrelated concurrent edits to other rows in the same schedule survive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_assignment_patch: Option<SingleAssignmentPatch>,
    pub summary: String,
    pub current_label: String,
    pub proposed_label: String,
    pub current_protection: String, // "normal" | "strict"
    pub continuous: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_ends_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_inactive_at: Option<i64>,
    pub countdown_secs: i64,
    pub confirm_window_secs: i64,
    pub choice: PendingChoice,
    pub created_at: i64,
    pub last_seen_wall: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_expires_at: Option<i64>,
    pub bound_revisions: BTreeMap<String, u64>,
    #[serde(default)]
    pub affected_targets: Vec<String>,
    #[serde(default)]
    pub affected_rows: Vec<AffectedRow>,
    #[serde(default)]
    pub ready_notified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleAssignmentPatch {
    pub focus_time_id: String,
    pub group_id: u32,
    pub new_profile_id: Option<String>, // None = remove assignment
}

#[derive(Default)]
pub struct PendingStore {
    /// Committed edits (`WaitUntilEnd` or `Countdown`), persisted across restarts.
    pub edits: Vec<PendingEdit>,
    /// Uncommitted drafts awaiting the user's explicit choice (in-memory only).
    staged: BTreeMap<String, PendingEdit>,
}

fn profile_is_weaker(old: &BlockerProfile, new: &BlockerProfile) -> bool {
    if old.mode == BlockerMode::CompleteBan && new.mode != BlockerMode::CompleteBan {
        return true;
    }
    if new.mode == BlockerMode::CompleteBan {
        return false;
    }
    let old_p = match policy::preview_profile(old) {
        Ok(p) => p,
        Err(_) => return false,
    };
    let new_p = match policy::preview_profile(new) {
        Ok(p) => p,
        Err(_) => return true,
    };
    if new_p.total_minimum_secs < old_p.total_minimum_secs
        || new_p.puzzle_minimum_secs < old_p.puzzle_minimum_secs
        || new_p.steps.len() < old_p.steps.len()
        || (new_p.puzzle_minimum_secs == old_p.puzzle_minimum_secs
            && new_p.final_wait_secs < old_p.final_wait_secs)
        || (new_p.final_wait_secs < old_p.final_wait_secs
            && new_p.final_wait_secs < old_p.required_final_wait_secs
            && old.final_wait_secs.is_some())
    {
        return true;
    }
    // Check if any step changed difficulty downward (e.g. swapping a hard Sudoku for an easy one).
    if old_p.steps.len() == new_p.steps.len() {
        for (a, b) in old_p.steps.iter().zip(new_p.steps.iter()) {
            if a.step_type == b.step_type && b.minimum_secs < a.minimum_secs {
                return true;
            }
        }
    }
    false
}

fn protection_params(strict: bool) -> (&'static str, i64, i64) {
    if strict {
        ("strict", STRICT_COUNTDOWN_SECS, STRICT_CONFIRM_WINDOW_SECS)
    } else {
        ("normal", NORMAL_COUNTDOWN_SECS, NORMAL_CONFIRM_WINDOW_SECS)
    }
}

fn find_all_inactive_at(
    rules: &Rules,
    rows: &[(String, u32)],
    at: chrono::DateTime<Local>,
) -> Option<i64> {
    if rows.is_empty() {
        return Some(at.timestamp());
    }
    let base = at
        .with_second(0)?
        .with_nanosecond(0)?;
    for m in 1..=(8 * 1440) {
        let t = base + Duration::minutes(m);
        let any_active = rows.iter().any(|(ft_id, gid)| {
            rules
                .focus_time_by_id(ft_id)
                .is_some_and(|ft| timeline::focus_time_active_for_group(ft, *gid, t, rules.strict_mode))
        });
        if !any_active {
            return Some(t.timestamp());
        }
    }
    None
}

fn schedule_loses_coverage(
    old: &FocusTime,
    new: &FocusTime,
    at: chrono::DateTime<Local>,
    strict_mode: bool,
    check_future_8_days: bool,
) -> bool {
    let base = match at.with_second(0).and_then(|d| d.with_nanosecond(0)) {
        Some(d) => d,
        None => return true,
    };
    let check_now = old.assignments.iter().any(|a| {
        timeline::focus_time_active_for_group(old, a.group_id, base, strict_mode)
            && !timeline::focus_time_active_for_group(new, a.group_id, base, strict_mode)
    });
    if check_now {
        return true;
    }
    if check_future_8_days {
        for m in 1..=(8 * 1440) {
            let t = base + Duration::minutes(m);
            let loses = old.assignments.iter().any(|a| {
                timeline::focus_time_active_for_group(old, a.group_id, t, strict_mode)
                    && !timeline::focus_time_active_for_group(new, a.group_id, t, strict_mode)
            });
            if loses {
                return true;
            }
        }
    }
    false
}

fn build_affected_rows(
    rules: &Rules,
    pairs: &[(String, u32)],
    proposed_profile: Option<&BlockerProfile>,
    at: chrono::DateTime<Local>,
) -> Vec<AffectedRow> {
    let mut rows = Vec::new();
    for (ft_id, gid) in pairs {
        let Some(ft) = rules.focus_time_by_id(ft_id) else {
            continue;
        };
        let Some(a) = ft.assignments.iter().find(|a| a.group_id == *gid) else {
            continue;
        };
        let group_name = rules
            .groups
            .iter()
            .find(|g| g.id == *gid)
            .map(|g| g.name.clone())
            .unwrap_or_else(|| format!("Group {gid}"));
        let current_profile = rules.profile_by_id(&a.profile_id);
        let cov = timeline::focus_time_group_coverage(ft, *gid, at, rules.strict_mode);
        if cov.is_active() || rules.strict_mode {
            rows.push(AffectedRow {
                focus_time_id: ft.id.clone(),
                focus_time_name: ft.name.clone(),
                group_id: *gid,
                group_name,
                current_profile_id: a.profile_id.clone(),
                current_profile_name: current_profile
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| a.profile_id.clone()),
                proposed_profile_id: proposed_profile.map(|p| p.id.clone()),
                proposed_profile_name: proposed_profile.map(|p| p.name.clone()),
                coverage: cov,
                strict: rules.strict_mode,
            });
        }
    }
    rows
}

fn affected_targets_for_groups(rules: &Rules, group_ids: &BTreeSet<u32>) -> Vec<String> {
    let mut out = BTreeSet::new();
    for &gid in group_ids {
        for t in rules.group_targets(gid) {
            out.insert(t);
        }
    }
    out.into_iter().collect()
}

fn new_draft(
    scope_key: String,
    action: Value,
    single_assignment_patch: Option<SingleAssignmentPatch>,
    summary: String,
    current_label: String,
    proposed_label: String,
    rules: &Rules,
    now: i64,
    block_ends_at: Option<i64>,
    all_inactive_at: Option<i64>,
    bound_revisions: BTreeMap<String, u64>,
    affected_targets: Vec<String>,
    affected_rows: Vec<AffectedRow>,
) -> PendingEdit {
    let (prot, countdown_secs, confirm_window_secs) = protection_params(rules.strict_mode);
    let continuous = block_ends_at.is_none();
    PendingEdit {
        id: format!("edit-{:012x}", fastrand::u64(..) & 0xffff_ffff_ffff),
        scope_key,
        action,
        single_assignment_patch,
        summary,
        current_label,
        proposed_label,
        current_protection: prot.into(),
        continuous,
        block_ends_at,
        all_inactive_at,
        countdown_secs,
        confirm_window_secs,
        choice: PendingChoice::Draft,
        created_at: now,
        last_seen_wall: now,
        review_at: None,
        confirm_expires_at: None,
        bound_revisions,
        affected_targets,
        affected_rows,
        ready_notified: false,
    }
}

/// Evaluates whether a v2 or protected action weakens an active rule and
/// therefore requires the explicit Section 4 choice dialog.
///
/// Returns `None` for neutral, strengthening, or inactive-only edits so they save immediately.
pub fn evaluate_action(
    action: &Action,
    req: &Value,
    rules: &Rules,
    now: i64,
) -> Option<PendingEdit> {
    let at = Local.timestamp_opt(now, 0).single()?;
    let overall_cov = timeline::schedule_coverage(rules, at);
    let any_active = overall_cov.is_active() || rules.manual_end(now) > now;

    match action {
        Action::Strict { enabled: false } => {
            if !rules.strict_mode || !any_active {
                return None;
            }
            let block_ends_at = if overall_cov.is_continuous() {
                None
            } else {
                rules.session_end(at)
            };
            let mut revs = BTreeMap::new();
            revs.insert("strict".into(), 1);
            Some(new_draft(
                "strict".into(),
                req.clone(),
                None,
                "You’re turning off Strict mode while protection is active.".into(),
                "Strict mode on".into(),
                "Strict mode off".into(),
                rules,
                now,
                block_ends_at,
                block_ends_at,
                revs,
                vec![],
                vec![],
            ))
        }
        Action::ProfileSave { profile } => {
            let old = rules.profile_by_id(&profile.id)?;
            if !profile_is_weaker(old, profile) {
                return None;
            }
            let refs = rules.profile_references(&profile.id);
            let active_refs: Vec<(String, u32)> = refs
                .iter()
                .filter(|(ft_id, gid)| {
                    rules.focus_time_by_id(ft_id).is_some_and(|ft| {
                        timeline::focus_time_active_for_group(ft, *gid, at, rules.strict_mode)
                    })
                })
                .cloned()
                .collect();
            let manual_uses =
                rules.manual_end(now) > now && rules.manual_profile_id.as_deref() == Some(&profile.id);
            if active_refs.is_empty() && !manual_uses {
                return None;
            }
            let rows = build_affected_rows(rules, &active_refs, Some(profile), at);
            let all_inactive_at = if manual_uses {
                match find_all_inactive_at(rules, &active_refs, at) {
                    Some(ts) => Some(ts.max(rules.manual_end(now))),
                    None => None,
                }
            } else {
                find_all_inactive_at(rules, &active_refs, at)
            };
            let gids: BTreeSet<u32> = active_refs.iter().map(|(_, gid)| *gid).collect();
            let mut revs = BTreeMap::new();
            revs.insert(format!("profile:{}", old.id), old.revision);
            let old_summary = policy::preview_profile(old)
                .map(|p| p.summary)
                .unwrap_or_else(|_| old.name.clone());
            let new_summary = policy::preview_profile(profile)
                .map(|p| p.summary)
                .unwrap_or_else(|_| profile.name.clone());
            Some(new_draft(
                format!("profile:{}", profile.id),
                req.clone(),
                None,
                format!(
                    "You’re changing shared profile {} across {} active assignment(s).",
                    old.name,
                    rows.len() + usize::from(manual_uses)
                ),
                old_summary,
                new_summary,
                rules,
                now,
                all_inactive_at,
                all_inactive_at,
                revs,
                affected_targets_for_groups(rules, &gids),
                rows,
            ))
        }
        Action::ProfileArchive { id, archived: true } => {
            let old = rules.profile_by_id(id)?;
            let refs = rules.profile_references(id);
            let active_refs: Vec<(String, u32)> = refs
                .into_iter()
                .filter(|(ft_id, gid)| {
                    rules.focus_time_by_id(ft_id).is_some_and(|ft| {
                        timeline::focus_time_active_for_group(ft, *gid, at, rules.strict_mode)
                    })
                })
                .collect();
            if active_refs.is_empty() {
                return None;
            }
            let all_inactive_at = find_all_inactive_at(rules, &active_refs, at);
            let mut revs = BTreeMap::new();
            revs.insert(format!("profile:{}", old.id), old.revision);
            Some(new_draft(
                format!("profile:{id}"),
                req.clone(),
                None,
                format!("You’re archiving profile {} while it is active.", old.name),
                format!("{} (active)", old.name),
                format!("{} (archived)", old.name),
                rules,
                now,
                all_inactive_at,
                all_inactive_at,
                revs,
                vec![],
                build_affected_rows(rules, &active_refs, None, at),
            ))
        }
        Action::FocusTimePause { id, paused: true } | Action::FocusTimeDelete { id } => {
            let ft = rules.focus_time_by_id(id)?;
            let active_pairs: Vec<(String, u32)> = ft
                .assignments
                .iter()
                .filter(|a| timeline::focus_time_active_for_group(ft, a.group_id, at, rules.strict_mode))
                .map(|a| (ft.id.clone(), a.group_id))
                .collect();
            if active_pairs.is_empty() {
                return None;
            }
            let is_delete = matches!(action, Action::FocusTimeDelete { .. });
            let end = find_all_inactive_at(rules, &active_pairs, at);
            let gids: BTreeSet<u32> = active_pairs.iter().map(|(_, gid)| *gid).collect();
            let mut revs = BTreeMap::new();
            revs.insert(format!("focusTime:{}", ft.id), ft.revision);
            Some(new_draft(
                format!("focusTime:{}", ft.id),
                req.clone(),
                None,
                format!(
                    "You’re {} {}.",
                    if is_delete { "deleting" } else { "pausing" },
                    ft.name
                ),
                format!("{} (active)", ft.name),
                if is_delete {
                    format!("{} (deleted)", ft.name)
                } else {
                    format!("{} (paused)", ft.name)
                },
                rules,
                now,
                end,
                end,
                revs,
                affected_targets_for_groups(rules, &gids),
                build_affected_rows(rules, &active_pairs, None, at),
            ))
        }
        Action::FocusTimeSave { focus_time: new_ft } => {
            let old_ft = rules.focus_time_by_id(&new_ft.id)?;
            // Determine whether ONLY a single assignment row changed (calendar & other rows identical).
            let calendar_same = old_ft.enabled == new_ft.enabled
                && old_ft.paused == new_ft.paused
                && old_ft.days == new_ft.days
                && old_ft.sync_groups == new_ft.sync_groups;
            if calendar_same {
                let mut old_map: BTreeMap<u32, &str> = BTreeMap::new();
                let mut new_map: BTreeMap<u32, &str> = BTreeMap::new();
                for a in &old_ft.assignments {
                    old_map.insert(a.group_id, &a.profile_id);
                }
                for a in &new_ft.assignments {
                    new_map.insert(a.group_id, &a.profile_id);
                }
                let all_gids: BTreeSet<u32> = old_map
                    .keys()
                    .chain(new_map.keys())
                    .copied()
                    .collect();
                let changed_weak: Vec<(u32, Option<&str>, Option<&str>)> = all_gids
                    .into_iter()
                    .filter_map(|gid| {
                        let o = old_map.get(&gid).copied();
                        let n = new_map.get(&gid).copied();
                        if o == n {
                            return None;
                        }
                        // Only check weakening if the group is currently active in old_ft.
                        if !timeline::focus_time_active_for_group(old_ft, gid, at, rules.strict_mode) {
                            return None;
                        }
                        let old_p = o.and_then(|id| rules.profile_by_id(id))?;
                        match n.and_then(|id| rules.profile_by_id(id)) {
                            None => Some((gid, o, None)), // removed from active schedule
                            Some(new_p) if profile_is_weaker(old_p, new_p) => Some((gid, o, n)),
                            _ => None, // strengthening or equal!
                        }
                    })
                    .collect();
                if changed_weak.is_empty() {
                    return None;
                }
                if changed_weak.len() == 1 {
                    let (gid, o, n) = changed_weak[0];
                    let old_p = o.and_then(|id| rules.profile_by_id(id))?;
                    let new_p = n.and_then(|id| rules.profile_by_id(id));
                    let group_name = rules
                        .groups
                        .iter()
                        .find(|g| g.id == gid)
                        .map(|g| g.name.clone())
                        .unwrap_or_else(|| format!("Group {gid}"));
                    let pair = vec![(old_ft.id.clone(), gid)];
                    let end = find_all_inactive_at(rules, &pair, at);
                    let mut revs = BTreeMap::new();
                    revs.insert(format!("assignment:{}:{}", old_ft.id, gid), old_p.revision);
                    revs.insert(format!("profile:{}", old_p.id), old_p.revision);
                    let gids = BTreeSet::from([gid]);
                    let new_name = new_p.map(|p| p.name.as_str()).unwrap_or("Removed");
                    return Some(new_draft(
                        format!("assignment:{}:{}", old_ft.id, gid),
                        req.clone(),
                        Some(SingleAssignmentPatch {
                            focus_time_id: old_ft.id.clone(),
                            group_id: gid,
                            new_profile_id: n.map(str::to_owned),
                        }),
                        format!(
                            "{} is active. You’re changing {} from {} to {}.",
                            old_ft.name, group_name, old_p.name, new_name
                        ),
                        old_p.name.clone(),
                        new_name.to_owned(),
                        rules,
                        now,
                        end,
                        end,
                        revs,
                        affected_targets_for_groups(rules, &gids),
                        build_affected_rows(rules, &pair, new_p, at),
                    ));
                }
            }

            // General schedule change (calendar, exclusions, sync, enable/pause, or multiple rows).
            let loses = schedule_loses_coverage(old_ft, new_ft, at, rules.strict_mode, rules.strict_mode);
            let loses_profile = old_ft.assignments.iter().any(|oa| {
                if !timeline::focus_time_active_for_group(old_ft, oa.group_id, at, rules.strict_mode) {
                    return false;
                }
                let Some(old_p) = rules.profile_by_id(&oa.profile_id) else {
                    return false;
                };
                match new_ft.assignments.iter().find(|na| na.group_id == oa.group_id) {
                    None => true,
                    Some(na) => rules
                        .profile_by_id(&na.profile_id)
                        .is_some_and(|np| profile_is_weaker(old_p, np)),
                }
            });
            if !loses && !loses_profile {
                return None;
            }
            let active_pairs: Vec<(String, u32)> = old_ft
                .assignments
                .iter()
                .filter(|a| timeline::focus_time_active_for_group(old_ft, a.group_id, at, rules.strict_mode))
                .map(|a| (old_ft.id.clone(), a.group_id))
                .collect();
            let end = find_all_inactive_at(rules, &active_pairs, at);
            let gids: BTreeSet<u32> = active_pairs.iter().map(|(_, gid)| *gid).collect();
            let mut revs = BTreeMap::new();
            revs.insert(format!("focusTime:{}", old_ft.id), old_ft.revision);
            Some(new_draft(
                format!("focusTime:{}", old_ft.id),
                req.clone(),
                None,
                format!("You’re changing {} while it protects active hours.", old_ft.name),
                format!("{} (current schedule)", old_ft.name),
                format!("{} (proposed changes)", new_ft.name),
                rules,
                now,
                end,
                end,
                revs,
                affected_targets_for_groups(rules, &gids),
                build_affected_rows(rules, &active_pairs, None, at),
            ))
        }
        Action::DailyLimitSave {
            limit,
            apply_tomorrow,
        } => {
            let existing = rules
                .daily_limits
                .iter()
                .find(|d| d.id == limit.id || d.target.eq_ignore_ascii_case(&limit.target))?;
            if !existing.enabled {
                return None;
            }
            if *apply_tomorrow && limit.enabled && limit.limit_minutes > existing.limit_minutes {
                return None; // Scheduled for tomorrow — safe to save immediately!
            }
            let weakens = !limit.enabled || limit.limit_minutes > existing.limit_minutes;
            if !weakens {
                return None;
            }
            let next_midnight = (at.date_naive() + Duration::days(1))
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| Local.from_local_datetime(&dt).earliest())
                .map(|dt| dt.timestamp());
            let mut revs = BTreeMap::new();
            revs.insert(format!("dailyLimit:{}", existing.id), existing.revision);
            Some(new_draft(
                format!("dailyLimit:{}", existing.id),
                req.clone(),
                None,
                if !limit.enabled {
                    format!("You’re disabling today’s daily limit for {}.", existing.target)
                } else {
                    format!(
                        "You’re raising today’s daily limit for {} from {} min to {} min.",
                        existing.target, existing.limit_minutes, limit.limit_minutes
                    )
                },
                format!("{} min/day", existing.limit_minutes),
                if !limit.enabled {
                    "Disabled".into()
                } else {
                    format!("{} min/day", limit.limit_minutes)
                },
                rules,
                now,
                next_midnight,
                next_midnight,
                revs,
                vec![existing.target.clone()],
                vec![],
            ))
        }
        Action::DailyLimitDelete { id } => {
            let existing = rules.daily_limits.iter().find(|d| d.id == *id)?;
            if !existing.enabled {
                return None;
            }
            let next_midnight = (at.date_naive() + Duration::days(1))
                .and_hms_opt(0, 0, 0)
                .and_then(|dt| Local.from_local_datetime(&dt).earliest())
                .map(|dt| dt.timestamp());
            let mut revs = BTreeMap::new();
            revs.insert(format!("dailyLimit:{}", existing.id), existing.revision);
            Some(new_draft(
                format!("dailyLimit:{}", existing.id),
                req.clone(),
                None,
                format!("You’re removing today’s daily limit for {}.", existing.target),
                format!("{} min/day", existing.limit_minutes),
                "Removed".into(),
                rules,
                now,
                next_midnight,
                next_midnight,
                revs,
                vec![existing.target.clone()],
                vec![],
            ))
        }
        // Indirect weakening via Groups (removing a target or deleting a group used by active focus times).
        Action::Group { change } => {
            let (gid, desc) = match change {
                GroupEdit::Delete { id } => (*id, "deleting a group"),
                GroupEdit::RemoveSite { id, .. } => (*id, "removing a website from a group"),
                GroupEdit::RemoveApp { id, .. } => (*id, "removing an app from a group"),
                _ => return None,
            };
            let active_pairs: Vec<(String, u32)> = rules
                .focus_times
                .iter()
                .filter(|ft| timeline::focus_time_active_for_group(ft, gid, at, rules.strict_mode))
                .map(|ft| (ft.id.clone(), gid))
                .collect();
            if active_pairs.is_empty() {
                return None;
            }
            let end = find_all_inactive_at(rules, &active_pairs, at);
            let group_name = rules
                .groups
                .iter()
                .find(|g| g.id == gid)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| format!("Group {gid}"));
            let mut revs = BTreeMap::new();
            revs.insert(format!("group:{gid}"), 1);
            Some(new_draft(
                format!("group:{gid}"),
                req.clone(),
                None,
                format!("You’re {desc} ({group_name}) while an active schedule uses it."),
                format!("{group_name} (current)"),
                format!("{group_name} (updated)"),
                rules,
                now,
                end,
                end,
                revs,
                affected_targets_for_groups(rules, &BTreeSet::from([gid])),
                build_affected_rows(rules, &active_pairs, None, at),
            ))
        }
        _ => None,
    }
}

pub fn build_dialog_payload(draft: &PendingEdit) -> Value {
    let choices: Vec<&str> = if draft.continuous {
        vec!["cancel", "startCountdown"]
    } else {
        vec!["cancel", "waitUntilEnd", "startCountdown"]
    };
    let countdown_label = if draft.current_protection == "strict" {
        "24-hour"
    } else {
        "30-minute"
    };
    let description = if draft.continuous {
        format!(
            "This schedule runs continuously. You can start a {countdown_label} countdown to review this change, or keep your current limits."
        )
    } else {
        format!(
            "You can wait until this block ends to review this change, or start a {countdown_label} countdown. Your current limits stay in place until you confirm the change or this block ends."
        )
    };
    json!({
        "kind": "protectedEdit",
        "draftId": draft.id,
        "scopeKey": draft.scope_key,
        "title": "When would you like to change this limit?",
        "summary": draft.summary,
        "description": description,
        "currentLabel": draft.current_label,
        "proposedLabel": draft.proposed_label,
        "currentProtection": draft.current_protection,
        "continuous": draft.continuous,
        "blockEndsAt": draft.block_ends_at,
        "allInactiveAt": draft.all_inactive_at,
        "countdownSecs": draft.countdown_secs,
        "earliestReviewAt": draft.created_at + draft.countdown_secs,
        "confirmWindowSecs": draft.confirm_window_secs,
        "choices": choices,
        "affectedTargets": draft.affected_targets,
        "affectedRows": draft.affected_rows,
    })
}

impl PendingStore {
    pub fn load(path: &Path) -> Self {
        let edits = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<PendingEdit>>(&bytes).ok())
            .unwrap_or_default();
        Self {
            edits,
            staged: BTreeMap::new(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(&self.edits).map_err(|e| e.to_string())?;
        write_atomic(path, &bytes).map_err(|e| e.to_string())
    }

    pub fn stage_draft(&mut self, draft: PendingEdit) -> Value {
        let payload = build_dialog_payload(&draft);
        // Keep only a bounded number of uncommitted drafts in memory.
        if self.staged.len() > 24 {
            self.staged.clear();
        }
        self.staged.insert(draft.id.clone(), draft);
        payload
    }

    pub fn commit_choice(
        &mut self,
        draft_id: &str,
        choice: &str,
        now: i64,
    ) -> Result<Value, String> {
        if choice == "cancel" {
            self.staged.remove(draft_id);
            return Ok(json!({ "cancelled": true, "draftId": draft_id }));
        }
        let mut draft = self
            .staged
            .remove(draft_id)
            .ok_or("This edit prompt is no longer active. Save your edit again to choose.")?;
        match choice {
            "waitUntilEnd" => {
                if draft.continuous || draft.block_ends_at.is_none() {
                    return Err("This schedule runs continuously and has no end to wait for. Start the countdown instead.".into());
                }
                draft.choice = PendingChoice::WaitUntilEnd;
                draft.created_at = now;
                draft.last_seen_wall = now;
                draft.review_at = draft.block_ends_at;
                draft.confirm_expires_at = None;
            }
            "startCountdown" => {
                draft.choice = PendingChoice::Countdown;
                draft.created_at = now;
                draft.last_seen_wall = now;
                let review = now.saturating_add(draft.countdown_secs);
                draft.review_at = Some(review);
                draft.confirm_expires_at = Some(review.saturating_add(draft.confirm_window_secs));
            }
            _ => return Err("Choose Cancel, Wait until block ends, or Start countdown.".into()),
        }
        let scope = draft.scope_key.clone();
        self.edits.retain(|e| e.scope_key != scope);
        let view = self.describe_edit_raw(&draft, now, false, false);
        self.edits.push(draft);
        Ok(json!({ "pendingEdit": view }))
    }

    pub fn cancel_edit(&mut self, edit_id: &str) -> Result<bool, String> {
        let before = self.edits.len();
        self.edits.retain(|e| e.id != edit_id);
        Ok(self.edits.len() < before)
    }

    fn scope_still_active(&self, edit: &PendingEdit, rules: &Rules, now: i64) -> bool {
        let Some(at) = Local.timestamp_opt(now, 0).single() else {
            return true;
        };
        if let Some(patch) = &edit.single_assignment_patch {
            return rules.focus_time_by_id(&patch.focus_time_id).is_some_and(|ft| {
                timeline::focus_time_active_for_group(ft, patch.group_id, at, rules.strict_mode)
            });
        }
        if let Some(ft_id) = edit.scope_key.strip_prefix("focusTime:") {
            return rules
                .focus_time_by_id(ft_id)
                .is_some_and(|ft| timeline::focus_time_any_active(ft, at, rules.strict_mode));
        }
        if let Some(pid) = edit.scope_key.strip_prefix("profile:") {
            return rules.profile_references(pid).into_iter().any(|(ft_id, gid)| {
                rules.focus_time_by_id(&ft_id).is_some_and(|ft| {
                    timeline::focus_time_active_for_group(ft, gid, at, rules.strict_mode)
                })
            });
        }
        if let Some(dl_id) = edit.scope_key.strip_prefix("dailyLimit:") {
            return rules
                .daily_limits
                .iter()
                .any(|d| d.id == dl_id && d.enabled);
        }
        timeline::schedule_coverage(rules, at).is_active() || rules.manual_end(now) > now
    }

    fn revisions_stale(&self, edit: &PendingEdit, rules: &Rules) -> bool {
        for (key, &bound_rev) in &edit.bound_revisions {
            if let Some(pid) = key.strip_prefix("profile:") {
                let current = rules.profile_by_id(pid).map(|p| p.revision);
                if current != Some(bound_rev) {
                    return true;
                }
            } else if let Some(ft_id) = key.strip_prefix("focusTime:") {
                let current = rules.focus_time_by_id(ft_id).map(|ft| ft.revision);
                if current != Some(bound_rev) {
                    return true;
                }
            } else if let Some(dl_id) = key.strip_prefix("dailyLimit:") {
                let current = rules.daily_limits.iter().find(|d| d.id == dl_id).map(|d| d.revision);
                if current != Some(bound_rev) {
                    return true;
                }
            }
        }
        false
    }

    fn describe_edit_raw(
        &self,
        edit: &PendingEdit,
        now: i64,
        stale: bool,
        still_active: bool,
    ) -> Value {
        let clock_rollback = now < edit.created_at || now.saturating_add(60) < edit.last_seen_wall;
        let effective_now = now.max(edit.last_seen_wall);
        let expired = edit
            .confirm_expires_at
            .is_some_and(|exp| effective_now >= exp);
        let countdown_ready = edit
            .review_at
            .is_some_and(|rev| effective_now >= rev)
            && !expired;
        let block_ended_earlier = !still_active;

        let state = if clock_rollback {
            PendingState::ClockRollback
        } else if stale {
            PendingState::Stale
        } else if expired {
            PendingState::Expired
        } else if countdown_ready || block_ended_earlier {
            PendingState::Ready
        } else {
            PendingState::Waiting
        };

        let remaining_secs = edit
            .review_at
            .map(|r| (r - effective_now).max(0))
            .unwrap_or(0);
        let earlier_option = if edit.choice == PendingChoice::Countdown
            && !edit.continuous
            && edit.block_ends_at.is_some_and(|be| edit.review_at.is_some_and(|r| be < r))
        {
            edit.block_ends_at
        } else {
            None
        };

        json!({
            "id": edit.id,
            "scopeKey": edit.scope_key,
            "summary": edit.summary,
            "currentLabel": edit.current_label,
            "proposedLabel": edit.proposed_label,
            "currentProtection": edit.current_protection,
            "choice": edit.choice,
            "state": state,
            "continuous": edit.continuous,
            "blockEndsAt": edit.block_ends_at,
            "allInactiveAt": edit.all_inactive_at,
            "reviewAt": edit.review_at,
            "confirmExpiresAt": edit.confirm_expires_at,
            "earlierOptionAt": earlier_option,
            "remainingSecs": remaining_secs,
            "canReviewNow": matches!(state, PendingState::Ready),
            "affectedTargets": edit.affected_targets,
            "affectedRows": edit.affected_rows,
            "readyNotified": edit.ready_notified,
        })
    }

    pub fn view(&mut self, rules: &Rules, now: i64) -> Vec<Value> {
        // Advance monotonic high-water mark when wall clock moves forward.
        for edit in &mut self.edits {
            if now > edit.last_seen_wall {
                edit.last_seen_wall = now;
            }
        }
        self.edits
            .iter()
            .map(|edit| {
                let stale = self.revisions_stale(edit, rules);
                let active = self.scope_still_active(edit, rules, now);
                self.describe_edit_raw(edit, now, stale, active)
            })
            .collect()
    }

    pub fn take_ready_notifications(&mut self, rules: &Rules, now: i64) -> Vec<Value> {
        let mut ready = Vec::new();
        for idx in 0..self.edits.len() {
            if self.edits[idx].ready_notified {
                continue;
            }
            let stale = self.revisions_stale(&self.edits[idx], rules);
            let active = self.scope_still_active(&self.edits[idx], rules, now);
            let desc = self.describe_edit_raw(&self.edits[idx], now, stale, active);
            if desc["state"] == "ready" {
                self.edits[idx].ready_notified = true;
                ready.push(desc);
            }
        }
        ready
    }

    pub fn confirm_edit(
        &mut self,
        edit_id: &str,
        rules: &Rules,
        now: i64,
    ) -> Result<Action, String> {
        let Some(pos) = self.edits.iter().position(|e| e.id == edit_id) else {
            return Err("This pending change is no longer available.".into());
        };
        let edit = self.edits[pos].clone();

        // 1. Clock rollback check
        if now < edit.created_at || now.saturating_add(60) < edit.last_seen_wall {
            return Err(
                "Clock change detected. Your current limits remain active until time advances normally.".into(),
            );
        }
        self.edits[pos].last_seen_wall = self.edits[pos].last_seen_wall.max(now);

        // 2. Newly applied Strict mode cannot be bypassed by a shorter Normal timer!
        if rules.strict_mode && edit.current_protection != "strict" {
            self.edits.remove(pos);
            return Err(
                "Strict mode is now active. A Normal countdown cannot weaken a Strict rule — save your change again to start a 24-hour review.".into(),
            );
        }

        // 3. Revision staleness check (unrelated edits do NOT invalidate this scope).
        if self.revisions_stale(&edit, rules) {
            return Err(
                "This rule changed while your draft was waiting. Cancel this draft and review your latest settings.".into(),
            );
        }

        // 4. Confirmation window expiry check (keep draft visible; never auto-apply).
        if edit.confirm_expires_at.is_some_and(|exp| now >= exp) {
            return Err(
                "The confirmation window expired. Cancel this draft and recheck protection to make a new choice.".into(),
            );
        }

        let still_active = self.scope_still_active(&edit, rules, now);
        let ready_by_timer = edit.review_at.is_some_and(|r| now >= r);

        // 5. WaitUntilEnd must recheck protection if a new block is active when user returns.
        if edit.choice == PendingChoice::WaitUntilEnd && still_active {
            if ready_by_timer {
                return Err(
                    "Another protected block is now active. Your draft stays saved — wait for the next gap or start a countdown.".into(),
                );
            }
            return Err("This block has not ended yet. Your current limits remain in place.".into());
        }

        // 6. Countdown must be finished OR protection must have ended earlier.
        if edit.choice == PendingChoice::Countdown && !ready_by_timer && still_active {
            let left = edit.review_at.map(|r| (r - now).max(0)).unwrap_or(0);
            return Err(format!(
                "Wait {} before reviewing this change.",
                format_remaining(left)
            ));
        }

        // 7. Build the action cleanly: if this was a single-assignment patch,
        // apply it on top of the latest FocusTime so unrelated edits survive!
        let action: Action = if let Some(patch) = &edit.single_assignment_patch {
            let mut latest_ft = rules
                .focus_time_by_id(&patch.focus_time_id)
                .cloned()
                .ok_or("The focus time no longer exists.")?;
            latest_ft.assignments.retain(|a| a.group_id != patch.group_id);
            if let Some(pid) = &patch.new_profile_id {
                latest_ft.assignments.push(crate::FocusAssignment {
                    group_id: patch.group_id,
                    profile_id: pid.clone(),
                });
            }
            Action::FocusTimeSave {
                focus_time: latest_ft,
            }
        } else {
            serde_json::from_value(edit.action.clone()).map_err(|e| e.to_string())?
        };

        self.edits.remove(pos);
        Ok(action)
    }
}

fn format_remaining(secs: i64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{} min", (secs + 59) / 60)
    } else {
        let h = secs / 3600;
        let m = (secs % 3600 + 59) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DailyLimit, DayRange, DaySchedule, FocusAssignment, Group, ScheduleMode};

    fn base_rules(strict: bool, continuous: bool) -> Rules {
        let mut r = Rules::new_install();
        r.strict_mode = strict;
        r.groups = vec![
            Group {
                id: 1,
                name: "Social".into(),
                sites: vec!["x.com".into()],
                apps: vec![],
                enabled: true,
                session_choice: None,
                choice_until: 0,
            },
            Group {
                id: 2,
                name: "Messaging".into(),
                sites: vec!["slack.com".into()],
                apps: vec![],
                enabled: true,
                session_choice: None,
                choice_until: 0,
            },
        ];
        r.profiles = policy::starter_profiles();
        let mut days = FocusTime::empty_days();
        if continuous {
            for d in &mut days {
                *d = DaySchedule {
                    enabled: true,
                    all_day: true,
                    ranges: vec![],
                    exclusions: vec![],
                };
            }
        } else {
            for d in 0..5 {
                days[d] = DaySchedule {
                    enabled: true,
                    all_day: false,
                    ranges: vec![DayRange { start: 9 * 60, end: 12 * 60 }],
                    exclusions: vec![],
                };
            }
        }
        r.focus_times = vec![FocusTime {
            id: "deep-work".into(),
            name: "Deep work".into(),
            enabled: true,
            paused: false,
            revision: 1,
            mode: ScheduleMode::Simple,
            days,
            sync_groups: vec![],
            assignments: vec![
                FocusAssignment {
                    group_id: 1,
                    profile_id: policy::COMPLETE_BAN_PROFILE_ID.into(),
                },
                FocusAssignment {
                    group_id: 2,
                    profile_id: policy::QUICK_PAUSE_PROFILE_ID.into(),
                },
            ],
            skipped_until: 0,
        }];
        r
    }

    #[test]
    fn finite_normal_and_strict_offer_both_choices_and_allow_early_gap_review() {
        let now = Local.with_ymd_and_hms(2026, 11, 10, 11, 45, 0).unwrap().timestamp();
        let r = base_rules(false, false);
        let mut next_ft = r.focus_times[0].clone();
        next_ft.assignments[0].profile_id = policy::QUICK_PAUSE_PROFILE_ID.into();
        let action = Action::FocusTimeSave { focus_time: next_ft.clone() };
        let req = serde_json::to_value(&action).unwrap();

        let draft = evaluate_action(&action, &req, &r, now).unwrap();
        let dialog = build_dialog_payload(&draft);
        assert_eq!(dialog["continuous"], false);
        assert_eq!(dialog["currentProtection"], "normal");
        assert_eq!(dialog["countdownSecs"], 1800);
        assert_eq!(dialog["choices"], json!(["cancel", "waitUntilEnd", "startCountdown"]));

        // Start 30-minute countdown at 11:45 (block ends earlier at 12:00!).
        let mut store = PendingStore::default();
        store.stage_draft(draft.clone());
        let committed = store.commit_choice(&draft.id, "startCountdown", now).unwrap();
        let edit_id = committed["pendingEdit"]["id"].as_str().unwrap().to_owned();
        assert_eq!(committed["pendingEdit"]["remainingSecs"], 1800);
        assert!(store.confirm_edit(&edit_id, &r, now + 300).is_err());

        // At 12:00 (only 15m elapsed), block ended earlier -> allowed immediately!
        let at_1200 = now + 900;
        let applied = store.confirm_edit(&edit_id, &r, at_1200).unwrap();
        assert!(matches!(applied, Action::FocusTimeSave { .. }));

        // Strict finite schedule requires 24h countdown and offers WaitUntilEnd too.
        let r_strict = base_rules(true, false);
        let strict_draft = evaluate_action(&action, &req, &r_strict, now).unwrap();
        let strict_dialog = build_dialog_payload(&strict_draft);
        assert_eq!(strict_dialog["currentProtection"], "strict");
        assert_eq!(strict_dialog["countdownSecs"], 86_400);
        assert_eq!(strict_dialog["choices"], json!(["cancel", "waitUntilEnd", "startCountdown"]));
    }

    #[test]
    fn continuous_normal_and_strict_have_no_wait_until_end_and_remain_editable() {
        let now = Local.with_ymd_and_hms(2026, 11, 10, 10, 0, 0).unwrap().timestamp();
        for strict in [false, true] {
            let r = base_rules(strict, true);
            let action = Action::FocusTimePause {
                id: "deep-work".into(),
                paused: true,
            };
            let req = serde_json::to_value(&action).unwrap();
            let draft = evaluate_action(&action, &req, &r, now).unwrap();
            let dialog = build_dialog_payload(&draft);
            assert_eq!(dialog["continuous"], true);
            assert!(dialog["blockEndsAt"].is_null());
            assert_eq!(dialog["choices"], json!(["cancel", "startCountdown"]));
            assert!(dialog["description"]
                .as_str()
                .unwrap()
                .contains("runs continuously"));

            let mut store = PendingStore::default();
            store.stage_draft(draft.clone());
            // Trying to force waitUntilEnd on continuous must fail.
            assert!(store.commit_choice(&draft.id, "waitUntilEnd", now).is_err());

            // Starting countdown works and succeeds after the exact delay.
            store.stage_draft(draft.clone());
            store.commit_choice(&draft.id, "startCountdown", now).unwrap();
            let wait = if strict { STRICT_COUNTDOWN_SECS } else { NORMAL_COUNTDOWN_SECS };
            assert!(store.confirm_edit(&draft.id, &r, now + wait - 1).is_err());
            let ok = store.confirm_edit(&draft.id, &r, now + wait).unwrap();
            assert!(matches!(ok, Action::FocusTimePause { paused: true, .. }));
        }
    }

    #[test]
    fn independent_row_edit_survives_strengthening_other_row_and_handles_restart_clock_and_expiry() {
        let now = Local.with_ymd_and_hms(2026, 11, 10, 10, 0, 0).unwrap().timestamp();
        let mut r = base_rules(false, true);

        // Weaken Social (group 1) from CompleteBan to QuickPause.
        let mut next_ft = r.focus_times[0].clone();
        next_ft.assignments[0].profile_id = policy::QUICK_PAUSE_PROFILE_ID.into();
        let action = Action::FocusTimeSave { focus_time: next_ft };
        let req = serde_json::to_value(&action).unwrap();
        let draft = evaluate_action(&action, &req, &r, now).unwrap();
        assert_eq!(draft.scope_key, "assignment:deep-work:1");

        let tmp = std::env::temp_dir().join(format!("nomore-pending-test-{}.json", fastrand::u64(..)));
        let mut store = PendingStore::default();
        store.stage_draft(draft.clone());
        store.commit_choice(&draft.id, "startCountdown", now).unwrap();
        store.save(&tmp).unwrap();

        // Strengthen Messaging (group 2) to CompleteBan — saves IMMEDIATELY without delaying Social!
        let mut strengthen_ft = r.focus_times[0].clone();
        strengthen_ft.assignments[1].profile_id = policy::COMPLETE_BAN_PROFILE_ID.into();
        let str_action = Action::FocusTimeSave { focus_time: strengthen_ft };
        let str_req = serde_json::to_value(&str_action).unwrap();
        assert!(evaluate_action(&str_action, &str_req, &r, now + 10).is_none());
        r.apply(str_action, now + 10).unwrap();

        // Simulate helper restart by reloading from disk.
        let mut restarted = PendingStore::load(&tmp);
        let _ = fs::remove_file(&tmp);

        // Clock rollback rejected.
        assert!(restarted.confirm_edit(&draft.id, &r, now - 10).is_err());

        // Ready notification fires once at +1800s without applying automatically.
        let notes = restarted.take_ready_notifications(&r, now + 1800);
        assert_eq!(notes.len(), 1);
        assert!(restarted.take_ready_notifications(&r, now + 1805).is_empty());

        // Confirmation window expired at +1800+600 -> rejected, draft stays visible!
        assert!(restarted.confirm_edit(&draft.id, &r, now + 2400).is_err());
        assert_eq!(restarted.edits.len(), 1);
        let view = restarted.view(&r, now + 2400);
        assert_eq!(view[0]["state"], "expired");

        // Fresh countdown confirmed at +1800 applies Social change while preserving Messaging ban!
        let mut fresh = PendingStore::default();
        fresh.stage_draft(draft.clone());
        fresh.commit_choice(&draft.id, "startCountdown", now).unwrap();
        let applied = fresh.confirm_edit(&draft.id, &r, now + 1800).unwrap();
        r.apply(applied, now + 1800).unwrap();
        let social = r.focus_times[0].assignments.iter().find(|a| a.group_id == 1).unwrap();
        let messaging = r.focus_times[0].assignments.iter().find(|a| a.group_id == 2).unwrap();
        assert_eq!(social.profile_id, policy::QUICK_PAUSE_PROFILE_ID);
        assert_eq!(messaging.profile_id, policy::COMPLETE_BAN_PROFILE_ID);
    }

    #[test]
    fn newly_applied_strict_blocks_shorter_normal_timer_and_daily_limit_protects_same_day() {
        let now = Local.with_ymd_and_hms(2026, 11, 10, 10, 0, 0).unwrap().timestamp();
        let mut r = base_rules(false, true);
        let action = Action::FocusTimePause {
            id: "deep-work".into(),
            paused: true,
        };
        let req = serde_json::to_value(&action).unwrap();
        let draft = evaluate_action(&action, &req, &r, now).unwrap();
        let mut store = PendingStore::default();
        store.stage_draft(draft.clone());
        store.commit_choice(&draft.id, "startCountdown", now).unwrap();

        // Enable Strict mode AFTER the Normal countdown started.
        r.strict_mode = true;
        assert!(store.confirm_edit(&draft.id, &r, now + 1800).is_err());

        // Daily limit: same-day increase is protected; apply_tomorrow saves immediately.
        r.daily_limits.push(DailyLimit {
            id: "ig".into(),
            target: "instagram.com".into(),
            limit_minutes: 20,
            enabled: true,
            mode: crate::DailyLimitMode::Usage,
            user_consented_allowance: false,
            revision: 1,
            pending_increase_minutes: None,
            pending_increase_day: None,
        });
        let raised_same_day = Action::DailyLimitSave {
            limit: DailyLimit { limit_minutes: 40, ..r.daily_limits[0].clone() },
            apply_tomorrow: false,
        };
        assert!(evaluate_action(
            &raised_same_day,
            &serde_json::to_value(&raised_same_day).unwrap(),
            &r,
            now
        )
        .is_some());
        let raised_tomorrow = Action::DailyLimitSave {
            limit: DailyLimit { limit_minutes: 40, ..r.daily_limits[0].clone() },
            apply_tomorrow: true,
        };
        assert!(evaluate_action(
            &raised_tomorrow,
            &serde_json::to_value(&raised_tomorrow).unwrap(),
            &r,
            now
        )
        .is_none());

        // Indirect weakening: removing a site from a group used by an active schedule.
        r.strict_mode = false;
        let remove_site = Action::Group {
            change: GroupEdit::RemoveSite {
                id: 1,
                site: "x.com".into(),
            },
        };
        let ind = evaluate_action(&remove_site, &serde_json::to_value(&remove_site).unwrap(), &r, now).unwrap();
        assert_eq!(ind.scope_key, "group:1");

        // Shared profile edit: weakening a profile used across schedules produces affected rows & blocks stale drafts.
        let weaker_ban = BlockerProfile {
            id: policy::COMPLETE_BAN_PROFILE_ID.into(),
            name: "No scrolling".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![policy::ProfileStep {
                id: "w1".into(),
                kind: policy::ProfileStepKind::Wait { duration_secs: 15 },
            }],
            final_wait_secs: None,
            archived: false,
        };
        let shared = Action::ProfileSave { profile: weaker_ban };
        let shared_draft = evaluate_action(&shared, &serde_json::to_value(&shared).unwrap(), &r, now).unwrap();
        assert_eq!(shared_draft.scope_key, format!("profile:{}", policy::COMPLETE_BAN_PROFILE_ID));
        assert!(!shared_draft.affected_rows.is_empty());

        let mut s = PendingStore::default();
        s.stage_draft(shared_draft.clone());
        s.commit_choice(&shared_draft.id, "startCountdown", now).unwrap();
        // Bump profile revision -> draft becomes stale and cannot be confirmed.
        r.profiles
            .iter_mut()
            .find(|p| p.id == policy::COMPLETE_BAN_PROFILE_ID)
            .unwrap()
            .revision = 2;
        assert!(s.confirm_edit(&shared_draft.id, &r, now + 1800).is_err());
        assert_eq!(s.view(&r, now + 1800)[0]["state"], "stale");
        // Cancelling removes only that edit.
        assert!(s.cancel_edit(&shared_draft.id).unwrap());
        assert!(s.edits.is_empty());

        // Regression: adding larger Sudoku boards drops the automatic final-wait floor
        // from 15s -> 10s while raising total minimum 18s -> 178s. Must NOT be flagged weaker!
        let short_profile = BlockerProfile {
            id: "std".into(),
            name: "Standard unlock".into(),
            revision: 1,
            mode: BlockerMode::Reducer,
            steps: vec![policy::ProfileStep {
                id: "m1".into(),
                kind: policy::ProfileStepKind::Math { level: 1 },
            }],
            final_wait_secs: None,
            archived: false,
        };
        let much_stronger = BlockerProfile {
            steps: vec![
                policy::ProfileStep {
                    id: "m1".into(),
                    kind: policy::ProfileStepKind::Math { level: 1 },
                },
                policy::ProfileStep {
                    id: "s1".into(),
                    kind: policy::ProfileStepKind::Sudoku {
                        size: policy::SudokuSize::Classic,
                        tier: 10,
                    },
                },
                policy::ProfileStep {
                    id: "s2".into(),
                    kind: policy::ProfileStepKind::Sudoku {
                        size: policy::SudokuSize::Medium,
                        tier: 10,
                    },
                },
            ],
            ..short_profile.clone()
        };
        assert!(!profile_is_weaker(&short_profile, &much_stronger));
        assert!(profile_is_weaker(&much_stronger, &short_profile));
    }
}
