// End to end: Chromium loads extensions/music-island, a mock Apple Music page (test only) stands
// in for music.apple.com, and the real mi-probe adapter sends commands through the extension.
// Proves the wiring and protocol on Linux/Windows CI. It is NOT a real-device result: the real
// Apple Music page, sign-in and Windows behaviour are covered by docs/PHASE0-RUNBOOK.md.
"use strict";

const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const zlib = require("node:zlib");
const { chromium } = require("playwright");

const ROOT = path.resolve(__dirname, "../../..");
const EXTENSION = path.resolve(__dirname, "../../music-island");
const MOCK_PAGE = fs.readFileSync(path.join(__dirname, "../fixtures/apple-music-mock.html"));
const EXTENSION_ID = "kcoejfcmhdjaogmgecodpfdcmojmmplp";
const EXE = process.platform === "win32" ? ".exe" : "";
const PROBE = process.env.MI_PROBE || path.join(ROOT, "target", "debug", `mi-probe${EXE}`);

let tmp;
let context;
let port;
const coverRequests = [];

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

/** A large (uncompressed) gradient PNG, far above the adapter's 2 MiB cover limit. */
function bigPng(size) {
  const crc = (buf) => zlib.crc32(buf);
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const sum = Buffer.alloc(4);
    sum.writeUInt32BE(crc(body));
    return Buffer.concat([len, body, sum]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  const raw = Buffer.alloc(size * (1 + size * 3));
  for (let y = 0; y < size; y++) {
    const row = y * (1 + size * 3);
    for (let x = 0; x < size; x++) {
      const o = row + 1 + x * 3;
      raw[o] = (x * 255) / size;
      raw[o + 1] = (y * 255) / size;
      raw[o + 2] = 160;
    }
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw, { level: 0 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function startProbe(name, args) {
  const report = path.join(tmp, `${name}.json`);
  const child = spawn(PROBE, ["--port", String(port), "--config", path.join(tmp, "config.json"), "--report", report, ...args], {
    stdio: ["ignore", "pipe", "pipe"],
  });
  probes.push(child);
  let out = "";
  const listeners = new Set();
  const onData = (d) => {
    out += d.toString();
    for (const l of listeners) l();
  };
  child.stdout.on("data", onData);
  child.stderr.on("data", onData);
  const exited = new Promise((resolve) => child.on("exit", (code) => resolve(code)));
  return {
    child,
    report,
    output: () => out,
    exited,
    waitFor(regex, ms) {
      return new Promise((resolve, reject) => {
        const check = () => {
          if (regex.test(out)) {
            listeners.delete(check);
            clearTimeout(timer);
            resolve();
          }
        };
        const timer = setTimeout(() => {
          listeners.delete(check);
          reject(new Error(`timed out waiting for ${regex} in mi-probe output:\n${out}`));
        }, ms);
        listeners.add(check);
        check();
      });
    },
  };
}

async function finished(probe, ms) {
  let timer;
  const code = await Promise.race([
    probe.exited,
    new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error(`mi-probe did not finish:\n${probe.output()}`)), ms);
    }),
  ]).finally(() => clearTimeout(timer));
  assert.equal(code, 0, probe.output());
  return JSON.parse(fs.readFileSync(probe.report, "utf8"));
}

function assertAllConfirmed(report, expectedKinds) {
  const kinds = new Set();
  for (const { record } of report.commands) {
    kinds.add(record.kind.kind);
    assert.equal(record.status.status, "confirmed", `command not confirmed: ${JSON.stringify(record)}`);
  }
  for (const k of expectedKinds) assert.ok(kinds.has(k), `no ${k} command in ${[...kinds]}`);
}

before(async () => {
  if (!process.env.MI_PROBE) {
    execFileSync("cargo", ["build", "-p", "mi-probe", "--locked"], { cwd: ROOT, stdio: "inherit" });
  }
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "mi-ext-e2e-"));
  port = await freePort();
  context = await chromium.launchPersistentContext(path.join(tmp, "profile"), {
    channel: "chromium",
    headless: true,
    args: [`--disable-extensions-except=${EXTENSION}`, `--load-extension=${EXTENSION}`],
  });
  const cover = bigPng(1600);
  await context.route("https://music.apple.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: MOCK_PAGE }));
  // Same mock on another site: the extension must ignore it.
  await context.route("https://www.example.com/**", (route) =>
    route.fulfill({ status: 200, contentType: "text/html; charset=utf-8", body: MOCK_PAGE }));
  await context.route("https://*.mzstatic.com/**", (route) => {
    coverRequests.push(route.request().url());
    return route.fulfill({ status: 200, contentType: "image/png", body: cover });
  });
});

const probes = [];

after(async () => {
  for (const p of probes) if (p.exitCode === null) p.kill();
  await context?.close();
  if (tmp) fs.rmSync(tmp, { recursive: true, force: true });
});

test("the extension controls the page through the desktop adapter and reconnects", { timeout: 180_000 }, async () => {
  let [sw] = context.serviceWorkers();
  sw ??= await context.waitForEvent("serviceworker");
  assert.equal(new URL(sw.url()).host, EXTENSION_ID, "the manifest key fixes the extension ID");
  await sw.evaluate((p) => chrome.storage.local.set({ adapterPort: p }), port);

  // Phase 1: connect, report, control.
  const first = startProbe("first", ["auto", "--rounds", "2", "--include-seek", "--gap-ms", "300", "--wait-s", "60", "--yes"]);
  const other = await context.newPage();
  await other.goto("https://www.example.com/not-apple-music");
  const page = await context.newPage();
  await page.goto("https://music.apple.com/us/album/mock");
  await page.evaluate(() => MusicKit.getInstance().play());

  const r1 = await finished(first, 90_000);
  assert.equal(r1.commands.length, 10);
  assertAllConfirmed(r1, ["toggle_play_pause", "next", "previous", "seek"]);
  assert.deepEqual(r1.sources_seen.map((s) => s.name), ["Apple Music"], "only the Apple Music tab is reported");
  const d1 = r1.diagnostics;
  assert.equal(d1.accepted_total, 1);
  assert.deepEqual(d1.rejected_origins, {});
  assert.equal(d1.parse_errors, 0);
  assert.equal(d1.oversized_covers, 0, "covers are scaled down before sending");
  assert.ok(d1.accepted_covers >= 1, "a cover arrived");
  assert.ok(coverRequests.length >= 1 && coverRequests.every((u) => u.includes("512x512")), coverRequests.join("\n"));

  const calls = await page.evaluate(() => window.__mock.calls);
  for (const name of ["pause", "play", "skipToNextItem", "skipToPreviousItem", "seekToTime"]) {
    assert.ok(calls.includes(name), `MusicKit.${name} was not called: ${calls}`);
  }
  assert.deepEqual(await other.evaluate(() => window.__mock.calls), [], "the other site was never touched");

  // Phase 2: the desktop app restarts; the extension finds it again without a page reload.
  const second = startProbe("second", ["auto", "--rounds", "1", "--gap-ms", "1500", "--wait-s", "40", "--yes"]);
  await second.waitFor(/\[auto\] 开始/, 40_000);
  const popup = await context.newPage();
  await popup.goto(`chrome-extension://${EXTENSION_ID}/popup.html`);
  await popup.locator('#state[data-state="connected"]').waitFor({ timeout: 5_000 });
  assert.match(await popup.locator("#tabs").innerText(), /1$/);
  await popup.close();
  const r2 = await finished(second, 60_000);
  assert.equal(r2.commands.length, 4);
  assertAllConfirmed(r2, ["toggle_play_pause", "next", "previous"]);
});
