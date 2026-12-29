use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, Global,
    HighlightStyle, InteractiveElement, IntoElement, KeyBinding, NoAction, ParentElement, Render,
    Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Window, WindowId, div, prelude::FluentBuilder as _, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{ActiveTheme, Icon, IconName, h_flex, v_flex};
use shortcutkit_core::headless::CommandId;
use shortcutkit_core::shortcut::{Platform, Shortcut};

use crate::commands::GpuiScoredCommand;
use crate::commands::appearance::{CommandPaletteAppearance, CommandShortcutStyle};
use crate::commands::palette::{CommandPalette, PaletteEvent};
use crate::commands::session::{
    CommandKeyAction, CommandPresentationSession, EscapeOutcome, decode_command_key,
};
use crate::kbd::shortcut_kbd_elements;
use crate::ownership::WindowKeyboardOwnership;

const COMMAND_PALETTE_KEY_CONTEXT: &str = "__gpui_shortcutkit_command_palette";

struct CommandPaletteKeyBindingsInstalled;
impl Global for CommandPaletteKeyBindingsInstalled {}

fn ensure_palette_keybindings(cx: &mut App) {
    if cx.has_global::<CommandPaletteKeyBindingsInstalled>() {
        return;
    }
    cx.set_global(CommandPaletteKeyBindingsInstalled);
    let palette_ctx = COMMAND_PALETTE_KEY_CONTEXT;
    let input_ctx = format!("{COMMAND_PALETTE_KEY_CONTEXT} > Input");
    let keys = [
        "up", "down", "ctrl-j", "ctrl-k", "cmd-up", "cmd-down", "enter", "escape",
    ];
    let mut bindings = Vec::with_capacity(keys.len() * 2);
    for key in keys {
        bindings.push(KeyBinding::new(key, NoAction, Some(palette_ctx)));
        bindings.push(KeyBinding::new(key, NoAction, Some(input_ctx.as_str())));
    }
    cx.bind_keys(bindings);
}

pub(crate) type DismissHandler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPaletteEvent {
    Dismissed,
}

impl EventEmitter<CommandPaletteEvent> for CommandPaletteView {}

pub struct CommandPaletteView {
    palette: Entity<CommandPalette>,
    session: CommandPresentationSession,
    search_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    appearance: CommandPaletteAppearance,
    platform: Platform,
    ownership_guard: Option<WindowKeyboardOwnership>,
    dismiss_handler: Option<DismissHandler>,
    _subscriptions: Vec<Subscription>,
}

impl CommandPaletteView {
    pub fn new(
        palette: Entity<CommandPalette>,
        appearance: CommandPaletteAppearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let target_window_id = window.window_handle().window_id();
        Self::new_inner(palette, target_window_id, appearance, true, window, cx)
    }

    pub(crate) fn new_unfocused(
        palette: Entity<CommandPalette>,
        appearance: CommandPaletteAppearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let target_window_id = window.window_handle().window_id();
        Self::new_inner(palette, target_window_id, appearance, false, window, cx)
    }

    pub fn new_for_window(
        palette: Entity<CommandPalette>,
        target_window_id: WindowId,
        appearance: CommandPaletteAppearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_inner(palette, target_window_id, appearance, true, window, cx)
    }

