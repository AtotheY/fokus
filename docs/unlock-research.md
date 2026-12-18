# Nomore builder brief for the 8–10 person pilot

**Keep math and Sudoku. Make every unlock require a timed puzzle sequence and one uninterrupted foreground wait.** Give people an easy way back to work at every step. Show how often they have asked for access. Use one experience for the whole pilot, with no A/B assignment, analytics uploads or experiment controls.

This document is the implementation specification. Checkboxes track work still to do. Timing values, file formats and defaults are starting proposals for the pilot. Keep them in one versioned policy so they can be adjusted later.

**Pilot release pending.** Complete [the corrective builder prompt](builder-prompt.md), including task 09A below, then repeat task 10. Task 09A supersedes earlier collection defaults and export field requirements.

## How to work in small contexts

1. Start a fresh builder turn for each numbered task. Read this introduction, the shared rules below, the selected task and the handoff at the end. Use the headings to extract those sections. Read only the files and policy sections the task references.
2. Take the first unchecked task whose dependencies are complete. Keep the existing app usable between tasks. Keep the new flow behind a development build switch until task 10. Never expose a partially enforced flow to testers.
3. Implement that task, run the listed checks and relevant regression tests, then review the diff. Use temporary rules, hosts files and the sandbox helper for automated checks. Never change a tester’s real blocking rules for a test.
4. Check the box only after verification. Update the handoff with changed interfaces, tests, unresolved issues and the next task. Keep it under ten lines. If blocked, record the exact failing check and leave the box open. Continue in a fresh context until the release checklist passes.

## Shared rules for every task

- **One route to access.** Website overlay, blocked Mac app, group shortcut, menu bar and whole-session break requests all use the same Rust helper gate. Bind each request to its session, target, requested duration and single-use ID. No UI timer, saved answer or restart can grant access. Preserve strict mode, protected edits, existing saved sequences and session-end caps.
- **One attempt** begins when the helper accepts a valid timed-access request after duration selection. Count it before the first puzzle. Retries after cancellation or expiry count again. Wrong answers, next steps, focus interruptions, duplicate delivery, opening the overlay and rejected requests do not. Use an idempotency key for repeated submissions.
- **One session** means one manual focus run, one scheduled work interval or an entire Pomodoro run including its rests. Keep the same ID through exceptions, app relaunch and helper restart. A pending unlock itself must expire on restart. During overlap, attribute each request once to the active manual or Pomodoro run, otherwise to the schedule. Today follows the Mac’s local calendar date at request time. Overnight focus keeps its session count across midnight.
- **One safe exit.** Back to work, Escape and closing the challenge cancel immediately, keep blocking active and restore normal window behavior. Never trap input, steal focus repeatedly or disable other applications. Keep calculator access unrestricted.
- **One privacy boundary.** Statistics are optional, local and user-controlled. Deleting or disabling them cannot grant access, alter limits or reset a live puzzle. No gaze tracking, camera, screenshots, keystroke logging, puzzle answers or browsing history in statistics.

## Timing policy for tasks 1–4

Use two separate limits per step. The **minimum** is the earliest time a correct solution can advance. The **deadline** is the maximum time available to solve. A minimum alone lets someone enjoy a puzzle indefinitely. A deadline alone lets a fast solver skip friction. Give each step its own clock.

| Puzzle | Level or blank cells | Minimum | Deadline |
| --- | --- | ---: | ---: |
| Math | Levels 1–10 in order | 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 s | 12, 15, 18, 22, 26, 30, 35, 40, 45, 50 s |
| 4×4 Sudoku | 6 / 8 / 10 | 8 / 12 / 16 s | 30 / 45 / 60 s |
| 6×6 Sudoku | 16 / 20 / 24 | 20 / 30 / 45 s | 90 / 150 / 240 s |
| 9×9 Sudoku | 38 / 46 / 54 | 45 / 75 / 120 s | 300 / 480 / 720 s |

