use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::action::{ActionDefinitionError, ActionFiredEvent, ActionRef, ShortcutActionDefinition};
use crate::conflicts::{
    Conflict, ConflictAnalyzer, DefaultSystemShortcuts, Occurrence, SystemShortcutsProvider,
};
use crate::context::{ActivationId, ContextDescriptor, ContextScope};
use crate::debug::{ActivationEntry, ActivationSnapshot};
use crate::headless::{
    Command, CommandId, CommandList, KeyBindings, KeyBindingsEntry, KeyBindingsGroup,
};
use crate::matcher::{DEFAULT_CHORD_TIMEOUT, InputEvent};
use crate::persistence::{
    HintPolicy, Preferences, RawState, ShortcutBindingsStore, ShortcutMigration,
    ShortcutReloadResult, ShortcutSaveResult, StoreError, apply_migrations,
};
use crate::router::{
    ActivationLivenessFilter, ContextActionBinding, ContextMatcher, RegistryEventRouter,
    RouteOutcome, RouteResult,
};
use crate::shortcut::{Platform, Shortcut, ShortcutKind, Step};

const MAX_ACTION_FIRED_EVENTS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowKey(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegistryError {
    #[error("duplicate context id `{0}`")]
    DuplicateContextId(String),
    #[error("context id `preferences` is reserved")]
    ReservedContextId,
    #[error("mutually exclusive context group references unknown context id `{0}`")]
    UnknownMutuallyExclusiveContext(String),
    #[error("duplicate action id `{action_id}` in context `{context_id}`")]
    DuplicateActionId {
        context_id: String,
        action_id: String,
    },
    #[error(transparent)]
    InvalidActionDefinition(#[from] ActionDefinitionError),
    #[error("unknown context id `{0}`")]
    UnknownContext(String),
    #[error("context `{0}` has global scope and cannot be activated on a window")]
    GlobalContextActivationNotAllowed(String),
    #[error("unknown action `{0}.{1}`")]
    UnknownAction(String, String),
    #[error(
        "action `{context_id}.{action_id}` expects {expected:?} shortcuts, got {actual:?} (`{shortcut}`)"
    )]
    ShortcutKindMismatch {
        context_id: String,
        action_id: String,
        expected: ShortcutKind,
        actual: ShortcutKind,
        shortcut: String,
    },
}

pub struct ShortcutRegistry {
    contexts: Vec<ContextDescriptor>,
    context_index: BTreeMap<String, usize>,
    mutually_exclusive_contexts: Vec<BTreeSet<String>>,
    overrides: BTreeMap<String, BTreeMap<String, Vec<Shortcut>>>,
    default_hints_enabled: bool,
    hints_enabled_override: Option<bool>,
    default_hint_frequency: HintPolicy,
    hint_frequency_override: Option<HintPolicy>,
    chord_timeout: Duration,
    debug_recording: bool,
    liveness_filter: Option<ActivationLivenessFilter>,
    windows: BTreeMap<WindowKey, RegistryEventRouter>,
    next_activation_id: u64,
    action_fired_events: Vec<ActionFiredEvent>,
    store: Option<Box<dyn ShortcutBindingsStore>>,
    migrations: Vec<ShortcutMigration>,
    system_shortcuts_provider: Box<dyn SystemShortcutsProvider>,
    write_blocked_by_load_error: Option<String>,
    last_migration_warnings: Vec<String>,
    conflicts: Vec<Conflict>,
    default_level_conflicts: Vec<Conflict>,
    key_bindings: KeyBindings,
}

impl ShortcutRegistry {
    pub fn new(
        contexts: Vec<ContextDescriptor>,
        mutually_exclusive_contexts: Vec<BTreeSet<String>>,
    ) -> Result<Self, RegistryError> {
        let mut context_index = BTreeMap::new();
        for (idx, context) in contexts.iter().enumerate() {
            if context.id == "preferences" {
                return Err(RegistryError::ReservedContextId);
            }
            if context_index.insert(context.id.clone(), idx).is_some() {
                return Err(RegistryError::DuplicateContextId(context.id.clone()));
            }
            let mut action_ids = BTreeSet::new();
            for action in &context.actions {
                if !action_ids.insert(action.id) {
                    return Err(RegistryError::DuplicateActionId {
                        context_id: context.id.clone(),
                        action_id: action.id.to_string(),
                    });
                }
                action.validate()?;
            }
        }

        for group in &mutually_exclusive_contexts {
            for context_id in group {
                if !context_index.contains_key(context_id) {
                    return Err(RegistryError::UnknownMutuallyExclusiveContext(
                        context_id.clone(),
                    ));
                }
            }
        }

        let mut registry = Self {
            contexts,
            context_index,
            mutually_exclusive_contexts,
            overrides: BTreeMap::new(),
            default_hints_enabled: true,
            hints_enabled_override: None,
            default_hint_frequency: HintPolicy::OncePerSession,
            hint_frequency_override: None,
            chord_timeout: DEFAULT_CHORD_TIMEOUT,
            debug_recording: false,
            liveness_filter: None,
            windows: BTreeMap::new(),
            next_activation_id: 1,
            action_fired_events: Vec::new(),
            store: None,
            migrations: Vec::new(),
            system_shortcuts_provider: Box::new(DefaultSystemShortcuts::new()),
            write_blocked_by_load_error: None,
            last_migration_warnings: Vec::new(),
            conflicts: Vec::new(),
            default_level_conflicts: Vec::new(),
            key_bindings: KeyBindings::default(),
        };
        registry.refresh_default_level_conflicts();
        registry.refresh_derived_state();
        Ok(registry)
    }

    pub fn with_system_shortcuts_provider(
        mut self,
        provider: Box<dyn SystemShortcutsProvider>,
    ) -> Self {
        self.set_system_shortcuts_provider(provider);
        self
    }

    pub fn set_system_shortcuts_provider(&mut self, provider: Box<dyn SystemShortcutsProvider>) {
        self.system_shortcuts_provider = provider;
        self.refresh_default_level_conflicts();
        self.refresh_derived_state();
    }

    pub fn attach_store(
        &mut self,
        store: Box<dyn ShortcutBindingsStore>,
        migrations: Vec<ShortcutMigration>,
    ) -> ShortcutReloadResult {
        self.store = Some(store);
        self.migrations = migrations;
        self.reload_result()
    }

    pub fn is_write_blocked_by_load_error(&self) -> bool {
        self.write_blocked_by_load_error.is_some()
    }

    pub fn load_error(&self) -> Option<&str> {
        self.write_blocked_by_load_error.as_deref()
    }

    pub fn last_migration_warnings(&self) -> &[String] {
        &self.last_migration_warnings
    }

    pub fn raw_state(&self) -> RawState {
        RawState {
            overrides: self.overrides.clone(),
            preferences: Preferences {
                hints_enabled: self.hints_enabled_override,
                hint_frequency: self.hint_frequency_override,
            },
        }
    }

    pub fn save(&mut self) -> Option<ShortcutSaveResult> {
        let store = self.store.as_ref()?;
        let state = self.raw_state();
        if let Some(reason) = &self.write_blocked_by_load_error {
            return Some(ShortcutSaveResult::Failed {
                state,
                error: StoreError::BlockedByLoadFailure(reason.clone()),
            });
        }
        Some(match store.save(&state) {
            Ok(()) => ShortcutSaveResult::Saved(state),
            Err(error) => ShortcutSaveResult::Failed { state, error },
        })
    }

    pub fn clear_store(&mut self) -> Result<(), StoreError> {
        if let Some(store) = &self.store {
            store.clear()?;
        }
        self.write_blocked_by_load_error = None;
        self.last_migration_warnings.clear();
        self.overrides.clear();
        self.hints_enabled_override = None;
        self.hint_frequency_override = None;
        self.rebuild_all_matchers();
        self.refresh_derived_state();
        Ok(())
    }

