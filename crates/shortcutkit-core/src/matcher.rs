use std::time::{Duration, Instant};

use crate::shortcut::{
    ContinuousShortcut, DiscreteShortcut, KeyCode, Modifiers, MouseButton, ScrollDirection,
    Sensitivity, Shortcut, Step, StepKind,
};

pub const DEFAULT_CHORD_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    KeyDown {
        key: KeyCode,
        modifiers: Modifiers,
        is_repeat: bool,
        text_input_focused: bool,
        prefer_character_input: bool,
    },
    MouseDown {
        button: MouseButton,
        modifiers: Modifiers,
    },
    Scroll {
        direction: ScrollDirection,
        modifiers: Modifiers,
        delta: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MatchResult {
    Ignored,
    Advanced { consume_event: bool },
    Fired,
    ContinuousFired { magnitude: f64 },
    ContinuousThrottled,
}

pub fn should_gate_for_text_input(
    step: &Step,
    current_step_index: usize,
    text_input_focused: bool,
    prefer_character_input: bool,
) -> bool {
    if current_step_index > 0 || (!text_input_focused && !prefer_character_input) {
        return false;
    }
    let StepKind::Key(key) = &step.kind else {
        return false;
    };
    if key.produces_no_text() {
        return false;
    }
    !step.modifiers.has_command_or_control()
}

fn step_matches(step: &Step, event: &InputEvent) -> bool {
    match (&step.kind, event) {
        (StepKind::Key(expected), InputEvent::KeyDown { key, modifiers, .. }) => {
            expected == key && step.modifiers == *modifiers
        }
        (StepKind::Mouse(expected), InputEvent::MouseDown { button, modifiers }) => {
            expected == button && step.modifiers == *modifiers
        }
        (
            StepKind::Scroll(expected),
            InputEvent::Scroll {
                direction,
                modifiers,
                delta,
            },
        ) => {
            expected == direction
                && step.modifiers == *modifiers
                && delta.is_finite()
                && *delta != 0.0
        }
        _ => false,
    }
}

fn continuous_cooldown(sensitivity: Sensitivity) -> Duration {
    let s = sensitivity.get();
    if s >= 1.0 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64((1.0 - s) * 0.35)
    }
}

#[derive(Debug, Clone)]
enum MatcherState {
    Discrete {
        shortcut: DiscreteShortcut,
        current_step: usize,
        deadline: Option<Instant>,
        chord_timeout: Duration,
    },
    Continuous {
        shortcut: ContinuousShortcut,
        last_fire: Option<Instant>,
    },
}

#[derive(Debug, Clone)]
pub struct ShortcutMatcher {
    shortcut: Shortcut,
    state: MatcherState,
}

impl ShortcutMatcher {
    pub fn new(shortcut: Shortcut) -> Self {
        Self::with_chord_timeout(shortcut, DEFAULT_CHORD_TIMEOUT)
    }

    pub fn with_chord_timeout(shortcut: Shortcut, chord_timeout: Duration) -> Self {
        let state = match shortcut.clone() {
            Shortcut::Discrete(discrete) => MatcherState::Discrete {
                shortcut: discrete,
                current_step: 0,
                deadline: None,
                chord_timeout,
            },
            Shortcut::Continuous(continuous) => MatcherState::Continuous {
                shortcut: continuous,
                last_fire: None,
            },
        };
        Self { shortcut, state }
    }

    pub fn shortcut(&self) -> &Shortcut {
        &self.shortcut
    }

    pub fn current_step(&self) -> usize {
        match &self.state {
            MatcherState::Discrete { current_step, .. } => *current_step,
            MatcherState::Continuous { .. } => 0,
        }
    }

    pub fn is_tracking(&self) -> bool {
        self.current_step() > 0
    }

    pub fn is_tracking_at(&self, now: Instant) -> bool {
        match &self.state {
            MatcherState::Discrete {
                current_step,
                deadline,
                ..
            } => *current_step > 0 && deadline.is_none_or(|exp| now < exp),
            MatcherState::Continuous { .. } => false,
        }
    }