- Use the actual math level shown and the existing Sudoku tier mapping in `desktop/src/sudoku.rs`. Show the time range before the user selects a sequence. Keep larger boards optional. For new users suggest one medium 4×4 board. Never overwrite an existing sequence.
- Start timing only when the step is visible and ready. Count only eligible foreground time toward the minimum. The deadline continues after switching away. If an answer arrives early, validate it immediately, lock correct input and show the remaining minimum. Advance only after the minimum. Never reveal solutions.
- On a wrong answer or deadline, replace only the current step, retain completed steps and apply the existing 15-second retry penalty once. Preserve that penalty across reopening. No easier puzzle through intentional mistakes. Keep the current step’s math level unchanged on a retry. After two failed submissions or timeouts on one step, end the request. Offer Back to work immediately. Never issue puzzles in an unattended loop.
- **Mandatory wait after the last puzzle.** Sum the minimums of successfully completed steps. Under 15 seconds requires a 15-second wait, 15–44 seconds requires 12 seconds, and 45 seconds or more requires 10 seconds. A slow solve, penalty or wrong answer never buys a shorter wait. No sequence skips this wait. Remove the old optional five-second pause from all routes.
- **Example.** A medium 4×4 takes at least 12 seconds plus 15 seconds of uninterrupted waiting. Adding level 5 math takes the minimum to 19 seconds plus 12 seconds of waiting. A hard 9×9 still requires 10 seconds of waiting.
- After the wait require a fresh **Start break** action within 60 seconds while still eligible. Losing focus during confirmation invalidates readiness and restarts the full wait. Keep the original confirmation expiry so repeated interruptions cannot extend it. No automatic unlock, held-key confirmation or stored readiness. Expire at the session boundary. Replace the old fixed challenge lifetime with a bound that accommodates the configured sequence, retry allowances, final wait and confirmation. Never extend the focus session.

## Implementation tasks

### 01 — Puzzle policy and difficulty

- [x] Dependencies — none. Files — `desktop/src/lib.rs`, `desktop/src/sudoku.rs`, `desktop/src/gate.rs`, `ui/lock-settings.jsx`.
- Add a pure timing policy with table-driven tests. Expose one helper-provided settings preview for minimums, deadlines and final wait. Version the protocol and preserve older rules. Require a helper update before using new controls.
- Preserve unique Sudoku solutions. Check actual blanks and logical complexity against the selected tier. Bound generation attempts and handle failure without silently serving an easier board. Keep math expressions progressively harder. Show estimated minimum total time and a warning for long sequences.
- **Done when** every math level, all nine Sudoku combinations, mixed sequences, thresholds 14/15/44/45, legacy settings and invalid tiers are covered. Include fast and slow human solves in task 10 before tuning.

### 02 — Foreground eligibility on macOS

- [x] Dependencies — 01. Files — `desktop/src/main.rs`, `desktop/src/website_overlay.rs`, `desktop/src/browser.rs`, new native focus monitor if useful.
- During the mandatory wait and confirmation, temporarily float the challenge above ordinary app windows on the current Space. Restore its original window level and behavior on every exit. Never cover system security prompts or follow the user across Spaces.
- Treat the wait as eligible only when Nomore is frontmost, the challenge is the key visible window on the active Space, unobscured, not minimized or hidden, with the screen awake and unlocked. Invalidate on app switch, focus loss, another covering window, Space change, lock, sleep, missing signals or monitor failure. Reset the wait to its full duration and explain why. Let the user switch away freely. Resume only on deliberate return.
- Send native state changes and short-lived liveness signals tied to the pending request to the helper. Measure intervals there using a monotonic clock. Reject stale or replayed signals. Do not trust a React boolean or credit gaps. Foreground state is a proxy for attention. It cannot prove where someone is looking.
- **Done when** a sandbox trace shows no credited background time. Manually check Command-Tab, another display, full screen, Mission Control, screen lock, sleep, app quit, accessibility tools and cancellation. Record any OS limitations.

### 03 — Helper gate and request lifecycle

