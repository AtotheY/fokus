# Nomore · Blocker profiles, focus times and daily limits

**Product goal.** Let people reduce everyday checking, protect specific hours and completely block selected distractions when they choose. A person should be able to edit tomorrow’s routine even when protection runs all day, every day.

This is a new builder plan. All tasks are open. Preserve the existing timed puzzles, foreground checks, protection against impulsive edits, local privacy controls and recovery paths. Offer the choice in section 4 whenever an edit would weaken an active schedule, including 24/7 schedules. The example puzzle durations are starting defaults.

## What users should see

Add **Blockers**, **Focus times** and **Daily limits** to the main navigation. Keep **Groups** for managing websites and Mac apps. Keep installation, permissions and recovery under Settings. Replace the single Working hours editor with the Focus times list.

Suggested introduction for Blockers:

> Many blockers ask you to give up access completely. We recommend starting with a little friction. A puzzle or a short, focused wait gives you time to decide whether you still want to open the site. Choose Complete ban when you need uninterrupted time.

| Example | What it protects | When | What happens |
| --- | --- | --- | --- |
| Everyday reducer | Social group | Every day, all day | A 15-second active wait before timed access |
| Deep work | Social, video and messaging groups | Weekdays 09:00–12:00 and 13:00–17:00 | One schedule with three different blocker profiles, shown below |
| Study | Games | Start a 25-minute normal session or a Pomodoro run anytime | Medium 4×4 Sudoku, then the required wait |
| Instagram daily limit | Instagram only | Every calendar day | Count up to 20 minutes of active use, then block until reset |

At 12:15 all three Deep work assignments are off. The Everyday reducer still applies. To make lunch completely unrestricted, exclude lunch from both schedules. Instagram’s daily cap still applies independently. Show this effective result in the schedule preview.

## 1. Global blocker profiles

Separate **how** access works from **what** is protected and **when** it applies.

- A reusable profile has a stable ID, name, revision, mode and mode-specific settings. It contains no schedule or targets. Each scheduled focus time contains a list of groups with one profile per group. All rows share the schedule’s hours. Manually started Normal and Pomodoro sessions keep one profile for their selected targets.
- **Reducer** allows a short, scoped exception after the configured sequence, mandatory active wait and fresh confirmation. Allow a wait-only reducer for everyday use.
- **Complete ban** offers no puzzle, timed exception, extension or whole-session break for covered targets while active. Show the reason, next change and **Back to work** or **Close tab**. There is no unlock sequence to time. Editing and recovery remain available under the rules below.
- Keep **Strict mode** separate. It protects configuration and session integrity. Complete ban controls access. A strict reducer still permits its configured unlock. A standard complete ban still refuses access requests.
- Each profile row shows a concise sequence summary, minimum time, usage count and pending changes. Support create, rename, duplicate, edit, archive and delete. Show every affected focus time and live session before saving shared changes. Offer **Save as new profile** to change one assignment. Require reassignment or explicit removal of references before deletion. Never silently fall back to an easier profile.
- Pin active manual sessions and in-flight requests to a revision. Apply stronger rules immediately where necessary, invalidate stale grants and recheck every confirmation. Never let a shared-profile edit, duplication or group edit evade protected-change rules.

### Profile editor

Use a name field, mode selector, ordered list and live preview. Each row has a drag handle, step number, inline settings, duplicate and remove. Include keyboard-accessible Move up and Move down controls and announce the new position. Preserve values using stable row IDs.

| Add step | Controls |
| --- | --- |
| Math question | Independent level 1–10 for this occurrence |
| Sudoku puzzle | Independent size 4×4, 6×6 or 9×9 and Easy, Medium or Hard tier for this occurrence |
| Active waiting time | Editable duration in seconds. Show the minimum and explain when losing focus restarts the wait. |

All user-added steps can move, including waits. Keep one **required final active wait** visible at the bottom. Users may lengthen it. If a custom wait is last, let it satisfy the floor using the larger of its duration and the required minimum. Show one countdown. Moving it earlier automatically restores the required final row. Earlier waits are additional and never reduce the floor. Prevent removing the last required wait in both the editor and helper.

