use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, EventEmitter, Global, Subscription, Task, WeakEntity, Window, WindowId,
};
use shortcutkit_core::action::{
    ActionFiredEvent, ActionFiredSource, ActionRef, ShortcutAction, ShortcutDispatch,
};
use shortcutkit_core::conflicts::Conflict;
use shortcutkit_core::context::ActivationId;
use shortcutkit_core::debug::{ActivationSnapshot, ShortcutDebugEvent};
use shortcutkit_core::headless::{CommandList, KeyBindings};
use shortcutkit_core::matcher::InputEvent;
use shortcutkit_core::persistence::{
    HintPolicy, ShortcutReloadResult, ShortcutSaveResult, StoreError,
};
use shortcutkit_core::registry::{RegistryError, ShortcutRegistry, WindowKey};
use shortcutkit_core::router::RouteOutcome;
use shortcutkit_core::shortcut::{Platform, Shortcut, Step};

use crate::focus_gate::{
    FocusGateConfig, is_standard_text_editing_shortcut, is_text_input_focused,
};
use crate::host::install_keystroke_interceptor;
use crate::keystroke::{
    key_down_to_input_event, keystroke_to_input_event, mouse_down_to_input_event,
    scroll_to_input_event,
};
use crate::ownership::{OwnershipState, ShortcutRecordingGuard, WindowKeyboardOwnership};

pub const SAVE_DEBOUNCE_DURATION: Duration = Duration::from_millis(250);

pub type ActionHandler = Rc<dyn Fn(ShortcutDispatch, Option<&mut Window>, &mut App)>;

#[derive(Debug)]
pub enum RegistryEvent {
    BindingsChanged,
    ActivationChanged { window_id: WindowId },
    ActionFired(ActionFiredEvent),
    DebugEvent(ShortcutDebugEvent),
    SaveResult(ShortcutSaveResult),
}

struct DispatchEntry {
    dispatch: ShortcutDispatch,
    handler: Option<ActionHandler>,
    fired_event: ActionFiredEvent,
}

struct DispatchPlan {
    entries: Vec<DispatchEntry>,
    debug_events: Vec<ShortcutDebugEvent>,
    consume_event: bool,
    newly_queued_continuous: bool,
}

impl DispatchPlan {
    fn ignored() -> Self {
        Self {
            entries: Vec::new(),
            debug_events: Vec::new(),
            consume_event: false,
            newly_queued_continuous: false,
        }
    }

    fn consumed_only(debug_event: Option<ShortcutDebugEvent>) -> Self {
        Self {
            entries: Vec::new(),
            debug_events: debug_event.into_iter().collect(),
            consume_event: true,
            newly_queued_continuous: false,
        }
    }