- [x] Dependencies — 01–02. Files — `desktop/src/gate.rs`, `desktop/src/bin/fokus-helper.rs`, `desktop/src/lib.rs`, `tests/helper.py`.
- Implement the timing policy with explicit states for puzzle, early correct answer, penalty, mandatory wait, confirmation and terminal outcome. Keep pending challenges in memory. Invalidate on restart or scope change. Revalidate session, block status, target and expiry before applying access. Emit one accepted event and at most one terminal event per request for task 05.
- **Done when** deterministic clock tests cover early answers, wrong answers, deadlines, cancellation, stale IDs, lost liveness, system clock changes, retries, session end, duplicate confirmation, helper restart and every access route. Verify no ordinary break action bypasses the gate.

### 04 — Challenge UI and blocked screen

- [x] Dependencies — 03. Files — `ui/unlock.jsx`, `ui/main.jsx`, `ui/groups.jsx`, `ui/website.jsx`, `ui/website-overlay.jsx`, `ui/lock-settings.jsx` and adjacent styles.
- Keep the blocked site covered. Show target, focus end, requested duration, step number, time remaining and the reason a button is disabled. Put **Close tab** or **Back to work** first. Make **Request access** secondary. Replace the optional pause setting with a read-only timing explanation. Show the helper’s state on return from background.
- Keep puzzle interaction keyboard accessible. Use plain countdowns without celebratory effects, points, streaks or rewards. Separate recreational Activities from unlock progress. Avoid announcing every tick to screen readers.
- **Done when** each entry point reaches the same flow, Escape and close work in every state, and focus loss after solving cannot leave a ready-to-use grant.

### 05 — Session and daily attempt counters

- [x] Dependencies — 03–04. Files — helper request handler, new local statistics module, `ui/unlock.jsx`, `ui/main.jsx`, `ui/website-overlay.jsx`.
- Implement the shared counting rules. Show a prominent warning on the block screen and throughout unlocking, including the current accepted request. Example copy is **“You’ve tried to unlock 4 times this session and 9 times today.”** Use bold counts, a restrained warning color, an icon and accessible text. Make repeated attempts uncomfortable to overlook without insults or guilt. Handle zero and singular naturally.
- Keep 28 local calendar days of daily totals by default plus live session counts. From the start, include aggregate puzzle counts, total solve seconds and timeouts by size and level so the pilot can inform the timing policy. Track accepted requests, explicit cancellations, failures, expirations, grants, granted seconds, requests within five minutes of a previous grant ending, early session ends and disabled limits. Keep interrupted or unknown outcomes separate. Record actual granted duration after session clipping. Label it **access granted**, never screen time.
- **Done when** midnight, daylight-saving changes, overlapping schedules, Pomodoro rests, multiple windows, duplicate events, disabled collection, restart and deletion all have deterministic tests. A statistics write failure must never weaken blocking.

### 06 — Statistics controls, removal and export

- [x] Dependencies — 05. Files — local statistics module, `desktop/src/main.rs`, `ui/settings.jsx`, new statistics view.
- Offer **Show attempt warnings**, **Collect statistics**, **Export statistics** and **Delete all statistics**. Explain collection during onboarding. Hiding warnings leaves collection unchanged. Turning collection off stops new storage and hides counters. Existing data remains available for export or deletion. Show a simple weekly summary with dates and counts.
- Let users save a CSV or versioned JSON through a native save dialog. Include local dates, time zone, metric definitions or units, counts and granted seconds. Exclude target names, URLs, identifying data and raw activity. Handle cancellation, empty data, write errors and overwrites. No automatic sharing.
- Confirm deletion once, then clear stored summaries, active counters, derived caches and outstanding statistics references. Prevent a pre-deletion request from repopulating history. Keep active protection and request validity intact. Explain that previously exported files remain under the user’s control.
- **Done when** CSV and JSON totals match the UI, data stays deleted after restart, opting out survives upgrades and no statistic is required to unlock. Test deletion during a request and export while collection is off.

