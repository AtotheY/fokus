import React, { useEffect, useState } from "react";
import { Button, Dialog, Switch } from "@radix-ui/themes";
import { Download, Eye, FileText, Trash2 } from "lucide-react";
import { invoke, Row } from "./settings";

export const METRIC_GROUPS = [
  {
    id: "appUsage",
    title: "App usage",
    items: [
      {
        key: "appUsage",
        label: "Foreground app usage",
        description: "Counts foreground visits and estimates time in apps from your Groups and enabled Daily limits while Nomore is running. Stores app totals and hourly visit counts on this Mac for up to 28 days.",
        effect: "Shows the time map, app ranking, and protection comparison. Exports include comparison totals without app names, identifiers, or hours.",
      },
    ],
  },
  {
    id: "patterns",
    title: "Break & session patterns",
    note: null,
    items: [
      {
        key: "quickReturns",
        label: "Quick returns",
        description:
          "Counts requests started within 5 minutes of a previous break ending (for example: \"1 quick return\") and stores the last break-end timestamp locally.",
        effect:
          "UI effect: Shows \"Your previous break ended X min ago\" in the break dialog. Turning this off removes the reminder and stops storing the break-end timestamp.",
      },
      {
        key: "earlySessionEnds",
        label: "Early session ends",
        description:
          "Counts focus or Pomodoro sessions ended before their scheduled end time (for example: \"1 early session end\").",
        effect: "Shown in the Focus interruptions summary.",
      },
      {
        key: "disabledLimits",
        label: "Disabled limits",
        description:
          "Counts when Strict mode, working hours, a group, or a blocked item is turned off or removed (for example: \"1 limit disabled\").",
        effect: "Shown in the Focus interruptions summary.",
      },
    ],
  },
  {
    id: "unlocks",
    title: "Unlock attempts & outcomes",
    note: null,
    items: [
      {
        key: "attempts",
        label: "Unlock attempts",
        description:
          "Counts each accepted unlock request (for example: \"2 attempts today\").",
        effect:
          "UI effect: Shows session and daily attempt warnings on blocked screens and challenges (when warnings are on) and the Attempts column in the 7-day summary.",
      },
      {
        key: "grants",
        label: "Grants",
        description: "Counts completed breaks (for example: \"1 grant today\").",
        effect: "UI effect: Shows the Grants column in the 7-day summary.",
      },
      {
        key: "grantedSeconds",
        label: "Access granted seconds",
        description:
          "Sums actual break seconds granted after session-end clipping (for example: \"5m access granted\"), never screen time.",
        effect:
          "UI effect: Shows the Access granted column in the 7-day summary.",
      },
      {
        key: "cancellations",
        label: "Explicit cancellations",
        description:
          "Counts requests cancelled with Back to work, Escape, or closing the challenge window (for example: \"3 cancellations\").",
        effect: "UI effect: Included in exports only.",
      },
      {
        key: "failures",
        label: "Failed unlock attempts",
        description:
          "Counts requests ended after two wrong answers or timeouts on one step (for example: \"1 failure\").",
        effect: "UI effect: Included in exports only.",
      },
      {
        key: "expirations",
        label: "Expired requests",
        description:
          "Counts requests that expired before confirmation or at a session boundary (for example: \"1 expiration\").",
        effect: "UI effect: Included in exports only.",
      },
      {
        key: "interruptions",
        label: "Interrupted or unknown outcomes",
        description:
          "Counts requests interrupted by a helper restart or rule change (for example: \"1 interruption\").",
        effect: "UI effect: Included in exports only.",
      },
    ],
  },
  {
    id: "puzzles",
    title: "Puzzles",
    note: "Dependency note: Puzzle outcomes, puzzle solve times, and puzzle difficulty breakdowns are independent switches — turning on one never enables another. Puzzle difficulty breakdowns only record per-level or per-size buckets when Puzzle outcomes or Puzzle solve times (or both) are also enabled.",
    items: [
      {
        key: "puzzleOutcomes",
        label: "Puzzle outcomes",
        description:
          "Counts puzzle steps attempted, solved, timed out, and answered wrong (for example: \"3 solved, 1 timeout\"). Never stores puzzle answers.",
        effect: "UI effect: Included in exports only.",
      },
      {
        key: "puzzleSolveTimes",
        label: "Puzzle solve times",
        description:
          "Records total seconds spent solving completed puzzle steps (for example: \"42s solve time\"). Optional even when Puzzle outcomes is on.",
        effect: "UI effect: Included in exports only.",
      },
      {
        key: "puzzleDifficultyBreakdowns",
        label: "Puzzle difficulty breakdowns",
        description:
          "Splits active puzzle counts or solve times by math level and Sudoku size/blanks (for example: \"math:L4\" or \"sudoku4:8\"). Records nothing unless outcomes or solve times are also enabled.",
        effect: "UI effect: Included in exports only.",
      },
    ],
  },
  {
    id: "feedback",
    title: "Optional feedback",
    note: null,
    items: [
      {
        key: "feedbackReasons",
        label: "Feedback reasons",
        description:
          "Saves your optional multiple-choice answer to \"What got in the way?\" (for example: \"Puzzle too hard\").",
        effect:
          "UI effect: Shows the skippable feedback prompt after a session ends or a limit is disabled. Turning this off suppresses all feedback prompts.",
      },
    ],
  },
];