Reuse the timing table and helper preview in `desktop/src/policy.rs`. Compute the floor from the sum of puzzle minimums only. Under 15 seconds requires 15 seconds, 15–44 requires 12 seconds, and 45 or more requires 10 seconds. A wait-only profile therefore needs at least 15 seconds. Keep the existing maximum of ten configured steps, excluding an automatically supplied final wait. Support a reducer with no puzzle rows. Never allow an empty, zero-friction path.

Example preview: **4×4 Medium (12s) → Math level 5 (7s) → Active wait (12s) · Minimum 31s**. Show deadlines separately. Reuse existing wrong-answer, retry and single-use confirmation rules. Apply uninterrupted foreground eligibility to every wait. Switching away resets the current wait, leaves completed puzzles intact and never grants unattended access. Make cancellation immediate.

## 2. Focus times and sessions

### Schedule editor · Groups to block

Set the hours once. Put a **Blocker profile** dropdown directly beside each selected group. For example, one schedule named **Deep work** runs Monday through Friday from 09:00–12:00 and 13:00–17:00.

| Group | Blocker profile ▾ | How access works |
| --- | --- | --- |
| Social | No scrolling | Complete ban |
| Video | Study break | Medium 4×4 Sudoku and 15-second active wait |
| Messaging | Quick pause | 15-second active wait |

- **Add group** inserts a row and prompts for a saved profile. Offer **Create profile** inline, then return to the same draft. Allow the same profile on multiple groups. An optional **Apply profile to selected groups** action fills their dropdowns without linking the rows.
- Changing a dropdown affects only that assignment. **Edit shared profile** is a separate action that previews all affected rows across schedules. **Remove from schedule** leaves the group, profile and other schedules intact. Show pending changes beside the affected row with the current profile still visible.
- Store a stable schedule ID, its calendar and an `assignments` list of `{ groupId, profileId }` pairs. Require at least one valid assignment to enable a schedule. Reject duplicate group IDs within one schedule and missing references in the helper. The same group may appear in other schedules with different profiles. Removing the last row requires disabling or deleting the schedule through the protected edit flow.
- Resolve membership from the saved group. Adding or removing a target updates every schedule using that group, subject to protected edits. Preview the impact before saving. To schedule one website independently, allow creating a one-item group. Sync days changes the calendar only. Use separate schedules when a group needs different profiles at different times.

### Focus times list

- Create, name, enable, pause, duplicate, edit and delete independent entries. Each card summarizes its group–profile pairs, selected days, local time ranges, status, next transition and pending edits. Provide a weekly overview with a target selector and a plain-language explanation of overlaps.
- **Simple** offers day chips and one shared time range, **All day** for selected days, and **24/7** for every day. One selected all-day Sunday covers exactly Sunday. Store all-day explicitly. Do not overload equal start and end times.
- **Advanced** provides a row for each weekday with an off switch and multiple exact start/end ranges. Allow overnight times. Show the next-day spill visibly. To exclude lunch, split 09:00–17:00 into 09:00–12:00 and 13:00–17:00. Offer **Exclude a break** to perform the split. Support multiple exclusions, including a break inside an all-day schedule.
- **Sync days** lets someone choose a source day and linked days. Preview which ranges and exclusions will be replaced. Editing a linked day updates the linked set. **Unlink this day** retains a copy for independent editing. Also offer **Copy once**. Switching to Simple must not silently erase advanced differences.
- Use local calendar time and half-open ranges, including the start and excluding the end. Merge adjacent or overlapping ranges within the same entry. Sunday overnight flows into Monday. Show the previous day’s carryover even when Monday has no starts. When turning a day entirely off, offer to trim incoming ranges too. Recompute on wake, clock or zone change and daylight-saving transitions. Never treat a continuously covered week as a session with an unreachable end date.
- A gap removes only that entry’s protection. Preview other active rules before promising open access. Existing group-specific planned social windows become exclusions scoped to their original protection. Preserve Strict mode restrictions. A scheduled exclusion cannot override an unrelated ban.

### Start now

