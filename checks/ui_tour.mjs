// A tour of the interface: drives the real page in headless Chrome over the DevTools protocol,
// with stand-ins for `claude` and `az`, clicking through every screen and saving screenshots.
// It costs nothing. Not part of `checks/all.sh`: it needs Chrome and Node 22 or newer.
//
// Usage: node checks/ui_tour.mjs <folder for its files> [en|ru] [width,height]
//   CHROME   path to the browser (default: Google Chrome on macOS)
//   STEPS    another steps file instead of checks/ui_tour_steps.mjs
import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const [folder, lang = "en", size = "1440,900"] = process.argv.slice(2);
const dir = resolve(folder);
const browser = process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
for (const d of ["home", "chrome", "shots"]) rmSync(`${dir}/${d}`, { recursive: true, force: true });
for (const d of ["home", "shots", "proj/orders-api", "proj/orders-web"]) mkdirSync(`${dir}/${d}`, { recursive: true });
const app = spawn(`${repo}/target/debug/workbench`, [], { cwd: `${dir}/proj`,
  env: { ...process.env, WORKBENCH_HOME: `${dir}/home`, WORKBENCH_AZ_BIN: `${repo}/checks/fake_az.py`, WORKBENCH_CLAUDE_BIN: `${repo}/checks/fake_claude.py`,
         WORKBENCH_NO_OPEN: "1", WORKBENCH_PORT: "4398", WORKBENCH_UI_DIR: `${repo}/ui` } });
const url = await new Promise((resolve) => app.stdout.on("data", (d) => { const m = /http:\/\/127\.0\.0\.1:\d+\/\?token=\w+/.exec(String(d)); if (m) resolve(m[0]); }));
const chrome = spawn(browser,
  ["--headless=new", "--remote-debugging-port=9377", `--user-data-dir=${dir}/chrome`, `--window-size=${size}`, "--no-first-run", "--disable-gpu", "about:blank"], { stdio: "ignore" });
let failed = false;
try {
  let target;
  for (let i = 0; i < 50 && !target; i++) { await sleep(200); try { target = (await (await fetch("http://127.0.0.1:9377/json")).json()).find((t) => t.type === "page"); } catch {} }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let next = 1; const waiting = new Map(); const problems = [];
  ws.onmessage = (m) => { const msg = JSON.parse(m.data);
    if (msg.id) waiting.get(msg.id)?.(msg);
    if (msg.method === "Runtime.exceptionThrown") problems.push(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
    if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") problems.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
    if (msg.method === "Log.entryAdded" && msg.params.entry.level === "error") problems.push(msg.params.entry.text + " " + (msg.params.entry.url ?? "")); };
  const send = (method, params = {}) => new Promise((r) => { const id = next++; waiting.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
  const run = async (expression) => { const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? "eval failed: " + expression); return r.result.result.value; };
  const until = async (expression, what) => { for (let i = 0; i < 100; i++) { if (await run(expression)) return; await sleep(100); } throw new Error("timed out waiting for " + what + "\n  notice: " + await run(`document.getElementById("notice").textContent`)); };
  const shot = async (name) => { await sleep(200); writeFileSync(`${dir}/shots/${name}.png`, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")); console.log("shot " + name); };
  const q = (s) => `document.querySelector(${JSON.stringify(s)})`;
  const click = (s) => run(`${q(s)}.click()`);
  const clickText = (s, text) => run(`[...document.querySelectorAll(${JSON.stringify(s)})].find((n) => n.textContent.includes(${JSON.stringify(text)})).click()`);
  const type = (s, value) => run(`(() => { const n = ${q(s)}; n.value = ${JSON.stringify(value)}; n.dispatchEvent(new Event("input", {bubbles: true})); })()`);
  const text = (s) => run(`${q(s)}?.innerText ?? "(missing)"`);
  const say = async (label, s) => console.log(`[${label}] ` + (await text(s)).replace(/\n+/g, " | ").slice(0, 600));
  const key = (k, extra = {}) => run(`(document.activeElement || document.body).dispatchEvent(new KeyboardEvent("keydown", {key: ${JSON.stringify(k)}, bubbles: true, ...${JSON.stringify(extra)}}))`);
  await send("Runtime.enable"); await send("Log.enable"); await send("Page.enable");
  await send("Page.navigate", { url });
  await until(`document.readyState === "complete"`, "page load");
  await run(`localStorage.setItem("workbench.lang", ${JSON.stringify(lang)}); localStorage.setItem("workbench.theme", "light")`);
  await send("Page.reload"); await sleep(400);
  await until(`document.readyState === "complete" && !!document.querySelector("#view-new textarea")`, "start screen");
  const { steps } = await import(process.env.STEPS || `${repo}/checks/ui_tour_steps.mjs`);
  await steps({ run, until, shot, click, clickText, type, text, say, key, sleep, dir, q });
  console.log("\nconsole problems: " + (problems.length ? problems.join(" || ") : "none"));
} catch (e) { failed = true; console.error("FAILED: " + e.message); }
finally { chrome.kill(); app.kill(); }
process.exit(failed ? 1 : 0);