    pub fn reload_result(&mut self) -> ShortcutReloadResult {
        let Some(store) = &self.store else {
            self.last_migration_warnings.clear();
            return ShortcutReloadResult::Reloaded;
        };
        let loaded = match store.load() {
            Ok(state) => state,
            Err(error) => {
                // Latch read-only so subsequent auto-saves cannot wipe an unreadable file.
                self.last_migration_warnings.clear();
                self.write_blocked_by_load_error = Some(error.to_string());
                return ShortcutReloadResult::LoadFailed(error);
            }
        };

        let mut migrated = loaded.clone();
        let migration_warnings = match apply_migrations(&self.migrations, &mut migrated) {
            Ok(warnings) => warnings,
            Err(error) => {
                let message = error.to_string();
                self.last_migration_warnings.clear();
                self.write_blocked_by_load_error = Some(message.clone());
                return ShortcutReloadResult::MigrationFailed(message);
            }
        };

        if let Err(error) = self.validate_override_kinds(&migrated.overrides) {
            self.last_migration_warnings.clear();
            self.write_blocked_by_load_error = Some(error.to_string());
            return ShortcutReloadResult::LoadFailed(error);
        }

        let writeback_error = if migrated != loaded {
            store.save(&migrated).err()
        } else {
            None
        };

        self.write_blocked_by_load_error = None;
        self.last_migration_warnings = migration_warnings;
        self.overrides = migrated.overrides;
        self.hints_enabled_override = migrated.preferences.hints_enabled;
        self.hint_frequency_override = migrated.preferences.hint_frequency;
        self.rebuild_all_matchers();
        self.refresh_derived_state();

        match writeback_error {
            Some(error) => ShortcutReloadResult::ReloadedWithWritebackFailure(error),
            None => ShortcutReloadResult::Reloaded,
        }
    }

