use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::action::{ActionRef, ShortcutDispatch};
use crate::coalescer::ContinuousCoalescer;
use crate::context::ActivationId;
use crate::debug::{DebugOutcome, ShortcutDebugEvent};
use crate::matcher::{InputEvent, MatchResult, ShortcutMatcher};
use crate::shortcut::{Shortcut, Step, StepKind};

pub type ActivationLivenessFilter = Arc<dyn Fn(ActivationId) -> bool + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub enum RouteOutcome {
    Ignored,
    Advanced {
        action: ActionRef,
        consume_event: bool,
    },
    SuppressedKeyRepeat {
        action: ActionRef,
    },
    Fired {
        action: ActionRef,
        activation_id: Option<ActivationId>,
        dispatch: ShortcutDispatch,
        stack_depth: usize,
    },
    ContinuousQueued {
        action: ActionRef,
        activation_id: Option<ActivationId>,
    },
    ContinuousThrottled {
        action: ActionRef,
        activation_id: Option<ActivationId>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RouteResult {
    pub outcome: RouteOutcome,
    pub debug_event: Option<ShortcutDebugEvent>,
}

#[derive(Debug, Clone)]
struct ActionMatcherEntry {
    action_id: String,
    allows_key_repeat: bool,
    matcher: ShortcutMatcher,
}

#[derive(Debug, Clone)]
pub enum ContextMatchOutcome {
    Ignored,
    Advanced {
        action: ActionRef,
        consume_event: bool,
    },
    SuppressedKeyRepeat {
        action: ActionRef,
    },
    Fired {
        action: ActionRef,
    },
    ContinuousFired {
        action: ActionRef,
        magnitude: f64,
    },
    ContinuousThrottled {
        action: ActionRef,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextActionBinding {
    pub action_id: String,
    pub allows_key_repeat: bool,
    pub shortcuts: Vec<Shortcut>,
}

#[derive(Debug, Clone)]
pub struct ContextMatcher {
    context_id: String,
    activation_id: Option<ActivationId>,
    entries: Vec<ActionMatcherEntry>,
}

impl ContextMatcher {
    pub fn new(
        context_id: impl Into<String>,
        activation_id: Option<ActivationId>,
        bindings: Vec<ContextActionBinding>,
        chord_timeout: Duration,
    ) -> Self {
        let mut matcher = Self {
            context_id: context_id.into(),
            activation_id,
            entries: Vec::new(),
        };
        matcher.rebuild(bindings, chord_timeout);
        matcher
    }

    pub fn context_id(&self) -> &str {
        &self.context_id
    }

    pub fn activation_id(&self) -> Option<ActivationId> {
        self.activation_id
    }

    pub fn rebuild(&mut self, bindings: Vec<ContextActionBinding>, chord_timeout: Duration) {
        self.entries = bindings
            .into_iter()
            .flat_map(|binding| {
                let action_id = binding.action_id;
                let allows_key_repeat = binding.allows_key_repeat;
                binding
                    .shortcuts
                    .into_iter()
                    .map(move |shortcut| ActionMatcherEntry {
                        action_id: action_id.clone(),
                        allows_key_repeat,
                        matcher: ShortcutMatcher::with_chord_timeout(shortcut, chord_timeout),
                    })
            })
            .collect();
    }

    pub fn handle(&mut self, event: &InputEvent, now: Instant) -> ContextMatchOutcome {
        let continuations_only = self.matches_in_progress_continuation(event, now);
        self.handle_filtered(event, now, continuations_only)
    }

    fn matches_in_progress_continuation(&self, event: &InputEvent, now: Instant) -> bool {
        !is_key_repeat(event)
            && step_from_input_event(event)
                .is_some_and(|step| self.would_match_in_progress_step(&step, now))
    }

    fn handle_filtered(
        &mut self,
        event: &InputEvent,
        now: Instant,
        continuations_only: bool,
    ) -> ContextMatchOutcome {
        let mut did_advance = false;
        let mut consume_from_advance = false;
        let mut advanced_action: Option<ActionRef> = None;

        for idx in 0..self.entries.len() {
            if continuations_only && !self.entries[idx].matcher.is_tracking_at(now) {
                continue;
            }
            let result = self.entries[idx].matcher.handle(event, now);
            match result {
                MatchResult::Ignored => continue,
                MatchResult::Advanced { consume_event } => {
                    did_advance = true;
                    consume_from_advance = consume_from_advance || consume_event;
                    if advanced_action.is_none() {
                        advanced_action = Some(self.action_ref(idx));
                    }
                }
                MatchResult::Fired => {
                    let action = self.action_ref(idx);
                    let suppressed =
                        is_suppressed_repeat(event, self.entries[idx].allows_key_repeat);
                    self.reset_others(idx);
                    return if suppressed {
                        ContextMatchOutcome::SuppressedKeyRepeat { action }
                    } else {
                        ContextMatchOutcome::Fired { action }
                    };
                }
                MatchResult::ContinuousFired { magnitude } => {
                    let action = self.action_ref(idx);
                    self.reset_others(idx);
                    return ContextMatchOutcome::ContinuousFired { action, magnitude };
                }
                MatchResult::ContinuousThrottled => {
                    let action = self.action_ref(idx);
                    return ContextMatchOutcome::ContinuousThrottled { action };
                }
            }
        }

        if did_advance {
            ContextMatchOutcome::Advanced {
                action: advanced_action.expect("did_advance implies advanced_action is set"),
                consume_event: consume_from_advance,
            }
        } else {
            ContextMatchOutcome::Ignored
        }
    }

    pub fn reset(&mut self) {
        for entry in &mut self.entries {
            entry.matcher.reset();
        }
    }

    pub fn interrupt(&mut self) {
        for entry in &mut self.entries {
            entry.matcher.interrupt();
        }
    }

    pub fn has_active_chord(&self, now: Instant) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.matcher.is_tracking_at(now))
    }

    pub fn would_match_in_progress_step(&self, step: &Step, now: Instant) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.matcher.would_match_in_progress_step(step, now))
    }

    pub fn would_match_step(
        &self,
        step: &Step,
        text_input_focused: bool,
        prefer_character_input: bool,
        now: Instant,
    ) -> bool {
        self.entries.iter().any(|entry| {
            entry
                .matcher
                .would_match_step(step, text_input_focused, prefer_character_input, now)
        })
    }

    pub fn has_step_zero_match(&self, step: &Step) -> bool {
        self.entries
            .iter()
            .any(|entry| match entry.matcher.shortcut() {
                Shortcut::Discrete(discrete) => discrete.steps().first() == Some(step),
                Shortcut::Continuous(_) => false,
            })
    }

    fn action_ref(&self, index: usize) -> ActionRef {
        ActionRef::new(
            self.context_id.as_str(),
            self.entries[index].action_id.as_str(),
        )
    }

    fn reset_others(&mut self, keep_index: usize) {
        for (idx, entry) in self.entries.iter_mut().enumerate() {
            if idx != keep_index {
                entry.matcher.reset();
            }
        }
    }
}

