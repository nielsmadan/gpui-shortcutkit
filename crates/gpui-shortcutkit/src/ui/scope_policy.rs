use shortcutkit_core::conflicts::is_supported_global_key;
use shortcutkit_core::context::ContextScope;
use shortcutkit_core::shortcut::{MouseButton, Platform, Shortcut, Step, StepKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScopePolicy {
    #[default]
    Local,
    Global,
}

impl From<ContextScope> for ScopePolicy {
    fn from(scope: ContextScope) -> Self {
        match scope {
            ContextScope::Local => Self::Local,
            ContextScope::Global => Self::Global,
        }
    }
}

impl ScopePolicy {
    pub const fn allows_chords(self) -> bool {
        matches!(self, Self::Local)
    }

    pub fn validate(self, shortcut: &Shortcut) -> Result<(), String> {
        self.validate_for(shortcut, Platform::current())
    }

    pub fn validate_for(self, shortcut: &Shortcut, platform: Platform) -> Result<(), String> {
        match shortcut {
            Shortcut::Discrete(discrete) => {
                for step in discrete.steps() {
                    validate_common_step(step, platform)?;
                }
                if self == Self::Global {
                    if discrete.is_multi_step() {
                        return Err(
                            "Multi-step chords are not supported for global hotkeys.".to_string()
                        );
                    }
                    validate_global_step(&discrete.steps()[0], platform)?;
                }
                Ok(())
            }
            Shortcut::Continuous(_) => {
                if self == Self::Global {
                    return Err(
                        "Continuous scroll shortcuts are not supported for global hotkeys."
                            .to_string(),
                    );
                }
                Ok(())
            }
        }
    }
}

fn validate_common_step(step: &Step, platform: Platform) -> Result<(), String> {
    if step.modifiers.is_empty() {
        match step.kind {
            StepKind::Mouse(MouseButton::Left) => {
                return Err(
                    "Bare Left Click cannot be used as a shortcut; add a modifier key.".to_string(),
                );
            }
            StepKind::Mouse(MouseButton::Right) => {
                return Err(
                    "Bare Right Click cannot be used as a shortcut; add a modifier key."
                        .to_string(),
                );
            }
            _ => {}
        }
    }
    if let StepKind::Key(key) = &step.kind
        && Step::parse_ascii_for(&step.to_ascii(), platform).is_err()
    {
        return Err(format!(
            "Key `{}` is not supported as a shortcut.",
            key.display_string(platform)
        ));
    }
    Ok(())
}

fn validate_global_step(step: &Step, platform: Platform) -> Result<(), String> {
    match &step.kind {
        StepKind::Mouse(_) | StepKind::Scroll(_) => {
            Err("Only keyboard shortcuts are supported for global hotkeys.".to_string())
        }
        StepKind::Key(_) if step.modifiers.function => {
            Err("The Fn modifier is not supported for global hotkeys.".to_string())
        }
        StepKind::Key(key) if !is_supported_global_key(key) => Err(format!(
            "Key `{}` is not supported for global hotkeys.",
            key.display_string(platform)
        )),
        StepKind::Key(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shortcutkit_core::shortcut::{
        ContinuousKind, ContinuousShortcut, DiscreteShortcut, KeyCode, Modifiers, Sensitivity,
    };

    fn parse(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn rejects_bare_left_and_right_click_in_all_scopes() {
        for policy in [ScopePolicy::Local, ScopePolicy::Global] {
            for raw in ["mouse-left", "mouse-right"] {
                let err = policy
                    .validate_for(&parse(raw), Platform::MacOs)
                    .unwrap_err();
                assert!(err.contains("modifier"));
            }
        }

        let chord_with_bare_left = Shortcut::Discrete(
            DiscreteShortcut::try_new(vec![
                Step {
                    kind: StepKind::Key(KeyCode::Char('k')),
                    modifiers: Modifiers {
                        platform: true,
                        ..Modifiers::NONE
                    },
                },
                Step {
                    kind: StepKind::Mouse(MouseButton::Left),
                    modifiers: Modifiers::NONE,
                },
            ])
            .unwrap(),
        );
        assert!(
            ScopePolicy::Local
                .validate_for(&chord_with_bare_left, Platform::MacOs)
                .is_err()
        );
    }

    #[test]
    fn local_accepts_chords_modified_clicks_mouse_middle_and_scroll() {
        for raw in [
            "cmd+k",
            "opt+cmd+k, cmd+r",
            "cmd+mouse-left",
            "shift+mouse-right",
            "mouse-middle",
            "opt+scroll-up",
            "opt+scroll-up @0.5",
        ] {
            assert!(
                ScopePolicy::Local
                    .validate_for(&parse(raw), Platform::MacOs)
                    .is_ok(),
                "expected Local to accept {raw}"
            );
        }
    }

    #[test]
    fn global_rejects_chords_mouse_scroll_continuous_fn_and_unsupported_keys() {
        let cases = [
            (parse("opt+cmd+k, cmd+r"), "Multi-step"),
            (parse("cmd+mouse-middle"), "keyboard"),
            (parse("opt+scroll-up"), "keyboard"),
            (
                Shortcut::Continuous(ContinuousShortcut::new(
                    ContinuousKind::ScrollUp,
                    Modifiers {
                        alt: true,
                        ..Modifiers::NONE
                    },
                    Sensitivity::try_new(0.5).unwrap(),
                )),
                "Continuous",
            ),
            (parse("fn+k"), "Fn"),
            (parse("ctrl+opt+iso-section"), "not supported"),
        ];

        for (shortcut, expected_fragment) in cases {
            let err = ScopePolicy::Global
                .validate_for(&shortcut, Platform::MacOs)
                .unwrap_err();
            assert!(
                err.contains(expected_fragment),
                "expected `{err}` to contain `{expected_fragment}`"
            );
        }

        assert!(
            ScopePolicy::Global
                .validate_for(&parse("ctrl+shift+k"), Platform::MacOs)
                .is_ok()
        );
        assert!(
            ScopePolicy::Global
                .validate_for(&parse("f5"), Platform::MacOs)
                .is_ok()
        );
    }

    #[test]
    fn rejects_non_round_trippable_keys_in_all_scopes() {
        let non_ascii = Shortcut::Discrete(DiscreteShortcut::single(Step {
            kind: StepKind::Key(KeyCode::Char('ä')),
            modifiers: Modifiers::NONE,
        }));
        let named_insert = Shortcut::Discrete(DiscreteShortcut::single(Step {
            kind: StepKind::Key(KeyCode::Named("insert".to_string())),
            modifiers: Modifiers::NONE,
        }));
        let named_f21 = Shortcut::Discrete(DiscreteShortcut::single(Step {
            kind: StepKind::Key(KeyCode::Named("f21".to_string())),
            modifiers: Modifiers::NONE,
        }));
        let f0 = Shortcut::Discrete(DiscreteShortcut::single(Step {
            kind: StepKind::Key(KeyCode::Function(0)),
            modifiers: Modifiers::NONE,
        }));

        for policy in [ScopePolicy::Local, ScopePolicy::Global] {
            for shortcut in [&non_ascii, &named_insert, &named_f21, &f0] {
                let err = policy.validate_for(shortcut, Platform::MacOs).unwrap_err();
                assert!(
                    err.contains("not supported"),
                    "expected `{err}` to mention not supported"
                );
            }
        }
    }

    #[test]
    fn converts_from_context_scope() {
        assert_eq!(ScopePolicy::from(ContextScope::Local), ScopePolicy::Local);
        assert_eq!(ScopePolicy::from(ContextScope::Global), ScopePolicy::Global);
        assert!(ScopePolicy::Local.allows_chords());
        assert!(!ScopePolicy::Global.allows_chords());
    }
}
