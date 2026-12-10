// WebNowPlaying revision 3, the format the desktop adapter (crates/mi-wnp) speaks.
// Encoding mirrors the official extension's makePlayerData (see docs/WNP-PROTOCOL.md).
// Pure functions only, so they can be unit-tested in Node.

export const REVISION = "3";
export const APPLE_MUSIC = "Apple Music";

export const StateMode = Object.freeze({ PLAYING: 0, PAUSED: 1, STOPPED: 2 });
export const Event = Object.freeze({ SET_STATE: 0, SKIP_PREVIOUS: 1, SKIP_NEXT: 2, SET_POSITION: 3, SET_VOLUME: 4 });
export const Repeat = Object.freeze({ NONE: 1, ALL: 2, ONE: 4 });

export const FIELDS = Object.freeze([
  "id", "name", "title", "artist", "album", "cover", "state", "position", "duration", "volume",
  "rating", "repeat", "shuffle", "ratingSystem", "availableRepeat",
  "canSetState", "canSkipPrevious", "canSkipNext", "canSetPosition", "canSetVolume",
  "canSetRating", "canSetRepeat", "canSetShuffle", "createdAt", "updatedAt", "activeAt",
]);

const MAX_TEXT = 512;

function encodeValue(value) {
  if (value === undefined || value === null) return ""; // empty token = "not provided"
  if (typeof value === "string") return value.length === 0 ? "\u0001" : value.replaceAll("|", "\\|");
  if (typeof value === "boolean") return value ? "1" : "0";
  if (typeof value === "number") return Number.isFinite(value) ? String(Math.round(value)) : "";
  return "";
}

/** All 26 fields, `|`-separated with a trailing `|`. Missing keys become empty tokens. */
export function encodeFields(player) {
  return FIELDS.map((key) => encodeValue(player[key])).join("|") + "|";
}

/** Fields of `next` that differ from `prev` (the id is never part of a partial update). */
export function diff(prev, next) {
  const out = {};
  for (const key of FIELDS) {
    if (key !== "id" && next[key] !== prev[key]) out[key] = next[key];
  }
  return out;
}

export const playerAdded = (player) => `0 ${player.id} ${encodeFields(player)}`;
export const playerUpdated = (id, partial) => `1 ${id} ${encodeFields(partial)}`;
export const playerRemoved = (id) => `2 ${id}`;
export const eventResult = (eventId, ok) => `3 ${eventId} ${ok ? 1 : 2}`;
/** Also sent periodically as a keepalive: it is valid rev3 and idempotent. */
export const useDesktopPlayers = (on) => `4 ${on ? 1 : 0}`;

/** `ADAPTER_VERSION <version>;WNPLIB_REVISION <revision>` */
export function parseHandshake(text) {
  const m = /^ADAPTER_VERSION (\S+);WNPLIB_REVISION (\S+)$/.exec(text);
  return m ? { version: m[1], revision: m[2] } : null;
}

/** `<player_id> <event_id> <event> <data>` sent by the adapter. */
export function parseEvent(text) {
  const m = /^(\d{1,15}) (\d{1,10}) (\d{1,3}) (-?\d{1,10}(?:\.\d+)?)$/.exec(text);
  if (!m) return null;
  return { playerId: Number(m[1]), eventId: Number(m[2]), event: Number(m[3]), data: Number(m[4]) };
}

/** Binary cover frame: u32 little-endian player id, then the PNG bytes. */
export function coverFrame(id, png) {
  const out = new Uint8Array(4 + png.byteLength);
  new DataView(out.buffer).setUint32(0, id, true);
  out.set(png, 4);
  return out;
}

const text = (v) => (typeof v === "string" ? v.slice(0, MAX_TEXT) : "");
const count = (v, max) => (typeof v === "number" && Number.isFinite(v) ? Math.min(Math.max(v, 0), max) : 0);
const flag = (v) => v === true;

/** What the page script reported, checked at the trust boundary. `null` = no player in the page. */
export function sanitizePageState(raw) {
  if (!raw || typeof raw !== "object") return null;
  const state = [StateMode.PLAYING, StateMode.PAUSED, StateMode.STOPPED].includes(raw.state)
    ? raw.state
    : StateMode.STOPPED;
  const cover = text(raw.cover);
  return {
    title: text(raw.title),
    artist: text(raw.artist),
    album: text(raw.album),
    cover: isAllowedCoverUrl(cover) ? cover : "",
    state,
    position: count(raw.position, 1e7),
    duration: count(raw.duration, 1e7),
    volume: count(raw.volume, 100),
    canSetState: flag(raw.canSetState),
    canSkipPrevious: flag(raw.canSkipPrevious),
    canSkipNext: flag(raw.canSkipNext),
    canSetPosition: flag(raw.canSetPosition),
    canSetVolume: flag(raw.canSetVolume),
  };
}

/** Only Apple's artwork CDN over https; never credentials in the URL. */
export function isAllowedCoverUrl(value) {
  try {
    const url = new URL(value);
    return url.protocol === "https:" && url.hostname.endsWith(".mzstatic.com") && !url.username && !url.password;
  } catch {
    return false;
  }
}

/** Full rev3 player for a tab. Apple Music has no rating; repeat/shuffle are not exposed. */
export function toPlayer(id, state, times) {
  return {
    id,
    name: APPLE_MUSIC,
    ...state,
    rating: 0,
    repeat: Repeat.NONE,
    shuffle: false,
    ratingSystem: 0,
    availableRepeat: Repeat.NONE,
    canSetRating: false,
    canSetRepeat: false,
    canSetShuffle: false,
    createdAt: times.createdAt,
    updatedAt: times.updatedAt,
    activeAt: times.activeAt,
  };
}