    fn new_inner(
        palette: Entity<CommandPalette>,
        target_window_id: WindowId,
        appearance: CommandPaletteAppearance,
        focus_immediately: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        ensure_palette_keybindings(cx);

        let host_window_id = window.window_handle().window_id();
        let registry = palette.read(cx).registry().clone();
        let ownership_guard = registry.update(cx, |reg, cx| {
            reg.acquire_keyboard_ownership(host_window_id, cx)
        });

        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command…"));
        if focus_immediately {
            search_input.update(cx, |input, cx| input.focus(window, cx));
        }

        let mut session = CommandPresentationSession::new(palette.clone(), target_window_id);
        session.begin(cx);

        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                if this.session.update_query(query, cx) {
                    this.scroll_handle.scroll_to_item(0);
                    cx.notify();
                }
            }
        });
        let palette_sub = cx.subscribe(&palette, |this, _, event: &PaletteEvent, cx| {
            if matches!(event, PaletteEvent::CommandsChanged) && this.session.is_active() {
                this.session.refresh(false, cx);
                cx.notify();
            }
        });
        let release_sub = cx.on_release(|this, cx| {
            this.release_ownership(cx);
        });

        Self {
            palette,
            session,
            search_input,
            scroll_handle: ScrollHandle::new(),
            appearance,
            platform: Platform::current(),
            ownership_guard: Some(ownership_guard),
            dismiss_handler: None,
            _subscriptions: vec![search_sub, palette_sub, release_sub],
        }
    }

    pub fn palette(&self) -> &Entity<CommandPalette> {
        &self.palette
    }

    pub fn session(&self) -> &CommandPresentationSession {
        &self.session
    }

    pub fn session_mut(&mut self) -> &mut CommandPresentationSession {
        &mut self.session
    }

    pub fn search_input(&self) -> &Entity<InputState> {
        &self.search_input
    }

    pub fn appearance(&self) -> &CommandPaletteAppearance {
        &self.appearance
    }

    pub fn set_appearance(&mut self, appearance: CommandPaletteAppearance, cx: &mut Context<Self>) {
        if self.appearance != appearance {
            self.appearance = appearance;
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

    pub fn has_ownership(&self) -> bool {
        self.ownership_guard
            .as_ref()
            .is_some_and(WindowKeyboardOwnership::is_active)
    }

    pub fn release_ownership(&mut self, cx: &mut App) {
        if let Some(guard) = self.ownership_guard.take() {
            guard.release(cx);
        }
    }

    pub fn set_query(
        &mut self,
        query: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = query.into();
        if self.session.update_query(query.clone(), cx) {
            self.search_input.update(cx, |input, cx| {
                input.set_value(query, window, cx);
            });
            self.scroll_handle.scroll_to_item(0);
            cx.notify();
        }
    }

    pub fn reset_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.session.begin(cx);
        self.search_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        self.scroll_handle.scroll_to_item(0);
        cx.notify();
    }

    pub(crate) fn set_dismiss_handler(&mut self, handler: DismissHandler) {
        self.dismiss_handler = Some(handler);
    }

    pub(crate) fn retain_subscription(&mut self, subscription: Subscription) {
        self._subscriptions.push(subscription);
    }

    pub fn execute_selected_on(entity: &Entity<Self>, window: &mut Window, cx: &mut App) -> bool {
        Self::execute_prepared(entity, None, window, cx)
    }

    pub fn execute_id_on(
        entity: &Entity<Self>,
        id: &CommandId,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        Self::execute_prepared(entity, Some(id), window, cx)
    }

    fn execute_prepared(
        entity: &Entity<Self>,
        explicit_id: Option<&CommandId>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        // Two-phase: drop the view borrow before invoking arbitrary command closures or actions.
        let prepared = entity.update(cx, |this, cx| {
            let plan = match explicit_id {
                Some(id) => this.session.prepare_execute_id(id, cx),
                None => this.session.prepare_execute_selected(cx),
            };
            cx.notify();
            let registry = this.palette.read(cx).registry().clone();
            let target_window_id = this.session.window_id();
            plan.map(|plan| (plan, registry, target_window_id))
        });
        let Some((plan, registry, target_window_id)) = prepared else {
            return false;
        };

        let host_window_id = window.window_handle().window_id();
        if target_window_id != host_window_id
            && let Some(target_handle) = cx
                .windows()
                .into_iter()
                .find(|handle| handle.window_id() == target_window_id)
        {
            // Dismiss the popup first so dialogs and focus changes run on the target window.
            let dismiss_handler = entity.update(cx, |this, cx| {
                if this.session.finish_execute(plan.generation) {
                    this.release_ownership(cx);
                    cx.emit(CommandPaletteEvent::Dismissed);
                    cx.notify();
                    this.dismiss_handler.clone()
                } else {
                    None
                }
            });
            if let Some(handler) = dismiss_handler {
                handler(window, cx);
            }
            let _ = target_handle.update(cx, |_, target_window, cx| {
                plan.action.execute(&registry, target_window, cx);
            });
            return true;
        }

        plan.action.execute(&registry, window, cx);

        let dismiss_handler = entity.update(cx, |this, cx| {
            if this.session.finish_execute(plan.generation) {
                this.release_ownership(cx);
                cx.emit(CommandPaletteEvent::Dismissed);
                cx.notify();
                this.dismiss_handler.clone()
            } else {
                None
            }
        });
        if let Some(handler) = dismiss_handler {
            handler(window, cx);
        }
        true
    }

    fn handle_key_action(
        entity: &Entity<Self>,
        action: CommandKeyAction,
        window: &mut Window,
        cx: &mut App,
    ) {
        match action {
            CommandKeyAction::Navigate(nav) => {
                entity.update(cx, |this, cx| {
                    if this.session.move_selection(nav) {
                        if let Some(idx) = this.session.selected_index() {
                            this.scroll_handle.scroll_to_item(idx);
                        }
                        cx.notify();
                    }
                });
            }
            CommandKeyAction::Execute => {
                Self::execute_selected_on(entity, window, cx);
            }
            CommandKeyAction::Escape => {
                Self::dismiss_from_escape(entity, window, cx);
            }
            CommandKeyAction::Consume => {}
        }
    }

    fn dismiss_from_escape(entity: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (outcome, dismiss_handler) = entity.update(cx, |this, cx| {
            let outcome = this.session.handle_escape(cx);
            let handler = match outcome {
                EscapeOutcome::ClearedQuery => {
                    this.search_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    this.scroll_handle.scroll_to_item(0);
                    cx.notify();
                    None
                }
                EscapeOutcome::Dismiss => {
                    this.release_ownership(cx);
                    cx.emit(CommandPaletteEvent::Dismissed);
                    cx.notify();
                    this.dismiss_handler.clone()
                }
                EscapeOutcome::Ignored => None,
            };
            (outcome, handler)
        });
        if outcome == EscapeOutcome::Dismiss
            && let Some(handler) = dismiss_handler
        {
            handler(window, cx);
        }
    }

    fn render_shortcut(&self, shortcut: &Shortcut, cx: &App) -> AnyElement {
        let m = self.appearance.metrics();
        let shortcut_size = self.appearance.shortcut_font.resolved_size(m.shortcut_font);
        let shortcut_family = self.appearance.shortcut_font.resolved_family(
            &cx.theme().font_family,
            &cx.theme().mono_font_family,
            true,
        );
        let shortcut_weight = self.appearance.shortcut_font.resolved_weight();
        let secondary = self
            .appearance
            .secondary_text_color
            .unwrap_or(cx.theme().muted_foreground);

        match self.appearance.shortcut_style {
            Some(CommandShortcutStyle::Compact) => {
                let items = shortcut_kbd_elements(shortcut, self.platform);
                let mut row = div().flex().flex_row().items_center().gap_0p5();
                for (idx, item) in items.into_iter().enumerate() {
                    if idx > 0 {
                        row = row.child(
                            div()
                                .text_size(px(shortcut_size))
                                .text_color(secondary)
                                .child("then"),
                        );
                    }
                    row = row.child(item);
                }
                row.into_any_element()
            }
            Some(CommandShortcutStyle::Text) | None => div()
                .font_family(shortcut_family)
                .font_weight(shortcut_weight)
                .text_size(px(shortcut_size))
                .text_color(secondary)
                .whitespace_nowrap()
                .child(shortcut.display_string(self.platform))
                .into_any_element(),
        }
    }

    fn render_row(
        &self,
        index: usize,
        total: usize,
        item: &GpuiScoredCommand,
        entity_id: gpui::EntityId,
        cx: &Context<Self>,
    ) -> AnyElement {
        let m = self.appearance.metrics();
        let selected = self.session.selected_id() == Some(&item.command.id);
        let text_color = self.appearance.text_color.unwrap_or(cx.theme().foreground);
        let secondary_color = self
            .appearance
            .secondary_text_color
            .unwrap_or(cx.theme().muted_foreground);
        let selection_bg = self
            .appearance
            .selection_color
            .unwrap_or(cx.theme().list_active);

        let title_size = self.appearance.title_font.resolved_size(m.title_font);
        let title_family = self.appearance.title_font.resolved_family(
            &cx.theme().font_family,
            &cx.theme().mono_font_family,
            false,
        );
        let title_weight = self.appearance.title_font.resolved_weight();

        let subtitle_size = self.appearance.subtitle_font.resolved_size(m.subtitle_font);
        let subtitle_family = self.appearance.subtitle_font.resolved_family(
            &cx.theme().font_family,
            &cx.theme().mono_font_family,
            false,
        );
        let subtitle_weight = self.appearance.subtitle_font.resolved_weight();

        let ranges = char_indices_to_byte_ranges(&item.command.display_name, &item.name_indices);
        let highlight_style = HighlightStyle {
            color: Some(cx.theme().link),
            font_weight: Some(gpui::FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let title = if ranges.is_empty() {
            div()
                .font_family(title_family)
                .font_weight(title_weight)
                .text_size(px(title_size))
                .text_color(text_color)
                .truncate()
                .child(item.command.display_name.clone())
                .into_any_element()
        } else {
            div()
                .font_family(title_family)
                .font_weight(title_weight)
                .text_size(px(title_size))
                .text_color(text_color)
                .truncate()
                .child(
                    StyledText::new(item.command.display_name.clone())
                        .with_highlights(ranges.into_iter().map(|range| (range, highlight_style))),
                )
                .into_any_element()
        };

        let mut text_col = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(m.row_text_spacing))
            .child(title);
        if let Some(subtitle) = &item.command.subtitle {
            text_col = text_col.child(
                div()
                    .font_family(subtitle_family)
                    .font_weight(subtitle_weight)
                    .text_size(px(subtitle_size))
                    .text_color(secondary_color)
                    .truncate()
                    .child(subtitle.clone()),
            );
        }

        let cmd_id = item.command.id.clone();
        let weak = cx.weak_entity();
        let row_id = ElementId::Name(SharedString::from(format!(
            "shortcutkit-cmd-row-{entity_id:?}-{index}"
        )));
        let shortcut_label = item
            .command
            .shortcut
            .as_ref()
            .map(|shortcut| shortcut.display_string(self.platform));
        let subtitle_description = item
            .command
            .subtitle
            .as_ref()
            .filter(|subtitle| !subtitle.trim().is_empty())
            .cloned();

        h_flex()
            .id(row_id)
            .role(Role::ListBoxOption)
            .aria_label(item.command.display_name.clone())
            .when_some(subtitle_description, |el, subtitle| {
                el.aria_description(subtitle)
            })
            .when_some(shortcut_label, |el, shortcut| {
                el.aria_keyshortcuts(shortcut)
            })
            .aria_selected(selected)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(total)
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(m.row_content_spacing))
            .p(px(m.row_padding))
            .rounded(px(m.row_corner_radius))
            .when(selected, |el| el.bg(selection_bg))
            .when(!selected, |el| {
                el.hover(|el| el.bg(cx.theme().secondary.opacity(0.5)))
            })
            .on_click(move |_, window, cx| {
                if let Some(entity) = weak.upgrade() {
                    Self::execute_id_on(&entity, &cmd_id, window, cx);
                }
            })
            .child(text_col)
            .when_some(item.command.shortcut.as_ref(), |el, shortcut| {
                el.child(
                    div()
                        .flex_shrink_0()
                        .child(self.render_shortcut(shortcut, cx)),
                )
            })
            .into_any_element()
    }
}

