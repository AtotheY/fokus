import React, { useEffect, useState } from "react";
import { Button, Dialog, Flex, IconButton, Switch, TextField } from "@radix-ui/themes";
import { AlertTriangle, AppWindow, Check, Plus, ShieldAlert, Timer, Trash2 } from "lucide-react";
import { IdentityIcon } from "./identity";
import { invoke } from "./settings";

function makeId() {
  return `dl-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

function formatMinsSecs(secs) {
  const s = Math.max(0, Math.floor(secs || 0));
  if (s >= 60) {
    const m = Math.ceil(s / 60);
    return `${m} minute${m === 1 ? "" : "s"}`;
  }
  return `${s}s`;
}

export function DailyLimits({
  rules,
  dailyLimitsView,
  browserAccess,
  act,
  busy,
  report,
}) {
  const [target, setTarget] = useState("");
  const [apps, setApps] = useState(null);
  const [appsError, setAppsError] = useState(false);
  const [appSearch, setAppSearch] = useState("");
  const [limitMinutes, setLimitMinutes] = useState(20);
  const [mode, setMode] = useState("usage");
  const [consentAllowance, setConsentAllowance] = useState(false);
  const [editingId, setEditingId] = useState(null);
  const [editMinutes, setEditMinutes] = useState(20);
  const [localError, setLocalError] = useState("");

  const viewMap = new Map((dailyLimitsView || []).map((v) => [v.id, v]));
  const limits = rules?.dailyLimits || [];
  const websiteTrackingUnavailable = browserAccess === false;
  const appNames = new Map(apps?.map((app) => [`app:${app.id.toLowerCase()}`, app.name]));
  const limitedTargets = new Set(limits.map((limit) => limit.target.toLowerCase()));
  const search = appSearch.trim().toLowerCase();
  const matchingApps = apps?.filter((app) =>
    app.name.toLowerCase().includes(search) || app.id.toLowerCase().includes(search),
  );
  const selectedAppName = appNames.get(target.toLowerCase());

  useEffect(() => {
    let active = true;
    invoke("installed_apps").then((installed) => {
      if (active) setApps(installed);
    }).catch(() => {
      if (active) setAppsError(true);
    });
    return () => { active = false; };
  }, []);

  async function createLimit(e) {
    e.preventDefault();
    setLocalError("");
    const input = target.trim();
    const cleaned = /^app:/i.test(input)
      ? `app:${input.slice(4)}`
      : input.toLowerCase().replace(/^https?:\/\//, "").replace(/^www\./, "").split(/[/?#]/)[0];
    if (!cleaned) {
      setLocalError("Enter a website (e.g. instagram.com) or app:<bundleId>.");
      return;
    }
    const mins = Math.max(1, Math.min(1440, Number(limitMinutes) || 20));
    if (mode === "accessAllowance" && !consentAllowance) {
      setLocalError("Confirm that Daily access allowance counts granted windows only before enabling it.");
      return;
    }
    const ok = await act(
      {
        type: "dailyLimitSave",
        limit: {
          id: makeId(),
          target: cleaned,
          limitMinutes: mins,
          enabled: true,
          mode,
          userConsentedAllowance: mode === "accessAllowance" ? consentAllowance : false,
          revision: 1,
        },
        applyTomorrow: false,
      },
      `Daily limit saved for ${selectedAppName || cleaned}.`,
    );
    if (ok !== false) {
      setTarget("");
      setConsentAllowance(false);
    }
  }

  async function saveIncrease(dl, newMinutes, applyTomorrow) {
    const mins = Math.max(1, Math.min(1440, Number(newMinutes) || dl.limitMinutes));
    const ok = await act(
      {
        type: "dailyLimitSave",
        limit: {
          ...dl,
          limitMinutes: mins,
        },
        applyTomorrow,
      },
      applyTomorrow
        ? `Increase to ${mins} minutes scheduled for tomorrow.`
        : `Updated daily limit for ${dl.target}.`,
    );
    if (ok !== false) setEditingId(null);
  }

  return (
    <section className="focus-times-page">
      <header className="page-intro">
        <h1>Daily limits</h1>
        <p className="intro-quote">
          Count actual eligible foreground use across the whole day, including outside
          focus times. Once exhausted, active breaks end and access stays blocked until
          local midnight. A daily limit never grants access through a separate blocker.
        </p>
      </header>

      {websiteTrackingUnavailable && (
        <div className="permission-repair" role="status">
          <div>
            <strong>Tracking unavailable for websites</strong>
            <p>
              Allow Accessibility access so Nomore can measure the frontmost supported
              browser tab. Nomore never silently treats granted break minutes as viewing
              time.
            </p>
          </div>
          <Button
            size="1"
            variant="soft"
            onClick={() => invoke("open_browser_access_settings").catch(report)}
          >
            Open Accessibility
          </Button>
        </div>
      )}

      <div className="blocker-impact-box" role="note">
        <strong>Privacy & minimal local balance</strong>
        <p>
          Enforcement keeps a minimal local balance (target reference, local day key,
          and consumed duration) separate from optional statistics — even when statistics
          are off. Zero URLs, paths, tab titles, or browsing timelines are stored. Deleting
          statistics never replenishes today’s allowance, and same-day disable/re-enable
          retains today’s balance.
        </p>
      </div>

      <form className="panel ft-editor" onSubmit={createLimit}>
        <strong>Add a daily limit</strong>
        <div className="blocker-field-row">
          <div className="blocker-field">
            <label htmlFor="daily-limit-target">Website or app</label>
            <Flex gap="2" align="center">
              <TextField.Root
                id="daily-limit-target"
                placeholder="instagram.com"
                value={selectedAppName || target}
                onChange={(e) => setTarget(e.target.value)}
                style={{ flex: 1, minWidth: 0 }}
              />
              <Dialog.Root onOpenChange={(open) => {
                if (open) setAppSearch("");
              }}>
                <Dialog.Trigger>
                  <Button type="button" variant="soft" disabled={busy} data-guide-target="limit-app">
                    <AppWindow size={14} aria-hidden="true" /> Choose app
                  </Button>
                </Dialog.Trigger>
                <Dialog.Content maxWidth="380px" aria-describedby={undefined}>
                  <Dialog.Title>Choose an app</Dialog.Title>
                  <input
                    className="entry"
                    aria-label="Search installed apps"
                    type="search"
                    placeholder="Search installed apps"
                    value={appSearch}
                    onChange={(e) => setAppSearch(e.target.value)}
                  />
                  <div className="app-picker">
                    {matchingApps?.map((app) => {
                      const appTarget = `app:${app.id}`;
                      const hasLimit = limitedTargets.has(appTarget.toLowerCase());
                      return (
                        <Dialog.Close key={app.id}>
                          <button
                            type="button"
                            disabled={hasLimit}
                            onClick={() => {
                              setTarget(appTarget);
                              setLocalError("");
                            }}
                          >
                            <IdentityIcon appId={app.id} />
                            {app.name}
                            {hasLimit && <small>Limit added</small>}
                          </button>
                        </Dialog.Close>
                      );
                    })}
                    {appsError ? (
                      <p role="status">Could not load installed apps. You can enter app: followed by the bundle ID.</p>
                    ) : !matchingApps ? (
                      <p role="status">Loading apps…</p>
                    ) : matchingApps.length === 0 && (
                      <p role="status">{search ? "No matching apps" : "No installed apps found"}</p>
                    )}
                  </div>
                  <Flex justify="end" mt="3">
                    <Dialog.Close>
                      <Button type="button" variant="soft" color="gray">Cancel</Button>
                    </Dialog.Close>
                  </Flex>
                </Dialog.Content>
              </Dialog.Root>
            </Flex>
          </div>
          <label className="blocker-field">
            <span>Minutes per day</span>
            <input
              type="number"
              min={1}
              max={1440}
              aria-label="Daily limit minutes"
              value={limitMinutes}
              onChange={(e) => setLimitMinutes(e.target.value)}
              style={{
                padding: "7px 10px",
                borderRadius: 6,
                border: "1px solid var(--outline)",
                background: "var(--base)",
                color: "var(--text)",
              }}
            />
          </label>
        </div>

        <div className="ft-simple-times">
          <label className="blocker-inline-label">
            <span>Mode</span>
            <select
              aria-label="Daily limit tracking mode"
              value={mode}
              onChange={(e) => setMode(e.target.value)}
              style={{
                padding: "5px 8px",
                borderRadius: 6,
                border: "1px solid var(--outline)",
                background: "var(--base)",
                color: "var(--text)",
              }}
            >
              <option value="usage">Foreground usage (recommended)</option>
              <option value="accessAllowance">Daily access allowance (granted windows only)</option>
            </select>
          </label>
          {mode === "accessAllowance" && (
            <label className="stats-check-item">
              <input
                type="checkbox"
                checked={consentAllowance}
                onChange={(e) => setConsentAllowance(e.target.checked)}
              />
              <span>
                I understand this counts explicitly granted break windows, not actual viewing time.
              </span>
            </label>
          )}
        </div>

        {localError && (
          <p className="lock-preview-warning" role="alert">
            <AlertTriangle size={14} aria-hidden="true" />
            <span>{localError}</span>
          </p>
        )}

        <div>
          <Button type="submit" disabled={busy}>
            <Plus size={14} /> Add daily limit
          </Button>
        </div>
      </form>

      <div className="blocker-list">
        {limits.length === 0 ? (
          <div className="panel blocker-empty">
            <p>No daily limits yet. Add one above (for example, Instagram · 20 minutes per day).</p>
          </div>
        ) : (
          limits.map((dl) => {
            const v = viewMap.get(dl.id);
            const remainingSecs = v?.remainingSecs ?? dl.limitMinutes * 60;
            const exhausted = Boolean(v?.exhausted);
            const nearLimit = Boolean(v?.nearLimit);
            const isEditing = editingId === dl.id;
            const unavailable = dl.mode === "usage" && !dl.target.startsWith("app:") &&
              (websiteTrackingUnavailable || v?.trackingAvailable === false);
            return (
              <article key={dl.id} className="panel blocker-card">
                <div className="blocker-card-main">
                  <div className="blocker-card-title">
                    {exhausted ? (
                      <ShieldAlert size={16} color="#e5484d" aria-hidden="true" />
                    ) : (
                      <Timer size={16} aria-hidden="true" />
                    )}
                    <strong>{appNames.get(dl.target.toLowerCase()) || dl.target.replace(/^app:/, "")}</strong>
                    <span
                      className={
                        "blocker-badge " +
                        (exhausted
                          ? "ban"
                          : nearLimit
                            ? "pending"
                            : dl.enabled
                              ? "reducer"
                              : "archived")
                      }
                    >
                      {exhausted
                        ? "Blocked until midnight"
                        : nearLimit
                          ? "Near limit"
                          : dl.enabled
                            ? "Active"
                            : "Disabled"}
                    </span>
                    {unavailable && (
                      <span className="blocker-badge pending">Tracking unavailable</span>
                    )}
                  </div>
                  <p className="blocker-card-summary">
                    {dl.limitMinutes} minutes per day ·{" "}
                    {exhausted
                      ? "0 minutes remaining"
                      : `${formatMinsSecs(remainingSecs)} remaining`}{" "}
                    · resets at midnight
                  </p>
                  <div className="blocker-card-meta">
                    <span>
                      {dl.mode === "accessAllowance"
                        ? "Daily access allowance (granted windows)"
                        : "Eligible foreground use"}
                    </span>
                    {dl.pendingIncreaseMinutes && dl.pendingIncreaseDay && (
                      <span>
                        Scheduled: {dl.pendingIncreaseMinutes} min starting {dl.pendingIncreaseDay}
                      </span>
                    )}
                  </div>

                  {unavailable && v?.trackingUnavailableReason && (
                    <p className="lock-preview-warning" role="status">
                      <AlertTriangle size={13} aria-hidden="true" />
                      <span>{v.trackingUnavailableReason}</span>
                    </p>
                  )}

                  {isEditing && (
                    <div className="ft-simple-times" style={{ marginTop: 8 }}>
                      <label className="blocker-inline-label">
                        <span>New limit (min/day)</span>
                        <input
                          type="number"
                          min={1}
                          max={1440}
                          value={editMinutes}
                          onChange={(e) => setEditMinutes(Number(e.target.value))}
                        />
                      </label>
                      {editMinutes > dl.limitMinutes && dl.enabled ? (
                        <>
                          <Button
                            size="1"
                            variant="soft"
                            disabled={busy}
                            onClick={() => saveIncrease(dl, editMinutes, true)}
                          >
                            <Check size={13} /> Increase starting tomorrow
                          </Button>
                          <Button
                            size="1"
                            variant="outline"
                            disabled={busy}
                            onClick={() => saveIncrease(dl, editMinutes, false)}
                          >
                            Increase today (protected)
                          </Button>
                        </>
                      ) : (
                        <Button
                          size="1"
                          disabled={busy}
                          onClick={() => saveIncrease(dl, editMinutes, false)}
                        >
                          <Check size={13} /> Save
                        </Button>
                      )}
                      <Button
                        size="1"
                        variant="ghost"
                        color="gray"
                        onClick={() => setEditingId(null)}
                      >
                        Cancel
                      </Button>
                    </div>
                  )}
                </div>

                <div className="blocker-card-actions">
                  <Switch
                    aria-label={`Enable daily limit for ${dl.target}`}
                    checked={dl.enabled}
                    disabled={busy}
                    onCheckedChange={(enabled) =>
                      act(
                        { type: "dailyLimitSave", limit: { ...dl, enabled }, applyTomorrow: false },
                        enabled
                          ? `Daily limit enabled for ${dl.target}.`
                          : `Daily limit paused for ${dl.target}.`,
                      )
                    }
                  />
                  <Button
                    size="1"
                    variant="soft"
                    disabled={busy}
                    onClick={() => {
                      setEditingId(dl.id);
                      setEditMinutes(dl.limitMinutes);
                    }}
                  >
                    Edit
                  </Button>
                  <IconButton
                    variant="ghost"
                    color="red"
                    aria-label={`Delete daily limit for ${dl.target}`}
                    disabled={busy}
                    onClick={() =>
                      act(
                        { type: "dailyLimitDelete", id: dl.id },
                        `Removed daily limit for ${dl.target}.`,
                      )
                    }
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
