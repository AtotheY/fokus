import React, { useEffect, useState } from "react";
import { Button, Dialog, TextField } from "@radix-ui/themes";

export function Unlock({ prompt, close, submit, busy, error }) {
  const sudoku = prompt.kind === "sudoku";
  const [answer, setAnswer] = useState(sudoku ? prompt.board : "");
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
  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open && !busy) close();
      }}
    >
      <Dialog.Content maxWidth="390px">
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
            {sudoku ? "Mini Sudoku" : "Math · Level " + prompt.level}
          </small>
          {sudoku ? (
            <>
              <p style={{ fontSize: 13 }}>
                Use 1–4 once in each row, column and 2×2 box.
              </p>
              <div className="mini-board" role="group" aria-label="Mini Sudoku">
                {prompt.board.map((given, i) => {
                  const label =
                    "Row " +
                    (Math.floor(i / 4) + 1) +
                    ", column " +
                    ((i % 4) + 1);
                  if (given)
                    return (
                      <span key={i} aria-label={label + ", given " + given}>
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
                      onFocus={(e) => e.target.select()}
                      onChange={(e) => {
                        const digit = e.target.value.slice(-1);
                        if (digit && !/^[1-4]$/.test(digit)) return;
                        setAnswer(
                          answer.map((x, j) => (i === j ? Number(digit) : x)),
                        );
                        if (digit) {
                          const next = answer.findIndex((v, j) => !v && j > i);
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