    fn validate_override_kinds(
        &self,
        overrides: &BTreeMap<String, BTreeMap<String, Vec<Shortcut>>>,
    ) -> Result<(), StoreError> {
        for (context_id, actions) in overrides {
            let Some(context) = self.context(context_id) else {
                continue;
            };
            for (action_id, shortcuts) in actions {
                let Some(definition) = context.actions.iter().find(|def| def.id == action_id)
                else {
                    continue;
                };
                if let Some(mismatch) = shortcuts
                    .iter()
                    .find(|shortcut| shortcut.kind() != definition.kind)
                {
                    return Err(StoreError::InvalidFormat(format!(
                        "action `{context_id}.{action_id}` expects {:?} shortcuts, got {:?} (`{}`)",
                        definition.kind,
                        mismatch.kind(),
                        mismatch.to_ascii()
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    pub fn default_level_conflicts(&self) -> &[Conflict] {
        &self.default_level_conflicts
    }

    pub fn reanalyze_conflicts(&mut self) {
        self.conflicts = self.analyze_conflicts(false);
        self.rebuild_key_bindings();
    }

    pub fn key_bindings(&self) -> &KeyBindings {
        &self.key_bindings
    }

    pub fn bindings_for(&self, context_id: &str) -> KeyBindings {
        let groups = self
            .key_bindings
            .groups
            .iter()
            .filter(|group| group.context_id == context_id)
            .cloned()
            .collect();
        KeyBindings { groups }
    }

    pub fn active_bindings(&self, window_key: WindowKey) -> KeyBindings {
        let active = self.active_context_ids(window_key);
        let groups = self
            .key_bindings
            .groups
            .iter()
            .filter(|group| active.contains(&group.context_id))
            .cloned()
            .collect();
        KeyBindings { groups }
    }

    pub fn registry_commands(&self, window_key: WindowKey) -> CommandList<()> {
        let commands = self
            .active_bindings(window_key)
            .groups
            .into_iter()
            .flat_map(|group| {
                let group_name = group.display_name;
                group
                    .entries
                    .into_iter()
                    .filter(|entry| entry.include_in_palette)
                    .map(move |entry| {
                        let action_ref = ActionRef::new(entry.context_id, entry.action_id);
                        Command {
                            id: CommandId::Action(action_ref),
                            display_name: entry.display_name,
                            subtitle: entry.description.or_else(|| Some(group_name.clone())),
                            keywords: entry.search_keywords,
                            shortcut: entry.effective_shortcuts.first().cloned(),
                            execute: (),
                        }
                    })
            })
            .collect();
        CommandList::new(commands)
    }

    pub fn with_hint_defaults(mut self, enabled: bool, frequency: HintPolicy) -> Self {
        self.default_hints_enabled = enabled;
        self.default_hint_frequency = frequency;
        self
    }

    pub fn contexts(&self) -> &[ContextDescriptor] {
        &self.contexts
    }

    pub fn context(&self, context_id: &str) -> Option<&ContextDescriptor> {
        let &idx = self.context_index.get(context_id)?;
        self.contexts.get(idx)
    }

    pub fn context_scope(&self, context_id: &str) -> Option<ContextScope> {
        self.context(context_id).map(|context| context.scope)
    }

    pub fn global_contexts(&self) -> impl Iterator<Item = &ContextDescriptor> {
        self.contexts
            .iter()
            .filter(|context| context.scope == ContextScope::Global)
    }

    pub fn mutually_exclusive_contexts(&self) -> &[BTreeSet<String>] {
        &self.mutually_exclusive_contexts
    }

    pub fn action_definition(&self, action: &ActionRef) -> Option<&ShortcutActionDefinition> {
        self.context(&action.context_id)?
            .actions
            .iter()
            .find(|def| def.id == action.action_id)
    }

    pub fn overrides(&self) -> &BTreeMap<String, BTreeMap<String, Vec<Shortcut>>> {
        &self.overrides
    }

    pub fn window_keys(&self) -> Vec<WindowKey> {
        self.windows.keys().copied().collect()
    }

    pub fn remove_window(&mut self, window_key: WindowKey) -> bool {
        self.windows.remove(&window_key).is_some()
    }

    pub fn chord_timeout(&self) -> Duration {
        self.chord_timeout
    }

    pub fn set_chord_timeout(&mut self, timeout: Duration) {
        if self.chord_timeout == timeout {
            return;
        }
        self.chord_timeout = timeout;
        self.rebuild_all_matchers();
    }

    pub fn is_debug_recording(&self) -> bool {
        self.debug_recording
    }

    pub fn set_debug_recording(&mut self, enabled: bool) {
        self.debug_recording = enabled;
        for router in self.windows.values_mut() {
            router.set_debug_recording(enabled);
        }
    }

    pub fn set_liveness_filter(&mut self, filter: Option<ActivationLivenessFilter>) {
        self.liveness_filter = filter.clone();
        for router in self.windows.values_mut() {
            router.set_liveness_filter(filter.clone());
        }
    }

    pub fn activate_context(
        &mut self,
        window_key: WindowKey,
        context_id: &str,
    ) -> Result<ActivationId, RegistryError> {
        let Some(context) = self.context(context_id) else {
            return Err(RegistryError::UnknownContext(context_id.to_string()));
        };
        if context.scope == ContextScope::Global {
            return Err(RegistryError::GlobalContextActivationNotAllowed(
                context_id.to_string(),
            ));
        }
        let activation_id = ActivationId(self.next_activation_id);
        self.next_activation_id = self
            .next_activation_id
            .checked_add(1)
            .expect("activation id overflow");
        let bindings = self.bindings_for_context(context_id);
        let matcher = ContextMatcher::new(
            context_id,
            Some(activation_id),
            bindings,
            self.chord_timeout,
        );
        let debug_recording = self.debug_recording;
        let liveness_filter = self.liveness_filter.clone();
        let router = self.windows.entry(window_key).or_insert_with(|| {
            let mut router = RegistryEventRouter::new();
            router.set_debug_recording(debug_recording);
            router.set_liveness_filter(liveness_filter);
            router
        });
        router.push(matcher);
        Ok(activation_id)
    }

    pub fn deactivate_context(&mut self, activation_id: ActivationId) -> bool {
        let mut removed = false;
        self.windows.retain(|_, router| {
            if router.remove(activation_id) {
                removed = true;
            }
            !router.is_empty()
        });
        removed
    }

    pub fn route_event(
        &mut self,
        window_key: WindowKey,
        event: &InputEvent,
        now: Instant,
    ) -> RouteResult {
        let Some(router) = self.windows.get_mut(&window_key) else {
            return RouteResult {
                outcome: RouteOutcome::Ignored,
                debug_event: None,
            };
        };
        let result = router.route_event(event, now);
        if router.is_empty() {
            self.windows.remove(&window_key);
        }
        result
    }

    pub fn flush_continuous(
        &mut self,
        window_key: WindowKey,
    ) -> Vec<(ActionRef, Option<ActivationId>, f64)> {
        let Some(router) = self.windows.get_mut(&window_key) else {
            return Vec::new();
        };
        let flushed = router.flush_continuous();
        if router.is_empty() {
            self.windows.remove(&window_key);
        }
        flushed
    }

    pub fn interrupt(&mut self, window_key: WindowKey) {
        if let Some(router) = self.windows.get_mut(&window_key) {
            router.interrupt();
        }
    }

    pub fn interrupt_all(&mut self) {
        for router in self.windows.values_mut() {
            router.interrupt();
        }
    }

    pub fn has_active_chord(&self, window_key: WindowKey, now: Instant) -> bool {
        self.windows
            .get(&window_key)
            .is_some_and(|router| router.has_active_chord(now))
    }

    pub fn would_match_in_progress_step(
        &self,
        window_key: WindowKey,
        step: &Step,
        now: Instant,
    ) -> bool {
        self.windows
            .get(&window_key)
            .is_some_and(|router| router.would_match_in_progress_step(step, now))
    }

    pub fn would_match_step(
        &self,
        window_key: WindowKey,
        step: &Step,
        text_input_focused: bool,
        prefer_character_input: bool,
        now: Instant,
    ) -> bool {
        self.windows.get(&window_key).is_some_and(|router| {
            router.would_match_step(step, text_input_focused, prefer_character_input, now)
        })
    }

    pub fn has_active_binding_in_contexts(
        &self,
        window_key: WindowKey,
        step: &Step,
        matches_context: impl FnMut(&str) -> bool,
    ) -> bool {
        self.windows
            .get(&window_key)
            .is_some_and(|router| router.has_step_zero_match_in_contexts(step, matches_context))
    }

    pub fn activation_snapshot(&self, window_key: WindowKey) -> ActivationSnapshot {
        let Some(router) = self.windows.get(&window_key) else {
            return ActivationSnapshot::default();
        };
        let entries = router
            .activation_order()
            .into_iter()
            .filter_map(|(context_id, activation_id)| {
                let context = self.context(&context_id)?;
                Some(ActivationEntry {
                    activation_id,
                    context_id,
                    display_name: context.display_name.clone(),
                    scope: context.scope,
                })
            })
            .collect();
        ActivationSnapshot { entries }
    }

    pub fn active_context_ids(&self, window_key: WindowKey) -> BTreeSet<String> {
        let mut ids: BTreeSet<String> = self
            .activation_snapshot(window_key)
            .entries
            .into_iter()
            .map(|entry| entry.context_id)
            .collect();
        for context in self.global_contexts() {
            ids.insert(context.id.clone());
        }
        ids
    }

    pub fn record_action_fired(&mut self, event: ActionFiredEvent) {
        if self.action_fired_events.len() >= MAX_ACTION_FIRED_EVENTS {
            self.action_fired_events.remove(0);
        }
        self.action_fired_events.push(event);
    }

    pub fn action_fired_events(&self) -> &[ActionFiredEvent] {
        &self.action_fired_events
    }

    pub fn drain_action_fired(&mut self) -> Vec<ActionFiredEvent> {
        std::mem::take(&mut self.action_fired_events)
    }

    pub fn shortcuts_for(&self, action: &ActionRef) -> Vec<Shortcut> {
        if let Some(overrides) = self
            .overrides
            .get(&action.context_id)
            .and_then(|actions| actions.get(&action.action_id))
        {
            return overrides.clone();
        }
        self.action_definition(action)
            .map(|def| def.default_shortcuts.clone())
            .unwrap_or_default()
    }

    pub fn display_strings_for(&self, action: &ActionRef, platform: Platform) -> Vec<String> {
        self.shortcuts_for(action)
            .into_iter()
            .map(|shortcut| shortcut.display_string(platform))
            .collect()
    }

    pub fn is_customized(&self, action: &ActionRef) -> bool {
        self.overrides
            .get(&action.context_id)
            .and_then(|actions| actions.get(&action.action_id))
            .is_some()
    }

    pub fn set_shortcuts(
        &mut self,
        action: &ActionRef,
        shortcuts: Vec<Shortcut>,
    ) -> Result<(), RegistryError> {
        let Some(definition) = self.action_definition(action) else {
            return Err(RegistryError::UnknownAction(
                action.context_id.clone(),
                action.action_id.clone(),
            ));
        };
        if let Some(mismatch) = shortcuts
            .iter()
            .find(|shortcut| shortcut.kind() != definition.kind)
        {
            return Err(RegistryError::ShortcutKindMismatch {
                context_id: action.context_id.clone(),
                action_id: action.action_id.clone(),
                expected: definition.kind,
                actual: mismatch.kind(),
                shortcut: mismatch.to_ascii(),
            });
        }
        self.overrides
            .entry(action.context_id.clone())
            .or_default()
            .insert(action.action_id.clone(), shortcuts);
        self.rebuild_context_matchers(&action.context_id);
        self.refresh_derived_state();
        Ok(())
    }

    pub fn remove_shortcut(
        &mut self,
        action: &ActionRef,
        index: usize,
    ) -> Result<bool, RegistryError> {
        if self.action_definition(action).is_none() {
            return Err(RegistryError::UnknownAction(
                action.context_id.clone(),
                action.action_id.clone(),
            ));
        }
        let Some(context_map) = self.overrides.get_mut(&action.context_id) else {
            return Ok(false);
        };
        let Some(current) = context_map.get_mut(&action.action_id) else {
            return Ok(false);
        };
        if index >= current.len() {
            return Ok(false);
        }
        current.remove(index);
        if current.is_empty() {
            context_map.remove(&action.action_id);
            if context_map.is_empty() {
                self.overrides.remove(&action.context_id);
            }
        }
        self.rebuild_context_matchers(&action.context_id);
        self.refresh_derived_state();
        Ok(true)
    }

    pub fn reset(&mut self, action: &ActionRef) -> bool {
        let Some(context_map) = self.overrides.get_mut(&action.context_id) else {
            return false;
        };
        if context_map.remove(&action.action_id).is_none() {
            return false;
        }
        if context_map.is_empty() {
            self.overrides.remove(&action.context_id);
        }
        self.rebuild_context_matchers(&action.context_id);
        self.refresh_derived_state();
        true
    }

    pub fn reset_context(&mut self, context_id: &str) -> bool {
        if self.overrides.remove(context_id).is_none() {
            return false;
        }
        self.rebuild_context_matchers(context_id);
        self.refresh_derived_state();
        true
    }

    pub fn reset_all(&mut self) -> Vec<ActionRef> {
        let previous = std::mem::take(&mut self.overrides);
        let mut changed_contexts = BTreeSet::new();
        let mut changed_actions = Vec::new();
        for (context_id, actions) in previous {
            changed_contexts.insert(context_id.clone());
            for action_id in actions.into_keys() {
                changed_actions.push(ActionRef::new(context_id.clone(), action_id));
            }
        }
        let did_change = !changed_contexts.is_empty();
        for context_id in changed_contexts {
            self.rebuild_context_matchers(&context_id);
        }
        if did_change {
            self.refresh_derived_state();
        }
        changed_actions
    }

    pub fn default_hints_enabled(&self) -> bool {
        self.default_hints_enabled
    }

    pub fn hints_enabled(&self) -> bool {
        self.hints_enabled_override
            .unwrap_or(self.default_hints_enabled)
    }

    pub fn hints_enabled_override(&self) -> Option<bool> {
        self.hints_enabled_override
    }

    pub fn set_hints_enabled(&mut self, enabled: bool) {
        self.hints_enabled_override = (enabled != self.default_hints_enabled).then_some(enabled);
    }

    pub fn default_hint_frequency(&self) -> HintPolicy {
        self.default_hint_frequency
    }

    pub fn hint_frequency(&self) -> HintPolicy {
        self.hint_frequency_override
            .unwrap_or(self.default_hint_frequency)
    }

    pub fn hint_frequency_override(&self) -> Option<HintPolicy> {
        self.hint_frequency_override
    }

    pub fn set_hint_frequency(&mut self, frequency: HintPolicy) {
        self.hint_frequency_override =
            (frequency != self.default_hint_frequency).then_some(frequency);
    }

    fn bindings_for_context(&self, context_id: &str) -> Vec<ContextActionBinding> {
        let Some(context) = self.context(context_id) else {
            return Vec::new();
        };
        context
            .actions
            .iter()
            .map(|action| {
                let shortcuts = self
                    .overrides
                    .get(context_id)
                    .and_then(|actions| actions.get(action.id))
                    .cloned()
                    .unwrap_or_else(|| action.default_shortcuts.clone());
                ContextActionBinding {
                    action_id: action.id.to_string(),
                    allows_key_repeat: action.allows_key_repeat,
                    shortcuts,
                }
            })
            .collect()
    }

    fn rebuild_context_matchers(&mut self, context_id: &str) {
        let bindings = self.bindings_for_context(context_id);
        for router in self.windows.values_mut() {
            router.rebuild_context(context_id, &bindings, self.chord_timeout);
        }
    }

    fn rebuild_all_matchers(&mut self) {
        let bindings_by_context = self
            .contexts
            .iter()
            .map(|context| (context.id.clone(), self.bindings_for_context(&context.id)))
            .collect();
        for router in self.windows.values_mut() {
            router.rebuild_all(&bindings_by_context, self.chord_timeout);
        }
    }

    fn analyze_conflicts(&self, defaults_only: bool) -> Vec<Conflict> {
        let mut occurrences = Vec::new();
        let mut scopes = BTreeMap::new();
        for context in &self.contexts {
            scopes.insert(context.id.clone(), context.scope);
            for action in &context.actions {
                let shortcuts = if defaults_only {
                    &action.default_shortcuts
                } else {
                    self.overrides
                        .get(&context.id)
                        .and_then(|actions| actions.get(action.id))
                        .unwrap_or(&action.default_shortcuts)
                };
                for shortcut in shortcuts {
                    occurrences.push(Occurrence::new(
                        context.id.clone(),
                        action.id,
                        shortcut.clone(),
                    ));
                }
            }
        }
        let system_shortcuts = self.system_shortcuts_provider.current_system_shortcuts();
        ConflictAnalyzer::analyze(
            &occurrences,
            &self.mutually_exclusive_contexts,
            &system_shortcuts,
            &scopes,
        )
    }

    fn refresh_default_level_conflicts(&mut self) {
        self.default_level_conflicts = self.analyze_conflicts(true);
    }

    fn refresh_derived_state(&mut self) {
        self.conflicts = self.analyze_conflicts(false);
        self.rebuild_key_bindings();
    }

    fn rebuild_key_bindings(&mut self) {
        let groups = self
            .contexts
            .iter()
            .map(|context| {
                let entries = context
                    .actions
                    .iter()
                    .map(|action| {
                        let override_shortcuts = self
                            .overrides
                            .get(&context.id)
                            .and_then(|actions| actions.get(action.id));
                        let effective_shortcuts = override_shortcuts
                            .cloned()
                            .unwrap_or_else(|| action.default_shortcuts.clone());
                        let conflicts = self
                            .conflicts
                            .iter()
                            .filter(|conflict| conflict.involves(&context.id, action.id))
                            .cloned()
                            .collect();
                        KeyBindingsEntry {
                            context_id: context.id.clone(),
                            action_id: action.id.to_string(),
                            display_name: action.display_name.clone(),
                            description: action.description.clone(),
                            kind: action.kind,
                            effective_shortcuts,
                            is_customized: override_shortcuts.is_some(),
                            conflicts,
                            include_in_palette: action.include_in_palette,
                            search_keywords: action.search_keywords.clone(),
                        }
                    })
                    .collect();
                KeyBindingsGroup {
                    context_id: context.id.clone(),
                    display_name: context.display_name.clone(),
                    include_in_settings: context.include_in_settings,
                    entries,
                }
            })
            .collect();
        self.key_bindings = KeyBindings { groups };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::action::{ActionFiredSource, ShortcutDispatch};
    use crate::context::ContextSpec;
    use crate::debug::DebugOutcome;
    use crate::define_actions;
    use crate::shortcut::{KeyCode, Modifiers, ScrollDirection};

    define_actions! {
        enum AppAction {
            Open {
                id: "open",
                display_name: "Open",
                defaults: ["cmd+o"],
            },
            Toggle {
                id: "toggle",
                display_name: "Toggle",
                defaults: ["t"],
                allows_key_repeat: false,
            },
            Chord {
                id: "chord",
                display_name: "Chord",
                defaults: ["opt+cmd+k, cmd+r"],
            },
        }
    }

    define_actions! {
        enum CanvasAction {
            Toggle {
                id: "toggle",
                display_name: "Canvas Toggle",
                defaults: ["t"],
                allows_key_repeat: true,
            },
            Rotate {
                id: "rotate",
                display_name: "Rotate",
                kind: ShortcutKind::Continuous,
                defaults: ["opt+scroll-up @1"],
            },
        }
    }

    fn key_down(key: KeyCode, modifiers: Modifiers, is_repeat: bool) -> InputEvent {
        InputEvent::KeyDown {
            key,
            modifiers,
            is_repeat,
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

    fn make_registry() -> ShortcutRegistry {
        let app = ContextSpec::local::<AppAction>("app").build();
        let canvas = ContextSpec::local::<CanvasAction>("canvas.shared").build();
        ShortcutRegistry::new(vec![app, canvas], vec![]).unwrap()
    }

    #[test]
    fn validates_context_ids_reserved_name_mutex_and_duplicate_actions() {
        let a1 = ContextSpec::local::<AppAction>("app").build();
        let a2 = ContextSpec::local::<AppAction>("app").build();
        assert_eq!(
            ShortcutRegistry::new(vec![a1, a2], vec![]).err(),
            Some(RegistryError::DuplicateContextId("app".to_string()))
        );

        let reserved = ContextSpec::local::<AppAction>("preferences").build();
        assert_eq!(
            ShortcutRegistry::new(vec![reserved], vec![]).err(),
            Some(RegistryError::ReservedContextId)
        );

        let app = ContextSpec::local::<AppAction>("app").build();
        let mutex = vec![BTreeSet::from(["app".to_string(), "ghost".to_string()])];
        assert_eq!(
            ShortcutRegistry::new(vec![app], mutex).err(),
            Some(RegistryError::UnknownMutuallyExclusiveContext(
                "ghost".to_string()
            ))
        );

        let dup_def =
            ShortcutActionDefinition::try_new("same", "Same", ShortcutKind::Discrete, vec![])
                .unwrap();
        let dup_ctx =
            ContextSpec::local_with_actions("dup", vec![dup_def.clone(), dup_def]).build();
        assert_eq!(
            ShortcutRegistry::new(vec![dup_ctx], vec![]).err(),
            Some(RegistryError::DuplicateActionId {
                context_id: "dup".to_string(),
                action_id: "same".to_string(),
            })
        );
    }

    #[test]
    fn set_shortcuts_rejects_wrong_kind_and_tracks_customization() {
        let mut registry = make_registry();
        let open = ActionRef::new("app", "open");
        let rotate = ActionRef::new("canvas.shared", "rotate");

        let scroll = Shortcut::parse_ascii("opt+scroll-up @0.5").unwrap();
        let err = registry
            .set_shortcuts(&open, vec![scroll.clone()])
            .unwrap_err();
        assert_eq!(
            err,
            RegistryError::ShortcutKindMismatch {
                context_id: "app".to_string(),
                action_id: "open".to_string(),
                expected: ShortcutKind::Discrete,
                actual: ShortcutKind::Continuous,
                shortcut: scroll.to_ascii(),
            }
        );

        let key = Shortcut::parse_ascii("cmd+j").unwrap();
        assert_eq!(
            registry
                .set_shortcuts(&rotate, vec![key.clone()])
                .unwrap_err(),
            RegistryError::ShortcutKindMismatch {
                context_id: "canvas.shared".to_string(),
                action_id: "rotate".to_string(),
                expected: ShortcutKind::Continuous,
                actual: ShortcutKind::Discrete,
                shortcut: key.to_ascii(),
            }
        );

        assert!(!registry.is_customized(&open));
        registry
            .set_shortcuts(
                &open,
                vec![key.clone(), Shortcut::parse_ascii("cmd+p").unwrap()],
            )
            .unwrap();
        assert!(registry.is_customized(&open));
        assert_eq!(
            registry.display_strings_for(&open, Platform::MacOs),
            vec!["⌘J", "⌘P"]
        );

        assert!(registry.remove_shortcut(&open, 1).unwrap());
        assert_eq!(registry.shortcuts_for(&open), vec![key]);
        assert!(registry.remove_shortcut(&open, 0).unwrap());
        assert!(!registry.is_customized(&open));
        assert_eq!(
            registry.shortcuts_for(&open),
            vec![Shortcut::parse_ascii_for("cmd+o", Platform::MacOs).unwrap()]
        );

        registry
            .set_shortcuts(&open, vec![Shortcut::parse_ascii("cmd+l").unwrap()])
            .unwrap();
        assert_eq!(registry.reset_all(), vec![open.clone()]);
        assert!(!registry.is_customized(&open));
    }

    #[test]
    fn innermost_context_wins_and_resets_outer_chord_on_fire() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        registry.activate_context(w1, "app").unwrap();
        registry.activate_context(w1, "canvas.shared").unwrap();
        let t0 = Instant::now();

        let chord_step1 =
            registry.route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0);
        assert_eq!(
            chord_step1.outcome,
            RouteOutcome::Advanced {
                action: ActionRef::new("app", "chord"),
                consume_event: false,
            }
        );

        let fired = registry.route_event(
            w1,
            &key_down(KeyCode::Char('t'), Modifiers::NONE, false),
            t0,
        );
        assert_eq!(
            fired.outcome,
            RouteOutcome::Fired {
                action: ActionRef::new("canvas.shared", "toggle"),
                activation_id: Some(ActivationId(2)),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        let after_reset = registry.route_event(w1, &key_down(KeyCode::Char('r'), cmd(), false), t0);
        assert_eq!(after_reset.outcome, RouteOutcome::Ignored);
    }

    #[test]
    fn duplicate_activation_preserves_remaining_instance_and_order() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let first = registry.activate_context(w1, "canvas.shared").unwrap();
        let second = registry.activate_context(w1, "canvas.shared").unwrap();

        let snapshot = registry.activation_snapshot(w1);
        assert_eq!(
            snapshot
                .entries
                .iter()
                .map(|entry| entry.activation_id)
                .collect::<Vec<_>>(),
            vec![first, second]
        );
        assert_eq!(
            snapshot
                .innermost_first()
                .iter()
                .map(|entry| entry.activation_id)
                .collect::<Vec<_>>(),
            vec![second, first]
        );

        assert!(registry.deactivate_context(second));
        let remaining = registry.activation_snapshot(w1);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining.entries[0].activation_id, first);
    }

    #[test]
    fn isolates_chords_and_interrupts_per_window() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let w2 = WindowKey(2);
        registry.activate_context(w1, "app").unwrap();
        registry.activate_context(w1, "canvas.shared").unwrap();
        let w2_canvas = registry.activate_context(w2, "canvas.shared").unwrap();
        registry.activate_context(w2, "app").unwrap();
        let t0 = Instant::now();

        assert!(matches!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert_eq!(
            registry
                .route_event(w2, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );

        let scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            delta: 2.5,
        };
        assert_eq!(
            registry.route_event(w1, &scroll, t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(ActivationId(2)),
            }
        );
        assert_eq!(
            registry.route_event(w2, &scroll, t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(w2_canvas),
            }
        );

        registry.interrupt(w1);
        assert!(registry.flush_continuous(w1).is_empty());
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry.flush_continuous(w2),
            vec![(
                ActionRef::new("canvas.shared", "rotate"),
                Some(w2_canvas),
                2.5
            )]
        );
    }

    #[test]
    fn suppresses_key_repeat_when_disallowed_and_records_debug_only_when_enabled() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        registry.activate_context(w1, "app").unwrap();
        let t0 = Instant::now();

        let off =
            registry.route_event(w1, &key_down(KeyCode::Char('t'), Modifiers::NONE, true), t0);
        assert_eq!(
            off.outcome,
            RouteOutcome::SuppressedKeyRepeat {
                action: ActionRef::new("app", "toggle"),
            }
        );
        assert!(off.debug_event.is_none());

        registry.set_debug_recording(true);
        let on = registry.route_event(w1, &key_down(KeyCode::Char('t'), Modifiers::NONE, true), t0);
        assert_eq!(
            on.debug_event.unwrap().outcome,
            DebugOutcome::SuppressedKeyRepeat(ActionRef::new("app", "toggle"))
        );

        let fired = registry.route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0);
        assert_eq!(
            fired.debug_event.unwrap().outcome,
            DebugOutcome::Dispatched {
                action: ActionRef::new("app", "open"),
                stack_depth: 0,
            }
        );

        let miss = registry.route_event(
            w1,
            &key_down(KeyCode::Char('z'), Modifiers::NONE, false),
            t0,
        );
        assert_eq!(miss.outcome, RouteOutcome::Ignored);
        assert_eq!(miss.debug_event.unwrap().outcome, DebugOutcome::NoMatch);
    }

    #[test]
    fn liveness_filter_skips_dead_activations_in_snapshot_and_routing() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let app_id = registry.activate_context(w1, "app").unwrap();
        let canvas_id = registry.activate_context(w1, "canvas.shared").unwrap();

        let canvas_live = Arc::new(AtomicBool::new(true));
        let filter_flag = Arc::clone(&canvas_live);
        registry.set_liveness_filter(Some(Arc::new(move |id| {
            id != canvas_id || filter_flag.load(Ordering::SeqCst)
        })));

        canvas_live.store(false, Ordering::SeqCst);

        let snapshot = registry.activation_snapshot(w1);
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot.entries[0].activation_id, app_id);

        let fired = registry.route_event(
            w1,
            &key_down(KeyCode::Char('t'), Modifiers::NONE, false),
            Instant::now(),
        );
        assert_eq!(
            fired.outcome,
            RouteOutcome::Fired {
                action: ActionRef::new("app", "toggle"),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );
    }

    #[test]
    fn tracks_hint_preferences_with_default_omission_and_fired_events() {
        let mut registry = make_registry().with_hint_defaults(true, HintPolicy::OncePerSession);

        assert!(registry.hints_enabled());
        assert_eq!(registry.hints_enabled_override(), None);
        registry.set_hints_enabled(false);
        assert!(!registry.hints_enabled());
        assert_eq!(registry.hints_enabled_override(), Some(false));
        registry.set_hints_enabled(true);
        assert_eq!(registry.hints_enabled_override(), None);

        let timeout = HintPolicy::Timeout(Duration::from_secs(30));
        assert_eq!(registry.hint_frequency_override(), None);
        registry.set_hint_frequency(timeout);
        assert_eq!(registry.hint_frequency(), timeout);
        assert_eq!(registry.hint_frequency_override(), Some(timeout));
        registry.set_hint_frequency(HintPolicy::OncePerSession);
        assert_eq!(registry.hint_frequency_override(), None);

        let event = ActionFiredEvent::new("app", "open", ActionFiredSource::Programmatic);
        registry.record_action_fired(event.clone());
        assert_eq!(registry.action_fired_events(), std::slice::from_ref(&event));
        assert_eq!(registry.drain_action_fired(), vec![event]);
        assert!(registry.action_fired_events().is_empty());
    }

    #[test]
    fn throttled_continuous_scroll_preserves_cooldown_across_and_within_contexts() {
        define_actions! {
            enum OuterScrollAction {
                Zoom {
                    id: "zoom",
                    display_name: "Zoom",
                    kind: ShortcutKind::Continuous,
                    defaults: ["opt+scroll-up @0"],
                },
            }
        }

        define_actions! {
            enum InnerScrollAction {
                Primary {
                    id: "primary",
                    display_name: "Primary",
                    kind: ShortcutKind::Continuous,
                    defaults: ["opt+scroll-up @0"],
                },
                Secondary {
                    id: "secondary",
                    display_name: "Secondary",
                    kind: ShortcutKind::Continuous,
                    defaults: ["opt+scroll-up @0"],
                },
            }
        }

        let outer = ContextSpec::local::<OuterScrollAction>("outer").build();
        let inner = ContextSpec::local::<InnerScrollAction>("inner").build();
        let mut registry = ShortcutRegistry::new(vec![outer, inner], vec![]).unwrap();
        let w1 = WindowKey(1);
        registry.activate_context(w1, "outer").unwrap();
        let inner_id = registry.activate_context(w1, "inner").unwrap();

        let scroll = InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            delta: 1.5,
        };
        let t0 = Instant::now();

        assert_eq!(
            registry.route_event(w1, &scroll, t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("inner", "primary"),
                activation_id: Some(inner_id),
            }
        );
        assert_eq!(
            registry
                .route_event(w1, &scroll, t0 + Duration::from_millis(50))
                .outcome,
            RouteOutcome::ContinuousThrottled {
                action: ActionRef::new("inner", "primary"),
                activation_id: Some(inner_id),
            }
        );
        assert_eq!(
            registry
                .route_event(w1, &scroll, t0 + Duration::from_millis(100))
                .outcome,
            RouteOutcome::ContinuousThrottled {
                action: ActionRef::new("inner", "primary"),
                activation_id: Some(inner_id),
            }
        );
        assert_eq!(
            registry
                .route_event(w1, &scroll, t0 + Duration::from_millis(350))
                .outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("inner", "primary"),
                activation_id: Some(inner_id),
            }
        );
        assert_eq!(
            registry.flush_continuous(w1),
            vec![(ActionRef::new("inner", "primary"), Some(inner_id), 3.0)]
        );
    }

    #[test]
    fn flush_continuous_drops_deactivated_and_dead_deltas_and_isolates_duplicates() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        registry.activate_context(w1, "app").unwrap();
        let canvas_a = registry.activate_context(w1, "canvas.shared").unwrap();
        let canvas_b = registry.activate_context(w1, "canvas.shared").unwrap();

        let scroll = |delta| InputEvent::Scroll {
            direction: ScrollDirection::Up,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::NONE
            },
            delta,
        };
        let t0 = Instant::now();

        assert_eq!(
            registry.route_event(w1, &scroll(1.0), t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(canvas_b),
            }
        );
        assert!(registry.deactivate_context(canvas_b));
        assert!(registry.flush_continuous(w1).is_empty());

        assert_eq!(
            registry.route_event(w1, &scroll(1.0), t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(canvas_a),
            }
        );
        let canvas_c = registry.activate_context(w1, "canvas.shared").unwrap();
        assert_eq!(
            registry.route_event(w1, &scroll(2.0), t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(canvas_c),
            }
        );
        assert!(registry.deactivate_context(canvas_c));
        assert_eq!(
            registry.flush_continuous(w1),
            vec![(
                ActionRef::new("canvas.shared", "rotate"),
                Some(canvas_a),
                1.0
            )]
        );

        let w2 = WindowKey(2);
        let dead_id = registry.activate_context(w2, "canvas.shared").unwrap();
        let live_flag = Arc::new(AtomicBool::new(true));
        let filter_flag = Arc::clone(&live_flag);
        registry.set_liveness_filter(Some(Arc::new(move |id| {
            id != dead_id || filter_flag.load(Ordering::SeqCst)
        })));

        assert_eq!(
            registry.route_event(w2, &scroll(4.0), t0).outcome,
            RouteOutcome::ContinuousQueued {
                action: ActionRef::new("canvas.shared", "rotate"),
                activation_id: Some(dead_id),
            }
        );
        live_flag.store(false, Ordering::SeqCst);
        assert!(registry.flush_continuous(w2).is_empty());
        assert_eq!(registry.window_keys(), vec![w1]);
    }

