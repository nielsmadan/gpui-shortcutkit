use std::time::Instant;

use gpui::{
    AnyElement, App, Entity, InputPreference, InteractiveElement, IntoElement, KeyContext,
    MouseButton, ParentElement, RenderOnce, Styled, Subscription, Window, div,
};

use crate::focus_gate::is_text_input_context;
use crate::keystroke::{
    DEFAULT_SCROLL_LINE_HEIGHT_PX, keystroke_to_input_event, keystroke_to_step,
};
use crate::registry::{DeferredKeystrokeFallback, GpuiShortcutRegistry, PendingKeystrokeState};

pub(crate) const SHORTCUT_HOST_KEY_CONTEXT: &str = "__gpui_shortcutkit_host";

#[derive(IntoElement)]
pub struct ShortcutHost {
    registry: Entity<GpuiShortcutRegistry>,
    child: AnyElement,
}

impl ShortcutHost {
    pub fn new(registry: Entity<GpuiShortcutRegistry>, child: impl IntoElement) -> Self {
        Self {
            registry,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for ShortcutHost {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let window_id = window.window_handle().window_id();
        if !self.registry.read(cx).is_host_window(window_id) {
            self.registry
                .update(cx, |reg, _| reg.register_host_window(window_id));
        }

        let reg_for_key = self.registry.clone();
        let reg_for_mouse = self.registry;

        div()
            .size_full()
            .key_context(SHORTCUT_HOST_KEY_CONTEXT)
            .capture_key_down(move |event, window, cx| {
                let window_id = window.window_handle().window_id();
                let pending =
                    reg_for_key.update(cx, |reg, _| reg.take_pending_keystroke_state(window_id));
                let had_pending = pending.is_some();
                let (prefer_character_input_override, had_competing_fallback) = match pending {
                    Some(PendingKeystrokeState::Handled { consumed }) => {
                        if !consumed {
                            cx.propagate();
                        }
                        return;
                    }
                    Some(PendingKeystrokeState::Deferred {
                        prefer_character_input,
                        fallback,
                    }) => (Some(prefer_character_input), fallback.is_some()),
                    None => (None, false),
                };
                if reg_for_key.read(cx).is_window_suppressed(window_id) {
                    return;
                }
                let consumed = GpuiShortcutRegistry::route_key_down_event_with_preference(
                    &reg_for_key,
                    window_id,
                    event,
                    prefer_character_input_override,
                    window,
                    cx,
                );
                if had_pending {
                    reg_for_key.update(cx, |reg, _| {
                        reg.set_pending_keystroke_state(
                            window_id,
                            PendingKeystrokeState::Handled { consumed },
                        );
                    });
                }
                if consumed {
                    window.prevent_default();
                    cx.stop_propagation();
                } else if had_competing_fallback {
                    // intercept_keystrokes stopped propagation to bypass GPUI Keymap; restore it
                    // so non-consuming chord steps reach child listeners.
                    cx.propagate();
                }
            })
            .capture_any_mouse_down(move |event, window, cx| {
                let window_id = window.window_handle().window_id();
                if matches!(event.button, MouseButton::Left | MouseButton::Right)
                    && !event.modifiers.modified()
                {
                    return;
                }
                if reg_for_mouse.read(cx).is_window_suppressed(window_id) {
                    return;
                }
                if GpuiShortcutRegistry::route_mouse_down_event(
                    &reg_for_mouse,
                    window_id,
                    event,
                    window,
                    cx,
                ) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .child(self.child)
    }
}

#[derive(IntoElement)]
pub struct ScrollZone {
    registry: Entity<GpuiShortcutRegistry>,
    line_height_px: f32,
    child: AnyElement,
}

impl ScrollZone {
    pub fn new(registry: Entity<GpuiShortcutRegistry>, child: impl IntoElement) -> Self {
        Self {
            registry,
            line_height_px: DEFAULT_SCROLL_LINE_HEIGHT_PX,
            child: child.into_any_element(),
        }
    }

    pub fn line_height_px(mut self, line_height_px: f32) -> Self {
        self.line_height_px = line_height_px;
        self
    }
}

impl RenderOnce for ScrollZone {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let registry = self.registry;
        let line_height_px = self.line_height_px;
        div()
            .size_full()
            .on_scroll(move |event, window, cx| {
                let window_id = window.window_handle().window_id();
                if registry.read(cx).is_window_suppressed(window_id) {
                    return;
                }
                if GpuiShortcutRegistry::route_scroll_event(
                    &registry,
                    window_id,
                    event,
                    line_height_px,
                    window,
                    cx,
                ) {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .child(self.child)
    }
}

fn is_in_shortcut_host(context_stack: &[KeyContext]) -> bool {
    context_stack
        .iter()
        .any(|ctx| ctx.contains(SHORTCUT_HOST_KEY_CONTEXT))
}

fn gpui_keymap_may_handle(window: &Window, keystroke: &gpui::Keystroke) -> bool {
    let single = std::slice::from_ref(keystroke);
    if window
        .possible_bindings_for_input(&[])
        .iter()
        .any(|binding| binding.match_keystrokes(single).is_some())
    {
        return true;
    }
    window.pending_input_keystrokes().is_some_and(|pending| {
        let mut seq = pending.to_vec();
        seq.push(keystroke.clone());
        window
            .possible_bindings_for_input(pending)
            .iter()
            .any(|binding| binding.match_keystrokes(&seq).is_some())
    })
}

pub fn install_keystroke_interceptor(
    registry: &Entity<GpuiShortcutRegistry>,
    cx: &mut App,
) -> Subscription {
    let weak = registry.downgrade();
    cx.intercept_keystrokes(move |event, window, cx| {
        let Some(registry) = weak.upgrade() else {
            return;
        };
        let window_id = window.window_handle().window_id();
        let (is_host, suppressed, had_pending) = {
            let reg = registry.read(cx);
            (
                reg.is_host_window(window_id),
                reg.is_window_suppressed(window_id),
                reg.has_pending_keystroke_state(window_id),
            )
        };
        if had_pending {
            let stale_fallback = registry.update(cx, |reg, _| {
                match reg.take_pending_keystroke_state(window_id) {
                    Some(PendingKeystrokeState::Deferred { fallback, .. }) => fallback,
                    _ => None,
                }
            });
            if let Some(fallback) = stale_fallback {
                dispatch_deferred_fallback(&registry, window_id, &fallback, window, cx);
            }
        }
        if !is_host || suppressed {
            return;
        }

        let is_focused = window.focused(cx).is_some();
        let focused_in_host = is_focused && is_in_shortcut_host(&event.context_stack);
        if is_focused && !focused_in_host {
            return;
        }

        let prefer_character_input = event.input_preference == InputPreference::CharacterInput;
        if focused_in_host {
            registry.update(cx, |reg, _| {
                reg.set_pending_keystroke_state(
                    window_id,
                    PendingKeystrokeState::Deferred {
                        prefer_character_input,
                        fallback: None,
                    },
                );
            });
        }

        let Some(step) = keystroke_to_step(&event.keystroke) else {
            return;
        };
        let now = Instant::now();
        let (should_intercept, text_input_focused, has_active_chord) = {
            let reg = registry.read(cx);
            let text_input_focused =
                is_text_input_context(&event.context_stack, reg.focus_gate_config());
            let would_handle = reg.would_handle_keystroke(
                window_id,
                &step,
                text_input_focused,
                prefer_character_input,
                now,
            );
            let active_chord = reg.has_active_chord(window_id, now);
            (would_handle, text_input_focused, active_chord)
        };

        let gpui_may_handle = gpui_keymap_may_handle(window, &event.keystroke);

        if !should_intercept {
            if has_active_chord && (!is_focused || gpui_may_handle) {
                registry.update(cx, |reg, _| reg.interrupt(window_id));
            }
            return;
        }

        // Let focused keystrokes without a competing GPUI Keymap binding flow through
        // ShortcutHost::capture_key_down so real `is_held` and non-consuming chord steps work.
        if focused_in_host && !gpui_may_handle {
            return;
        }

        // Suppress GPUI Keymap before key listeners run.
        cx.stop_propagation();

        // For focused hosts, defer fallback dispatch so ShortcutHost::capture_key_down still gets
        // the real `KeyDownEvent::is_held` whenever no ancestor key listener aborts dispatch.
        if focused_in_host {
            let generation = registry.update(cx, |reg, _| {
                let generation = reg.next_keystroke_generation();
                let fallback = DeferredKeystrokeFallback {
                    generation,
                    keystroke: event.keystroke.clone(),
                    text_input_focused,
                    prefer_character_input,
                };
                reg.set_pending_keystroke_state(
                    window_id,
                    PendingKeystrokeState::Deferred {
                        prefer_character_input,
                        fallback: Some(fallback),
                    },
                );
                generation
            });
            let weak_reg = registry.downgrade();
            window.defer(cx, move |window, cx| {
                let Some(registry) = weak_reg.upgrade() else {
                    return;
                };
                let fallback = registry.update(cx, |reg, _| {
                    reg.take_deferred_fallback(window_id, generation)
                });
                if let Some(fallback) = fallback {
                    dispatch_deferred_fallback(&registry, window_id, &fallback, window, cx);
                }
            });
            return;
        }

        // Unfocused windows may not have ShortcutHost on dispatch_path, so dispatch directly.
        // Note: gpui::KeystrokeEvent does not expose `is_held`.
        let fallback = DeferredKeystrokeFallback {
            generation: 0,
            keystroke: event.keystroke.clone(),
            text_input_focused,
            prefer_character_input,
        };
        let consumed = dispatch_deferred_fallback(&registry, window_id, &fallback, window, cx);
        if consumed {
            window.prevent_default();
        }
    })
}

fn dispatch_deferred_fallback(
    registry: &Entity<GpuiShortcutRegistry>,
    window_id: gpui::WindowId,
    fallback: &DeferredKeystrokeFallback,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let consumed = if let Some(input_event) = keystroke_to_input_event(
        &fallback.keystroke,
        false,
        fallback.text_input_focused,
        fallback.prefer_character_input,
    ) {
        GpuiShortcutRegistry::route_key_input(registry, window_id, input_event, Some(window), cx)
    } else {
        false
    };
    registry.update(cx, |reg, _| {
        reg.set_pending_keystroke_state(window_id, PendingKeystrokeState::Handled { consumed });
    });
    consumed
}