    pub fn would_match_in_progress_step(&self, step: &Step, now: Instant) -> bool {
        let MatcherState::Discrete {
            shortcut,
            current_step,
            deadline,
            ..
        } = &self.state
        else {
            return false;
        };
        if *current_step == 0 || deadline.is_some_and(|exp| now >= exp) {
            return false;
        }
        &shortcut.steps()[*current_step] == step
    }

    pub fn would_match_step(
        &self,
        step: &Step,
        text_input_focused: bool,
        prefer_character_input: bool,
        now: Instant,
    ) -> bool {
        let MatcherState::Discrete {
            shortcut,
            current_step,
            deadline,
            ..
        } = &self.state
        else {
            return false;
        };
        let effective_step = if deadline.is_some_and(|exp| now >= exp) {
            0
        } else {
            *current_step
        };
        let expected = &shortcut.steps()[effective_step];
        if expected != step {
            return false;
        }
        !should_gate_for_text_input(
            step,
            effective_step,
            text_input_focused,
            prefer_character_input,
        )
    }

    pub fn chord_timeout(&self) -> Duration {
        match &self.state {
            MatcherState::Discrete { chord_timeout, .. } => *chord_timeout,
            MatcherState::Continuous { .. } => Duration::ZERO,
        }
    }

    pub fn handle(&mut self, event: &InputEvent, now: Instant) -> MatchResult {
        match &mut self.state {
            MatcherState::Discrete {
                shortcut,
                current_step,
                deadline,
                chord_timeout,
            } => {
                if let Some(exp) = *deadline
                    && now >= exp
                {
                    *current_step = 0;
                    *deadline = None;
                }

                // Ignore auto-repeat for multi-step chords so holding step 1 neither aborts mid-chord nor re-arms after expiry.
                if shortcut.is_multi_step()
                    && matches!(
                        event,
                        InputEvent::KeyDown {
                            is_repeat: true,
                            ..
                        }
                    )
                {
                    return MatchResult::Ignored;
                }

                let step = &shortcut.steps()[*current_step];
                if !step_matches(step, event) {
                    let stray_scroll = !matches!(step.kind, StepKind::Scroll(_))
                        && matches!(event, InputEvent::Scroll { .. });
                    if !stray_scroll {
                        *current_step = 0;
                        *deadline = None;
                    }
                    return MatchResult::Ignored;
                }

                if let InputEvent::KeyDown {
                    text_input_focused,
                    prefer_character_input,
                    ..
                } = event
                    && should_gate_for_text_input(
                        step,
                        *current_step,
                        *text_input_focused,
                        *prefer_character_input,
                    )
                {
                    return MatchResult::Ignored;
                }

                if *current_step + 1 == shortcut.steps().len() {
                    *current_step = 0;
                    *deadline = None;
                    return MatchResult::Fired;
                }

                let consume_event =
                    matches!(step.kind, StepKind::Key(KeyCode::Tab | KeyCode::Escape));
                *current_step += 1;
                *deadline = now.checked_add(*chord_timeout);
                MatchResult::Advanced { consume_event }
            }
            MatcherState::Continuous {
                shortcut,
                last_fire,
            } => {
                let step = shortcut.as_step();
                if !step_matches(&step, event) {
                    return MatchResult::Ignored;
                }
                let InputEvent::Scroll { delta, .. } = event else {
                    return MatchResult::Ignored;
                };
                let cooldown = continuous_cooldown(shortcut.sensitivity());
                if let Some(prev) = *last_fire
                    && now.saturating_duration_since(prev) < cooldown
                {
                    return MatchResult::ContinuousThrottled;
                }
                *last_fire = Some(now);
                MatchResult::ContinuousFired { magnitude: *delta }
            }
        }
    }

    pub fn reset(&mut self) {
        match &mut self.state {
            MatcherState::Discrete {
                current_step,
                deadline,
                ..
            } => {
                *current_step = 0;
                *deadline = None;
            }
            MatcherState::Continuous { last_fire, .. } => {
                *last_fire = None;
            }
        }
    }