    fn is_empty_effects(&self) -> bool {
        self.entries.is_empty() && self.debug_events.is_empty()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct DeferredKeystrokeFallback {
    pub generation: u64,
    pub keystroke: gpui::Keystroke,
    pub text_input_focused: bool,
    pub prefer_character_input: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum PendingKeystrokeState {
    Deferred {
        prefer_character_input: bool,
        fallback: Option<DeferredKeystrokeFallback>,
    },
    Handled {
        consumed: bool,
    },
}

pub struct ActiveContextGuard {
    activation_id: ActivationId,
    window_id: WindowId,
    live: Arc<AtomicBool>,
    registry: WeakEntity<GpuiShortcutRegistry>,
}

impl ActiveContextGuard {
    pub fn activation_id(&self) -> ActivationId {
        self.activation_id
    }

    pub fn window_id(&self) -> WindowId {
        self.window_id
    }

    pub fn is_active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }

    pub fn deactivate(self, cx: &mut App) {
        if self.live.swap(false, Ordering::AcqRel) {
            let activation_id = self.activation_id;
            let window_id = self.window_id;
            let _ = self.registry.update(cx, |reg, cx| {
                reg.finish_deactivate(activation_id, window_id, cx);
            });
        }
    }
}

impl Drop for ActiveContextGuard {
    fn drop(&mut self) {
        // Flip synchronously so core's liveness filter stops routing before the next event.
        self.live.store(false, Ordering::Release);
    }
}

pub struct GpuiShortcutRegistry {
    core: ShortcutRegistry,
    handlers: HashMap<ActionRef, ActionHandler>,
    ownership: OwnershipState,
    activation_liveness: Arc<Mutex<HashMap<ActivationId, Arc<AtomicBool>>>>,
    activation_windows: HashMap<ActivationId, WindowId>,
    host_windows: HashSet<WindowId>,
    continuous_flush_scheduled: HashSet<WindowId>,
    pending_keystroke_state: HashMap<WindowId, PendingKeystrokeState>,
    next_keystroke_generation: u64,
    focus_gate_config: FocusGateConfig,
    save_dirty: bool,
    save_generation: u64,
    pending_save_task: Option<Task<()>>,
}

impl EventEmitter<RegistryEvent> for GpuiShortcutRegistry {}

impl GpuiShortcutRegistry {
    pub fn new(mut core: ShortcutRegistry) -> Self {
        let activation_liveness: Arc<Mutex<HashMap<ActivationId, Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let liveness_for_filter = Arc::clone(&activation_liveness);
        core.set_liveness_filter(Some(Arc::new(move |id| {
            liveness_for_filter
                .lock()
                .expect("activation liveness lock")
                .get(&id)
                .is_some_and(|flag| flag.load(Ordering::Acquire))
        })));

        Self {
            core,
            handlers: HashMap::new(),
            ownership: OwnershipState::default(),
            activation_liveness,
            activation_windows: HashMap::new(),
            host_windows: HashSet::new(),
            continuous_flush_scheduled: HashSet::new(),
            pending_keystroke_state: HashMap::new(),
            next_keystroke_generation: 0,
            focus_gate_config: FocusGateConfig::default(),
            save_dirty: false,
            save_generation: 0,
            pending_save_task: None,
        }
    }

    pub fn window_key(window_id: WindowId) -> WindowKey {
        WindowKey(window_id.as_u64())
    }

    pub fn core(&self) -> &ShortcutRegistry {
        &self.core
    }

    pub fn focus_gate_config(&self) -> &FocusGateConfig {
        &self.focus_gate_config
    }

    pub fn set_focus_gate_config(&mut self, config: FocusGateConfig) {
        self.focus_gate_config = config;
    }

    pub fn register_handler(
        &mut self,
        action: ActionRef,
        handler: impl Fn(ShortcutDispatch, Option<&mut Window>, &mut App) + 'static,
    ) {
        self.handlers.insert(action, Rc::new(handler));
    }

    pub fn register_action_handler<A: ShortcutAction>(
        &mut self,
        context_id: &str,
        action: A,
        handler: impl Fn(ShortcutDispatch, Option<&mut Window>, &mut App) + 'static,
    ) {
        self.register_handler(ActionRef::new(context_id, action.id()), handler);
    }

    pub fn register_window_handler(
        &mut self,
        action: ActionRef,
        handler: impl Fn(ShortcutDispatch, &mut Window, &mut App) + 'static,
    ) {
        self.register_handler(action, move |dispatch, window, cx| {
            if let Some(window) = window {
                handler(dispatch, window, cx);
            }
        });
    }

    pub fn unregister_handler(&mut self, action: &ActionRef) -> bool {
        self.handlers.remove(action).is_some()
    }

    pub fn register_host_window(&mut self, window_id: WindowId) {
        self.host_windows.insert(window_id);
    }

    pub fn unregister_host_window(&mut self, window_id: WindowId) {
        self.host_windows.remove(&window_id);
    }

    pub fn is_host_window(&self, window_id: WindowId) -> bool {
        self.host_windows.contains(&window_id)
    }

    pub(crate) fn set_pending_keystroke_state(
        &mut self,
        window_id: WindowId,
        state: PendingKeystrokeState,
    ) {
        self.pending_keystroke_state.insert(window_id, state);
    }

    pub(crate) fn take_pending_keystroke_state(
        &mut self,
        window_id: WindowId,
    ) -> Option<PendingKeystrokeState> {
        self.pending_keystroke_state.remove(&window_id)
    }

    pub(crate) fn has_pending_keystroke_state(&self, window_id: WindowId) -> bool {
        self.pending_keystroke_state.contains_key(&window_id)
    }

    pub(crate) fn next_keystroke_generation(&mut self) -> u64 {
        self.next_keystroke_generation = self.next_keystroke_generation.wrapping_add(1);
        self.next_keystroke_generation
    }

    pub(crate) fn take_deferred_fallback(
        &mut self,
        window_id: WindowId,
        generation: u64,
    ) -> Option<DeferredKeystrokeFallback> {
        let matches = matches!(
            self.pending_keystroke_state.get(&window_id),
            Some(PendingKeystrokeState::Deferred {
                fallback: Some(fb),
                ..
            }) if fb.generation == generation
        );
        if !matches {
            return None;
        }
        match self.pending_keystroke_state.remove(&window_id) {
            Some(PendingKeystrokeState::Deferred { fallback, .. }) => fallback,
            _ => None,
        }
    }

    #[cfg(feature = "global")]
    pub(crate) fn ownership_state(&self) -> OwnershipState {
        self.ownership.clone()
    }

    pub fn activate_context(
        &mut self,
        window_id: WindowId,
        context_id: &str,
        cx: &mut Context<Self>,
    ) -> Result<ActiveContextGuard, RegistryError> {
        self.prune_dead_activations();
        let activation_id = self
            .core
            .activate_context(Self::window_key(window_id), context_id)?;
        let live = Arc::new(AtomicBool::new(true));
        self.activation_liveness
            .lock()
            .expect("activation liveness lock")
            .insert(activation_id, Arc::clone(&live));
        self.activation_windows.insert(activation_id, window_id);
        cx.emit(RegistryEvent::ActivationChanged { window_id });
        cx.notify();
        Ok(ActiveContextGuard {
            activation_id,
            window_id,
            live,
            registry: cx.weak_entity(),
        })
    }

    pub fn deactivate_context(
        &mut self,
        activation_id: ActivationId,
        cx: &mut Context<Self>,
    ) -> bool {
        let window_id = self.activation_windows.remove(&activation_id);
        if let Some(flag) = self
            .activation_liveness
            .lock()
            .expect("activation liveness lock")
            .remove(&activation_id)
        {
            flag.store(false, Ordering::Release);
        }
        let removed = self.core.deactivate_context(activation_id);
        if let Some(window_id) = window_id
            && removed
        {
            cx.emit(RegistryEvent::ActivationChanged { window_id });
            cx.notify();
        }
        removed
    }

    fn finish_deactivate(
        &mut self,
        activation_id: ActivationId,
        window_id: WindowId,
        cx: &mut Context<Self>,
    ) {
        self.activation_windows.remove(&activation_id);
        self.activation_liveness
            .lock()
            .expect("activation liveness lock")
            .remove(&activation_id);
        self.core.deactivate_context(activation_id);
        cx.emit(RegistryEvent::ActivationChanged { window_id });
        cx.notify();
    }

    pub fn acquire_keyboard_ownership(
        &mut self,
        window_id: WindowId,
        cx: &mut Context<Self>,
    ) -> WindowKeyboardOwnership {
        self.interrupt(window_id);
        let guard = self
            .ownership
            .acquire_window_ownership(window_id, cx.weak_entity());
        cx.notify();
        guard
    }

    pub fn begin_recording(
        &mut self,
        window_id: Option<WindowId>,
        cx: &mut Context<Self>,
    ) -> ShortcutRecordingGuard {
        match window_id {
            Some(id) => self.interrupt(id),
            None => self.interrupt_all(),
        }
        let guard = self
            .ownership
            .acquire_recording(window_id, cx.weak_entity());
        cx.notify();
        guard
    }

    pub fn is_window_owned(&self, window_id: WindowId) -> bool {
        self.ownership.is_window_owned(window_id)
    }

    pub fn is_window_recording(&self, window_id: WindowId) -> bool {
        self.ownership.is_window_recording(window_id)
    }

    pub fn is_globally_recording(&self) -> bool {
        self.ownership.is_globally_recording()
    }

    pub fn is_recording_paused(&self) -> bool {
        self.ownership.has_any_recording()
    }

    pub fn is_window_suppressed(&self, window_id: WindowId) -> bool {
        self.ownership.is_window_suppressed(window_id)
    }

    pub fn remove_window(&mut self, window_id: WindowId) {
        self.ownership.remove_window(window_id);
        self.host_windows.remove(&window_id);
        self.continuous_flush_scheduled.remove(&window_id);
        self.pending_keystroke_state.remove(&window_id);
        let window_key = Self::window_key(window_id);
        self.core.remove_window(window_key);

        let dead_ids: Vec<ActivationId> = self
            .activation_windows
            .iter()
            .filter_map(|(&id, &win)| (win == window_id).then_some(id))
            .collect();
        let mut liveness = self
            .activation_liveness
            .lock()
            .expect("activation liveness lock");
        for id in dead_ids {
            self.activation_windows.remove(&id);
            if let Some(flag) = liveness.remove(&id) {
                flag.store(false, Ordering::Release);
            }
        }
    }

    pub fn interrupt(&mut self, window_id: WindowId) {
        self.core.interrupt(Self::window_key(window_id));
    }

    pub fn interrupt_all(&mut self) {
        self.core.interrupt_all();
    }

    pub fn set_shortcuts(
        &mut self,
        action: &ActionRef,
        shortcuts: Vec<Shortcut>,
        cx: &mut Context<Self>,
    ) -> Result<(), RegistryError> {
        self.core.set_shortcuts(action, shortcuts)?;
        self.schedule_save(cx);
        cx.emit(RegistryEvent::BindingsChanged);
        cx.notify();
        Ok(())
    }

    pub fn remove_shortcut(
        &mut self,
        action: &ActionRef,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Result<bool, RegistryError> {
        let changed = self.core.remove_shortcut(action, index)?;
        if changed {
            self.schedule_save(cx);
            cx.emit(RegistryEvent::BindingsChanged);
            cx.notify();
        }
        Ok(changed)
    }

    pub fn reset(&mut self, action: &ActionRef, cx: &mut Context<Self>) -> bool {
        let changed = self.core.reset(action);
        if changed {
            self.schedule_save(cx);
            cx.emit(RegistryEvent::BindingsChanged);
            cx.notify();
        }
        changed
    }

    pub fn reset_context(&mut self, context_id: &str, cx: &mut Context<Self>) -> bool {
        let changed = self.core.reset_context(context_id);
        if changed {
            self.schedule_save(cx);
            cx.emit(RegistryEvent::BindingsChanged);
            cx.notify();
        }
        changed
    }

    pub fn reset_all(&mut self, cx: &mut Context<Self>) -> Vec<ActionRef> {
        let changed = self.core.reset_all();
        if !changed.is_empty() {
            self.schedule_save(cx);
            cx.emit(RegistryEvent::BindingsChanged);
            cx.notify();
        }
        changed
    }

    pub fn set_hints_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.core.hints_enabled() == enabled && self.core.hints_enabled_override().is_some() {
            return;
        }
        let previous_override = self.core.hints_enabled_override();
        self.core.set_hints_enabled(enabled);
        if self.core.hints_enabled_override() != previous_override {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    pub fn set_hint_frequency(&mut self, frequency: HintPolicy, cx: &mut Context<Self>) {
        let previous_override = self.core.hint_frequency_override();
        self.core.set_hint_frequency(frequency);
        if self.core.hint_frequency_override() != previous_override {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    pub fn set_chord_timeout(&mut self, timeout: Duration) {
        self.core.set_chord_timeout(timeout);
    }

    pub fn set_debug_recording(&mut self, enabled: bool) {
        self.core.set_debug_recording(enabled);
    }

    pub fn is_debug_recording(&self) -> bool {
        self.core.is_debug_recording()
    }

    pub fn reanalyze_conflicts(&mut self, cx: &mut Context<Self>) {
        self.core.reanalyze_conflicts();
        cx.emit(RegistryEvent::BindingsChanged);
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) -> ShortcutReloadResult {
        if self.save_dirty
            && let Some(ShortcutSaveResult::Failed { error, .. }) = self.flush_pending_save_now(cx)
        {
            return ShortcutReloadResult::PendingSaveFailed(error);
        }
        let result = self.core.reload_result();
        if result.did_reload() {
            cx.emit(RegistryEvent::BindingsChanged);
            cx.notify();
        }
        result
    }

    pub fn clear_store(&mut self, cx: &mut Context<Self>) -> Result<(), StoreError> {
        self.core.clear_store()?;
        self.pending_save_task = None;
        self.save_dirty = false;
        cx.emit(RegistryEvent::BindingsChanged);
        cx.notify();
        Ok(())
    }

    pub fn flush_pending_save_now(&mut self, cx: &mut Context<Self>) -> Option<ShortcutSaveResult> {
        self.pending_save_task = None;
        if !self.save_dirty {
            return None;
        }
        let Some(result) = self.core.save() else {
            self.save_dirty = false;
            return None;
        };
        if matches!(result, ShortcutSaveResult::Saved(_)) {
            self.save_dirty = false;
        }
        let emit_event = match &result {
            ShortcutSaveResult::Saved(state) => ShortcutSaveResult::Saved(state.clone()),
            ShortcutSaveResult::Failed { state, error } => ShortcutSaveResult::Failed {
                state: state.clone(),
                error: clone_store_error(error),
            },
        };
        cx.emit(RegistryEvent::SaveResult(emit_event));
        Some(result)
    }

    pub fn activation_snapshot(&self, window_id: WindowId) -> ActivationSnapshot {
        self.core.activation_snapshot(Self::window_key(window_id))
    }

    pub fn key_bindings(&self) -> &KeyBindings {
        self.core.key_bindings()
    }

    pub fn active_bindings(&self, window_id: WindowId) -> KeyBindings {
        self.core.active_bindings(Self::window_key(window_id))
    }

    pub fn bindings_for(&self, context_id: &str) -> KeyBindings {
        self.core.bindings_for(context_id)
    }

    pub fn registry_commands(&self, window_id: WindowId) -> CommandList<()> {
        self.core.registry_commands(Self::window_key(window_id))
    }

    pub fn conflicts(&self) -> &[Conflict] {
        self.core.conflicts()
    }

    pub fn default_level_conflicts(&self) -> &[Conflict] {
        self.core.default_level_conflicts()
    }

    pub fn shortcuts_for(&self, action: &ActionRef) -> Vec<Shortcut> {
        self.core.shortcuts_for(action)
    }

    pub fn display_strings_for(&self, action: &ActionRef, platform: Platform) -> Vec<String> {
        self.core.display_strings_for(action, platform)
    }

    pub fn is_customized(&self, action: &ActionRef) -> bool {
        self.core.is_customized(action)
    }

    pub fn hints_enabled(&self) -> bool {
        self.core.hints_enabled()
    }

    pub fn hint_frequency(&self) -> HintPolicy {
        self.core.hint_frequency()
    }

    pub fn dispatch_action(
        entity: &Entity<Self>,
        action: &ActionRef,
        window: Option<&mut Window>,
        cx: &mut App,
    ) {
        let plan = entity.update(cx, |reg, _cx| {
            reg.plan_single_dispatch(
                action,
                ShortcutDispatch::Discrete,
                ActionFiredSource::Programmatic,
            )
        });
        Self::execute_dispatch_plan(entity, plan, window, cx);
    }

    pub fn notify_action(entity: &Entity<Self>, action: &ActionRef, cx: &mut App) {
        let event = ActionFiredEvent::new(
            action.context_id.clone(),
            action.action_id.clone(),
            ActionFiredSource::Programmatic,
        );
        entity.update(cx, |reg, cx| {
            reg.core.record_action_fired(event.clone());
            cx.emit(RegistryEvent::ActionFired(event));
        });
    }

    pub fn dispatch_global_action(entity: &Entity<Self>, action: &ActionRef, cx: &mut App) {
        let plan = entity.update(cx, |reg, _cx| {
            reg.plan_single_dispatch(
                action,
                ShortcutDispatch::Discrete,
                ActionFiredSource::Shortcut,
            )
        });
        Self::execute_dispatch_plan(entity, plan, None, cx);
    }

    pub fn flush_pending_save(entity: &Entity<Self>, cx: &mut App) {
        entity.update(cx, |reg, cx| {
            let _ = reg.flush_pending_save_now(cx);
        });
    }

    pub(crate) fn would_handle_keystroke(
        &self,
        window_id: WindowId,
        step: &Step,
        text_input_focused: bool,
        prefer_character_input: bool,
        now: Instant,
    ) -> bool {
        if self.ownership.is_window_suppressed(window_id) {
            return false;
        }
        let window_key = Self::window_key(window_id);
        if self
            .core
            .would_match_in_progress_step(window_key, step, now)
        {
            return true;
        }
        if text_input_focused
            && is_standard_text_editing_shortcut(step)
            && !self.has_local_input_binding_for_step(window_key, step)
        {
            return false;
        }
        self.core.would_match_step(
            window_key,
            step,
            text_input_focused,
            prefer_character_input,
            now,
        )
    }

    pub(crate) fn has_active_chord(&self, window_id: WindowId, now: Instant) -> bool {
        self.core.has_active_chord(Self::window_key(window_id), now)
    }

    pub(crate) fn route_key_down_event_with_preference(
        entity: &Entity<Self>,
        window_id: WindowId,
        event: &gpui::KeyDownEvent,
        prefer_character_input_override: Option<bool>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let text_input_focused = {
            let reg = entity.read(cx);
            is_text_input_focused(window, reg.focus_gate_config())
        };
        let input_event = match prefer_character_input_override {
            Some(prefer_character_input) => keystroke_to_input_event(
                &event.keystroke,
                event.is_held,
                text_input_focused,
                prefer_character_input,
            ),
            None => key_down_to_input_event(event, text_input_focused),
        };
        let Some(input_event) = input_event else {
            return false;
        };
        let (consumed, _) =
            Self::route_input_event(entity, window_id, input_event, Some(window), cx);
        consumed
    }

    pub(crate) fn route_key_input(
        entity: &Entity<Self>,
        window_id: WindowId,
        input_event: InputEvent,
        window: Option<&mut Window>,
        cx: &mut App,
    ) -> bool {
        let (consumed, _) = Self::route_input_event(entity, window_id, input_event, window, cx);
        consumed
    }

    pub(crate) fn route_mouse_down_event(
        entity: &Entity<Self>,
        window_id: WindowId,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let input_event = mouse_down_to_input_event(event);
        let (consumed, _) =
            Self::route_input_event(entity, window_id, input_event, Some(window), cx);
        consumed
    }

    pub(crate) fn route_scroll_event(
        entity: &Entity<Self>,
        window_id: WindowId,
        event: &gpui::ScrollEvent,
        line_height_px: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(input_event) = scroll_to_input_event(event, line_height_px) else {
            return false;
        };
        let (consumed, schedule_flush) =
            Self::route_input_event(entity, window_id, input_event, Some(window), cx);
        if schedule_flush {
            let weak = entity.downgrade();
            window.on_next_frame(move |window, cx| {
                if let Some(entity) = weak.upgrade() {
                    Self::flush_continuous_for_window(&entity, window_id, window, cx);
                }
            });
        }
        consumed
    }

    fn route_input_event(
        entity: &Entity<Self>,
        window_id: WindowId,
        input_event: InputEvent,
        window: Option<&mut Window>,
        cx: &mut App,
    ) -> (bool, bool) {
        let now = Instant::now();
        let plan = entity.update(cx, |reg, _cx| {
            reg.prune_dead_activations();
            if reg.ownership.is_window_suppressed(window_id) {
                return DispatchPlan::ignored();
            }

            let window_key = Self::window_key(window_id);
            if let InputEvent::KeyDown {
                key,
                modifiers,
                is_repeat,
                text_input_focused: true,
                ..
            } = &input_event
            {
                let step = Step {
                    kind: shortcutkit_core::shortcut::StepKind::Key(key.clone()),
                    modifiers: *modifiers,
                };
                if !reg
                    .core
                    .would_match_in_progress_step(window_key, &step, now)
                    && is_standard_text_editing_shortcut(&step)
                    && !reg.has_local_input_binding_for_step(window_key, &step)
                {
                    if !*is_repeat {
                        reg.core.interrupt(window_key);
                    }
                    return DispatchPlan::ignored();
                }
            }

            let result = reg.core.route_event(window_key, &input_event, now);
            let mut plan = match result.outcome {
                RouteOutcome::Ignored => DispatchPlan::ignored(),
                RouteOutcome::Advanced { consume_event, .. } => DispatchPlan {
                    entries: Vec::new(),
                    debug_events: Vec::new(),
                    consume_event,
                    newly_queued_continuous: false,
                },
                RouteOutcome::SuppressedKeyRepeat { .. } => DispatchPlan::consumed_only(None),
                RouteOutcome::Fired {
                    action, dispatch, ..
                } => {
                    let mut p =
                        reg.plan_single_dispatch(&action, dispatch, ActionFiredSource::Shortcut);
                    p.consume_event = true;
                    p
                }
                RouteOutcome::ContinuousQueued { .. } => DispatchPlan {
                    entries: Vec::new(),
                    debug_events: Vec::new(),
                    consume_event: true,
                    newly_queued_continuous: reg.continuous_flush_scheduled.insert(window_id),
                },
                RouteOutcome::ContinuousThrottled { .. } => DispatchPlan::consumed_only(None),
            };
            if let Some(debug_event) = result.debug_event {
                plan.debug_events.push(debug_event);
            }
            plan
        });

        let newly_queued_continuous = plan.newly_queued_continuous;
        let consumed = Self::execute_dispatch_plan(entity, plan, window, cx);
        (consumed, newly_queued_continuous)
    }

    pub(crate) fn flush_continuous_for_window(
        entity: &Entity<Self>,
        window_id: WindowId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let plan = entity.update(cx, |reg, _cx| {
            reg.continuous_flush_scheduled.remove(&window_id);
            let flushed = reg.core.flush_continuous(Self::window_key(window_id));
            if flushed.is_empty() {
                return DispatchPlan::ignored();
            }
            let mut entries = Vec::with_capacity(flushed.len());
            for (action, _, magnitude) in flushed {
                let handler = reg.handlers.get(&action).cloned();
                let fired_event = ActionFiredEvent::new(
                    action.context_id.clone(),
                    action.action_id.clone(),
                    ActionFiredSource::Shortcut,
                );
                reg.core.record_action_fired(fired_event.clone());
                entries.push(DispatchEntry {
                    dispatch: ShortcutDispatch::Continuous { magnitude },
                    handler,
                    fired_event,
                });
            }
            DispatchPlan {
                entries,
                debug_events: Vec::new(),
                consume_event: true,
                newly_queued_continuous: false,
            }
        });
        Self::execute_dispatch_plan(entity, plan, Some(window), cx);
    }

    fn plan_single_dispatch(
        &mut self,
        action: &ActionRef,
        dispatch: ShortcutDispatch,
        source: ActionFiredSource,
    ) -> DispatchPlan {
        let handler = self.handlers.get(action).cloned();
        let fired_event =
            ActionFiredEvent::new(action.context_id.clone(), action.action_id.clone(), source);
        self.core.record_action_fired(fired_event.clone());
        DispatchPlan {
            entries: vec![DispatchEntry {
                dispatch,
                handler,
                fired_event,
            }],
            debug_events: Vec::new(),
            consume_event: false,
            newly_queued_continuous: false,
        }
    }

    fn execute_dispatch_plan(
        entity: &Entity<Self>,
        plan: DispatchPlan,
        mut window: Option<&mut Window>,
        cx: &mut App,
    ) -> bool {
        let consumed = plan.consume_event;
        if plan.is_empty_effects() {
            return consumed;
        }

        let mut fired_events = Vec::with_capacity(plan.entries.len());
        for entry in plan.entries {
            if let Some(handler) = entry.handler {
                handler(entry.dispatch, window.as_deref_mut(), cx);
            }
            fired_events.push(entry.fired_event);
        }

        let debug_events = plan.debug_events;
        entity.update(cx, |_reg, cx| {
            for debug_event in debug_events {
                cx.emit(RegistryEvent::DebugEvent(debug_event));
            }
            for fired_event in fired_events {
                cx.emit(RegistryEvent::ActionFired(fired_event));
            }
        });
        consumed
    }

    fn has_local_input_binding_for_step(&self, window_key: WindowKey, step: &Step) -> bool {
        self.core
            .has_active_binding_in_contexts(window_key, step, |context_id| {
                self.focus_gate_config.matches_context_id(context_id)
            })
    }

    fn prune_dead_activations(&mut self) {
        let mut liveness = self
            .activation_liveness
            .lock()
            .expect("activation liveness lock");
        let dead_ids: Vec<ActivationId> = liveness
            .iter()
            .filter_map(|(&id, flag)| (!flag.load(Ordering::Acquire)).then_some(id))
            .collect();
        for id in dead_ids {
            liveness.remove(&id);
            self.activation_windows.remove(&id);
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_dirty = true;
        self.save_generation = self.save_generation.wrapping_add(1);
        let generation = self.save_generation;
        self.pending_save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DEBOUNCE_DURATION).await;
            let _ = this.update(cx, |reg, cx| {
                if reg.save_generation == generation && reg.save_dirty {
                    let _ = reg.flush_pending_save_now(cx);
                }
            });
        }));
    }
}

fn clone_store_error(error: &StoreError) -> StoreError {
    match error {
        StoreError::BlockedByLoadFailure(msg) => StoreError::BlockedByLoadFailure(msg.clone()),
        StoreError::StaleRevision { path } => StoreError::StaleRevision { path: path.clone() },
        StoreError::InvalidFormat(msg) => StoreError::InvalidFormat(msg.clone()),
        StoreError::FileTooLarge {
            path,
            actual_bytes,
            max_bytes,
        } => StoreError::FileTooLarge {
            path: path.clone(),
            actual_bytes: *actual_bytes,
            max_bytes: *max_bytes,
        },
        StoreError::UnsupportedEdit(msg) => StoreError::UnsupportedEdit(msg.clone()),
        StoreError::Io(io_err) => {
            StoreError::Io(std::io::Error::new(io_err.kind(), io_err.to_string()))
        }
    }
}

#[derive(Clone)]
pub struct GlobalShortcutRegistry(pub Entity<GpuiShortcutRegistry>);

impl Global for GlobalShortcutRegistry {}

pub fn init_registry(registry: Entity<GpuiShortcutRegistry>, cx: &mut App) {
    let weak_closed = registry.downgrade();
    let weak_quit = registry.downgrade();
    let interceptor: Subscription = install_keystroke_interceptor(&registry, cx);
    interceptor.detach();

    cx.on_window_closed(move |cx, window_id| {
        if let Some(reg) = weak_closed.upgrade() {
            reg.update(cx, |r, _| r.remove_window(window_id));
        }
    })
    .detach();

    cx.on_app_quit(move |cx| {
        if let Some(reg) = weak_quit.upgrade() {
            GpuiShortcutRegistry::flush_pending_save(&reg, cx);
        }
        std::future::ready(())
    })
    .detach();

    cx.set_global(GlobalShortcutRegistry(registry));
}