fn is_key_repeat(event: &InputEvent) -> bool {
    matches!(
        event,
        InputEvent::KeyDown {
            is_repeat: true,
            ..
        }
    )
}

fn is_suppressed_repeat(event: &InputEvent, allows_key_repeat: bool) -> bool {
    is_key_repeat(event) && !allows_key_repeat
}

fn step_from_input_event(event: &InputEvent) -> Option<Step> {
    match event {
        InputEvent::KeyDown { key, modifiers, .. } => Some(Step {
            kind: StepKind::Key(key.clone()),
            modifiers: *modifiers,
        }),
        InputEvent::MouseDown { button, modifiers } => Some(Step {
            kind: StepKind::Mouse(*button),
            modifiers: *modifiers,
        }),
        InputEvent::Scroll {
            direction,
            modifiers,
            delta,
        } => (delta.is_finite() && *delta != 0.0).then_some(Step {
            kind: StepKind::Scroll(*direction),
            modifiers: *modifiers,
        }),
    }
}

pub struct RegistryEventRouter {
    stack: Vec<ContextMatcher>,
    pending_continuous: BTreeMap<Option<ActivationId>, ContinuousCoalescer>,
    liveness_filter: Option<ActivationLivenessFilter>,
    debug_recording: bool,
}

impl Default for RegistryEventRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryEventRouter {
    pub fn new() -> Self {
        Self {
            stack: Vec::new(),
            pending_continuous: BTreeMap::new(),
            liveness_filter: None,
            debug_recording: false,
        }
    }

    pub fn push(&mut self, matcher: ContextMatcher) {
        self.stack.push(matcher);
    }