    // Cancels in-progress chords while preserving continuous throttle cooldowns.
    pub fn interrupt(&mut self) {
        if let MatcherState::Discrete {
            current_step,
            deadline,
            ..
        } = &mut self.state
        {
            *current_step = 0;
            *deadline = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Platform;

    fn key_event(key: KeyCode, modifiers: Modifiers) -> InputEvent {
        InputEvent::KeyDown {
            key,
            modifiers,
            is_repeat: false,
            text_input_focused: false,
            prefer_character_input: false,
        }
    }

    fn cmd() -> Modifiers {
        Modifiers {
            platform: true,
            ..Modifiers::NONE
        }
    }

    fn opt_cmd() -> Modifiers {
        Modifiers {
            alt: true,
            platform: true,
            ..Modifiers::NONE
        }
    }

    #[test]
    fn single_step_fires_on_exact_match() {
        let shortcut = Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let mut matcher = ShortcutMatcher::new(shortcut);
        let now = Instant::now();

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), Modifiers::NONE), now),
            MatchResult::Ignored
        );
        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), cmd()), now),
            MatchResult::Fired
        );
    }

    #[test]
    fn multi_step_chord_advances_ignores_repeat_and_fires() {
        let shortcut = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        let mut matcher = ShortcutMatcher::with_chord_timeout(shortcut, Duration::from_millis(500));
        let t0 = Instant::now();

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0),
            MatchResult::Advanced {
                consume_event: false
            }
        );
        assert!(matcher.is_tracking());

        let held_step1 = InputEvent::KeyDown {
            key: KeyCode::Char('k'),
            modifiers: opt_cmd(),
            is_repeat: true,
            text_input_focused: false,
            prefer_character_input: false,
        };
        assert_eq!(
            matcher.handle(&held_step1, t0 + Duration::from_millis(100)),
            MatchResult::Ignored
        );
        assert_eq!(matcher.current_step(), 1);

        let stray_scroll = InputEvent::Scroll {
            direction: ScrollDirection::Down,
            modifiers: Modifiers::NONE,
            delta: 1.0,
        };
        assert_eq!(
            matcher.handle(&stray_scroll, t0 + Duration::from_millis(150)),
            MatchResult::Ignored
        );
        assert_eq!(matcher.current_step(), 1);

        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('r'), cmd()),
                t0 + Duration::from_millis(200)
            ),
            MatchResult::Fired
        );
        assert!(!matcher.is_tracking());
    }

    #[test]
    fn multi_step_chord_expires_and_resets_on_mismatch() {
        let shortcut = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        let mut matcher = ShortcutMatcher::with_chord_timeout(shortcut, Duration::from_millis(200));
        let t0 = Instant::now();

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0),
            MatchResult::Advanced {
                consume_event: false
            }
        );
        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('x'), cmd()),
                t0 + Duration::from_millis(50)
            ),
            MatchResult::Ignored
        );
        assert!(!matcher.is_tracking());

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0),
            MatchResult::Advanced {
                consume_event: false
            }
        );
        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('r'), cmd()),
                t0 + Duration::from_millis(250)
            ),
            MatchResult::Ignored
        );
        assert!(!matcher.is_tracking());

        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('k'), opt_cmd()),
                t0 + Duration::from_millis(260)
            ),
            MatchResult::Advanced {
                consume_event: false
            }
        );
        assert_eq!(matcher.current_step(), 1);
    }

    #[test]
    fn tab_and_escape_consume_when_advancing_chord() {
        let mut matcher = ShortcutMatcher::new(Shortcut::parse_ascii("escape, r").unwrap());
        assert_eq!(
            matcher.handle(&key_event(KeyCode::Escape, Modifiers::NONE), Instant::now()),
            MatchResult::Advanced {
                consume_event: true
            }
        );
    }

    #[test]
    fn interrupt_cancels_chord_but_preserves_continuous_throttle() {
        let mut chord = ShortcutMatcher::new(
            Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap(),
        );
        let t0 = Instant::now();
        chord.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0);
        assert!(chord.is_tracking());
        chord.interrupt();
        assert!(!chord.is_tracking());
        assert_eq!(
            chord.handle(
                &key_event(KeyCode::Char('r'), cmd()),
                t0 + Duration::from_millis(10)
            ),
            MatchResult::Ignored
        );

        let mut continuous =
            ShortcutMatcher::new(Shortcut::parse_ascii("opt+scroll-up @0").unwrap());
        let scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            delta: 2.0,
        };
        assert_eq!(
            continuous.handle(&scroll, t0),
            MatchResult::ContinuousFired { magnitude: 2.0 }
        );
        continuous.interrupt();
        assert_eq!(
            continuous.handle(&scroll, t0 + Duration::from_millis(100)),
            MatchResult::ContinuousThrottled
        );
        continuous.reset();
        assert_eq!(
            continuous.handle(&scroll, t0 + Duration::from_millis(100)),
            MatchResult::ContinuousFired { magnitude: 2.0 }
        );
    }

    #[test]
    fn text_input_focus_gate_table() {
        let bare = Step::parse_ascii("r").unwrap();
        let shift = Step::parse_ascii("shift+r").unwrap();
        let alt = Step::parse_ascii("opt+r").unwrap();
        let cmd_k = Step::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let ctrl_k = Step::parse_ascii("ctrl+k").unwrap();
        let escape = Step::parse_ascii("escape").unwrap();
        let f5 = Step::parse_ascii("f5").unwrap();
        let arrow = Step::parse_ascii("left").unwrap();

        assert!(should_gate_for_text_input(&bare, 0, true, false));
        assert!(should_gate_for_text_input(&shift, 0, true, false));
        assert!(should_gate_for_text_input(&alt, 0, true, false));
        assert!(should_gate_for_text_input(&arrow, 0, true, false));

        assert!(!should_gate_for_text_input(&cmd_k, 0, true, false));
        assert!(!should_gate_for_text_input(&ctrl_k, 0, true, false));
        assert!(!should_gate_for_text_input(&escape, 0, true, false));
        assert!(!should_gate_for_text_input(&f5, 0, true, false));

        assert!(!should_gate_for_text_input(&bare, 1, true, false));
        assert!(!should_gate_for_text_input(&alt, 1, true, true));

        assert!(should_gate_for_text_input(&bare, 0, false, true));
        assert!(should_gate_for_text_input(&shift, 0, false, true));
        assert!(should_gate_for_text_input(&alt, 0, false, true));
        assert!(should_gate_for_text_input(&arrow, 0, false, true));
        assert!(!should_gate_for_text_input(&cmd_k, 0, false, true));
        assert!(!should_gate_for_text_input(&f5, 0, false, true));
    }

    #[test]
    fn held_step1_repeat_after_timeout_does_not_rearm_chord() {
        let shortcut = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        let mut matcher = ShortcutMatcher::with_chord_timeout(shortcut, Duration::from_millis(200));
        let t0 = Instant::now();

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0),
            MatchResult::Advanced {
                consume_event: false
            }
        );

        let repeat_step1 = InputEvent::KeyDown {
            key: KeyCode::Char('k'),
            modifiers: opt_cmd(),
            is_repeat: true,
            text_input_focused: false,
            prefer_character_input: false,
        };
        assert_eq!(
            matcher.handle(&repeat_step1, t0 + Duration::from_millis(250)),
            MatchResult::Ignored
        );
        assert!(!matcher.is_tracking());

        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('r'), cmd()),
                t0 + Duration::from_millis(260)
            ),
            MatchResult::Ignored
        );
    }

    #[test]
    fn max_duration_chord_timeout_does_not_panic() {
        let shortcut = Shortcut::parse_ascii_for("opt+cmd+k, cmd+r", Platform::MacOs).unwrap();
        let mut matcher = ShortcutMatcher::with_chord_timeout(shortcut, Duration::MAX);
        let t0 = Instant::now();

        assert_eq!(
            matcher.handle(&key_event(KeyCode::Char('k'), opt_cmd()), t0),
            MatchResult::Advanced {
                consume_event: false
            }
        );
        assert_eq!(
            matcher.handle(
                &key_event(KeyCode::Char('r'), cmd()),
                t0 + Duration::from_secs(60)
            ),
            MatchResult::Fired
        );
    }

    #[test]
    fn continuous_cooldown_decreases_monotonically_with_sensitivity() {
        let sensitivities = [0.0, 0.25, 0.5, 0.75, 1.0];
        let cooldowns: Vec<Duration> = sensitivities
            .iter()
            .map(|&s| continuous_cooldown(Sensitivity::try_new(s).unwrap()))
            .collect();
        for pair in cooldowns.windows(2) {
            assert!(pair[0] > pair[1]);
        }
        assert_eq!(*cooldowns.last().unwrap(), Duration::ZERO);

        let scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            delta: 1.5,
        };
        let t0 = Instant::now();

        let mut half = ShortcutMatcher::new(Shortcut::parse_ascii("opt+scroll-up @0.5").unwrap());
        assert_eq!(
            half.handle(&scroll, t0),
            MatchResult::ContinuousFired { magnitude: 1.5 }
        );
        assert_eq!(
            half.handle(&scroll, t0 + Duration::from_millis(100)),
            MatchResult::ContinuousThrottled
        );
        assert_eq!(
            half.handle(&scroll, t0 + Duration::from_millis(175)),
            MatchResult::ContinuousFired { magnitude: 1.5 }
        );

        let mut max = ShortcutMatcher::new(Shortcut::parse_ascii("opt+scroll-up @1").unwrap());
        assert_eq!(
            max.handle(&scroll, t0),
            MatchResult::ContinuousFired { magnitude: 1.5 }
        );
        assert_eq!(
            max.handle(&scroll, t0),
            MatchResult::ContinuousFired { magnitude: 1.5 }
        );
    }

    #[test]
    fn zero_delta_scroll_is_ignored_and_does_not_consume_cooldown() {
        let mut continuous =
            ShortcutMatcher::new(Shortcut::parse_ascii("opt+scroll-up @0").unwrap());
        let mods = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let t0 = Instant::now();

        let zero_scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: mods,
            delta: 0.0,
        };
        let real_scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: mods,
            delta: 2.0,
        };

        assert_eq!(continuous.handle(&zero_scroll, t0), MatchResult::Ignored);
        assert_eq!(
            continuous.handle(&real_scroll, t0 + Duration::from_millis(10)),
            MatchResult::ContinuousFired { magnitude: 2.0 }
        );
    }

    #[test]
    fn matcher_honors_text_input_and_prefer_character_input() {
        let mut bare_matcher = ShortcutMatcher::new(Shortcut::parse_ascii("r").unwrap());
        let focused = InputEvent::KeyDown {
            key: KeyCode::Char('r'),
            modifiers: Modifiers::NONE,
            is_repeat: false,
            text_input_focused: true,
            prefer_character_input: false,
        };
        assert_eq!(
            bare_matcher.handle(&focused, Instant::now()),
            MatchResult::Ignored
        );

        let prefer_char = InputEvent::KeyDown {
            key: KeyCode::Char('r'),
            modifiers: Modifiers::NONE,
            is_repeat: false,
            text_input_focused: false,
            prefer_character_input: true,
        };
        assert_eq!(
            bare_matcher.handle(&prefer_char, Instant::now()),
            MatchResult::Ignored
        );

        let mut cmd_matcher =
            ShortcutMatcher::new(Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap());
        let focused_cmd = InputEvent::KeyDown {
            key: KeyCode::Char('k'),
            modifiers: cmd(),
            is_repeat: false,
            text_input_focused: true,
            prefer_character_input: true,
        };
        assert_eq!(
            cmd_matcher.handle(&focused_cmd, Instant::now()),
            MatchResult::Fired
        );
    }
}
