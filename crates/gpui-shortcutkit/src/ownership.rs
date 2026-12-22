use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use gpui::{App, WeakEntity, WindowId};

use crate::registry::GpuiShortcutRegistry;

type RecordingListener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct OwnershipTable {
    next_token: u64,
    window_tokens: HashMap<WindowId, HashSet<u64>>,
    recording_tokens: HashMap<Option<WindowId>, HashSet<u64>>,
    recording_listeners: Vec<(u64, RecordingListener)>,
}

impl OwnershipTable {
    fn next_id(&mut self) -> u64 {
        let id = self
            .next_token
            .checked_add(1)
            .expect("ownership token overflow");
        self.next_token = id;
        id
    }
}

#[derive(Clone, Default)]
pub(crate) struct OwnershipState {
    inner: Arc<Mutex<OwnershipTable>>,
}

impl OwnershipState {
    pub(crate) fn acquire_window_ownership(
        &self,
        window_id: WindowId,
        registry: WeakEntity<GpuiShortcutRegistry>,
    ) -> WindowKeyboardOwnership {
        let mut table = self.inner.lock().expect("ownership state lock");
        let token = table.next_id();
        table
            .window_tokens
            .entry(window_id)
            .or_default()
            .insert(token);
        drop(table);
        WindowKeyboardOwnership {
            state: self.clone(),
            registry,
            window_id,
            token,
            active: true,
        }
    }

    pub(crate) fn acquire_recording(
        &self,
        window_id: Option<WindowId>,
        registry: WeakEntity<GpuiShortcutRegistry>,
    ) -> ShortcutRecordingGuard {
        let (token, listeners) = {
            let mut table = self.inner.lock().expect("ownership state lock");
            let was_empty = table.recording_tokens.is_empty();
            let token = table.next_id();
            table
                .recording_tokens
                .entry(window_id)
                .or_default()
                .insert(token);
            let listeners = was_empty.then(|| snapshot_recording_listeners(&table));
            (token, listeners)
        };
        notify_recording_listeners(listeners);
        ShortcutRecordingGuard {
            state: self.clone(),
            registry,
            window_id,
            token,
            active: true,
        }
    }

    #[cfg(feature = "global")]
    pub(crate) fn add_recording_listener(&self, listener: RecordingListener) -> u64 {
        let mut table = self.inner.lock().expect("ownership state lock");
        let id = table.next_id();
        table.recording_listeners.push((id, listener));
        id
    }

    #[cfg(feature = "global")]
    pub(crate) fn remove_recording_listener(&self, id: u64) {
        let mut table = self.inner.lock().expect("ownership state lock");
        table
            .recording_listeners
            .retain(|(listener_id, _)| *listener_id != id);
    }

    pub(crate) fn release_window_token(&self, window_id: WindowId, token: u64) -> bool {
        let mut table = self.inner.lock().expect("ownership state lock");
        let Some(tokens) = table.window_tokens.get_mut(&window_id) else {
            return false;
        };
        let removed = tokens.remove(&token);
        if tokens.is_empty() {
            table.window_tokens.remove(&window_id);
        }
        removed
    }

    pub(crate) fn release_recording_token(&self, window_id: Option<WindowId>, token: u64) -> bool {
        let (removed, listeners) = {
            let mut table = self.inner.lock().expect("ownership state lock");
            let Some(tokens) = table.recording_tokens.get_mut(&window_id) else {
                return false;
            };
            let removed = tokens.remove(&token);
            if tokens.is_empty() {
                table.recording_tokens.remove(&window_id);
            }
            let listeners = (removed && table.recording_tokens.is_empty())
                .then(|| snapshot_recording_listeners(&table));
            (removed, listeners)
        };
        notify_recording_listeners(listeners);
        removed
    }

    pub(crate) fn remove_window(&self, window_id: WindowId) {
        let listeners = {
            let mut table = self.inner.lock().expect("ownership state lock");
            let was_empty = table.recording_tokens.is_empty();
            table.window_tokens.remove(&window_id);
            table.recording_tokens.remove(&Some(window_id));
            (!was_empty && table.recording_tokens.is_empty())
                .then(|| snapshot_recording_listeners(&table))
        };
        notify_recording_listeners(listeners);
    }

    pub(crate) fn is_window_owned(&self, window_id: WindowId) -> bool {
        self.inner
            .lock()
            .expect("ownership state lock")
            .window_tokens
            .contains_key(&window_id)
    }

    pub(crate) fn is_window_recording(&self, window_id: WindowId) -> bool {
        self.inner
            .lock()
            .expect("ownership state lock")
            .recording_tokens
            .contains_key(&Some(window_id))
    }

    pub(crate) fn is_globally_recording(&self) -> bool {
        self.inner
            .lock()
            .expect("ownership state lock")
            .recording_tokens
            .contains_key(&None)
    }

    pub(crate) fn has_any_recording(&self) -> bool {
        !self
            .inner
            .lock()
            .expect("ownership state lock")
            .recording_tokens
            .is_empty()
    }

