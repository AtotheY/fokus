import React, { useEffect, useMemo, useRef, useState } from "react";
import { Button, IconButton, TextField } from "@radix-ui/themes";
import {
  ArrowUp,
  ArrowDown,
  Copy,
  GripVertical,
  Plus,
  Trash2,
  AlertTriangle,
  Archive,
  Pencil,
  ShieldCheck,
  ShieldBan,
  Check,
  X,
} from "lucide-react";
import "./lock.css";
import { logDebug } from "./logger";

function formatDuration(secs) {
  if (secs == null) return "—";
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return s === 0 ? `${m}m` : `${m}m ${s}s`;
}

function makeId(prefix = "step") {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

function usageForProfile(rules, profileId) {
  const refs = [];
  for (const ft of rules?.focusTimes || []) {
    for (const a of ft.assignments || []) {
      if (a.profileId === profileId) {
        const g = (rules.groups || []).find((x) => x.id === a.groupId);
        refs.push({
          focusTimeId: ft.id,
          focusTimeName: ft.name,
          groupId: a.groupId,
          groupName: g?.name || `Group ${a.groupId}`,
          enabled: ft.enabled && !ft.paused,
        });
      }
    }
  }
  const manualUses = rules?.manualProfileId === profileId && (rules?.focusUntil > Date.now() / 1000 || Boolean(rules?.pomodoro));
  return { refs, manualUses, count: refs.length + (manualUses ? 1 : 0) };
}

function pendingForProfile(pendingEdits, profileId) {
  return (pendingEdits || []).filter(
    (e) =>
      e.scopeKey === `profile:${profileId}` ||
      (e.affectedRows || []).some(
        (r) => r.currentProfileId === profileId || r.proposedProfileId === profileId,
      ),
  );
}

function stepLabel(step) {
  if (step.kind === "math") return `Math level ${step.level}`;
  if (step.kind === "sudoku") {
    const tier = step.tier === 6 ? "Easy" : step.tier === 10 ? "Hard" : "Medium";
    return `${step.size.replace("x", "×")} ${tier} Sudoku`;
  }
  return `Active wait (${step.durationSecs}s)`;
}

function ProfileEditor({
  initial,
  rules,
  isNew,
  onSave,
  onSaveAsNew,
  onCancel,
  busy,
}) {
  const [draft, setDraft] = useState(() => ({
    id: initial.id || makeId("profile"),
    name: initial.name || "",
    revision: initial.revision || 1,
    mode: initial.mode || "reducer",
    steps: (initial.steps || []).map((s) => ({ ...s })),
    finalWaitSecs: initial.finalWaitSecs ?? null,
    archived: Boolean(initial.archived),
  }));
  const [preview, setPreview] = useState(null);
  const [previewError, setPreviewError] = useState("");
  const [announcement, setAnnouncement] = useState("");
  const [dragIndex, setDragIndex] = useState(null);
  const [dropIndex, setDropIndex] = useState(null);
  const liveRef = useRef(null);

  const usage = useMemo(
    () => (isNew ? { refs: [], manualUses: false, count: 0 } : usageForProfile(rules, draft.id)),
    [isNew, rules, draft.id],
  );

  useEffect(() => {
    let active = true;
    const invoke = window.__TAURI__?.core?.invoke;
    if (!invoke) return () => {};
    const payload = {
      ...draft,
      name: draft.name.trim() || "Untitled profile",
    };
    invoke("focus_request", {
      action: { type: "previewProfile", profile: payload },
    })
      .then((res) => {
        if (!active) return;
        setPreview(res?.preview ?? null);
        setPreviewError("");
      })
      .catch((err) => {
        if (!active) return;
        logDebug("WARN", "blockers.preview", err);
        setPreview(null);
        setPreviewError(String(err));
      });
    return () => {
      active = false;
    };
  }, [JSON.stringify(draft)]);

  const lastIsWait =
    draft.mode === "reducer" &&
    draft.steps.length > 0 &&
    draft.steps[draft.steps.length - 1].kind === "wait";
  const requiredFloor = preview?.requiredFinalWaitSecs ?? (draft.steps.some((s) => s.kind !== "wait") ? 15 : 15);
  const effectiveFinalWait = preview?.finalWaitSecs ?? Math.max(draft.finalWaitSecs || requiredFloor, requiredFloor);

  function announce(msg) {
    setAnnouncement(msg);
  }

  function updateStep(id, patch) {
    setDraft((prev) => ({
      ...prev,
      steps: prev.steps.map((s) => (s.id === id ? { ...s, ...patch } : s)),
    }));
  }

  function moveStep(from, to) {
    if (to < 0 || to >= draft.steps.length || from === to) return;
    setDraft((prev) => {
      const next = prev.steps.slice();
      const [item] = next.splice(from, 1);
      next.splice(to, 0, item);
      announce(`Moved ${stepLabel(item)} to position ${to + 1} of ${next.length}.`);
      return { ...prev, steps: next };
    });
  }

  function duplicateStep(index) {
    if (draft.steps.length >= 10) return;
    setDraft((prev) => {
      const src = prev.steps[index];
      const copy = { ...src, id: makeId("step") };
      const next = prev.steps.slice();
      next.splice(index + 1, 0, copy);
      announce(`Duplicated ${stepLabel(src)} to position ${index + 2}.`);
      return { ...prev, steps: next };
    });
  }

  function removeStep(index) {
    setDraft((prev) => {
      const target = prev.steps[index];
      const next = prev.steps.filter((_, i) => i !== index);
      // Never allow a reducer with zero steps and zero final wait.
      const ensureFinal =
        next.length === 0 && prev.finalWaitSecs == null ? 15 : prev.finalWaitSecs;
      announce(`Removed ${stepLabel(target)}.`);
      return { ...prev, steps: next, finalWaitSecs: ensureFinal };
    });
  }

  function addStep(kind) {
    if (draft.steps.length >= 10) return;
    const item =
      kind === "math"
        ? { id: makeId("step"), kind: "math", level: 5 }
        : kind === "sudoku"
          ? { id: makeId("step"), kind: "sudoku", size: "4x4", tier: 8 }
          : { id: makeId("step"), kind: "wait", durationSecs: 15 };
    setDraft((prev) => ({
      ...prev,
      steps: [...prev.steps, item],
    }));
    announce(`Added ${stepLabel(item)} at position ${draft.steps.length + 1}.`);
  }

  function changeMode(nextMode) {
    setDraft((prev) => {
      if (nextMode === "reducer" && prev.steps.length === 0 && prev.finalWaitSecs == null) {
        return {
          ...prev,
          mode: nextMode,
          steps: [{ id: makeId("step"), kind: "wait", durationSecs: 15 }],
        };
      }
      return { ...prev, mode: nextMode };
    });
  }

  const canSave = draft.name.trim().length > 0 && !previewError && !busy;

  return (
    <div className="blocker-editor" role="region" aria-label="Edit blocker profile">
      <div className="sr-only" aria-live="polite" ref={liveRef}>
        {announcement}
      </div>

      <div className="blocker-editor-head">
        <h3>{isNew ? "Create blocker profile" : `Edit ${initial.name}`}</h3>
        <Button variant="ghost" color="gray" onClick={onCancel} disabled={busy}>
          <X size={15} /> Back to profiles
        </Button>
      </div>

      <div className="blocker-field-row">
        <label className="blocker-field">
          <span>Profile name</span>
          <TextField.Root
            data-guide-target="profile"
            aria-label="Profile name"
            value={draft.name}
            maxLength={60}
            placeholder="e.g. Study break"
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
          />
        </label>

        <fieldset className="blocker-mode-fieldset">
          <legend>Mode</legend>
          <div className="blocker-mode-toggle">
            <button
              type="button"
              className={draft.mode === "reducer" ? "selected" : ""}
              aria-pressed={draft.mode === "reducer"}
              onClick={() => changeMode("reducer")}
            >
              <ShieldCheck size={15} aria-hidden="true" />
              <span>Reducer</span>
            </button>
            <button
              type="button"
              className={draft.mode === "completeBan" ? "selected" : ""}
              aria-pressed={draft.mode === "completeBan"}
              onClick={() => changeMode("completeBan")}
            >
              <ShieldBan size={15} aria-hidden="true" />
              <span>Complete ban</span>
            </button>
          </div>
        </fieldset>
      </div>

      {draft.mode === "completeBan" ? (
        <div className="blocker-ban-note" role="status">
          <strong>Complete ban</strong>
          <p>
            No puzzle, timed exception, extension or whole-session break is offered
            for covered targets while active. Editing and recovery remain available
            through protected-change confirmation.
          </p>
        </div>
      ) : (
        <>
          <div className="blocker-steps-section">
            <div className="blocker-steps-head">
              <strong>Steps ({draft.steps.length}/10 configured)</strong>
              <span className="blocker-steps-hint">
                Drag handles or use Move up / Move down. Every wait restarts if you switch away.
              </span>
            </div>

            <ol className="blocker-step-list">
              {draft.steps.map((step, i) => {
                const info = preview?.steps?.[i];
                const isMergedFinal = Boolean(lastIsWait && i === draft.steps.length - 1);
                return (
                  <li
                    key={step.id}
                    className={
                      "blocker-step-row" +
                      (dragIndex === i ? " dragging" : "") +
                      (dropIndex === i && dragIndex !== i ? " drop-target" : "") +
                      (isMergedFinal ? " merged-final" : "")
                    }
                    draggable
                    onDragStart={(e) => {
                      setDragIndex(i);
                      e.dataTransfer.effectAllowed = "move";
                      e.dataTransfer.setData("text/plain", step.id);
                    }}
                    onDragOver={(e) => {
                      e.preventDefault();
                      setDropIndex(i);
                    }}
                    onDragLeave={() => {
                      if (dropIndex === i) setDropIndex(null);
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      if (dragIndex != null && dragIndex !== i) {
                        moveStep(dragIndex, i);
                      }
                      setDragIndex(null);
                      setDropIndex(null);
                    }}
                    onDragEnd={() => {
                      setDragIndex(null);
                      setDropIndex(null);
                    }}
                  >
                    <span className="blocker-drag-handle" aria-hidden="true" title="Drag to reorder">
                      <GripVertical size={15} />
                    </span>
                    <span className="blocker-step-num">{i + 1}</span>

                    <div className="blocker-step-controls">
                      {step.kind === "math" && (
                        <>
                          <span className="blocker-step-type">Math question</span>
                          <label className="blocker-inline-label">
                            <span>Level</span>
                            <select
                              aria-label={`Step ${i + 1} math level`}
                              value={step.level}
                              onChange={(e) =>
                                updateStep(step.id, { level: Number(e.target.value) })
                              }
                            >
                              {Array.from({ length: 10 }, (_, idx) => (
                                <option key={idx + 1} value={idx + 1}>
                                  {idx + 1}
                                </option>
                              ))}
                            </select>
                          </label>
                        </>
                      )}

                      {step.kind === "sudoku" && (
                        <>
                          <span className="blocker-step-type">Sudoku puzzle</span>
                          <label className="blocker-inline-label">
                            <span>Size</span>
                            <select
                              aria-label={`Step ${i + 1} Sudoku size`}
                              value={step.size}
                              onChange={(e) =>
                                updateStep(step.id, { size: e.target.value })
                              }
                            >
                              <option value="4x4">4×4</option>
                              <option value="6x6">6×6</option>
                              <option value="9x9">9×9</option>
                            </select>
                          </label>
                          <label className="blocker-inline-label">
                            <span>Tier</span>
                            <select
                              aria-label={`Step ${i + 1} Sudoku tier`}
                              value={step.tier}
                              onChange={(e) =>
                                updateStep(step.id, { tier: Number(e.target.value) })
                              }
                            >
                              <option value={6}>Easy</option>
                              <option value={8}>Medium</option>
                              <option value={10}>Hard</option>
                            </select>
                          </label>
                        </>
                      )}

                      {step.kind === "wait" && (
                        <>
                          <span className="blocker-step-type">
                            {isMergedFinal ? "Required final active wait" : "Active waiting time"}
                          </span>
                          <label className="blocker-inline-label">
                            <span>Seconds</span>
                            <input
                              type="number"
                              min={isMergedFinal ? requiredFloor : 1}
                              max={3600}
                              aria-label={`Step ${i + 1} wait seconds`}
                              value={step.durationSecs}
                              onChange={(e) => {
                                const val = Math.max(1, Math.min(3600, Number(e.target.value) || 1));
                                updateStep(step.id, { durationSecs: val });
                              }}
                            />
                          </label>
                          <small className="blocker-wait-note">
                            {isMergedFinal
                              ? `Min ${requiredFloor}s${info?.floorRaised ? ` · raised to ${requiredFloor}s floor` : ""} · losing focus restarts wait`
                              : "Additional wait · losing focus restarts it"}
                          </small>
                        </>
                      )}
                    </div>

                    {info && (
                      <small className="lock-step-timing">
                        {step.kind === "wait"
                          ? `${formatDuration(info.minimumSecs)}`
                          : `${formatDuration(info.minimumSecs)} min · ${formatDuration(info.deadlineSecs)} limit`}
                      </small>
                    )}

                    <div className="blocker-step-actions">
                      <IconButton
                        variant="ghost"
                        aria-label={`Move step ${i + 1} up`}
                        disabled={i === 0}
                        onClick={() => moveStep(i, i - 1)}
                      >
                        <ArrowUp size={15} />
                      </IconButton>
                      <IconButton
                        variant="ghost"
                        aria-label={`Move step ${i + 1} down`}
                        disabled={i === draft.steps.length - 1}
                        onClick={() => moveStep(i, i + 1)}
                      >
                        <ArrowDown size={15} />
                      </IconButton>
                      <IconButton
                        variant="ghost"
                        aria-label={`Duplicate step ${i + 1}`}
                        disabled={draft.steps.length >= 10}
                        onClick={() => duplicateStep(i)}
                      >
                        <Copy size={14} />
                      </IconButton>
                      <IconButton
                        variant="ghost"
                        color="red"
                        aria-label={`Remove step ${i + 1}`}
                        disabled={isMergedFinal && draft.steps.length === 1}
                        title={
                          isMergedFinal && draft.steps.length === 1
                            ? "The required final wait cannot be removed."
                            : `Remove step ${i + 1}`
                        }
                        onClick={() => removeStep(i)}
                      >
                        <Trash2 size={14} />
                      </IconButton>
                    </div>
                  </li>
                );
              })}

              {!lastIsWait && (
                <li className="blocker-step-row required-final-row" aria-label="Required final active wait">
                  <span className="blocker-drag-handle disabled" aria-hidden="true">
                    <GripVertical size={15} />
                  </span>
                  <span className="blocker-step-num">{draft.steps.length + 1}</span>
                  <div className="blocker-step-controls">
                    <span className="blocker-step-type">Required final active wait</span>
                    <label className="blocker-inline-label">
                      <span>Seconds</span>
                      <input
                        type="number"
                        min={requiredFloor}
                        max={3600}
                        aria-label="Required final active wait seconds"
                        value={draft.finalWaitSecs ?? effectiveFinalWait}
                        onChange={(e) => {
                          const val = Math.max(
                            requiredFloor,
                            Math.min(3600, Number(e.target.value) || requiredFloor),
                          );
                          setDraft({ ...draft, finalWaitSecs: val });
                        }}
                      />
                    </label>
                    <small className="blocker-wait-note">
                      Floor {requiredFloor}s (cannot be removed) · losing focus restarts the wait
                    </small>
                  </div>
                  <small className="lock-step-timing">{formatDuration(effectiveFinalWait)}</small>
                </li>
              )}
            </ol>

            <div className="lock-add">
              <Button
                size="1"
                variant="soft"
                disabled={draft.steps.length >= 10}
                onClick={() => addStep("math")}
              >
                <Plus size={13} /> Math question
              </Button>
              <Button
                size="1"
                variant="soft"
                disabled={draft.steps.length >= 10}
                onClick={() => addStep("sudoku")}
              >
                <Plus size={13} /> Sudoku puzzle
              </Button>
              <Button
                size="1"
                variant="soft"
                disabled={draft.steps.length >= 10}
                onClick={() => addStep("wait")}
              >
                <Plus size={13} /> Active waiting time
              </Button>
            </div>
          </div>

          {preview && (
            <div className="lock-preview" role="status">
              <p className="blocker-preview-summary">{preview.summary}</p>
              <div className="lock-preview-grid">
                <div>
                  <b>Estimated minimum</b>
                  <span>{formatDuration(preview.totalMinimumSecs)}</span>
                </div>
                <div>
                  <b>Puzzle deadlines</b>
                  <span>
                    {preview.puzzleDeadlineSecs > 0
                      ? formatDuration(preview.puzzleDeadlineSecs)
                      : "None (wait-only)"}
                  </span>
                </div>
                <div>
                  <b>Required final wait</b>
                  <span>
                    {formatDuration(preview.finalWaitSecs)}
                    {preview.finalWaitMerged ? " (merged)" : ""}
                  </span>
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
        </>
      )}

      {!isNew && usage.count > 0 && (
        <div className="blocker-impact-box" role="note">
          <strong>Shared profile impact</strong>
          <p>
            Saving changes to this profile updates every focus time row and active session using it:
          </p>
          <ul>
            {usage.refs.map((r) => (
              <li key={`${r.focusTimeId}:${r.groupId}`}>
                <span>{r.focusTimeName}</span> · {r.groupName}
                {r.enabled ? " (active schedule)" : " (paused/disabled)"}
              </li>
            ))}
            {usage.manualUses && <li>Current active manual session (pinned to revision)</li>}
          </ul>
        </div>
      )}

      <div className="blocker-editor-footer">
        <Button
          disabled={!canSave}
          onClick={() =>
            onSave({
              ...draft,
              name: draft.name.trim(),
            })
          }
        >
          <Check size={15} /> {isNew ? "Create profile" : "Save profile"}
        </Button>
        {!isNew && usage.count > 0 && (
          <Button
            variant="soft"
            disabled={!canSave}
            onClick={() =>
              onSaveAsNew({
                ...draft,
                id: makeId("profile"),
                name: `${draft.name.trim()} (copy)`.slice(0, 60),
                revision: 1,
                archived: false,
              })
            }
          >
            <Copy size={14} /> Save as new profile
          </Button>
        )}
        <Button variant="ghost" color="gray" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
      </div>
    </div>
  );
}

export function BlockerProfiles({
  rules,
  profilePreviews,
  pendingEdits,
  act,
  busy,
  compact = false,
}) {
  const profiles = rules?.profiles || [];
  const [editing, setEditing] = useState(null); // null | { profile, isNew }
  const [showArchived, setShowArchived] = useState(false);
  const [localError, setLocalError] = useState("");

  const visibleProfiles = profiles.filter((p) => showArchived || !p.archived);

  async function saveProfile(profile, isNew) {
    setLocalError("");
    const result = await act(
      { type: "profileSave", profile },
      isNew ? `Created ${profile.name}.` : `Saved ${profile.name}.`,
    );
    if (result !== false) {
      setEditing(null);
    }
  }

  async function duplicateProfile(p) {
    setLocalError("");
    const newId = makeId("profile");
    const newName = `${p.name} copy`.slice(0, 60);
    await act(
      { type: "profileDuplicate", sourceId: p.id, newId, newName },
      `Duplicated ${p.name}.`,
    );
  }

  async function archiveProfile(p, archived) {
    setLocalError("");
    await act(
      { type: "profileArchive", id: p.id, archived },
      archived ? `Archived ${p.name}.` : `Restored ${p.name}.`,
    );
  }

  async function deleteProfile(p) {
    setLocalError("");
    const usage = usageForProfile(rules, p.id);
    if (usage.count > 0) {
      const names = usage.refs.map((r) => `${r.focusTimeName} (${r.groupName})`).join(", ");
      setLocalError(
        `Cannot delete ${p.name} while it is used by ${names || "an active session"}. Reassign or remove those references first.`,
      );
      return;
    }
    await act({ type: "profileDelete", id: p.id }, `Deleted ${p.name}.`);
  }

  if (editing) {
    return (
      <ProfileEditor
        initial={editing.profile}
        rules={rules}
        isNew={editing.isNew}
        busy={busy}
        onCancel={() => setEditing(null)}
        onSave={(p) => saveProfile(p, editing.isNew)}
        onSaveAsNew={(p) => saveProfile(p, true)}
      />
    );
  }

  return (
    <section className={"blockers-page" + (compact ? " compact" : "")}>
      {!compact && (
        <header className="page-intro">
          <h1>Blockers</h1>
          <p className="intro-quote">
            Many blockers ask you to give up access completely. We recommend starting
            with a little friction. A puzzle or a short, focused wait gives you time
            to decide whether you still want to open the site. Choose Complete ban
            when you need uninterrupted time.
          </p>
        </header>
      )}

      <div className="blockers-toolbar">
        <Button
          data-guide-target="profile"
          disabled={busy}
          onClick={() =>
            setEditing({
              isNew: true,
              profile: {
                id: makeId("profile"),
                name: "",
                revision: 1,
                mode: "reducer",
                steps: [{ id: makeId("step"), kind: "wait", durationSecs: 15 }],
                finalWaitSecs: null,
                archived: false,
              },
            })
          }
        >
          <Plus size={15} /> Create profile
        </Button>
        {profiles.some((p) => p.archived) && (
          <Button
            variant="soft"
            color="gray"
            onClick={() => setShowArchived((v) => !v)}
          >
            {showArchived ? "Hide archived" : "Show archived"}
          </Button>
        )}
        <span className="blocker-strict-note">
          Strict mode stays separate under Settings and protects rules and sessions.
        </span>
      </div>

      {localError && (
        <p className="lock-preview-warning" role="alert">
          <AlertTriangle size={14} aria-hidden="true" />
          <span>{localError}</span>
        </p>
      )}

      <div className="blocker-list">
        {visibleProfiles.length === 0 ? (
          <div className="panel blocker-empty">
            <p>No blocker profiles yet. Create a Reducer or Complete ban profile to get started.</p>
          </div>
        ) : (
          visibleProfiles.map((p) => {
            const pv = profilePreviews?.[p.id];
            const usage = usageForProfile(rules, p.id);
            const pending = pendingForProfile(pendingEdits, p.id);
            const isBan = p.mode === "completeBan";
            return (
              <article
                key={p.id}
                className={"panel blocker-card" + (p.archived ? " archived" : "")}
              >
                <div className="blocker-card-main">
                  <div className="blocker-card-title">
                    {isBan ? (
                      <ShieldBan size={16} aria-hidden="true" />
                    ) : (
                      <ShieldCheck size={16} aria-hidden="true" />
                    )}
                    <strong>{p.name}</strong>
                    <span className={"blocker-badge " + (isBan ? "ban" : "reducer")}>
                      {isBan ? "Complete ban" : "Reducer"}
                    </span>
                    {p.archived && <span className="blocker-badge archived">Archived</span>}
                    {pending.length > 0 && (
                      <span className="blocker-badge pending">
                        {pending.length} pending change{pending.length === 1 ? "" : "s"}
                      </span>
                    )}
                  </div>
                  <p className="blocker-card-summary">
                    {pv?.summary || (isBan ? "Complete ban" : "Reducer profile")}
                  </p>
                  <div className="blocker-card-meta">
                    {!isBan && pv && (
                      <span>Min {formatDuration(pv.totalMinimumSecs)}</span>
                    )}
                    <span>
                      Used in {usage.count} {usage.count === 1 ? "assignment" : "assignments"}
                    </span>
                    <span>Rev {p.revision}</span>
                  </div>
                </div>
                <div className="blocker-card-actions">
                  <Button
                    size="1"
                    variant="soft"
                    disabled={busy}
                    onClick={() => setEditing({ isNew: false, profile: p })}
                  >
                    <Pencil size={13} /> Edit
                  </Button>
                  <IconButton
                    variant="ghost"
                    aria-label={`Duplicate ${p.name}`}
                    disabled={busy}
                    onClick={() => duplicateProfile(p)}
                  >
                    <Copy size={14} />
                  </IconButton>
                  <IconButton
                    variant="ghost"
                    aria-label={p.archived ? `Restore ${p.name}` : `Archive ${p.name}`}
                    disabled={busy}
                    onClick={() => archiveProfile(p, !p.archived)}
                  >
                    <Archive size={14} />
                  </IconButton>
                  <IconButton
                    variant="ghost"
                    color="red"
                    aria-label={`Delete ${p.name}`}
                    disabled={busy}
                    onClick={() => deleteProfile(p)}
                  >
                    <Trash2 size={14} />
                  </IconButton>
                </div>
              </article>
            );
          })
        )}
      </div>
    </section>
  );
}
