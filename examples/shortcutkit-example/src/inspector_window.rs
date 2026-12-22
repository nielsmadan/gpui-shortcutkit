use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _,
    Render, Styled as _, Subscription, Window, div, px, rgb,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use gpui_component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_shortcutkit::action::{ActionRef, ShortcutAction};
use gpui_shortcutkit::{
    ActiveContextGuard, GpuiShortcutRegistry, ShortcutHintOverlay, ShortcutHost,
};

use crate::actions::{CTX_INSPECTOR, InspectorAction};
use crate::model::{CanvasObjectKind, ExampleAppState, FILL_PALETTE_HEX, FILL_PALETTE_NAMES};

pub struct InspectorWindow {
    state: Entity<ExampleAppState>,
    text_input: Entity<InputState>,
    synced_text_object_id: Option<u64>,
    suppress_text_change_count: usize,
    _inspector_guard: Option<ActiveContextGuard>,
    _subscriptions: Vec<Subscription>,
}

impl InspectorWindow {
    pub fn new(
        state: Entity<ExampleAppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let window_id = window.window_handle().window_id();
        let (registry, hint_presenter, initial_text) = {
            let s = state.read(cx);
            let text = s.selected_object().and_then(|obj| match &obj.kind {
                CanvasObjectKind::Text { content, .. } => Some((obj.id, content.clone())),
                _ => None,
            });
            (s.registry.clone(), s.hint_presenter.clone(), text)
        };

        let inspector_guard = registry.update(cx, |reg, cx| {
            reg.activate_context(window_id, CTX_INSPECTOR, cx).ok()
        });
        hint_presenter.update(cx, |presenter, cx| {
            presenter.register_window(window_id, cx);
        });

        let text_input = cx.new(|cx| InputState::new(window, cx).placeholder("Text content…"));
        let mut synced_text_object_id = None;
        if let Some((id, content)) = initial_text {
            synced_text_object_id = Some(id);
            text_input.update(cx, |input, cx| {
                input.set_value(content, window, cx);
            });
        }

        let input_sub = cx.subscribe(&text_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.suppress_text_change_count == 0 {
                let value = input.read(cx).value().to_string();
                let synced_id = this.synced_text_object_id;
                this.state.update(cx, |s, cx| {
                    if s.selected_object_id == synced_id {
                        s.set_selected_text_content(value, cx);
                    }
                });
            }
        });
        let state_sub = cx.observe_in(&state, window, |this, _, window, cx| {
            this.sync_text_input(window, cx);
            cx.notify();
        });
        let registry_sub = cx.observe(&registry, |_, _, cx| cx.notify());
        let hint_sub = cx.observe(&hint_presenter, |_, _, cx| cx.notify());

