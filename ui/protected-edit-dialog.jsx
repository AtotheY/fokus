import React, { useEffect, useRef } from "react";
import { Button, Dialog } from "@radix-ui/themes";
import { AlertTriangle, Check, Clock3, ShieldCheck, X } from "lucide-react";

function formatLocalDateTime(ts) {
  if (!ts) return "—";
  const d = new Date(ts * 1000);
  const now = new Date();
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  if (sameDay) {
    return new Intl.DateTimeFormat(undefined, {
      hour: "numeric",
      minute: "2-digit",
    }).format(d);
  }
  return new Intl.DateTimeFormat(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  }).format(d);
}

function formatRemaining(secs) {
  const s = Math.max(0, Math.floor(secs || 0));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.ceil(s / 60)} min`;
  const h = Math.floor(s / 3600);
  const m = Math.ceil((s % 3600) / 60);
  return m === 0 ? `${h}h` : `${h}h ${m}m`;
}

export function ProtectedEditDialog({ prompt, busy, onChoice }) {
  const cancelBtnRef = useRef(null);

  useEffect(() => {
    // Guarantee initial keyboard focus lands on "Cancel and keep current limits".
    const id = requestAnimationFrame(() => {
      cancelBtnRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [prompt?.draftId]);

  if (!prompt) return null;

  const isStrict = prompt.currentProtection === "strict";
  const isContinuous = Boolean(prompt.continuous);
  const countdownLabel = isStrict ? "24-hour" : "30-minute";
  const reviewAtLabel = formatLocalDateTime(prompt.earliestReviewAt);
  const blockEndLabel = formatLocalDateTime(prompt.blockEndsAt);
  const allInactiveLabel = formatLocalDateTime(prompt.allInactiveAt);
  const showWaitOption = !isContinuous && (prompt.choices || []).includes("waitUntilEnd");

  return (
    <Dialog.Root
      open
      onOpenChange={(open) => {
        if (!open) onChoice(prompt.draftId, "cancel");
      }}
    >
      <Dialog.Content
        className="protected-edit-dialog"
        maxWidth="480px"
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          cancelBtnRef.current?.focus();
        }}
        onEscapeKeyDown={(e) => {
          e.preventDefault();
          onChoice(prompt.draftId, "cancel");
        }}
      >
        <Dialog.Title>{prompt.title || "When would you like to change this limit?"}</Dialog.Title>
        <Dialog.Description size="2" className="protected-edit-summary">
          {prompt.summary}
        </Dialog.Description>

        <div className="protected-edit-diff" role="status">
          <div>
            <span>Current</span>
            <strong>{prompt.currentLabel}</strong>
          </div>
          <div>
            <span>Proposed</span>
            <strong>{prompt.proposedLabel}</strong>
          </div>
          <div>
            <span>Protection</span>
            <strong>{isStrict ? "Strict (24h review)" : "Normal (30m review)"}</strong>
          </div>
        </div>

        <p className="protected-edit-copy">
          {isContinuous ? (
            <>
              This schedule runs continuously. You can start a {countdownLabel}{" "}
              countdown to review this change (at {reviewAtLabel}), or keep your
              current limits.
            </>
          ) : (
            <>
              You can wait until {blockEndLabel} to review this change, or start a{" "}
              {countdownLabel} countdown and review it at {reviewAtLabel}. Your
              current limits stay in place until you confirm the change or this
              block ends.
            </>
          )}
        </p>

        {Array.isArray(prompt.affectedRows) && prompt.affectedRows.length > 0 && (
          <div className="protected-edit-affected">
            <strong>Affected active assignments ({prompt.affectedRows.length})</strong>
            <ul>
              {prompt.affectedRows.map((row) => (
                <li key={`${row.focusTimeId}:${row.groupId}`}>
                  <span>{row.focusTimeName}</span> · {row.groupName} ({row.currentProfileName}
                  {row.proposedProfileName ? ` → ${row.proposedProfileName}` : ""})
                </li>
              ))}
            </ul>
            {prompt.allInactiveAt && prompt.affectedRows.length > 1 && (
              <small>Next gap for all affected rows together: {allInactiveLabel}</small>
            )}
          </div>
        )}

        <div className="protected-edit-actions">
          <button
            ref={cancelBtnRef}
            type="button"
            className="protected-cancel-primary"
            disabled={busy}
            onClick={() => onChoice(prompt.draftId, "cancel")}
          >
            Cancel and keep current limits
          </button>

          <div
            className={
              "protected-secondary-row" + (showWaitOption ? " two-col" : " one-col")
            }
          >
            {showWaitOption && (
              <button
                type="button"
                className="protected-secondary-btn"
                disabled={busy}
                onClick={() => onChoice(prompt.draftId, "waitUntilEnd")}
              >
                Wait until {blockEndLabel}
              </button>
            )}
            <button
              type="button"
              className="protected-secondary-btn"
              disabled={busy}
              onClick={() => onChoice(prompt.draftId, "startCountdown")}
            >
              Start {countdownLabel} countdown
            </button>
          </div>
        </div>
      </Dialog.Content>
    </Dialog.Root>
  );
}

export function PendingEditsPanel({ edits, busy, onConfirm, onCancel }) {
  if (!Array.isArray(edits) || edits.length === 0) return null;

  return (
    <section className="pending-edits-panel" aria-label="Pending changes">
      <div className="pending-edits-head">
        <Clock3 size={15} aria-hidden="true" />
        <strong>Pending changes ({edits.length})</strong>
        <span>Changes never apply automatically.</span>
      </div>
      <div className="pending-edits-list">
        {edits.map((edit) => {
          const state = edit.state || "waiting";
          const isReady = state === "ready" && edit.canReviewNow;
          const isProblem = state === "expired" || state === "stale" || state === "clockRollback";
          return (
            <article key={edit.id} className={"pending-edit-card " + state}>
              <div className="pending-edit-main">
                <div className="pending-edit-title">
                  <strong>{edit.summary}</strong>
                  <span className={"pending-state-badge " + state}>
                    {state === "ready"
                      ? "Ready to review"
                      : state === "waiting"
                        ? `Waiting · ${formatRemaining(edit.remainingSecs)}`
                        : state === "expired"
                          ? "Confirmation expired"
                          : state === "stale"
                            ? "Rule changed (stale)"
                            : "Clock change detected"}
                  </span>
                </div>
                <p className="pending-edit-meta">
                  <span>
                    {edit.currentLabel} → {edit.proposedLabel}
                  </span>
                  {edit.reviewAt && (
                    <span>Review at {formatLocalDateTime(edit.reviewAt)}</span>
                  )}
                  {edit.earlierOptionAt && (
                    <span>Earlier gap at {formatLocalDateTime(edit.earlierOptionAt)}</span>
                  )}
                  {edit.confirmExpiresAt && state === "ready" && (
                    <span>Expires {formatLocalDateTime(edit.confirmExpiresAt)}</span>
                  )}
                </p>
                {isProblem && (
                  <p className="pending-edit-warn" role="status">
                    <AlertTriangle size={13} aria-hidden="true" />
                    <span>
                      {state === "expired"
                        ? "Missed the confirmation window. Cancel this draft and recheck protection."
                        : state === "stale"
                          ? "The underlying rule changed. Cancel this draft and review your latest settings."
                          : "Clock rollback detected. Current limits remain active."}
                    </span>
                  </p>
                )}
              </div>
              <div className="pending-edit-actions">
                {isReady && (
                  <Button
                    size="1"
                    disabled={busy}
                    onClick={() => onConfirm(edit.id)}
                  >
                    <Check size={13} /> Review and apply
                  </Button>
                )}
                <Button
                  size="1"
                  variant="outline"
                  color="gray"
                  disabled={busy}
                  onClick={() => onCancel(edit.id)}
                >
                  <X size={13} /> Cancel pending change
                </Button>
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
}
