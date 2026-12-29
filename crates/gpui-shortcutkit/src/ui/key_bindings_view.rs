use std::collections::HashMap;

use gpui::{
    App, AppContext, Context, ElementId, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, Role, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, accesskit::Orientation, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme, Disableable, Sizable, WindowExt, h_flex, v_flex};
use shortcutkit_core::action::ActionRef;
use shortcutkit_core::conflicts::ConflictSeverity;
use shortcutkit_core::headless::{KeyBindings, KeyBindingsGroup};

use crate::registry::{GpuiShortcutRegistry, RegistryEvent};
use crate::ui::conflicts::highest_conflict_severity;
use crate::ui::row::{KeyBindingsStyle, ShortcutRowView};
use crate::ui::scope_policy::ScopePolicy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContextLayout {
    #[default]
    Stacked,
    Picker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyBindingsPresentation {
    Standalone { search: bool, layout: ContextLayout },
    Embedded,
}

impl Default for KeyBindingsPresentation {
    fn default() -> Self {
        Self::Standalone {
            search: true,
            layout: ContextLayout::Stacked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPickerItem {
    pub context_id: String,
    pub display_name: String,
    pub highest_severity: Option<ConflictSeverity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextPickerEvent {
    Selected(String),
}

impl EventEmitter<ContextPickerEvent> for ContextPickerView {}

pub struct ContextPickerView {
    items: Vec<ContextPickerItem>,
    selected_index: usize,
    focus_handles: Vec<FocusHandle>,
}

impl ContextPickerView {
    pub fn new(items: Vec<ContextPickerItem>, selected_context_id: Option<&str>) -> Self {
        let selected_index = selected_context_id
            .and_then(|id| items.iter().position(|item| item.context_id == id))
            .unwrap_or(0);
        Self {
            items,
            selected_index,
            focus_handles: Vec::new(),
        }
    }

    pub fn set_items(
        &mut self,
        items: Vec<ContextPickerItem>,
        selected_context_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.items = items;
        self.selected_index = selected_context_id
            .and_then(|id| self.items.iter().position(|item| item.context_id == id))
            .unwrap_or_else(|| self.selected_index.min(self.items.len().saturating_sub(1)));
        self.focus_handles.truncate(self.items.len());
        cx.notify();
    }

    pub fn selected_context_id(&self) -> Option<&str> {
        self.items
            .get(self.selected_index)
            .map(|item| item.context_id.as_str())
    }

    pub fn items(&self) -> &[ContextPickerItem] {
        &self.items
    }

    fn sync_focus_handles(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<FocusHandle> {
        if self.focus_handles.len() < self.items.len() {
            self.focus_handles
                .resize_with(self.items.len(), || cx.focus_handle().tab_stop(false));
        } else {
            self.focus_handles.truncate(self.items.len());
        }

        let stop_index = self
            .focus_handles
            .iter()
            .position(|handle| handle.is_focused(window))
            .unwrap_or_else(|| self.selected_index.min(self.items.len().saturating_sub(1)));

        for (index, handle) in self.focus_handles.iter_mut().enumerate() {
            let is_stop = index == stop_index;
            if handle.tab_stop != is_stop {
                *handle = handle.clone().tab_stop(is_stop);
            }
        }
        self.focus_handles.clone()
    }

    fn select_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.items.get(index) {
            self.selected_index = index;
            let id = item.context_id.clone();
            cx.emit(ContextPickerEvent::Selected(id));
            cx.notify();
        }
    }

    fn focus_index(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.focus_handles.len() {
            return;
        }
        for (i, handle) in self.focus_handles.iter_mut().enumerate() {
            let is_target = i == index;
            if handle.tab_stop != is_target {
                *handle = handle.clone().tab_stop(is_target);
            }
        }
        self.focus_handles[index].focus(window, cx);
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = &event.keystroke.modifiers;
        if self.items.is_empty() || m.control || m.alt || m.platform || m.function || m.shift {
            return;
        }
        let Some(focused_index) = self
            .focus_handles
            .iter()
            .position(|handle| handle.is_focused(window))
        else {
            return;
        };

        let len = self.items.len();
        match event.keystroke.key.as_str() {
            "left" => {
                let target = if focused_index == 0 {
                    len - 1
                } else {
                    focused_index - 1
                };
                self.focus_index(target, window, cx);
            }
            "right" => {
                let target = (focused_index + 1) % len;
                self.focus_index(target, window, cx);
            }
            "home" => {
                self.focus_index(0, window, cx);
            }
            "end" => {
                self.focus_index(len - 1, window, cx);
            }
            "enter" | "space" => {
                self.select_index(focused_index, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for ContextPickerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let danger_color = cx.theme().danger;
        let warning_color = cx.theme().warning;
        let bg = cx.theme().secondary;
        let active_bg = cx.theme().background;
        let fg = cx.theme().foreground;
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let ring = cx.theme().ring;
        let transparent = cx.theme().transparent;
        let entity_id = cx.entity_id();
        let weak = cx.weak_entity();
        let handles = self.sync_focus_handles(window, cx);
        let total = self.items.len();

        let mut bar = h_flex()
            .id(("shortcutkit-context-picker", entity_id))
            .role(Role::TabList)
            .aria_label("Shortcut contexts")
            .aria_orientation(Orientation::Horizontal)
            .on_key_down(cx.listener(Self::handle_key_down))
            .w_full()
            .flex_wrap()
            .gap_1()
            .p_1()
            .rounded_md()
            .bg(bg);

        for ((index, item), handle) in self.items.iter().enumerate().zip(handles) {
            let is_selected = index == self.selected_index;
            let is_focused = handle.is_focused(window);
            let severity_description = item.highest_severity.map(|severity| match severity {
                ConflictSeverity::Error => "Has shortcut conflicts",
                ConflictSeverity::Warning => "Has shortcut warnings",
            });
            let weak = weak.clone();
            let mut pill = h_flex()
                .id(("shortcutkit-context-tab", index))
                .debug_selector(move || format!("shortcutkit-context-tab-{index}"))
                .role(Role::Tab)
                .aria_label(item.display_name.clone())
                .when_some(severity_description, |el, desc| el.aria_description(desc))
                .aria_selected(is_selected)
                .aria_position_in_set(index)
                .aria_size_of_set(total)
                .track_focus(&handle)
                .items_center()
                .gap_1p5()
                .px_2p5()
                .py_1()
                .rounded_sm()
                .border_1()
                .border_color(if is_focused {
                    ring
                } else if is_selected {
                    border
                } else {
                    transparent
                })
                .text_xs()
                .cursor_pointer()
                .when(is_selected, |el| {
                    el.bg(active_bg).text_color(fg).shadow_xs()
                })
                .when(!is_selected, |el| {
                    el.text_color(muted).hover(|el| el.text_color(fg))
                })
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.focus_index(index, window, cx);
                        this.select_index(index, cx);
                    });
                })
                .child(item.display_name.clone());

            if let Some(severity) = item.highest_severity {
                let dot_color = match severity {
                    ConflictSeverity::Error => danger_color,
                    ConflictSeverity::Warning => warning_color,
                };
                pill = pill.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(dot_color));
            }
            bar = bar.child(pill);
        }

        bar
    }
}

fn build_picker_items(groups: &[KeyBindingsGroup]) -> Vec<ContextPickerItem> {
    groups
        .iter()
        .map(|group| {
            let highest_severity = group
                .entries
                .iter()
                .filter_map(|entry| highest_conflict_severity(&entry.conflicts))
                .max();
            ContextPickerItem {
                context_id: group.context_id.clone(),
                display_name: group.display_name.clone(),
                highest_severity,
            }
        })
        .collect()
}

pub struct KeyBindingsView {
    registry: Entity<GpuiShortcutRegistry>,
    context_id: Option<String>,
    presentation: KeyBindingsPresentation,
    style: KeyBindingsStyle,
    search_input: Entity<InputState>,
    search_query: String,
    context_picker: Entity<ContextPickerView>,
    selected_context_id: Option<String>,
    rows: HashMap<ActionRef, Entity<ShortcutRowView>>,
    _subscriptions: Vec<Subscription>,
}

impl KeyBindingsView {
    pub fn new(
        registry: Entity<GpuiShortcutRegistry>,
        context_id: Option<String>,
        presentation: KeyBindingsPresentation,
        style: KeyBindingsStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search shortcuts…"));

        let (row_specs, picker_items) = {
            let reg = registry.read(cx);
            let groups = visible_groups(reg, context_id.as_deref());
            let picker_items = build_picker_items(&groups);
            let mut row_specs = Vec::new();
            for group in groups {
                let scope_policy = reg
                    .core()
                    .context_scope(&group.context_id)
                    .map(ScopePolicy::from)
                    .unwrap_or(ScopePolicy::Local);
                for entry in group.entries {
                    row_specs.push((scope_policy, entry));
                }
            }
            (row_specs, picker_items)
        };

        let mut rows = HashMap::with_capacity(row_specs.len());
        for (scope_policy, entry) in row_specs {
            let action_ref = ActionRef::new(entry.context_id.clone(), entry.action_id.clone());
            let row = cx.new(|cx| {
                ShortcutRowView::from_entry(
                    registry.clone(),
                    scope_policy,
                    entry,
                    style,
                    window,
                    cx,
                )
            });
            rows.insert(action_ref, row);
        }

        let initial_selected = picker_items.first().map(|item| item.context_id.clone());
        let context_picker =
            cx.new(|_| ContextPickerView::new(picker_items, initial_selected.as_deref()));

        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        let picker_sub = cx.subscribe(
            &context_picker,
            |this, _, event: &ContextPickerEvent, cx| {
                let ContextPickerEvent::Selected(id) = event;
                this.selected_context_id = Some(id.clone());
                cx.notify();
            },
        );
        let registry_sub = cx.subscribe(&registry, |this, _, event: &RegistryEvent, cx| {
            if matches!(event, RegistryEvent::BindingsChanged) {
                this.refresh_picker(cx);
                cx.notify();
            }
        });

        Self {
            registry,
            context_id,
            presentation,
            style,
            search_input,
            search_query: String::new(),
            context_picker,
            selected_context_id: initial_selected,
            rows,
            _subscriptions: vec![search_sub, picker_sub, registry_sub],
        }
    }

    pub fn search_input(&self) -> &Entity<InputState> {
        &self.search_input
    }

    pub fn context_picker(&self) -> &Entity<ContextPickerView> {
        &self.context_picker
    }

    pub fn search_query(&self) -> &str {
        &self.search_query
    }

    pub fn selected_context_id(&self) -> Option<&str> {
        self.selected_context_id.as_deref()
    }

    pub fn set_search_query(
        &mut self,
        query: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = query.into();
        self.search_query = query.clone();
        self.search_input.update(cx, |input, cx| {
            input.set_value(query, window, cx);
        });
        cx.notify();
    }

    pub fn set_style(&mut self, style: KeyBindingsStyle, cx: &mut Context<Self>) {
        if self.style != style {
            self.style = style;
            for row in self.rows.values() {
                row.update(cx, |row, cx| row.set_style(style, cx));
            }
            cx.notify();
        }
    }

    pub fn row_for(&self, action: &ActionRef) -> Option<&Entity<ShortcutRowView>> {
        self.rows.get(action)
    }

    pub fn filtered_bindings(&self, cx: &App) -> KeyBindings {
        let groups = visible_groups(self.registry.read(cx), self.context_id.as_deref());
        KeyBindings { groups }.filter(&self.search_query)
    }

    pub fn displayed_groups(&self, cx: &App) -> Vec<KeyBindingsGroup> {
        let (layout, is_standalone) = match self.presentation {
            KeyBindingsPresentation::Standalone { layout, .. } => (layout, true),
            KeyBindingsPresentation::Embedded => (ContextLayout::Stacked, false),
        };
        let show_picker = is_standalone
            && layout == ContextLayout::Picker
            && self.context_id.is_none()
            && self.search_query.trim().is_empty();
        select_display_groups(
            self.filtered_bindings(cx),
            show_picker,
            self.selected_context_id.as_deref(),
        )
    }

    pub fn has_customizations(&self, cx: &App) -> bool {
        visible_groups(self.registry.read(cx), self.context_id.as_deref())
            .iter()
            .any(|group| group.entries.iter().any(|entry| entry.is_customized))
    }

    pub fn open_reset_all_dialog(&self, window: &mut Window, cx: &mut App) {
        let registry = self.registry.clone();
        let scoped_context = self.context_id.clone();
        let (title, description, ok_text) = if scoped_context.is_some() {
            (
                "Reset Context Shortcuts?",
                "This will restore every shortcut in this context to its default binding.",
                "Reset Context",
            )
        } else {
            (
                "Reset All Shortcuts?",
                "This will restore every shortcut to its default binding.",
                "Reset All",
            )
        };
        window.open_alert_dialog(cx, move |alert, _, _| {
            let registry_ok = registry.clone();
            let ctx_ok = scoped_context.clone();
            alert
                .confirm()
                .title(title)
                .description(description)
                .ok_text(ok_text)
                .ok_variant(ButtonVariant::Danger)
                .cancel_text("Cancel")
                .on_ok(move |_, _, cx| {
                    registry_ok.update(cx, |reg, cx| match &ctx_ok {
                        Some(id) => {
                            reg.reset_context(id, cx);
                        }
                        None => {
                            reg.reset_all(cx);
                        }
                    });
                    true
                })
        });
    }

    fn refresh_picker(&mut self, cx: &mut Context<Self>) {
        let items = build_picker_items(&visible_groups(
            self.registry.read(cx),
            self.context_id.as_deref(),
        ));
        if self
            .selected_context_id
            .as_deref()
            .is_none_or(|id| !items.iter().any(|item| item.context_id == id))
        {
            self.selected_context_id = items.first().map(|item| item.context_id.clone());
        }
        let selected = self.selected_context_id.clone();
        self.context_picker.update(cx, |picker, cx| {
            picker.set_items(items, selected.as_deref(), cx);
        });
    }
}

fn visible_groups(
    registry: &GpuiShortcutRegistry,
    context_id: Option<&str>,
) -> Vec<KeyBindingsGroup> {
    match context_id {
        Some(id) => registry.bindings_for(id).groups,
        None => registry
            .key_bindings()
            .groups
            .iter()
            .filter(|group| group.include_in_settings)
            .cloned()
            .collect(),
    }
}

fn select_display_groups(
    filtered: KeyBindings,
    show_picker: bool,
    selected_context_id: Option<&str>,
) -> Vec<KeyBindingsGroup> {
    if show_picker {
        filtered
            .groups
            .into_iter()
            .filter(|group| Some(group.context_id.as_str()) == selected_context_id)
            .collect()
    } else {
        filtered.groups
    }
}

impl Render for KeyBindingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (show_search, layout, is_standalone) = match self.presentation {
            KeyBindingsPresentation::Standalone { search, layout } => (search, layout, true),
            KeyBindingsPresentation::Embedded => (false, ContextLayout::Stacked, false),
        };
        let is_searching = !self.search_query.trim().is_empty();
        let show_picker = is_standalone
            && layout == ContextLayout::Picker
            && self.context_id.is_none()
            && !is_searching;

        let groups_to_render = select_display_groups(
            self.filtered_bindings(cx),
            show_picker,
            self.selected_context_id.as_deref(),
        );

        let has_customizations = self.has_customizations(cx);
        let entity_id = cx.entity_id();
        let border_color = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let weak = cx.weak_entity();
        let reset_label = if self.context_id.is_some() {
            "Reset Context"
        } else {
            "Reset All"
        };

        let mut root = v_flex().w_full().gap_3();
        if is_standalone {
            root = root.h_full().min_h_0();
        }

        if is_standalone {
            let mut toolbar = h_flex().w_full().gap_2().items_center().justify_between();
            if show_search {
                toolbar = toolbar.child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.search_input)
                            .role(Role::SearchInput)
                            .aria_label("Search shortcuts")
                            .small()
                            .cleanable(true),
                    ),
                );
            } else {
                toolbar = toolbar.child(div().flex_1());
            }
            toolbar = toolbar.child(
                Button::new(("shortcutkit-reset-all", entity_id))
                    .small()
                    .ghost()
                    .disabled(!has_customizations)
                    .label(reset_label)
                    .on_click(move |_, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.open_reset_all_dialog(window, cx);
                        });
                    }),
            );
            root = root.child(toolbar);
        }

        if show_picker {
            root = root.child(self.context_picker.clone());
        }

        let mut list = v_flex()
            .id(("shortcutkit-bindings-list", entity_id))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_4();

        if groups_to_render.is_empty() {
            let empty_text = if is_searching {
                "No shortcuts match your search."
            } else {
                "No shortcuts configured."
            };
            list = list.child(
                div()
                    .id(("shortcutkit-bindings-empty", entity_id))
                    .role(Role::Status)
                    .aria_label(empty_text)
                    .py_6()
                    .text_sm()
                    .text_color(muted)
                    .child(empty_text),
            );
        } else {
            for (group_idx, group) in groups_to_render.into_iter().enumerate() {
                let mut section = v_flex().w_full().gap_1();
                if self.context_id.is_none() && !show_picker {
                    let heading_id = ElementId::Name(SharedString::from(format!(
                        "shortcutkit-group-heading-{entity_id:?}-{group_idx}"
                    )));
                    let heading_label: SharedString = group.display_name.into();
                    section = section.child(
                        div()
                            .id(heading_id)
                            .role(Role::Heading)
                            .aria_level(3)
                            .aria_label(heading_label.clone())
                            .px_2()
                            .pb_1()
                            .border_b_1()
                            .border_color(border_color)
                            .text_xs()
                            .text_color(fg)
                            .child(heading_label),
                    );
                }
                for entry in group.entries {
                    let action_ref = ActionRef::new(entry.context_id, entry.action_id);
                    if let Some(row) = self.rows.get(&action_ref) {
                        section = section.child(row.clone());
                    }
                }
                list = list.child(section);
            }
        }

        root.child(list)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use shortcutkit_core::context::ContextSpec;
    use shortcutkit_core::define_actions;
    use shortcutkit_core::registry::ShortcutRegistry;

    use super::*;

    define_actions! {
        enum CanvasTestAction {
            Palette {
                id: "palette",
                display_name: "Open Palette",
                defaults: ["cmd+k"],
                search_keywords: ["command"],
            },
            Rect {
                id: "rect",
                display_name: "Rectangle Tool",
                defaults: ["r"],
                search_keywords: ["shape"],
            },
            Duplicate {
                id: "dup",
                display_name: "Duplicate",
                defaults: ["r"],
            },
        }
    }

    define_actions! {
        enum GlobalTestAction {
            Summon {
                id: "summon",
                display_name: "Summon",
                defaults: ["ctrl+opt+space"],
            },
        }
    }

    define_actions! {
        enum HiddenTestAction {
            Secret {
                id: "secret",
                display_name: "Secret",
                defaults: ["h"],
            },
        }
    }

    fn test_registry() -> GpuiShortcutRegistry {
        let core = ShortcutRegistry::new(
            vec![
                ContextSpec::local::<CanvasTestAction>("canvas")
                    .display_name("Canvas")
                    .build(),
                ContextSpec::global::<GlobalTestAction>("global")
                    .display_name("Global")
                    .build(),
                ContextSpec::local::<HiddenTestAction>("hidden")
                    .display_name("Hidden")
                    .include_in_settings(false)
                    .build(),
            ],
            Vec::<BTreeSet<String>>::new(),
        )
        .unwrap();
        GpuiShortcutRegistry::new(core)
    }

    #[test]
    fn visible_groups_hides_non_settings_contexts_unless_scoped() {
        let reg = test_registry();
        let all: Vec<String> = visible_groups(&reg, None)
            .into_iter()
            .map(|g| g.context_id)
            .collect();
        assert_eq!(all, vec!["canvas", "global"]);

        let scoped: Vec<String> = visible_groups(&reg, Some("hidden"))
            .into_iter()
            .map(|g| g.context_id)
            .collect();
        assert_eq!(scoped, vec!["hidden"]);
    }

    #[test]
    fn picker_selection_and_search_filtering_work_together() {
        let reg = test_registry();
        let groups = visible_groups(&reg, None);
        let picker_items = build_picker_items(&groups);
        assert_eq!(picker_items.len(), 2);
        assert_eq!(picker_items[0].context_id, "canvas");
        assert_eq!(
            picker_items[0].highest_severity,
            Some(ConflictSeverity::Error)
        );
        assert_eq!(picker_items[1].context_id, "global");
        assert_eq!(picker_items[1].highest_severity, None);

        let bindings = KeyBindings { groups };
        let picker_global = select_display_groups(bindings.clone(), true, Some("global"));
        assert_eq!(picker_global.len(), 1);
        assert_eq!(picker_global[0].context_id, "global");

        let searched = select_display_groups(bindings.filter("shape"), false, Some("global"));
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].context_id, "canvas");
        assert_eq!(searched[0].entries.len(), 1);
        assert_eq!(searched[0].entries[0].action_id, "rect");
    }
}