    pub fn remove(&mut self, activation_id: ActivationId) -> bool {
        let before = self.stack.len();
        self.stack
            .retain(|matcher| matcher.activation_id() != Some(activation_id));
        self.pending_continuous.remove(&Some(activation_id));
        self.stack.len() != before
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    pub fn set_liveness_filter(&mut self, filter: Option<ActivationLivenessFilter>) {
        self.liveness_filter = filter;
    }

    pub fn set_debug_recording(&mut self, enabled: bool) {
        self.debug_recording = enabled;
    }

    pub fn is_debug_recording(&self) -> bool {
        self.debug_recording
    }

    pub fn rebuild_context(
        &mut self,
        context_id: &str,
        bindings: &[ContextActionBinding],
        chord_timeout: Duration,
    ) {
        for matcher in &mut self.stack {
            if matcher.context_id() == context_id {
                matcher.rebuild(bindings.to_vec(), chord_timeout);
            }
        }
    }

    pub fn rebuild_all(
        &mut self,
        bindings_by_context: &BTreeMap<String, Vec<ContextActionBinding>>,
        chord_timeout: Duration,
    ) {
        for matcher in &mut self.stack {
            if let Some(bindings) = bindings_by_context.get(matcher.context_id()) {
                matcher.rebuild(bindings.clone(), chord_timeout);
            }
        }
    }

    pub fn interrupt(&mut self) {
        self.pending_continuous.clear();
        for matcher in &mut self.stack {
            matcher.interrupt();
        }
    }

    pub fn flush_continuous(&mut self) -> Vec<(ActionRef, Option<ActivationId>, f64)> {
        self.prune_dead();
        let pending = std::mem::take(&mut self.pending_continuous);
        let mut flushed: Vec<(ActionRef, Option<ActivationId>, f64)> = pending
            .into_iter()
            .flat_map(|(activation_id, mut coalescer)| {
                coalescer
                    .flush()
                    .into_iter()
                    .map(move |(action, magnitude)| (action, activation_id, magnitude))
            })
            .collect();
        flushed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        flushed
    }

    pub fn route_event(&mut self, event: &InputEvent, now: Instant) -> RouteResult {
        self.prune_dead();
        if self.stack.is_empty() {
            return RouteResult {
                outcome: RouteOutcome::Ignored,
                debug_event: None,
            };
        }

        let continuations_only = !is_key_repeat(event)
            && step_from_input_event(event)
                .is_some_and(|step| self.would_match_in_progress_step(&step, now));

        let mut did_advance = false;
        let mut consume_from_advance = false;
        let mut advanced_action: Option<ActionRef> = None;

        // Innermost first so depth 0 is the highest-precedence live activation.
        for depth in 0..self.stack.len() {
            let idx = self.stack.len() - 1 - depth;
            if continuations_only && !self.stack[idx].has_active_chord(now) {
                continue;
            }
            let activation_id = self.stack[idx].activation_id();
            match self.stack[idx].handle_filtered(event, now, continuations_only) {
                ContextMatchOutcome::Ignored => continue,
                ContextMatchOutcome::Advanced {
                    action,
                    consume_event,
                } => {
                    did_advance = true;
                    consume_from_advance = consume_from_advance || consume_event;
                    if advanced_action.is_none() {
                        advanced_action = Some(action);
                    }
                }
                ContextMatchOutcome::SuppressedKeyRepeat { action } => {
                    self.reset_others(idx);
                    let debug_event = self.make_debug_event(event, || {
                        DebugOutcome::SuppressedKeyRepeat(action.clone())
                    });
                    return RouteResult {
                        outcome: RouteOutcome::SuppressedKeyRepeat { action },
                        debug_event,
                    };
                }
                ContextMatchOutcome::Fired { action } => {
                    self.reset_others(idx);
                    let debug_event = self.make_debug_event(event, || DebugOutcome::Dispatched {
                        action: action.clone(),
                        stack_depth: depth,
                    });
                    return RouteResult {
                        outcome: RouteOutcome::Fired {
                            action,
                            activation_id,
                            dispatch: ShortcutDispatch::Discrete,
                            stack_depth: depth,
                        },
                        debug_event,
                    };
                }
                ContextMatchOutcome::ContinuousFired { action, magnitude } => {
                    self.pending_continuous
                        .entry(activation_id)
                        .or_default()
                        .accumulate(action.clone(), magnitude);
                    self.reset_others(idx);
                    return RouteResult {
                        outcome: RouteOutcome::ContinuousQueued {
                            action,
                            activation_id,
                        },
                        debug_event: None,
                    };
                }
                ContextMatchOutcome::ContinuousThrottled { action } => {
                    return RouteResult {
                        outcome: RouteOutcome::ContinuousThrottled {
                            action,
                            activation_id,
                        },
                        debug_event: None,
                    };
                }
            }
        }

        if did_advance {
            let action = advanced_action.expect("did_advance implies advanced_action is set");
            let debug_event =
                self.make_debug_event(event, || DebugOutcome::Advanced(action.clone()));
            RouteResult {
                outcome: RouteOutcome::Advanced {
                    action,
                    consume_event: consume_from_advance,
                },
                debug_event,
            }
        } else {
            let debug_event = self.make_debug_event(event, || DebugOutcome::NoMatch);
            RouteResult {
                outcome: RouteOutcome::Ignored,
                debug_event,
            }
        }
    }

    pub fn activation_order(&self) -> Vec<(String, ActivationId)> {
        self.stack
            .iter()
            .filter_map(|matcher| {
                let id = matcher.activation_id()?;
                self.is_live(id)
                    .then(|| (matcher.context_id().to_string(), id))
            })
            .collect()
    }

    pub fn has_active_chord(&self, now: Instant) -> bool {
        self.stack.iter().any(|matcher| {
            matcher.activation_id().is_none_or(|id| self.is_live(id))
                && matcher.has_active_chord(now)
        })
    }

    pub fn would_match_in_progress_step(&self, step: &Step, now: Instant) -> bool {
        self.stack.iter().any(|matcher| {
            matcher.activation_id().is_none_or(|id| self.is_live(id))
                && matcher.would_match_in_progress_step(step, now)
        })
    }

    pub fn would_match_step(
        &self,
        step: &Step,
        text_input_focused: bool,
        prefer_character_input: bool,
        now: Instant,
    ) -> bool {
        self.stack.iter().any(|matcher| {
            matcher.activation_id().is_none_or(|id| self.is_live(id))
                && matcher.would_match_step(step, text_input_focused, prefer_character_input, now)
        })
    }

    pub fn has_step_zero_match_in_contexts(
        &self,
        step: &Step,
        mut matches_context: impl FnMut(&str) -> bool,
    ) -> bool {
        self.stack.iter().any(|matcher| {
            matcher.activation_id().is_none_or(|id| self.is_live(id))
                && matches_context(matcher.context_id())
                && matcher.has_step_zero_match(step)
        })
    }

    fn is_live(&self, activation_id: ActivationId) -> bool {
        self.liveness_filter
            .as_ref()
            .is_none_or(|filter| filter(activation_id))
    }

    fn prune_dead(&mut self) {
        if let Some(filter) = &self.liveness_filter {
            self.stack
                .retain(|matcher| matcher.activation_id().is_none_or(|id| filter(id)));
            self.pending_continuous
                .retain(|activation_id, _| activation_id.is_none_or(|id| filter(id)));
        }
    }

    fn reset_others(&mut self, winner_index: usize) {
        for (idx, matcher) in self.stack.iter_mut().enumerate() {
            if idx != winner_index {
                matcher.reset();
            }
        }
    }

    fn make_debug_event(
        &self,
        event: &InputEvent,
        build_outcome: impl FnOnce() -> DebugOutcome,
    ) -> Option<ShortcutDebugEvent> {
        if !self.debug_recording {
            return None;
        }
        let pressed = ShortcutDebugEvent::pressed_shortcut(event)?;
        Some(ShortcutDebugEvent {
            pressed,
            outcome: build_outcome(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::{KeyCode, Modifiers, Platform};

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    fn key_event(ch: char, platform: bool, is_repeat: bool) -> InputEvent {
        InputEvent::KeyDown {
            key: KeyCode::Char(ch),
            modifiers: Modifiers {
                platform,
                ..Modifiers::NONE
            },
            is_repeat,
            text_input_focused: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn continuation_beats_earlier_step_zero_in_same_context() {
        let mut matcher = ContextMatcher::new(
            "app",
            None,
            vec![
                ContextActionBinding {
                    action_id: "save".to_string(),
                    allows_key_repeat: false,
                    shortcuts: vec![sc("cmd+s")],
                },
                ContextActionBinding {
                    action_id: "chord_save".to_string(),
                    allows_key_repeat: false,
                    shortcuts: vec![sc("cmd+k, cmd+s")],
                },
            ],
            Duration::from_secs(1),
        );
        let now = Instant::now();
        assert!(matches!(
            matcher.handle(&key_event('k', true, false), now),
            ContextMatchOutcome::Advanced { .. }
        ));
        assert!(matches!(
            matcher.handle(&key_event('s', true, false), now + Duration::from_millis(50)),
            ContextMatchOutcome::Fired { ref action } if action.action_id == "chord_save"
        ));
    }

    #[test]
    fn outer_continuation_beats_inner_step_zero_binding() {
        let mut router = RegistryEventRouter::new();
        router.push(ContextMatcher::new(
            "outer",
            None,
            vec![ContextActionBinding {
                action_id: "outer_chord".to_string(),
                allows_key_repeat: false,
                shortcuts: vec![sc("cmd+k, cmd+r")],
            }],
            Duration::from_secs(1),
        ));
        router.push(ContextMatcher::new(
            "inner",
            None,
            vec![ContextActionBinding {
                action_id: "inner_single".to_string(),
                allows_key_repeat: false,
                shortcuts: vec![sc("cmd+r")],
            }],
            Duration::from_secs(1),
        ));
        let now = Instant::now();
        assert!(matches!(
            router
                .route_event(&key_event('k', true, false), now)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert!(matches!(
            router
                .route_event(&key_event('r', true, false), now + Duration::from_millis(50))
                .outcome,
            RouteOutcome::Fired { ref action, stack_depth: 1, .. }
                if action.context_id == "outer" && action.action_id == "outer_chord"
        ));
    }
}
