import React from "react";
import { AlertTriangle } from "lucide-react";

const times = (n) => (n === 1 ? "time" : "times");

export function AttemptBanner({ sessionAttempts = 0, todayAttempts = 0, visible = true, compact = false }) {
  if (!visible) return null;
  const hasAttempts = sessionAttempts > 0 || todayAttempts > 0;
  return (
    <div
      className={
        "attempt-banner" +
        (hasAttempts ? " is-warning" : " is-zero") +
        (compact ? " is-compact" : "")
      }
      role="status"
    >
      <AlertTriangle size={15} aria-hidden="true" />
      <span>
        {sessionAttempts === 0 && todayAttempts === 0 ? (
          <>No unlock attempts yet this session or today.</>
        ) : sessionAttempts === 0 ? (
          <>
            No unlock attempts this session yet, and{" "}
            <strong>{todayAttempts}</strong> {times(todayAttempts)} today.
          </>
        ) : (
          <>
            You’ve tried to unlock <strong>{sessionAttempts}</strong>{" "}
            {times(sessionAttempts)} this session and{" "}
            <strong>{todayAttempts}</strong> {times(todayAttempts)} today.
          </>
        )}
      </span>
    </div>
  );
}
