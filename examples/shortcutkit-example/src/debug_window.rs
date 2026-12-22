use std::collections::VecDeque;

use gpui::{
    Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_shortcutkit::context::ContextScope;
use gpui_shortcutkit::debug::{DebugOutcome, ShortcutDebugEvent};
use gpui_shortcutkit::shortcut::Platform;
use gpui_shortcutkit::{GpuiShortcutRegistry, RegistryEvent, ShortcutHost};

use crate::model::ExampleAppState;

const MAX_DEBUG_EVENTS: usize = 200;

#[derive(Debug, Clone)]
pub struct DebugLogEntry {
    pub seq: u64,
    pub event: ShortcutDebugEvent,
}

struct StackEntryRow {
    display_name: String,
    context_id: String,
    activation_id: u64,
}

struct WindowActivationStack {
    label: String,
    entries: Vec<StackEntryRow>,
}

pub struct DebugWindow {
    state: Entity<ExampleAppState>,
    events: VecDeque<DebugLogEntry>,
    next_seq: u64,
    _subscriptions: Vec<Subscription>,
}

impl DebugWindow {
    pub fn new(
        state: Entity<ExampleAppState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let registry = state.read(cx).registry.clone();

        let registry_sub = cx.subscribe(
            &registry,
            |this, _, event: &RegistryEvent, cx| match event {
                RegistryEvent::DebugEvent(debug_event) => {
                    this.push_event(debug_event.clone());
                    cx.notify();
                }
                RegistryEvent::ActivationChanged { .. } | RegistryEvent::BindingsChanged => {
                    cx.notify();
                }
                RegistryEvent::ActionFired(_) | RegistryEvent::SaveResult(_) => {}
            },
        );
        let state_sub = cx.observe(&state, |_, _, cx| cx.notify());
        let weak_self = cx.weak_entity();
        let window_close_sub = cx.on_window_closed(move |cx, _window_id| {
            let _ = weak_self.update(cx, |_, cx| cx.notify());
        });

        Self {
            state,
            events: VecDeque::new(),
            next_seq: 1,
            _subscriptions: vec![registry_sub, state_sub, window_close_sub],
        }
    }

    fn push_event(&mut self, event: ShortcutDebugEvent) {
        let seq = self.next_seq;
        self.next_seq += 1;
        if self.events.len() >= MAX_DEBUG_EVENTS {
            self.events.pop_back();
        }
        self.events.push_front(DebugLogEntry { seq, event });
    }

    pub fn set_recording(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        registry.update(cx, |reg, cx| {
            reg.set_debug_recording(enabled);
            cx.notify();
        });
        cx.notify();
    }

    pub fn clear_events(&mut self, cx: &mut Context<Self>) {
        self.events.clear();
        cx.notify();
    }

    #[cfg(test)]
    pub fn events(&self) -> &VecDeque<DebugLogEntry> {
        &self.events
    }
}

impl Render for DebugWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (registry, main_window_id) = {
            let s = self.state.read(cx);
            (
                s.registry.clone(),
                s.main_window.map(|handle| handle.window_id()),
            )
        };
        let (is_recording, window_stacks, global_contexts) = {
            let reg = registry.read(cx);
            let core = reg.core();
            let mut keys = core.window_keys();
            keys.sort_by_key(|key| {
                let is_main =
                    main_window_id.is_some_and(|id| GpuiShortcutRegistry::window_key(id) == *key);
                (!is_main, key.0)
            });

            let stacks: Vec<WindowActivationStack> = keys
                .into_iter()
                .filter_map(|key| {
                    let snapshot = core.activation_snapshot(key);
                    if snapshot.is_empty() {
                        return None;
                    }
                    let label = if main_window_id
                        .is_some_and(|id| GpuiShortcutRegistry::window_key(id) == key)
                    {
                        format!("Main Window (#{})", key.0)
                    } else {
                        format!("Window #{}", key.0)
                    };
                    let entries = snapshot
                        .innermost_first()
                        .into_iter()
                        .map(|entry| StackEntryRow {
                            display_name: entry.display_name,
                            context_id: entry.context_id,
                            activation_id: entry.activation_id.0,
                        })
                        .collect();
                    Some(WindowActivationStack { label, entries })
                })
                .collect();

            let globals: Vec<(String, String)> = core
                .contexts()
                .iter()
                .filter(|ctx| ctx.scope == ContextScope::Global)
                .map(|ctx| (ctx.display_name.clone(), ctx.id.clone()))
                .collect();

            (reg.is_debug_recording(), stacks, globals)
        };

        let border = cx.theme().border;
        let bg = cx.theme().background;
        let secondary = cx.theme().secondary;
        let muted = cx.theme().muted_foreground;
        let warning = cx.theme().warning;
        let platform = Platform::current();

        let weak_record = cx.weak_entity();
        let weak_clear = cx.weak_entity();

        let mut stack_section = v_flex().w_full().gap_2();
        if window_stacks.is_empty() {
            stack_section = stack_section.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("No active local contexts."),
            );
        } else {
            for stack in window_stacks {
                let mut rows = v_flex().w_full().gap_1();
                for (depth, entry) in stack.entries.into_iter().enumerate() {
                    rows = rows.child(
                        h_flex()
                            .w_full()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(secondary)
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(format!("#{depth}")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(entry.display_name),
                                    )
                                    .child(
                                        div().text_xs().text_color(muted).child(entry.context_id),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("id:{}", entry.activation_id)),
                            ),
                    );
                }
                stack_section = stack_section.child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted)
                                .child(stack.label),
                        )
                        .child(rows),
                );
            }
        }

        if !global_contexts.is_empty() {
            let mut global_chips = h_flex().flex_wrap().gap_1();
            for (display_name, id) in global_contexts {
                global_chips = global_chips.child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(secondary)
                        .text_xs()
                        .child(format!("{display_name} ({id})")),
                );
            }
            stack_section = stack_section.child(
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child("Global Contexts"),
                    )
                    .child(global_chips),
            );
        }

        let mut log_list = v_flex()
            .id("debug-event-log")
            .w_full()
            .flex_1()
            .min_h_0()
            .gap_1()
            .overflow_y_scroll();

        if self.events.is_empty() {
            log_list = log_list.child(div().text_xs().text_color(muted).child(if is_recording {
                "Recording — press shortcuts in any window to stream events."
            } else {
                "Enable Debug Recording above to capture routed shortcut events."
            }));
        } else {
            for entry in &self.events {
                let pressed = entry.event.pressed.display_string(platform);
                let (badge, detail, badge_color) = match &entry.event.outcome {
                    DebugOutcome::Dispatched {
                        action,
                        stack_depth,
                    } => (
                        "DISPATCHED",
                        format!(
                            "{}.{} (depth {})",
                            action.context_id, action.action_id, stack_depth
                        ),
                        rgb(0x22c55e).into(),
                    ),
                    DebugOutcome::Advanced(action) => (
                        "CHORD",
                        format!("{}.{}", action.context_id, action.action_id),
                        rgb(0x3b82f6).into(),
                    ),
                    DebugOutcome::SuppressedKeyRepeat(action) => (
                        "REPEAT",
                        format!("suppressed {}.{}", action.context_id, action.action_id),
                        warning,
                    ),
                    DebugOutcome::NoMatch => ("NO MATCH", String::new(), muted),
                };

                log_list = log_list.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(secondary)
                        .gap_3()
                        .items_center()
                        .child(
                            div()
                                .w(px(36.0))
                                .text_xs()
                                .text_color(muted)
                                .child(format!("#{}", entry.seq)),
                        )
                        .child(
                            div()
                                .w(px(96.0))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(pressed),
                        )
                        .child(
                            div()
                                .w(px(88.0))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(badge_color)
                                .child(badge),
                        )
                        .child(div().flex_1().text_xs().text_color(muted).child(detail)),
                );
            }
        }

        let content = v_flex()
            .size_full()
            .bg(bg)
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .pb_2()
                    .border_b_1()
                    .border_color(border)
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Shortcut Debug Console"),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().child("Record Events"))
                                    .child(
                                        Switch::new("debug-record-switch")
                                            .checked(is_recording)
                                            .on_change(move |checked, _, cx| {
                                                let _ = weak_record.update(cx, |this, cx| {
                                                    this.set_recording(*checked, cx);
                                                });
                                            }),
                                    ),
                            )
                            .child(
                                Button::new("debug-clear-log")
                                    .small()
                                    .ghost()
                                    .label("Clear Log")
                                    .on_click(move |_, _, cx| {
                                        let _ =
                                            weak_clear.update(cx, |this, cx| this.clear_events(cx));
                                    }),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Live Activation Stack (innermost first)"),
                    )
                    .child(stack_section),
            )
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Event Stream ({})", self.events.len())),
                    )
                    .child(log_list),
            );

        ShortcutHost::new(registry, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, TestAppContext, VisualTestContext, WindowHandle};
    use gpui_component::Root;

    use crate::actions::{AppAction, CTX_APP};
    use gpui_shortcutkit::action::ShortcutAction;

    fn open_debug_window(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        WindowHandle<Root>,
        Entity<ExampleAppState>,
        Entity<DebugWindow>,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("shortcuts.toml");
        let state =
            cx.update(|cx| ExampleAppState::bootstrap_with_path(store_path, false, false, cx));
        let state_for_win = state.clone();
        let mut debug_slot: Option<Entity<DebugWindow>> = None;
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|cx| DebugWindow::new(state_for_win, window, cx));
            debug_slot = Some(view.clone());
            window.activate_window();
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        (dir, handle, state, debug_slot.unwrap())
    }

    #[gpui::test]
    fn debug_window_toggles_recording_and_streams_events(cx: &mut TestAppContext) {
        let (_dir, handle, state, debug_view) = open_debug_window(cx);
        let window_id = handle.window_id();
        let registry = cx.read(|cx| state.read(cx).registry.clone());

        // Activate CTX_APP on the debug window so a shortcut can dispatch through ShortcutHost.
        let _guard = cx.update(|cx| {
            registry
                .update(cx, |reg, cx| reg.activate_context(window_id, CTX_APP, cx))
                .unwrap()
        });

        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        assert!(!registry.read_with(&vcx, |reg, _| reg.is_debug_recording()));
        assert!(debug_view.read_with(&vcx, |d, _| d.events().is_empty()));

        // Toggle debug recording on.
        vcx.update(|_, cx| {
            debug_view.update(cx, |d, cx| d.set_recording(true, cx));
        });
        assert!(registry.read_with(&vcx, |reg, _| reg.is_debug_recording()));

        // Fire Opt+Cmd+F (FireConfetti) and verify the debug stream records Dispatched.
        vcx.simulate_keystrokes("alt-cmd-f");
        vcx.run_until_parked();

        let events = debug_view.read_with(&vcx, |d, _| d.events().clone());
        assert_eq!(events.len(), 1);
        match &events[0].event.outcome {
            DebugOutcome::Dispatched { action, .. } => {
                assert_eq!(action.context_id, CTX_APP);
                assert_eq!(action.action_id, AppAction::FireConfetti.id());
            }
            other => panic!("expected Dispatched debug event, got {other:?}"),
        }

        // Clear log empties the stream.
        vcx.update(|_, cx| {
            debug_view.update(cx, |d, cx| d.clear_events(cx));
        });
        assert!(debug_view.read_with(&vcx, |d, _| d.events().is_empty()));
    }
}
