# Builder prompt for Nomore pilot corrections

Read `docs/unlock-research.md` and `docs/pilot-review.md` completely. Inspect the current code and commit history. Continue from the existing implementation. Work through the following items one at a time, add regression tests, verify each change and commit separately. Update the handoff after each item.

1. Fix failed statistics deletion and preference writes. Only confirm durable changes. Enforce 28-day retention at startup, during maintenance and before export. Record grants only after access rules are successfully committed.
2. On fresh setup block exactly the selected sites. Preserve upgraded configurations. Cancel the helper request when the native window closes. Offer optional feedback after natural session endings when enabled.
3. Implement all four parts of task 09A separately. Users choose each metric to record locally, then independently choose the period and metrics to share. Enforce both choices in Rust. Include selective deletion, exact previews and manual CSV/JSON saving. Never upload anything. Verify a puzzle-time-only report contains no attempt counts or identifying metadata even when attempts are tracked locally.
4. Repeat task 10. Test the actual packaged Mac app for focus loss, covering windows, Spaces, multiple displays, sleep, lock, cancellation, confirmation, VoiceOver, draft preservation and recovery. Distinguish simulated heartbeats from observed native behavior. Update screenshots and documentation, then rerun the documented build and test pipeline.

Keep the blocker fully functional with statistics off. Preserve existing protections. No A/B testing or unrelated redesigns. Continue through all available work. Leave unverified checks open and report specific blockers, test results and packaged paths. Do not declare pilot readiness with unresolved release blockers.
