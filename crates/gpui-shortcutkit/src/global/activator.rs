use std::collections::{BTreeMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use gpui::{Context, Entity, Subscription, Task};
use shortcutkit_core::action::{ActionRef, BindingId};
use shortcutkit_core::conflicts::{Conflict, SystemHotKey, SystemShortcutsProvider};
use shortcutkit_core::shortcut::Shortcut;

use crate::global::bridge::shortcut_to_hotkey;
use crate::global::{
    GlobalActivatorError, GlobalBindingDiff, GlobalBindingStatus, GlobalFailureReason,
    GlobalHotKeyBackend, SystemGlobalHotKeyBackend,
};
use crate::ownership::OwnershipState;
use crate::registry::{GpuiShortcutRegistry, RegistryEvent};

#[derive(Clone)]
enum ActivatorSignal {
    HotKey(GlobalHotKeyEvent),
    SyncRecording,
}

type BackendFactory =
    Box<dyn FnMut() -> Result<Box<dyn GlobalHotKeyBackend>, GlobalActivatorError>>;

struct ChannelState<T> {
    queue: VecDeque<T>,
    closed: bool,
    waker: Option<Waker>,
}

#[derive(Clone)]
struct EventSender<T> {
    state: Arc<Mutex<ChannelState<T>>>,
}

struct EventReceiver<T> {
    state: Arc<Mutex<ChannelState<T>>>,
}

fn event_channel<T>() -> (EventSender<T>, EventReceiver<T>) {
    let state = Arc::new(Mutex::new(ChannelState {
        queue: VecDeque::new(),
        closed: false,
        waker: None,
    }));
    (
        EventSender {
            state: Arc::clone(&state),
        },
        EventReceiver { state },
    )
}

impl<T> EventSender<T> {
    fn send(&self, value: T) {
        let waker = {
            let mut state = self.state.lock().expect("global event channel lock");
            if state.closed {
                return;
            }
            state.queue.push_back(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn close(&self) {
        let waker = {
            let mut state = self.state.lock().expect("global event channel lock");
            state.closed = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> EventReceiver<T> {
    fn recv(&self) -> RecvFuture<'_, T> {
        RecvFuture { receiver: self }
    }
}

struct RecvFuture<'a, T> {
    receiver: &'a EventReceiver<T>,
}

impl<T> Future for RecvFuture<'_, T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let mut state = self
            .receiver
            .state
            .lock()
            .expect("global event channel lock");
        if let Some(value) = state.queue.pop_front() {
            return Poll::Ready(Some(value));
        }
        if state.closed {
            return Poll::Ready(None);
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

pub struct SystemGlobalActivator {
    backend_factory: Option<BackendFactory>,
    preconfigured_backend: Option<Box<dyn GlobalHotKeyBackend>>,
    backend: Option<Box<dyn GlobalHotKeyBackend>>,
    system_shortcuts_override: Option<Box<dyn SystemShortcutsProvider>>,
    registry: Option<Entity<GpuiShortcutRegistry>>,
    subscription: Option<Subscription>,
    observe_subscription: Option<Subscription>,
    recording_listener: Option<(OwnershipState, u64)>,
    pump_task: Option<Task<()>>,
    event_channel: Option<EventSender<ActivatorSignal>>,
    desired_hotkeys: BTreeMap<BindingId, HotKey>,
    base_status: BTreeMap<BindingId, GlobalBindingStatus>,
    registered_bindings: BTreeMap<BindingId, HotKey>,
    hotkey_id_to_binding: BTreeMap<u32, BindingId>,
    status: BTreeMap<BindingId, GlobalBindingStatus>,
    manual_paused: bool,
    recording_paused: bool,
    running: bool,
}

impl Default for SystemGlobalActivator {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemGlobalActivator {
    pub fn new() -> Self {
        Self::with_backend_factory(|| {
            SystemGlobalHotKeyBackend::new()
                .map(|backend| Box::new(backend) as Box<dyn GlobalHotKeyBackend>)
        })
    }

    pub fn with_backend(backend: impl GlobalHotKeyBackend + 'static) -> Self {
        Self {
            backend_factory: None,
            preconfigured_backend: Some(Box::new(backend)),
            backend: None,
            system_shortcuts_override: None,
            registry: None,
            subscription: None,
            observe_subscription: None,
            recording_listener: None,
            pump_task: None,
            event_channel: None,
            desired_hotkeys: BTreeMap::new(),
            base_status: BTreeMap::new(),
            registered_bindings: BTreeMap::new(),
            hotkey_id_to_binding: BTreeMap::new(),
            status: BTreeMap::new(),
            manual_paused: false,
            recording_paused: false,
            running: false,
        }
    }

    pub fn with_backend_factory(
        factory: impl FnMut() -> Result<Box<dyn GlobalHotKeyBackend>, GlobalActivatorError> + 'static,
    ) -> Self {
        Self {
            backend_factory: Some(Box::new(factory)),
            preconfigured_backend: None,
            backend: None,
            system_shortcuts_override: None,
            registry: None,
            subscription: None,
            observe_subscription: None,
            recording_listener: None,
            pump_task: None,
            event_channel: None,
            desired_hotkeys: BTreeMap::new(),
            base_status: BTreeMap::new(),
            registered_bindings: BTreeMap::new(),
            hotkey_id_to_binding: BTreeMap::new(),
            status: BTreeMap::new(),
            manual_paused: false,
            recording_paused: false,
            running: false,
        }
    }

    pub fn with_system_shortcuts_provider(
        mut self,
        provider: Box<dyn SystemShortcutsProvider>,
    ) -> Self {
        self.system_shortcuts_override = Some(provider);
        self
    }

    pub fn start(
        &mut self,
        registry: Entity<GpuiShortcutRegistry>,
        cx: &mut Context<Self>,
    ) -> Result<(), GlobalActivatorError> {
        if self.running {
            return Err(GlobalActivatorError::AlreadyStarted);
        }

        let mut backend = if let Some(backend) = self.preconfigured_backend.take() {
            backend
        } else if let Some(factory) = self.backend_factory.as_mut() {
            factory()?
        } else {
            return Err(GlobalActivatorError::BackendInitFailed(
                "no global hotkey backend available".to_string(),
            ));
        };

        let (sender, receiver) = event_channel::<ActivatorSignal>();
        let tx = sender.clone();
        backend.set_event_callback(Some(Box::new(move |event| {
            tx.send(ActivatorSignal::HotKey(event));
        })));

        let ownership = registry.read(cx).ownership_state();
        let tx_recording = sender.clone();
        let recording_listener_id = ownership.add_recording_listener(Arc::new(move || {
            tx_recording.send(ActivatorSignal::SyncRecording);
        }));

        self.backend = Some(backend);
        self.event_channel = Some(sender);
        self.registry = Some(registry.clone());
        self.recording_listener = Some((ownership, recording_listener_id));
        self.recording_paused = registry.read(cx).is_recording_paused();
        self.running = true;

        self.sync_bindings(&registry, cx);

        let subscription = cx.subscribe(&registry, |this, registry, event, cx| {
            if matches!(event, RegistryEvent::BindingsChanged) {
                this.sync_bindings(&registry, cx);
            }
        });
        let observe_subscription = cx.observe(&registry, |this, registry, cx| {
            this.sync_recording_pause(&registry, cx);
        });
        self.subscription = Some(subscription);
        self.observe_subscription = Some(observe_subscription);

        let pump_task = cx.spawn(async move |this, cx| {
            while let Some(signal) = receiver.recv().await {
                match signal {
                    ActivatorSignal::SyncRecording => {
                        let _ = this.update(cx, |activator, cx| {
                            if let Some(registry) = activator.registry.clone() {
                                activator.sync_recording_pause(&registry, cx);
                            }
                        });
                    }
                    ActivatorSignal::HotKey(event) => {
                        if event.state != HotKeyState::Pressed {
                            continue;
                        }
                        let target = this
                            .update(cx, |activator, cx| activator.resolve_dispatch(event.id, cx))
                            .ok()
                            .flatten();
                        if let Some((registry, action_ref)) = target {
                            cx.update(|cx| {
                                GpuiShortcutRegistry::dispatch_global_action(
                                    &registry,
                                    &action_ref,
                                    cx,
                                );
                            });
                        }
                    }
                }
            }
        });
        self.pump_task = Some(pump_task);
        cx.notify();
        Ok(())
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop_inner();
        cx.notify();
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.manual_paused == paused {
            return;
        }
        let was_paused = self.effectively_paused();
        self.manual_paused = paused;
        if !self.running {
            return;
        }
        self.apply_pause_transition(was_paused);
    }

    pub fn is_paused(&self) -> bool {
        self.effectively_paused()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn status(&self) -> &BTreeMap<BindingId, GlobalBindingStatus> {
        &self.status
    }

    fn effectively_paused(&self) -> bool {
        self.manual_paused || self.recording_paused
    }

    fn sync_recording_pause(
        &mut self,
        registry: &Entity<GpuiShortcutRegistry>,
        cx: &mut Context<Self>,
    ) {
        if !self.running {
            return;
        }
        let next_recording_paused = registry.read(cx).is_recording_paused();
        if self.recording_paused == next_recording_paused {
            return;
        }
        let was_paused = self.effectively_paused();
        self.recording_paused = next_recording_paused;
        if self.apply_pause_transition(was_paused) {
            cx.notify();
        }
    }

    fn apply_pause_transition(&mut self, was_paused: bool) -> bool {
        let now_paused = self.effectively_paused();
        if was_paused == now_paused {
            return false;
        }
        if now_paused {
            self.unregister_all_from_backend();
            self.status = self.paused_status();
        } else {
            self.apply_desired_bindings();
        }
        true
    }

    fn paused_status(&self) -> BTreeMap<BindingId, GlobalBindingStatus> {
        let mut status = self.base_status.clone();
        for binding_id in self.desired_hotkeys.keys() {
            status.insert(binding_id.clone(), GlobalBindingStatus::Paused);
        }
        status
    }

    fn resolve_dispatch(
        &self,
        hotkey_id: u32,
        cx: &Context<Self>,
    ) -> Option<(Entity<GpuiShortcutRegistry>, ActionRef)> {
        if !self.running || self.effectively_paused() {
            return None;
        }
        let registry = self.registry.as_ref()?.clone();
        if registry.read(cx).is_recording_paused() {
            return None;
        }
        let binding_id = self.hotkey_id_to_binding.get(&hotkey_id)?;
        Some((registry, binding_id.action_ref.clone()))
    }

    fn sync_bindings(&mut self, registry: &Entity<GpuiShortcutRegistry>, cx: &mut Context<Self>) {
        if !self.running || self.backend.is_none() {
            return;
        }

        let mut base_status = BTreeMap::new();
        let mut desired_hotkeys = BTreeMap::new();
        let mut claimed_ids = HashSet::new();

        {
            let reg = registry.read(cx);
            let override_system_shortcuts = self
                .system_shortcuts_override
                .as_ref()
                .map(|provider| provider.current_system_shortcuts());
            let conflict_system_shared: HashSet<(String, String, Shortcut)> =
                if override_system_shortcuts.is_none() {
                    reg.conflicts()
                        .iter()
                        .filter_map(|conflict| match conflict {
                            Conflict::SystemShared { action } => Some((
                                action.context_id.clone(),
                                action.action_id.clone(),
                                action.shortcut.clone(),
                            )),
                            _ => None,
                        })
                        .collect()
                } else {
                    HashSet::new()
                };

            for context in reg.core().global_contexts() {
                for action_def in &context.actions {
                    let action_ref = ActionRef::new(context.id.clone(), action_def.id);
                    let shortcuts = reg.core().shortcuts_for(&action_ref);
                    for (slot_index, shortcut) in shortcuts.into_iter().enumerate() {
                        let binding_id = BindingId::new(action_ref.clone(), slot_index);
                        let Some(hotkey) = shortcut_to_hotkey(&shortcut) else {
                            base_status.insert(binding_id, GlobalBindingStatus::UnsupportedTrigger);
                            continue;
                        };

                        let is_shadowed_by_system =
                            if let Some(system_shortcuts) = &override_system_shortcuts {
                                SystemHotKey::from_shortcut(&shortcut)
                                    .is_some_and(|hk| system_shortcuts.contains(&hk))
                            } else {
                                conflict_system_shared.contains(&(
                                    context.id.clone(),
                                    action_def.id.to_string(),
                                    shortcut.clone(),
                                ))
                            };

                        if is_shadowed_by_system {
                            base_status.insert(binding_id, GlobalBindingStatus::ShadowedBySystem);
                            continue;
                        }

                        if !claimed_ids.insert(hotkey.id()) {
                            base_status.insert(
                                binding_id,
                                GlobalBindingStatus::Failed(
                                    GlobalFailureReason::RegistrationRejected,
                                ),
                            );
                            continue;
                        }

                        desired_hotkeys.insert(binding_id, hotkey);
                    }
                }
            }
        }

        self.desired_hotkeys = desired_hotkeys;
        self.base_status = base_status;

        if self.effectively_paused() {
            self.status = self.paused_status();
        } else {
            self.apply_desired_bindings();
        }

        cx.notify();
    }

    fn unregister_all_from_backend(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            for hotkey in self.registered_bindings.values() {
                let _ = backend.unregister(*hotkey);
            }
        }
        self.registered_bindings.clear();
        self.hotkey_id_to_binding.clear();
    }

    fn apply_desired_bindings(&mut self) {
        if !self.running || self.effectively_paused() || self.backend.is_none() {
            return;
        }

        let diff = GlobalBindingDiff::compute(&self.registered_bindings, &self.desired_hotkeys);
        let previously_registered: HashSet<BindingId> = self
            .status
            .iter()
            .filter(|(_, status)| matches!(status, GlobalBindingStatus::Registered))
            .map(|(binding_id, _)| binding_id.clone())
            .collect();

        let mut next_status = self.base_status.clone();
        let backend = self
            .backend
            .as_mut()
            .expect("running activator must hold a backend");

        // Unregister removed/changed hotkeys before registering new ones so swaps succeed.
        for (binding_id, old_hotkey) in &diff.to_unregister {
            let _ = backend.unregister(*old_hotkey);
            self.registered_bindings.remove(binding_id);
            if self.hotkey_id_to_binding.get(&old_hotkey.id()) == Some(binding_id) {
                self.hotkey_id_to_binding.remove(&old_hotkey.id());
            }
        }

        for (binding_id, hotkey) in &diff.unchanged {
            self.hotkey_id_to_binding
                .insert(hotkey.id(), binding_id.clone());
            next_status.insert(binding_id.clone(), GlobalBindingStatus::Registered);
        }

        for (binding_id, new_hotkey) in diff.to_register {
            match backend.register(new_hotkey) {
                Ok(()) => {
                    self.registered_bindings
                        .insert(binding_id.clone(), new_hotkey);
                    self.hotkey_id_to_binding
                        .insert(new_hotkey.id(), binding_id.clone());
                    next_status.insert(binding_id, GlobalBindingStatus::Registered);
                }
                Err(_) => {
                    let reason = if previously_registered.contains(&binding_id) {
                        GlobalFailureReason::ReregistrationFailed
                    } else {
                        GlobalFailureReason::RegistrationRejected
                    };
                    next_status.insert(binding_id, GlobalBindingStatus::Failed(reason));
                }
            }
        }

        self.status = next_status;
    }

    fn stop_inner(&mut self) {
        if !self.running {
            return;
        }
        if let Some(sender) = self.event_channel.take() {
            sender.close();
        }
        self.pump_task = None;
        self.subscription = None;
        self.observe_subscription = None;
        if let Some((ownership, listener_id)) = self.recording_listener.take() {
            ownership.remove_recording_listener(listener_id);
        }
        if let Some(mut backend) = self.backend.take() {
            backend.set_event_callback(None);
            for hotkey in self.registered_bindings.values() {
                let _ = backend.unregister(*hotkey);
            }
            if self.backend_factory.is_none() {
                self.preconfigured_backend = Some(backend);
            }
        }
        self.desired_hotkeys.clear();
        self.base_status.clear();
        self.registered_bindings.clear();
        self.hotkey_id_to_binding.clear();
        self.status.clear();
        self.registry = None;
        self.recording_paused = false;
        self.running = false;
    }
}

impl Drop for SystemGlobalActivator {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{AppContext, TestAppContext};
    use shortcutkit_core::conflicts::SystemHotKey;
    use shortcutkit_core::context::ContextSpec;
    use shortcutkit_core::define_actions;
    use shortcutkit_core::registry::ShortcutRegistry;
    use shortcutkit_core::shortcut::{KeyCode, Modifiers, Platform};

    use crate::global::GlobalHotKeyEventCallback;

    define_actions! {
        enum GlobalAction {
            Alpha {
                id: "alpha",
                display_name: "Alpha",
                defaults: ["ctrl+opt+a"],
            },
            Beta {
                id: "beta",
                display_name: "Beta",
                defaults: ["ctrl+opt+b"],
            },
            Unsupported {
                id: "unsupported",
                display_name: "Unsupported",
                defaults: ["opt+cmd+k, cmd+r"],
            },
            SystemShadowed {
                id: "system_shadowed",
                display_name: "System Shadowed",
                defaults: ["ctrl+opt+s"],
            },
        }
    }

    struct FixedSystemShortcuts(HashSet<SystemHotKey>);

    impl SystemShortcutsProvider for FixedSystemShortcuts {
        fn current_system_shortcuts(&self) -> HashSet<SystemHotKey> {
            self.0.clone()
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum BackendOp {
        Register(HotKey),
        Unregister(HotKey),
    }

    #[derive(Default)]
    struct MockBackendState {
        active: HashSet<u32>,
        ops: Vec<BackendOp>,
        reject_ids: HashSet<u32>,
        callback: Option<GlobalHotKeyEventCallback>,
    }

    #[derive(Clone, Default)]
    struct MockBackendHandle {
        state: Arc<Mutex<MockBackendState>>,
    }

    impl MockBackendHandle {
        fn emit(&self, id: u32, state: HotKeyState) {
            let guard = self.state.lock().expect("mock backend lock");
            if let Some(cb) = &guard.callback {
                cb(GlobalHotKeyEvent { id, state });
            }
        }

        fn ops(&self) -> Vec<BackendOp> {
            self.state.lock().expect("mock backend lock").ops.clone()
        }

        fn clear_ops(&self) {
            self.state.lock().expect("mock backend lock").ops.clear();
        }

        fn active_ids(&self) -> HashSet<u32> {
            self.state.lock().expect("mock backend lock").active.clone()
        }

        fn reject(&self, hotkey: HotKey) {
            self.state
                .lock()
                .expect("mock backend lock")
                .reject_ids
                .insert(hotkey.id());
        }

        fn has_callback(&self) -> bool {
            self.state
                .lock()
                .expect("mock backend lock")
                .callback
                .is_some()
        }
    }

    struct MockBackend {
        handle: MockBackendHandle,
    }

    impl MockBackend {
        fn new() -> (Self, MockBackendHandle) {
            let handle = MockBackendHandle::default();
            (
                Self {
                    handle: handle.clone(),
                },
                handle,
            )
        }
    }

    impl GlobalHotKeyBackend for MockBackend {
        fn register(&mut self, hotkey: HotKey) -> Result<(), String> {
            let mut state = self.handle.state.lock().expect("mock backend lock");
            state.ops.push(BackendOp::Register(hotkey));
            if state.reject_ids.contains(&hotkey.id()) {
                return Err("rejected by mock backend".to_string());
            }
            if !state.active.insert(hotkey.id()) {
                return Err("hotkey already registered".to_string());
            }
            Ok(())
        }

        fn unregister(&mut self, hotkey: HotKey) -> Result<(), String> {
            let mut state = self.handle.state.lock().expect("mock backend lock");
            state.ops.push(BackendOp::Unregister(hotkey));
            if state.active.remove(&hotkey.id()) {
                Ok(())
            } else {
                Err("hotkey not registered".to_string())
            }
        }

        fn set_event_callback(&mut self, callback: Option<GlobalHotKeyEventCallback>) {
            self.handle
                .state
                .lock()
                .expect("mock backend lock")
                .callback = callback;
        }
    }

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    fn build_registry(cx: &mut TestAppContext) -> Entity<GpuiShortcutRegistry> {
        let mut system_keys = HashSet::new();
        system_keys.insert(SystemHotKey::new(
            KeyCode::Char('s'),
            Modifiers {
                control: true,
                alt: true,
                ..Modifiers::NONE
            },
        ));
        let core = ShortcutRegistry::new(
            vec![ContextSpec::global::<GlobalAction>("global").build()],
            Vec::new(),
        )
        .unwrap()
        .with_system_shortcuts_provider(Box::new(FixedSystemShortcuts(system_keys)));
        cx.new(|_| GpuiShortcutRegistry::new(core))
    }

    #[gpui::test]
    fn start_double_start_status_and_stop_lifecycle(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let (backend, handle) = MockBackend::new();
        let hk_beta = shortcut_to_hotkey(&sc("ctrl+opt+b")).unwrap();
        handle.reject(hk_beta);

        let activator = cx.new(|_| SystemGlobalActivator::with_backend(backend));
        let started = activator.update(cx, |act, cx| act.start(registry.clone(), cx));
        assert_eq!(started, Ok(()));
        assert!(activator.read_with(cx, |act, _| act.is_running()));
        assert!(handle.has_callback());

        let second = activator.update(cx, |act, cx| act.start(registry.clone(), cx));
        assert_eq!(second, Err(GlobalActivatorError::AlreadyStarted));

        let alpha_id = BindingId::new(ActionRef::new("global", "alpha"), 0);
        let beta_id = BindingId::new(ActionRef::new("global", "beta"), 0);
        let unsupported_id = BindingId::new(ActionRef::new("global", "unsupported"), 0);
        let shadowed_id = BindingId::new(ActionRef::new("global", "system_shadowed"), 0);

        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
            assert_eq!(
                act.status().get(&beta_id),
                Some(&GlobalBindingStatus::Failed(
                    GlobalFailureReason::RegistrationRejected
                ))
            );
            assert_eq!(
                act.status().get(&unsupported_id),
                Some(&GlobalBindingStatus::UnsupportedTrigger)
            );
            assert_eq!(
                act.status().get(&shadowed_id),
                Some(&GlobalBindingStatus::ShadowedBySystem)
            );
        });

        let hk_alpha = shortcut_to_hotkey(&sc("ctrl+opt+a")).unwrap();
        assert_eq!(handle.active_ids(), HashSet::from([hk_alpha.id()]));

        activator.update(cx, |act, cx| act.stop(cx));
        cx.run_until_parked();

        assert!(!activator.read_with(cx, |act, _| act.is_running()));
        assert!(!handle.has_callback());
        assert!(handle.active_ids().is_empty());
        assert!(activator.read_with(cx, |act, _| act.status().is_empty()));
    }

    #[gpui::test]
    fn backend_init_failure_returns_error_without_starting(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let activator = cx.new(|_| {
            SystemGlobalActivator::with_backend_factory(|| {
                Err(GlobalActivatorError::BackendInitFailed(
                    "wayland unsupported".to_string(),
                ))
            })
        });

        let result = activator.update(cx, |act, cx| act.start(registry, cx));
        assert_eq!(
            result,
            Err(GlobalActivatorError::BackendInitFailed(
                "wayland unsupported".to_string()
            ))
        );
        assert!(!activator.read_with(cx, |act, _| act.is_running()));
    }

    #[gpui::test]
    fn swap_rebinding_unregisters_before_registering(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let (backend, handle) = MockBackend::new();
        let activator = cx.new(|_| SystemGlobalActivator::with_backend(backend));
        activator
            .update(cx, |act, cx| act.start(registry.clone(), cx))
            .unwrap();

        let hk_a = shortcut_to_hotkey(&sc("ctrl+opt+a")).unwrap();
        let hk_b = shortcut_to_hotkey(&sc("ctrl+opt+b")).unwrap();
        let hk_c = shortcut_to_hotkey(&sc("ctrl+opt+c")).unwrap();

        // First move alpha to ctrl+opt+c so we can observe an atomic A<->B swap cleanly via
        // reload/sync, then test simultaneous swap by updating core and emitting BindingsChanged.
        handle.clear_ops();
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "alpha"),
                vec![sc("ctrl+opt+c")],
                cx,
            )
            .unwrap();
        });
        assert_eq!(
            handle.ops(),
            vec![BackendOp::Unregister(hk_a), BackendOp::Register(hk_c)]
        );

        // Now test reregistration failure status when a previously registered binding fails.
        let hk_d = shortcut_to_hotkey(&sc("ctrl+opt+d")).unwrap();
        handle.reject(hk_d);
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "alpha"),
                vec![sc("ctrl+opt+d")],
                cx,
            )
            .unwrap();
        });
        let alpha_id = BindingId::new(ActionRef::new("global", "alpha"), 0);
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Failed(
                    GlobalFailureReason::ReregistrationFailed
                ))
            );
        });

        // Reset all swaps alpha back to ctrl+opt+a while beta stays ctrl+opt+b.
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "alpha"),
                vec![sc("ctrl+opt+a")],
                cx,
            )
            .unwrap();
        });
        assert_eq!(handle.active_ids(), HashSet::from([hk_a.id(), hk_b.id()]));

        // Swap A <-> B in a single BindingsChanged notification via direct diff check on reset_all.
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "alpha"),
                vec![sc("ctrl+opt+b")],
                cx,
            )
            .unwrap();
        });
        // Alpha claimed ctrl+opt+b; beta collided on HotKey::id() and was deduplicated.
        let beta_id = BindingId::new(ActionRef::new("global", "beta"), 0);
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
            assert_eq!(
                act.status().get(&beta_id),
                Some(&GlobalBindingStatus::Failed(
                    GlobalFailureReason::RegistrationRejected
                ))
            );
        });

        // Moving beta to ctrl+opt+a completes the swap cleanly.
        handle.clear_ops();
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "beta"),
                vec![sc("ctrl+opt+a")],
                cx,
            )
            .unwrap();
        });
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
            assert_eq!(
                act.status().get(&beta_id),
                Some(&GlobalBindingStatus::Registered)
            );
        });

        // Now reset_all() swaps BOTH alpha (b -> a) and beta (a -> b) in ONE BindingsChanged event!
        handle.clear_ops();
        registry.update(cx, |reg, cx| {
            reg.reset_all(cx);
        });
        let ops = handle.ops();
        let first_register = ops
            .iter()
            .position(|op| matches!(op, BackendOp::Register(_)))
            .unwrap();
        let last_unregister = ops
            .iter()
            .rposition(|op| matches!(op, BackendOp::Unregister(_)))
            .unwrap();
        assert!(last_unregister < first_register);
        assert_eq!(handle.active_ids(), HashSet::from([hk_a.id(), hk_b.id()]));

        activator.update(cx, |act, cx| act.stop(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn pressed_dispatches_released_ignored_and_pause_or_recording_blocks(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let fired = Rc::new(RefCell::new(Vec::<String>::new()));
        let fired_clone = Rc::clone(&fired);
        registry.update(cx, |reg, _| {
            reg.register_handler(ActionRef::new("global", "alpha"), move |_, _, _| {
                fired_clone.borrow_mut().push("alpha".to_string());
            });
        });

        let (backend, handle) = MockBackend::new();
        let activator = cx.new(|_| SystemGlobalActivator::with_backend(backend));
        activator
            .update(cx, |act, cx| act.start(registry.clone(), cx))
            .unwrap();

        let hk_alpha = shortcut_to_hotkey(&sc("ctrl+opt+a")).unwrap();

        // Released is ignored, Pressed dispatches.
        handle.emit(hk_alpha.id(), HotKeyState::Released);
        handle.emit(hk_alpha.id(), HotKeyState::Pressed);
        cx.run_until_parked();
        assert_eq!(*fired.borrow(), vec!["alpha"]);

        // Explicit pause suppresses dispatch.
        activator.update(cx, |act, _| act.set_paused(true));
        assert!(activator.read_with(cx, |act, _| act.is_paused()));
        handle.emit(hk_alpha.id(), HotKeyState::Pressed);
        cx.run_until_parked();
        assert_eq!(*fired.borrow(), vec!["alpha"]);

        activator.update(cx, |act, _| act.set_paused(false));

        // Active ShortcutRecordingGuard unregisters hotkeys, marks status Paused, and suppresses dispatch.
        let guard = registry.update(cx, |reg, cx| reg.begin_recording(None, cx));
        assert!(activator.read_with(cx, |act, _| act.is_paused()));
        assert!(handle.active_ids().is_empty());
        let alpha_id = BindingId::new(ActionRef::new("global", "alpha"), 0);
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Paused)
            );
        });
        handle.emit(hk_alpha.id(), HotKeyState::Pressed);
        cx.run_until_parked();
        assert_eq!(*fired.borrow(), vec!["alpha"]);

        drop(guard);
        handle.emit(hk_alpha.id(), HotKeyState::Pressed);
        cx.run_until_parked();
        assert_eq!(*fired.borrow(), vec!["alpha", "alpha"]);
        assert!(!activator.read_with(cx, |act, _| act.is_paused()));
        assert!(handle.active_ids().contains(&hk_alpha.id()));
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
        });

        // Explicit release(cx) also immediately re-registers hotkeys and restores status.
        let guard2 = registry.update(cx, |reg, cx| reg.begin_recording(None, cx));
        assert!(handle.active_ids().is_empty());
        cx.update(|cx| guard2.release(cx));
        assert!(handle.active_ids().contains(&hk_alpha.id()));
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
        });

        activator.update(cx, |act, cx| act.stop(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn pause_unregisters_hotkeys_defers_sync_and_reregisters_on_unpause(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let (backend, handle) = MockBackend::new();
        let activator = cx.new(|_| SystemGlobalActivator::with_backend(backend));
        activator
            .update(cx, |act, cx| act.start(registry.clone(), cx))
            .unwrap();

        let hk_a = shortcut_to_hotkey(&sc("ctrl+opt+a")).unwrap();
        let hk_b = shortcut_to_hotkey(&sc("ctrl+opt+b")).unwrap();
        let hk_c = shortcut_to_hotkey(&sc("ctrl+opt+c")).unwrap();
        assert_eq!(handle.active_ids(), HashSet::from([hk_a.id(), hk_b.id()]));

        // Pausing unregisters all active hotkeys from the OS backend and updates status.
        let alpha_id = BindingId::new(ActionRef::new("global", "alpha"), 0);
        let beta_id = BindingId::new(ActionRef::new("global", "beta"), 0);
        let unsupported_id = BindingId::new(ActionRef::new("global", "unsupported"), 0);
        let shadowed_id = BindingId::new(ActionRef::new("global", "system_shadowed"), 0);
        handle.clear_ops();
        activator.update(cx, |act, _| act.set_paused(true));
        assert!(handle.active_ids().is_empty());
        assert_eq!(handle.ops().len(), 2);
        assert!(
            handle
                .ops()
                .iter()
                .all(|op| matches!(op, BackendOp::Unregister(_)))
        );
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Paused)
            );
            assert_eq!(
                act.status().get(&beta_id),
                Some(&GlobalBindingStatus::Paused)
            );
            assert_eq!(
                act.status().get(&unsupported_id),
                Some(&GlobalBindingStatus::UnsupportedTrigger)
            );
            assert_eq!(
                act.status().get(&shadowed_id),
                Some(&GlobalBindingStatus::ShadowedBySystem)
            );
        });

        // BindingsChanged while paused must not mutate the OS backend.
        handle.clear_ops();
        registry.update(cx, |reg, cx| {
            reg.set_shortcuts(
                &ActionRef::new("global", "alpha"),
                vec![sc("ctrl+opt+c")],
                cx,
            )
            .unwrap();
        });
        assert!(handle.ops().is_empty());
        assert!(handle.active_ids().is_empty());

        // Unpausing registers the latest desired hotkeys.
        activator.update(cx, |act, _| act.set_paused(false));
        assert_eq!(handle.active_ids(), HashSet::from([hk_c.id(), hk_b.id()]));
        activator.read_with(cx, |act, _| {
            assert_eq!(
                act.status().get(&alpha_id),
                Some(&GlobalBindingStatus::Registered)
            );
        });

        activator.update(cx, |act, cx| act.stop(cx));
        cx.run_until_parked();
    }

    #[gpui::test]
    fn start_while_paused_defers_registration_until_unpause(cx: &mut TestAppContext) {
        let registry = build_registry(cx);
        let (backend, handle) = MockBackend::new();
        let activator = cx.new(|_| {
            let mut act = SystemGlobalActivator::with_backend(backend);
            act.set_paused(true);
            act
        });

        activator
            .update(cx, |act, cx| act.start(registry.clone(), cx))
            .unwrap();
        assert!(handle.active_ids().is_empty());
        assert!(handle.ops().is_empty());

        let hk_a = shortcut_to_hotkey(&sc("ctrl+opt+a")).unwrap();
        let hk_b = shortcut_to_hotkey(&sc("ctrl+opt+b")).unwrap();
        activator.update(cx, |act, _| act.set_paused(false));
        assert_eq!(handle.active_ids(), HashSet::from([hk_a.id(), hk_b.id()]));

        activator.update(cx, |act, cx| act.stop(cx));
        cx.run_until_parked();
    }
}
