import React, { useEffect, useState } from "react";
import { Button, Dialog, TextField } from "@radix-ui/themes";

export function Unlock({ prompt, close, submit, busy, error }) {
  const sudoku =
    prompt.kind === "sudoku" ||
    prompt.kind === "sudoku6" ||
    prompt.kind === "sudoku9";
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
  const [left, setLeft] = useState(prompt.wait);
  useEffect(() => {
    const end = Date.now() + prompt.wait * 1000;
    let timer;
    function tick() {
      const remaining = Math.max(0, Math.ceil((end - Date.now()) / 1000));
      setLeft(remaining);
      if (remaining) timer = setTimeout(tick, 1000);
    }
    tick();
    return () => clearTimeout(timer);
  }, [prompt]);
  const valid = sudoku
    ? answer.every(Boolean)
    : /^-?\d+$/.test(answer.trim()) && Number.isSafeInteger(Number(answer));
  const remaining = sudoku ? answer.filter((v) => !v).length : 0;
  const digitRe = new RegExp("^[1-" + size + "]$");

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

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open && !busy) close();
      }}
    >
      <Dialog.Content
        maxWidth={size === 9 ? "480px" : size === 6 ? "420px" : "390px"}
      >
        <Dialog.Title>Take a deliberate break</Dialog.Title>
        <Dialog.Description
          size="2"
          color="gray"
          style={{ overflowWrap: "anywhere" }}
        >
          {prompt.target.replace(/^app:/, "")} · up to {prompt.minutes} min
        </Dialog.Description>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (!busy && !left && valid)
              submit({
                type: "answer",
                id: prompt.id,
                answer: sudoku ? answer : Number(answer),
              });
          }}
        >
          <div style={{ display: "flex", gap: 6, margin: "22px 0 12px" }}>
            {Array.from({ length: prompt.count }, (_, i) => (
              <div
                key={i}
                style={{
                  height: 4,
                  flex: 1,
                  borderRadius: 2,
                  background:
                    i < prompt.solved ? "var(--green-9)" : "var(--gray-5)",
                }}
              />
            ))}
          </div>
          <small>
            Question {prompt.solved + 1} of {prompt.count} ·{" "}
            {sudoku ? sudokuTitle : "Math · Level " + prompt.level}
          </small>
          {sudoku ? (
            <>
              <p className="sudoku-help">
                <span>
                  Use 1–{size} once in each row, column and {boxRows}×{boxCols}{" "}
                  box.
                </span>
                {size > 4 && (
                  <span className="sudoku-remaining">
                    {remaining} {remaining === 1 ? "blank" : "blanks"} left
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
                      readOnly={busy || left > 0}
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
                style={{ fontSize: 30, textAlign: "center", margin: "24px 0" }}
              >
                {prompt.question}
              </p>
              <TextField.Root
                autoFocus
                aria-label="Your answer"
                placeholder="Whole number"
                value={answer}
                onChange={(event) => setAnswer(event.target.value)}
                readOnly={busy || left > 0}
              />
            </>
          )}
          {left > 0 && <p role="status">Incorrect. Try again in {left}s.</p>}
          {error && <p role="alert">{error}</p>}
          <div
            style={{
              display: "flex",
              justifyContent: "space-between",
              marginTop: 20,
            }}
          >
            <Button
              type="button"
              variant="soft"
              disabled={busy}
              onClick={close}
            >
              Back to work
            </Button>
            <Button type="submit" disabled={!valid || busy || left > 0}>
              {prompt.solved + 1 === prompt.count ? "Start break" : "Next"}
            </Button>
          </div>
        </form>
      </Dialog.Content>
    </Dialog.Root>
  );
}