### 07 — Short breaks and automatic return

- [x] Dependencies — 04–05. Files — `ui/groups.jsx`, `ui/main.jsx`, `desktop/src/menubar.rs`, `desktop/src/lib.rs`, browser and app protection code.
- Offer 2, 5 and 10 minutes with 5 selected. Scope access to one target by default. Keep whole-session breaks in the main window with the same gate. Show the projected return time and update it at grant. Start the break clock only after confirmation.
- Show a menu-bar countdown, **Block now** and a quiet 30-second warning. Re-cover the tab or hide the app at expiry, preserving drafts. No inline extension or auto-renewal. A fresh request requires the full flow. On a quick return, show when the previous break ended if statistics are enabled.
- **Done when** unrelated targets stay blocked, early return works, drafts survive expiry, no scope expands silently and adjacent scheduled sessions remain protected.

### 08 — First run, working hours and planned rests

- [x] Dependencies — 06–07. Files — `ui/main.jsx`, `ui/settings.jsx`, `desktop/src/lib.rs`, `desktop/src/groups.rs`, `ui/website.jsx`.
- Let a new user choose two or three distractions, preview the flow and start a 25-minute manual session. Require explicit selection of recurring hours and Strict mode. Explain system-wide website blocking, permissions, diagnostics, recovery and removal. Preserve existing installs.
- Keep distractions blocked during Pomodoro rests by default for new installs. Offer a pre-session choice and separate planned social windows. Scope planned windows to selected groups. Apply the existing protections to edits during focus. Never let a planned window silently weaken Strict mode.
- **Done when** fresh and upgraded profiles behave as intended, preview creates no statistics or grants, missing permissions show a repair route, and schedule overlap, overnight windows and Pomodoro transitions are tested.

### 09 — Optional feedback and pilot review

- [x] Dependencies — 06–08. Files — session summary and settings UI, pilot notes.
- After a session or disabling a limit, offer one skippable question, **“What got in the way?”** Options include too easy to continue, puzzle too hard, waited too long, needed the blocked tool, break ran too long and blocker malfunctioned. Never delay a setting change. Keep answers local with the same collection, deletion and export controls.
- Give all 8–10 volunteers the same starting flow for one week. Ask for voluntary exports and brief feedback after the first session and at week’s end. Ask whether they kept protection enabled, returned to work, enjoyed solving too much or felt pushed to disable it. Follow up with people who stopped if they consent. Missing feedback is unknown.
- **Done when** the reviewer can compare each volunteer’s early and later days using attempts, grants, quick returns, granted minutes and limit removals alongside feedback. Use the aggregate puzzle buckets from task 05 to locate difficult tiers. Include feedback and puzzle buckets in task 06 privacy tests. Use the pilot to identify friction problems, without claiming causal effects or actual time saved.

### 09A — Choose what stays on the Mac and what leaves it

