# Curbox for Mac

An independent, open-source macOS fork of [Fokus](https://github.com/AtotheY/fokus) for deliberate access to distracting apps and websites. Pick the time you need, solve your chosen puzzles, then get back to work when the timer expires.

**Developer preview · GPL-3.0-or-later · Built on Apple Silicon.** Version 0.5.0 adds ordered math and mini Sudoku challenges. This project is independent of [Curbox Android](https://github.com/curbox-app/curbox-android). The math logic was written from scratch. See the [implementation and validation plan](PLAN.md) and [notices](NOTICE.md).

## Try it

Use a Mac with Apple Command Line Tools, a recent stable Rust toolchain, Node.js 22.12+ and npm. The Python sandbox test uses Python 3 and the UI smoke test uses an installed Google Chrome. Run builds and tests as your normal account.

```sh
git clone https://github.com/Rezayov/Curbox.git
cd Curbox
npm ci
npm run build
npm test
npm run test:packaged
open dist/Curbox.app
```

The build produces a local app, a CPU-specific ZIP and a standard installer in `dist/`. The app uses an ad-hoc signature by default. The package is unsigned and this preview is not notarized. The package installs the app under Applications without activating any blocking. Prefer building locally until signed releases are available.

### Set up your first session

1. Review **Groups** and **Working hours** before enabling blocking. The social group and weekday 09:00–17:00 schedule start enabled. Add individual Mac apps by name and websites by domain. For a first trial, disable the schedule and choose a short manual session.
2. Open **Settings → Blocker**. Choose an unlock sequence and save it. The default is three math questions starting at level seven. Enable blocking and approve the macOS administrator prompt. This installs a system service and can change name resolution for **every account on this Mac**. Use only on a Mac you administer.
3. Start a session. Activating a blocked Mac app hides its window and opens Curbox. For websites, open Curbox from the menu bar and expand the group. A browser may show an ordinary connection error because the rule operates through the hosts file.
4. Choose **Unblock** for one item and select 5, 10 or 15 minutes. **Take a break** also supports a whole-list break or a custom duration of 1–240 minutes. Each break requires a fresh challenge. The countdown begins after the last correct answer. Reopen the app or reload the page.
5. Close the window to continue in the menu bar. Quitting Curbox stops native app protection. Website rules continue independently. Reopen Curbox after login to restore app monitoring.

## Design your unlock sequence

In **Settings → Blocker**, add, remove, replace or reorder 1–10 steps, then select **Save sequence**. The sequence applies to every break. You can use only math, only Sudoku, or any mix. For example, try Math → Mini Sudoku → Math for one five-minute break. The timer only starts after all three are correct.

![Unlock settings with three math steps and two mini Sudoku steps](docs/lock-settings.png)

- **Math** uses a shared starting level of 1–10. Sudoku steps leave the adaptive math level unchanged.
- **Mini Sudoku** uses a new 4×4 board with 6, 8 or 10 blanks. Enter 1–4 once in each row, column and 2×2 box. Type into empty cells and use Tab or click to revisit an entry. Each board has exactly one solution.
- **Progress** is shared across the sequence. A wrong submission replaces the current puzzle and starts a 15-second wait. Completed steps stay solved. Cancelling and requesting again starts over. The ten-minute limit applies to the whole sequence.

![Fourth step of a five-step unlock](docs/mini.png)

**Upgrading from 0.4.9** — Open the new app and choose **Settings → Blocker → Update blocker** if prompted. Approve the helper update. Your previous math count and level carry forward until you save a different sequence. Configure before starting focus to avoid the protection delay.

### Challenge and protection rules

- Addition, multiplication, subtraction and squares use whole-number answers. Correct responses raise the level. A miss lowers it, rotates the question and starts a 15-second wait. Correct progress is retained. Reopening a challenge keeps the penalty and restarts the question count.
- One active challenge lasts up to ten minutes. The helper holds the answer, original target and duration. It rejects stale answers and caps breaks at the session end. Time is elapsed wall time, including time away or asleep.
- During focus, ending early, shortening a manual session, editing the schedule, disabling or removing protected items, removing or rearranging saved steps, or lowering puzzle difficulty require a 30-minute wait. Repeat the same change during the following ten minutes. No change happens automatically. A different protected request replaces the pending one. Other saved edits can clear it.
- Active breaks and settings persist. Incomplete challenges, penalties and delayed edit requests are in memory. Restarting the helper clears them. There is no password collection or hidden reinstall mechanism.

## How it works

| Layer | Responsibility |
| --- | --- |
| React and Radix UI in a Tauri webview | Groups, schedules, challenges, settings, and timed access |
| Rust desktop process | macOS menu bar, workspace notifications, native app hiding and local IPC |
| Rust helper | Validates math and Sudoku, applies rules, persists deadlines and maintains the Curbox section in `/private/etc/hosts` |
| macOS | Administrator authorization, launchd service management and workspace events |

The helper listens on an owner-only Unix socket at `/var/run/io.github.rezayov.curbox.sock`. A break request returns a question. Each answer includes the current question ID. Only a completed challenge can apply the stored break. The owner account controls the service through this local interface. Other users share system-wide website effects.

When focused, Curbox hides protected frontmost applications. It never force-quits them. Audio, calls and downloads can continue. Hosts rules cover configured domains, www variants and selected aliases. Cached pages, persistent connections, proxies, other hostnames or alternate resolvers can change the result. A loaded feed may remain usable after expiry. This build has no browser extension or page overlay.

### Privacy and energy

Rules live in `/Library/Application Support/Curbox/rules.json`. The app caches rules and preferences under the user account, including `~/Library/Application Support/io.github.rezayov.curbox/`. Webview preferences use local storage. Challenge answers are not logged. No account, telemetry, automatic update requests or remote favicon downloads are required. Explicit DNS checks and links can use the network.

App activation and wake notifications replace Fokus's one-second frontmost-app checks. The interface refreshes on focus, visibility changes and deadlines. The helper sleeps on its socket between requests, minute boundaries and deadlines. A once-per-minute consistency check remains. Temporary countdowns only run while needed. There are no scheduled Mac wakes or requests to inhibit sleep. **Overnight energy impact remains unmeasured.** See [the measurement protocol](PLAN.md#energy-validation).

## Removal and recovery

**Uninstall the blocker before deleting the app.** In Settings → Blocker choose **Uninstall blocker**, confirm, and approve administrator authorization. This unloads the daemon, clears Curbox's hosts entries and removes the service files. The app preserves a local copy of your settings. Quit Curbox and move it to Trash. Remove the user support folder separately if you want to discard saved rules.

If the app was already deleted, the installer also keeps an administrator recovery script with the helper. Review it before running from Terminal.

```sh
sudo /bin/bash "/Library/Application Support/Curbox/uninstall-helper.sh"
```

If removal reports an error, keep the service files and inspect the message before retrying. Do not overwrite the entire hosts file. A successful removal leaves no Curbox launch daemon or Curbox hosts section.

Administrator approval protects the installed service. The GUI can still be quit or moved independently. An administrator can remove the service, and a user who controls the clock or runs custom code can circumvent voluntary restrictions. This is a focus tool for a personal Mac.

## Contributing

Run the tests above before sending changes. The packaged tests use a temporary hosts file and socket, without sudo. Run `npm run build:ui` after UI edits and `npm run build` before testing the packaged helper. Internal Rust names `fokus` and `fokus-helper` preserve build compatibility. The bundle, launch daemon, socket, app storage and hosts markers are separate from Fokus. Updates are manual. Use Update blocker when prompted to upgrade the installed helper.

Source and modifications are distributed under [GPL-3.0-or-later](LICENSE). Retain the [upstream and asset notices](NOTICE.md).