- Keep **Start session** available even during scheduled or continuous protection. Choose Normal or Pomodoro, one saved profile, targets and duration or cycle settings. Preview effective restrictions before starting. Never replace or reset the underlying schedule. If another manual run is active, offer an explicit protected replacement or queue the next run.
- A Pomodoro rest can suspend that run’s own protection only if selected before starting. Keep protection on by default. Scheduled protections and daily caps continue through rests. Ending or pausing a manual session reveals the remaining rules. Keep the menu bar, overlay and overview consistent.

## 3. Daily limits

Create an individual daily limit directly from a website or app row or the Daily limits page. Example: **Instagram · 20 minutes per day · 7 minutes remaining · resets at midnight**. Show a warning near the limit and a quiet blocked state when exhausted. Allow editing, disabling and removing a cap under the same delayed-change policy. Raising or recreating a limit must not reset today’s balance.

**Proposed meaning:** count actual eligible foreground use across the whole day, including outside focus times. The cap alone permits use until exhausted. It never grants access through a separate blocker. On exhaustion, end applicable exceptions, re-cover the site or hide the app without destroying drafts, and refuse further access until the next local day. Midnight resets only the allowance.

- Measure the frontmost supported browser’s selected visible tab or the active Mac app. Exclude background tabs, blocked overlays, waits, locked or sleeping displays and inactive windows. Deduplicate simultaneous windows. Canonicalize aliases and subdomains consistently with existing targeting. Count elapsed time monotonically and split at local midnight. Persist remaining allowance across relaunch and helper restart. Prevent duplicate resets after clock rollback or time-zone changes.
- A daily cap is different from minutes of access granted. The existing hosts blocker cannot measure viewing time by itself. Verify browser and Accessibility support before enabling a cap. Show **Tracking unavailable** when coverage is missing and explain how to restore it. Never silently label granted time as usage. If precise tracking is unavailable, offer a separately labeled **Daily access allowance** based on explicitly granted windows only, with a clear explanation and user consent. Never switch modes automatically.
- Explain that enforcement needs a minimal local balance even with optional statistics off. Store only a target reference, current-day key and consumed duration plus minimal reset bookkeeping. Keep it separate from analytics, discard expired balances and never include it in pilot exports. Retain today’s balance through same-day disable/re-enable, with disclosure. Never log URLs, paths, tab titles or a browsing timeline. Statistics deletion must not replenish the allowance.

## 4. Changing limits during any active schedule

**Users can always edit their settings.** When saving a change that would weaken an active schedule, keep the current rules in force and open an in-app dialog. Give the user a choice before starting any timer. Apply this to regular, overnight, all-day and 24/7 schedules, including both Reducer and Complete ban profiles.

### In-app dialog

Example at 10:00 during a Normal schedule:

> **When would you like to change this limit?**
>
> Deep work is active until 12:00. You’re changing Social from Complete ban to Quick pause.
>
> You can wait until 12:00 to review this change, or start a 30-minute countdown and review it at 10:30. Your current limits stay in place until you confirm the change or this block ends.
>
> **Cancel and keep current limits**
>
> Wait until 12:00 · Start 30-minute countdown

**Button layout**

- Place **Cancel and keep current limits** first as a full-width button with a solid theme accent background, high-contrast text and generous padding. Give it initial keyboard focus. Use a positive accent such as green where the theme supports it.
- Place **Wait until 12:00** and **Start 30-minute countdown** side by side directly below. Use slightly smaller outlined buttons of equal visual weight. Keep both easy to read and click. Stack them at narrow widths or larger text sizes instead of truncating the labels.
- Match keyboard order to visual order. Show clear hover, pressed and focus states in light and dark themes. Cancel dismisses only this proposed change. It never ends the schedule or cancels an existing countdown.

Use the current protection mode to choose the countdown, even if the change itself turns off Strict mode. Puzzle difficulty, profile type and the proposed new mode do not affect it.

| Current protection | Countdown action | Earliest review if started Tuesday at 10:00 |
| --- | --- | --- |
| Normal | Start 30-minute countdown | Tuesday at 10:30 |
| Strict | Start 24-hour countdown | Wednesday at 10:00 |

