import { test } from "node:test";
import assert from "node:assert/strict";
import * as wnp from "../../music-island/connector/wnp.js";

const times = { createdAt: 1000, updatedAt: 2000, activeAt: 3000 };
const page = {
  title: "A | B",
  artist: "Artist",
  album: "",
  cover: "https://is1-ssl.mzstatic.com/image/thumb/x/512x512bb.jpg",
  state: wnp.StateMode.PLAYING,
  position: 12.6,
  duration: 200,
  volume: 80,
  canSetState: true,
  canSkipPrevious: true,
  canSkipNext: true,
  canSetPosition: true,
  canSetVolume: false,
};

test("a player is encoded as 26 fields with a trailing separator", () => {
  const player = wnp.toPlayer(7, wnp.sanitizePageState(page), times);
  const msg = wnp.playerAdded(player);
  assert.ok(msg.startsWith("0 7 "));
  const body = msg.slice(4);
  assert.ok(body.endsWith("|"));
  // Split on unescaped separators only.
  const tokens = body.slice(0, -1).split(/(?<!\\)\|/);
  assert.equal(tokens.length, wnp.FIELDS.length);
  const field = (name) => tokens[wnp.FIELDS.indexOf(name)];
  assert.equal(field("id"), "7");
  assert.equal(field("name"), "Apple Music");
  assert.equal(field("title"), "A \\| B");
  assert.equal(field("album"), "\u0001", "an empty string is sent as \\x01, not as 'not provided'");
  assert.equal(field("state"), "0");
  assert.equal(field("position"), "13");
  assert.equal(field("canSetVolume"), "0");
  assert.equal(field("repeat"), String(wnp.Repeat.NONE));
  assert.equal(field("activeAt"), "3000");
});

test("a partial update leaves unchanged fields empty and never carries the id", () => {
  const a = wnp.toPlayer(7, wnp.sanitizePageState(page), times);
  const b = { ...a, state: wnp.StateMode.PAUSED, position: 14 };
  const partial = wnp.diff(a, b);
  assert.deepEqual(Object.keys(partial).sort(), ["position", "state"]);
  const tokens = wnp.playerUpdated(7, partial).slice(4, -1).split("|");
  assert.equal(tokens.length, 26);
  assert.equal(tokens[wnp.FIELDS.indexOf("id")], "");
  assert.equal(tokens[wnp.FIELDS.indexOf("state")], "1");
  assert.equal(tokens.filter((t) => t !== "").length, 2);
});

test("other messages", () => {
  assert.equal(wnp.playerRemoved(7), "2 7");
  assert.equal(wnp.eventResult(42, true), "3 42 1");
  assert.equal(wnp.eventResult(42, false), "3 42 2");
  assert.equal(wnp.useDesktopPlayers(false), "4 0");
});

test("handshake", () => {
  assert.deepEqual(wnp.parseHandshake("ADAPTER_VERSION 0.0.1;WNPLIB_REVISION 3"), { version: "0.0.1", revision: "3" });
  assert.equal(wnp.parseHandshake("ADAPTER_VERSION 0.0.1"), null);
  assert.equal(wnp.parseHandshake("hello"), null);
});

test("events from the adapter", () => {
  assert.deepEqual(wnp.parseEvent("7 42 0 1"), { playerId: 7, eventId: 42, event: 0, data: 1 });
  assert.deepEqual(wnp.parseEvent("7 43 3 61.5"), { playerId: 7, eventId: 43, event: 3, data: 61.5 });
  for (const bad of ["", "7 42 0", "7 42 0 1 2", "a 42 0 1", "7 42 0 1e9", "7 42 0 NaN", " 7 42 0 1"]) {
    assert.equal(wnp.parseEvent(bad), null, bad);
  }
});

test("cover frames start with the player id as u32 little-endian", () => {
  const frame = wnp.coverFrame(0x01020304, new Uint8Array([0x89, 0x50]));
  assert.deepEqual([...frame], [4, 3, 2, 1, 0x89, 0x50]);
});

test("page state is checked at the trust boundary", () => {
  assert.equal(wnp.sanitizePageState(null), null);
  assert.equal(wnp.sanitizePageState("x"), null);
  const s = wnp.sanitizePageState({
    title: "x".repeat(5000),
    artist: 5,
    cover: "javascript:alert(1)",
    state: 9,
    position: -3,
    duration: Infinity,
    volume: 500,
    canSetState: "yes",
  });
  assert.equal(s.title.length, 512);
  assert.equal(s.artist, "");
  assert.equal(s.cover, "");
  assert.equal(s.state, wnp.StateMode.STOPPED);
  assert.equal(s.position, 0);
  assert.equal(s.duration, 0);
  assert.equal(s.volume, 100);
  assert.equal(s.canSetState, false);
});

test("covers only from Apple's CDN over https", () => {
  assert.ok(wnp.isAllowedCoverUrl("https://is1-ssl.mzstatic.com/a.jpg"));
  for (const bad of [
    "http://is1-ssl.mzstatic.com/a.jpg",
    "https://mzstatic.com.evil.example/a.jpg",
    "https://evilmzstatic.com/a.jpg",
    "https://user:pw@is1-ssl.mzstatic.com/a.jpg",
    "data:image/png;base64,AAAA",
    "",
  ]) {
    assert.equal(wnp.isAllowedCoverUrl(bad), false, bad);
  }
});
