import React, { useState } from "react";
import { Button, IconButton } from "@radix-ui/themes";
import { ArrowUp, ArrowDown, X } from "lucide-react";
import "./lock.css";

export function LockSettings({ rules, act, busy }) {
  const saved = rules.sequence?.length
    ? rules.sequence
    : Array(rules.questions || 3).fill("math");
  const [sequence, setSequence] = useState(saved);
  const [difficulty, setDifficulty] = useState(rules.difficulty);
  const [blanks, setBlanks] = useState(rules.blanks ?? 8);
  const changed =
    sequence.join() !== saved.join() ||
    difficulty !== rules.difficulty ||
    blanks !== (rules.blanks ?? 8);
  function move(i, j) {
    const next = sequence.slice();
    [next[i], next[j]] = [next[j], next[i]];
    setSequence(next);
  }
  return (
    <section className="lock-settings">
      <strong>Unlock sequence</strong>
      <p>
        Complete every step in order for one timed break. Choose up to 10
        puzzles.
      </p>
      <ol>
        {sequence.map((kind, i) => (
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
        ))}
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
      <p>
        Wrong answers cost 15 seconds. During focus, repeat changes that
        replace, reorder or weaken a saved step after 30 minutes.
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
