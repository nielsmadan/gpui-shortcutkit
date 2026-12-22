use crate::action::ActionRef;
use crate::context::{ActivationId, ContextScope};
use crate::shortcut::{DiscreteShortcut, InputEvent, Step, StepKind};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DebugOutcome {
    Dispatched {
        action: ActionRef,
        stack_depth: usize,
    },
    Advanced(ActionRef),
    SuppressedKeyRepeat(ActionRef),
    NoMatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShortcutDebugEvent {
    pub pressed: DiscreteShortcut,
    pub outcome: DebugOutcome,
}

impl ShortcutDebugEvent {
    pub fn pressed_shortcut(event: &InputEvent) -> Option<DiscreteShortcut> {
        let InputEvent::KeyDown { key, modifiers, .. } = event else {
            return None;
        };
        Some(DiscreteShortcut::single(Step {
            kind: StepKind::Key(key.clone()),
            modifiers: *modifiers,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationEntry {
    pub activation_id: ActivationId,
    pub context_id: String,
    pub display_name: String,
    pub scope: ContextScope,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActivationSnapshot {
    pub entries: Vec<ActivationEntry>,
}

impl ActivationSnapshot {
    pub fn innermost_first(&self) -> Vec<ActivationEntry> {
        self.entries.iter().rev().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}
