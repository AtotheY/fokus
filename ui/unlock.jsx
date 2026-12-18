import React, { useEffect, useState } from "react";
import { Button, Dialog, TextField } from "@radix-ui/themes";

function formatClock(ts) {
  if (!ts) return null;
  return new Intl.DateTimeFormat(undefined, {
    hour: "numeric",
    minute: "2-digit",
  }).format(new Date(ts * 1000));
}

export function Unlock({ prompt, sessionEnd, close, submit, busy, error, banner }) {
  const isPilot = true;
  const phase = prompt.phase || "puzzle";
  const hasBoard = Array.isArray(prompt.board) && prompt.board.length > 0;
  const sudoku =
    hasBoard &&
    (prompt.kind === "sudoku" ||
      prompt.kind === "sudoku6" ||
      prompt.kind === "sudoku9");
  const size = sudoku
    ? prompt.size || Math.round(Math.sqrt(prompt.board.length))
    : 4;
  const boxRows = sudoku ? prompt.boxRows || (size === 9 ? 3 : 2) : 2;
  const boxCols = sudoku ? prompt.boxCols || (size === 4 ? 2 : 3) : 2;
  const sudokuTitle =
    size === 9
      ? "Classic Sudoku (9×9)"
      : size === 6
        ? "Sudoku (6×6)"
        : "Mini Sudoku";

  const [answer, setAnswer] = useState(sudoku ? prompt.board : "");
  const [focused, setFocused] = useState(sudoku ? prompt.board.indexOf(0) : -1);

  // Reset draft input whenever the step id changes (new puzzle or retry board).
  useEffect(() => {
    setAnswer(sudoku ? prompt.board : "");
    setFocused(sudoku ? prompt.board.indexOf(0) : -1);
  }, [prompt.id, sudoku]);

  const penaltyLeft = prompt.penaltyRemainingSecs || 0;
  const locked = Boolean(prompt.answerLocked) || phase === "earlyCorrect";
  const valid = sudoku
    ? Array.isArray(answer) && answer.every(Boolean)
    : /^-?\d+$/.test(String(answer).trim()) && Number.isSafeInteger(Number(answer));
  const remainingBlanks = sudoku && Array.isArray(answer)
    ? answer.filter((v) => !v).length
    : 0;
  const digitRe = new RegExp("^[1-" + size + "]$");
  const focusEndLabel = formatClock(prompt.sessionEnd || sessionEnd);
  const targetLabel = (prompt.target || "All blocked items").replace(/^app:/, "");

  function isPeer(a, b) {
    if (a < 0 || a === b) return false;
    const ar = Math.floor(a / size);
    const ac = a % size;
    const br = Math.floor(b / size);
    const bc = b % size;
    return (
      ar === br ||
      ac === bc ||
      (Math.floor(ar / boxRows) === Math.floor(br / boxRows) &&
        Math.floor(ac / boxCols) === Math.floor(bc / boxCols))
    );
  }

  function moveFocus(parent, from, dr, dc) {
    let r = Math.floor(from / size) + dr;
    let c = (from % size) + dc;
    while (r >= 0 && r < size && c >= 0 && c < size) {
      const idx = r * size + c;
      if (!prompt.board[idx]) {
        parent.children[idx]?.focus();
        return;
      }
      r += dr;
      c += dc;
    }
  }

  const fg = prompt.foreground;
  const fgIneligible = isPilot && fg && fg.eligible === false;

  // Explain clearly why the primary proceed button is disabled (plain text, no tick spam).
  let disabledReason = "";
  if (phase === "puzzle") {
    if (penaltyLeft > 0) {
      disabledReason = `Retry penalty active (${penaltyLeft}s remaining).`;
    } else if (!valid) {
      disabledReason = sudoku
        ? `Fill ${remainingBlanks === 1 ? "the remaining blank" : `all ${remainingBlanks} remaining blanks`} to submit.`
        : "Enter a whole number to submit.";
    }
  } else if (phase === "earlyCorrect") {
    disabledReason = fgIneligible
      ? fg.explanation || "Return to Nomore to resume the step minimum."
      : `Answer accepted. Waiting ${prompt.stepMinRemainingSecs || 0}s for the step minimum to finish.`;
  } else if (phase === "penalty") {
    disabledReason = penaltyLeft > 0
      ? `Retry penalty: ${penaltyLeft}s remaining before the replacement step starts.`
      : "Return to Nomore to begin the replacement step.";
  } else if (phase === "wait") {
    disabledReason = fgIneligible
      ? fg.explanation || "Return to Nomore to restart the mandatory wait."
      : `Stay in Nomore for ${prompt.waitRemainingSecs ?? prompt.finalWaitSecs ?? 15}s to unlock Start break.`;
  } else if (phase === "confirm" && fgIneligible) {
    disabledReason = fg.explanation || "Return to Nomore to restart the wait.";
  }

  // Announce phase changes and errors once to screen readers — never announce every countdown tick.
  const phaseAnnouncement =
    phase === "earlyCorrect"
      ? "Correct answer accepted. Waiting for step minimum."
      : phase === "penalty"
        ? prompt.statusNote || "Retry penalty active."
        : phase === "wait"
          ? prompt.statusNote || `All steps complete. Mandatory ${prompt.finalWaitSecs || 15}-second foreground wait started.`
          : phase === "confirm"
            ? "Mandatory wait complete. Start break is now available."
            : phase === "terminal"
              ? prompt.message || "Access request ended."
              : "";

  const canSubmitPuzzle = phase === "puzzle" && !busy && penaltyLeft === 0 && valid;
  const canConfirm = phase === "confirm" && !busy && !fgIneligible;

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      <Dialog.Content
        maxWidth={size === 9 && phase === "puzzle" ? "480px" : size === 6 && phase === "puzzle" ? "420px" : "410px"}
        onEscapeKeyDown={(e) => {
          e.preventDefault();
          close();
        }}
      >
        <Dialog.Title>
          {phase === "terminal"
            ? "Request ended"
            : phase === "wait"
              ? prompt.isFinalWait === false
                ? "Active waiting step"
                : "Mandatory foreground wait"
              : phase === "confirm"
                ? "Confirm timed break"
                : "Request timed access"}
        </Dialog.Title>
        <Dialog.Description
          size="2"
          color="gray"
          style={{ overflowWrap: "anywhere" }}
        >
          {targetLabel} · up to {prompt.minutes} min
          {prompt.profileName ? ` · ${prompt.profileName}` : ""}
          {focusEndLabel
            ? ` · Focus ends ${focusEndLabel}`
            : prompt.continuous
              ? " · Continuous schedule"
              : ""}
        </Dialog.Description>

        {banner}

        {/* Screen-reader status for discrete phase changes only (never ticks). */}
        <span className="sr-only" role="status" aria-live="polite">
          {phaseAnnouncement}
        </span>

        {prompt.count > 0 && phase !== "terminal" && (
          <div className="unlock-progress" aria-label={`Completed ${prompt.solved} of ${prompt.count} steps`}>
            {Array.from({ length: prompt.count }, (_, i) => (
              <div
                key={i}
                className={
                  "unlock-progress-bar" +
                  (i < prompt.solved ? " is-done" : i === prompt.solved && phase === "earlyCorrect" ? " is-locked" : "")
                }
              />
            ))}
          </div>
        )}

        {phase === "terminal" ? (
          <div className="unlock-state-box">
            <p className="unlock-state-message">{prompt.message || "This request has ended. Blocking remains active."}</p>
            <div className="unlock-actions">
              <Button type="button" onClick={close}>
                Back to work
              </Button>
            </div>
          </div>
        ) : phase === "penalty" ? (
          <div className="unlock-state-box">
            <div className="unlock-meta-row">
              <small>
                Step {Math.min(prompt.solved + 1, prompt.count)} of {prompt.count} · Retry {prompt.stepFailures || 1} of {prompt.maxStepFailures || 2}
              </small>
              <span className="unlock-timer">{penaltyLeft}s</span>
            </div>
            <p className="unlock-state-message">
              {prompt.statusNote || "Wait 15 seconds for one final try on this step."}
            </p>
            {disabledReason && <p className="unlock-reason">{disabledReason}</p>}
            {error && <p role="alert">{error}</p>}
            <div className="unlock-actions">
              <Button type="button" onClick={close}>
                Back to work
              </Button>
              <Button type="button" variant="soft" disabled>
                Waiting ({penaltyLeft}s)
              </Button>
            </div>
          </div>
        ) : phase === "wait" ? (
          <div className="unlock-state-box">
            <div className="unlock-meta-row">
              <small>
                {prompt.waitOnly
                  ? "Wait-only reducer · Uninterrupted wait"
                  : prompt.isFinalWait === false
                    ? `Step ${(prompt.stepIndex ?? prompt.solved) + 1} of ${prompt.totalProfileSteps || prompt.count} · Active wait`
                    : `All ${prompt.count} steps complete · Uninterrupted wait`}
              </small>
              <span className="unlock-timer">{prompt.waitRemainingSecs ?? prompt.currentWaitSecs ?? prompt.finalWaitSecs ?? 15}s</span>
            </div>
            <p className="unlock-countdown" aria-hidden="true">
              {prompt.waitRemainingSecs ?? prompt.currentWaitSecs ?? prompt.finalWaitSecs ?? 15}s
            </p>
            <p className="unlock-state-message">
              Keep Nomore in front and uncovered for {prompt.currentWaitSecs ?? prompt.finalWaitSecs ?? 15} seconds. Switching apps, Spaces, or locking restarts {prompt.isFinalWait === false ? "this wait (completed puzzles stay done)." : "the full wait."}
            </p>
            {(() => {
              const note = fgIneligible ? fg.explanation : prompt.statusNote;
              return (
                <>
                  {note && (
                    <p className="unlock-note" role="status">
                      {note}
                    </p>
                  )}
                  {disabledReason && disabledReason !== note && (
                    <p className="unlock-reason">{disabledReason}</p>
                  )}
                </>
              );
            })()}
            {error && <p role="alert">{error}</p>}
            <div className="unlock-actions">
              <Button type="button" onClick={close}>
                Back to work
              </Button>
              <Button type="button" variant="soft" disabled>
                Start break
              </Button>
            </div>
          </div>
        ) : phase === "confirm" ? (
          <div className="unlock-state-box">
            <div className="unlock-meta-row">
              <small>Mandatory wait complete</small>
              <span className="unlock-timer">Expires in {prompt.confirmRemainingSecs || 0}s</span>
            </div>
            <p className="unlock-state-message">
              Choose <strong>Back to work</strong> to keep blocking active, or confirm a fresh <strong>Start break</strong> within {prompt.confirmRemainingSecs || 0} seconds while Nomore stays in front.
              {prompt.minutes ? (
                <>
                  {" "}
                  Break timer ({prompt.minutes} min) starts when you confirm
                  {(() => {
                    const cap = prompt.sessionEnd || sessionEnd;
                    const projected = Math.floor(Date.now() / 1000) + prompt.minutes * 60;
                    const returnAt = cap ? Math.min(cap, projected) : projected;
                    const label = formatClock(returnAt);
                    return label ? ` — blocking resumes at ${label}.` : ".";
                  })()}
                </>
              ) : null}
            </p>
            {disabledReason && <p className="unlock-reason">{disabledReason}</p>}
            {error && <p role="alert">{error}</p>}
            <div className="unlock-actions">
              <Button type="button" onClick={close}>
                Back to work
              </Button>
              <Button
                type="button"
                variant="soft"
                disabled={!canConfirm}
                onKeyDown={(e) => {
                  if (e.repeat) e.preventDefault();
                }}
                onClick={() => {
                  if (canConfirm) {
                    submit({ type: "confirmBreak", requestId: prompt.requestId });
                  }
                }}
              >
                Start break
              </Button>
            </div>
          </div>
        ) : (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              if (canSubmitPuzzle) {
                submit({
                  type: "answer",
                  requestId: prompt.requestId,
                  id: prompt.id,
                  answer: sudoku ? answer : Number(answer),
                });
              }
            }}
          >
            <div className="unlock-meta-row">
              <small>
                Question {prompt.solved + 1} of {prompt.count} ·{" "}
                {sudoku ? sudokuTitle : "Math · Level " + prompt.level}
              </small>
              {isPilot && (
                <span className="unlock-timer">
                  {locked
                    ? `Min ${prompt.stepMinRemainingSecs || 0}s`
                    : `${prompt.stepDeadlineRemainingSecs ?? prompt.stepDeadlineSecs ?? 0}s left`}
                </span>
              )}
            </div>
            {isPilot && !locked && (prompt.stepMinRemainingSecs || 0) > 0 && (
              <p className="unlock-timing-sub">
                Minimum time before advancing: {prompt.stepMinRemainingSecs}s in foreground
              </p>
            )}
            {sudoku ? (
              <>
                <p className="sudoku-help">
                  <span>
                    Use 1–{size} once in each row, column and {boxRows}×{boxCols}{" "}
                    box.
                  </span>
                  {size > 4 && (
                    <span className="sudoku-remaining">
                      {remainingBlanks} {remainingBlanks === 1 ? "blank" : "blanks"} left
                    </span>
                  )}
                </p>
                <div
                  className={"mini-board sudoku-" + size}
                  style={{ "--sudoku-size": size }}
                  role="group"
                  aria-label={sudokuTitle}
                >
                  {prompt.board.map((given, i) => {
                    const row = Math.floor(i / size);
                    const col = i % size;
                    const label =
                      "Row " + (row + 1) + ", column " + (col + 1);
                    const cellAttrs = {
                      "data-box-right":
                        (col + 1) % boxCols === 0 && col + 1 < size
                          ? ""
                          : undefined,
                      "data-box-bottom":
                        (row + 1) % boxRows === 0 && row + 1 < size
                          ? ""
                          : undefined,
                      "data-edge-right": col + 1 === size ? "" : undefined,
                      "data-edge-bottom": row + 1 === size ? "" : undefined,
                      "data-peer": isPeer(focused, i) ? "" : undefined,
                    };
                    if (given)
                      return (
                        <span
                          key={i}
                          aria-label={label + ", given " + given}
                          {...cellAttrs}
                        >
                          {given}
                        </span>
                      );
                    return (
                      <input
                        key={i}
                        aria-label={label}
                        autoFocus={i === prompt.board.indexOf(0)}
                        inputMode="numeric"
                        autoComplete="off"
                        value={answer[i] || ""}
                        readOnly={busy || penaltyLeft > 0 || locked}
                        {...cellAttrs}
                        onFocus={(e) => {
                          setFocused(i);
                          e.target.select();
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "ArrowUp") {
                            e.preventDefault();
                            moveFocus(e.currentTarget.parentElement, i, -1, 0);
                          } else if (e.key === "ArrowDown") {
                            e.preventDefault();
                            moveFocus(e.currentTarget.parentElement, i, 1, 0);
                          } else if (e.key === "ArrowLeft") {
                            e.preventDefault();
                            moveFocus(e.currentTarget.parentElement, i, 0, -1);
                          } else if (e.key === "ArrowRight") {
                            e.preventDefault();
                            moveFocus(e.currentTarget.parentElement, i, 0, 1);
                          }
                        }}
                        onChange={(e) => {
                          if (locked) return;
                          const digit = e.target.value.slice(-1);
                          if (digit && !digitRe.test(digit)) return;
                          const nextAnswer = answer.map((x, j) =>
                            i === j ? Number(digit) : x,
                          );
                          setAnswer(nextAnswer);
                          if (digit) {
                            const next = nextAnswer.findIndex(
                              (v, j) => !v && j > i,
                            );
                            if (next >= 0)
                              e.currentTarget.parentElement.children[
                                next
                              ].focus();
                          }
                        }}
                      />
                    );
                  })}
                </div>
              </>
            ) : (
              <>
                <p
                  aria-live="polite"
                  style={{ fontSize: 30, textAlign: "center", margin: "20px 0" }}
                >
                  {prompt.question}
                </p>
                <TextField.Root
                  autoFocus
                  aria-label="Your answer"
                  placeholder="Whole number"
                  value={answer}
                  onChange={(event) => {
                    if (!locked) setAnswer(event.target.value);
                  }}
                  readOnly={busy || penaltyLeft > 0 || locked}
                />
              </>
            )}
            {!isPilot && penaltyLeft > 0 && (
              <p role="status">Incorrect. Try again in {penaltyLeft}s.</p>
            )}
            {isPilot && prompt.statusNote && (
              <p className="unlock-note">{prompt.statusNote}</p>
            )}
            {disabledReason && <p className="unlock-reason">{disabledReason}</p>}
            {error && <p role="alert">{error}</p>}
            <div className="unlock-actions">
              <Button
                type="button"
                onClick={close}
              >
                Back to work
              </Button>
              <Button
                type="submit"
                variant="soft"
                disabled={!canSubmitPuzzle}
              >
                {locked
                  ? `Waiting (${prompt.stepMinRemainingSecs || 0}s)`
                  : !isPilot && prompt.solved + 1 === prompt.count
                    ? "Start break"
                    : "Next"}
              </Button>
            </div>
          </form>
        )}
      </Dialog.Content>
    </Dialog.Root>
  );
}
