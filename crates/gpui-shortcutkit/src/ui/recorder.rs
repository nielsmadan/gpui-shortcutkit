use gpui::{
    App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, Global,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, NoAction, ParentElement, Render,
    Role, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{ActiveTheme, Sizable, h_flex, v_flex};
use shortcutkit_core::shortcut::{
    ContinuousKind, ContinuousShortcut, DiscreteShortcut, KeyCode, Platform, Sensitivity, Shortcut,
    ShortcutKind, Step, StepKind,
};

use crate::keystroke::{keystroke_to_step, mouse_down_to_input_event, scroll_to_input_event};
use crate::ownership::{ShortcutRecordingGuard, WindowKeyboardOwnership};
use crate::registry::GpuiShortcutRegistry;
use crate::ui::render_shortcut_sequence;
use crate::ui::scope_policy::ScopePolicy;

const DEFAULT_CONTINUOUS_SENSITIVITY: f64 = 0.5;
const RECORDER_RECORDING_KEY_CONTEXT: &str = "__gpui_shortcutkit_recorder_recording";
const RECORDER_TRIGGER_IDLE_KEY_CONTEXT: &str = "__gpui_shortcutkit_recorder_trigger_idle";
const RECORDER_TRIGGER_RECORDING_KEY_CONTEXT: &str =
    "__gpui_shortcutkit_recorder_trigger_recording";

struct RecorderKeyBindingsInstalled;
impl Global for RecorderKeyBindingsInstalled {}

fn ensure_recorder_keybindings(cx: &mut App) {
    if cx.has_global::<RecorderKeyBindingsInstalled>() {
        return;
    }
    cx.set_global(RecorderKeyBindingsInstalled);
    cx.bind_keys([
        KeyBinding::new("escape", NoAction, Some(RECORDER_RECORDING_KEY_CONTEXT)),
        KeyBinding::new("enter", NoAction, Some(RECORDER_RECORDING_KEY_CONTEXT)),
        KeyBinding::new("enter", NoAction, Some(RECORDER_TRIGGER_IDLE_KEY_CONTEXT)),
        KeyBinding::new(
            "tab",
            NoAction,
            Some(RECORDER_TRIGGER_RECORDING_KEY_CONTEXT),
        ),
        KeyBinding::new(
            "shift-tab",
            NoAction,
            Some(RECORDER_TRIGGER_RECORDING_KEY_CONTEXT),
        ),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecorderEvent {
    Recorded(Shortcut),
    Cleared,
}

impl EventEmitter<RecorderEvent> for ScopedShortcutRecorder {}

pub struct ScopedShortcutRecorder {
    id: ElementId,
    registry: Entity<GpuiShortcutRegistry>,
    scope_policy: ScopePolicy,
    shortcut_kind: ShortcutKind,
    shortcut: Option<Shortcut>,
    placeholder: SharedString,
    accessibility_label: Option<SharedString>,
    platform: Platform,
    is_recording: bool,
    chord_mode: bool,
    pending_step: Option<Step>,
    validation_error: Option<String>,
    container_focus_handle: FocusHandle,
    focus_handle: FocusHandle,
    recording_guard: Option<ShortcutRecordingGuard>,
    ownership_guard: Option<WindowKeyboardOwnership>,
    _focus_out_sub: Subscription,
    _activation_sub: Subscription,
}

impl ScopedShortcutRecorder {
    pub fn new(
        id: impl Into<ElementId>,
        registry: Entity<GpuiShortcutRegistry>,
        scope_policy: ScopePolicy,
        shortcut_kind: ShortcutKind,
        initial_shortcut: Option<Shortcut>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ensure_recorder_keybindings(cx);
        let container_focus_handle = cx.focus_handle().tab_stop(false);
        let focus_handle = cx.focus_handle().tab_stop(true).tab_index(0);
        let focus_out_sub = cx.on_focus_out(
            &container_focus_handle,
            window,
            |this, _event, _window, cx| {
                if this.is_recording {
                    this.cancel_recording(cx);
                }
            },
        );
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if this.is_recording && !window.is_window_active() {
                this.cancel_recording(cx);
            }
        });

        Self {
            id: id.into(),
            registry,
            scope_policy,
            shortcut_kind,
            shortcut: initial_shortcut,
            placeholder: "Click to record".into(),
            accessibility_label: None,
            platform: Platform::current(),
            is_recording: false,
            chord_mode: false,
            pending_step: None,
            validation_error: None,
            container_focus_handle,
            focus_handle,
            recording_guard: None,
            ownership_guard: None,
            _focus_out_sub: focus_out_sub,
            _activation_sub: activation_sub,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn set_accessibility_label(&mut self, label: Option<SharedString>, cx: &mut Context<Self>) {
        if self.accessibility_label != label {
            self.accessibility_label = label;
            cx.notify();
        }
    }

    pub fn platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    pub fn set_platform(&mut self, platform: Platform, cx: &mut Context<Self>) {
        if self.platform != platform {
            self.platform = platform;
            cx.notify();
        }
    }

    pub fn target_platform(&self) -> Platform {
        self.platform
    }

    pub fn scope_policy(&self) -> ScopePolicy {
        self.scope_policy
    }

    pub fn shortcut_kind(&self) -> ShortcutKind {
        self.shortcut_kind
    }

    pub fn shortcut(&self) -> Option<&Shortcut> {
        self.shortcut.as_ref()
    }

    pub fn set_shortcut(&mut self, shortcut: Option<Shortcut>, cx: &mut Context<Self>) {
        let cleared_error = self.validation_error.take().is_some();
        if self.shortcut != shortcut || cleared_error {
            self.shortcut = shortcut;
            cx.notify();
        }
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording
    }

    pub fn is_chord_mode(&self) -> bool {
        self.chord_mode
    }

    pub fn pending_step(&self) -> Option<&Step> {
        self.pending_step.as_ref()
    }

    pub fn validation_error(&self) -> Option<&str> {
        self.validation_error.as_deref()
    }

    pub fn start_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_recording {
            self.focus_handle.focus(window, cx);
            return;
        }
        let window_id = window.window_handle().window_id();
        let recording_scope = match self.scope_policy {
            ScopePolicy::Global => None,
            ScopePolicy::Local => Some(window_id),
        };
        let (recording_guard, ownership_guard) = self.registry.update(cx, |reg, cx| {
            let rec = reg.begin_recording(recording_scope, cx);
            let own = reg.acquire_keyboard_ownership(window_id, cx);
            (rec, own)
        });
        self.recording_guard = Some(recording_guard);
        self.ownership_guard = Some(ownership_guard);
        self.is_recording = true;
        self.chord_mode = false;
        self.pending_step = None;
        self.validation_error = None;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if !self.is_recording {
            return;
        }
        self.is_recording = false;
        self.chord_mode = false;
        self.pending_step = None;
        self.validation_error = None;
        self.release_guards(cx);
        cx.notify();
    }

    pub fn clear_shortcut(&mut self, cx: &mut Context<Self>) {
        self.validation_error = None;
        self.pending_step = None;
        if self.shortcut.take().is_some() {
            cx.emit(RecorderEvent::Cleared);
            cx.notify();
        }
    }

    pub fn set_chord_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let next = enabled
            && self.scope_policy.allows_chords()
            && self.shortcut_kind == ShortcutKind::Discrete;
        if self.chord_mode != next {
            self.chord_mode = next;
            self.pending_step = None;
            self.validation_error = None;
            cx.notify();
        }
    }

    pub fn record_candidate(
        &mut self,
        shortcut: Shortcut,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if shortcut.kind() != self.shortcut_kind {
            let msg = format!(
                "Expected a {:?} shortcut, got {:?}.",
                self.shortcut_kind,
                shortcut.kind()
            );
            self.validation_error = Some(msg.clone());
            self.pending_step = None;
            cx.notify();
            return Err(msg);
        }
        if let Err(reason) = self.scope_policy.validate_for(&shortcut, self.platform) {
            self.validation_error = Some(reason.clone());
            self.pending_step = None;
            cx.notify();
            return Err(reason);
        }
        self.shortcut = Some(shortcut.clone());
        self.validation_error = None;
        self.pending_step = None;
        self.is_recording = false;
        self.chord_mode = false;
        self.release_guards(cx);
        cx.emit(RecorderEvent::Recorded(shortcut));
        cx.notify();
        Ok(())
    }

    fn release_guards(&mut self, cx: &mut Context<Self>) {
        if let Some(guard) = self.recording_guard.take() {
            guard.release(cx);
        }
        if let Some(guard) = self.ownership_guard.take() {
            guard.release(cx);
        }
    }

    fn handle_step(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.shortcut_kind == ShortcutKind::Continuous {
            self.validation_error =
                Some("Continuous shortcuts require a scroll trigger.".to_string());
            cx.notify();
            return;
        }
        if self.chord_mode && self.scope_policy.allows_chords() {
            if let Some(first) = self.pending_step.take() {
                if let Ok(discrete) = DiscreteShortcut::try_new(vec![first, step]) {
                    let _ = self.record_candidate(Shortcut::Discrete(discrete), cx);
                }
            } else {
                self.pending_step = Some(step);
                self.validation_error = None;
                cx.notify();
            }
            return;
        }
        let _ = self.record_candidate(Shortcut::Discrete(DiscreteShortcut::single(step)), cx);
    }

    fn handle_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_recording {
            if event.is_held {
                return;
            }
            if !event.keystroke.modifiers.modified()
                && matches!(event.keystroke.key.as_str(), "backspace" | "delete")
            {
                if self.shortcut.is_some() {
                    self.clear_shortcut(cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            } else if !event.keystroke.modifiers.modified()
                && matches!(event.keystroke.key.as_str(), "enter" | "space")
            {
                self.start_recording(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            } else if event.keystroke.modifiers.shift
                && !event.keystroke.modifiers.control
                && !event.keystroke.modifiers.alt
                && !event.keystroke.modifiers.platform
                && !event.keystroke.modifiers.function
                && event.keystroke.key == "enter"
                && self.scope_policy.allows_chords()
                && self.shortcut_kind == ShortcutKind::Discrete
            {
                self.start_recording(window, cx);
                self.set_chord_mode(true, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }

        window.prevent_default();
        cx.stop_propagation();

        if event.is_held {
            return;
        }

        let Some(step) = keystroke_to_step(&event.keystroke) else {
            return;
        };
        if matches!(step.kind, StepKind::Key(KeyCode::Escape)) && step.modifiers.is_empty() {
            self.cancel_recording(cx);
            return;
        }
        self.handle_step(step, cx);
    }

    fn handle_mouse_down(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_recording {
            return;
        }
        if event.button == MouseButton::Left && !event.modifiers.modified() {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();

        let input_event = mouse_down_to_input_event(event);
        if let shortcutkit_core::matcher::InputEvent::MouseDown { button, modifiers } = input_event
        {
            self.handle_step(
                Step {
                    kind: StepKind::Mouse(button),
                    modifiers,
                },
                cx,
            );
        }
    }

    fn handle_scroll(
        &mut self,
        event: &gpui::ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_recording {
            return;
        }
        let Some(shortcutkit_core::matcher::InputEvent::Scroll {
            direction,
            modifiers,
            ..
        }) = scroll_to_input_event(event, crate::keystroke::DEFAULT_SCROLL_LINE_HEIGHT_PX)
        else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();

        if self.shortcut_kind == ShortcutKind::Continuous {
            let sensitivity = match &self.shortcut {
                Some(Shortcut::Continuous(existing)) => existing.sensitivity(),
                _ => Sensitivity::try_new(DEFAULT_CONTINUOUS_SENSITIVITY).unwrap_or_default(),
            };
            let candidate = Shortcut::Continuous(ContinuousShortcut::new(
                ContinuousKind::from_scroll_direction(direction),
                modifiers,
                sensitivity,
            ));
            let _ = self.record_candidate(candidate, cx);
        } else {
            self.handle_step(
                Step {
                    kind: StepKind::Scroll(direction),
                    modifiers,
                },
                cx,
            );
        }
    }
}

impl Focusable for ScopedShortcutRecorder {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ScopedShortcutRecorder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_recording = self.is_recording;
        let is_focused = self.focus_handle.is_focused(window);
        let chord_mode = self.chord_mode;
        let can_use_chords =
            self.scope_policy.allows_chords() && self.shortcut_kind == ShortcutKind::Discrete;
        let pending_label = self
            .pending_step
            .as_ref()
            .map(|step| format!("{} + next…", step.display_string(self.platform)));
        let error_text = self.validation_error.clone();

        let border_color = if error_text.is_some() {
            cx.theme().danger
        } else if is_recording || is_focused {
            cx.theme().ring
        } else {
            cx.theme().border
        };
        let bg_color = if is_recording {
            cx.theme().accent
        } else {
            cx.theme().background
        };
        let muted_fg = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let danger_fg = cx.theme().danger;

        let display_content = if is_recording {
            if let Some(pending) = pending_label {
                div()
                    .text_xs()
                    .text_color(fg)
                    .child(pending)
                    .into_any_element()
            } else if chord_mode {
                div()
                    .text_xs()
                    .text_color(fg)
                    .child("Press step 1 of 2…")
                    .into_any_element()
            } else if self.shortcut_kind == ShortcutKind::Continuous {
                div()
                    .text_xs()
                    .text_color(fg)
                    .child("Scroll trigger…")
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(fg)
                    .child("Press shortcut…")
                    .into_any_element()
            }
        } else if let Some(shortcut) = &self.shortcut {
            render_shortcut_sequence(shortcut, self.platform, cx)
        } else {
            div()
                .text_xs()
                .text_color(muted_fg)
                .child(self.placeholder.clone())
                .into_any_element()
        };

        let base_name = self.accessibility_label.as_deref().unwrap_or("Shortcut");
        let group_label: SharedString = self
            .accessibility_label
            .clone()
            .unwrap_or_else(|| "Shortcut recorder".into());
        let trigger_label: SharedString = if is_recording {
            if let Some(step) = &self.pending_step {
                format!(
                    "{base_name}: recording 2-step chord, {} pressed, press step 2",
                    step.display_string(self.platform)
                )
                .into()
            } else if chord_mode {
                format!("{base_name}: recording 2-step chord, press step 1 of 2").into()
            } else if self.shortcut_kind == ShortcutKind::Continuous {
                format!("{base_name}: recording, scroll to bind").into()
            } else {
                format!("{base_name}: recording, press shortcut").into()
            }
        } else if let Some(shortcut) = &self.shortcut {
            format!("{base_name}: {}", shortcut.display_string(self.platform)).into()
        } else {
            format!("{base_name}: {}", self.placeholder).into()
        };
        let trigger_description: SharedString = if let Some(err) = &error_text {
            err.clone().into()
        } else if is_recording {
            "Press shortcut to bind, or Escape to cancel".into()
        } else if can_use_chords && self.shortcut.is_some() {
            "Press Enter or Space to record, Shift+Enter for a 2-step chord, Backspace to clear"
                .into()
        } else if can_use_chords {
            "Press Enter or Space to record, Shift+Enter for a 2-step chord".into()
        } else if self.shortcut.is_some() {
            "Press Enter or Space to record, Backspace to clear".into()
        } else {
            "Press Enter or Space to record".into()
        };

        let weak = cx.weak_entity();
        let container_focus_handle = self.container_focus_handle.clone();
        let focus_handle = self.focus_handle.clone();
        let trigger = div()
            .id((self.id.clone(), "field"))
            .role(Role::Button)
            .aria_label(trigger_label)
            .aria_description(trigger_description)
            .key_context(if is_recording {
                RECORDER_TRIGGER_RECORDING_KEY_CONTEXT
            } else {
                RECORDER_TRIGGER_IDLE_KEY_CONTEXT
            })
            .track_focus(&focus_handle)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .min_w(px(128.))
            .h(px(28.))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(border_color)
            .bg(bg_color)
            .cursor_pointer()
            .capture_key_down(cx.listener(|this, event, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_click(cx.listener(|this, _event, window, cx| {
                this.start_recording(window, cx);
            }))
            .capture_any_mouse_down(cx.listener(|this, event, window, cx| {
                this.handle_mouse_down(event, window, cx);
            }))
            .child(display_content);

        let mut controls = h_flex().gap_1().items_center().child(trigger);

        if is_recording && can_use_chords {
            let chord_tooltip = if chord_mode {
                "Switch back to single-step recording"
            } else {
                "Record a 2-step chord"
            };
            let chord_btn = Button::new((self.id.clone(), "chord-toggle"))
                .xsmall()
                .compact()
                .label(if chord_mode { "1-step" } else { "+ step" })
                .accessibility_label("2-step chord mode")
                .toggled(chord_mode)
                .when(chord_mode, |btn| btn.primary())
                .when(!chord_mode, |btn| btn.ghost())
                .tooltip(chord_tooltip)
                .on_click({
                    let weak = weak.clone();
                    let next_mode = !chord_mode;
                    move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.set_chord_mode(next_mode, cx);
                            this.focus_handle.focus(window, cx);
                        });
                    }
                });
            controls = controls.child(chord_btn);
        }

        if is_recording {
            let cancel_btn = Button::new((self.id.clone(), "cancel"))
                .xsmall()
                .compact()
                .ghost()
                .label("Esc")
                .accessibility_label("Cancel recording")
                .tooltip("Cancel recording")
                .on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.cancel_recording(cx);
                            this.focus_handle.focus(window, cx);
                        });
                    }
                });
            controls = controls.child(cancel_btn);
        }

        v_flex()
            .id(self.id.clone())
            .role(Role::Group)
            .aria_label(group_label)
            .gap_1()
            .key_context(if is_recording {
                RECORDER_RECORDING_KEY_CONTEXT
            } else {
                "Input"
            })
            .track_focus(&container_focus_handle)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.is_recording
                    && !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && event.keystroke.key == "escape"
                {
                    this.cancel_recording(cx);
                    this.focus_handle.focus(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|this, event, window, cx| {
                this.handle_scroll(event, window, cx);
            }))
            .child(controls)
            .when_some(error_text, |this, message| {
                this.child(
                    div()
                        .id((self.id.clone(), "error"))
                        .role(Role::Alert)
                        .aria_label(message.clone())
                        .text_xs()
                        .text_color(danger_fg)
                        .child(message),
                )
            })
    }
}
