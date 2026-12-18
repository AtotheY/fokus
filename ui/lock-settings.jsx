import React, { useEffect, useState } from "react";
import { Button, IconButton } from "@radix-ui/themes";
import { ArrowUp, ArrowDown, X, AlertTriangle } from "lucide-react";
import { BlockerProfiles } from "./blockers";
import "./lock.css";

function formatDuration(secs) {
  if (secs == null) return "—";
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return s === 0 ? `${m}m` : `${m}m ${s}s`;
}

export function LockSettings({ rules, profilePreviews, pendingEdits, act, busy }) {
  if (Array.isArray(rules?.profiles) && rules.profiles.length > 0) {
    return (
      <BlockerProfiles
        rules={rules}
        profilePreviews={profilePreviews}
        pendingEdits={pendingEdits}
        act={act}
        busy={busy}
        compact
      />
    );
  }
  const saved = rules.sequence?.length
    ? rules.sequence
    : Array(rules.questions || 3).fill("math");
  const [sequence, setSequence] = useState(saved);
  const [difficulty, setDifficulty] = useState(rules.difficulty);
  const [blanks, setBlanks] = useState(rules.blanks ?? 8);
  const [preview, setPreview] = useState(null);
  const [previewError, setPreviewError] = useState("");
  const changed =
    sequence.join() !== saved.join() ||
    difficulty !== rules.difficulty ||
    blanks !== (rules.blanks ?? 8);

  useEffect(() => {
    let active = true;
    const invoke = window.__TAURI__?.core?.invoke;
    if (!invoke) return () => {};
    invoke("focus_request", {
      action: { type: "previewLock", sequence, difficulty, blanks },
    })
      .then((res) => {
        if (!active) return;
        setPreview(res?.preview ?? null);
        setPreviewError("");
      })
      .catch((error) => {
        if (!active) return;
        setPreview(null);
        setPreviewError(String(error));
      });
    return () => {
      active = false;
    };
  }, [sequence.join(","), difficulty, blanks]);

  function move(i, j) {
    const next = sequence.slice();
    [next[i], next[j]] = [next[j], next[i]];
    setSequence(next);
  }
  const isSuggested = sequence.length === 1 && sequence[0] === "sudoku" && blanks === 8;

  return (
    <section className="lock-settings">
      <strong>Unlock sequence</strong>
      <p>
        Complete every step in order, then finish the mandatory foreground wait
        for one timed break. Choose up to 10 puzzles.
      </p>
      <ol>
        {sequence.map((kind, i) => {
          const stepInfo = preview?.steps?.[i];
          return (
            <li key={i}>
              <span>{i + 1}</span>
              <select
                aria-label={`Step ${i + 1}`}
                value={kind}
                onChange={(e) =>
                  setSequence(
                    sequence.map((v, j) => (j === i ? e.target.value : v)),
                  )
                }
              >
                <option value="math">Math</option>
                <option value="sudoku">Mini Sudoku (4×4)</option>
                <option value="sudoku6">Sudoku (6×6)</option>
                <option value="sudoku9">Classic Sudoku (9×9)</option>
              </select>
              {stepInfo && (
                <small className="lock-step-timing">
                  {stepInfo.level ? `Lv ${stepInfo.level} · ` : ""}
                  {formatDuration(stepInfo.minimumSecs)}–
                  {formatDuration(stepInfo.deadlineSecs)}
                </small>
              )}
              <IconButton
                variant="ghost"
                aria-label={`Move step ${i + 1} up`}
                disabled={!i}
                onClick={() => move(i, i - 1)}
              >
                <ArrowUp size={15} />
              </IconButton>
              <IconButton
                variant="ghost"
                aria-label={`Move step ${i + 1} down`}
                disabled={i === sequence.length - 1}
                onClick={() => move(i, i + 1)}
              >
                <ArrowDown size={15} />
              </IconButton>
              <IconButton
                variant="ghost"
                aria-label={`Remove step ${i + 1}`}
                disabled={sequence.length === 1}
                onClick={() => setSequence(sequence.filter((_, j) => j !== i))}
              >
                <X size={15} />
              </IconButton>
            </li>
          );
        })}
      </ol>
      <div className="lock-add">
        <Button
          size="1"
          variant="soft"
          disabled={sequence.length >= 10}
          onClick={() => setSequence([...sequence, "math"])}
        >
          Add math
        </Button>
        <Button
          size="1"
          variant="soft"
          disabled={sequence.length >= 10}
          onClick={() => setSequence([...sequence, "sudoku"])}
        >
          Add Sudoku
        </Button>
        <Button
          size="1"
          variant="soft"
          disabled={sequence.length >= 10}
          onClick={() => setSequence([...sequence, "sudoku6"])}
        >
          Add 6×6 Sudoku
        </Button>
        <Button
          size="1"
          variant="soft"
          disabled={sequence.length >= 10}
          onClick={() => setSequence([...sequence, "sudoku9"])}
        >
          Add 9×9 Sudoku
        </Button>
        {!isSuggested && (
          <Button
            size="1"
            variant="outline"
            color="gray"
            onClick={() => {
              setSequence(["sudoku"]);
              setBlanks(8);
            }}
          >
            Suggested (1 medium 4×4)
          </Button>
        )}
      </div>
      {sequence.includes("math") && (
        <label>
          Math starting level
          <select
            value={difficulty}
            onChange={(e) => setDifficulty(Number(e.target.value))}
          >
            {Array.from({ length: 10 }, (_, i) => (
              <option key={i} value={i + 1}>
                {i + 1}
              </option>
            ))}
          </select>
        </label>
      )}
      {sequence.some((k) => k.startsWith("sudoku")) && (
        <label>
          Sudoku blanks
          <select
            value={blanks}
            onChange={(e) => setBlanks(Number(e.target.value))}
          >
            {[
              { tier: 6, name: "Light", counts: { sudoku: "6 of 16", sudoku6: "16 of 36", sudoku9: "38 of 81" } },
              { tier: 8, name: "Standard", counts: { sudoku: "8 of 16", sudoku6: "20 of 36", sudoku9: "46 of 81" } },
              { tier: 10, name: "Hard", counts: { sudoku: "10 of 16", sudoku6: "24 of 36", sudoku9: "54 of 81" } },
            ].map(({ tier, name, counts }) => {
              const active = ["sudoku", "sudoku6", "sudoku9"].filter((k) =>
                sequence.includes(k),
              );
              const detail =
                active.length === 1
                  ? counts[active[0]]
                  : active.map((k) => counts[k].split(" ")[0]).join(" / ") + " blanks";
              return (
                <option key={tier} value={tier}>
                  {name} · {detail}
                </option>
              );
            })}
          </select>
        </label>
      )}
      {preview && (
        <div className="lock-preview" role="status">
          <div className="lock-preview-grid">
            <div>
              <b>Estimated minimum</b>
              <span>{formatDuration(preview.totalMinimumSecs)}</span>
            </div>
            <div>
              <b>Puzzle time range</b>
              <span>
                {formatDuration(preview.puzzleMinimumSecs)}–
                {formatDuration(preview.puzzleDeadlineSecs)}
              </span>
            </div>
            <div>
              <b>Mandatory final wait</b>
              <span>{formatDuration(preview.finalWaitSecs)}</span>
            </div>
          </div>
          {preview.longSequenceWarning && (
            <p className="lock-preview-warning">
              <AlertTriangle size={14} aria-hidden="true" />
              <span>{preview.longSequenceWarning}</span>
            </p>
          )}
        </div>
      )}
      {previewError && (
        <p className="lock-preview-warning" role="alert">
          <AlertTriangle size={14} aria-hidden="true" />
          <span>{previewError}</span>
        </p>
      )}
      <p>
        Each puzzle has a minimum time before advancing and a solve deadline.
        Wrong answers or timeouts cost 15 seconds; two failures on one step end
        the request. During focus, repeat changes that replace, reorder or
        weaken a saved step after 30 minutes.
      </p>
      <Button
        disabled={busy || !changed}
        onClick={() =>
          act(
            { type: "lock", sequence, difficulty, blanks },
            "Unlock sequence saved.",
          )
        }
      >
        Save sequence
      </Button>
    </section>
  );
}
