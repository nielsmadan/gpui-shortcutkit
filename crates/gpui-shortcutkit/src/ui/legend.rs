use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, ElementId, Entity, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, Role, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Window, accesskit::Orientation, div, prelude::FluentBuilder as _, px,
};
use gpui_component::tooltip::Tooltip;
use gpui_component::{ActiveTheme, h_flex, v_flex};
use shortcutkit_core::headless::{KeyBindings, KeyBindingsEntry, KeyBindingsGroup};
use shortcutkit_core::shortcut::{Platform, Shortcut};

use crate::registry::{GpuiShortcutRegistry, RegistryEvent};
use crate::ui::shortcut_kbd_elements;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LegendStyle {
    #[default]
    Panel,
    Sheet,
    Embedded,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LegendColumns {
    Single,
    Fixed(usize),
    Auto { min_width: f32 },
}

impl Default for LegendColumns {
    fn default() -> Self {
        Self::Auto { min_width: 150.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LegendSize {
    #[default]
    Small,
    Medium,
    Large,
    ExtraLarge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LegendMetrics {
    pub entry_font: f32,
    pub header_font: f32,
    pub row_spacing: f32,
    pub column_spacing: f32,
    pub header_to_rows: f32,
    pub section_spacing: f32,
    pub shortcut_width: f32,
    pub label_width: f32,
    pub gutter: f32,
}

impl LegendSize {
    pub(crate) fn metrics(self) -> LegendMetrics {
        match self {
            Self::Small => LegendMetrics {
                entry_font: 10.0,
                header_font: 9.0,
                row_spacing: 2.0,
                column_spacing: 12.0,
                header_to_rows: 5.0,
                section_spacing: 16.0,
                shortcut_width: 44.0,
                label_width: 110.0,
                gutter: 4.0,
            },
            Self::Medium => LegendMetrics {
                entry_font: 12.0,
                header_font: 11.0,
                row_spacing: 4.0,
                column_spacing: 14.0,
                header_to_rows: 6.0,
                section_spacing: 19.0,
                shortcut_width: 52.0,
                label_width: 130.0,
                gutter: 5.0,
            },
            Self::Large => LegendMetrics {
                entry_font: 14.0,
                header_font: 12.0,
                row_spacing: 7.0,
                column_spacing: 16.0,
                header_to_rows: 7.0,
                section_spacing: 22.0,
                shortcut_width: 60.0,
                label_width: 150.0,
                gutter: 6.0,
            },
            Self::ExtraLarge => LegendMetrics {
                entry_font: 17.0,
                header_font: 14.0,
                row_spacing: 9.0,
                column_spacing: 20.0,
                header_to_rows: 9.0,
                section_spacing: 27.0,
                shortcut_width: 72.0,
                label_width: 180.0,
                gutter: 8.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LegendEntryLayout {
    #[default]
    ShortcutLeading,
    LabelLeading,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LegendLabelWidth {
    #[default]
    Size,
    Flexible,
    Fixed(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LegendShortcutStyle {
    #[default]
    Compact,
    Text,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegendAppearance {
    pub label_font_size: Option<f32>,
    pub shortcut_font_size: Option<f32>,
    pub header_font_size: Option<f32>,
    pub shortcut_color: Option<Hsla>,
    pub label_color: Option<Hsla>,
    pub header_color: Option<Hsla>,
}

impl LegendAppearance {
    fn sanitized_size(size: Option<f32>, fallback: f32) -> f32 {
        match size {
            Some(v) if v.is_finite() && v > 0.0 => v,
            _ => fallback,
        }
    }

    pub(crate) fn resolved_label_font_size(&self, default: f32) -> f32 {
        Self::sanitized_size(self.label_font_size, default)
    }

    pub(crate) fn resolved_shortcut_font_size(&self, default: f32) -> f32 {
        Self::sanitized_size(self.shortcut_font_size, default)
    }

    pub(crate) fn resolved_header_font_size(&self, default: f32) -> f32 {
        Self::sanitized_size(self.header_font_size, default)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegendOptions {
    pub columns: LegendColumns,
    pub entry_layout: LegendEntryLayout,
    pub size: LegendSize,
    pub compact: bool,
    pub shows_header_divider: bool,
    pub shortcut_style: LegendShortcutStyle,
    pub label_width: LegendLabelWidth,
    pub appearance: LegendAppearance,
}

impl Default for LegendOptions {
    fn default() -> Self {
        Self {
            columns: LegendColumns::default(),
            entry_layout: LegendEntryLayout::default(),
            size: LegendSize::default(),
            compact: false,
            shows_header_divider: true,
            shortcut_style: LegendShortcutStyle::default(),
            label_width: LegendLabelWidth::default(),
            appearance: LegendAppearance::default(),
        }
    }
}

impl LegendOptions {
    pub fn with_columns(mut self, columns: LegendColumns) -> Self {
        self.columns = columns;
        self
    }

    pub fn with_entry_layout(mut self, entry_layout: LegendEntryLayout) -> Self {
        self.entry_layout = entry_layout;
        self
    }

    pub fn with_size(mut self, size: LegendSize) -> Self {
        self.size = size;
        self
    }

    pub fn with_compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn with_shows_header_divider(mut self, shows_header_divider: bool) -> Self {
        self.shows_header_divider = shows_header_divider;
        self
    }

    pub fn with_shortcut_style(mut self, shortcut_style: LegendShortcutStyle) -> Self {
        self.shortcut_style = shortcut_style;
        self
    }

    pub fn with_label_width(mut self, label_width: LegendLabelWidth) -> Self {
        self.label_width = label_width;
        self
    }

    pub fn with_appearance(mut self, appearance: LegendAppearance) -> Self {
        self.appearance = appearance;
        self
    }

    pub fn cell_width(&self) -> f32 {
        let m = self.size.metrics();
        let (shortcut_w, label_w) = self.column_widths();
        match self.effective_label_width() {
            LegendLabelWidth::Size | LegendLabelWidth::Flexible => shortcut_w + m.gutter + label_w,
            LegendLabelWidth::Fixed(w) => shortcut_w + m.gutter + w.max(0.0),
        }
    }

    pub(crate) fn column_widths(&self) -> (f32, f32) {
        let m = self.size.metrics();
        let shortcut_size = self.appearance.resolved_shortcut_font_size(m.entry_font);
        let label_size = self.appearance.resolved_label_font_size(m.entry_font);
        let scale = (shortcut_size.max(label_size) / m.entry_font).max(1.0);
        (m.shortcut_width * scale, m.label_width * scale)
    }

    pub(crate) fn effective_label_width(&self) -> LegendLabelWidth {
        if !matches!(self.label_width, LegendLabelWidth::Size) {
            return self.label_width;
        }
        match self.columns {
            LegendColumns::Single | LegendColumns::Fixed(_) => LegendLabelWidth::Flexible,
            LegendColumns::Auto { .. } => LegendLabelWidth::Size,
        }
    }
}

pub fn filter_legend_bindings(
    bindings: &KeyBindings,
    context_ids: Option<&HashSet<String>>,
    is_included: Option<&LegendEntryFilter>,
) -> KeyBindings {
    let bound = bindings.bound_only();
    let groups = bound
        .groups
        .into_iter()
        .filter(|group| {
            context_ids
                .as_ref()
                .is_none_or(|ids| ids.contains(&group.context_id))
        })
        .filter_map(|group| {
            let entries: Vec<KeyBindingsEntry> = match is_included {
                Some(predicate) => group
                    .entries
                    .into_iter()
                    .filter(|entry| predicate(entry))
                    .collect(),
                None => group.entries,
            };
            (!entries.is_empty()).then_some(KeyBindingsGroup {
                context_id: group.context_id,
                display_name: group.display_name,
                include_in_settings: group.include_in_settings,
                entries,
            })
        })
        .collect();
    KeyBindings { groups }
}

pub type LegendEntryFilter = dyn Fn(&KeyBindingsEntry) -> bool;
pub type LegendEntryLabel = dyn Fn(&KeyBindingsEntry) -> Option<String>;

pub fn resolved_entry_label<'a>(
    entry: &'a KeyBindingsEntry,
    label: Option<&LegendEntryLabel>,
) -> Cow<'a, str> {
    if let Some(label_fn) = label
        && let Some(custom) = label_fn(entry)
    {
        return Cow::Owned(custom);
    }
    Cow::Borrowed(entry.display_name.as_str())
}

type EntryPredicate = Rc<dyn Fn(&KeyBindingsEntry) -> bool>;
type EntryLabelFn = Rc<dyn Fn(&KeyBindingsEntry) -> Option<String>>;

enum LegendBacking {
    Snapshot(KeyBindings),
    Live {
        registry: Entity<GpuiShortcutRegistry>,
        context_ids: Option<HashSet<String>>,
    },
}

pub struct KeyBindingsLegendView {
    backing: LegendBacking,
    style: LegendStyle,
    options: LegendOptions,
    platform: Platform,
    is_included: Option<EntryPredicate>,
    label: Option<EntryLabelFn>,
    _subscriptions: Vec<Subscription>,
}

impl KeyBindingsLegendView {
    pub fn from_snapshot(
        bindings: KeyBindings,
        style: LegendStyle,
        options: LegendOptions,
    ) -> Self {
        Self {
            backing: LegendBacking::Snapshot(bindings),
            style,
            options,
            platform: Platform::current(),
            is_included: None,
            label: None,
            _subscriptions: Vec::new(),
        }
    }

    pub fn live(
        registry: Entity<GpuiShortcutRegistry>,
        style: LegendStyle,
        context_ids: Option<HashSet<String>>,
        options: LegendOptions,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub = cx.subscribe(&registry, |_, _, event: &RegistryEvent, cx| {
            if matches!(
                event,
                RegistryEvent::BindingsChanged | RegistryEvent::ActivationChanged { .. }
            ) {
                cx.notify();
            }
        });
        Self {
            backing: LegendBacking::Live {
                registry,
                context_ids,
            },
            style,
            options,
            platform: Platform::current(),
            is_included: None,
            label: None,
            _subscriptions: vec![sub],
        }
    }

    pub fn with_filter(
        mut self,
        is_included: impl Fn(&KeyBindingsEntry) -> bool + 'static,
    ) -> Self {
        self.is_included = Some(Rc::new(is_included));
        self
    }

    pub fn with_label(
        mut self,
        label: impl Fn(&KeyBindingsEntry) -> Option<String> + 'static,
    ) -> Self {
        self.label = Some(Rc::new(label));
        self
    }

    pub fn with_platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    pub fn set_options(&mut self, options: LegendOptions, cx: &mut Context<Self>) {
        self.options = options;
        cx.notify();
    }

    pub fn set_style(&mut self, style: LegendStyle, cx: &mut Context<Self>) {
        self.style = style;
        cx.notify();
    }

    pub fn options(&self) -> &LegendOptions {
        &self.options
    }

    pub fn style(&self) -> LegendStyle {
        self.style
    }

    pub fn resolved_bindings(&self, window: &Window, cx: &App) -> KeyBindings {
        let predicate = self.is_included.as_deref();
        match &self.backing {
            LegendBacking::Snapshot(bindings) => filter_legend_bindings(bindings, None, predicate),
            LegendBacking::Live {
                registry,
                context_ids,
            } => {
                let reg = registry.read(cx);
                match context_ids {
                    Some(ids) => filter_legend_bindings(reg.key_bindings(), Some(ids), predicate),
                    None => {
                        let active = reg.active_bindings(window.window_handle().window_id());
                        filter_legend_bindings(&active, None, predicate)
                    }
                }
            }
        }
    }

    fn render_shortcut(
        &self,
        shortcut: &Shortcut,
        shortcut_font_size: f32,
        shortcut_color: Hsla,
        cx: &App,
    ) -> AnyElement {
        match self.options.shortcut_style {
            LegendShortcutStyle::Compact => {
                let items = shortcut_kbd_elements(shortcut, self.platform);
                let muted = cx.theme().muted_foreground;
                let mut row = div().flex().flex_row().items_center().gap_0p5();
                for (idx, item) in items.into_iter().enumerate() {
                    if idx > 0 {
                        row = row.child(
                            div()
                                .text_size(px(shortcut_font_size))
                                .text_color(muted)
                                .child("then"),
                        );
                    }
                    row = row.child(item);
                }
                row.into_any_element()
            }
            LegendShortcutStyle::Text => div()
                .font_family(cx.theme().mono_font_family.clone())
                .text_size(px(shortcut_font_size))
                .text_color(shortcut_color)
                .whitespace_nowrap()
                .child(shortcut.display_string(self.platform))
                .into_any_element(),
        }
    }

    fn render_entry_cell(
        &self,
        entry: &KeyBindingsEntry,
        inline: bool,
        cell_index: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let m = self.options.size.metrics();
        let (shortcut_w, label_w) = self.options.column_widths();
        let shortcut_font_size = self
            .options
            .appearance
            .resolved_shortcut_font_size(m.entry_font);
        let label_font_size = self
            .options
            .appearance
            .resolved_label_font_size(m.entry_font);
        let shortcut_color = self
            .options
            .appearance
            .shortcut_color
            .unwrap_or(cx.theme().foreground);
        let label_color = self
            .options
            .appearance
            .label_color
            .unwrap_or(cx.theme().muted_foreground);

        let shortcut_text: Option<String> = entry
            .effective_shortcuts
            .first()
            .map(|primary| primary.display_string(self.platform));
        let shortcut_el = match entry.effective_shortcuts.first() {
            Some(primary) => self.render_shortcut(primary, shortcut_font_size, shortcut_color, cx),
            None => div().into_any_element(),
        };
        let label_text: SharedString = resolved_entry_label(entry, self.label.as_deref())
            .into_owned()
            .into();
        let accessible_label: SharedString = match &shortcut_text {
            Some(shortcut) => format!("{label_text}: {shortcut}").into(),
            None => label_text.clone(),
        };
        let description_text: Option<SharedString> = entry
            .description
            .as_ref()
            .filter(|desc| !desc.trim().is_empty())
            .cloned()
            .map(SharedString::from);
        let tooltip_text: Option<SharedString> = description_text
            .as_ref()
            .map(|desc| SharedString::from(format!("{label_text} — {desc}")));

        let entity_id = cx.entity_id();
        let cell_id = ElementId::Name(SharedString::from(format!(
            "shortcutkit-legend-cell-{entity_id:?}-{cell_index}"
        )));

        if inline {
            let shortcut_slot = div().flex_shrink_0().child(shortcut_el);
            let label_slot = div()
                .text_size(px(label_font_size))
                .text_color(label_color)
                .whitespace_nowrap()
                .truncate()
                .child(label_text);
            let mut row = h_flex()
                .id(cell_id)
                .role(Role::ListItem)
                .aria_label(accessible_label)
                .when_some(shortcut_text, |el, shortcut| el.aria_keyshortcuts(shortcut))
                .when_some(description_text, |el, desc| el.aria_description(desc))
                .items_center()
                .gap(px(6.0));
            row = match self.options.entry_layout {
                LegendEntryLayout::ShortcutLeading => row.child(shortcut_slot).child(label_slot),
                LegendEntryLayout::LabelLeading => row.child(label_slot).child(shortcut_slot),
            };
            if let Some(tip) = tooltip_text {
                row = row.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
            }
            return row.into_any_element();
        }

        let shortcut_slot = div()
            .min_w(px(shortcut_w))
            .flex_shrink_0()
            .flex()
            .justify_end()
            .child(shortcut_el);

        let label_slot = div()
            .text_size(px(label_font_size))
            .text_color(label_color)
            .truncate()
            .min_w_0()
            .map(|el| match self.options.effective_label_width() {
                LegendLabelWidth::Size => el.w(px(label_w)),
                LegendLabelWidth::Flexible => el.flex_1(),
                LegendLabelWidth::Fixed(w) => el.w(px(w.max(0.0))),
            })
            .child(label_text);

        let mut row = h_flex()
            .id(cell_id)
            .role(Role::ListItem)
            .aria_label(accessible_label)
            .when_some(shortcut_text, |el, shortcut| el.aria_keyshortcuts(shortcut))
            .when_some(description_text, |el, desc| el.aria_description(desc))
            .items_center()
            .gap(px(m.gutter))
            .min_w_0();
        row = match self.options.entry_layout {
            LegendEntryLayout::ShortcutLeading => row.child(shortcut_slot).child(label_slot),
            LegendEntryLayout::LabelLeading => row.child(label_slot).child(shortcut_slot),
        };
        if let Some(tip) = tooltip_text {
            row = row.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx));
        }
        row.into_any_element()
    }

    fn render_content(&self, bindings: &KeyBindings, cx: &Context<Self>) -> AnyElement {
        let m = self.options.size.metrics();
        let entity_id = cx.entity_id();
        if self.options.compact {
            let mut strip = div()
                .id(("shortcutkit-legend-list", entity_id))
                .role(Role::List)
                .aria_label("Keyboard shortcuts")
                .aria_orientation(Orientation::Horizontal)
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_x(px(m.column_spacing))
                .gap_y(px(m.row_spacing));
            let mut idx = 0usize;
            for group in &bindings.groups {
                for entry in &group.entries {
                    strip = strip.child(self.render_entry_cell(entry, true, idx, cx));
                    idx += 1;
                }
            }
            return strip.into_any_element();
        }

        let header_font_size = self
            .options
            .appearance
            .resolved_header_font_size(m.header_font);
        let header_color = self
            .options
            .appearance
            .header_color
            .unwrap_or(cx.theme().muted_foreground);
        let border_color = cx.theme().border;
        let min_cell_w = self.options.cell_width();

        let mut sections = v_flex().w_full().gap(px(m.section_spacing));
        let mut cell_idx = 0usize;

        for (group_idx, group) in bindings.groups.iter().enumerate() {
            let header_id = ElementId::Name(SharedString::from(format!(
                "shortcutkit-legend-header-{entity_id:?}-{group_idx}"
            )));
            let list_id = ElementId::Name(SharedString::from(format!(
                "shortcutkit-legend-list-{entity_id:?}-{group_idx}"
            )));
            let group_id = ElementId::Name(SharedString::from(format!(
                "shortcutkit-legend-group-{entity_id:?}-{group_idx}"
            )));
            let group_label: SharedString = group.display_name.clone().into();
            let header = v_flex()
                .w_full()
                .gap(px(3.0))
                .child(
                    div()
                        .id(header_id)
                        .role(Role::Heading)
                        .aria_level(3)
                        .aria_label(group_label.clone())
                        .text_size(px(header_font_size))
                        .text_color(header_color)
                        .child(group.display_name.to_uppercase()),
                )
                .when(self.options.shows_header_divider, |el| {
                    el.child(div().w_full().border_b_1().border_color(border_color))
                });

            let body: AnyElement = match self.options.columns {
                LegendColumns::Single => {
                    let mut col = v_flex()
                        .id(list_id)
                        .role(Role::List)
                        .aria_label(group_label.clone())
                        .w_full()
                        .gap(px(m.row_spacing));
                    for entry in &group.entries {
                        col = col.child(self.render_entry_cell(entry, false, cell_idx, cx));
                        cell_idx += 1;
                    }
                    col.into_any_element()
                }
                LegendColumns::Fixed(count) => {
                    let cols = count.clamp(1, u16::MAX as usize) as u16;
                    let mut grid = div()
                        .id(list_id)
                        .role(Role::List)
                        .aria_label(group_label.clone())
                        .w_full()
                        .grid()
                        .grid_cols(cols)
                        .gap_x(px(m.column_spacing))
                        .gap_y(px(m.row_spacing));
                    for entry in &group.entries {
                        grid = grid.child(self.render_entry_cell(entry, false, cell_idx, cx));
                        cell_idx += 1;
                    }
                    grid.into_any_element()
                }
                LegendColumns::Auto { min_width } => {
                    let target_w = min_width.max(min_cell_w);
                    let mut flow = div()
                        .id(list_id)
                        .role(Role::List)
                        .aria_label(group_label.clone())
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap_x(px(m.column_spacing))
                        .gap_y(px(m.row_spacing));
                    for entry in &group.entries {
                        flow = flow.child(
                            div()
                                .min_w(px(target_w))
                                .child(self.render_entry_cell(entry, false, cell_idx, cx)),
                        );
                        cell_idx += 1;
                    }
                    flow.into_any_element()
                }
            };

            sections = sections.child(
                v_flex()
                    .id(group_id)
                    .role(Role::Group)
                    .aria_label(group_label)
                    .w_full()
                    .gap(px(m.header_to_rows))
                    .child(header)
                    .child(body),
            );
        }

        sections.into_any_element()
    }
}

impl Render for KeyBindingsLegendView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bindings = self.resolved_bindings(window, cx);
        let content = self.render_content(&bindings, cx);
        let entity_id = cx.entity_id();

        match self.style {
            LegendStyle::Panel => div()
                .id(("shortcutkit-legend-panel", entity_id))
                .role(Role::Region)
                .aria_label("Keyboard shortcuts")
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .shadow_md()
                .child(content)
                .into_any_element(),
            LegendStyle::Sheet => div()
                .id(("shortcutkit-legend-sheet", entity_id))
                .role(Role::Region)
                .aria_label("Keyboard shortcuts")
                .size_full()
                .overflow_y_scroll()
                .p_4()
                .child(content)
                .into_any_element(),
            LegendStyle::Embedded => div()
                .id(("shortcutkit-legend-embedded", entity_id))
                .role(Role::Region)
                .aria_label("Keyboard shortcuts")
                .w_full()
                .child(content)
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use shortcutkit_core::shortcut::ShortcutKind;

    use super::*;

    fn sample_bindings() -> KeyBindings {
        let cmd_k = Shortcut::parse_ascii_for("cmd+k", Platform::MacOs).unwrap();
        let cmd_n = Shortcut::parse_ascii_for("cmd+n", Platform::MacOs).unwrap();
        let r_key = Shortcut::parse_ascii_for("r", Platform::MacOs).unwrap();
        KeyBindings {
            groups: vec![
                KeyBindingsGroup {
                    context_id: "app".to_string(),
                    display_name: "App".to_string(),
                    include_in_settings: true,
                    entries: vec![
                        KeyBindingsEntry {
                            context_id: "app".to_string(),
                            action_id: "palette".to_string(),
                            display_name: "Open Palette".to_string(),
                            description: Some("Search all commands".to_string()),
                            kind: ShortcutKind::Discrete,
                            effective_shortcuts: vec![cmd_k],
                            is_customized: false,
                            conflicts: Vec::new(),
                            include_in_palette: true,
                            search_keywords: Vec::new(),
                        },
                        KeyBindingsEntry {
                            context_id: "app".to_string(),
                            action_id: "unbound".to_string(),
                            display_name: "Unbound Action".to_string(),
                            description: None,
                            kind: ShortcutKind::Discrete,
                            effective_shortcuts: Vec::new(),
                            is_customized: false,
                            conflicts: Vec::new(),
                            include_in_palette: true,
                            search_keywords: Vec::new(),
                        },
                        KeyBindingsEntry {
                            context_id: "app".to_string(),
                            action_id: "new".to_string(),
                            display_name: "New Document".to_string(),
                            description: None,
                            kind: ShortcutKind::Discrete,
                            effective_shortcuts: vec![cmd_n],
                            is_customized: false,
                            conflicts: Vec::new(),
                            include_in_palette: true,
                            search_keywords: Vec::new(),
                        },
                    ],
                },
                KeyBindingsGroup {
                    context_id: "canvas".to_string(),
                    display_name: "Canvas".to_string(),
                    include_in_settings: true,
                    entries: vec![KeyBindingsEntry {
                        context_id: "canvas".to_string(),
                        action_id: "rect".to_string(),
                        display_name: "Rectangle".to_string(),
                        description: None,
                        kind: ShortcutKind::Discrete,
                        effective_shortcuts: vec![r_key],
                        is_customized: false,
                        conflicts: Vec::new(),
                        include_in_palette: true,
                        search_keywords: Vec::new(),
                    }],
                },
            ],
        }
    }

    #[test]
    fn filter_legend_bindings_omits_unbound_and_applies_context_and_predicate() {
        let bindings = sample_bindings();

        let bound = filter_legend_bindings(&bindings, None, None);
        assert_eq!(bound.groups.len(), 2);
        assert_eq!(bound.groups[0].entries.len(), 2);
        assert!(
            bound.groups[0]
                .entries
                .iter()
                .all(|e| e.action_id != "unbound")
        );

        let only_app: HashSet<String> = ["app".to_string()].into_iter().collect();
        let filtered_ctx = filter_legend_bindings(&bindings, Some(&only_app), None);
        assert_eq!(filtered_ctx.groups.len(), 1);
        assert_eq!(filtered_ctx.groups[0].context_id, "app");

        let predicate = |entry: &KeyBindingsEntry| entry.action_id == "palette";
        let filtered_pred = filter_legend_bindings(&bindings, None, Some(&predicate));
        assert_eq!(filtered_pred.groups.len(), 1);
        assert_eq!(filtered_pred.groups[0].entries.len(), 1);
        assert_eq!(filtered_pred.groups[0].entries[0].action_id, "palette");
    }

    #[test]
    fn resolved_entry_label_uses_override_when_some_and_falls_back_to_display_name() {
        let bindings = sample_bindings();
        let palette = &bindings.groups[0].entries[0];
        let new_doc = &bindings.groups[0].entries[2];

        let label_fn = |entry: &KeyBindingsEntry| {
            (entry.action_id == "palette").then(|| "Command Palette".to_string())
        };

        assert_eq!(
            resolved_entry_label(palette, Some(&label_fn)),
            "Command Palette"
        );
        assert_eq!(
            resolved_entry_label(new_doc, Some(&label_fn)),
            "New Document"
        );
        assert_eq!(resolved_entry_label(palette, None), "Open Palette");
    }

    #[test]
    fn legend_options_cell_width_scales_with_size_and_fixed_label_width() {
        let small = LegendOptions::default();
        let large = LegendOptions::default().with_size(LegendSize::Large);
        assert!(large.cell_width() > small.cell_width());

        let fixed_label = LegendOptions::default().with_label_width(LegendLabelWidth::Fixed(200.0));
        assert!(fixed_label.cell_width() > small.cell_width());

        let invalid_font = LegendAppearance {
            label_font_size: Some(f32::NAN),
            shortcut_font_size: Some(-4.0),
            header_font_size: Some(0.0),
            ..LegendAppearance::default()
        };
        assert_eq!(invalid_font.resolved_label_font_size(10.0), 10.0);
        assert_eq!(invalid_font.resolved_shortcut_font_size(10.0), 10.0);
        assert_eq!(invalid_font.resolved_header_font_size(9.0), 9.0);
    }
}
