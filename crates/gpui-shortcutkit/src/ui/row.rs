use gpui::{
    AppContext, Context, ElementId, Entity, Focusable as _, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{ActiveTheme, Sizable, h_flex, v_flex};
use shortcutkit_core::action::ActionRef;
use shortcutkit_core::conflicts::Conflict;
use shortcutkit_core::headless::KeyBindingsEntry;
use shortcutkit_core::shortcut::{Platform, ShortcutKind};

use crate::registry::{GpuiShortcutRegistry, RegistryEvent};
use crate::ui::conflicts::{
    ConflictPopover, ConflictStripe, format_conflict_summary, highest_conflict_severity,
};
use crate::ui::recorder::{RecorderEvent, ScopedShortcutRecorder};
use crate::ui::scope_policy::ScopePolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyBindingsStyle {
    #[default]
    Regular,
    Dense,
}

fn find_entry(registry: &GpuiShortcutRegistry, action: &ActionRef) -> Option<KeyBindingsEntry> {
    registry
        .core()
        .key_bindings()
        .groups
        .iter()
        .find(|group| group.context_id == action.context_id)
        .and_then(|group| {
            group
                .entries
                .iter()
                .find(|entry| entry.action_id == action.action_id)
        })
        .cloned()
}

pub struct ShortcutRowView {
    registry: Entity<GpuiShortcutRegistry>,
    action_ref: ActionRef,
    display_name: SharedString,
    description: Option<SharedString>,
    is_customized: bool,
    conflicts: Vec<Conflict>,
    style: KeyBindingsStyle,
    platform: Platform,
    primary_recorder: Entity<ScopedShortcutRecorder>,
    alt_recorder: Entity<ScopedShortcutRecorder>,
    last_error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl ShortcutRowView {
    pub fn new(
        registry: Entity<GpuiShortcutRegistry>,
        action_ref: ActionRef,
        style: KeyBindingsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (scope_policy, entry) = {
            let reg = registry.read(cx);
            let scope = reg
                .core()
                .context_scope(&action_ref.context_id)
                .map(ScopePolicy::from)
                .unwrap_or(ScopePolicy::Local);
            let entry = find_entry(reg, &action_ref);
            (scope, entry)
        };
        Self::build(registry, action_ref, scope_policy, entry, style, window, cx)
    }

    pub(crate) fn from_entry(
        registry: Entity<GpuiShortcutRegistry>,
        scope_policy: ScopePolicy,
        entry: KeyBindingsEntry,
        style: KeyBindingsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let action_ref = ActionRef::new(entry.context_id.clone(), entry.action_id.clone());
        Self::build(
            registry,
            action_ref,
            scope_policy,
            Some(entry),
            style,
            window,
            cx,
        )
    }

    fn build(
        registry: Entity<GpuiShortcutRegistry>,
        action_ref: ActionRef,
        scope_policy: ScopePolicy,
        entry: Option<KeyBindingsEntry>,
        style: KeyBindingsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let platform = Platform::current();

        let display_name: SharedString = entry
            .as_ref()
            .map(|e| e.display_name.clone().into())
            .unwrap_or_else(|| action_ref.action_id.clone().into());
        let description: Option<SharedString> = entry
            .as_ref()
            .and_then(|e| e.description.clone().map(Into::into));
        let shortcut_kind = entry
            .as_ref()
            .map(|e| e.kind)
            .unwrap_or(ShortcutKind::Discrete);
        let shortcuts = entry
            .as_ref()
            .map(|e| e.effective_shortcuts.clone())
            .unwrap_or_default();
        let is_customized = entry.as_ref().is_some_and(|e| e.is_customized);
        let conflicts = entry
            .as_ref()
            .map(|e| e.conflicts.clone())
            .unwrap_or_default();

        let primary_initial = shortcuts.first().cloned();
        let alt_initial = shortcuts.get(1).cloned();
        let entity_id = cx.entity_id();

        let primary_label = format!("{display_name} primary shortcut");
        let alt_label = format!("{display_name} alternate shortcut");
        let primary_recorder = cx.new(|cx| {
            ScopedShortcutRecorder::new(
                ("shortcut-row-primary", entity_id),
                registry.clone(),
                scope_policy,
                shortcut_kind,
                primary_initial,
                window,
                cx,
            )
            .placeholder("Unbound")
            .accessibility_label(primary_label)
            .platform(platform)
        });
        let alt_recorder = cx.new(|cx| {
            ScopedShortcutRecorder::new(
                ("shortcut-row-alt", entity_id),
                registry.clone(),
                scope_policy,
                shortcut_kind,
                alt_initial,
                window,
                cx,
            )
            .placeholder("Add alt…")
            .accessibility_label(alt_label)
            .platform(platform)
        });

        let primary_sub = cx.subscribe(&primary_recorder, |this, _, event: &RecorderEvent, cx| {
            this.apply_recorder_event(0, event, cx);
        });
        let alt_sub = cx.subscribe(&alt_recorder, |this, _, event: &RecorderEvent, cx| {
            this.apply_recorder_event(1, event, cx);
        });
        let registry_sub = cx.subscribe(&registry, |this, _, event: &RegistryEvent, cx| {
            if matches!(event, RegistryEvent::BindingsChanged) {
                this.last_error = None;
                this.sync_from_registry(cx);
            }
        });

        Self {
            registry,
            action_ref,
            display_name,
            description,
            is_customized,
            conflicts,
            style,
            platform,
            primary_recorder,
            alt_recorder,
            last_error: None,
            _subscriptions: vec![primary_sub, alt_sub, registry_sub],
        }
    }

    pub fn platform(mut self, platform: Platform, cx: &mut Context<Self>) -> Self {
        self.set_platform(platform, cx);
        self
    }

    pub fn set_platform(&mut self, platform: Platform, cx: &mut Context<Self>) {
        if self.platform != platform {
            self.platform = platform;
            self.primary_recorder
                .update(cx, |recorder, cx| recorder.set_platform(platform, cx));
            self.alt_recorder
                .update(cx, |recorder, cx| recorder.set_platform(platform, cx));
            cx.notify();
        }
    }

    pub fn action_ref(&self) -> &ActionRef {
        &self.action_ref
    }

    pub fn display_name(&self) -> &SharedString {
        &self.display_name
    }

    pub fn is_customized(&self) -> bool {
        self.is_customized
    }

    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    pub fn style(&self) -> KeyBindingsStyle {
        self.style
    }

    pub fn set_style(&mut self, style: KeyBindingsStyle, cx: &mut Context<Self>) {
        if self.style != style {
            self.style = style;
            cx.notify();
        }
    }

    pub fn primary_recorder(&self) -> &Entity<ScopedShortcutRecorder> {
        &self.primary_recorder
    }

    pub fn alt_recorder(&self) -> &Entity<ScopedShortcutRecorder> {
        &self.alt_recorder
    }

    pub fn reset_to_default(&mut self, cx: &mut Context<Self>) {
        self.last_error = None;
        let action_ref = self.action_ref.clone();
        self.registry.update(cx, |reg, cx| {
            reg.reset(&action_ref, cx);
        });
        self.sync_from_registry(cx);
    }

    fn apply_recorder_event(
        &mut self,
        slot_index: usize,
        event: &RecorderEvent,
        cx: &mut Context<Self>,
    ) {
        let mut shortcuts = self.registry.read(cx).shortcuts_for(&self.action_ref);
        match (slot_index, event) {
            (0, RecorderEvent::Recorded(shortcut)) => {
                if shortcuts.is_empty() {
                    shortcuts.push(shortcut.clone());
                } else {
                    shortcuts[0] = shortcut.clone();
                }
            }
            (1, RecorderEvent::Recorded(shortcut)) => {
                if shortcuts.len() < 2 {
                    shortcuts.push(shortcut.clone());
                } else {
                    shortcuts[1] = shortcut.clone();
                }
            }
            (0, RecorderEvent::Cleared) => {
                if !shortcuts.is_empty() {
                    shortcuts.remove(0);
                }
            }
            (1, RecorderEvent::Cleared) => {
                if shortcuts.len() > 1 {
                    shortcuts.remove(1);
                }
            }
            _ => return,
        }

        let action_ref = self.action_ref.clone();
        let result = self
            .registry
            .update(cx, |reg, cx| reg.set_shortcuts(&action_ref, shortcuts, cx));
        match result {
            Ok(()) => self.last_error = None,
            Err(err) => self.last_error = Some(err.to_string()),
        }
        self.sync_from_registry(cx);
    }

    fn sync_from_registry(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = find_entry(self.registry.read(cx), &self.action_ref) else {
            return;
        };
        self.display_name = entry.display_name.into();
        self.description = entry.description.map(Into::into);
        self.is_customized = entry.is_customized;
        self.conflicts = entry.conflicts;

        let primary_label: SharedString = format!("{} primary shortcut", self.display_name).into();
        let alt_label: SharedString = format!("{} alternate shortcut", self.display_name).into();
        self.primary_recorder.update(cx, |recorder, cx| {
            recorder.set_accessibility_label(Some(primary_label), cx);
        });
        self.alt_recorder.update(cx, |recorder, cx| {
            recorder.set_accessibility_label(Some(alt_label), cx);
        });

        let primary_shortcut = entry.effective_shortcuts.first().cloned();
        let alt_shortcut = entry.effective_shortcuts.get(1).cloned();
        if !self.primary_recorder.read(cx).is_recording() {
            self.primary_recorder.update(cx, |recorder, cx| {
                recorder.set_shortcut(primary_shortcut, cx);
            });
        }
        if !self.alt_recorder.read(cx).is_recording() {
            self.alt_recorder.update(cx, |recorder, cx| {
                recorder.set_shortcut(alt_shortcut, cx);
            });
        }
        cx.notify();
    }
}

impl Render for ShortcutRowView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row_id = ElementId::from(("shortcut-row", cx.entity_id()));
        let is_dense = self.style == KeyBindingsStyle::Dense;
        let py_val = if is_dense { px(4.) } else { px(8.) };
        let fg = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let show_description = !is_dense && self.description.is_some();

        let label_col = v_flex()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .child(
                div()
                    .text_sm()
                    .text_color(fg)
                    .child(self.display_name.clone()),
            )
            .when(show_description, |col| {
                col.when_some(self.description.clone(), |col, desc| {
                    col.child(div().text_xs().text_color(muted).child(desc))
                })
            })
            .when_some(self.last_error.clone(), |col, error| {
                col.child(
                    div()
                        .id((row_id.clone(), "error"))
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_xs()
                        .text_color(danger)
                        .child(error),
                )
            });

        let weak = cx.weak_entity();
        let mut conflict_popover =
            ConflictPopover::new((row_id.clone(), "conflicts"), self.conflicts.clone())
                .platform(self.platform);
        if let Some(severity) = highest_conflict_severity(&self.conflicts) {
            let summary = format_conflict_summary(severity, self.conflicts.len());
            conflict_popover =
                conflict_popover.accessibility_label(format!("{}: {summary}", self.display_name));
        }

        let mut right = h_flex()
            .gap_2()
            .items_center()
            .flex_shrink_0()
            .child(conflict_popover)
            .child(self.primary_recorder.clone())
            .child(self.alt_recorder.clone());

        if self.is_customized {
            right = right.child(
                Button::new((row_id.clone(), "reset"))
                    .xsmall()
                    .compact()
                    .ghost()
                    .label("Reset")
                    .accessibility_label(format!("Reset {} to default binding", self.display_name))
                    .tooltip("Reset to default binding")
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.reset_to_default(cx);
                            if !this.is_customized {
                                this.primary_recorder
                                    .read(cx)
                                    .focus_handle(cx)
                                    .focus(window, cx);
                            }
                        });
                    }),
            );
        }

        h_flex()
            .id(row_id)
            .w_full()
            .gap_3()
            .py(py_val)
            .px_2()
            .items_center()
            .rounded_md()
            .hover(|this| this.bg(cx.theme().secondary))
            .child(ConflictStripe::from_conflicts(&self.conflicts))
            .child(label_col)
            .child(right)
    }
}

pub struct ShortcutBindingEditor {
    row: Entity<ShortcutRowView>,
}

impl ShortcutBindingEditor {
    pub fn new(
        registry: Entity<GpuiShortcutRegistry>,
        action_ref: ActionRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let row = cx.new(|cx| {
            ShortcutRowView::new(registry, action_ref, KeyBindingsStyle::Regular, window, cx)
        });
        Self { row }
    }

    pub fn with_style(self, style: KeyBindingsStyle, cx: &mut Context<Self>) -> Self {
        self.row.update(cx, |row, cx| row.set_style(style, cx));
        self
    }

    pub fn row(&self) -> &Entity<ShortcutRowView> {
        &self.row
    }
}

impl Render for ShortcutBindingEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(self.row.clone())
    }
}
