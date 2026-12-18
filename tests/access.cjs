const { chromium } = require("playwright-core");
const fs = require("node:fs"),
  net = require("node:net"),
  cp = require("node:child_process");
const dir = fs.mkdtempSync("/tmp/nomore-browser-");
fs.writeFileSync(dir + "/hosts", "127.0.0.1 localhost\n");
fs.writeFileSync(
  dir + "/rules.json",
  JSON.stringify({
    sites: ["x.com"],
    schedule: { enabled: false, days: [0], start: 540, end: 1020 },
    focusUntil: Math.floor(Date.now() / 1000) + 3600,
    breakUntil: 0,
    siteBreaks: {},
  }),
);
const helper = cp.spawn("dist/Nomore.app/Contents/MacOS/fokus-helper", [
  "--sandbox",
  dir,
]);
function query(action) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection(dir + "/control.sock");
    let raw = "";
    socket
      .on("data", (d) => (raw += d))
      .on("error", reject)
      .on("end", () => {
        const r = JSON.parse(raw);
        r.error ? reject(Error(r.error)) : resolve(r);
      });
    socket.end(JSON.stringify(action));
  });
}
(async () => {
  const browser = await chromium.launch({ channel: "chrome", headless: true });
  const page = await browser.newPage({
    viewport: { width: 1020, height: 730 },
  });
  page.setDefaultTimeout(10000);
  page.on("pageerror", (err) => console.error(err.message));
  let blockedApp = null;
  let quitAppId = null;
  let websiteRequest = null;
  let closedTab = false;
  let overlayAllowed = false;
  const uiUrl = "file://" + process.cwd() + "/web/index.html";
  await page.exposeFunction("bridge", (cmd, args) => {
    if (cmd === "focus_request") return query(args.action);
    if (cmd === "theme_files") return {};
    if (cmd === "check_website_overlays") return {
      appPath: "/Applications/Nomore.app",
      accessibilityAllowed: overlayAllowed,
      helperConnected: true,
      sessionActive: true,
      blockedSites: 1,
      browserWindows: 1,
      readableTabs: 1,
      matchingTabs: 1,
      visibleOverlays: overlayAllowed ? 1 : 0,
    };
    if (cmd === "take_blocked_app") {
      const app = blockedApp;
      blockedApp = null;
      return app;
    }
    if (cmd === "quit_blocked_app") {
      quitAppId = args.id;
      return null;
    }
    if (cmd === "take_website_request") {
      const target = websiteRequest;
      websiteRequest = null;
      return target;
    }
    return null;
  });
  await page.addInitScript(
    () => (window.__TAURI__ = { core: { invoke: window.bridge } }),
  );
  try {
    await page.goto(uiUrl);
    const click = (name) =>
      page.getByRole("button", { name, exact: true }).first().click();
    const app = { id: "org.example.social", name: "Test app" };
    await query({ type: "group", change: { op: "addApp", id: 1, app } });
    await page.getByRole("heading", { name: /blocked/ }).waitFor();
    blockedApp = "app:" + app.id;
    await page.evaluate(() => {
      window.dispatchEvent(new CustomEvent("fokus-menu", { detail: "blocked-app" }));
    });
    await page.getByRole("heading", { name: "Test app can wait" }).waitFor();
    await click("Request timed access");
    await page.getByRole("dialog", { name: "Allow Test app" }).waitFor();
    await click("Allow for 5 min");
    await page.getByText("Test app · up to 5 min").waitFor();
    await click("Back to work");
    await click("Quit Test app");
    if (quitAppId !== "app:" + app.id) {
      throw Error("Quit button did not invoke quit_blocked_app for the blocked app");
    }
    await page.getByText("Quit Test app.").waitFor();
    if (!(await query({ type: "status" })).blockedApps.includes("app:" + app.id)) {
      throw Error("App was unblocked without completing the challenge");
    }
    console.log("Passed blocked-app page, quit action, and app-specific challenge handoff");

    const cover = await browser.newPage({ viewport: { width: 820, height: 560 } });
    try {
      await cover.exposeFunction("bridge", async (cmd) => {
        if (cmd === "close_blocked_tab") {
          closedTab = true;
          return;
        }
        if (cmd !== "request_website_break") throw Error("Unexpected overlay command");
        websiteRequest = "x.com";
        await page.evaluate(() => {
          window.dispatchEvent(new CustomEvent("fokus-menu", { detail: "website-break" }));
        });
      });
      await cover.addInitScript(() => {
        window.__TAURI__ = { core: { invoke: window.bridge } };
        window.nomoreWebsiteOverlay = {
          site: "x.com", host: "www.x.com", sessionEnd: Math.floor(Date.now() / 1000) + 3600,
        };
      });
      await cover.goto(uiUrl);
      await cover.getByRole("heading", { name: "www.x.com can wait" }).waitFor();
      await cover.getByRole("button", { name: "Close tab" }).click();
      if (!closedTab) {
        throw Error("Close tab button did not invoke close_blocked_tab");
      }
      await cover.getByRole("button", { name: "Request timed access" }).click();
      await page.getByRole("dialog", { name: "Allow X" }).waitFor();
      await click("Allow for 5 min");
      await page.getByText("x.com · up to 5 min").waitFor();
      await click("Back to work");
      if (!(await query({ type: "status" })).blocked.includes("x.com")) {
        throw Error("Website was unblocked without completing the challenge");
      }
      console.log("Passed website overlay and site-specific challenge handoff");
    } finally {
      await cover.close();
    }
    await click("Settings");
    await click("Blocker");
    await click("Check website blocking");
    await page.getByText("/Applications/Nomore.app", { exact: true }).waitFor();
    overlayAllowed = true;
    await click("Check website blocking");
    await page.getByText("Nomore found a matching tab and a visible website overlay.", { exact: true }).waitFor();
    console.log("Passed website overlay checks for the running app and browser windows");
    await click("Add Sudoku");
    await click("Add 6×6 Sudoku");
    await click("Add 9×9 Sudoku");
    await page.getByLabel("Sudoku blanks").selectOption("10");
    await click("Save sequence");
    await page.getByText("Unlock sequence saved.").waitFor();
    await click("Back");
    await click("Temporarily unblock x.com");
    await click("5 min");
    for (let i = 0; i < 3; i++) {
      await page
        .getByText("Question " + (i + 1) + " of 6", { exact: false })
        .waitFor();
      const q = await page
        .locator('[aria-live="polite"]')
        .filter({ hasText: "×" })
        .innerText();
      const [a, b, c] = q.match(/[0-9]+/g).map(Number);
      await page
        .getByLabel("Your answer")
        .fill(String(a * b + (q.includes("²") ? c * c : -c)));
      await click("Next");
    }
    function solve(board, size, boxRows, boxCols) {
      let best = -1,
        bestCands = null;
      for (let i = 0; i < board.length; i++) {
        if (board[i]) continue;
        const r = Math.floor(i / size),
          c = i % size;
        const br = Math.floor(r / boxRows) * boxRows,
          bc = Math.floor(c / boxCols) * boxCols;
        const used = new Set();
        for (let k = 0; k < size; k++) {
          used.add(board[r * size + k]);
          used.add(board[k * size + c]);
        }
        for (let dr = 0; dr < boxRows; dr++)
          for (let dc = 0; dc < boxCols; dc++)
            used.add(board[(br + dr) * size + (bc + dc)]);
        const cands = [];
        for (let d = 1; d <= size; d++) if (!used.has(d)) cands.push(d);
        if (!cands.length) return false;
        if (!bestCands || cands.length < bestCands.length) {
          best = i;
          bestCands = cands;
          if (cands.length === 1) break;
        }
      }
      if (best < 0) return true;
      for (const d of bestCands) {
        board[best] = d;
        if (solve(board, size, boxRows, boxCols)) return true;
        board[best] = 0;
      }
      return false;
    }
    const sudokuSteps = [
      { step: 4, size: 4, boxRows: 2, boxCols: 2, blanks: 10 },
      { step: 5, size: 6, boxRows: 2, boxCols: 3, blanks: 24 },
      { step: 6, size: 9, boxRows: 3, boxCols: 3, blanks: 54 },
    ];
    for (const { step, size, boxRows, boxCols, blanks } of sudokuSteps) {
      await page
        .getByText("Question " + step + " of 6", { exact: false })
        .waitFor();
      const state = await query({ type: "status" });
      if (!state.blocked.includes("x.com")) throw Error("Premature unlock");
      const cells = page.locator(".mini-board > *");
      const clues = await cells.evaluateAll((nodes) =>
        nodes.map((el) => Number(el.textContent)),
      );
      const board = clues.slice();
      if (
        clues.length !== size * size ||
        clues.filter((x) => !x).length !== blanks ||
        !solve(board, size, boxRows, boxCols)
      )
        throw Error(`Invalid ${size}x${size} board`);
      for (let j = 0; j < board.length; j++)
        if (!clues[j]) await cells.nth(j).fill(String(board[j]));
      await click(step === 6 ? "Start break" : "Next");
    }
    await page
      .getByRole("button", { name: "Manage access to x.com" })
      .waitFor();
    console.log("Passed saved 3 math + 4x4, 6x6 and 9x9 Sudoku challenge and timed unlock");
    await click("Take a break");
    await click("Start break");
    await page.getByLabel("Your answer").fill("99999");
    await click("Next");
    await page.getByText(/Incorrect. Try again/).waitFor();
    await click("Back to work");
    console.log("Passed group challenge penalty and cancellation");
  } catch (e) {
    console.error(e.message, await page.locator("body").innerText());
    process.exitCode = 1;
  } finally {
    await browser.close();
  }
})().finally(() => {
  helper.kill();
  fs.rmSync(dir, { recursive: true, force: true });
});
