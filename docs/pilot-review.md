# Nomore 8–10 Person Pilot Review Guide

## Voluntary sharing

Use this guide after task 09A ships. Tell volunteers before asking for a report:

> You can use Nomore without tracking anything. Choose what to keep on your Mac in Settings → Privacy. If you want to help improve the app, prepare a report, select only the numbers you want us to see and review the preview. Saving creates a local file. You decide whether to send it. A short comment or no feedback is also fine.

Before collecting files, tell volunteers who will review them, where they will be kept, when they will be deleted and how to request earlier deletion. Use reports only for agreed product improvements. Avoid publishing individual reports or small breakdowns that could identify someone.

## Scope & Guardrails

- **One shared experience:** Give all 8–10 volunteers the same starting flow for one week (suggested 1 medium 4×4 Sudoku + mandatory 10–15 s uninterrupted foreground wait + 2/5/10-minute short breaks with 5 minutes selected). No A/B assignment, remote telemetry, or experiment controls.
- **Privacy boundary:** Volunteers keep full control over local statistics under *Settings → Privacy* (Show attempt warnings, Collect statistics, Export CSV/JSON, Delete all statistics). Exports exclude site names, URLs, app names, puzzle answers, and browsing history.
- **Interpretation discipline:** Use the pilot to identify concrete friction problems, enforcement defects, or overly hard puzzle tiers. Never claim causal effects or actual time saved, and treat missing feedback as **unknown** rather than positive or negative.

## Volunteer Check-Ins

Ask for voluntary exports (CSV or JSON) and brief notes at two points:

1. **After the first session** (1–2 minutes):
   - Did setup, hosts blocking, and Accessibility overlays work cleanly?
   - Was the first unlock timing too fast, reasonable, or frustratingly slow?
2. **At the end of week 1** (3–5 minutes):
   - Did you keep protection enabled through the week?
   - When you hit a blocked site or app, did you usually return to work?
   - Did you find yourself enjoying the puzzles too much (seeking them out)?
   - Did any part of the flow push you to disable limits or uninstall Nomore?
3. **Drop-off follow-up (with consent):** If a volunteer stops using Nomore early and consents to a short follow-up, ask what made them stop. Record non-responses as unknown.

## How to Review Voluntary Exports

Each report contains only the metrics the volunteer selected. Treat omitted metrics as unknown, never zero. Report the number of contributors per metric. Use totals for totals-only reports. Compare days only when relative days were shared and the periods are comparable. Skip ratios unless both components cover the same observed period.

1. **When available, compare days 1–2 with days 5–7 using shared metrics**
   - `accepted_requests` (unlock attempts)
   - `grants` and `access_granted_seconds / 60` (labeled **access granted minutes**, never screen time)
   - `quick_returns` (requests accepted within 5 minutes of a previous grant ending)
   - `explicit_cancellations`, `failures`, `expirations`, and `interrupted_unknown`
   - `early_session_ends` and `disabled_limits`
   - `feedback_reasons` (`too_easy_to_continue`, `puzzle_too_hard`, `waited_too_long`, `needed_blocked_tool`, `break_ran_too_long`, `blocker_malfunctioned`)
2. **Locate difficult puzzle tiers using aggregate `puzzle_buckets`:**
   - Inspect per-tier buckets (`math:L1`–`math:L10`, `sudoku4/6/9` × tiers `6`/`8`/`10`) for high `timeouts`, high `wrong_answers`, or high average solve seconds (`total_solve_seconds / solved`).
3. **Triage order after the pilot:**
   1. Broken enforcement, stuck floating windows, or accidental lockouts.
   2. Deadlines or difficulty tiers showing repeated timeouts or `puzzle_too_hard` feedback.
   3. Legitimate work-tool friction (e.g., recurring `needed_blocked_tool` feedback indicating a need for finer-grained feed/Shorts/Reels controls rather than domain-wide blocks).
