//! Minimal, privacy-preserving local balance tracker for Daily limits.
//!
//! Stored separately from optional statistics (`daily_balances.json`, 0600).
//! Contains ONLY canonical target key, local day key, consumed milliseconds,
//! and minimal monotonic reset bookkeeping. Never stores URLs, paths, tab
//! titles, or browsing timelines, and is never included in statistics exports.

use crate::{hostnames, write_atomic, DailyLimit, DailyLimitMode, Rules};
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const MAX_SINGLE_SAMPLE_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyBalance {
    pub target: String,
    pub day_key: String,
    pub consumed_ms: u64,
    pub last_reset_key: String,
    pub last_wall_ts: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyBalanceStore {
    pub balances: BTreeMap<String, DailyBalance>,
    /// Transient monotonic timestamp of the last eligible foreground sample.
    #[serde(skip)]
    last_mono_ms: Option<u64>,
    #[serde(skip)]
    last_sample_ts: Option<i64>,
    #[serde(skip)]
    last_sample_targets: BTreeSet<String>,
}

pub fn local_day_key(at: &DateTime<Local>) -> String {
    at.format("%Y-%m-%d").to_string()
}

/// Canonicalize a hostname or alias (e.g. `m.instagram.com`, `www.instagr.am`,
/// `old.reddit.com`, `mobile.twitter.com`) against configured daily limit targets.
pub fn canonicalize_against_limits(raw: &str, limits: &[DailyLimit]) -> Option<String> {
    if raw.starts_with("app:") {
        return limits
            .iter()
            .find(|dl| dl.target.eq_ignore_ascii_case(raw))
            .map(|dl| dl.target.clone());
    }
    let lowered = raw.trim().to_ascii_lowercase();
    let stripped = lowered.strip_prefix("www.").unwrap_or(&lowered);
    for dl in limits {
        if dl.target.starts_with("app:") {
            continue;
        }
        let aliases = hostnames(std::slice::from_ref(&dl.target));
        if aliases.contains(&lowered) || aliases.contains(stripped) {
            return Some(dl.target.clone());
        }
        if stripped.ends_with(&format!(".{}", dl.target)) {
            return Some(dl.target.clone());
        }
    }
    None
}

impl DailyBalanceStore {
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<DailyBalanceStore>(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(path, &bytes).map_err(|e| e.to_string())
    }

    /// Roll over balances at local midnight and prevent duplicate resets after clock rollback.
    /// Also applies any scheduled `pending_increase_minutes` whose local day has arrived.
    pub fn rollover(&mut self, rules: &mut Rules, at: DateTime<Local>) -> bool {
        let today = local_day_key(&at);
        let now_ts = at.timestamp();
        let mut changed = false;

        // Apply scheduled next-day limit increases when their day arrives.
        for dl in &mut rules.daily_limits {
            if let (Some(new_mins), Some(day)) = (
                dl.pending_increase_minutes,
                dl.pending_increase_day.as_deref(),
            ) {
                if today.as_str() >= day {
                    dl.limit_minutes = new_mins;
                    dl.pending_increase_minutes = None;
                    dl.pending_increase_day = None;
                    dl.revision = dl.revision.saturating_add(1);
                    changed = true;
                }
            }
        }

        // Discard expired balances from strictly earlier days; guard against clock rollback
        // by refusing to reset if `today < last_reset_key`.
        let mut to_remove = Vec::new();
        for (target, bal) in &mut self.balances {
            if !rules.daily_limits.iter().any(|dl| dl.target == *target) {
                // Keep balance through same-day delete/recreate! Only prune on day change.
                if today > bal.day_key {
                    to_remove.push(target.clone());
                }
                continue;
            }
            if today > bal.last_reset_key {
                // Legitimate new local day -> reset consumed allowance once.
                bal.day_key = today.clone();
                bal.last_reset_key = today.clone();
                bal.consumed_ms = 0;
                bal.last_wall_ts = now_ts;
                changed = true;
            } else if today < bal.last_reset_key {
                // Clock rolled back! Do NOT reset today's consumed balance.
                bal.last_wall_ts = bal.last_wall_ts.max(now_ts);
            }
        }
        for key in to_remove {
            self.balances.remove(&key);
            changed = true;
        }
        changed
    }

    fn ensure_entry(&mut self, target: &str, at: DateTime<Local>) -> &mut DailyBalance {
        let today = local_day_key(&at);
        let now_ts = at.timestamp();
        self.balances
            .entry(target.to_owned())
            .or_insert_with(|| DailyBalance {
                target: target.to_owned(),
                day_key: today.clone(),
                consumed_ms: 0,
                last_reset_key: today,
                last_wall_ts: now_ts,
            })
    }

    /// Record a monotonic foreground usage sample.
    /// - Deduplicates simultaneous windows (canonical targets collected into a `BTreeSet`).
    /// - Splits elapsed time accurately at local midnight.
    /// - Credits nothing when `!eligible` (background tab, blocked overlay, wait, sleep, locked).
    /// - Returns targets that crossed into exhaustion on this sample.
    pub fn record_sample(
        &mut self,
        raw_targets: &[String],
        eligible: bool,
        mono_ms: u64,
        rules: &mut Rules,
        at: DateTime<Local>,
    ) -> Vec<String> {
        self.rollover(rules, at);

        let mut canonical_set = BTreeSet::new();
        if eligible {
            for raw in raw_targets {
                if let Some(canon) = canonicalize_against_limits(raw, &rules.daily_limits) {
                    let is_usage_enabled = rules.daily_limits.iter().any(|dl| {
                        dl.target == canon && dl.enabled && dl.mode == DailyLimitMode::Usage
                    });
                    if is_usage_enabled {
                        canonical_set.insert(canon);
                    }
                }
            }
        }

        let mut newly_exhausted = Vec::new();
        if eligible {
            if let (Some(prev_mono), Some(prev_ts)) = (self.last_mono_ms, self.last_sample_ts) {
                let delta_ms = mono_ms.saturating_sub(prev_mono).min(MAX_SINGLE_SAMPLE_MS);
                if delta_ms > 0 {
                    // Only charge targets continuously active across the interval.
                    let charged: Vec<String> = self
                        .last_sample_targets
                        .intersection(&canonical_set)
                        .cloned()
                        .collect();
                    let today = local_day_key(&at);
                    let prev_dt = Local.timestamp_opt(prev_ts, 0).single();
                    let crossed_midnight = prev_dt
                        .as_ref()
                        .is_some_and(|p| local_day_key(p) < today);

                    let today_portion_ms = if crossed_midnight {
                        // Charge only the portion after local midnight to the new day.
                        let secs_since_midnight = i64::from(at.hour()) * 3600
                            + i64::from(at.minute()) * 60
                            + i64::from(at.second());
                        let ms_since_midnight = (secs_since_midnight.max(0) as u64) * 1000;
                        ms_since_midnight.min(delta_ms)
                    } else {
                        delta_ms
                    };

                    for target in charged {
                        let Some(limit_mins) = rules
                            .daily_limits
                            .iter()
                            .find(|dl| dl.target == target && dl.enabled)
                            .map(|dl| dl.limit_minutes)
                        else {
                            continue;
                        };
                        let limit_ms = u64::from(limit_mins) * 60_000;
                        let bal = self.ensure_entry(&target, at);
                        let was_exhausted = bal.consumed_ms >= limit_ms;
                        bal.consumed_ms = bal.consumed_ms.saturating_add(today_portion_ms);
                        bal.last_wall_ts = bal.last_wall_ts.max(at.timestamp());
                        if !was_exhausted && bal.consumed_ms >= limit_ms {
                            newly_exhausted.push(target);
                        }
                    }
                }
            }
            self.last_mono_ms = Some(mono_ms);
            self.last_sample_ts = Some(at.timestamp());
            self.last_sample_targets = canonical_set;
        } else {
            self.last_mono_ms = None;
            self.last_sample_ts = None;
            self.last_sample_targets.clear();
        }

        // End applicable active exceptions on exhaustion.
        for t in &newly_exhausted {
            rules.site_breaks.remove(t);
        }
        newly_exhausted
    }

    /// Credit explicitly granted break duration for targets in user-consented `AccessAllowance` mode.
    pub fn record_access_allowance_grant(
        &mut self,
        target: &str,
        granted_secs: u64,
        rules: &Rules,
        at: DateTime<Local>,
    ) {
        let Some(dl) = rules.daily_limits.iter().find(|dl| {
            dl.target.eq_ignore_ascii_case(target)
                && dl.enabled
                && dl.mode == DailyLimitMode::AccessAllowance
                && dl.user_consented_allowance
        }) else {
            return;
        };
        let bal = self.ensure_entry(&dl.target, at);
        bal.consumed_ms = bal.consumed_ms.saturating_add(granted_secs.saturating_mul(1000));
        bal.last_wall_ts = bal.last_wall_ts.max(at.timestamp());
    }

    pub fn exhausted_targets(&self, rules: &Rules, at: DateTime<Local>) -> BTreeSet<String> {
        let today = local_day_key(&at);
        let mut out = BTreeSet::new();
        for dl in &rules.daily_limits {
            if !dl.enabled {
                continue;
            }
            let limit_ms = u64::from(dl.limit_minutes) * 60_000;
            if let Some(bal) = self.balances.get(&dl.target) {
                // Use consumed balance if same day OR if clock rolled back (day_key > today).
                if bal.day_key >= today && bal.consumed_ms >= limit_ms {
                    out.insert(dl.target.clone());
                }
            }
        }
        out
    }

    pub fn remaining_secs_map(&self, rules: &Rules, at: DateTime<Local>) -> BTreeMap<String, u64> {
        let today = local_day_key(&at);
        let mut out = BTreeMap::new();
        for dl in rules.daily_limits.iter().filter(|dl| dl.enabled) {
            let limit_ms = u64::from(dl.limit_minutes) * 60_000;
            let consumed = self
                .balances
                .get(&dl.target)
                .filter(|b| b.day_key >= today)
                .map_or(0, |b| b.consumed_ms);
            let rem_secs = limit_ms.saturating_sub(consumed).div_ceil(1000);
            out.insert(dl.target.clone(), rem_secs);
        }
        out
    }

    pub fn view(&self, rules: &Rules, at: DateTime<Local>, browser_access: bool) -> Vec<serde_json::Value> {
        let today = local_day_key(&at);
        let next_midnight = (at.date_naive() + Duration::days(1))
            .and_hms_opt(0, 0, 0)
            .and_then(|dt| Local.from_local_datetime(&dt).earliest())
            .map(|dt| dt.timestamp());
        rules
            .daily_limits
            .iter()
            .map(|dl| {
                let is_app = dl.target.starts_with("app:");
                let tracking_available = if is_app {
                    true
                } else {
                    browser_access || dl.mode == DailyLimitMode::AccessAllowance
                };
                let limit_ms = u64::from(dl.limit_minutes) * 60_000;
                let consumed_ms = self
                    .balances
                    .get(&dl.target)
                    .filter(|b| b.day_key >= today)
                    .map_or(0, |b| b.consumed_ms);
                let remaining_secs = limit_ms.saturating_sub(consumed_ms).div_ceil(1000);
                let exhausted = dl.enabled && consumed_ms >= limit_ms;
                let near_limit = dl.enabled && !exhausted && remaining_secs <= 300;
                serde_json::json!({
                    "id": dl.id,
                    "target": dl.target,
                    "limitMinutes": dl.limit_minutes,
                    "enabled": dl.enabled,
                    "mode": dl.mode,
                    "userConsentedAllowance": dl.user_consented_allowance,
                    "revision": dl.revision,
                    "consumedSecs": consumed_ms / 1000,
                    "remainingSecs": remaining_secs,
                    "exhausted": exhausted,
                    "nearLimit": near_limit,
                    "resetsAt": next_midnight,
                    "trackingAvailable": tracking_available,
                    "trackingUnavailableReason": if !tracking_available {
                        Some("Allow Accessibility access in Settings to measure active browser tabs, or explicitly switch to Daily access allowance.")
                    } else {
                        None
                    },
                    "pendingIncreaseMinutes": dl.pending_increase_minutes,
                    "pendingIncreaseDay": dl.pending_increase_day,
                    "dayKey": today,
                })
            })
            .collect()
    }
}

pub fn next_day_key(at: &DateTime<Local>) -> NaiveDate {
    at.date_naive() + Duration::days(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ig_rules(limit_minutes: u32) -> Rules {
        let mut r = Rules::new_install();
        r.daily_limits.push(DailyLimit {
            id: "ig".into(),
            target: "instagram.com".into(),
            limit_minutes,
            enabled: true,
            mode: DailyLimitMode::Usage,
            user_consented_allowance: false,
            revision: 1,
            pending_increase_minutes: None,
            pending_increase_day: None,
        });
        r
    }

    #[test]
    fn deduplicates_windows_canonicalizes_aliases_and_splits_at_midnight() {
        let mut r = ig_rules(2);
        let mut store = DailyBalanceStore::default();
        let t0 = Local.with_ymd_and_hms(2026, 11, 10, 23, 59, 50).unwrap();

        // Two simultaneous Instagram windows (alias + canonical) count ONCE!
        let wins = vec!["www.instagram.com".to_owned(), "m.instagram.com".to_owned()];
        store.record_sample(&wins, true, 1_000, &mut r, t0);
        store.record_sample(&wins, true, 6_000, &mut r, t0 + Duration::seconds(5));
        assert_eq!(store.balances["instagram.com"].consumed_ms, 5_000);

        // Background / ineligible sample BEFORE midnight credits zero.
        store.record_sample(&wins, false, 9_000, &mut r, t0 + Duration::seconds(8));
        assert_eq!(store.balances["instagram.com"].consumed_ms, 5_000);

        // Midnight crossing: only seconds AFTER 00:00:00 are charged to the new day!
        let t_before = Local.with_ymd_and_hms(2026, 11, 10, 23, 59, 57).unwrap();
        let t_after = Local.with_ymd_and_hms(2026, 11, 11, 0, 0, 2).unwrap();
        store.record_sample(&["instagram.com".into()], true, 20_000, &mut r, t_before);
        store.record_sample(&["instagram.com".into()], true, 25_000, &mut r, t_after);
        assert_eq!(store.balances["instagram.com"].day_key, "2026-11-11");
        assert_eq!(store.balances["instagram.com"].consumed_ms, 2_000);
    }

    #[test]
    fn app_usage_matches_a_limit_saved_with_a_lowercased_bundle_id() {
        let mut rules = ig_rules(1);
        rules.daily_limits[0].target = "app:com.apple.safari".into();
        let mut store = DailyBalanceStore::default();
        let now = Local.with_ymd_and_hms(2026, 11, 10, 14, 0, 0).unwrap();
        let targets = ["app:com.apple.Safari".into()];
        for sample in 0..=6 {
            store.record_sample(
                &targets,
                true,
                sample * 10_000,
                &mut rules,
                now + Duration::seconds(sample as i64 * 10),
            );
        }
        let exhausted = store.exhausted_targets(&rules, now);
        let remaining = store.remaining_secs_map(&rules, now);
        let timeline = crate::timeline::resolve(&rules, now, &exhausted, &remaining);
        assert_eq!(timeline.blocked_apps, ["app:com.apple.safari"]);
    }

    #[test]
    fn retains_balance_across_relaunch_same_day_reconfig_and_clock_rollback() {
        let mut r = ig_rules(1);
        let mut store = DailyBalanceStore::default();
        let t = Local.with_ymd_and_hms(2026, 11, 10, 14, 0, 0).unwrap();

        // Exhaust 1-minute limit in chunks (and verify active break is cleared).
        r.site_breaks.insert("instagram.com".into(), t.timestamp() + 300);
        store.record_sample(&["instagram.com".into()], true, 1_000, &mut r, t);
        let mut mono = 1_000u64;
        for i in 1..=6 {
            mono += 10_000;
            store.record_sample(
                &["instagram.com".into()],
                true,
                mono,
                &mut r,
                t + Duration::seconds(i * 10),
            );
        }
        assert!(store.exhausted_targets(&r, t).contains("instagram.com"));
        assert!(!r.site_breaks.contains_key("instagram.com"), "exhaustion ends active break");

        // Persist and reload (relaunch / helper restart).
        let tmp = std::env::temp_dir().join(format!("nomore-dl-{}.json", fastrand::u64(..)));
        store.save(&tmp).unwrap();
        let mut reloaded = DailyBalanceStore::load(&tmp);
        let _ = fs::remove_file(&tmp);
        assert!(reloaded.exhausted_targets(&r, t).contains("instagram.com"));

        // Same-day disable / re-enable or raise does NOT replenish consumed balance.
        r.daily_limits[0].enabled = false;
        reloaded.rollover(&mut r, t + Duration::minutes(5));
        assert!(reloaded.exhausted_targets(&r, t).is_empty());
        assert!(reloaded.remaining_secs_map(&r, t).is_empty());
        r.daily_limits[0].enabled = true;
        assert!(reloaded.exhausted_targets(&r, t + Duration::minutes(6)).contains("instagram.com"));

        // Raising limit to 20 min leaves 60s consumed (19 min remaining).
        r.daily_limits[0].limit_minutes = 20;
        let rem = reloaded.remaining_secs_map(&r, t + Duration::minutes(6));
        assert_eq!(rem["instagram.com"], 19 * 60);

        // Clock rollback does NOT trigger duplicate reset!
        let earlier = Local.with_ymd_and_hms(2026, 11, 9, 12, 0, 0).unwrap();
        reloaded.rollover(&mut r, earlier);
        assert_eq!(reloaded.balances["instagram.com"].consumed_ms, 60_000);

        // Ensure no URLs/paths/titles exist in serialized JSON.
        let json = serde_json::to_string(&reloaded).unwrap();
        assert!(!json.contains("http"));
        assert!(!json.contains("title"));
    }

    #[test]
    fn scheduled_tomorrow_increase_applies_on_next_local_day() {
        let mut r = ig_rules(20);
        r.daily_limits[0].pending_increase_minutes = Some(45);
        r.daily_limits[0].pending_increase_day = Some("2026-11-11".into());
        let mut store = DailyBalanceStore::default();
        let today = Local.with_ymd_and_hms(2026, 11, 10, 23, 0, 0).unwrap();
        assert!(!store.rollover(&mut r, today));
        assert_eq!(r.daily_limits[0].limit_minutes, 20);
        let tomorrow = Local.with_ymd_and_hms(2026, 11, 11, 0, 0, 1).unwrap();
        assert!(store.rollover(&mut r, tomorrow));
        assert_eq!(r.daily_limits[0].limit_minutes, 45);
        assert!(r.daily_limits[0].pending_increase_minutes.is_none());
    }
}
