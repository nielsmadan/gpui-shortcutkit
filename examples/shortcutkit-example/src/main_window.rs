use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, PathBuilder, Render, StatefulInteractiveElement as _, Styled,
    Subscription, Window, WindowId, canvas, div, hsla, point, prelude::FluentBuilder as _, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_shortcutkit::action::{ActionRef, ShortcutAction};
use gpui_shortcutkit::persistence::HintPolicy;
use gpui_shortcutkit::{
    ActiveContextGuard, CommandPaletteSize, CommandShortcutStyle, GpuiShortcutRegistry,
    HintHUDPlacement, HintHUDPresentation, KeyBindingsLegendView, LegendColumns, LegendEntryLayout,
    LegendShortcutStyle, LegendSize, LegendStyle, ScrollZone, ShortcutHintContainerStyle,
    ShortcutHintOverlay, ShortcutHintSize, ShortcutHost,
};

use crate::actions::{
    AppAction, CTX_APP, CTX_CANVAS_SELECTION_SHAPE, CTX_CANVAS_SELECTION_TEXT, CTX_CANVAS_SHARED,
    CTX_SIDEBAR, CTX_WIZARD, CanvasSharedAction, SidebarAction,
};
use crate::model::{
    CanvasMode, CanvasObjectKind, ExampleAppState, FILL_PALETTE_HEX, FILL_PALETTE_NAMES,
    STROKE_WIDTH_NAMES, TEXT_FONT_NAMES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusPane {
    Canvas,
    Sidebar,
}

pub struct MainWindow {
    state: Entity<ExampleAppState>,
    legend_view: Entity<KeyBindingsLegendView>,
    window_id: WindowId,
    selected_rail_tab: usize,
    focused_pane: FocusPane,

    app_guard: Option<ActiveContextGuard>,
    sidebar_guard: Option<ActiveContextGuard>,
    canvas_shared_guard: Option<ActiveContextGuard>,
    duplicate_guard: Option<ActiveContextGuard>,
    mode_guard: Option<ActiveContextGuard>,
    active_mode_guard: Option<CanvasMode>,
    selection_guard: Option<ActiveContextGuard>,
    active_selection_is_shape: Option<bool>,
    wizard_guard: Option<ActiveContextGuard>,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(
        state: Entity<ExampleAppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let window_handle = window.window_handle();
        let window_id = window_handle.window_id();
        state.update(cx, |s, _| s.set_main_window(window_handle));
        let (registry, hint_presenter, legend_options) = {
            let s = state.read(cx);
            (
                s.registry.clone(),
                s.hint_presenter.clone(),
                s.legend_options.clone(),
            )
        };

        let legend_view = cx.new(|cx| {
            KeyBindingsLegendView::live(
                registry.clone(),
                LegendStyle::Embedded,
                None,
                legend_options,
                cx,
            )
        });

        let state_sub = cx.observe(&state, |this, _, cx| {
            this.sync_contexts(cx);
            cx.notify();
        });
        let registry_sub = cx.observe(&registry, |_, _, cx| {
            cx.notify();
        });
        let hint_sub = cx.observe(&hint_presenter, |_, _, cx| {
            cx.notify();
        });

        let mut this = Self {
            state,
            legend_view,
            window_id,
            selected_rail_tab: 0,
            focused_pane: FocusPane::Canvas,
            app_guard: None,
            sidebar_guard: None,
            canvas_shared_guard: None,
            duplicate_guard: None,
            mode_guard: None,
            active_mode_guard: None,
            selection_guard: None,
            active_selection_is_shape: None,
            wizard_guard: None,
            _subscriptions: vec![state_sub, registry_sub, hint_sub],
        };
        this.sync_contexts(cx);
        this
    }

    fn deactivate_canvas_guards(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.canvas_shared_guard.take() {
            old.deactivate(cx);
        }
        if let Some(old) = self.duplicate_guard.take() {
            old.deactivate(cx);
        }
        if let Some(old) = self.mode_guard.take() {
            old.deactivate(cx);
        }
        self.active_mode_guard = None;
        if let Some(old) = self.selection_guard.take() {
            old.deactivate(cx);
        }
        self.active_selection_is_shape = None;
    }

    fn sync_contexts(&mut self, cx: &mut Context<Self>) {
        let (registry, mode, selection_is_shape, duplicate_enabled, wizard_visible, legend_opts) = {
            let s = self.state.read(cx);
            (
                s.registry.clone(),
                s.active_mode,
                s.selected_object().map(|obj| obj.is_shape()),
                s.duplicate_activation_enabled,
                s.wizard_visible,
                s.legend_options.clone(),
            )
        };

        if wizard_visible {
            if let Some(old) = self.app_guard.take() {
                old.deactivate(cx);
            }
            if let Some(old) = self.sidebar_guard.take() {
                old.deactivate(cx);
            }
            self.deactivate_canvas_guards(cx);
            if self.wizard_guard.is_none() {
                self.wizard_guard = registry.update(cx, |reg, cx| {
                    reg.activate_context(self.window_id, CTX_WIZARD, cx).ok()
                });
            }
        } else {
            if let Some(old) = self.wizard_guard.take() {
                old.deactivate(cx);
            }
            if self.app_guard.is_none() {
                self.app_guard = registry.update(cx, |reg, cx| {
                    reg.activate_context(self.window_id, CTX_APP, cx).ok()
                });
            }

            match self.focused_pane {
                FocusPane::Sidebar => {
                    self.deactivate_canvas_guards(cx);
                    if self.sidebar_guard.is_none() {
                        self.sidebar_guard = registry.update(cx, |reg, cx| {
                            reg.activate_context(self.window_id, CTX_SIDEBAR, cx).ok()
                        });
                    }
                }
                FocusPane::Canvas => {
                    if let Some(old) = self.sidebar_guard.take() {
                        old.deactivate(cx);
                    }
                    if self.canvas_shared_guard.is_none() {
                        self.canvas_shared_guard = registry.update(cx, |reg, cx| {
                            reg.activate_context(self.window_id, CTX_CANVAS_SHARED, cx)
                                .ok()
                        });
                    }

                    if self.active_mode_guard != Some(mode) {
                        if let Some(old) = self.mode_guard.take() {
                            old.deactivate(cx);
                        }
                        self.mode_guard = registry.update(cx, |reg, cx| {
                            reg.activate_context(self.window_id, mode.context_id(), cx)
                                .ok()
                        });
                        self.active_mode_guard = Some(mode);
                    }

                    if self.active_selection_is_shape != selection_is_shape {
                        if let Some(old) = self.selection_guard.take() {
                            old.deactivate(cx);
                        }
                        self.selection_guard = selection_is_shape.and_then(|is_shape| {
                            let ctx_id = if is_shape {
                                CTX_CANVAS_SELECTION_SHAPE
                            } else {
                                CTX_CANVAS_SELECTION_TEXT
                            };
                            registry.update(cx, |reg, cx| {
                                reg.activate_context(self.window_id, ctx_id, cx).ok()
                            })
                        });
                        self.active_selection_is_shape = selection_is_shape;
                    }

                    match (duplicate_enabled, self.duplicate_guard.is_some()) {
                        (true, false) => {
                            self.duplicate_guard = registry.update(cx, |reg, cx| {
                                reg.activate_context(self.window_id, CTX_CANVAS_SHARED, cx)
                                    .ok()
                            });
                        }
                        (false, true) => {
                            if let Some(old) = self.duplicate_guard.take() {
                                old.deactivate(cx);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        if self.legend_view.read(cx).options() != &legend_opts {
            self.legend_view.update(cx, |legend, cx| {
                legend.set_options(legend_opts, cx);
            });
        }
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (active_mode, rail_visible, registry) = {
            let s = self.state.read(cx);
            (s.active_mode, s.rail_visible, s.registry.clone())
        };
        let border = cx.theme().border;
        let secondary_bg = cx.theme().secondary;

        let mut mode_buttons = h_flex().gap_1().items_center();
        for mode in CanvasMode::ALL {
            let state = self.state.clone();
            let is_active = mode == active_mode;
            let mut btn = Button::new(("mode-btn", mode as usize))
                .small()
                .label(mode.label())
                .on_click(move |_, _, cx| {
                    state.update(cx, |s, cx| s.set_active_mode(mode, cx));
                });
            btn = if is_active {
                btn.primary()
            } else {
                btn.ghost()
            };
            mode_buttons = mode_buttons.child(btn);
        }

        let reg_palette = registry.clone();
        let reg_settings = registry.clone();
        let reg_inspector = registry.clone();
        let reg_debug = registry;
        let state_rail = self.state.clone();

        h_flex()
            .w_full()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(border)
            .bg(secondary_bg)
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("ShortcutKit"),
                    )
                    .child(div().h(px(16.0)).w(px(1.0)).bg(border))
                    .child(mode_buttons),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("toolbar-commands")
                            .small()
                            .outline()
                            .label("Commands…")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_palette,
                                    &ActionRef::new(CTX_APP, AppAction::OpenCommandPalette.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("toolbar-settings")
                            .small()
                            .ghost()
                            .label("Settings")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_settings,
                                    &ActionRef::new(CTX_APP, AppAction::OpenSettings.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("toolbar-inspector")
                            .small()
                            .ghost()
                            .label("Inspector")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_inspector,
                                    &ActionRef::new(CTX_APP, AppAction::OpenInspector.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("toolbar-debug")
                            .small()
                            .ghost()
                            .label("Debug")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_debug,
                                    &ActionRef::new(CTX_APP, AppAction::OpenDebug.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("toolbar-toggle-rail")
                            .small()
                            .ghost()
                            .label(if rail_visible {
                                "Hide Rail"
                            } else {
                                "Show Rail"
                            })
                            .on_click(move |_, _, cx| {
                                state_rail.update(cx, |s, cx| {
                                    s.rail_visible = !s.rail_visible;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (items, selected_id, registry) = {
            let s = self.state.read(cx);
            (
                s.sidebar_items.clone(),
                s.selected_sidebar_id,
                s.registry.clone(),
            )
        };
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let accent = cx.theme().accent;
        let accent_fg = cx.theme().accent_foreground;
        let focus_border = if self.focused_pane == FocusPane::Sidebar {
            cx.theme().ring
        } else {
            border
        };

        let reg_add = registry.clone();
        let reg_remove = registry;
        let weak_focus = cx.weak_entity();

        let mut list = v_flex()
            .id("sidebar-list")
            .w_full()
            .flex_1()
            .min_h_0()
            .gap_1()
            .overflow_y_scroll();
        for item in items {
            let is_selected = selected_id == Some(item.id);
            let state = self.state.clone();
            let item_id = item.id;
            list = list.child(
                div()
                    .id(("sidebar-item", item_id))
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .text_sm()
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(accent).text_color(accent_fg))
                    .on_click(move |_, _, cx| {
                        state.update(cx, |s, cx| {
                            s.selected_sidebar_id = Some(item_id);
                            cx.notify();
                        });
                    })
                    .child(item.title),
            );
        }

        v_flex()
            .id("sidebar-pane")
            .w(px(196.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(focus_border)
            .p_3()
            .gap_2()
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                let _ = weak_focus.update(cx, |this, cx| {
                    if this.focused_pane != FocusPane::Sidebar {
                        this.focused_pane = FocusPane::Sidebar;
                        this.sync_contexts(cx);
                        cx.notify();
                    }
                });
            })
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child("LAYERS"),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("sidebar-add")
                                    .small()
                                    .ghost()
                                    .label("+")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &reg_add,
                                            &ActionRef::new(
                                                CTX_SIDEBAR,
                                                SidebarAction::AddItem.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("sidebar-remove")
                                    .small()
                                    .ghost()
                                    .label("−")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &reg_remove,
                                            &ActionRef::new(
                                                CTX_SIDEBAR,
                                                SidebarAction::RemoveItem.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            ),
                    ),
            )
            .child(list)
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(border)
                    .text_xs()
                    .text_color(muted)
                    .child("J/K navigate • ⌘1–3 focus"),
            )
            .into_any_element()
    }

    fn render_canvas(&self, cx: &mut Context<Self>) -> AnyElement {
        let (
            registry,
            objects,
            selected_id,
            active_mode,
            rotation_deg,
            led_pulse,
            confetti_count,
            chord_count,
            last_chord,
            status_msg,
            select_tool,
            fill_idx,
            stroke_idx,
            font_idx,
            inspector_locked,
            global_error,
            persistence_error,
        ) = {
            let s = self.state.read(cx);
            (
                s.registry.clone(),
                s.objects.clone(),
                s.selected_object_id,
                s.active_mode,
                s.rotation_deg,
                s.status_led_pulse,
                s.confetti_count,
                s.chord_execution_count,
                s.last_chord_label.clone(),
                s.last_status_message.clone(),
                s.last_select_tool,
                s.current_fill_index,
                s.current_stroke_index,
                s.current_text_font_index,
                s.inspector_locked,
                s.global_activator_error.clone(),
                s.persistence_error.clone(),
            )
        };

        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let ring = cx.theme().ring;
        let bg = cx.theme().background;
        let led_color = if led_pulse.is_multiple_of(2) {
            rgb(0x22c55e)
        } else {
            rgb(0xf59e0b)
        };
        let mode_detail = match active_mode {
            CanvasMode::Select => format!("Tool: {:?}", select_tool),
            CanvasMode::Fill => format!("Fill: {}", FILL_PALETTE_NAMES[fill_idx % 3]),
            CanvasMode::Stroke => format!("Stroke: {}", STROKE_WIDTH_NAMES[stroke_idx % 3]),
            CanvasMode::Text => format!("Font: {}", TEXT_FONT_NAMES[font_idx % 3]),
            CanvasMode::Shape => "Stamp: Q/C/G".to_string(),
        };

        let weak_focus = cx.weak_entity();
        let canvas_border = if self.focused_pane == FocusPane::Canvas {
            ring
        } else {
            border
        };

        let mut surface = div()
            .id("canvas-surface")
            .debug_selector(|| "canvas-surface".to_string())
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(canvas_border)
            .bg(bg)
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                let _ = weak_focus.update(cx, |this, cx| {
                    if this.focused_pane != FocusPane::Canvas {
                        this.focused_pane = FocusPane::Canvas;
                        this.sync_contexts(cx);
                        cx.notify();
                    }
                });
            });

        // Rotation dial painted directly so continuous Option+Scroll feedback is immediately visible.
        let dial_angle_rad = (rotation_deg as f32).to_radians();
        let dial_stroke = hsla(0.58, 0.75, 0.55, 0.85);
        let dial_ring = border;
        surface = surface.child(
            div()
                .absolute()
                .top_3()
                .right_3()
                .w(px(64.0))
                .h(px(64.0))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            let center = bounds.center();
                            let radius = bounds.size.width.min(bounds.size.height) * 0.42;
                            let mut ring_path = PathBuilder::stroke(px(1.5));
                            let segments = 24;
                            for i in 0..=segments {
                                let t = (i as f32 / segments as f32) * std::f32::consts::TAU;
                                let p =
                                    point(center.x + radius * t.cos(), center.y + radius * t.sin());
                                if i == 0 {
                                    ring_path.move_to(p);
                                } else {
                                    ring_path.line_to(p);
                                }
                            }
                            if let Ok(path) = ring_path.build() {
                                window.paint_path(path, dial_ring);
                            }

                            let mut needle = PathBuilder::stroke(px(2.5));
                            needle.move_to(center);
                            needle.line_to(point(
                                center.x + radius * 0.88 * dial_angle_rad.sin(),
                                center.y - radius * 0.88 * dial_angle_rad.cos(),
                            ));
                            if let Ok(path) = needle.build() {
                                window.paint_path(path, dial_stroke);
                            }
                        },
                    )
                    .size_full(),
                ),
        );

        let orbit_offset = (rotation_deg as f32).to_radians();
        for (idx, obj) in objects.into_iter().enumerate() {
            let is_selected = selected_id == Some(obj.id);
            let state = self.state.clone();
            let obj_id = obj.id;
            let shift_x = ((idx as f32) + 1.0) * 6.0 * orbit_offset.sin();
            let shift_y = ((idx as f32) + 1.0) * 6.0 * (1.0 - orbit_offset.cos());
            let left = (obj.x + shift_x).max(12.0);
            let top = (obj.y + shift_y).max(12.0);

            let node = match obj.kind {
                CanvasObjectKind::Rectangle { size, fill_index } => div()
                    .w(px(size))
                    .h(px(size))
                    .rounded_md()
                    .bg(rgb(FILL_PALETTE_HEX[fill_index % FILL_PALETTE_HEX.len()]))
                    .when(is_selected, |el| el.border_2().border_color(fg))
                    .into_any_element(),
                CanvasObjectKind::Ellipse { size, fill_index } => div()
                    .w(px(size))
                    .h(px(size))
                    .rounded_full()
                    .bg(rgb(FILL_PALETTE_HEX[fill_index % FILL_PALETTE_HEX.len()]))
                    .when(is_selected, |el| el.border_2().border_color(fg))
                    .into_any_element(),
                CanvasObjectKind::Triangle { size, fill_index } => {
                    let fill_color = rgb(FILL_PALETTE_HEX[fill_index % FILL_PALETTE_HEX.len()]);
                    let stroke_color = fg;
                    div()
                        .w(px(size))
                        .h(px(size))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| {
                                    let top_pt = point(
                                        bounds.origin.x + bounds.size.width * 0.5,
                                        bounds.origin.y + px(2.0),
                                    );
                                    let right_pt = point(
                                        bounds.origin.x + bounds.size.width - px(2.0),
                                        bounds.origin.y + bounds.size.height - px(2.0),
                                    );
                                    let left_pt = point(
                                        bounds.origin.x + px(2.0),
                                        bounds.origin.y + bounds.size.height - px(2.0),
                                    );
                                    let mut fill = PathBuilder::fill();
                                    fill.move_to(top_pt);
                                    fill.line_to(right_pt);
                                    fill.line_to(left_pt);
                                    fill.close();
                                    if let Ok(path) = fill.build() {
                                        window.paint_path(path, fill_color);
                                    }
                                    if is_selected {
                                        let mut outline = PathBuilder::stroke(px(2.0));
                                        outline.move_to(top_pt);
                                        outline.line_to(right_pt);
                                        outline.line_to(left_pt);
                                        outline.close();
                                        if let Ok(path) = outline.build() {
                                            window.paint_path(path, stroke_color);
                                        }
                                    }
                                },
                            )
                            .size_full(),
                        )
                        .into_any_element()
                }
                CanvasObjectKind::Text {
                    content,
                    font_size,
                    bold,
                } => div()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .when(is_selected, |el| el.border_1().border_color(ring))
                    .text_size(px(font_size))
                    .when(bold, |el| el.font_weight(FontWeight::BOLD))
                    .text_color(fg)
                    .child(content)
                    .into_any_element(),
            };

            surface = surface.child(
                div()
                    .id(("canvas-obj", obj_id))
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        state.update(cx, |s, cx| s.select_object(obj_id, cx));
                    })
                    .child(node),
            );
        }

        if confetti_count > 0 {
            let dot_colors = [0xef4444u32, 0xf59e0b, 0x10b981, 0x3b82f6, 0xa855f7];
            let mut dots = h_flex().gap_1().items_center();
            for (i, hex) in dot_colors.iter().enumerate() {
                let offset = ((confetti_count as usize + i) % 3) as f32 * 2.0;
                dots = dots.child(
                    div()
                        .mt(px(offset))
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded_full()
                        .bg(rgb(*hex)),
                );
            }
            surface = surface.child(
                h_flex()
                    .absolute()
                    .bottom_3()
                    .right_3()
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .rounded_full()
                    .border_1()
                    .border_color(border)
                    .bg(cx.theme().popover)
                    .items_center()
                    .child(dots)
                    .child(div().text_xs().child(format!("Confetti #{confetti_count}"))),
            );
        }

        let reg_rect = registry.clone();
        let reg_ellipse = registry.clone();
        let reg_text = registry.clone();
        let status_line = global_error
            .map(|e| format!("Global hotkey fallback: {e}"))
            .or_else(|| persistence_error.map(|e| format!("Store warning: {e}")))
            .or(status_msg)
            .unwrap_or_else(|| {
                "Ready — press Cmd+K for palette or Opt+Cmd+K, Cmd+R for chord".to_string()
            });

        let center = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_x_3()
                    .gap_y_1()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .min_w_0()
                            .gap_x_3()
                            .gap_y_1()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(led_color))
                                    .child(div().text_xs().child(format!("LED #{led_pulse}"))),
                            )
                            .child(div().text_xs().text_color(muted).child(mode_detail))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("Rot: {rotation_deg:.1}°")),
                            )
                            .child(div().text_xs().text_color(muted).child(match last_chord {
                                Some(label) => format!("Chords: {chord_count} ({label})"),
                                None => format!("Chords: {chord_count}"),
                            }))
                            .when(inspector_locked, |el| {
                                el.child(div().text_xs().text_color(rgb(0xf59e0b)).child("LOCKED"))
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_1()
                            .child(
                                Button::new("canvas-add-rect")
                                    .small()
                                    .ghost()
                                    .label("+ Rect")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &reg_rect,
                                            &ActionRef::new(
                                                CTX_CANVAS_SHARED,
                                                CanvasSharedAction::AddRectangle.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("canvas-add-ellipse")
                                    .small()
                                    .ghost()
                                    .label("+ Ellipse")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &reg_ellipse,
                                            &ActionRef::new(
                                                CTX_CANVAS_SHARED,
                                                CanvasSharedAction::AddEllipse.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("canvas-add-text")
                                    .small()
                                    .ghost()
                                    .label("+ Text")
                                    .on_click(move |_, window, cx| {
                                        GpuiShortcutRegistry::dispatch_action(
                                            &reg_text,
                                            &ActionRef::new(
                                                CTX_CANVAS_SHARED,
                                                CanvasSharedAction::AddText.id(),
                                            ),
                                            Some(window),
                                            cx,
                                        );
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .child(ScrollZone::new(registry, surface)),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .text_xs()
                    .text_color(muted)
                    .child(
                        div()
                            .flex_shrink_0()
                            .child("Opt+Scroll rotate • R/E/T add • [/] cycle • Delete remove"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .child(status_line),
                    ),
            );

        center.into_any_element()
    }

    fn render_rail(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let weak = cx.weak_entity();
        let tabs = TabBar::new("playground-rail-tabs")
            .segmented()
            .small()
            .selected_index(self.selected_rail_tab)
            .on_click(move |idx, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.selected_rail_tab = *idx;
                    cx.notify();
                });
            })
            .child(Tab::new().label("Legend"))
            .child(Tab::new().label("Hints"))
            .child(Tab::new().label("Commands"));

        let body = match self.selected_rail_tab {
            0 => self.render_legend_tab(cx),
            1 => self.render_hints_tab(cx),
            _ => self.render_commands_tab(cx),
        };

        v_flex()
            .w(px(330.0))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(border)
            .p_3()
            .gap_3()
            .child(tabs)
            .child(
                v_flex()
                    .id("playground-rail-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_3()
                    .child(body),
            )
            .into_any_element()
    }

    fn render_legend_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let (legend_visible, opts, duplicate_enabled) = {
            let s = self.state.read(cx);
            (
                s.legend_visible,
                s.legend_options.clone(),
                s.duplicate_activation_enabled,
            )
        };
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;

        let size_idx = match opts.size {
            LegendSize::Small => 0,
            LegendSize::Medium => 1,
            LegendSize::Large => 2,
            LegendSize::ExtraLarge => 3,
        };
        let col_idx = match opts.columns {
            LegendColumns::Auto { .. } => 0,
            LegendColumns::Single => 1,
            LegendColumns::Fixed(_) => 2,
        };
        let layout_idx = match opts.entry_layout {
            LegendEntryLayout::ShortcutLeading => 0,
            LegendEntryLayout::LabelLeading => 1,
        };
        let style_idx = match opts.shortcut_style {
            LegendShortcutStyle::Compact => 0,
            LegendShortcutStyle::Text => 1,
        };

        let s1 = self.state.clone();
        let s2 = self.state.clone();
        let s3 = self.state.clone();
        let s4 = self.state.clone();
        let s5 = self.state.clone();
        let s6 = self.state.clone();
        let s7 = self.state.clone();
        let s8 = self.state.clone();

        v_flex()
            .w_full()
            .gap_3()
            .child(switch_row(
                "legend-visible",
                "Show legend",
                legend_visible,
                move |checked, cx| {
                    s1.update(cx, |s, cx| {
                        s.legend_visible = checked;
                        cx.notify();
                    });
                },
            ))
            .child(switch_row(
                "legend-compact",
                "Compact strip",
                opts.compact,
                move |checked, cx| {
                    s2.update(cx, |s, cx| {
                        s.legend_options.compact = checked;
                        cx.notify();
                    });
                },
            ))
            .child(switch_row(
                "legend-divider",
                "Header divider",
                opts.shows_header_divider,
                move |checked, cx| {
                    s3.update(cx, |s, cx| {
                        s.legend_options.shows_header_divider = checked;
                        cx.notify();
                    });
                },
            ))
            .child(switch_row(
                "legend-dup-activation",
                "Duplicate canvas activation",
                duplicate_enabled,
                move |checked, cx| {
                    s4.update(cx, |s, cx| {
                        s.duplicate_activation_enabled = checked;
                        cx.notify();
                    });
                },
            ))
            .child(labeled_tabs(
                "legend-size",
                "Size",
                &["S", "M", "L", "XL"],
                size_idx,
                move |idx, cx| {
                    let size = match idx {
                        0 => LegendSize::Small,
                        1 => LegendSize::Medium,
                        2 => LegendSize::Large,
                        _ => LegendSize::ExtraLarge,
                    };
                    s5.update(cx, |s, cx| {
                        s.legend_options.size = size;
                        cx.notify();
                    });
                },
            ))
            .child(labeled_tabs(
                "legend-cols",
                "Columns",
                &["Auto", "1", "2"],
                col_idx,
                move |idx, cx| {
                    let columns = match idx {
                        0 => LegendColumns::default(),
                        1 => LegendColumns::Single,
                        _ => LegendColumns::Fixed(2),
                    };
                    s6.update(cx, |s, cx| {
                        s.legend_options.columns = columns;
                        cx.notify();
                    });
                },
            ))
            .child(labeled_tabs(
                "legend-layout",
                "Layout",
                &["Key First", "Label First"],
                layout_idx,
                move |idx, cx| {
                    let layout = if idx == 0 {
                        LegendEntryLayout::ShortcutLeading
                    } else {
                        LegendEntryLayout::LabelLeading
                    };
                    s7.update(cx, |s, cx| {
                        s.legend_options.entry_layout = layout;
                        cx.notify();
                    });
                },
            ))
            .child(labeled_tabs(
                "legend-shortcut-style",
                "Shortcut style",
                &["Badges", "Text"],
                style_idx,
                move |idx, cx| {
                    let style = if idx == 0 {
                        LegendShortcutStyle::Compact
                    } else {
                        LegendShortcutStyle::Text
                    };
                    s8.update(cx, |s, cx| {
                        s.legend_options.shortcut_style = style;
                        cx.notify();
                    });
                },
            ))
            .child(div().w_full().border_t_1().border_color(border))
            .child(if legend_visible {
                self.legend_view.clone().into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Legend hidden (press Opt+Cmd+L to toggle).")
                    .into_any_element()
            })
            .into_any_element()
    }

    fn render_hints_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let (registry, presenter, hints_enabled, hint_policy, hint_options, hint_style) = {
            let s = self.state.read(cx);
            let reg = s.registry.read(cx);
            (
                s.registry.clone(),
                s.hint_presenter.clone(),
                reg.hints_enabled(),
                reg.hint_frequency(),
                s.hint_options,
                s.hint_style.clone(),
            )
        };

        let policy_idx = match hint_policy {
            HintPolicy::Always => 0,
            HintPolicy::OncePerSession => 1,
            HintPolicy::Timeout(_) => 2,
        };
        let placement_idx = match hint_options.placement {
            HintHUDPlacement::TopLeading => 0,
            HintHUDPlacement::Top => 1,
            HintHUDPlacement::TopTrailing => 2,
            HintHUDPlacement::BottomLeading => 3,
            HintHUDPlacement::Bottom => 4,
            HintHUDPlacement::BottomTrailing => 5,
            _ => 2,
        };
        let presentation_idx = match hint_options.presentation {
            HintHUDPresentation::View => 0,
            HintHUDPresentation::Window => 1,
        };
        let container_idx = match hint_style.container {
            ShortcutHintContainerStyle::RoundedRectangle => 0,
            ShortcutHintContainerStyle::Capsule => 1,
            ShortcutHintContainerStyle::Rectangle => 2,
            ShortcutHintContainerStyle::None => 0,
        };
        let size_idx = match hint_style.size {
            ShortcutHintSize::Small => 0,
            ShortcutHintSize::Automatic | ShortcutHintSize::Medium => 1,
            ShortcutHintSize::Large | ShortcutHintSize::ExtraLarge => 2,
        };

        let reg_enable = registry.clone();
        let reg_policy = registry.clone();
        let reg_confetti = registry.clone();
        let reg_rect = registry;
        let presenter_pres = presenter.clone();
        let presenter_reset = presenter.clone();
        let s_place = self.state.clone();
        let s_pres = self.state.clone();
        let s_cont = self.state.clone();
        let s_size = self.state.clone();

        v_flex()
            .w_full()
            .gap_3()
            .child(switch_row(
                "hints-enabled",
                "Hints enabled",
                hints_enabled,
                move |checked, cx| {
                    reg_enable.update(cx, |reg, cx| reg.set_hints_enabled(checked, cx));
                },
            ))
            .child(labeled_tabs(
                "hints-policy",
                "Policy",
                &["Always", "Once", "5s"],
                policy_idx,
                move |idx, cx| {
                    let policy = match idx {
                        0 => HintPolicy::Always,
                        1 => HintPolicy::OncePerSession,
                        _ => HintPolicy::try_timeout_secs(5.0).unwrap_or(HintPolicy::Always),
                    };
                    reg_policy.update(cx, |reg, cx| reg.set_hint_frequency(policy, cx));
                },
            ))
            .child(labeled_tabs(
                "hints-placement",
                "Placement",
                &["TL", "T", "TR", "BL", "B", "BR"],
                placement_idx,
                move |idx, cx| {
                    let placement = match idx {
                        0 => HintHUDPlacement::TopLeading,
                        1 => HintHUDPlacement::Top,
                        2 => HintHUDPlacement::TopTrailing,
                        3 => HintHUDPlacement::BottomLeading,
                        4 => HintHUDPlacement::Bottom,
                        _ => HintHUDPlacement::BottomTrailing,
                    };
                    let opts = s_place.update(cx, |s, cx| {
                        s.hint_options.placement = placement;
                        cx.notify();
                        s.hint_options
                    });
                    presenter.update(cx, |p, cx| p.set_options(opts, cx));
                },
            ))
            .child(labeled_tabs(
                "hints-presentation",
                "Layer",
                &["View", "Window"],
                presentation_idx,
                move |idx, cx| {
                    let presentation = if idx == 0 {
                        HintHUDPresentation::View
                    } else {
                        HintHUDPresentation::Window
                    };
                    let opts = s_pres.update(cx, |s, cx| {
                        s.hint_options.presentation = presentation;
                        cx.notify();
                        s.hint_options
                    });
                    presenter_pres.update(cx, |p, cx| p.set_options(opts, cx));
                },
            ))
            .child(labeled_tabs(
                "hints-container",
                "Container",
                &["Rounded", "Capsule", "Rect"],
                container_idx,
                move |idx, cx| {
                    let container = match idx {
                        0 => ShortcutHintContainerStyle::RoundedRectangle,
                        1 => ShortcutHintContainerStyle::Capsule,
                        _ => ShortcutHintContainerStyle::Rectangle,
                    };
                    s_cont.update(cx, |s, cx| {
                        s.hint_style.container = container;
                        cx.notify();
                    });
                },
            ))
            .child(labeled_tabs(
                "hints-size",
                "Toast size",
                &["S", "M", "L"],
                size_idx,
                move |idx, cx| {
                    let size = match idx {
                        0 => ShortcutHintSize::Small,
                        1 => ShortcutHintSize::Medium,
                        _ => ShortcutHintSize::Large,
                    };
                    s_size.update(cx, |s, cx| {
                        s.hint_style.size = size;
                        cx.notify();
                    });
                },
            ))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("hints-demo-confetti")
                            .small()
                            .primary()
                            .label("Fire Confetti")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_confetti,
                                    &ActionRef::new(CTX_APP, AppAction::FireConfetti.id()),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("hints-demo-rect")
                            .small()
                            .outline()
                            .label("Add Rect")
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_rect,
                                    &ActionRef::new(
                                        CTX_CANVAS_SHARED,
                                        CanvasSharedAction::AddRectangle.id(),
                                    ),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("hints-reset-gate")
                            .small()
                            .ghost()
                            .label("Reset Gate")
                            .on_click(move |_, _, cx| {
                                presenter_reset.update(cx, |p, cx| {
                                    p.reset_policy_gate();
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_commands_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let (
            palette_size,
            shortcut_style,
            high_contrast,
            tips_revision,
            last_tip,
            custom_count,
            conflict_count,
            conflict_seeded,
            panel,
            store_path,
        ) = {
            let s = self.state.read(cx);
            (
                s.palette_size,
                s.palette_shortcut_style,
                s.palette_high_contrast,
                s.tips_provider.revision(),
                s.last_tip_message.clone(),
                s.custom_palette_count,
                s.registry.read(cx).conflicts().len(),
                s.conflict_demo_seeded,
                s.palette_panel.clone(),
                s.store_path.display().to_string(),
            )
        };
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;

        let size_idx = match palette_size {
            CommandPaletteSize::Small => 0,
            CommandPaletteSize::Medium => 1,
            CommandPaletteSize::Large => 2,
            CommandPaletteSize::ExtraLarge => 3,
        };
        let style_idx = match shortcut_style {
            CommandShortcutStyle::Compact => 0,
            CommandShortcutStyle::Text => 1,
        };

        let state_sheet = self.state.clone();
        let state_size = self.state.clone();
        let state_style = self.state.clone();
        let state_hc = self.state.clone();
        let state_tips = self.state.clone();
        let state_seed = self.state.clone();
        let state_clear = self.state.clone();

        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("cmd-open-sheet")
                            .small()
                            .primary()
                            .label("Open Sheet")
                            .on_click(move |_, window, cx| {
                                ExampleAppState::open_palette_sheet(&state_sheet, window, cx);
                            }),
                    )
                    .child(
                        Button::new("cmd-open-panel")
                            .small()
                            .outline()
                            .label("Open Panel")
                            .on_click(move |_, _, cx| {
                                panel.show(cx);
                            }),
                    ),
            )
            .child(labeled_tabs(
                "cmd-size",
                "Palette size",
                &["S", "M", "L", "XL"],
                size_idx,
                move |idx, cx| {
                    let size = match idx {
                        0 => CommandPaletteSize::Small,
                        1 => CommandPaletteSize::Medium,
                        2 => CommandPaletteSize::Large,
                        _ => CommandPaletteSize::ExtraLarge,
                    };
                    state_size.update(cx, |s, cx| {
                        s.palette_size = size;
                        s.update_palette_appearance(cx);
                    });
                },
            ))
            .child(labeled_tabs(
                "cmd-shortcut-style",
                "Shortcut style",
                &["Badges", "Text"],
                style_idx,
                move |idx, cx| {
                    let style = if idx == 0 {
                        CommandShortcutStyle::Compact
                    } else {
                        CommandShortcutStyle::Text
                    };
                    state_style.update(cx, |s, cx| {
                        s.palette_shortcut_style = style;
                        s.update_palette_appearance(cx);
                    });
                },
            ))
            .child(switch_row(
                "cmd-high-contrast",
                "High-contrast theme",
                high_contrast,
                move |checked, cx| {
                    state_hc.update(cx, |s, cx| {
                        s.palette_high_contrast = checked;
                        s.update_palette_appearance(cx);
                    });
                },
            ))
            .child(div().w_full().border_t_1().border_color(border))
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Tips revision: {tips_revision}")),
                            )
                            .child(
                                Button::new("cmd-refresh-tips")
                                    .small()
                                    .outline()
                                    .label("Refresh Tips")
                                    .on_click(move |_, _, cx| {
                                        state_tips.update(cx, |s, cx| s.refresh_tips_revision(cx));
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("Custom command counter: {custom_count}")),
                    )
                    .when_some(last_tip, |el, tip| {
                        el.child(div().text_xs().text_color(muted).child(tip))
                    }),
            )
            .child(div().w_full().border_t_1().border_color(border))
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .text_xs()
                            .child(format!("Active conflicts: {conflict_count}")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .truncate()
                            .child(format!("Store: {store_path}")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("cmd-seed-conflicts")
                                    .small()
                                    .outline()
                                    .label(if conflict_seeded {
                                        "Re-seed Conflicts"
                                    } else {
                                        "Seed Conflicts"
                                    })
                                    .on_click(move |_, _, cx| {
                                        state_seed.update(cx, |s, cx| s.seed_conflict_demo(cx));
                                    }),
                            )
                            .child(
                                Button::new("cmd-clear-conflicts")
                                    .small()
                                    .ghost()
                                    .label("Clear")
                                    .on_click(move |_, _, cx| {
                                        state_clear.update(cx, |s, cx| s.clear_conflict_demo(cx));
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (registry, hint_presenter, hint_options, hint_style, rail_visible) = {
            let s = self.state.read(cx);
            (
                s.registry.clone(),
                s.hint_presenter.clone(),
                s.hint_options.with_duration(Duration::from_secs(2)),
                s.hint_style.clone(),
                s.rail_visible,
            )
        };

        let mut body = h_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(self.render_sidebar(cx))
            .child(self.render_canvas(cx));
        if rail_visible {
            body = body.child(self.render_rail(cx));
        }

        let content = v_flex()
            .size_full()
            .child(self.render_toolbar(cx))
            .child(body);

        ShortcutHost::new(
            registry,
            ShortcutHintOverlay::new(hint_presenter, content)
                .options(hint_options)
                .style(hint_style),
        )
    }
}

fn switch_row(
    id: &'static str,
    label: &'static str,
    checked: bool,
    on_toggle: impl Fn(bool, &mut App) + 'static,
) -> AnyElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(div().text_xs().child(label))
        .child(
            Switch::new(id)
                .checked(checked)
                .on_change(move |value, _, cx| on_toggle(*value, cx)),
        )
        .into_any_element()
}

fn labeled_tabs(
    id: &'static str,
    label: &'static str,
    items: &[&'static str],
    selected: usize,
    on_select: impl Fn(usize, &mut App) + 'static,
) -> AnyElement {
    let mut bar = TabBar::new(id)
        .segmented()
        .small()
        .selected_index(selected)
        .on_click(move |index, _, cx| on_select(*index, cx));
    for item in items {
        bar = bar.child(Tab::new().label(*item));
    }
    v_flex()
        .w_full()
        .gap_1()
        .child(div().text_xs().child(label))
        .child(bar)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Empty, TestAppContext, VisualTestContext, WindowHandle};
    use gpui_component::Root;
    use gpui_shortcutkit::CommandPaletteView;
    use gpui_shortcutkit::headless::CommandId;

    use crate::actions::{CTX_GLOBAL, WizardAction};

    fn open_main_window(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        WindowHandle<Root>,
        Entity<ExampleAppState>,
        Entity<MainWindow>,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("shortcuts.toml");
        let state =
            cx.update(|cx| ExampleAppState::bootstrap_with_path(store_path, false, false, cx));
        let state_for_win = state.clone();
        let mut main_view_slot: Option<Entity<MainWindow>> = None;
        let handle = cx.add_window(|window, cx| {
            let main_view = cx.new(|cx| MainWindow::new(state_for_win, window, cx));
            main_view_slot = Some(main_view.clone());
            window.activate_window();
            Root::new(main_view, window, cx)
        });
        cx.run_until_parked();
        (dir, handle, state, main_view_slot.unwrap())
    }

    #[gpui::test]
    fn main_window_activates_app_context_routes_keystrokes_and_lays_out_canvas(
        cx: &mut TestAppContext,
    ) {
        let (_dir, handle, state, main_view) = open_main_window(cx);
        let window_id = handle.window_id();
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        vcx.run_until_parked();

        // CTX_APP and CTX_CANVAS_SHARED are active on startup; CTX_SIDEBAR is not.
        let registry = state.read_with(&vcx, |s, _| s.registry.clone());
        let active_bindings = registry.read_with(&vcx, |reg, _| reg.active_bindings(window_id));
        assert!(
            active_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_APP),
            "CTX_APP bindings must be active on MainWindow"
        );
        assert!(
            active_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_CANVAS_SHARED),
            "CTX_CANVAS_SHARED bindings must be active when Canvas is focused"
        );
        assert!(
            !active_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_SIDEBAR),
            "CTX_SIDEBAR bindings must not be active while Canvas is focused"
        );

        // AppAction shortcut fires via keyboard (Opt+Cmd+F -> FireConfetti).
        let before_confetti = state.read_with(&vcx, |s, _| s.confetti_count);
        vcx.simulate_keystrokes("alt-cmd-f");
        vcx.run_until_parked();
        assert_eq!(
            state.read_with(&vcx, |s, _| s.confetti_count),
            before_confetti + 1
        );

        // Canvas surface must not collapse to a 2px strip inside ScrollZone.
        let canvas_bounds = vcx
            .debug_bounds("canvas-surface")
            .expect("canvas-surface bounds should be recorded");
        assert!(
            canvas_bounds.size.height > px(100.0),
            "canvas-surface collapsed to {:?}",
            canvas_bounds.size
        );

        // Switching focus to Sidebar swaps active pane contexts.
        vcx.update(|_, cx| {
            main_view.update(cx, |this, cx| {
                this.focused_pane = FocusPane::Sidebar;
                this.sync_contexts(cx);
                cx.notify();
            });
        });
        vcx.run_until_parked();

        let sidebar_bindings = registry.read_with(&vcx, |reg, _| reg.active_bindings(window_id));
        assert!(
            sidebar_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_SIDEBAR)
        );
        assert!(
            !sidebar_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_CANVAS_SHARED)
        );

        let object_count_before = state.read_with(&vcx, |s, _| s.objects.len());
        vcx.simulate_keystrokes("r");
        vcx.run_until_parked();
        assert_eq!(
            state.read_with(&vcx, |s, _| s.objects.len()),
            object_count_before,
            "canvas shortcut 'r' must not fire while Sidebar is focused"
        );
    }

    #[gpui::test]
    fn wizard_chaining_modal_suspension_and_floating_panel_launch(cx: &mut TestAppContext) {
        let (_dir, handle, state, _main_view) = open_main_window(cx);
        let window_id = handle.window_id();
        let registry = cx.read(|cx| state.read(cx).registry.clone());

        // 1. Chain palette sheet -> wizard dialog on MainWindow.
        let wizard_cmd_id = CommandId::Custom {
            source_id: "example.demo".to_string(),
            command_id: "new-project-wizard".to_string(),
        };
        let sheet_view = handle
            .update(cx, |_, window, cx| {
                ExampleAppState::open_palette_sheet(&state, window, cx)
            })
            .unwrap()
            .expect("palette sheet should open");
        cx.run_until_parked();

        handle
            .update(cx, |_, window, cx| {
                assert!(CommandPaletteView::execute_id_on(
                    &sheet_view,
                    &wizard_cmd_id,
                    window,
                    cx,
                ));
            })
            .unwrap();
        cx.run_until_parked();

        assert!(cx.read(|cx| state.read(cx).wizard_visible));
        assert!(cx.read(|cx| state.read(cx).active_wizard_dialog.is_some()));

        // While wizard is open, only CTX_WIZARD is active (non-wizard contexts are suspended).
        let wizard_bindings = cx.read(|cx| registry.read(cx).active_bindings(window_id));
        assert!(
            wizard_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_WIZARD),
            "CTX_WIZARD must be active while wizard is open"
        );
        assert!(
            wizard_bindings
                .groups
                .iter()
                .all(|g| g.context_id == CTX_WIZARD || g.context_id == CTX_GLOBAL),
            "all local non-wizard contexts must be suspended while wizard is open"
        );

        // Pressing 'r' while wizard is open must not mutate canvas objects.
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        let objects_before = state.read_with(&vcx, |s, _| s.objects.len());
        vcx.simulate_keystrokes("r");
        vcx.run_until_parked();
        assert_eq!(
            state.read_with(&vcx, |s, _| s.objects.len()),
            objects_before
        );

        // Cancel closes wizard and restores CTX_APP + CTX_CANVAS_SHARED.
        handle
            .update(&mut vcx, |_, window, cx| {
                GpuiShortcutRegistry::dispatch_action(
                    &registry,
                    &ActionRef::new(CTX_WIZARD, WizardAction::Cancel.id()),
                    Some(window),
                    cx,
                );
            })
            .unwrap();
        vcx.run_until_parked();

        assert!(!state.read_with(&vcx, |s, _| s.wizard_visible));
        assert!(state.read_with(&vcx, |s, _| s.active_wizard_dialog.is_none()));
        let restored = registry.read_with(&vcx, |reg, _| reg.active_bindings(window_id));
        assert!(restored.groups.iter().any(|g| g.context_id == CTX_APP));
        assert!(
            restored
                .groups
                .iter()
                .any(|g| g.context_id == CTX_CANVAS_SHARED)
        );

        // 2. Launching wizard from a separate transient popup window (like CommandPalettePanel)
        // opens on MainWindow instead of the popup and does not wedge state.
        let popup_handle = cx.add_window(|_, _| Empty);
        let palette = cx.read(|cx| state.read(cx).palette.clone());
        let wizard_cmd = cx.read(|cx| {
            let list = palette.read(cx).command_list("", window_id, cx);
            list.commands
                .iter()
                .find(|cmd| {
                    cmd.id
                        == CommandId::Custom {
                            source_id: "example.demo".to_string(),
                            command_id: "new-project-wizard".to_string(),
                        }
                })
                .expect("new-project-wizard command must be registered")
                .execute
                .clone()
        });

        popup_handle
            .update(cx, |_, popup_window, cx| {
                wizard_cmd.execute(&registry, popup_window, cx);
                popup_window.remove_window();
            })
            .unwrap();
        cx.run_until_parked();

        assert!(
            cx.read(|cx| state.read(cx).wizard_visible),
            "wizard launched from floating panel must open on MainWindow"
        );
        assert!(cx.read(|cx| state.read(cx).active_wizard_dialog.is_some()));

        // Wizard can be cleanly dismissed afterwards.
        handle
            .update(cx, |_, window, cx| {
                GpuiShortcutRegistry::dispatch_action(
                    &registry,
                    &ActionRef::new(CTX_WIZARD, WizardAction::Cancel.id()),
                    Some(window),
                    cx,
                );
            })
            .unwrap();
        cx.run_until_parked();
        assert!(!cx.read(|cx| state.read(cx).wizard_visible));
        assert!(cx.read(|cx| state.read(cx).active_wizard_dialog.is_none()));
    }
}
