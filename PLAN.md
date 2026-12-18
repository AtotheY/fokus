# Nomore for Mac implementation and release plan

## Goal and scope

Give a Mac owner a deliberate way to use distracting sites and native applications briefly during focus. Success means solving an adjustable challenge, receiving only the requested exception, then automatically returning to focus. The design prioritizes reversible installation, local data and low background work.

This first preview builds on [Fokus b2d0dd9](https://github.com/AtotheY/fokus/tree/b2d0dd95010349c0f7b39f695f0148c0c73200fd). It retains Rust, Tauri and React to reuse group editing, scheduling, the menu bar, app discovery, themes and the hosts helper. The fork uses its own service identity. It does not import, control or remove an existing Fokus installation.

## Delivered

- [x] Isolate bundle, service, Unix socket, data and hosts markers. Remove upstream publishing, installer migration, automatic updates, analytics, remote site icons, Comet polling and Raycast shortcuts.
- [x] Support per-site, per-app and whole-session exceptions. Keep weekly schedules, overnight shifts and manual sessions. Offer 5, 10 and 15 minutes on individual items, and custom session breaks.
- [x] Generate adaptive math in Rust. Default to three correct answers at starting level seven. Validate settings and permit values from 1 through 10. Rotate question IDs and apply a 15-second wrong-answer penalty.
- [x] Require a 30-minute delay and explicit resubmission for protected edits during focus. Require macOS authorization to install or uninstall the system service. Keep a documented recovery script alongside the helper.
- [x] Replace one-second app polling with workspace notifications and time-based refreshes. Remove periodic webview status and theme-file polling.
- [x] Build local app, ZIP and macOS package. Exercise the packaged helper and the UI bridge in isolation. Keep release binaries outside Git.
- [x] Show an app-specific focus page after hiding a protected foreground app. Reuse the helper's challenge flow for timed access.
- [x] Persist optional Strict mode in the helper. Lock weakening changes during strict sessions and package a user-approved recovery agent for macOS 13 and later.
- [x] Use user-approved macOS Accessibility to place website overlays over blocked pages, even when a proxy handles the browser connection.

## Version 0.5.0 puzzle sequences

Helper protocol version 4 added puzzle sequences. Version 5 adds Strict mode and the strict session deadline. A lock edit carries an ordered sequence of 1–10 math or Sudoku steps, math difficulty 1–10 and Sudoku blanks of 6, 8 or 10. Legacy empty sequences expand to the old math count. The helper treats replacing or removing a saved prefix and lowering difficulty as protected changes. Appending extra steps alone is immediate.

Each challenge snapshots the saved sequence. Only the current public question or board is returned. A Sudoku answer is a row-major array of 16 integers including the clues. The helper compares it with the private solution before advancing. Stale IDs, incorrect grids and partial answers cannot grant access. Mixed-sequence tests cover penalties, progress, replay and the final one-time grant.

The Rust generator shuffles a valid 4×4 grid, then tentatively removes clues and counts solutions by backtracking. It stops searching after finding a second solution. The tests verify 600 boards across three blank counts. Generation runs on demand without downloads, background jobs or an external puzzle engine. Open-source references reviewed were [syt2/sudoku-generation](https://github.com/syt2/sudoku-generation) and [chipnbits/sudoku-puzzle-generator](https://github.com/chipnbits/sudoku-puzzle-generator). The Rust implementation is original.

## Request lifecycle

1. The desktop process gets helper status over a local Unix socket. Before setup it edits pending rules only. With an installed but disconnected service, rule changes are rejected until reconnection.
2. On application activation or wake, a coalesced message requests current status. The app checks the foreground bundle ID on the main thread. A protected application is hidden and Nomore presents its focus page for the target. Website access is requested from the menu bar interface.
3. A break action includes a duration and optional target. A null target requests the whole list. The helper validates the action against a copy of the rules, retaining the exact request and returning only challenge metadata. No break is applied at this stage.
4. An answer carries a question ID and either an integer or a complete Sudoku grid. The helper verifies the ID and deadline, applies any penalty and advances progress. A new challenge replaces the previous one. An expired or stale response requires a new request. Cancellation leaves all restrictions in place.
5. The final correct answer consumes the challenge. The helper revalidates the original action against the current session, caps its expiry, writes the new rules atomically and reconciles the hosts file. A write failure leaves the prior rules in memory. A hosts failure is surfaced to the app and retried.
6. The helper and menu bar both track deadlines. After expiry the helper restores applicable host entries. A protected foreground application is hidden again when the menu bar process refreshes. A wake event reconciles wall-clock deadlines without scheduling a system wake.

Primary code entry points are `desktop/src/gate.rs` for policy, `desktop/src/bin/fokus-helper.rs` for IPC and enforcement, and `ui/unlock.jsx` for the prompt. The shared rules engine uses epoch seconds and local time for schedules. Optional math settings have defaults for old rules. No database or external server is required.

## Verification

Run the build and tests in [README.md](README.md) from a clean checkout. Use the same architecture as the target Mac. Rebuild the app before packaged tests.

| Check | Preview status | Acceptance |
| --- | --- | --- |
| Rust tests | 15 passed | Deadline capping, scheduled transitions, groups, penalty, difficulty, expiry, replay and delayed edits |
| JavaScript tests | 8 passed | Existing puzzle and chess behavior retained |
| Python sandbox | Passed | Original hosts preserved, direct breaks challenged, native and site exceptions isolated, invalid changes rejected |
| Chrome smoke test | Passed | React with a test bridge to the packaged helper, saved three math steps plus two Sudoku boards, verified blocking between steps, then checked whole-list penalty/cancellation |
| Temporary real-time expiry | Passed | A 15-second exception reblocked on its own without another client request |
| Local build | Passed on arm64 | Bundle verifies with ad-hoc signing and package contains the app and helper scripts |
| Native GUI and real daemon | Pending | Test on a dedicated Mac or disposable macOS VM with admin access |
| Overnight battery | Pending | Measure the entire app and helper as described below |

### Native release checklist

- [ ] Start with a snapshot of a disposable Mac. Record the original hosts file. Confirm cancelling installation leaves no helper. Install via the package, enable blocking, and verify only the Nomore service appears.
- [ ] Add a harmless test app and domain. Confirm activation shows its focus page, the keyboard reaches the answer field, and reactivation works after success. Switch apps rapidly, close the window and test expiry while the app remains frontmost.
- [ ] Allow the recovery agent in Login Items, start a short strict session and try the menu Quit, Cmd-Q, macOS Force Quit and process termination. Check that the recovery agent reopens Nomore in the menu bar, including after login during a scheduled strict session. After expiry, verify quitting succeeds and Nomore stays closed.
- [ ] Allow Accessibility and exercise Safari, Chrome, Brave and Firefox with fresh and existing connections through both direct and proxy routes. Test allowed and blocked tab switching, moving and resizing, separate windows, full screen, and reblocking after a timed break. Verify that other apps can cover the overlay normally.
- [ ] Test wake after a break expires, reboot during focus, timezone changes, daylight saving transitions and a helper reconnect. Check that no break extends beyond session end. Ensure the UI reports any service error.
- [ ] Verify delayed edits at 29, 30 and 40 minutes. Confirm a different pending request replaces the first. Verify macOS handles all password prompts.
- [ ] Cancel removal and verify the service remains active. Then remove normally and compare hosts with the original. Repeat after discarding the GUI using the recovery script. Verify no service, socket, system rules or Nomore hosts entries remain. User preferences intentionally survive.
- [ ] Check the installation and recovery scripts for safe ownership and path handling before distributing a privileged binary. Test upgrades from this preview without affecting Fokus.

## Energy validation

The helper used 0.01 CPU seconds and about 6.1 MiB resident memory in one 61-second sandbox observation on Apple Silicon. The run included an exception expiring. This sample excludes WebKit, the menu bar, DNS cache updates and real system sleep.

1. Establish three baseline nights and three enabled nights with similar starting charge, no charger, similar network conditions and the same peripherals. Alternate runs. Record battery percentage and elapsed sleep time, along with wake reasons.
2. During a separate 30-minute idle session, sample the combined app, web content and helper CPU. Check Activity Monitor's Energy tab, inspect sleep assertions, and record wakeups in Instruments when available.
3. Target under 0.1% average combined idle CPU, no Nomore sleep prevention or scheduled wakes, and median extra drain of at most one percentage point per eight hours. Repeat inconclusive runs. Record OS, hardware, sample size and outliers.
4. If the target is missed, profile schedule traversal, the minute consistency check, WebKit and activation bursts separately. Reduce measured hotspots and rerun the same tests before making battery claims.

## Remaining roadmap

1. **Before public binary releases** complete native verification, independent security review of the privileged helper, accessibility checks, Developer ID signing, installer signing, notarization and checksums. Publish corresponding GPL source for each release. Keep updates manual until a separately signed update channel exists.
2. **Website experience** consider an optional browser extension for blocking network requests before pages load. Ask for the minimum site permissions. Keep math verification in the helper and avoid collecting browsing history.
3. **Optional behavior** evaluate per-group difficulty, daily unlock caps, escalating friction across visits and a local-only dashboard. Keep these separate from core enforcement. A future clock-hardening pass should compare elapsed and calendar time across sleep and restarts.

Rollback uses the documented administrator uninstall procedure. Remove the helper before reverting the app bundle. Preserve a user-controlled copy of the settings when changing rule formats.