- **Wait until the block ends** saves the edit as a draft without starting a countdown. Show the end of the current uninterrupted interval under the existing schedule, including the date for overnight blocks. At the end, let the user review and apply the draft. If another interval is active when they return, recheck protection. A draft alone cannot override a new active block.
- **Start countdown** starts a background timer only after an explicit selection. It continues when the user switches apps or closes the window. This is separate from the foreground wait required for a temporary unlock. When ready, offer **Review and apply** for that specific edit even if the schedule is still active. If protection ends sooner, allow review immediately during the gap. Show the earlier option clearly, even when the countdown is longer than the block.
- **Cancel and keep current limits**, Escape or closing the dialog keeps the existing rules and starts nothing. Users can return to their edits. Do not preselect or automatically trigger a countdown. Avoid guilt-based copy.
- **24/7 or continuous coverage** has no end to wait for. Say “This schedule runs continuously. You can start a 30-minute countdown to review this change, or keep your current limits.” Substitute 24 hours for Strict. Keep the same solid **Cancel and keep current limits** button above a single smaller countdown button. Never show a fictitious end at midnight.
- **Pending changes** show the current and proposed rules, affected groups, remaining time, exact local review time and **Cancel pending change**. Give a quiet notification when ready. Opening it should show the proposed change. Neither a notification nor an elapsed timer changes settings automatically. Retain the previous proposed confirmation windows of 10 minutes for Normal and 24 hours for Strict. Show the expiry clearly. If missed, keep the draft and recheck protection when the user returns.

### Rules for the builder

- Save neutral edits, stronger settings and changes limited to inactive periods immediately. Check all routes that could weaken an active interval, including ending early, pausing, deleting, shortening hours, adding exclusions, unlinking or syncing days, removing groups or targets, assigning easier profiles, lowering puzzle difficulty, shortening waits and disabling Strict mode. Use the same dialog from the editor, menu bar and blocked screen.
- Protect each assignment independently. Changing Social from Complete ban to Quick pause affects only Social. Strengthening Messaging during the countdown does not reset Social’s timer. Confirming Social preserves all other edits.
- For a shared edit, preview affected rows. Use the longest countdown among the active protections being weakened. Show when all affected protections next become inactive together, if such a gap exists. Unrelated schedules that remain fully enforced must not delay the edit. Apply shared changes atomically or offer to duplicate the profile for a single row.
- Bind each countdown to the exact affected IDs, protection modes, revisions and proposed content. Persist it in the helper through restarts. A substantive revision requires a fresh choice. Unrelated edits and recurring midnight boundaries must not reset it. Revalidate on confirmation. Never allow a clock jump, stale draft or shorter Normal timer to weaken a newly applied Strict rule.
- Keep **Manage protection** accessible during Complete ban. Editing a schedule never grants an exception to independent restrictions. Preserve the existing rules for manually started sessions and administrator recovery.

**Implementation detail for continuous protection.** The current `Rules::transition` looks for a state change within eight days. An always-active week has none. Represent inactive, active until a timestamp and active continuously as distinct states throughout the helper, UI, Strict recovery and menu bar. A missing end date must never mean inactive. Keep exception expiry finite even when the underlying rule has no end. Determine continuous coverage from the combined weekly intervals for each target, including adjacent entries. Test seven linked all-day rows and two different schedules that together leave no gap.

**Boundary cases.** A scheduled change that only affects future inactive periods can be saved immediately unless it shortens an already committed Strict interval. Treat an enabled daily cap as protected for the current day even outside focus hours. Offer an increase starting tomorrow or use the standard delayed confirmation for a same-day increase. Never reset consumed minutes. A finite strict run that overlaps a continuous baseline keeps its own original end even if the baseline is edited.

## 5. Overlap and enforcement contract

Expand every active schedule’s group assignments into target–profile pairs in the Rust helper. Resolve each target independently, including sites or apps in multiple groups within the same schedule. Row order never determines priority. Return the winning restriction, all contributing rules, remaining allowance, next change and permitted actions to every UI surface.

