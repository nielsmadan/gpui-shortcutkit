pub mod activator;
pub mod bridge;

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
use shortcutkit_core::action::BindingId;

pub use activator::SystemGlobalActivator;
pub use bridge::{key_code_to_global, modifiers_to_global, shortcut_to_hotkey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlobalFailureReason {
    RegistrationRejected,
    ReregistrationFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlobalBindingStatus {
    Registered,
    Paused,
    UnsupportedTrigger,
    ShadowedBySystem,
    Failed(GlobalFailureReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobalActivatorError {
    AlreadyStarted,
    BackendInitFailed(String),
}

impl fmt::Display for GlobalActivatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyStarted => write!(f, "global hotkey activator is already started"),
            Self::BackendInitFailed(reason) => {
                write!(f, "failed to initialize global hotkey backend: {reason}")
            }
        }
    }
}

impl std::error::Error for GlobalActivatorError {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffResult {
    pub to_unregister: Vec<(BindingId, HotKey)>,
    pub to_register: Vec<(BindingId, HotKey)>,
    pub unchanged: Vec<(BindingId, HotKey)>,
}

pub struct GlobalBindingDiff;

impl GlobalBindingDiff {
    pub fn compute(
        old: &BTreeMap<BindingId, HotKey>,
        new: &BTreeMap<BindingId, HotKey>,
    ) -> DiffResult {
        let mut to_unregister = Vec::new();
        let mut to_register = Vec::new();
        let mut unchanged = Vec::new();

        for (binding_id, old_hotkey) in old {
            if new.get(binding_id) == Some(old_hotkey) {
                unchanged.push((binding_id.clone(), *old_hotkey));
            } else {
                to_unregister.push((binding_id.clone(), *old_hotkey));
            }
        }

        for (binding_id, new_hotkey) in new {
            if old.get(binding_id) != Some(new_hotkey) {
                to_register.push((binding_id.clone(), *new_hotkey));
            }
        }

        DiffResult {
            to_unregister,
            to_register,
            unchanged,
        }
    }
}

pub type GlobalHotKeyEventCallback = Box<dyn Fn(GlobalHotKeyEvent) + Send + Sync>;

pub trait GlobalHotKeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), String>;
    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String>;
    fn set_event_callback(&mut self, callback: Option<GlobalHotKeyEventCallback>);
}

struct GlobalEventDispatcher {
    next_id: u64,
    listeners: BTreeMap<u64, GlobalHotKeyEventCallback>,
}

static GLOBAL_EVENT_DISPATCHER: OnceLock<Mutex<GlobalEventDispatcher>> = OnceLock::new();

fn global_event_dispatcher() -> &'static Mutex<GlobalEventDispatcher> {
    GLOBAL_EVENT_DISPATCHER.get_or_init(|| {
        // `global-hotkey` installs its handler via a process-wide OnceCell, so we bridge it once
        // into a multiplex table that individual backend instances can register/unregister with.
        GlobalHotKeyEvent::set_event_handler(Some(|event| {
            if let Some(dispatcher) = GLOBAL_EVENT_DISPATCHER.get()
                && let Ok(guard) = dispatcher.lock()
            {
                for listener in guard.listeners.values() {
                    listener(event);
                }
            }
        }));
        Mutex::new(GlobalEventDispatcher {
            next_id: 1,
            listeners: BTreeMap::new(),
        })
    })
}

pub struct SystemGlobalHotKeyBackend {
    manager: GlobalHotKeyManager,
    listener_id: Option<u64>,
    // OS hotkey managers require main-thread affinity on macOS/Windows event loops.
    _not_send: PhantomData<Rc<()>>,
}

impl SystemGlobalHotKeyBackend {
    pub fn new() -> Result<Self, GlobalActivatorError> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|err| GlobalActivatorError::BackendInitFailed(err.to_string()))?;
        Ok(Self {
            manager,
            listener_id: None,
            _not_send: PhantomData,
        })
    }

    fn clear_listener(&mut self) {
        if let Some(id) = self.listener_id.take()
            && let Ok(mut guard) = global_event_dispatcher().lock()
        {
            guard.listeners.remove(&id);
        }
    }
}

impl GlobalHotKeyBackend for SystemGlobalHotKeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), String> {
        self.manager.register(hotkey).map_err(|err| err.to_string())
    }

    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String> {
        self.manager
            .unregister(hotkey)
            .map_err(|err| err.to_string())
    }

    fn set_event_callback(&mut self, callback: Option<GlobalHotKeyEventCallback>) {
        self.clear_listener();
        if let Some(callback) = callback
            && let Ok(mut guard) = global_event_dispatcher().lock()
        {
            let id = guard.next_id;
            guard.next_id = guard
                .next_id
                .checked_add(1)
                .expect("global hotkey listener id overflow");
            guard.listeners.insert(id, callback);
            self.listener_id = Some(id);
        }
    }
}

impl Drop for SystemGlobalHotKeyBackend {
    fn drop(&mut self) {
        self.clear_listener();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{Code, Modifiers};
    use shortcutkit_core::action::ActionRef;

    fn bid(ctx: &str, act: &str, slot: usize) -> BindingId {
        BindingId::new(ActionRef::new(ctx, act), slot)
    }

    #[test]
    fn diff_handles_add_remove_unchanged_and_swap() {
        let hk_a = HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyA);
        let hk_b = HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyB);
        let hk_c = HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyC);
        let hk_d = HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyD);

        let a = bid("global", "a", 0);
        let b = bid("global", "b", 0);
        let keep = bid("global", "keep", 0);
        let remove = bid("global", "remove", 0);
        let add = bid("global", "add", 0);

        let old = BTreeMap::from([
            (a.clone(), hk_a),
            (b.clone(), hk_b),
            (keep.clone(), hk_c),
            (remove.clone(), hk_d),
        ]);
        let new = BTreeMap::from([
            (a.clone(), hk_b),
            (b.clone(), hk_a),
            (keep.clone(), hk_c),
            (add.clone(), hk_d),
        ]);

        let diff = GlobalBindingDiff::compute(&old, &new);

        assert_eq!(
            diff.to_unregister,
            vec![(a.clone(), hk_a), (b.clone(), hk_b), (remove, hk_d)]
        );
        assert_eq!(diff.to_register, vec![(a, hk_b), (add, hk_d), (b, hk_a)]);
        assert_eq!(diff.unchanged, vec![(keep, hk_c)]);
    }
}