impl Render for CommandPaletteView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.appearance.metrics();
        let entity_id = cx.entity_id();
        let weak_key = cx.weak_entity();
        let bg = self
            .appearance
            .background_color
            .unwrap_or(cx.theme().popover);
        let text_color = self.appearance.text_color.unwrap_or(cx.theme().foreground);
        let secondary_color = self
            .appearance
            .secondary_text_color
            .unwrap_or(cx.theme().muted_foreground);
        let border_color = cx.theme().border;
        let search_size = self.appearance.search_font.resolved_size(m.search_font);
        let search_family = self.appearance.search_font.resolved_family(
            &cx.theme().font_family,
            &cx.theme().mono_font_family,
            false,
        );
        let search_weight = self.appearance.search_font.resolved_weight();

        let search_icon_size = self.appearance.search_icon_size();
        let search_box = h_flex()
            .w_full()
            .items_center()
            .gap(px(m.icon_spacing))
            .px(px(m.search_horizontal_padding))
            .py(px(m.search_vertical_padding))
            .min_h(px(m.search_min_height))
            .rounded(px(m.search_corner_radius))
            .border_1()
            .border_color(border_color)
            .child(
                Icon::new(IconName::Search)
                    .size(px(search_icon_size))
                    .text_color(secondary_color)
                    .flex_shrink_0(),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search_input)
                        .role(Role::SearchInput)
                        .aria_label("Search commands")
                        .appearance(false)
                        .cleanable(true)
                        .font_family(search_family)
                        .font_weight(search_weight)
                        .text_size(px(search_size))
                        .text_color(text_color),
                ),
            );

        let scored = self.session.scored_commands();
        let total = scored.len();
        let body: AnyElement = if scored.is_empty() {
            let empty_text = if self.session.query().trim().is_empty() {
                "No commands available"
            } else {
                "No matching commands"
            };
            div()
                .id(("shortcutkit-command-empty", entity_id))
                .role(Role::Status)
                .aria_label(empty_text)
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(m.list_padding))
                .py_6()
                .flex()
                .justify_center()
                .text_size(px(self.appearance.title_font.resolved_size(m.title_font)))
                .text_color(secondary_color)
                .child(empty_text)
                .into_any_element()
        } else {
            let mut results = v_flex()
                .id(("shortcutkit-command-results", entity_id))
                .role(Role::ListBox)
                .aria_label("Command results")
                .track_scroll(&self.scroll_handle)
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .p(px(m.list_padding))
                .gap(px(m.row_spacing));
            for (idx, item) in scored.iter().enumerate() {
                results = results.child(self.render_row(idx, total, item, entity_id, cx));
            }
            results.into_any_element()
        };

        v_flex()
            .id(("shortcutkit-command-palette", entity_id))
            .role(Role::Region)
            .aria_label("Command palette")
            .when(self.session.is_active(), |el| {
                el.key_context(COMMAND_PALETTE_KEY_CONTEXT)
            })
            .size_full()
            .bg(bg)
            .capture_key_down(move |event, window, cx| {
                let Some(entity) = weak_key.upgrade() else {
                    return;
                };
                let (is_active, is_composing) = entity.read_with(cx, |this, cx| {
                    (
                        this.session.is_active(),
                        this.search_input.read(cx).is_composing(),
                    )
                });
                if !is_active {
                    return;
                }
                let Some(action) = decode_command_key(event, is_composing) else {
                    return;
                };
                window.prevent_default();
                cx.stop_propagation();
                Self::handle_key_action(&entity, action, window, cx);
            })
            .child(div().w_full().p(px(m.outer_padding)).child(search_box))
            .child(div().w_full().border_b_1().border_color(border_color))
            .child(body)
    }
}

pub(crate) fn char_indices_to_byte_ranges(text: &str, indices: &[u32]) -> Vec<Range<usize>> {
    if indices.is_empty() {
        return Vec::new();
    }
    let char_offsets: Vec<(usize, usize)> = text
        .char_indices()
        .map(|(byte_start, ch)| (byte_start, byte_start + ch.len_utf8()))
        .collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for &idx in indices {
        let Some(&(start, end)) = char_offsets.get(idx as usize) else {
            continue;
        };
        if let Some(last) = ranges.last_mut()
            && last.end == start
        {
            last.end = end;
        } else {
            ranges.push(start..end);
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_indices_to_byte_ranges_handles_multibyte_and_merges_adjacent() {
        let text = "café menu";
        let ranges = char_indices_to_byte_ranges(text, &[2, 3, 5]);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&text[ranges[0].clone()], "fé");
        assert_eq!(&text[ranges[1].clone()], "m");

        assert!(char_indices_to_byte_ranges(text, &[99]).is_empty());
        assert!(char_indices_to_byte_ranges(text, &[]).is_empty());
    }
}
