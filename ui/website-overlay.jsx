import React, { useEffect, useState } from "react";
import { Clock3, Shield } from "lucide-react";
import { AttemptBanner } from "./attempt-banner";
import { invoke } from "./settings";
import "./website-overlay.css";

export function WebsiteOverlay() {
  const [page, setPage] = useState(window.nomoreWebsiteOverlay);
  const [error, setError] = useState("");
  useEffect(() => {
    const update = () => {
      setPage(window.nomoreWebsiteOverlay);
      setError("");
    };
    window.addEventListener("nomore-website-overlay", update);
    return () => window.removeEventListener("nomore-website-overlay", update);
  }, []);
  const isCompleteBan = page.reason === "completeBan";
  const isDailyExhausted = page.reason === "dailyLimitExhausted";
  const hideUnlock = isCompleteBan || isDailyExhausted;
  const endTs = page.nextRuleChange || page.sessionEnd;
  const end = endTs
    ? new Date(endTs * 1000).toLocaleTimeString(undefined, {
        hour: "numeric", minute: "2-digit",
      })
    : null;
  const badgeText = isDailyExhausted
    ? "Daily limit reached · resets at midnight"
    : page.continuous && !end
      ? "Protected continuously"
      : end
        ? isCompleteBan
          ? `Next change at ${end}`
          : `Focus ends at ${end}`
        : "Focus protection active";
  return (
    <main className="website-cover" aria-labelledby="website-cover-title">
      <div className="website-cover-time"><Clock3 size={15} /> {badgeText}</div>
      <div className="website-cover-copy">
        <div className="website-cover-icon" aria-hidden="true"><Shield size={24} /></div>
        <h1 id="website-cover-title">
          {isDailyExhausted
            ? `${page.host} limit reached`
            : `${page.host} can wait`}
        </h1>
        <p>
          {isDailyExhausted
            ? "You’ve used today’s allowance. Close this tab or return at midnight."
            : isCompleteBan
              ? `${page.profileName || "Complete ban"} is active. No unlock or timed break is offered.`
              : "Close this tab or switch tabs to keep going."}
        </p>
        {!hideUnlock && (
          <AttemptBanner
            sessionAttempts={page.sessionAttempts ?? 0}
            todayAttempts={page.todayAttempts ?? 0}
            visible={page.showAttemptWarnings !== false && (page.sessionAttempts > 0 || page.todayAttempts > 0)}
          />
        )}
      </div>
      <div className="website-cover-actions">
        <div className="website-cover-buttons">
          <button
            type="button"
            className="website-cover-close"
            onClick={() => invoke("close_blocked_tab").catch((error) => setError(String(error)))}
          >
            Close tab
          </button>
          {!hideUnlock && (
            <button
              type="button"
              className="website-cover-request"
              onClick={() => invoke("request_website_break").catch((error) => setError(String(error)))}
            >
              Request access
            </button>
          )}
        </div>
        {error && <p role="alert">{error}</p>}
      </div>
    </main>
  );
}
