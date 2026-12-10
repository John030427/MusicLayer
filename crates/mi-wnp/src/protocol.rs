//! WebNowPlaying revision 3 wire format, as observed in the official library and extension
//! sources (see `docs/WNP-PROTOCOL.md` for the commits). Pure functions only; no I/O.

use thiserror::Error;

/// The protocol revision announced in the handshake. Only rev3 is supported.
pub const REVISION: &str = "3";
/// Number of `|`-separated fields in a player message.
pub const FIELD_COUNT: usize = 26;
/// The library truncates strings to 511 bytes; we cap fields at this many chars.
pub const MAX_FIELD_CHARS: usize = 512;
/// `"\x01"` encodes an explicitly empty string (an empty token means "not provided").
const EMPTY_STRING_MARKER: &str = "\u{1}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WnpState {
    Playing = 0,
    Paused = 1,
    Stopped = 2,
}

impl WnpState {
    fn from_code(n: i64) -> Option<Self> {
        match n {
            0 => Some(WnpState::Playing),
            1 => Some(WnpState::Paused),
            2 => Some(WnpState::Stopped),
            _ => None,
        }
    }
}

/// A full or partial player update. `None` = not present in this message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerPatch {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub state: Option<WnpState>,
    pub position: Option<u32>,
    pub duration: Option<u32>,
    pub volume: Option<u32>,
    pub rating: Option<i64>,
    pub repeat: Option<u32>,
    pub shuffle: Option<bool>,
    pub rating_system: Option<u32>,
    pub available_repeat: Option<u32>,
    pub can_set_state: Option<bool>,
    pub can_skip_previous: Option<bool>,
    pub can_skip_next: Option<bool>,
    pub can_set_position: Option<bool>,
    pub can_set_volume: Option<bool>,
    pub can_set_rating: Option<bool>,
    pub can_set_repeat: Option<bool>,
    pub can_set_shuffle: Option<bool>,
    pub created_at: Option<u64>,
    pub updated_at: Option<u64>,
    pub active_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    PlayerAdded { id: i64, patch: PlayerPatch },
    PlayerUpdated { id: i64, patch: PlayerPatch },
    PlayerRemoved { id: i64 },
    EventResult { event_id: u32, succeeded: bool },
    UseDesktopPlayers(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("empty message")]
    Empty,
    #[error("unknown message type {0:?}")]
    UnknownType(String),
    #[error("missing or invalid player id")]
    BadId,
    #[error("missing payload")]
    MissingPayload,
    #[error("field {index} ({name}) is invalid: {value:?}")]
    BadField { index: usize, name: &'static str, value: String },
    #[error("invalid event result")]
    BadEventResult,
    #[error("binary message too short")]
    ShortBinary,
}

const FIELD_NAMES: [&str; FIELD_COUNT] = [
    "id",
    "name",
    "title",
    "artist",
    "album",
    "cover",
    "state",
    "position",
    "duration",
    "volume",
    "rating",
    "repeat",
    "shuffle",
    "rating_system",
    "available_repeat",
    "can_set_state",
    "can_skip_previous",
    "can_skip_next",
    "can_set_position",
    "can_set_volume",
    "can_set_rating",
    "can_set_repeat",
    "can_set_shuffle",
    "created_at",
    "updated_at",
    "active_at",
];

/// Split on unescaped `|`. `\|` is a literal pipe; any other backslash is literal.
/// Each token: `None` if empty, otherwise the unescaped text.
pub fn split_fields(data: &str) -> Vec<Option<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '|' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    // Text after the last separator (normally empty because messages end with `|`).
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter().map(|t| if t.is_empty() { None } else { Some(t) }).collect()
}

fn parse_int(index: usize, raw: &str) -> Result<i64, ParseError> {
    let bad = || ParseError::BadField { index, name: FIELD_NAMES[index], value: raw.chars().take(32).collect() };
    if let Ok(n) = raw.trim().parse::<i64>() {
        return Ok(n);
    }
    // The extension rounds numbers, but be tolerant of a float slipping through.
    let f: f64 = raw.trim().parse().map_err(|_| bad())?;
    if !f.is_finite() {
        return Err(bad());
    }
    Ok(f.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64)
}