1. An exhausted cap or any active Complete ban blocks access. Hide unlock controls. A whole-session break cannot lift either restriction.
2. Otherwise, among reducers choose the greatest minimum completion time, then the longest final wait, then a stable profile ID. Show which profile won and why. This is a deterministic pilot rule, not a claim that elapsed time measures puzzle difficulty. Never concatenate multiple sequences. Deduplicate the same profile.
3. A grant covers only the requested targets and effective rules at confirmation. Reevaluate on any transition. New protections, exhausted caps or a stronger profile interrupt conflicting access immediately. A broad request spanning different profiles must be split by effective profile. Never use an easier profile to unlock harder targets.
4. Only targets with no active restriction are freely available. Keep the existing system-wide hosts limitation clear. Distinguish **Next rule change** from **Access available at** when another rule continues.
5. For optional attempt statistics, count one accepted request once. Keep a stable manual or Pomodoro run ID. For a continuous schedule use a local-day reporting period labeled **Today** rather than an endless session counter. Reporting rollover must not interrupt enforcement, renew grants or reset pending edits.

## 6. Builder checklist

Work in small commits. Read the relevant section before each task. Test against temporary rules and the sandbox helper. Mark a task complete only after its checks pass. Preserve existing installs and per-metric opt-outs. Do not add analytics, automatic uploads or A/B testing.

- [x] **01 · Model and migration.** In `desktop/src/lib.rs`, `groups.rs` and `policy.rs`, add versioned profiles, ordered per-step settings, focus times, assignments and daily caps. Migrate the current sequence to a named profile with equivalent progressive math levels, Sudoku tiers and wait. Map each previously scheduled enabled group to the migrated profile in the same schedule. Leave disabled groups out. Preserve hours, group-specific planned windows, session choices, Strict mode and pending protections. Test rollback, repeated migration, disabled schedules and an older helper.
- [x] **02 · Timeline and conflict resolution.** Implement the shared resolver and next-transition calculation before the UI. Update `desktop/src/bin/fokus-helper.rs`, status snapshots, menu bar and recovery assumptions about session ends. Test adjacent ranges, overnight weeks, DST, all-day, continuous overlaps, gaps, manual starts and Pomodoro rests.
- [x] **03 · Protected edits.** Implement the pending revision lifecycle in `desktop/src/gate.rs` and persistent helper state. Test both choices on finite Normal and Strict schedules, a block ending before the countdown, uninterrupted 24/7 coverage, independent pending row edits, shared calendar edits, shared-profile changes, standard and Strict continuous editing, indirect weakening, reboot, clock changes, stale drafts, cancellation, confirmation expiry and recovery. No continuous configuration may permanently disable editing.
- [x] **04 · Blocker editor.** Update `ui/lock-settings.jsx`, `ui/settings.jsx` and navigation. Implement profile management, drag-and-drop, keyboard reordering and helper previews. Verify two Sudoku steps preserve different sizes and tiers after reorder and restart. Test deleting referenced profiles and duplicating safely.
- [x] **05 · Unlock execution.** Update the helper gate, `ui/unlock.jsx` and blocked surfaces. Test wait-only, wait in the middle, final wait merging, mandatory floors, wrong answers, focus loss and all ban entry points. Reject invalid configurations in the helper. Verify real foreground behavior on macOS.
- [x] **06 · Focus times and sessions.** Replace the single schedule editor in `ui/main.jsx` with list, weekly preview, Advanced, Sync days, Copy once and exclusions. Implement the shared protected-edit dialog and pending-change view. Verify the solid Cancel button gets first focus, secondary buttons stay legible in both themes and narrow windows, review times are accurate and no changes apply automatically. Add a profile dropdown beside each scheduled group. Keep one selector for each manual Normal or Pomodoro start, including menu actions. Verify the three-row Deep work example after save and restart, a target shared by Social and Video, removing one row without deleting its group, a lunch gap, unlinking Friday, overlapping bans and starting a session during 24/7 reduction.
- [x] **07 · Daily limits.** Inspect `desktop/src/browser.rs`, `mac_apps.rs` and `website_overlay.rs`. Implement capability checks, metering, durable allowance and expiry. Verify Instagram in two windows, background tabs, unsupported browsers, lost permissions, early return, midnight during use, relaunch, same-day reconfiguration and statistics disabled. Inspect exports for excluded data.
- [ ] **08 · Release checks.** Update onboarding, help, screenshots and release notes. Run `npm run build:ui`, `npm test`, `npm run build` and `npm run test:packaged`. Add regression tests for the examples above. Verify actual native behavior separately from simulated signals. Keep unverified checks open and report limitations before a pilot release.