    #[test]
    fn live_matcher_rebuilds_on_rebind_unbind_remove_reset_and_chord_timeout() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let app_id = registry.activate_context(w1, "app").unwrap();
        let open = ActionRef::new("app", "open");
        let t0 = Instant::now();

        registry
            .set_shortcuts(&open, vec![Shortcut::parse_ascii("cmd+j").unwrap()])
            .unwrap();
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('j'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Fired {
                action: open.clone(),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        registry.set_shortcuts(&open, vec![]).unwrap();
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('j'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );

        assert!(registry.reset(&open));
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Fired {
                action: open.clone(),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        registry
            .set_shortcuts(
                &open,
                vec![
                    Shortcut::parse_ascii("cmd+j").unwrap(),
                    Shortcut::parse_ascii("cmd+p").unwrap(),
                ],
            )
            .unwrap();
        assert!(registry.remove_shortcut(&open, 0).unwrap());
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('j'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('p'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Fired {
                action: open.clone(),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        assert!(registry.reset_context("app"));
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('p'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Fired {
                action: open,
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        registry.set_chord_timeout(Duration::from_millis(100));
        assert!(matches!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert_eq!(
            registry
                .route_event(
                    w1,
                    &key_down(KeyCode::Char('r'), cmd(), false),
                    t0 + Duration::from_millis(150),
                )
                .outcome,
            RouteOutcome::Ignored
        );

        assert!(matches!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert_eq!(
            registry
                .route_event(
                    w1,
                    &key_down(KeyCode::Char('r'), cmd(), false),
                    t0 + Duration::from_millis(50),
                )
                .outcome,
            RouteOutcome::Fired {
                action: ActionRef::new("app", "chord"),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );
    }

    #[test]
    fn records_debug_advanced_and_nonzero_stack_depth() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let app_id = registry.activate_context(w1, "app").unwrap();
        registry.activate_context(w1, "canvas.shared").unwrap();
        registry.set_debug_recording(true);
        let t0 = Instant::now();

        let advanced =
            registry.route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0);
        assert_eq!(
            advanced.debug_event.unwrap().outcome,
            DebugOutcome::Advanced(ActionRef::new("app", "chord"))
        );

        let outer_fire = registry.route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0);
        assert_eq!(
            outer_fire.outcome,
            RouteOutcome::Fired {
                action: ActionRef::new("app", "open"),
                activation_id: Some(app_id),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 1,
            }
        );
        assert_eq!(
            outer_fire.debug_event.unwrap().outcome,
            DebugOutcome::Dispatched {
                action: ActionRef::new("app", "open"),
                stack_depth: 1,
            }
        );
    }

    #[test]
    fn validates_invalid_action_definition_and_unknown_action_errors() {
        let bad_def = ShortcutActionDefinition {
            id: "bad",
            display_name: "Bad".to_string(),
            description: None,
            kind: ShortcutKind::Continuous,
            default_shortcuts: vec![Shortcut::parse_ascii("cmd+k").unwrap()],
            allows_key_repeat: true,
            include_in_palette: true,
            search_keywords: Vec::new(),
        };
        let bad_ctx = ContextSpec::local_with_actions("bad", vec![bad_def]).build();
        assert!(matches!(
            ShortcutRegistry::new(vec![bad_ctx], vec![]).err(),
            Some(RegistryError::InvalidActionDefinition(_))
        ));

        let mut registry = make_registry();
        let missing = ActionRef::new("app", "nonexistent");
        assert_eq!(
            registry.set_shortcuts(&missing, vec![]).unwrap_err(),
            RegistryError::UnknownAction("app".to_string(), "nonexistent".to_string())
        );
        assert_eq!(
            registry.remove_shortcut(&missing, 0).unwrap_err(),
            RegistryError::UnknownAction("app".to_string(), "nonexistent".to_string())
        );
    }

    #[test]
    fn global_contexts_reject_window_activation_and_appear_in_active_context_ids() {
        let app = ContextSpec::local::<AppAction>("app").build();
        let global = ContextSpec::global::<AppAction>("global.hotkeys").build();
        let mut registry = ShortcutRegistry::new(vec![app, global], vec![]).unwrap();

        let w1 = WindowKey(1);
        let w2 = WindowKey(2);
        assert_eq!(
            registry.activate_context(w1, "global.hotkeys").unwrap_err(),
            RegistryError::GlobalContextActivationNotAllowed("global.hotkeys".to_string())
        );
        registry.activate_context(w1, "app").unwrap();

        assert_eq!(
            registry.active_context_ids(w1),
            BTreeSet::from(["app".to_string(), "global.hotkeys".to_string()])
        );
        assert_eq!(
            registry.active_context_ids(w2),
            BTreeSet::from(["global.hotkeys".to_string()])
        );
        assert_eq!(
            registry
                .global_contexts()
                .map(|ctx| ctx.id.as_str())
                .collect::<Vec<_>>(),
            vec!["global.hotkeys"]
        );
    }

    #[test]
    fn remove_window_interrupt_all_and_cross_window_chord_preservation() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let w2 = WindowKey(2);
        registry.activate_context(w1, "app").unwrap();
        let w2_app = registry.activate_context(w2, "app").unwrap();
        let t0 = Instant::now();

        assert!(matches!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert!(matches!(
            registry
                .route_event(w2, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));

        registry.interrupt(w1);
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w2, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Fired {
                action: ActionRef::new("app", "chord"),
                activation_id: Some(w2_app),
                dispatch: ShortcutDispatch::Discrete,
                stack_depth: 0,
            }
        );

        assert!(matches!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        assert!(matches!(
            registry
                .route_event(w2, &key_down(KeyCode::Char('k'), opt_cmd(), false), t0)
                .outcome,
            RouteOutcome::Advanced { .. }
        ));
        registry.interrupt_all();
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
        assert_eq!(
            registry
                .route_event(w2, &key_down(KeyCode::Char('r'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );

        assert!(registry.remove_window(w1));
        assert!(!registry.remove_window(w1));
        assert_eq!(registry.window_keys(), vec![w2]);
        assert_eq!(
            registry
                .route_event(w1, &key_down(KeyCode::Char('o'), cmd(), false), t0)
                .outcome,
            RouteOutcome::Ignored
        );
    }

    #[test]
    fn evicts_empty_window_after_liveness_pruning_and_caps_action_fired_events() {
        let mut registry = make_registry();
        let w1 = WindowKey(1);
        let id = registry.activate_context(w1, "app").unwrap();

        let live = Arc::new(AtomicBool::new(true));
        let filter_flag = Arc::clone(&live);
        registry.set_liveness_filter(Some(Arc::new(move |candidate| {
            candidate != id || filter_flag.load(Ordering::SeqCst)
        })));
        live.store(false, Ordering::SeqCst);

        assert_eq!(
            registry
                .route_event(
                    w1,
                    &key_down(KeyCode::Char('o'), cmd(), false),
                    Instant::now()
                )
                .outcome,
            RouteOutcome::Ignored
        );
        assert!(registry.window_keys().is_empty());

        for idx in 0..(MAX_ACTION_FIRED_EVENTS + 10) {
            registry.record_action_fired(ActionFiredEvent::new(
                "app",
                format!("action-{idx}"),
                ActionFiredSource::Programmatic,
            ));
        }
        assert_eq!(
            registry.action_fired_events().len(),
            MAX_ACTION_FIRED_EVENTS
        );
        assert_eq!(registry.action_fired_events()[0].action_id, "action-10");
        assert_eq!(
            registry.action_fired_events().last().unwrap().action_id,
            format!("action-{}", MAX_ACTION_FIRED_EVENTS + 9)
        );
    }

    #[test]
    fn corrupt_file_latches_writes_until_cleared_or_reloaded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bindings.toml");
        let corrupt = "not valid toml = [[[";
        std::fs::write(&path, corrupt).unwrap();

        let mut registry = make_registry();
        let load =
            registry.attach_store(Box::new(crate::persistence::FileStore::toml(&path)), vec![]);
        assert!(matches!(load, ShortcutReloadResult::LoadFailed(_)));
        assert!(registry.is_write_blocked_by_load_error());
        assert!(registry.load_error().is_some());

        let open = ActionRef::new("app", "open");
        registry
            .set_shortcuts(&open, vec![Shortcut::parse_ascii("cmd+j").unwrap()])
            .unwrap();
        let save = registry.save().unwrap();
        assert!(matches!(
            save.error(),
            Some(StoreError::BlockedByLoadFailure(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), corrupt);

        registry.clear_store().unwrap();
        assert!(!registry.is_write_blocked_by_load_error());
        assert!(!registry.is_customized(&open));
        assert!(registry.save().unwrap().is_ok());

        std::fs::write(&path, corrupt).unwrap();
        assert!(matches!(
            registry.reload_result(),
            ShortcutReloadResult::LoadFailed(_)
        ));
        assert!(registry.is_write_blocked_by_load_error());
        std::fs::write(&path, "[\"app\"]\nopen = [\"cmd+p\"]\n").unwrap();
        assert!(registry.reload_result().is_ok());
        assert!(!registry.is_write_blocked_by_load_error());
        assert_eq!(
            registry.shortcuts_for(&open),
            vec![Shortcut::parse_ascii("cmd+p").unwrap()]
        );
    }

    #[test]
    fn attach_store_migrates_writes_back_and_blocks_on_migration_error() {
        let mut initial = RawState::default();
        initial.set(
            "app",
            "legacy_open",
            vec![Shortcut::parse_ascii("cmd+j").unwrap()],
        );
        initial.set("app", "open", vec![Shortcut::parse_ascii("cmd+p").unwrap()]);
        let store = crate::persistence::MemoryStore::with_state(initial);
        let observer = store.clone();

        let mut registry = make_registry();
        let result = registry.attach_store(
            Box::new(store),
            vec![ShortcutMigration::RenameAction {
                context: "app".to_string(),
                from: "legacy_open".to_string(),
                to: "open".to_string(),
            }],
        );
        assert!(result.is_ok());
        assert_eq!(registry.last_migration_warnings().len(), 1);
        assert!(registry.last_migration_warnings()[0].contains("source wins"));
        assert_eq!(observer.save_count(), 1);
        assert_eq!(
            observer.snapshot().get("app", "open"),
            Some(&[Shortcut::parse_ascii("cmd+j").unwrap()][..])
        );
        assert_eq!(
            registry.shortcuts_for(&ActionRef::new("app", "open")),
            vec![Shortcut::parse_ascii("cmd+j").unwrap()]
        );

        let mut failing_registry = make_registry();
        let failing_store = crate::persistence::MemoryStore::with_state(observer.snapshot());
        let reload = failing_registry.attach_store(
            Box::new(failing_store),
            vec![ShortcutMigration::Custom(Box::new(|_| {
                Err("migration broke".to_string())
            }))],
        );
        assert!(matches!(reload, ShortcutReloadResult::MigrationFailed(_)));
        assert!(failing_registry.is_write_blocked_by_load_error());
        assert!(!failing_registry.is_customized(&ActionRef::new("app", "open")));
    }

    #[test]
    fn tracks_default_vs_live_conflicts_and_builds_headless_snapshots_and_commands() {
        struct FixedSystemShortcuts(std::collections::HashSet<crate::conflicts::SystemHotKey>);
        impl SystemShortcutsProvider for FixedSystemShortcuts {
            fn current_system_shortcuts(
                &self,
            ) -> std::collections::HashSet<crate::conflicts::SystemHotKey> {
                self.0.clone()
            }
        }

        define_actions! {
            enum GlobalAction {
                Quick {
                    id: "quick",
                    display_name: "Quick Action",
                    defaults: ["ctrl+opt+cmd+q"],
                },
                Hidden {
                    id: "hidden",
                    display_name: "Hidden Action",
                    defaults: ["ctrl+opt+cmd+h"],
                    include_in_palette: false,
                },
            }
        }

        let app = ContextSpec::local::<AppAction>("app").build();
        let canvas = ContextSpec::local::<CanvasAction>("canvas.shared").build();
        let global = ContextSpec::global::<GlobalAction>("global").build();
        let mut registry = ShortcutRegistry::new(vec![app, canvas, global], vec![])
            .unwrap()
            .with_system_shortcuts_provider(Box::new(FixedSystemShortcuts(
                std::collections::HashSet::new(),
            )));

        assert_eq!(registry.default_level_conflicts().len(), 1);
        assert_eq!(registry.conflicts().len(), 1);

        let open = ActionRef::new("app", "open");
        registry
            .set_shortcuts(&open, vec![Shortcut::parse_ascii("t").unwrap()])
            .unwrap();
        assert_eq!(registry.default_level_conflicts().len(), 1);
        assert!(registry.conflicts().iter().any(|c| {
            matches!(c, Conflict::Duplicate { .. })
                && c.involves("app", "open")
                && c.involves("app", "toggle")
        }));

        let kb = registry.key_bindings();
        let app_group = kb.groups.iter().find(|g| g.context_id == "app").unwrap();
        let open_entry = app_group
            .entries
            .iter()
            .find(|e| e.action_id == "open")
            .unwrap();
        assert!(open_entry.is_customized);
        assert!(!open_entry.conflicts.is_empty());

        let only_canvas = registry.bindings_for("canvas.shared");
        assert_eq!(only_canvas.groups.len(), 1);
        assert_eq!(only_canvas.groups[0].context_id, "canvas.shared");

        let w1 = WindowKey(1);
        let w2 = WindowKey(2);
        registry.activate_context(w1, "app").unwrap();

        let active_w1 = registry.active_bindings(w1);
        assert_eq!(
            active_w1
                .groups
                .iter()
                .map(|g| g.context_id.as_str())
                .collect::<Vec<_>>(),
            vec!["app", "global"]
        );
        let active_w2 = registry.active_bindings(w2);
        assert_eq!(
            active_w2
                .groups
                .iter()
                .map(|g| g.context_id.as_str())
                .collect::<Vec<_>>(),
            vec!["global"]
        );

        let cmds = registry.registry_commands(w1);
        let ids: Vec<CommandId> = cmds.commands.into_iter().map(|c| c.id).collect();
        assert!(ids.contains(&CommandId::Action(ActionRef::new("app", "open"))));
        assert!(ids.contains(&CommandId::Action(ActionRef::new("global", "quick"))));
        assert!(!ids.contains(&CommandId::Action(ActionRef::new("global", "hidden"))));
    }

    #[test]
    fn clear_store_recovers_after_post_load_corruption_and_size_growth() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bindings.toml");
        std::fs::write(&path, "[\"app\"]\nopen = [\"cmd+j\"]\n").unwrap();

        let mut registry = make_registry();
        assert!(
            registry
                .attach_store(Box::new(crate::persistence::FileStore::toml(&path)), vec![])
                .is_ok()
        );
        assert!(!registry.is_write_blocked_by_load_error());

        // Corrupt file after initial successful load.
        std::fs::write(&path, "corrupt = [[[").unwrap();
        assert!(matches!(
            registry.reload_result(),
            ShortcutReloadResult::LoadFailed(StoreError::InvalidFormat(_))
        ));
        assert!(registry.is_write_blocked_by_load_error());

        registry.clear_store().unwrap();
        assert!(!registry.is_write_blocked_by_load_error());
        assert!(registry.save().unwrap().is_ok());

        // Grow file past MAX_PERSISTENCE_FILE_BYTES after a successful load/save.
        let oversized = vec![b' '; (crate::persistence::MAX_PERSISTENCE_FILE_BYTES + 1) as usize];
        std::fs::write(&path, oversized).unwrap();
        assert!(matches!(
            registry.reload_result(),
            ShortcutReloadResult::LoadFailed(StoreError::FileTooLarge { .. })
        ));
        assert!(registry.is_write_blocked_by_load_error());

        registry.clear_store().unwrap();
        assert!(!registry.is_write_blocked_by_load_error());
        assert!(registry.save().unwrap().is_ok());
    }

    #[test]
    fn reload_result_rejects_wrong_shortcut_kind_and_latches() {
        let dir = tempfile::tempdir().unwrap();

        // Continuous shortcut persisted for a discrete action.
        let discrete_path = dir.path().join("wrong_discrete.toml");
        std::fs::write(
            &discrete_path,
            "[\"app\"]\nopen = [\"opt+scroll-up @0.5\"]\n",
        )
        .unwrap();
        let mut registry = make_registry();
        let res = registry.attach_store(
            Box::new(crate::persistence::FileStore::toml(&discrete_path)),
            vec![],
        );
        assert!(matches!(
            res,
            ShortcutReloadResult::LoadFailed(StoreError::InvalidFormat(_))
        ));
        assert!(registry.is_write_blocked_by_load_error());
        assert!(!registry.is_customized(&ActionRef::new("app", "open")));

        // Discrete shortcut persisted for a continuous action.
        let cont_path = dir.path().join("wrong_continuous.toml");
        std::fs::write(&cont_path, "[\"canvas.shared\"]\nrotate = [\"cmd+r\"]\n").unwrap();
        let mut registry = make_registry();
        let res = registry.attach_store(
            Box::new(crate::persistence::FileStore::toml(&cont_path)),
            vec![],
        );
        assert!(matches!(
            res,
            ShortcutReloadResult::LoadFailed(StoreError::InvalidFormat(_))
        ));
        assert!(registry.is_write_blocked_by_load_error());
        assert!(!registry.is_customized(&ActionRef::new("canvas.shared", "rotate")));
    }

    #[test]
    fn explicit_unbind_round_trips_through_json_and_toml() {
        let dir = tempfile::tempdir().unwrap();
        let open = ActionRef::new("app", "open");

        for (file, format) in [
            ("bindings.json", crate::persistence::FileFormat::Json),
            ("bindings.toml", crate::persistence::FileFormat::Toml),
        ] {
            let path = dir.path().join(file);
            let mut writer = make_registry();
            assert!(
                writer
                    .attach_store(
                        Box::new(crate::persistence::FileStore::new(&path, format)),
                        vec![]
                    )
                    .is_ok()
            );
            writer.set_shortcuts(&open, vec![]).unwrap();
            assert!(writer.save().unwrap().is_ok());

            let mut reader = make_registry();
            assert!(
                reader
                    .attach_store(
                        Box::new(crate::persistence::FileStore::new(&path, format)),
                        vec![]
                    )
                    .is_ok()
            );
            assert!(reader.is_customized(&open));
            assert!(reader.shortcuts_for(&open).is_empty());
        }
    }
}
