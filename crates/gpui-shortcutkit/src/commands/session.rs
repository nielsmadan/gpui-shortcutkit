use gpui::{App, Entity, KeyDownEvent, Keystroke, Window, WindowId};
use shortcutkit_core::headless::{CommandId, CommandList};

use crate::commands::palette::CommandPalette;
use crate::commands::{GpuiCommandAction, GpuiCommandList, GpuiScoredCommand};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandNavigation {
    Previous,
    Next,
    First,
    Last,
}

impl CommandNavigation {
    pub fn select(self, ids: &[CommandId], selected_id: Option<&CommandId>) -> Option<CommandId> {
        if ids.is_empty() {
            return None;
        }
        let current = selected_id.and_then(|id| ids.iter().position(|candidate| candidate == id));
        match self {
            Self::First => ids.first().cloned(),
            Self::Last => ids.last().cloned(),
            Self::Next => {
                let next = current.map_or(0, |index| (index + 1) % ids.len());
                Some(ids[next].clone())
            }
            Self::Previous => {
                let prev =
                    current.map_or(ids.len() - 1, |index| (index + ids.len() - 1) % ids.len());
                Some(ids[prev].clone())
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKeyAction {
    Navigate(CommandNavigation),
    Execute,
    Escape,
    Consume,
}

pub fn decode_command_key(event: &KeyDownEvent, has_marked_text: bool) -> Option<CommandKeyAction> {
    decode_command_keystroke(&event.keystroke, event.is_held, has_marked_text)
}

pub fn decode_command_keystroke(
    keystroke: &Keystroke,
    is_held: bool,
    has_marked_text: bool,
) -> Option<CommandKeyAction> {
    if has_marked_text {
        return None;
    }
    let mods = keystroke.modifiers;
    let control = mods.control;
    let alt = mods.alt;
    let shift = mods.shift;
    let platform = mods.platform;
    let key = keystroke.key.as_str();

    match (key, control, alt, shift, platform) {
        ("up", false, false, false, false) | ("k", true, false, false, false) => {
            Some(CommandKeyAction::Navigate(CommandNavigation::Previous))
        }
        ("down", false, false, false, false) | ("j", true, false, false, false) => {
            Some(CommandKeyAction::Navigate(CommandNavigation::Next))
        }
        ("up", false, false, false, true) => {
            Some(CommandKeyAction::Navigate(CommandNavigation::First))
        }
        ("down", false, false, false, true) => {
            Some(CommandKeyAction::Navigate(CommandNavigation::Last))
        }
        ("enter", false, false, false, false) => Some(if is_held {
            CommandKeyAction::Consume
        } else {
            CommandKeyAction::Execute
        }),
        ("escape", false, false, false, false) => Some(if is_held {
            CommandKeyAction::Consume
        } else {
            CommandKeyAction::Escape
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeOutcome {
    Ignored,
    ClearedQuery,
    Dismiss,
}

#[derive(Debug, Clone)]
pub struct ExecutionPlan {
    pub generation: u64,
    pub command_id: CommandId,
    pub action: GpuiCommandAction,
}

pub struct CommandPresentationSession {
    palette: Entity<CommandPalette>,
    window_id: WindowId,
    query: String,
    scored: Vec<GpuiScoredCommand>,
    selected_id: Option<CommandId>,
    is_active: bool,
    is_executing: bool,
    generation: u64,
}

impl CommandPresentationSession {
    pub fn new(palette: Entity<CommandPalette>, window_id: WindowId) -> Self {
        Self {
            palette,
            window_id,
            query: String::new(),
            scored: Vec::new(),
            selected_id: None,
            is_active: false,
            is_executing: false,
            generation: 0,
        }
    }

    pub fn palette(&self) -> &Entity<CommandPalette> {
        &self.palette
    }

    pub fn window_id(&self) -> WindowId {
        self.window_id
    }

    pub fn set_window_id(&mut self, window_id: WindowId, cx: &App) {
        self.window_id = window_id;
        if self.is_active {
            self.refresh(false, cx);
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn scored_commands(&self) -> &[GpuiScoredCommand] {
        &self.scored
    }

    pub fn command_list(&self) -> GpuiCommandList {
        CommandList::new(
            self.scored
                .iter()
                .map(|item| item.command.clone())
                .collect(),
        )
    }

    pub fn selected_id(&self) -> Option<&CommandId> {
        self.selected_id.as_ref()
    }

    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected_id.as_ref()?;
        self.scored
            .iter()
            .position(|item| &item.command.id == selected)
    }

    pub fn is_active(&self) -> bool {
        self.is_active
    }

    pub fn is_executing(&self) -> bool {
        self.is_executing
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn begin(&mut self, cx: &App) {
        self.generation = self.generation.wrapping_add(1);
        self.is_active = true;
        self.is_executing = false;
        self.query.clear();
        self.selected_id = None;
        self.refresh(true, cx);
    }

    pub fn end(&mut self) {
        let generation = self.generation;
        self.end_generation(generation);
    }

    pub fn end_generation(&mut self, opening: u64) -> bool {
        if self.generation != opening || !self.is_active {
            return false;
        }
        self.is_active = false;
        self.is_executing = false;
        true
    }

    pub fn dismiss(&mut self) -> bool {
        let generation = self.generation;
        self.end_generation(generation)
    }

    pub fn update_query(&mut self, query: impl Into<String>, cx: &App) -> bool {
        if !self.is_active || self.is_executing {
            return false;
        }
        let query = query.into();
        if self.query == query {
            return false;
        }
        self.query = query;
        self.refresh(true, cx);
        true
    }

    pub fn refresh(&mut self, reset_selection: bool, cx: &App) {
        self.scored = self
            .palette
            .read(cx)
            .scored_commands(&self.query, self.window_id, cx);
        let keep_selected = !reset_selection
            && self
                .selected_id
                .as_ref()
                .is_some_and(|id| self.scored.iter().any(|item| &item.command.id == id));
        if !keep_selected {
            self.selected_id = self.scored.first().map(|item| item.command.id.clone());
        }
    }

    pub fn select(&mut self, id: &CommandId) -> bool {
        if !self.is_active || self.is_executing {
            return false;
        }
        if !self.scored.iter().any(|item| &item.command.id == id) {
            return false;
        }
        self.selected_id = Some(id.clone());
        true
    }

    pub fn move_selection(&mut self, navigation: CommandNavigation) -> bool {
        if !self.is_active || self.is_executing {
            return false;
        }
        let ids: Vec<CommandId> = self
            .scored
            .iter()
            .map(|item| item.command.id.clone())
            .collect();
        let next = navigation.select(&ids, self.selected_id.as_ref());
        let changed = next != self.selected_id;
        self.selected_id = next;
        changed
    }

    pub fn handle_escape(&mut self, cx: &App) -> EscapeOutcome {
        if !self.is_active || self.is_executing {
            return EscapeOutcome::Ignored;
        }
        if !self.query.is_empty() {
            self.query.clear();
            self.refresh(true, cx);
            EscapeOutcome::ClearedQuery
        } else if self.dismiss() {
            EscapeOutcome::Dismiss
        } else {
            EscapeOutcome::Ignored
        }
    }

    pub fn prepare_execute_selected(&mut self, cx: &App) -> Option<ExecutionPlan> {
        if !self.is_active || self.is_executing {
            return None;
        }
        // Capture selected ID before refreshing so a stale row cannot redirect to row 0.
        let target_id = self.selected_id.clone()?;
        self.prepare_execute_id(&target_id, cx)
    }

    pub fn prepare_execute_id(&mut self, id: &CommandId, cx: &App) -> Option<ExecutionPlan> {
        if !self.is_active || self.is_executing {
            return None;
        }
        self.refresh(false, cx);
        let action = self
            .scored
            .iter()
            .find(|item| &item.command.id == id)?
            .command
            .execute
            .clone();
        self.selected_id = Some(id.clone());
        self.is_executing = true;
        Some(ExecutionPlan {
            generation: self.generation,
            command_id: id.clone(),
            action,
        })
    }

    pub fn finish_execute(&mut self, generation: u64) -> bool {
        self.end_generation(generation)
    }

    pub fn execute_selected(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let Some(plan) = self.prepare_execute_selected(cx) else {
            return false;
        };
        let registry = self.palette.read(cx).registry().clone();
        plan.action.execute(&registry, window, cx);
        self.finish_execute(plan.generation)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Keystroke, Modifiers};
    use shortcutkit_core::action::ActionRef;

    use super::*;

    fn id(name: &str) -> CommandId {
        CommandId::Action(ActionRef::new("app", name))
    }

    fn key_event(key: &str, modifiers: Modifiers, is_held: bool) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke {
                modifiers,
                key: key.to_string(),
                key_char: None,
            },
            is_held,
            prefer_character_input: false,
        }
    }

    #[test]
    fn navigation_wraps_and_jumps_to_ends() {
        let ids = vec![id("a"), id("b"), id("c")];

        assert_eq!(CommandNavigation::Next.select(&ids, None), Some(id("a")));
        assert_eq!(
            CommandNavigation::Previous.select(&ids, None),
            Some(id("c"))
        );
        assert_eq!(
            CommandNavigation::Next.select(&ids, Some(&id("c"))),
            Some(id("a"))
        );
        assert_eq!(
            CommandNavigation::Previous.select(&ids, Some(&id("a"))),
            Some(id("c"))
        );
        assert_eq!(
            CommandNavigation::First.select(&ids, Some(&id("b"))),
            Some(id("a"))
        );
        assert_eq!(
            CommandNavigation::Last.select(&ids, Some(&id("b"))),
            Some(id("c"))
        );
        assert_eq!(CommandNavigation::Next.select(&[], Some(&id("a"))), None);
    }

    #[test]
    fn decode_command_key_handles_nav_enter_escape_repeat_and_ime() {
        let plain = Modifiers::default();
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let cmd = Modifiers {
            platform: true,
            ..Default::default()
        };

        assert_eq!(
            decode_command_key(&key_event("up", plain, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::Previous))
        );
        assert_eq!(
            decode_command_key(&key_event("k", ctrl, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::Previous))
        );
        assert_eq!(
            decode_command_key(&key_event("down", plain, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::Next))
        );
        assert_eq!(
            decode_command_key(&key_event("j", ctrl, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::Next))
        );
        assert_eq!(
            decode_command_key(&key_event("up", cmd, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::First))
        );
        assert_eq!(
            decode_command_key(&key_event("down", cmd, false), false),
            Some(CommandKeyAction::Navigate(CommandNavigation::Last))
        );
        assert_eq!(
            decode_command_key(&key_event("enter", plain, false), false),
            Some(CommandKeyAction::Execute)
        );
        assert_eq!(
            decode_command_key(&key_event("enter", plain, true), false),
            Some(CommandKeyAction::Consume)
        );
        assert_eq!(
            decode_command_key(&key_event("escape", plain, false), false),
            Some(CommandKeyAction::Escape)
        );
        assert_eq!(
            decode_command_key(&key_event("escape", plain, true), false),
            Some(CommandKeyAction::Consume)
        );
        assert_eq!(
            decode_command_key(&key_event("enter", plain, false), true),
            None
        );
    }
}