- [x] **09A.1 — Collection.** In onboarding and Settings → Privacy, offer **Keep no statistics** and **Choose what to track**. Start new users with collection off. Preserve existing opt-outs and historical data on upgrade. Ask existing collectors to choose before recording new data. Keep a master pause switch. Explain each choice with an example and its effect on the UI.
- Give every metric an independent switch, grouped for readability. Include attempts, grants, granted seconds, cancellations, failures, expirations, interruptions, quick returns, early session ends, disabled limits, puzzle outcomes, puzzle solve times, puzzle difficulty breakdowns and feedback reasons. Make timing and difficulty optional even when outcomes are enabled. Explain dependencies before selection. Never silently enable another metric.
- [x] **09A.2 — Storage and deletion.** Enforce the selection in `desktop/src/stats.rs` and the helper before recording. Keep operational state needed for blocking separate. Avoid storing skipped values, identifiers or supporting timestamps for inactive metrics. Turning off attempts hides warnings. Turning off quick returns removes the reminder. Turning off feedback suppresses prompts. Disabled metrics are unavailable, never reported as zero.
- Stop recording immediately on opt-out, including for in-flight requests. Keep previously saved history unless the user chooses **Delete selected history** or **Delete all statistics**. Confirm scope, clear caches and prevent older events from restoring deleted data. Persist changes atomically and surface failures. Apply the 28-day limit at startup, during maintenance and before export. Never change active blocking.
- [x] **09A.3 — Sharing.** In `ui/statistics.jsx`, offer a separate **Prepare a report for the developer** flow alongside personal CSV/JSON export. Explain the purpose, who will receive it if shared, and that saving a file sends nothing. Let the user choose a local date range and a subset of saved metrics for each export. Start developer reports with nothing selected. Previously disabled history requires explicit selection. Never change collection settings from export.
- Default developer reports to totals for the chosen period. Offer optional relative days (Day 1, Day 2) with explicit consent. Exclude calendar dates, time zone, precise timestamps, target names, identifiers, file paths, free text and device details from developer reports, including filenames and metadata. Personal exports may include dates and time zone by explicit choice. Never promise anonymity in a small group.
- Build the report from an allowlist in Rust. Preview the exact fields and values, including nested buckets and metadata, before saving. Save the same reviewed snapshot via the native dialog. Invalidate the preview after selection changes, deletion or privacy changes. Omit unselected keys, columns, empty placeholders, derived values and rows that reveal excluded activity. Disable saving an empty report. Cancel writes nothing. Sharing is always manual.
- [x] **09A.4 — Verify.** Test each metric alone, all off, selected combinations, migration, mid-request changes, restart, failed writes, deletion and retention. Inspect actual stored data and parse both file formats. Check preview parity, cancellation, stale previews and absence of excluded data. Example acceptance case — a volunteer tracks attempts and puzzle time locally, exports only puzzle time for the last week, and keeps attempts private. A second volunteer declines all tracking and can still use every blocker feature.

### 10 — Release verification

- [ ] Dependencies — 01–09A. Files — `tests/helper.py`, `tests/access.cjs`, Rust tests, `README.md`, release notes.
- Remove the development switch. Update documentation and screenshots to match the shipped flow. Run `npm run build:ui`, `npm test`, `npm run build` and `npm run test:packaged` in order. Use simulated clocks for timing boundaries and a real foreground wait on a Mac for final verification.
- Check every access route, all Sudoku sizes, adaptive math, mixed sequences, keyboard navigation, VoiceOver, strict and standard modes, app recovery, timer resets, privacy controls, exports, deletion and an upgrade from the current release.
- **Release only when** there is no background wait credit, bypass, stuck floating window, accidental global access, lost draft or restored deleted history. Document any unverified behavior and hold release for unresolved blockers.

## After the pilot

Prioritize broken enforcement and accidental lockouts first. Tune deadlines for the specific sizes or levels that frustrate users. If people keep unlocking for legitimate work, investigate browser-specific controls for feeds, Shorts, Reels and recommendations while preserving messages and direct links. Domain blocking alone cannot separate those views.

## Builder handoff

- Status — Task 09A complete and Task 10 automated/packaged pipeline verified; updated `README.md`, `docs/release-notes-0.5.0-pilot.md`, `docs/lock-settings.png`, and `docs/mini.png` to match the shipped flow.
- Verified — `npm run build:ui`, `npm test` (46 lib tests, 6 main tests, 8 JS tests), `npm run build`, `npm run test:packaged`, `codesign --verify --strict --deep` on `.app`/`.zip`/`.pkg`, and native Aqua launch of `dist/Nomore.app` (`CGWindowListCopyWindowInfo` `WINDOWS=1`).
- Remaining manual desktop checks before pilot — multi-display focus, full-screen Spaces, Mission Control, physical screen lock/sleep, live VoiceOver navigation, interactive `osascript` save dialog, and Login Items recovery after `kill -9` on `/Applications/Nomore.app`.
- Next — complete the remaining interactive macOS desktop spot-checks on a physical Mac before checking Task 10 and distributing to the 8–10 pilot volunteers.
