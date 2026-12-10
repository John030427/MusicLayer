// End to end on Linux/X11: the real MusicIsland desktop app, Chromium with the extension, and the
// test-only mock Apple Music page. Drives the real global hotkeys and real clicks on the island
// with xdotool. Runs only when MI_DESKTOP points at the app binary and DISPLAY is set (CI uses
// xvfb-run). Windows-only behaviour (no focus stealing, fullscreen hiding, tray) is NOT covered:
// see docs/PHASE0-RUNBOOK.md.
"use strict";

const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { chromium } = require("playwright");

const APP = process.env.MI_DESKTOP;
const EXTENSION = path.resolve(__dirname, "../../music-island");
const EXTENSION_ID = "kcoejfcmhdjaogmgecodpfdcmojmmplp";
const MOCK_PAGE = fs.readFileSync(path.join(__dirname, "../fixtures/apple-music-mock.html"));
const COVER = fs.readFileSync(path.resolve(__dirname, "../../../apps/desktop/icons/icon.png"));
const skip = !APP || !process.env.DISPLAY ? "set MI_DESKTOP and DISPLAY (e.g. xvfb-run) to run" : false;

let tmp;
let app;
let appLog = "";
let context;
let port;
const coverRequests = [];

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const xdo = (...args) => execFileSync("xdotool", args).toString().trim();

function freePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.once("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const { port } = srv.address();
      srv.close(() => resolve(port));
    });
  });
}

async function until(what, fn, ms = 15_000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await fn();
    if (last) return last;
    await sleep(150);
  }
  throw new Error(`timed out waiting for ${what}; app log:\n${appLog}`);
}

function islandGeometry() {
  const id = xdo("search", "--name", "^MusicIsland$").split("\n")[0];
  const out = xdo("getwindowgeometry", id);
  const [, x, y] = /Position: (-?\d+),(-?\d+)/.exec(out);
  const [, w, h] = /Geometry: (\d+)x(\d+)/.exec(out);
  return { x: +x, y: +y, w: +w, h: +h };
}

/**
 * Hover the collapsed island until it expands. A second pass moves out and back in: on a slow CI
 * machine the first pointer move can reach WebKitGTK before it tracks the window (seen once in
 * CI); a user would simply move the mouse again. Logged so a regression stays visible.
 */
async function hoverUntilExpanded(g0) {
  for (let attempt = 1; attempt <= 2; attempt++) {
    xdo("mousemove", String(g0.x + 120), String(g0.y + 20));
    xdo("mousemove", String(g0.x + 124), String(g0.y + 22));
    try {
      return await until("expanded island", () => {
        const g = islandGeometry();
        return g.w === 360 && g.h === 152 ? g : null;
      }, 5_000);
    } catch (e) {
      if (attempt === 2) throw e;
      console.log("# hover did not expand the island on the first pass; moving out and back in");
      xdo("mousemove", String(g0.x + 120), "700");
      await sleep(600);
    }
  }
}

const screen = () => {
  const [, w] = /dimensions:\s+(\d+)x(\d+)/.exec(execFileSync("xdpyinfo").toString());
  return { w: +w };
};

before(async () => {
  if (skip) return;
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "mi-desktop-e2e-"));
  port = await freePort();
  fs.writeFileSync(path.join(tmp, "config.json"), JSON.stringify({ schema_version: 1, adapter: { port } }));
  app = spawn(APP, [], {
    env: { ...process.env, MUSIC_ISLAND_CONFIG: path.join(tmp, "config.json") },
    stdio: ["ignore", "pipe", "pipe"],
  });
  app.stdout.on("data", (d) => (appLog += d));
  app.stderr.on("data", (d) => (appLog += d));
  await until("adapter", () => appLog.includes(`adapter listening on 127.0.0.1:${port}`));

  context = await chromium.launchPersistentContext(path.join(tmp, "profile"), {
    channel: "chromium",
    headless: true,
    args: [`--disable-extensions-except=${EXTENSION}`, `--load-extension=${EXTENSION}`],
  });
  await context.route("https://music.apple.com/**", (r) =>
    r.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: MOCK_PAGE }));
  await context.route("https://*.mzstatic.com/**", (r) => {
    coverRequests.push(r.request().url());
    return r.fulfill({ status: 200, contentType: "image/png", body: COVER });
  });
  let [sw] = context.serviceWorkers();
  sw ??= await context.waitForEvent("serviceworker");
  await sw.evaluate((p) => chrome.storage.local.set({ adapterPort: p }), port);
});

after(async () => {
  await context?.close();
  if (app && app.exitCode === null) app.kill();
  if (tmp) fs.rmSync(tmp, { recursive: true, force: true });
});

test("island, hotkeys and clicks control the page through the extension", { skip, timeout: 120_000 }, async () => {
  // Collapsed island at the top centre before anything connects.
  const g0 = await until("collapsed island", () => {
    const g = islandGeometry();
    return g.w === 240 && g.h === 42 ? g : null;
  });
  assert.equal(g0.x, Math.floor((screen().w - 240) / 2));
  assert.equal(g0.y, 6);

  const page = await context.newPage();
  // The page variant without MusicKit.formatArtworkURL (real device E02).
  await page.goto("https://music.apple.com/us/album/mock?variant=plain");
  await page.evaluate(() => MusicKit.getInstance().play());
  const mk = () =>
    page.evaluate(() => ({ track: MusicKit.getInstance().nowPlayingItem.attributes.name, playing: MusicKit.getInstance().isPlaying }));
  await until("Ready", () => appLog.includes("status Ready"));

  // The cover came from the artwork template and reached the desktop side.
  const popup = await context.newPage();
  await popup.goto(`chrome-extension://${EXTENSION_ID}/popup.html`);
  await until("cover sent", async () => /已发送/.test(await popup.textContent("#cover")));
  assert.ok(coverRequests.some((u) => u.endsWith("/512x512bb.jpg")), coverRequests.join("\n"));
  await popup.close();

  // Hover expands, leaving collapses (PRD §4.1 timings: 180 ms / 450 ms).
  const g1 = await hoverUntilExpanded(g0);
  xdo("mousemove", String(g0.x + 120), "700");
  await until("collapsed again", () => islandGeometry().h === 42);

  // Real global hotkeys (PRD §5 defaults).
  xdo("key", "ctrl+alt+shift+space");
  await until("paused by hotkey", async () => (await mk()).playing === false);
  const before = (await mk()).track;
  xdo("key", "ctrl+alt+shift+Next");
  await until("next track by hotkey", async () => (await mk()).track !== before);

  // A real click on the island's play button; the island must not stay expanded afterwards.
  await hoverUntilExpanded(g0);
  xdo("mousemove", String(g1.x + 286), String(g1.y + 122));
  xdo("click", "1");
  await until("playing by click", async () => (await mk()).playing === true);
  xdo("mousemove", String(g0.x + 120), "700");
  await until("collapsed after click", () => islandGeometry().h === 42);

  // Closing the tab is reported; the island does not keep controlling it.
  await page.close();
  await until("NoSource after tab closed", () => appLog.lastIndexOf("status NoSource") > appLog.lastIndexOf("status Ready"));
});