export const EMPTY_METRICS = Object.fromEntries(
  METRIC_GROUPS.flatMap((g) => g.items.map((item) => [item.key, false])),
);

export function CollectionChoicePanel({
  mode,
  paused,
  metrics,
  needsChoice,
  disabled,
  onSelectMode,
  onTogglePaused,
  onToggleMetric,
}) {
  const isCustom = mode === "custom";
  return (
    <div className="stats-collection">
      {needsChoice && (
        <div className="stats-upgrade-banner" role="status">
          <strong>Choose what to keep before Nomore records new statistics</strong>
          <p>
            Nomore now lets you pick each statistic independently. Recording is
            paused while your earlier local history stays intact. Choose{" "}
            <strong>Keep no statistics</strong> or{" "}
            <strong>Choose what to track</strong> below.
          </p>
        </div>
      )}

      <div
        className="stats-mode-cards"
        role="radiogroup"
        aria-label="Local statistics collection mode"
      >
        <button
          type="button"
          role="radio"
          aria-checked={mode === "off"}
          className={"stats-mode-card" + (mode === "off" ? " is-selected" : "")}
          disabled={disabled}
          onClick={() => onSelectMode("off")}
        >
          <strong>Keep no statistics</strong>
          <span>
            Store nothing on this Mac (default). For example, no attempt
            counts or puzzle times are saved.
          </span>
          <small>
            UI effect: Attempt banners, quick-return reminders, weekly totals,
            and feedback prompts stay hidden. Blocking works normally.
          </small>
        </button>

        <button
          type="button"
          role="radio"
          aria-checked={isCustom}
          className={"stats-mode-card" + (isCustom ? " is-selected" : "")}
          disabled={disabled}
          onClick={() => onSelectMode("custom")}
        >
          <strong>Choose what to track</strong>
          <span>
            Pick specific local counts or timings for 28 days (for example,
            puzzle solve times without attempt counts).
          </span>
          <small>
            UI effect: Only the metrics you turn on are recorded or shown in
            reminders and summaries. Nothing leaves your Mac unless you save a
            report yourself.
          </small>
        </button>
      </div>

      {isCustom && (
        <div className="stats-custom-controls">
          {onTogglePaused && (
            <div className="panel" style={{ marginBottom: 14 }}>
              <Row
                label="Pause statistics collection"
                hint="Master pause switch. Stops recording all new statistics immediately (including in-flight requests) without clearing your metric choices or saved history."
              >
                <Switch
                  aria-label="Pause statistics collection"
                  checked={Boolean(paused)}
                  disabled={disabled}
                  onCheckedChange={onTogglePaused}
                />
              </Row>
            </div>
          )}

          {METRIC_GROUPS.map((group) => (
            <div key={group.id} className="stats-metric-group">
              <h4>{group.title}</h4>
              {group.note && <p className="stats-group-note">{group.note}</p>}
              <div className="panel">
                {group.items.map((item) => {
                  const checked = Boolean(metrics?.[item.key]);
                  return (
                    <Row
                      key={item.key}
                      label={item.label}
                      hint={
                        <>
                          <span>{item.description}</span>
                          <span className="stats-effect-hint">{item.effect}</span>
                        </>
                      }
                    >
                      <Switch
                        aria-label={item.label}
                        checked={checked}
                        disabled={disabled}
                        onCheckedChange={(v) => onToggleMetric(item.key, v)}
                      />
                    </Row>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function formatGranted(secs) {
  if (secs == null) return "—";
  if (!secs) return "0m";
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return s === 0 ? `${m}m` : `${m}m ${s}s`;
}

const ALL_METRIC_ITEMS = METRIC_GROUPS.flatMap((g) => g.items);

export function ExportFlowPanel({
  kind,
  stats,
  ready,
  busy,
  report,
}) {
  const isDev = kind === "developerReport";
  const savedMetrics = stats?.savedMetrics || EMPTY_METRICS;
  const activeMetrics = stats?.metrics || EMPTY_METRICS;
  const collectActive = Boolean(stats?.collectStatistics);
  const availableRange = stats?.availableDateRange || null;
  const privacyRevision = stats?.privacyRevision ?? 0;

  const [format, setFormat] = useState(isDev ? "json" : "csv");
  const [startDate, setStartDate] = useState(availableRange?.minDate || "");
  const [endDate, setEndDate] = useState(availableRange?.maxDate || "");
  const [selectedMetrics, setSelectedMetrics] = useState(EMPTY_METRICS);
  const [includeRelativeDays, setIncludeRelativeDays] = useState(false);
  const [includeDates, setIncludeDates] = useState(true);
  const [includeTimeZone, setIncludeTimeZone] = useState(true);
  const [previewState, setPreviewState] = useState(null);
  const [statusMsg, setStatusMsg] = useState("");
  const [working, setWorking] = useState(false);

  // Sync date bounds on first load when availableRange arrives and fields are blank.
  useEffect(() => {
    if (!startDate && availableRange?.minDate) setStartDate(availableRange.minDate);
    if (!endDate && availableRange?.maxDate) setEndDate(availableRange.maxDate);
  }, [availableRange?.minDate, availableRange?.maxDate]);

  // Invalidate preview whenever deletion or privacy settings change.
  useEffect(() => {
    setPreviewState(null);
  }, [privacyRevision]);

  const invalidate = (fn) => (...args) => {
    setPreviewState(null);
    setStatusMsg("");
    return fn(...args);
  };

  const savedItems = ALL_METRIC_ITEMS.filter((item) => savedMetrics[item.key]);
  const selectedCount = ALL_METRIC_ITEMS.filter(
    (item) => selectedMetrics[item.key] && savedMetrics[item.key],
  ).length;
  const isPreviewValid =
    Boolean(previewState) &&
    !previewState.preview.isEmpty &&
    previewState.preview.privacyRevision === privacyRevision;

  async function buildPreview() {
    setWorking(true);
    setStatusMsg("");
    try {
      const timeZone =
        Intl.DateTimeFormat().resolvedOptions().timeZone || "Local";
      const res = await invoke("focus_request", {
        action: {
          type: "previewExport",
          kind,
          format,
          startDate: startDate || null,
          endDate: endDate || null,
          metrics: selectedMetrics,
          includeRelativeDays: isDev ? includeRelativeDays : false,
          includeDates: isDev ? false : includeDates,
          includeTimeZone: isDev ? false : includeTimeZone,
          timeZone: isDev ? null : timeZone,
        },
      });
      setPreviewState(res);
      if (res?.preview?.isEmpty) {
        setStatusMsg("Nothing selected has saved data in this date range.");
      }
    } catch (error) {
      setPreviewState(null);
      report(error);
      setStatusMsg(String(error));
    } finally {
      setWorking(false);
    }
  }

  async function saveReviewedSnapshot() {
    if (!isPreviewValid) return;
    setWorking(true);
    setStatusMsg("");
    try {
      const res = await invoke("save_statistics_export", {
        snapshotId: previewState.snapshotId,
      });
      if (res?.cancelled) {
        setStatusMsg("Save cancelled. No file was written.");
      } else if (res?.path) {
        setStatusMsg(`Saved to ${res.path}. Nothing was sent or uploaded.`);
      } else {
        setStatusMsg("File saved locally.");
      }
    } catch (error) {
      report(error);
      setStatusMsg(String(error));
    } finally {
      setWorking(false);
    }
  }

  return (
    <section
      className="stats-export-panel"
      aria-label={isDev ? "Prepare a report for the developer" : "Personal export"}
    >
      <h3>
        {isDev ? "Prepare a report for the developer" : "Personal export"}
      </h3>
      {isDev ? (
        <div className="stats-disclosure">
          <p>
            <strong>Purpose:</strong> Help the Nomore pilot team study app usage, puzzle difficulty,
            and when focus protection gets interrupted.
          </p>
          <p>
            <strong>Who receives it:</strong> Only whoever you manually choose to
            send the saved file to (the Nomore developer/pilot reviewer). Saving
            a file writes only to this Mac and sends nothing.
          </p>
          <p>
            <strong>Small-group notice:</strong> In a pilot of 8–10 people, small
            combinations of counts or timings may still be recognizable. Nomore
            does not promise anonymity — review the exact preview below before
            saving. Excludes calendar dates, time zone, timestamps, websites,
            app names, identifiers, file paths, free text, and device details.
          </p>
        </div>
      ) : (
        <p className="stats-caption">
          Save a personal copy of selected local statistics as CSV or JSON on
          this Mac. Excludes websites, app names, and browsing history. Exporting
          never changes your collection settings.
        </p>
      )}

      {savedItems.length === 0 ? (
        <p className="stats-empty">
          No saved statistics are stored on this Mac yet.
        </p>
      ) : (
        <>
          <div className="stats-export-controls">
            <div className="stats-export-row">
              <label>
                <span>Format</span>
                <select
                  aria-label={isDev ? "Developer report format" : "Personal export format"}
                  value={format}
                  disabled={!ready || busy || working}
                  onChange={(e) => invalidate(setFormat)(e.target.value)}
                >
                  <option value="json">JSON</option>
                  <option value="csv">CSV</option>
                </select>
              </label>
              <label>
                <span>From</span>
                <input
                  type="date"
                  aria-label={isDev ? "Developer report start date" : "Personal export start date"}
                  value={startDate}
                  min={availableRange?.minDate}
                  max={endDate || availableRange?.maxDate}
                  disabled={!ready || busy || working}
                  onChange={(e) => invalidate(setStartDate)(e.target.value)}
                />
              </label>
              <label>
                <span>To</span>
                <input
                  type="date"
                  aria-label={isDev ? "Developer report end date" : "Personal export end date"}
                  value={endDate}
                  min={startDate || availableRange?.minDate}
                  max={availableRange?.maxDate}
                  disabled={!ready || busy || working}
                  onChange={(e) => invalidate(setEndDate)(e.target.value)}
                />
              </label>
            </div>

            <div className="stats-export-metrics">
              <div className="stats-export-metrics-head">
                <strong>Choose saved metrics to include</strong>
                {!isDev && (
                  <Button
                    type="button"
                    size="1"
                    variant="ghost"
                    disabled={!ready || busy || working}
                    onClick={() => {
                      const next = { ...EMPTY_METRICS };
                      for (const item of savedItems) {
                        if (collectActive && activeMetrics[item.key]) {
                          next[item.key] = true;
                        }
                      }
                      invalidate(setSelectedMetrics)(next);
                    }}
                  >
                    Select active metrics
                  </Button>
                )}
              </div>
              <p className="stats-group-note">
                {isDev
                  ? "Starts with nothing selected. Only the metrics you check are included."
                  : "Previously disabled metrics are never selected automatically — check them explicitly if you want to include them."}
              </p>
              <div className="stats-checklist">
                {savedItems.map((item) => {
                  const isCurrentlyActive = collectActive && activeMetrics[item.key];
                  return (
                    <label key={item.key} className="stats-check-item">
                      <input
                        type="checkbox"
                        checked={Boolean(selectedMetrics[item.key])}
                        disabled={!ready || busy || working}
                        onChange={(e) =>
                          invalidate(setSelectedMetrics)((prev) => ({
                            ...prev,
                            [item.key]: e.target.checked,
                          }))
                        }
                      />
                      <span>
                        {item.label}
                        {!isCurrentlyActive && (
                          <small className="stats-prev-tag">
                            {" "}
                            (previously saved, currently off)
                          </small>
                        )}
                      </span>
                    </label>
                  );
                })}
              </div>
            </div>

            {isDev ? (
              <label className="stats-check-item">
                <input
                  type="checkbox"
                  checked={includeRelativeDays}
                  disabled={!ready || busy || working}
                  onChange={(e) =>
                    invalidate(setIncludeRelativeDays)(e.target.checked)
                  }
                />
                <span>
                  Include per-day breakdown labeled only as Day 1, Day 2, …
                  (defaults to period totals only; calendar dates are always
                  excluded)
                </span>
              </label>
            ) : (
              <div className="stats-personal-opts">
                <label className="stats-check-item">
                  <input
                    type="checkbox"
                    checked={includeDates}
                    disabled={!ready || busy || working}
                    onChange={(e) =>
                      invalidate(setIncludeDates)(e.target.checked)
                    }
                  />
                  <span>Include local calendar dates</span>
                </label>
                <label className="stats-check-item">
                  <input
                    type="checkbox"
                    checked={includeTimeZone}
                    disabled={!ready || busy || working}
                    onChange={(e) =>
                      invalidate(setIncludeTimeZone)(e.target.checked)
                    }
                  />
                  <span>Include local time zone</span>
                </label>
              </div>
            )}

            <div className="stats-actions">
              <Button
                type="button"
                size="1"
                variant="soft"
                disabled={!ready || busy || working || selectedCount === 0}
                onClick={buildPreview}
              >
                <Eye size={13} />
                {isDev ? "Preview exact report" : "Preview export"}
              </Button>
              <Button
                type="button"
                size="1"
                disabled={!ready || busy || working || !isPreviewValid}
                onClick={saveReviewedSnapshot}
              >
                {isDev ? <FileText size={13} /> : <Download size={13} />}
                {isDev ? "Save report…" : `Save ${format.toUpperCase()}…`}
              </Button>
            </div>
          </div>

          {previewState && !previewState.preview.isEmpty && (
            <div className="stats-preview-box">
              <div className="stats-preview-meta">
                <span>
                  <strong>File:</strong>{" "}
                  <code>{previewState.preview.defaultFilename}</code>
                </span>
                <span>
                  <strong>Period:</strong> {previewState.preview.periodDays}{" "}
                  {previewState.preview.periodDays === 1 ? "day" : "days"}
                </span>
                <span>
                  <strong>Included:</strong>{" "}
                  {previewState.preview.includedMetrics.join(", ")}
                </span>
              </div>
              <pre className="stats-preview-code">
                {previewState.preview.content}
              </pre>
            </div>
          )}

          {statusMsg && (
            <p className="stats-caption" role="status" style={{ marginTop: 8 }}>
              {statusMsg}
            </p>
          )}
        </>
      )}
    </section>
  );
}

export function StatisticsView({ stats, act, ready, busy, report }) {
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleteSelectedOpen, setDeleteSelectedOpen] = useState(false);
  const [deleteMetrics, setDeleteMetrics] = useState(EMPTY_METRICS);
  const [deleteStartDate, setDeleteStartDate] = useState("");
  const [deleteEndDate, setDeleteEndDate] = useState("");
  const [deleteScopeConfirmed, setDeleteScopeConfirmed] = useState(false);
  const mode = stats?.collectionMode || "off";
  const paused = Boolean(stats?.paused);
  const needsChoice = Boolean(stats?.needsCollectionChoice);
  const collect = Boolean(stats?.collectStatistics);
  const metrics = stats?.metrics || EMPTY_METRICS;
  const savedMetrics = stats?.savedMetrics || EMPTY_METRICS;
  const availableRange = stats?.availableDateRange || null;
  const showWarnings = stats?.showAttemptWarnings ?? true;
  const weekly = stats?.weekly || [];
  const hasWeeklyData = weekly.some(
    (d) =>
      (d.acceptedRequests ?? 0) > 0 ||
      (d.grants ?? 0) > 0 ||
      (d.grantedSeconds ?? 0) > 0,
  );
  const hasAnyAttempts = weekly.some((d) => d.acceptedRequests != null);
  const hasAnyGrants = weekly.some((d) => d.grants != null);
  const hasAnyGrantedSecs = weekly.some((d) => d.grantedSeconds != null);
  const totalAttempts = hasAnyAttempts
    ? weekly.reduce((sum, d) => sum + (d.acceptedRequests ?? 0), 0)
    : null;
  const totalGrants = hasAnyGrants
    ? weekly.reduce((sum, d) => sum + (d.grants ?? 0), 0)
    : null;
  const totalGrantedSecs = hasAnyGrantedSecs
    ? weekly.reduce((sum, d) => sum + (d.grantedSeconds ?? 0), 0)
    : null;
  const hasAnySavedData = Object.values(savedMetrics).some(Boolean);
  const selectedDeleteLabels = ALL_METRIC_ITEMS.filter(
    (item) => deleteMetrics[item.key],
  ).map((item) => item.label);

  async function performDelete() {
    const ok = await act(
      { type: "deleteStats" },
      "All local statistics deleted.",
    );
    if (ok) {
      setConfirmDelete(false);
    }
  }

  function openDeleteSelected() {
    setDeleteMetrics(EMPTY_METRICS);
    setDeleteStartDate(availableRange?.minDate || "");
    setDeleteEndDate(availableRange?.maxDate || "");
    setDeleteScopeConfirmed(false);
    setDeleteSelectedOpen(true);
  }

  async function performDeleteSelected() {
    const ok = await act(
      {
        type: "deleteSelectedStats",
        metrics: deleteMetrics,
        startDate: deleteStartDate || null,
        endDate: deleteEndDate || null,
      },
      "Selected local statistics deleted.",
    );
    if (ok) {
      setDeleteSelectedOpen(false);
      setDeleteScopeConfirmed(false);
    }
  }

  return (
    <>
      <CollectionChoicePanel
        mode={mode}
        paused={paused}
        metrics={metrics}
        needsChoice={needsChoice}
        disabled={!ready || busy}
        onSelectMode={(nextMode) =>
          act(
            { type: "statsPrefs", collectionMode: nextMode, confirmChoice: true },
            nextMode === "off"
              ? "Local statistics kept off."
              : "Custom local statistics enabled. Choose the metrics to record below.",
          )
        }
        onTogglePaused={(nextPaused) =>
          act(
            { type: "statsPrefs", paused: nextPaused },
            nextPaused
              ? "Local statistics collection paused."
              : "Local statistics collection resumed.",
          )
        }
        onToggleMetric={(key, value) =>
          act(
            {
              type: "statsPrefs",
              confirmChoice: true,
              metrics: { [key]: value },
            },
            value ? "Metric enabled." : "Metric disabled.",
          )
        }
      />

      <div className="panel" style={{ marginTop: 14 }}>
        <Row
          label="Show attempt warnings"
          hint="Display session and daily unlock attempt counts on blocked screens and during challenges when Unlock attempts is enabled. Hiding warnings leaves collection unchanged."
        >
          <Switch
            aria-label="Show attempt warnings"
            checked={showWarnings}
            disabled={!ready || busy || !collect || !metrics.attempts}
            onCheckedChange={(v) =>
              act(
                { type: "statsPrefs", showAttemptWarnings: v },
                v ? "Attempt warnings shown." : "Attempt warnings hidden.",
              )
            }
          />
        </Row>
        <Row
          label="Delete selected history"
          hint="Remove only chosen metrics or dates while keeping your other saved statistics and collection preferences."
        >
          <Button
            size="1"
            variant="soft"
            color="red"
            disabled={!ready || busy || !hasAnySavedData}
            onClick={openDeleteSelected}
          >
            <Trash2 size={13} />
            Delete selected history
          </Button>
        </Row>
        <Row
          label="Delete all statistics"
          hint="Permanently clear stored summaries, active session counters, and local feedback. Active blocking and open challenges are unaffected."
        >
          <Button
            size="1"
            variant="soft"
            color="red"
            disabled={!ready || busy}
            onClick={() => setConfirmDelete(true)}
          >
            <Trash2 size={13} />
            Delete all statistics
          </Button>
        </Row>
      </div>

      <ExportFlowPanel
        kind="developerReport"
        stats={stats}
        ready={ready}
        busy={busy}
        report={report}
      />

      <ExportFlowPanel
        kind="personal"
        stats={stats}
        ready={ready}
        busy={busy}
        report={report}
      />

      <section className="stats-weekly">
        <h3>Last 7 days</h3>
        <p className="stats-caption">
          {collect
            ? `Daily unlock attempts, grants, and total access granted (clipped to session ends, not screen time).${stats?.feedbackCount ? ` ${stats.feedbackCount} local feedback ${stats.feedbackCount === 1 ? "note" : "notes"} included in exports.` : ""}`
            : paused
              ? "Statistics collection is paused. Existing local summaries and feedback remain available to export or delete."
              : "Statistics collection is off. Existing local summaries and feedback remain available to export or delete."}
        </p>
        {hasWeeklyData ? (
          <table className="stats-table">
            <thead>
              <tr>
                <th>Date</th>
                <th>Attempts</th>
                <th>Grants</th>
                <th>Access granted</th>
              </tr>
            </thead>
            <tbody>
              {weekly.map((day) => (
                <tr key={day.date}>
                  <td>{day.date}</td>
                  <td>{day.acceptedRequests ?? "—"}</td>
                  <td>{day.grants ?? "—"}</td>
                  <td>{formatGranted(day.grantedSeconds)}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr>
                <th>7-day total</th>
                <th>{totalAttempts ?? "—"}</th>
                <th>{totalGrants ?? "—"}</th>
                <th>{formatGranted(totalGrantedSecs)}</th>
              </tr>
            </tfoot>
          </table>
        ) : (
          <p className="stats-empty">No unlock activity recorded in the last 7 days.</p>
        )}
      </section>

      <Dialog.Root
        open={deleteSelectedOpen}
        onOpenChange={(open) => {
          if (!open && !busy) {
            setDeleteSelectedOpen(false);
            setDeleteScopeConfirmed(false);
          }
        }}
      >
        <Dialog.Content maxWidth="460px">
          <Dialog.Title>Delete selected history</Dialog.Title>
          <Dialog.Description size="2" color="gray">
            Choose which saved metrics and local date range to delete. Active
            blocking, in-progress requests, and previously exported files are
            unaffected.
          </Dialog.Description>
          <div className="stats-dialog-body">
            <div className="stats-date-range">
              <label>
                <span>From</span>
                <input
                  type="date"
                  value={deleteStartDate}
                  min={availableRange?.minDate}
                  max={deleteEndDate || availableRange?.maxDate}
                  onChange={(e) => {
                    setDeleteStartDate(e.target.value);
                    setDeleteScopeConfirmed(false);
                  }}
                />
              </label>
              <label>
                <span>To</span>
                <input
                  type="date"
                  value={deleteEndDate}
                  min={deleteStartDate || availableRange?.minDate}
                  max={availableRange?.maxDate}
                  onChange={(e) => {
                    setDeleteEndDate(e.target.value);
                    setDeleteScopeConfirmed(false);
                  }}
                />
              </label>
            </div>
            <div className="stats-checklist">
              {ALL_METRIC_ITEMS.filter((item) => savedMetrics[item.key]).map(
                (item) => (
                  <label key={item.key} className="stats-check-item">
                    <input
                      type="checkbox"
                      checked={Boolean(deleteMetrics[item.key])}
                      onChange={(e) => {
                        setDeleteMetrics((prev) => ({
                          ...prev,
                          [item.key]: e.target.checked,
                        }));
                        setDeleteScopeConfirmed(false);
                      }}
                    />
                    <span>{item.label}</span>
                  </label>
                ),
              )}
            </div>
            {selectedDeleteLabels.length > 0 && (
              <div className="stats-scope-box" role="status">
                <strong>Scope to delete:</strong>{" "}
                {selectedDeleteLabels.join(", ")}{" "}
                {deleteStartDate || deleteEndDate
                  ? `(${deleteStartDate || "earliest"} to ${deleteEndDate || "latest"})`
                  : "(all retained dates)"}
                <label className="stats-check-item" style={{ marginTop: 8 }}>
                  <input
                    type="checkbox"
                    checked={deleteScopeConfirmed}
                    onChange={(e) => setDeleteScopeConfirmed(e.target.checked)}
                  />
                  <span>I understand this permanently deletes the selected local history.</span>
                </label>
              </div>
            )}
          </div>
          <div className="unlock-actions">
            <Button
              type="button"
              variant="soft"
              color="gray"
              disabled={busy}
              onClick={() => setDeleteSelectedOpen(false)}
            >
              Cancel
            </Button>
            <Button
              type="button"
              color="red"
              disabled={
                busy ||
                selectedDeleteLabels.length === 0 ||
                !deleteScopeConfirmed
              }
              onClick={performDeleteSelected}
            >
              Delete selected history
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Root>

      <Dialog.Root
        open={confirmDelete}
        onOpenChange={(open) => {
          if (!open && !busy) setConfirmDelete(false);
        }}
      >
        <Dialog.Content maxWidth="390px">
          <Dialog.Title>Delete all local statistics?</Dialog.Title>
          <Dialog.Description size="2" color="gray">
            This clears all 28-day daily summaries, active session counters,
            aggregate puzzle timings, and saved feedback on this Mac. Active
            blocking and any in-progress request stay intact. Previously
            exported CSV or JSON files remain under your control.
          </Dialog.Description>
          <div className="unlock-actions">
            <Button
              type="button"
              variant="soft"
              color="gray"
              disabled={busy}
              onClick={() => setConfirmDelete(false)}
            >
              Cancel
            </Button>
            <Button
              type="button"
              color="red"
              disabled={busy}
              onClick={performDelete}
            >
              Delete all statistics
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Root>
    </>
  );
}
