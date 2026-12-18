import React, { useEffect, useId, useRef, useState } from "react";
import { Button } from "@radix-ui/themes";
import { X } from "lucide-react";
import "./tour.css";

export const tourPages = ["Groups", "Focus times", "Daily limits"];

const guides = {
  Overview: {
    title: "Check your focus",
    text: "See what’s blocked and when. Start a session or Pomodoro here when you’re ready.",
    target: "session",
    action: "Show session controls",
  },
  Groups: {
    title: "Group your distractions",
    text: "Put related apps and sites together so you can block them as a set.",
    target: "group-apps",
    action: "Try the app picker",
    open: true,
  },
  Blockers: {
    title: "Choose how a block works",
    text: "A Reducer asks for a wait or puzzle. A Complete ban keeps distractions closed.",
    target: "profile",
    action: "Find the profile editor",
  },
  "Focus times": {
    title: "Make focus repeat",
    text: "Choose days and hours, then give each group a blocker profile.",
    target: "focus-time",
    action: "Find the schedule editor",
  },
  "Daily limits": {
    title: "Give an app a daily cap",
    text: "Choose an app or enter a website. Set its minutes per day, then add the limit.",
    target: "limit-app",
    action: "Try choosing an app",
    open: true,
  },
  Activities: {
    title: "Take a puzzle break",
    text: "Pick a puzzle or resume a board. Nomore keeps your place between visits.",
    target: "activity",
    action: "Show puzzle controls",
  },
  "Daily shelf": {
    title: "Keep your daily games together",
    text: "Add a game and mark it done when you finish. The shelf tracks today’s progress.",
    target: "shelf-game",
    action: "Browse games",
    open: true,
  },
  Settings: {
    title: "Choose what Nomore keeps",
    text: "Open Privacy to choose which statistics stay on this Mac.",
    target: "privacy",
    action: "Open Privacy",
    open: true,
  },
  "Working hours": {
    title: "Set your working hours",
    text: "Pick repeat days and start and end times. Save when the schedule is ready.",
    target: "work-start",
    action: "Find the start time",
  },
  Setup: {
    title: "Try an unlock in setup",
    text: "Use Preview flow to try a puzzle and wait without starting a session.",
    target: "setup-preview",
    action: "Open Preview flow",
    open: true,
  },
  "Blocked app": {
    title: "Check access options",
    text: "Request access to see which break options this block allows.",
    target: "request-access",
    action: "Find Request access",
  },
};

const updateGuide = {
  title: "Update the blocker first",
  text: "Install the helper update to use the current controls on this page.",
  target: "helper-update",
  action: "Find Update blocker",
};

export function PageGuide({ page, needsUpdate, tourStep, startTour, advanceTour, endTour, skipTour }) {
  const [open, setOpen] = useState(false);
  const [message, setMessage] = useState("");
  const trigger = useRef(null);
  const title = useRef(null);
  const id = useId();
  const touring = tourPages[tourStep] === page;
  const visible = open || touring;
  const guide = needsUpdate ? updateGuide : guides[page];

  useEffect(() => {
    if (visible) title.current?.focus({ preventScroll: true });
  }, [visible, tourStep]);

  function close() {
    setOpen(false);
    setMessage("");
    if (touring) endTour();
    trigger.current?.focus();
  }

  function showControl() {
    const target = trigger.current.closest("main")
      ?.querySelector(`[data-guide-target="${guide.target}"]`);
    if (!target || target.matches(":disabled, [aria-disabled='true']")) {
      setMessage("This control is unavailable right now.");
      return;
    }
    setMessage("");
    target.scrollIntoView({ block: "nearest", inline: "nearest" });
    target.focus({ preventScroll: true });
    if (guide.open) target.click();
  }

  return (
    <div className="page-guide" onKeyDown={(event) => {
      if (event.key === "Escape" && visible) {
        event.preventDefault();
        event.stopPropagation();
        close();
      }
    }}>
      <button
        ref={trigger}
        type="button"
        className="page-guide-icon"
        aria-label={`Help for ${page}`}
        title={`Help for ${page}`}
        aria-expanded={visible}
        aria-controls={visible ? id : undefined}
        onClick={() => visible ? close() : setOpen(true)}
      >
        ?
      </button>
      {visible && (
        <section id={id} className="page-guide-card" aria-labelledby={`${id}-title`}>
          <div className="page-guide-head">
            <h2 id={`${id}-title`} ref={title} tabIndex={-1}>{guide.title}</h2>
            <button type="button" className="page-guide-icon" aria-label="Close guide" onClick={close}>
              <X size={14} aria-hidden="true" />
            </button>
          </div>
          <p>{guide.text}</p>
          <div className="page-guide-actions">
            <Button size="1" variant="soft" onClick={showControl}>{guide.action}</Button>
            {touring ? (
              <>
                <Button size="1" variant="ghost" color="gray" onClick={skipTour}>
                  Skip tour
                </Button>
                <span className="page-guide-progress" aria-label={`Step ${tourStep + 1} of ${tourPages.length}`}>
                  {tourStep + 1}/{tourPages.length}
                </span>
                <Button size="1" onClick={tourStep + 1 < tourPages.length ? advanceTour : close}>
                  {tourStep + 1 < tourPages.length ? "Next" : "Finish tour"}
                </Button>
              </>
            ) : startTour && (
              <Button size="1" variant="outline" onClick={startTour}>Start app tour</Button>
            )}
          </div>
          {message && <p role="status">{message}</p>}
        </section>
      )}
    </div>
  );
}
