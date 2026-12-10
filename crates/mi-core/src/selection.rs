//! Source selection (PRD F02, US-05). We persist a *rule*, never a session-scoped source key.

use serde::{Deserialize, Serialize};

use crate::model::{ProviderKind, SourceInfo, SourceKey, APPLE_MUSIC_NAME};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionRule {
    pub provider: ProviderKind,
    pub name: String,
    /// Browser the user picked last time; used only to break ties between equal candidates.
    pub preferred_browser: Option<String>,
}

impl Default for SelectionRule {
    fn default() -> Self {
        SelectionRule { provider: ProviderKind::Wnp, name: APPLE_MUSIC_NAME.to_string(), preferred_browser: None }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionPolicy {
    /// PRD §8 open question. Off by default: only Apple Music sources can be controlled.
    pub allow_non_apple_sources: bool,
}

impl SelectionPolicy {
    /// Whether commands may ever be sent to this source.
    pub fn is_controllable(&self, info: &SourceInfo) -> bool {
        info.is_target() || (self.allow_non_apple_sources && info.origin_trusted)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Selection {
    Selected {
        key: SourceKey,
        manual: bool,
    },
    /// Several sources match the rule equally; the user must choose. Commands are rejected meanwhile.
    Ambiguous {
        candidates: Vec<SourceKey>,
    },
    None,
}

impl Selection {
    pub fn selected_key(&self) -> Option<&SourceKey> {
        match self {
            Selection::Selected { key, .. } => Some(key),
            _ => None,
        }
    }
}

/// A source as seen by the selector: its identity and whether it is playing right now.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub info: &'a SourceInfo,
    pub playing: bool,
}

/// Pick a source for the rule among `sources`. Never picks a source that is not controllable.
///
/// Tie-breakers, in order: the preferred browser (if exactly one matches), then the only
/// candidate that is playing. Anything else is ambiguous and must be resolved by the user.
pub fn auto_select<'a>(
    rule: &SelectionRule,
    policy: &SelectionPolicy,
    sources: impl IntoIterator<Item = Candidate<'a>>,
) -> Selection {
    let mut candidates: Vec<Candidate<'a>> = sources
        .into_iter()
        .filter(|c| c.info.provider == rule.provider && c.info.name == rule.name && policy.is_controllable(c.info))
        .collect();
    candidates.sort_by(|a, b| a.info.key.cmp(&b.info.key));

    let only = |cs: Vec<Candidate<'a>>| -> Option<SourceKey> {
        match cs.as_slice() {
            [one] => Some(one.info.key.clone()),
            _ => None,
        }
    };

    if candidates.len() > 1 {
        if let Some(pref) = &rule.preferred_browser {
            let preferred = candidates.iter().copied().filter(|c| c.info.browser.as_deref() == Some(pref.as_str()));
            if let Some(key) = only(preferred.collect()) {
                return Selection::Selected { key, manual: false };
            }
        }
        if let Some(key) = only(candidates.iter().copied().filter(|c| c.playing).collect()) {
            return Selection::Selected { key, manual: false };
        }
        return Selection::Ambiguous { candidates: candidates.iter().map(|c| c.info.key.clone()).collect() };
    }

    match candidates.first() {
        Some(c) => Selection::Selected { key: c.info.key.clone(), manual: false },
        None => Selection::None,
    }
}

/// The rule to persist after the user explicitly chose `info`.
pub fn rule_for_manual_choice(info: &SourceInfo) -> SelectionRule {
    SelectionRule { provider: info.provider, name: info.name.clone(), preferred_browser: info.browser.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Platform;

    fn pick(rule: &SelectionRule, policy: &SelectionPolicy, sources: &[SourceInfo]) -> Selection {
        auto_select(rule, policy, sources.iter().map(|info| Candidate { info, playing: false }))
    }

    fn src(key: &str, name: &str, browser: Option<&str>, trusted: bool) -> SourceInfo {
        SourceInfo {
            key: SourceKey(key.into()),
            provider: ProviderKind::Wnp,
            name: name.into(),
            platform: Platform::Web,
            browser: browser.map(Into::into),
            origin_trusted: trusted,
        }
    }

    #[test]
    fn single_apple_music_is_selected() {
        let sources = [src("a", "YouTube", None, true), src("b", APPLE_MUSIC_NAME, Some("Edge"), true)];
        let sel = pick(&SelectionRule::default(), &SelectionPolicy::default(), &sources);
        assert_eq!(sel, Selection::Selected { key: SourceKey("b".into()), manual: false });
    }

    #[test]
    fn non_apple_sources_are_never_auto_selected() {
        let sources = [src("a", "YouTube", None, true), src("b", "Spotify", None, true)];
        assert_eq!(pick(&SelectionRule::default(), &SelectionPolicy::default(), &sources), Selection::None);
    }

    #[test]
    fn untrusted_origin_is_never_selected() {
        let sources = [src("a", APPLE_MUSIC_NAME, None, false)];
        assert_eq!(pick(&SelectionRule::default(), &SelectionPolicy::default(), &sources), Selection::None);
    }

    #[test]
    fn two_apple_music_tabs_are_ambiguous() {
        let sources =
            [src("b", APPLE_MUSIC_NAME, Some("Chrome"), true), src("a", APPLE_MUSIC_NAME, Some("Chrome"), true)];
        let sel = pick(&SelectionRule::default(), &SelectionPolicy::default(), &sources);
        assert_eq!(sel, Selection::Ambiguous { candidates: vec![SourceKey("a".into()), SourceKey("b".into())] });
    }

    #[test]
    fn preferred_browser_breaks_tie() {
        let sources =
            [src("a", APPLE_MUSIC_NAME, Some("Chrome"), true), src("b", APPLE_MUSIC_NAME, Some("Edge"), true)];
        let rule = SelectionRule { preferred_browser: Some("Edge".into()), ..SelectionRule::default() };
        let sel = pick(&rule, &SelectionPolicy::default(), &sources);
        assert_eq!(sel, Selection::Selected { key: SourceKey("b".into()), manual: false });
    }

    #[test]
    fn preferred_browser_does_not_resolve_same_browser_tie() {
        let sources = [src("a", APPLE_MUSIC_NAME, Some("Edge"), true), src("b", APPLE_MUSIC_NAME, Some("Edge"), true)];
        let rule = SelectionRule { preferred_browser: Some("Edge".into()), ..SelectionRule::default() };
        assert!(matches!(pick(&rule, &SelectionPolicy::default(), &sources), Selection::Ambiguous { .. }));
    }

    #[test]
    fn non_apple_rule_requires_policy() {
        let sources = [src("a", "YouTube", None, true)];
        let rule = SelectionRule { name: "YouTube".into(), ..SelectionRule::default() };
        assert_eq!(pick(&rule, &SelectionPolicy::default(), &sources), Selection::None);
        let policy = SelectionPolicy { allow_non_apple_sources: true };
        assert!(matches!(pick(&rule, &policy, &sources), Selection::Selected { .. }));
    }

    #[test]
    fn the_only_playing_tab_wins_a_tie() {
        let a = src("a", APPLE_MUSIC_NAME, Some("Chrome"), true);
        let b = src("b", APPLE_MUSIC_NAME, Some("Chrome"), true);
        let sel = auto_select(
            &SelectionRule::default(),
            &SelectionPolicy::default(),
            [Candidate { info: &a, playing: false }, Candidate { info: &b, playing: true }],
        );
        assert_eq!(sel, Selection::Selected { key: SourceKey("b".into()), manual: false });
        let sel = auto_select(
            &SelectionRule::default(),
            &SelectionPolicy::default(),
            [Candidate { info: &a, playing: true }, Candidate { info: &b, playing: true }],
        );
        assert!(matches!(sel, Selection::Ambiguous { .. }));
    }

    #[test]
    fn manual_choice_rule_keeps_browser() {
        let rule = rule_for_manual_choice(&src("a", APPLE_MUSIC_NAME, Some("Edge"), true));
        assert_eq!(rule.preferred_browser.as_deref(), Some("Edge"));
        assert_eq!(rule.name, APPLE_MUSIC_NAME);
    }
}