fn to_u32(n: i64) -> u32 {
    u32::try_from(n.max(0)).unwrap_or(u32::MAX)
}

fn to_string_field(raw: String) -> String {
    if raw == EMPTY_STRING_MARKER {
        return String::new();
    }
    if raw.chars().count() > MAX_FIELD_CHARS {
        raw.chars().take(MAX_FIELD_CHARS).collect()
    } else {
        raw
    }
}

pub fn parse_player_fields(data: &str) -> Result<PlayerPatch, ParseError> {
    let mut p = PlayerPatch::default();
    // Fields beyond FIELD_COUNT are ignored, like the official library does.
    for (index, token) in split_fields(data).into_iter().take(FIELD_COUNT).enumerate() {
        let Some(raw) = token else { continue };
        match index {
            1..=5 => {
                let s = Some(to_string_field(raw));
                match index {
                    1 => p.name = s,
                    2 => p.title = s,
                    3 => p.artist = s,
                    4 => p.album = s,
                    _ => p.cover_url = s,
                }
            }
            _ => {
                let n = parse_int(index, &raw)?;
                match index {
                    0 => p.id = Some(n),
                    6 => {
                        p.state = Some(WnpState::from_code(n).ok_or(ParseError::BadField {
                            index,
                            name: FIELD_NAMES[index],
                            value: raw,
                        })?)
                    }
                    7 => p.position = Some(to_u32(n)),
                    8 => p.duration = Some(to_u32(n)),
                    9 => p.volume = Some(to_u32(n).min(100)),
                    10 => p.rating = Some(n),
                    11 => p.repeat = Some(to_u32(n)),
                    12 => p.shuffle = Some(n != 0),
                    13 => p.rating_system = Some(to_u32(n)),
                    14 => p.available_repeat = Some(to_u32(n)),
                    15 => p.can_set_state = Some(n != 0),
                    16 => p.can_skip_previous = Some(n != 0),
                    17 => p.can_skip_next = Some(n != 0),
                    18 => p.can_set_position = Some(n != 0),
                    19 => p.can_set_volume = Some(n != 0),
                    20 => p.can_set_rating = Some(n != 0),
                    21 => p.can_set_repeat = Some(n != 0),
                    22 => p.can_set_shuffle = Some(n != 0),
                    23 => p.created_at = Some(u64::try_from(n.max(0)).unwrap_or(0)),
                    24 => p.updated_at = Some(u64::try_from(n.max(0)).unwrap_or(0)),
                    _ => p.active_at = Some(u64::try_from(n.max(0)).unwrap_or(0)),
                }
            }
        }
    }
    Ok(p)
}

fn parse_id(s: &str) -> Result<i64, ParseError> {
    s.trim().parse::<i64>().map_err(|_| ParseError::BadId)
}

pub fn parse_text(msg: &str) -> Result<Incoming, ParseError> {
    let msg = msg.trim_start_matches(' ');
    if msg.is_empty() {
        return Err(ParseError::Empty);
    }
    let (kind, rest) = msg.split_once(' ').ok_or(ParseError::MissingPayload)?;
    match kind {
        "0" | "1" => {
            let (id, fields) = rest.split_once(' ').ok_or(ParseError::MissingPayload)?;
            let id = parse_id(id)?;
            let patch = parse_player_fields(fields)?;
            Ok(if kind == "0" { Incoming::PlayerAdded { id, patch } } else { Incoming::PlayerUpdated { id, patch } })
        }
        "2" => Ok(Incoming::PlayerRemoved { id: parse_id(rest)? }),
        "3" => {
            let (event_id, result) = rest.split_once(' ').ok_or(ParseError::MissingPayload)?;
            let event_id: u32 = event_id.trim().parse().map_err(|_| ParseError::BadEventResult)?;
            let succeeded = match result.trim() {
                "1" => true,
                "2" => false,
                _ => return Err(ParseError::BadEventResult),
            };
            Ok(Incoming::EventResult { event_id, succeeded })
        }
        "4" => Ok(Incoming::UseDesktopPlayers(rest.trim() == "1")),
        other => Err(ParseError::UnknownType(other.chars().take(16).collect())),
    }
}

