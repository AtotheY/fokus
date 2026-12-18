//! Monotonic foreground liveness tracking shared between the helper and tests.
//!
//! Intervals are always measured by the helper's monotonic clock (represented
//! here as monotonic milliseconds so tests can drive time deterministically).
//! Client timestamps and React booleans are never trusted, gaps are never
//! credited, and stale or replayed sequence numbers are rejected.

use serde::{Deserialize, Serialize};

/// Maximum allowed interval between consecutive native liveness signals before
/// foreground eligibility expires.
pub const DEFAULT_LIVENESS_TTL_MS: u64 = 1_500;

/// Native heartbeat cadence while a challenge is active.
pub const HEARTBEAT_INTERVAL_MS: u64 = 350;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IneligibilityReason {
    NotFrontmost,
    AppSwitched,
    WindowNotKey,
    WindowHiddenOrMinimized,
    WrongSpace,
    SpaceChanged,
    Obscured,
    ScreenLocked,
    DisplayAsleep,
    MissingLiveness,
    MonitorUnavailable,
}

impl IneligibilityReason {
    pub const fn explanation(self) -> &'static str {
        match self {
            Self::NotFrontmost | Self::AppSwitched => {
                "You switched to another app. Return to Nomore to restart the wait."
            }
            Self::WindowNotKey => {
                "The challenge window lost focus. Click back into Nomore to restart the wait."
            }
            Self::WindowHiddenOrMinimized => {
                "The challenge window was hidden or minimized. Return to it to restart the wait."
            }
            Self::WrongSpace | Self::SpaceChanged => {
                "You switched Spaces. Return to this Space to restart the wait."
            }
            Self::Obscured => {
                "Another window covered the challenge. Keep Nomore uncovered to restart the wait."
            }
            Self::ScreenLocked => {
                "The screen was locked. Return to Nomore to restart the wait."
            }
            Self::DisplayAsleep => {
                "The display went to sleep. Return to Nomore to restart the wait."
            }
            Self::MissingLiveness => {
                "Foreground verification was interrupted. Stay on this window to restart the wait."
            }
            Self::MonitorUnavailable => {
                "Could not verify foreground visibility. Keep Nomore frontmost to continue."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundSignal {
    pub challenge_id: String,
    pub seq: u64,
    pub eligible: bool,
    #[serde(default)]
    pub reason: Option<IneligibilityReason>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundSnapshot {
    pub eligible: bool,
    pub credited_ms: u64,
    pub continuous_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<IneligibilityReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    pub invalidations: u64,
}

#[derive(Clone, Debug)]
pub struct ForegroundTracker {
    challenge_id: String,
    last_seq: u64,
    last_signal_ms: Option<u64>,
    eligible: bool,
    credited_ms: u64,
    continuous_ms: u64,
    last_reason: Option<IneligibilityReason>,
    invalidations: u64,
    max_gap_ms: u64,
}

impl ForegroundTracker {
    pub fn new(challenge_id: impl Into<String>) -> Self {
        Self::with_ttl(challenge_id, DEFAULT_LIVENESS_TTL_MS)
    }

    pub fn with_ttl(challenge_id: impl Into<String>, max_gap_ms: u64) -> Self {
        Self {
            challenge_id: challenge_id.into(),
            last_seq: 0,
            last_signal_ms: None,
            eligible: false,
            credited_ms: 0,
            continuous_ms: 0,
            last_reason: None,
            invalidations: 0,
            max_gap_ms: max_gap_ms.max(1),
        }
    }

    pub fn challenge_id(&self) -> &str {
        &self.challenge_id
    }

    pub fn reset_step_credit(&mut self) {
        self.credited_ms = 0;
        self.continuous_ms = 0;
    }

    pub fn reset_continuous(&mut self) {
        self.continuous_ms = 0;
    }

    /// Expires eligibility if no fresh signal arrived within `max_gap_ms`.
    /// Returns true if an active eligible state was invalidated.
    pub fn evaluate(&mut self, now_ms: u64) -> bool {
        if self.eligible {
            if let Some(prev) = self.last_signal_ms {
                if now_ms.saturating_sub(prev) > self.max_gap_ms {
                    self.eligible = false;
                    self.continuous_ms = 0;
                    self.last_reason = Some(IneligibilityReason::MissingLiveness);
                    self.invalidations += 1;
                    return true;
                }
            }
        }
        false
    }

    /// Applies a native foreground state/liveness signal measured on the helper's
    /// monotonic clock. Returns `(delta_credited_ms, was_invalidated)`.
    pub fn record(
        &mut self,
        signal: &ForegroundSignal,
        now_ms: u64,
    ) -> Result<(u64, bool), String> {
        if signal.challenge_id != self.challenge_id {
            return Err("Stale foreground signal for a different challenge.".into());
        }
        if signal.seq == 0 || signal.seq <= self.last_seq {
            return Err("Replayed or out-of-order foreground signal.".into());
        }

        let prev_eligible = self.eligible;
        let prev_ms = self.last_signal_ms;
        self.last_seq = signal.seq;
        self.last_signal_ms = Some(now_ms);

        let gap_expired = prev_eligible
            && prev_ms.is_some_and(|prev| now_ms.saturating_sub(prev) > self.max_gap_ms);

        if gap_expired {
            self.continuous_ms = 0;
            self.invalidations += 1;
            if signal.eligible {
                // Start a fresh eligible stretch from `now_ms`; never credit the gap.
                self.eligible = true;
                self.last_reason = Some(IneligibilityReason::MissingLiveness);
                return Ok((0, true));
            } else {
                self.eligible = false;
                self.last_reason = Some(signal.reason.unwrap_or(IneligibilityReason::MissingLiveness));
                return Ok((0, true));
            }
        }

        if signal.eligible {
            let delta = if prev_eligible {
                prev_ms.map_or(0, |prev| now_ms.saturating_sub(prev))
            } else {
                0
            };
            self.eligible = true;
            self.credited_ms = self.credited_ms.saturating_add(delta);
            self.continuous_ms = self.continuous_ms.saturating_add(delta);
            if delta > 0 {
                self.last_reason = None;
            }
            Ok((delta, false))
        } else {
            let invalidated = prev_eligible || self.continuous_ms > 0;
            self.eligible = false;
            self.continuous_ms = 0;
            self.last_reason = Some(signal.reason.unwrap_or(IneligibilityReason::WindowNotKey));
            if invalidated {
                self.invalidations += 1;
            }
            Ok((0, invalidated))
        }
    }

    pub fn is_eligible(&mut self, now_ms: u64) -> bool {
        self.evaluate(now_ms);
        self.eligible
    }

    pub fn credited_ms(&mut self, now_ms: u64) -> u64 {
        self.evaluate(now_ms);
        self.credited_ms
    }

    pub fn continuous_ms(&mut self, now_ms: u64) -> u64 {
        self.evaluate(now_ms);
        self.continuous_ms
    }

    pub fn snapshot(&mut self, now_ms: u64) -> ForegroundSnapshot {
        self.evaluate(now_ms);
        ForegroundSnapshot {
            eligible: self.eligible,
            credited_ms: self.credited_ms,
            continuous_ms: self.continuous_ms,
            reason: self.last_reason,
            explanation: self.last_reason.map(|r| r.explanation().to_owned()),
            invalidations: self.invalidations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(id: &str, seq: u64, eligible: bool, reason: Option<IneligibilityReason>) -> ForegroundSignal {
        ForegroundSignal {
            challenge_id: id.into(),
            seq,
            eligible,
            reason,
        }
    }

    #[test]
    fn credits_only_contiguous_eligible_foreground_intervals() {
        let mut t = ForegroundTracker::with_ttl("req-1", 1_500);
        // First eligible signal starts the clock without crediting prior time.
        assert_eq!(t.record(&sig("req-1", 1, true, None), 1_000).unwrap(), (0, false));
        assert_eq!(t.record(&sig("req-1", 2, true, None), 1_400).unwrap(), (400, false));
        assert_eq!(t.record(&sig("req-1", 3, true, None), 1_800).unwrap(), (400, false));
        assert_eq!(t.credited_ms(2_000), 800);
        assert_eq!(t.continuous_ms(2_000), 800);

        // Switching away credits zero for the transition and resets continuous wait.
        assert_eq!(
            t.record(&sig("req-1", 4, false, Some(IneligibilityReason::AppSwitched)), 2_100).unwrap(),
            (0, true)
        );
        assert_eq!(t.credited_ms(2_100), 800);
        assert_eq!(t.continuous_ms(2_100), 0);
        assert!(!t.is_eligible(2_100));

        // Staying in background for 30 seconds credits zero.
        assert_eq!(
            t.record(&sig("req-1", 5, false, Some(IneligibilityReason::AppSwitched)), 32_100).unwrap(),
            (0, false)
        );
        assert_eq!(t.credited_ms(32_100), 800);
        assert_eq!(t.continuous_ms(32_100), 0);

        // Returning starts a fresh stretch without crediting away time.
        assert_eq!(t.record(&sig("req-1", 6, true, None), 32_500).unwrap(), (0, false));
        assert_eq!(t.credited_ms(32_500), 800);
        assert_eq!(t.continuous_ms(32_500), 0);
        assert_eq!(t.record(&sig("req-1", 7, true, None), 33_000).unwrap(), (500, false));
        assert_eq!(t.credited_ms(33_000), 1_300);
        assert_eq!(t.continuous_ms(33_000), 500);
    }

    #[test]
    fn gaps_and_missing_liveness_invalidate_without_credit() {
        let mut t = ForegroundTracker::with_ttl("req-2", 1_500);
        t.record(&sig("req-2", 1, true, None), 1_000).unwrap();
        t.record(&sig("req-2", 2, true, None), 2_000).unwrap();
        assert_eq!(t.continuous_ms(2_500), 1_000);

        // After TTL expires, evaluate invalidates immediately.
        assert!(!t.is_eligible(3_501));
        let snap = t.snapshot(3_501);
        assert_eq!(snap.continuous_ms, 0);
        assert_eq!(snap.reason, Some(IneligibilityReason::MissingLiveness));
        assert_eq!(snap.invalidations, 1);

        // Even if a fresh eligible signal arrives after a long gap (e.g. sleep/hang),
        // the gap itself is never credited.
        let mut t2 = ForegroundTracker::with_ttl("req-3", 1_500);
        t2.record(&sig("req-3", 1, true, None), 1_000).unwrap();
        t2.record(&sig("req-3", 2, true, None), 1_500).unwrap();
        assert_eq!(t2.record(&sig("req-3", 3, true, None), 20_000).unwrap(), (0, true));
        assert_eq!(t2.credited_ms(20_000), 500);
        assert_eq!(t2.continuous_ms(20_000), 0);
    }

    #[test]
    fn rejects_stale_challenge_ids_and_replayed_sequences() {
        let mut t = ForegroundTracker::with_ttl("req-1", 1_500);
        assert!(t.record(&sig("other", 1, true, None), 1_000).is_err());
        assert!(t.record(&sig("req-1", 0, true, None), 1_000).is_err());
        t.record(&sig("req-1", 5, true, None), 1_000).unwrap();
        assert!(t.record(&sig("req-1", 5, true, None), 1_200).is_err());
        assert!(t.record(&sig("req-1", 4, true, None), 1_200).is_err());
        assert_eq!(t.record(&sig("req-1", 6, true, None), 1_300).unwrap(), (300, false));
    }

    #[test]
    fn monitor_failure_and_obscured_invalidate_wait() {
        let mut t = ForegroundTracker::with_ttl("req-4", 1_500);
        t.record(&sig("req-4", 1, true, None), 100).unwrap();
        t.record(&sig("req-4", 2, true, None), 600).unwrap();
        assert_eq!(t.continuous_ms(600), 500);
        let (_, invalidated) = t
            .record(&sig("req-4", 3, false, Some(IneligibilityReason::Obscured)), 900)
            .unwrap();
        assert!(invalidated);
        assert_eq!(t.continuous_ms(900), 0);
        assert_eq!(
            t.snapshot(900).reason,
            Some(IneligibilityReason::Obscured)
        );
    }
}