    pub(crate) fn is_window_suppressed(&self, window_id: WindowId) -> bool {
        let table = self.inner.lock().expect("ownership state lock");
        table.window_tokens.contains_key(&window_id)
            || table.recording_tokens.contains_key(&Some(window_id))
            || table.recording_tokens.contains_key(&None)
    }

    pub(crate) fn has_window_token(&self, window_id: WindowId, token: u64) -> bool {
        self.inner
            .lock()
            .expect("ownership state lock")
            .window_tokens
            .get(&window_id)
            .is_some_and(|tokens| tokens.contains(&token))
    }

    pub(crate) fn has_recording_token(&self, window_id: Option<WindowId>, token: u64) -> bool {
        self.inner
            .lock()
            .expect("ownership state lock")
            .recording_tokens
            .get(&window_id)
            .is_some_and(|tokens| tokens.contains(&token))
    }
}

fn snapshot_recording_listeners(table: &OwnershipTable) -> Vec<RecordingListener> {
    table
        .recording_listeners
        .iter()
        .map(|(_, listener)| Arc::clone(listener))
        .collect()
}

fn notify_recording_listeners(listeners: Option<Vec<RecordingListener>>) {
    if let Some(listeners) = listeners {
        for listener in listeners {
            listener();
        }
    }
}

pub struct WindowKeyboardOwnership {
    state: OwnershipState,
    registry: WeakEntity<GpuiShortcutRegistry>,
    window_id: WindowId,
    token: u64,
    active: bool,
}

impl WindowKeyboardOwnership {
    pub fn window_id(&self) -> WindowId {
        self.window_id
    }

    pub fn is_active(&self) -> bool {
        self.active && self.state.has_window_token(self.window_id, self.token)
    }

    pub fn release(mut self, cx: &mut App) {
        if self.release_sync() {
            let window_id = self.window_id;
            let _ = self.registry.update(cx, |reg, cx| {
                reg.interrupt(window_id);
                cx.notify();
            });
        }
    }

    fn release_sync(&mut self) -> bool {
        if !self.active {
            return false;
        }
        self.active = false;
        self.state.release_window_token(self.window_id, self.token)
    }
}

impl Drop for WindowKeyboardOwnership {
    fn drop(&mut self) {
        self.release_sync();
    }
}

pub struct ShortcutRecordingGuard {
    state: OwnershipState,
    registry: WeakEntity<GpuiShortcutRegistry>,
    window_id: Option<WindowId>,
    token: u64,
    active: bool,
}

impl ShortcutRecordingGuard {
    pub fn window_id(&self) -> Option<WindowId> {
        self.window_id
    }

    pub fn is_active(&self) -> bool {
        self.active && self.state.has_recording_token(self.window_id, self.token)
    }

    pub fn release(mut self, cx: &mut App) {
        if self.release_sync() {
            let window_id = self.window_id;
            let _ = self.registry.update(cx, |reg, cx| {
                match window_id {
                    Some(id) => reg.interrupt(id),
                    None => reg.interrupt_all(),
                }
                cx.notify();
            });
        }
    }

    fn release_sync(&mut self) -> bool {
        if !self.active {
            return false;
        }
        self.active = false;
        self.state
            .release_recording_token(self.window_id, self.token)
    }
}

impl Drop for ShortcutRecordingGuard {
    fn drop(&mut self) {
        self.release_sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ownership_table_refcounts_tokens_and_isolates_windows() {
        let state = OwnershipState::default();
        let w1 = WindowId::from(1);
        let w2 = WindowId::from(2);

        let mut table = state.inner.lock().unwrap();
        let t1 = table.next_id();
        let t2 = table.next_id();
        table.window_tokens.entry(w1).or_default().insert(t1);
        table.window_tokens.entry(w1).or_default().insert(t2);
        drop(table);

        assert!(state.is_window_owned(w1));
        assert!(state.is_window_suppressed(w1));
        assert!(!state.is_window_owned(w2));
        assert!(!state.is_window_suppressed(w2));

        assert!(state.release_window_token(w1, t1));
        assert!(state.is_window_owned(w1));
        assert!(state.release_window_token(w1, t2));
        assert!(!state.is_window_owned(w1));
    }

    #[test]
    fn recording_supports_window_and_global_pause_scopes() {
        let state = OwnershipState::default();
        let w1 = WindowId::from(1);
        let w2 = WindowId::from(2);

        let mut table = state.inner.lock().unwrap();
        let wt = table.next_id();
        let gt = table.next_id();
        table
            .recording_tokens
            .entry(Some(w1))
            .or_default()
            .insert(wt);
        drop(table);

        assert!(state.is_window_recording(w1));
        assert!(state.is_window_suppressed(w1));
        assert!(!state.is_window_suppressed(w2));
        assert!(state.has_any_recording());

        state
            .inner
            .lock()
            .unwrap()
            .recording_tokens
            .entry(None)
            .or_default()
            .insert(gt);
        assert!(state.is_globally_recording());
        assert!(state.is_window_suppressed(w2));

        state.remove_window(w1);
        assert!(!state.is_window_recording(w1));
        assert!(state.is_globally_recording());

        assert!(state.release_recording_token(None, gt));
        assert!(!state.has_any_recording());
        assert!(!state.is_window_suppressed(w2));
    }
}
