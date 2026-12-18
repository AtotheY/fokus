import React from "react";
import { Button } from "@radix-ui/themes";

const OPTIONS = [
  ["too_easy_to_continue", "Too easy to continue"],
  ["puzzle_too_hard", "Puzzle too hard"],
  ["waited_too_long", "Waited too long"],
  ["needed_blocked_tool", "Needed the blocked tool"],
  ["break_ran_too_long", "Break ran too long"],
  ["blocker_malfunctioned", "Blocker malfunctioned"],
];

export function FeedbackPrompt({ context, onSubmit, onSkip, busy }) {
  if (!context) return null;
  return (
    <aside className="feedback-prompt" aria-label="Optional session feedback">
      <div className="feedback-head">
        <div>
          <strong>What got in the way?</strong>
          <small>
            Optional · stored locally on this Mac only (export or delete anytime
            in Settings → Privacy).
          </small>
        </div>
        <Button
          size="1"
          variant="ghost"
          color="gray"
          disabled={busy}
          onClick={onSkip}
        >
          Skip
        </Button>
      </div>
      <div className="feedback-options">
        {OPTIONS.map(([code, label]) => (
          <button
            key={code}
            type="button"
            disabled={busy}
            onClick={() => onSubmit(code)}
          >
            {label}
          </button>
        ))}
      </div>
    </aside>
  );
}