        Self {
            state,
            text_input,
            synced_text_object_id,
            suppress_text_change_count: 0,
            _inspector_guard: inspector_guard,
            _subscriptions: vec![input_sub, state_sub, registry_sub, hint_sub],
        }
    }

    fn sync_text_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected_text = self
            .state
            .read(cx)
            .selected_object()
            .and_then(|obj| match &obj.kind {
                CanvasObjectKind::Text { content, .. } => Some((obj.id, content.clone())),
                _ => None,
            });
        match selected_text {
            Some((id, content)) => {
                let current_val = self.text_input.read(cx).value().to_string();
                if self.synced_text_object_id != Some(id) || current_val != content {
                    self.synced_text_object_id = Some(id);
                    if current_val != content {
                        self.suppress_text_change_count += 1;
                        self.text_input.update(cx, |input, cx| {
                            input.set_value(content, window, cx);
                        });
                        let weak = cx.weak_entity();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, _| {
                                this.suppress_text_change_count =
                                    this.suppress_text_change_count.saturating_sub(1);
                            });
                        });
                    }
                }
            }
            None => {
                self.synced_text_object_id = None;
            }
        }
    }

    fn render_object_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let (locked, selected) = {
            let s = self.state.read(cx);
            (s.inspector_locked, s.selected_object().cloned())
        };
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let secondary = cx.theme().secondary;

        let Some(obj) = selected else {
            return v_flex()
                .w_full()
                .p_4()
                .rounded_md()
                .border_1()
                .border_color(border)
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child("No object selected on the canvas."),
                )
                .into_any_element();
        };

        let kind_label = match &obj.kind {
            CanvasObjectKind::Rectangle { .. } => "Rectangle",
            CanvasObjectKind::Ellipse { .. } => "Ellipse",
            CanvasObjectKind::Triangle { .. } => "Triangle",
            CanvasObjectKind::Text { .. } => "Text",
        };

        let state_x_dec = self.state.clone();
        let state_x_inc = self.state.clone();
        let state_y_dec = self.state.clone();
        let state_y_inc = self.state.clone();

        let position_section = v_flex()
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
                    .child("Position"),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(div().text_xs().child(format!("X: {:.0}", obj.x)))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("insp-x-dec")
                                    .xsmall()
                                    .outline()
                                    .disabled(locked)
                                    .label("−10")
                                    .on_click(move |_, _, cx| {
                                        state_x_dec.update(cx, |s, cx| {
                                            s.nudge_selected_object(-10.0, 0.0, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("insp-x-inc")
                                    .xsmall()
                                    .outline()
                                    .disabled(locked)
                                    .label("+10")
                                    .on_click(move |_, _, cx| {
                                        state_x_inc.update(cx, |s, cx| {
                                            s.nudge_selected_object(10.0, 0.0, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(div().text_xs().child(format!("Y: {:.0}", obj.y)))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("insp-y-dec")
                                    .xsmall()
                                    .outline()
                                    .disabled(locked)
                                    .label("−10")
                                    .on_click(move |_, _, cx| {
                                        state_y_dec.update(cx, |s, cx| {
                                            s.nudge_selected_object(0.0, -10.0, cx);
                                        });
                                    }),
                            )
                            .child(
                                Button::new("insp-y-inc")
                                    .xsmall()
                                    .outline()
                                    .disabled(locked)
                                    .label("+10")
                                    .on_click(move |_, _, cx| {
                                        state_y_inc.update(cx, |s, cx| {
                                            s.nudge_selected_object(0.0, 10.0, cx);
                                        });
                                    }),
                            ),
                    ),
            );

        let properties_section = match obj.kind {
            CanvasObjectKind::Rectangle { size, fill_index }
            | CanvasObjectKind::Ellipse { size, fill_index }
            | CanvasObjectKind::Triangle { size, fill_index } => {
                let state_dec = self.state.clone();
                let state_inc = self.state.clone();
                let mut swatches = h_flex().gap_1().items_center();
                for (idx, name) in FILL_PALETTE_NAMES.iter().enumerate() {
                    let state_fill = self.state.clone();
                    let is_active = fill_index % FILL_PALETTE_HEX.len() == idx;
                    let mut btn = Button::new(("insp-fill", idx))
                        .xsmall()
                        .disabled(locked)
                        .label(*name)
                        .on_click(move |_, _, cx| {
                            state_fill.update(cx, |s, cx| s.set_selected_shape_fill(idx, cx));
                        });
                    btn = if is_active {
                        btn.primary()
                    } else {
                        btn.outline()
                    };
                    swatches = swatches.child(btn);
                }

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
                            .child("Shape Properties"),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(div().text_xs().child(format!("Size: {:.0} px", size)))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("insp-size-dec")
                                            .xsmall()
                                            .outline()
                                            .disabled(locked)
                                            .label("−10")
                                            .on_click(move |_, _, cx| {
                                                state_dec.update(cx, |s, cx| {
                                                    s.adjust_selected_shape_size(-10.0, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("insp-size-inc")
                                            .xsmall()
                                            .outline()
                                            .disabled(locked)
                                            .label("+10")
                                            .on_click(move |_, _, cx| {
                                                state_inc.update(cx, |s, cx| {
                                                    s.adjust_selected_shape_size(10.0, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().child("Fill"))
                                    .child(div().w(px(12.0)).h(px(12.0)).rounded_full().bg(rgb(
                                        FILL_PALETTE_HEX[fill_index % FILL_PALETTE_HEX.len()],
                                    ))),
                            )
                            .child(swatches),
                    )
            }
            CanvasObjectKind::Text {
                font_size, bold, ..
            } => {
                let state_dec = self.state.clone();
                let state_inc = self.state.clone();
                let state_bold = self.state.clone();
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
                            .child("Text Properties"),
                    )
                    .child(Input::new(&self.text_input).small().disabled(locked))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Font Size: {:.0} px", font_size)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("insp-font-dec")
                                            .xsmall()
                                            .outline()
                                            .disabled(locked)
                                            .label("−2")
                                            .on_click(move |_, _, cx| {
                                                state_dec.update(cx, |s, cx| {
                                                    s.adjust_selected_text_size(-2.0, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new("insp-font-inc")
                                            .xsmall()
                                            .outline()
                                            .disabled(locked)
                                            .label("+2")
                                            .on_click(move |_, _, cx| {
                                                state_inc.update(cx, |s, cx| {
                                                    s.adjust_selected_text_size(2.0, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(div().text_xs().child("Bold"))
                            .child(
                                Switch::new("insp-text-bold")
                                    .checked(bold)
                                    .disabled(locked)
                                    .on_change(move |checked, _, cx| {
                                        state_bold.update(cx, |s, cx| {
                                            s.set_selected_text_bold(*checked, cx);
                                        });
                                    }),
                            ),
                    )
            }
        };

        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(secondary)
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{kind_label} #{}", obj.id)),
                    )
                    .child(div().text_xs().text_color(muted).child(if locked {
                        "Locked"
                    } else {
                        "Editable"
                    })),
            )
            .child(position_section)
            .child(properties_section)
            .into_any_element()
    }
}

impl Render for InspectorWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (registry, hint_presenter, hint_options, hint_style, locked, rotation_deg) = {
            let s = self.state.read(cx);
            (
                s.registry.clone(),
                s.hint_presenter.clone(),
                s.hint_options,
                s.hint_style.clone(),
                s.inspector_locked,
                s.rotation_deg,
            )
        };
        let border = cx.theme().border;
        let bg = cx.theme().background;
        let muted = cx.theme().muted_foreground;

        let reg_lock = registry.clone();
        let reg_reset = registry.clone();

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
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Inspector"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Active context: Inspector (⌘D lock • ⌘R reset)"),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("insp-toggle-lock")
                            .small()
                            .outline()
                            .label(if locked {
                                "Unlock (⌘D)"
                            } else {
                                "Lock (⌘D)"
                            })
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_lock,
                                    &ActionRef::new(
                                        CTX_INSPECTOR,
                                        InspectorAction::ToggleLock.id(),
                                    ),
                                    Some(window),
                                    cx,
                                );
                            }),
                    )
                    .child(
                        Button::new("insp-reset-transform")
                            .small()
                            .outline()
                            .label(format!("Reset Rotation ({:.0}°)", rotation_deg))
                            .on_click(move |_, window, cx| {
                                GpuiShortcutRegistry::dispatch_action(
                                    &reg_reset,
                                    &ActionRef::new(
                                        CTX_INSPECTOR,
                                        InspectorAction::ResetTransform.id(),
                                    ),
                                    Some(window),
                                    cx,
                                );
                            }),
                    ),
            )
            .child(self.render_object_editor(cx));

        ShortcutHost::new(
            registry,
            ShortcutHintOverlay::new(hint_presenter, content)
                .options(hint_options)
                .style(hint_style),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Empty, TestAppContext, VisualTestContext, WindowHandle};
    use gpui_component::Root;

    fn open_inspector_window(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        WindowHandle<Root>,
        Entity<ExampleAppState>,
        Entity<InspectorWindow>,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("shortcuts.toml");
        let state =
            cx.update(|cx| ExampleAppState::bootstrap_with_path(store_path, false, false, cx));
        let state_for_win = state.clone();
        let mut inspector_slot: Option<Entity<InspectorWindow>> = None;
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|cx| InspectorWindow::new(state_for_win, window, cx));
            inspector_slot = Some(view.clone());
            window.activate_window();
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        (dir, handle, state, inspector_slot.unwrap())
    }

    #[gpui::test]
    fn inspector_window_activates_scoped_context_routes_shortcuts_and_shares_hud(
        cx: &mut TestAppContext,
    ) {
        let (_dir, handle, state, _inspector) = open_inspector_window(cx);
        let inspector_window_id = handle.window_id();
        let other_window = cx.add_window(|_, _| Empty);
        let other_window_id = other_window.window_id();

        let (registry, presenter) = cx.read(|cx| {
            let s = state.read(cx);
            (s.registry.clone(), s.hint_presenter.clone())
        });

        // CTX_INSPECTOR is active on InspectorWindow, not on an unrelated window.
        let inspector_bindings =
            cx.read(|cx| registry.read(cx).active_bindings(inspector_window_id));
        assert!(
            inspector_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_INSPECTOR)
        );
        let other_bindings = cx.read(|cx| registry.read(cx).active_bindings(other_window_id));
        assert!(
            !other_bindings
                .groups
                .iter()
                .any(|g| g.context_id == CTX_INSPECTOR)
        );

        // Pressing Cmd+D routes to InspectorAction::ToggleLock on InspectorWindow.
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);
        assert!(!state.read_with(&vcx, |s, _| s.inspector_locked));
        vcx.simulate_keystrokes("cmd-d");
        vcx.run_until_parked();
        assert!(state.read_with(&vcx, |s, _| s.inspector_locked));

        // While locked, inspector edits are ignored.
        let x_before = state.read_with(&vcx, |s, _| s.selected_object().unwrap().x);
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| s.nudge_selected_object(10.0, 0.0, cx));
        });
        assert_eq!(
            state.read_with(&vcx, |s, _| s.selected_object().unwrap().x),
            x_before
        );

        // Unlocking allows edits again.
        vcx.simulate_keystrokes("cmd-d");
        vcx.run_until_parked();
        assert!(!state.read_with(&vcx, |s, _| s.inspector_locked));
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| s.nudge_selected_object(10.0, 0.0, cx));
        });
        assert_eq!(
            state.read_with(&vcx, |s, _| s.selected_object().unwrap().x),
            x_before + 10.0
        );

        // Programmatic dispatch resets rotation and shows toast on shared ShortcutHintPresenter.
        vcx.update(|_, cx| {
            state.update(cx, |s, cx| {
                s.rotation_deg = 45.0;
                cx.notify();
            });
        });
        handle
            .update(&mut vcx, |_, window, cx| {
                GpuiShortcutRegistry::dispatch_action(
                    &registry,
                    &ActionRef::new(CTX_INSPECTOR, InspectorAction::ResetTransform.id()),
                    Some(window),
                    cx,
                );
            })
            .unwrap();
        vcx.run_until_parked();

        assert_eq!(state.read_with(&vcx, |s, _| s.rotation_deg), 0.0);
        let active_toast = presenter.read_with(&vcx, |p, _| p.active_toast().cloned());
        let toast = active_toast.expect("shared HUD presenter must show toast for Inspector");
        assert_eq!(toast.target_window, Some(inspector_window_id));
        assert_eq!(toast.context.action_name, "Reset Transform");
    }
}
