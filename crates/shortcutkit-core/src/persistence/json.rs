use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::persistence::{HintPolicy, Preferences, RawState, StoreError};
use crate::shortcut::Shortcut;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    hints_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hint_frequency: Option<HintPolicy>,
}

#[derive(Debug, Serialize)]
struct JsonRawStateEncode {
    overrides: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preferences: Option<JsonPreferences>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ShortcutOrArray {
    Scalar(String),
    Array(Vec<String>),
}

impl ShortcutOrArray {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::Scalar(value) => vec![value],
            Self::Array(values) => values,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonPreferencesDecode {
    #[serde(default)]
    hints_enabled: serde_json::Value,
    #[serde(default)]
    hint_frequency: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct JsonRawStateDecode {
    #[serde(default)]
    overrides: BTreeMap<String, BTreeMap<String, ShortcutOrArray>>,
    #[serde(default)]
    preferences: Option<JsonPreferencesDecode>,
}

pub fn encode_json(state: &RawState) -> Result<Vec<u8>, StoreError> {
    let overrides = state
        .overrides
        .iter()
        .map(|(ctx, actions)| {
            let encoded_actions = actions
                .iter()
                .map(|(action, shortcuts)| {
                    let encoded = shortcuts.iter().map(Shortcut::to_ascii).collect();
                    (action.clone(), encoded)
                })
                .collect();
            (ctx.clone(), encoded_actions)
        })
        .collect();
    let preferences = (!state.preferences.is_default()).then_some(JsonPreferences {
        hints_enabled: state.preferences.hints_enabled,
        hint_frequency: state.preferences.hint_frequency,
    });
    serde_json::to_vec_pretty(&JsonRawStateEncode {
        overrides,
        preferences,
    })
    .map_err(|err| StoreError::InvalidFormat(err.to_string()))
}

pub fn decode_json(bytes: &[u8]) -> Result<RawState, StoreError> {
    let decoded: JsonRawStateDecode =
        serde_json::from_slice(bytes).map_err(|err| StoreError::InvalidFormat(err.to_string()))?;

    let mut overrides = BTreeMap::new();
    for (ctx, actions) in decoded.overrides {
        let mut parsed_actions = BTreeMap::new();
        for (action, raw_shortcuts) in actions {
            let mut shortcuts = Vec::new();
            for raw in raw_shortcuts.into_vec() {
                let parsed = Shortcut::parse_ascii(&raw).map_err(|err| {
                    StoreError::InvalidFormat(format!(
                        "invalid shortcut `{raw}` for {ctx}.{action}: {err}"
                    ))
                })?;
                shortcuts.push(parsed);
            }
            parsed_actions.insert(action, shortcuts);
        }
        overrides.insert(ctx, parsed_actions);
    }

    // Invalid hint preferences must not prevent binding overrides from loading.
    let preferences = match decoded.preferences {
        Some(prefs) => Preferences {
            hints_enabled: prefs.hints_enabled.as_bool(),
            hint_frequency: prefs
                .hint_frequency
                .as_str()
                .and_then(|raw| HintPolicy::parse_persisted_string(raw).ok()),
        },
        None => Preferences::default(),
    };

    Ok(RawState {
        overrides,
        preferences,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::shortcut::Platform;

    #[test]
    fn json_round_trips_overrides_and_preferences() {
        let mut state = RawState::default();
        state.set(
            "canvas.shared",
            "open",
            vec![
                Shortcut::parse_ascii_for("cmd+o", Platform::MacOs).unwrap(),
                Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap(),
            ],
        );
        state.set(
            "canvas.shared",
            "rotate",
            vec![Shortcut::parse_ascii("opt+scroll-up @0.5").unwrap()],
        );
        state.preferences.hints_enabled = Some(false);
        state.preferences.hint_frequency = Some(HintPolicy::Timeout(Duration::from_secs(45)));

        let encoded = encode_json(&state).unwrap();
        let decoded = decode_json(&encoded).unwrap();
        assert_eq!(decoded, state);
    }

    #[test]
    fn json_upgrades_legacy_scalar_and_ignores_invalid_preferences() {
        let input = br#"{
            "overrides": {
                "app": {
                    "open": "cmd+o"
                }
            },
            "preferences": {
                "hintsEnabled": "not-a-bool",
                "hintFrequency": "timeout:NaN"
            }
        }"#;
        let decoded = decode_json(input).unwrap();
        assert_eq!(
            decoded.get("app", "open"),
            Some(&[Shortcut::parse_ascii_for("cmd+o", Platform::MacOs).unwrap()][..])
        );
        assert!(decoded.preferences.is_default());
    }

    #[test]
    fn json_omits_default_preferences_and_rejects_corrupt_shortcut() {
        let state = RawState::default();
        let text = String::from_utf8(encode_json(&state).unwrap()).unwrap();
        assert!(!text.contains("preferences"));

        let bad = br#"{"overrides":{"app":{"open":["not+a+valid+mod+key"]}}}"#;
        assert!(matches!(
            decode_json(bad),
            Err(StoreError::InvalidFormat(_))
        ));
    }
}
