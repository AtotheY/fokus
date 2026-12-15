const { chromium } = require("playwright-core");
const fs = require("node:fs"),
  net = require("node:net"),
  cp = require("node:child_process");
const dir = fs.mkdtempSync("/tmp/curbox-browser-");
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
const helper = cp.spawn("dist/Curbox.app/Contents/MacOS/fokus-helper", [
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
  await page.exposeFunction("bridge", (cmd, args) =>
    cmd === "focus_request"
      ? query(args.action)
      : cmd === "theme_files"
        ? {}
        : null,
  );
  await page.addInitScript(
    () => (window.__TAURI__ = { core: { invoke: window.bridge } }),
  );
  try {
    await page.goto("file://" + process.cwd() + "/web/index.html");
    const click = (name) =>
      page.getByRole("button", { name, exact: true }).first().click();
    await click("Settings");
    await click("Blocker");
    await click("Add Sudoku");
    await click("Add Sudoku");
    await page.getByLabel("Sudoku blanks").selectOption("10");
    await click("Save sequence");
    await page.getByText("Unlock sequence saved.").waitFor();
    await click("Back");
    await click("Temporarily unblock x.com");
    await click("5 min");
    for (let i = 0; i < 3; i++) {
      await page
        .getByText("Question " + (i + 1) + " of 5", { exact: false })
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
    function solve(board) {
      const i = board.indexOf(0);
      if (i < 0) return true;
      for (let d = 1; d <= 4; d++) {
        if (
          board.some(
            (n, j) =>
              n === d &&
              (i % 4 === j % 4 || i >> 2 === j >> 2 || (i & 10) === (j & 10)),
          )
        )
          continue;
        board[i] = d;
        if (solve(board)) return true;
        board[i] = 0;
      }
      return false;
    }
    for (let i = 4; i <= 5; i++) {
      await page
        .getByText("Question " + i + " of 5", { exact: false })
        .waitFor();
      const state = await query({ type: "status" });
      if (!state.blocked.includes("x.com")) throw Error("Premature unlock");
      const cells = page.locator(".mini-board > *");
      const clues = await cells.evaluateAll((nodes) =>
        nodes.map((el) => Number(el.textContent)),
      );
      const board = clues.slice();
      if (clues.filter((x) => !x).length !== 10 || !solve(board))
        throw Error("Invalid board");
      for (let j = 0; j < 16; j++)
        if (!clues[j]) await cells.nth(j).fill(String(board[j]));
      await click(i === 5 ? "Start break" : "Next");
    }
    await page
      .getByRole("button", { name: "Manage access to x.com" })
      .waitFor();
    console.log("Passed saved 3 math + 2 Sudoku challenge and timed unlock");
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