/// Binary frames carry a cover: `[u32 little-endian player id][PNG bytes]`.
pub fn parse_cover(bin: &[u8]) -> Result<(i64, &[u8]), ParseError> {
    if bin.len() < 4 {
        return Err(ParseError::ShortBinary);
    }
    let id = u32::from_le_bytes([bin[0], bin[1], bin[2], bin[3]]);
    Ok((i64::from(id), &bin[4..]))
}

pub const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

pub fn is_png(data: &[u8]) -> bool {
    data.starts_with(&PNG_SIGNATURE)
}

/// The first message an adapter sends after the WebSocket opens.
pub fn encode_handshake(adapter_version: &str) -> String {
    format!("ADAPTER_VERSION {adapter_version};WNPLIB_REVISION {REVISION}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireEvent {
    SetState(WnpState),
    SkipPrevious,
    SkipNext,
    SetPosition(u32),
}

/// `<player_id> <event_id> <event> <data>`
pub fn encode_event(player_id: i64, event_id: u32, event: WireEvent) -> String {
    let (code, data) = match event {
        WireEvent::SetState(s) => (0, s as u32),
        WireEvent::SkipPrevious => (1, 0),
        WireEvent::SkipNext => (2, 0),
        WireEvent::SetPosition(sec) => (3, sec),
    };
    format!("{player_id} {event_id} {code} {data}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a message the way the extension's `makePlayerData` does.
    pub(crate) fn make_fields(values: &[&str]) -> String {
        let mut s = values
            .iter()
            .map(|v| if v.is_empty() { "\u{1}".to_string() } else { v.replace('|', "\\|") })
            .collect::<Vec<_>>()
            .join("|");
        s.push('|');
        s
    }

    const FULL: [&str; 26] = [
        "3",
        "Apple Music",
        "Song | Title",
        "Artist",
        "Album",
        "https://example.invalid/a.jpg",
        "0",
        "42",
        "215",
        "80",
        "0",
        "1",
        "0",
        "0",
        "7",
        "1",
        "1",
        "1",
        "1",
        "1",
        "0",
        "1",
        "1",
        "1700000000000",
        "1700000000500",
        "1700000000600",
    ];

    #[test]
    fn parses_full_player_added() {
        let msg = format!("0 3 {}", make_fields(&FULL));
        let Incoming::PlayerAdded { id, patch } = parse_text(&msg).unwrap() else { panic!() };
        assert_eq!(id, 3);
        assert_eq!(patch.id, Some(3));
        assert_eq!(patch.name.as_deref(), Some("Apple Music"));
        assert_eq!(patch.title.as_deref(), Some("Song | Title"), "escaped pipe");
        assert_eq!(patch.state, Some(WnpState::Playing));
        assert_eq!(patch.position, Some(42));
        assert_eq!(patch.duration, Some(215));
        assert_eq!(patch.volume, Some(80));
        assert_eq!(patch.available_repeat, Some(7));
        assert_eq!(patch.can_set_rating, Some(false));
        assert_eq!(patch.can_skip_next, Some(true));
        assert_eq!(patch.active_at, Some(1_700_000_000_600));
    }

    #[test]
    fn partial_update_leaves_missing_fields_none() {
        // makePlayerData(partialPlayer): undefined values join as empty strings.
        let mut fields = vec![""; 26].into_iter().map(String::from).collect::<Vec<_>>();
        fields[6] = "1".into();
        fields[7] = "43".into();
        let msg = format!("1 3 {}|", fields.join("|"));
        let Incoming::PlayerUpdated { id, patch } = parse_text(&msg).unwrap() else { panic!() };
        assert_eq!(id, 3);
        assert_eq!(patch.state, Some(WnpState::Paused));
        assert_eq!(patch.position, Some(43));
        assert_eq!(patch.title, None);
        assert_eq!(patch.id, None);
    }

    #[test]
    fn explicit_empty_string_marker() {
        let mut v = FULL;
        v[4] = "";
        let msg = format!("0 1 {}", make_fields(&v));
        let Incoming::PlayerAdded { patch, .. } = parse_text(&msg).unwrap() else { panic!() };
        assert_eq!(patch.album.as_deref(), Some(""));
    }

    #[test]
    fn other_backslashes_are_literal() {
        let f = split_fields(r"a\b|c\\|d|");
        assert_eq!(f, vec![Some(r"a\b".into()), Some(r"c\|d".into())]);
    }

    #[test]
    fn floats_are_rounded_and_negatives_clamped() {
        let mut v = FULL;
        v[7] = "12.6";
        v[8] = "-5";
        let msg = format!("0 1 {}", make_fields(&v));
        let Incoming::PlayerAdded { patch, .. } = parse_text(&msg).unwrap() else { panic!() };
        assert_eq!(patch.position, Some(13));
        assert_eq!(patch.duration, Some(0));
    }

    #[test]
    fn rejects_garbage_numbers_and_states() {
        let mut v = FULL;
        v[7] = "abc";
        assert!(matches!(parse_text(&format!("0 1 {}", make_fields(&v))), Err(ParseError::BadField { index: 7, .. })));
        let mut v = FULL;
        v[6] = "9";
        assert!(matches!(parse_text(&format!("0 1 {}", make_fields(&v))), Err(ParseError::BadField { index: 6, .. })));
        let mut v = FULL;
        v[7] = "NaN";
        assert!(parse_text(&format!("0 1 {}", make_fields(&v))).is_err());
    }

    #[test]
    fn long_strings_are_truncated() {
        let long = "x".repeat(5000);
        let mut v = FULL;
        v[2] = &long;
        let Incoming::PlayerAdded { patch, .. } = parse_text(&format!("0 1 {}", make_fields(&v))).unwrap() else {
            panic!()
        };
        assert_eq!(patch.title.unwrap().chars().count(), MAX_FIELD_CHARS);
    }

    #[test]
    fn extra_fields_are_ignored() {
        let msg = format!("0 1 {}extra|more|", make_fields(&FULL));
        assert!(parse_text(&msg).is_ok());
    }

    #[test]
    fn other_message_types() {
        assert_eq!(parse_text("2 7").unwrap(), Incoming::PlayerRemoved { id: 7 });
        assert_eq!(parse_text("3 12 1").unwrap(), Incoming::EventResult { event_id: 12, succeeded: true });
        assert_eq!(parse_text("3 12 2").unwrap(), Incoming::EventResult { event_id: 12, succeeded: false });
        assert_eq!(parse_text("4 1").unwrap(), Incoming::UseDesktopPlayers(true));
        assert_eq!(parse_text("4 0").unwrap(), Incoming::UseDesktopPlayers(false));
    }

    #[test]
    fn malformed_messages() {
        assert_eq!(parse_text(""), Err(ParseError::Empty));
        assert!(matches!(parse_text("9 1 2"), Err(ParseError::UnknownType(_))));
        assert_eq!(parse_text("0"), Err(ParseError::MissingPayload));
        assert_eq!(parse_text("0 x a|"), Err(ParseError::BadId));
        assert_eq!(parse_text("3 1 0"), Err(ParseError::BadEventResult));
        assert_eq!(parse_text("3 -1 1"), Err(ParseError::BadEventResult));
        assert!(matches!(parse_text("Version:0.5"), Err(ParseError::MissingPayload | ParseError::UnknownType(_))));
    }

    #[test]
    fn cover_frames() {
        let mut bin = 5u32.to_le_bytes().to_vec();
        bin.extend_from_slice(&PNG_SIGNATURE);
        let (id, png) = parse_cover(&bin).unwrap();
        assert_eq!(id, 5);
        assert!(is_png(png));
        assert_eq!(parse_cover(&[1, 2]), Err(ParseError::ShortBinary));
        assert!(!is_png(b"GIF89a"));
    }

    #[test]
    fn encodes_handshake_and_events() {
        assert_eq!(encode_handshake("0.0.1"), "ADAPTER_VERSION 0.0.1;WNPLIB_REVISION 3");
        assert_eq!(encode_event(3, 17, WireEvent::SetState(WnpState::Paused)), "3 17 0 1");
        assert_eq!(encode_event(3, 18, WireEvent::SetState(WnpState::Playing)), "3 18 0 0");
        assert_eq!(encode_event(3, 19, WireEvent::SkipPrevious), "3 19 1 0");
        assert_eq!(encode_event(3, 20, WireEvent::SkipNext), "3 20 2 0");
        assert_eq!(encode_event(3, 21, WireEvent::SetPosition(90)), "3 21 3 90");
    }
}
