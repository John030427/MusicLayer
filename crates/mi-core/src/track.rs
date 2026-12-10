//! WNP exposes no track id, so we derive one from normalized metadata.
//! Repeating the same song keeps the same id; command confirmation handles that case separately.

use serde::Serialize;

use crate::model::MediaState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct TrackId(pub u64);

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

pub fn fnv1a(bytes: &[u8]) -> u64 {
    fnv1a_extend(FNV_OFFSET, bytes)
}

fn fnv1a_extend(mut hash: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

impl TrackId {
    /// `None` when there is no title: nothing is playing or the page has not loaded metadata yet.
    pub fn derive(media: &MediaState) -> Option<TrackId> {
        let title = media.title.as_deref().map(normalize).filter(|t| !t.is_empty())?;
        let mut h = FNV_OFFSET;
        for part in [Some(title), media.artist.as_deref().map(normalize), media.album.as_deref().map(normalize)] {
            h = fnv1a_extend(h, part.unwrap_or_default().as_bytes());
            h = fnv1a_extend(h, &[0x1f]);
        }
        // Duration is part of the identity only when known; pages often report 0 while loading.
        if let Some(d) = media.duration_s.filter(|d| *d > 0) {
            h = fnv1a_extend(h, &d.to_le_bytes());
        }
        Some(TrackId(h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(title: &str, artist: &str, duration: Option<u32>) -> MediaState {
        MediaState {
            title: Some(title.into()),
            artist: Some(artist.into()),
            duration_s: duration,
            ..MediaState::default()
        }
    }

    #[test]
    fn normalizes_case_and_whitespace() {
        assert_eq!(
            TrackId::derive(&media("Hello  World", "A", Some(200))),
            TrackId::derive(&media("hello world ", "a", Some(200)))
        );
    }

    #[test]
    fn different_tracks_differ() {
        assert_ne!(TrackId::derive(&media("Song", "A", Some(200))), TrackId::derive(&media("Song", "B", Some(200))));
        assert_ne!(TrackId::derive(&media("Song", "A", Some(200))), TrackId::derive(&media("Song", "A", Some(201))));
    }

    #[test]
    fn unknown_duration_is_ignored() {
        assert_eq!(TrackId::derive(&media("Song", "A", None)), TrackId::derive(&media("Song", "A", Some(0))));
    }

    #[test]
    fn no_title_no_id() {
        assert_eq!(TrackId::derive(&MediaState::default()), None);
        assert_eq!(TrackId::derive(&media("  ", "A", None)), None);
    }

    #[test]
    fn field_boundaries_matter() {
        assert_ne!(TrackId::derive(&media("ab", "c", None)), TrackId::derive(&media("a", "bc", None)));
    }
}