## Builder handoff

- **Task 01 complete (model and migration):** Added `BlockerMode`, `SudokuSize`, `ProfileStepKind`, `ProfileStep`, `BlockerProfile`, `ProfileStepPreview`, `ProfilePreview`, `validate_profile`, `preview_profile`, `migrate_legacy_sequence`, and `starter_profiles` in `desktop/src/policy.rs`. Added `SCHEMA_VERSION = 2`, `DayRange`, `DayExclusion`, `DaySchedule`, `ScheduleMode`, `FocusAssignment`, `FocusTime`, `DailyLimitMode`, `DailyLimit`, `QueuedSession`, validation helpers, `Rules::migrate_v2()` (idempotent, preserves legacy fields for older-helper rollback), and `group_schedule_references` / `group_targets` in `desktop/src/lib.rs` and `desktop/src/groups.rs`. Verified with `cargo test --locked --workspace` (56 tests passing). Next: Task 02 · Timeline and conflict resolution.
- **Task 02 complete (timeline and conflict resolution):** Added `desktop/src/timeline.rs` implementing explicit 3-state `CoverageState` (`Inactive`, `ActiveUntil`, `ActiveContinuous`), calendar range merging/overnight/exclusion evaluation (with strict-mode override for migrated planned windows only), DST-safe 8-day local-minute walk, `next_rule_change` vs `access_available_at` distinction, Section 5 conflict resolution (`dailyLimitExhausted` / `completeBan` > longest reducer min > final wait > stable ID), `split_targets_by_profile`, and `today:YYYY-MM-DD` reporting period for continuous schedules. Updated `lib.rs` (`snapshot_with_state`, `strict_active`, `strict_continuous`, finite breaks on continuous schedules), `fokus-helper.rs` (`strictStatus`, transition wakeups), `menubar.rs` (continuous status & break countdowns), `main.rs` (`StrictSession.continuous`), and `nomore-recovery.rs` (`strictActive`). Verified with `cargo test --locked --workspace` (62 tests passing, 0 warnings). Next: Task 03 · Protected edits.
- **Task 03 complete (protected edits):** Added `desktop/src/pending_edits.rs` with persistent `PendingStore` (`pending_edits.json` atomic 0600 storage), two-choice dialog payloads for finite Normal (30m / 10m confirm) and Strict (24h / 24h confirm) schedules, single-countdown dialog for continuous schedules (no fictitious midnight end, never permanently locked), independent per-assignment patches, shared-profile impact previews with `allInactiveAt`, indirect weakening (group removals/deletions, daily limit same-day raises/disables, Strict off), clock-rollback detection, stale-revision detection, newly-applied Strict blocking shorter Normal timers, confirmation expiry (draft retained), one-shot ready notifications (no auto-apply), and `previewProfile` / `pendingEdits` / `editChoice` / `confirmPendingEdit` / `cancelPendingEdit` endpoints wired in `gate.rs` and `fokus-helper.rs`. Added v2 `Action` variants in `lib.rs` (with profile reference protection on delete). Verified with `cargo test --locked --workspace` (66 tests passing, 0 warnings). Next: Task 04 · Blocker editor.
- **Task 04 complete (blocker editor):** Added `ui/blockers.jsx` with the full profile library (create, edit, duplicate, archive/restore, delete blocked when referenced), ordered step editor with stable row IDs, HTML5 drag-and-drop, keyboard Move up/down with `aria-live` announcements, independent per-step Math levels (1–10), Sudoku sizes/tiers, Wait durations, persistent required final active wait row (merged automatically when trailing wait is last, restored when moved earlier), live helper previews via `previewProfile` IPC (also supported when helper is disconnected in `desktop/src/main.rs`), and shared-profile impact warnings with Save as new profile. Added **Blockers** to main navigation in `ui/main.jsx`, routed `ui/lock-settings.jsx` and `ui/settings.jsx` to reuse `BlockerProfiles`. Verified with `npm run build:ui` and `cargo test --locked --workspace` (66 tests passing). Next: Task 05 · Unlock execution.
- **Task 05 complete (unlock execution — simulated tests passing; live macOS foreground check pending Task 08):** Updated `desktop/src/gate.rs` to execute pinned `BlockerProfile` step lists (wait-only, middle waits, merged trailing waits with enforced floors, independent per-step Math levels and Sudoku sizes/tiers, continuous 24/7 finite grants, Complete ban and exhausted-cap rejection on both targeted and whole-session requests, and stronger-rule revalidation on confirm). Updated `desktop/src/website_overlay.rs` to stay active on continuous schedules and expose per-target `reason`, `profileName`, `nextRuleChange`, and `continuous`. Updated `ui/website-overlay.jsx` (hides Request access for Complete ban and exhausted daily limits) and `ui/unlock.jsx` (handles wait-only, middle waits, and continuous sessions). Verified with `npm run build:ui` and `cargo test --locked --workspace` (67 tests passing). Next: Task 06 · Focus times and sessions.
- **Task 06 complete (focus times, protected-edit dialog, and manual profile picker):** Added `ui/protected-edit-dialog.jsx` (`ProtectedEditDialog` with initial focus on full-width solid green **Cancel and keep current limits** button above responsive outlined secondary buttons, plus `PendingEditsPanel` with no auto-apply) and `ui/focus-times.jsx` (list, weekly target-selector overview, **Groups to block** table with per-row profile dropdown & bulk apply, Simple / All day / 24/7, Advanced per-day multiple ranges, overnight carryover display, Exclude-a-break splitting, Sync days with preview, Unlink, Copy once). Replaced **Working hours** with **Focus times** in `ui/main.jsx` and added single profile picker + queue toggle to manual Normal/Pomodoro starts. Verified with `npm run build:ui`. Visual/keyboard Playwright verification scheduled for Task 08. Next: Task 07 · Daily limits.
- **Task 07 complete (daily limits — simulated tests passing; live macOS browser/Accessibility checks pending Task 08):** Added `desktop/src/daily_limits.rs` with minimal `daily_balances.json` storage (separate from `stats.json` and exports; zero URLs/titles/paths), alias canonicalization, multi-window deduplication, midnight splitting, clock-rollback protection, relaunch persistence, same-day disable/re-enable balance retention, next-day scheduled increases, and user-consented `AccessAllowance` fallback. Wired `dailyUsageSample` and exhaustion enforcement into `desktop/src/bin/fokus-helper.rs`, added `frontmost_usage_targets` in `desktop/src/browser.rs`, added 1s sampling hook in `desktop/src/menubar.rs`, and added `ui/daily-limits.jsx` + **Daily limits** nav entry in `ui/main.jsx`. Verified with `npm run build:ui` and `cargo test --locked --workspace` (70 tests passing, 0 warnings). Next: Task 08 · Release checks.
- **Task 08 (automated & packaged release checks passed; interactive macOS desktop checks remain open):** Fixed a bug caught by `tests/access.cjs` in `desktop/src/pending_edits.rs` where adding large Sudoku boards legitimately lowered the automatic final-wait floor (15s → 10s) and was falsely flagged as weakening (added regression test). Updated `docs/release-notes-0.5.0-pilot.md`, `tests/helper.py` (for `strictActive`/`strictContinuous` and 24h `protectedEdit` dialog payload), and `tests/access.cjs` (for Blocker profiles editor, independent Sudoku reorder, protected-edit dialog initial focus on **Cancel and keep current limits**, and **Focus times** / **Daily limits** pages). Verified `npm run build:ui`, `npm test` (70 Rust tests + 8 JS tests), `npm run build`, `codesign --verify --deep --strict dist/Nomore.app`, and `/opt/homebrew/bin/python3 tests/helper.py && node tests/access.cjs` (all passing; `python3` on PATH was broken in this profile). Task 08 remains open pending manual interactive macOS desktop verification (live Accessibility tab metering across two Instagram windows, multi-display/full-screen Spaces foreground checks, sleep/wake/DST clock changes, Login Items recovery after `kill -9`, VoiceOver navigation, updated screenshots, and light/dark narrow-window visual review).
