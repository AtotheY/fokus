import React, { useEffect, useState } from "react";
import { Clock3, Shield } from "lucide-react";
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
  const end = new Date(page.sessionEnd * 1000).toLocaleTimeString(undefined, {
    hour: "numeric", minute: "2-digit",
  });
  return (
    <main className="website-cover" aria-labelledby="website-cover-title">
      <div className="website-cover-time"><Clock3 size={15} /> Focus ends at {end}</div>
      <div className="website-cover-copy">
        <div className="website-cover-icon" aria-hidden="true"><Shield size={24} /></div>
        <h1 id="website-cover-title">{page.host} can wait</h1>
        <p>Close this tab or switch tabs to keep going.</p>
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
          <button
            type="button"
            onClick={() => invoke("request_website_break").catch((error) => setError(String(error)))}
          >
            Request timed access
          </button>
        </div>
        {error && <p role="alert">{error}</p>}
      </div>
    </main>
  );
}
