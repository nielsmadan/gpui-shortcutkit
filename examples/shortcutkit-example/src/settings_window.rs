use std::collections::HashSet;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, prelude::FluentBuilder as _,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::switch::Switch;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_shortcutkit::action::{ActionRef, ShortcutAction};
use gpui_shortcutkit::conflicts::ConflictSeverity;
use gpui_shortcutkit::persistence::ShortcutReloadResult;
use gpui_shortcutkit::persistence::toml_store::encode_toml;
use gpui_shortcutkit::shortcut::Platform;
use gpui_shortcutkit::{
    ContextLayout, GlobalBindingStatus, KeyBindingsLegendView, KeyBindingsPresentation,
    KeyBindingsStyle, KeyBindingsView, LegendColumns, LegendEntryLayout, LegendOptions,
    LegendShortcutStyle, LegendSize, LegendStyle, ShortcutBindingEditor, ShortcutHost,
    ShortcutPreferencesView, describe_conflict,
};

use crate::actions::{
    AppAction, CTX_APP, CTX_CANVAS_SELECT, CTX_CANVAS_SHARED, CTX_GLOBAL, CTX_INSPECTOR,
    CTX_SIDEBAR, GlobalAction,
};
use crate::model::ExampleAppState;

const SETTINGS_TABS: [&str; 6] = [
    "Regular",
    "Dense",
    "Drop-in",
    "Legend",
    "Quick Setup",
    "Diagnostics",
];

fn legend_showcase_contexts() -> HashSet<String> {
    [
        CTX_APP,
        CTX_CANVAS_SHARED,
        CTX_CANVAS_SELECT,
        CTX_SIDEBAR,
        CTX_INSPECTOR,
        CTX_GLOBAL,
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub struct SettingsWindow {
    state: Entity<ExampleAppState>,
    selected_tab: usize,
    regular_layout: ContextLayout,
    regular_search: bool,
    regular_view: Entity<KeyBindingsView>,
    dense_view: Entity<KeyBindingsView>,
    drop_in_view: Entity<ShortcutPreferencesView>,
    legend_style: LegendStyle,
    legend_options: LegendOptions,
    legend_view: Entity<KeyBindingsLegendView>,
    quick_editors: Vec<Entity<ShortcutBindingEditor>>,
    diagnostics_status: Option<String>,
    dump_output: Option<String>,
    toml_preview: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsWindow {
    pub fn new(
        state: Entity<ExampleAppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (registry, global_activator) = {
            let s = state.read(cx);
            (s.registry.clone(), s.global_activator.clone())
        };

        let regular_layout = ContextLayout::Stacked;
        let regular_search = true;
        let regular_view = cx.new(|cx| {
            KeyBindingsView::new(
                registry.clone(),
                None,
                KeyBindingsPresentation::Standalone {
                    search: regular_search,
                    layout: regular_layout,
                },
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
        });

        let dense_view = cx.new(|cx| {
            KeyBindingsView::new(
                registry.clone(),
                None,
                KeyBindingsPresentation::Standalone {
                    search: true,
                    layout: ContextLayout::Stacked,
                },
                KeyBindingsStyle::Dense,
                window,
                cx,
            )
        });

        let drop_in_view = cx.new(|cx| {
            ShortcutPreferencesView::new(
                registry.clone(),
                KeyBindingsPresentation::Standalone {
                    search: true,
                    layout: ContextLayout::Picker,
                },
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
        });

        let legend_style = LegendStyle::Panel;
        let legend_options = LegendOptions::default()
            .with_columns(LegendColumns::Fixed(2))
            .with_size(LegendSize::Medium);
        let legend_view = cx.new(|cx| {
            KeyBindingsLegendView::live(
                registry.clone(),
                legend_style,
                Some(legend_showcase_contexts()),
                legend_options.clone(),
                cx,
            )
        });

        let quick_actions = [
            ActionRef::new(CTX_APP, AppAction::OpenCommandPalette.id()),
            ActionRef::new(CTX_APP, AppAction::ToggleLegend.id()),
            ActionRef::new(CTX_APP, AppAction::FireConfetti.id()),
            ActionRef::new(CTX_APP, AppAction::NewProject.id()),
            ActionRef::new(CTX_GLOBAL, GlobalAction::OpenCommandPanel.id()),
            ActionRef::new(CTX_GLOBAL, GlobalAction::ActivateAndConfetti.id()),
        ];
        let quick_editors = quick_actions
            .into_iter()
            .map(|action_ref| {
                cx.new(|cx| ShortcutBindingEditor::new(registry.clone(), action_ref, window, cx))
            })
            .collect();

        let state_sub = cx.observe(&state, |_, _, cx| cx.notify());
        let registry_sub = cx.observe(&registry, |_, _, cx| cx.notify());
        let global_sub = cx.observe(&global_activator, |_, _, cx| cx.notify());

        Self {
            state,
            selected_tab: 0,
            regular_layout,
            regular_search,
            regular_view,
            dense_view,
            drop_in_view,
            legend_style,
            legend_options,
            legend_view,
            quick_editors,
            diagnostics_status: None,
            dump_output: None,
            toml_preview: None,
            _subscriptions: vec![state_sub, registry_sub, global_sub],
        }
    }

    pub fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < SETTINGS_TABS.len() && self.selected_tab != index {
            self.selected_tab = index;
            cx.notify();
        }
    }

    fn rebuild_regular_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let presentation = KeyBindingsPresentation::Standalone {
            search: self.regular_search,
            layout: self.regular_layout,
        };
        self.regular_view = cx.new(|cx| {
            KeyBindingsView::new(
                registry,
                None,
                presentation,
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
        });
        cx.notify();
    }

    fn sync_legend_view(&self, cx: &mut Context<Self>) {
        let style = self.legend_style;
        let options = self.legend_options.clone();
        self.legend_view.update(cx, |legend, cx| {
            legend.set_style(style, cx);
            legend.set_options(options, cx);
        });
    }

    pub fn reload_store(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let result = registry.update(cx, |reg, cx| reg.reload(cx));
        self.state
            .update(cx, |s, cx| s.sync_conflict_demo_seeded(cx));
        self.diagnostics_status = Some(match result {
            ShortcutReloadResult::Reloaded => "Reloaded shortcuts from disk.".to_string(),
            ShortcutReloadResult::PendingSaveFailed(err) => {
                format!("Pending save failed before reload: {err}")
            }
            ShortcutReloadResult::LoadFailed(err) => format!("Reload failed: {err}"),
            ShortcutReloadResult::MigrationFailed(msg) => format!("Migration failed: {msg}"),
            ShortcutReloadResult::ReloadedWithWritebackFailure(err) => {
                format!("Reloaded, but migration writeback failed: {err}")
            }
        });
        self.refresh_raw_previews(cx);
        cx.notify();
    }

    pub fn clear_store(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let result = registry.update(cx, |reg, cx| reg.clear_store(cx));
        self.state
            .update(cx, |s, cx| s.sync_conflict_demo_seeded(cx));
        self.diagnostics_status = Some(match result {
            Ok(()) => "Cleared persisted shortcuts store.".to_string(),
            Err(err) => format!("Clear store failed: {err}"),
        });
        self.refresh_raw_previews(cx);
        cx.notify();
    }

    pub fn dump_raw_state(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let raw = registry.read(cx).core().raw_state();
        self.dump_output = Some(raw.debug_description());
        self.diagnostics_status = Some("Dumped RawState::debug_description.".to_string());
        cx.notify();
    }

    pub fn export_toml_preview(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let raw = registry.read(cx).core().raw_state();
        match encode_toml(&raw) {
            Ok(toml) => {
                let text = if toml.trim().is_empty() {
                    "# (empty — using default shortcuts)".to_string()
                } else {
                    toml
                };
                self.toml_preview = Some(text);
                self.diagnostics_status = Some("Generated TOML preview.".to_string());
            }
            Err(err) => {
                self.diagnostics_status = Some(format!("TOML export failed: {err}"));
            }
        }
        cx.notify();
    }

    fn refresh_raw_previews(&mut self, cx: &mut Context<Self>) {
        let registry = self.state.read(cx).registry.clone();
        let raw = registry.read(cx).core().raw_state();
        if self.dump_output.is_some() {
            self.dump_output = Some(raw.debug_description());
        }
        if self.toml_preview.is_some()
            && let Ok(toml) = encode_toml(&raw)
        {
            self.toml_preview = Some(if toml.trim().is_empty() {
                "# (empty — using default shortcuts)".to_string()
            } else {
                toml
            });
        }
    }

    fn render_regular_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let registry = self.state.read(cx).registry.clone();
        let hints_enabled = registry.read(cx).hints_enabled();
        let border = cx.theme().border;
        let secondary = cx.theme().secondary;
        let weak_layout = cx.weak_entity();
        let weak_search = cx.weak_entity();
        let reg_hints = registry;

        let layout_idx = match self.regular_layout {
            ContextLayout::Stacked => 0,
            ContextLayout::Picker => 1,
        };

        v_flex()
            .size_full()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(secondary)
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                TabBar::new("settings-regular-layout")
                                    .segmented()
                                    .small()
                                    .selected_index(layout_idx)
                                    .on_click(move |idx, window, cx| {
                                        let next = if *idx == 0 {
                                            ContextLayout::Stacked
                                        } else {
                                            ContextLayout::Picker
                                        };
                                        let _ = weak_layout.update(cx, |this, cx| {
                                            if this.regular_layout != next {
                                                this.regular_layout = next;
                                                this.rebuild_regular_view(window, cx);
                                            }
                                        });
                                    })
                                    .child(Tab::new().label("Stacked"))
                                    .child(Tab::new().label("Picker")),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().child("Search"))
                                    .child(
                                        Switch::new("settings-regular-search")
                                            .checked(self.regular_search)
                                            .on_change(move |checked, window, cx| {
                                                let _ = weak_search.update(cx, |this, cx| {
                                                    if this.regular_search != *checked {
                                                        this.regular_search = *checked;
                                                        this.rebuild_regular_view(window, cx);
                                                    }
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().child("Shortcut hints"))
                            .child(
                                Switch::new("settings-regular-hints")
                                    .checked(hints_enabled)
                                    .on_change(move |checked, _, cx| {
                                        reg_hints.update(cx, |reg, cx| {
                                            reg.set_hints_enabled(*checked, cx);
                                        });
                                    }),
                            ),
                    ),
            )
            .child(div().flex_1().min_h_0().child(self.regular_view.clone()))
            .into_any_element()
    }

    fn render_legend_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let secondary = cx.theme().secondary;
        let weak_style = cx.weak_entity();
        let weak_cols = cx.weak_entity();
        let weak_size = cx.weak_entity();
        let weak_layout = cx.weak_entity();
        let weak_shortcut_style = cx.weak_entity();
        let weak_compact = cx.weak_entity();

        let style_idx = match self.legend_style {
            LegendStyle::Panel => 0,
            LegendStyle::Sheet => 1,
            LegendStyle::Embedded => 2,
        };
        let cols_idx = match self.legend_options.columns {
            LegendColumns::Single => 0,
            LegendColumns::Fixed(_) => 1,
            LegendColumns::Auto { .. } => 2,
        };
        let size_idx = match self.legend_options.size {
            LegendSize::Small => 0,
            LegendSize::Medium => 1,
            LegendSize::Large => 2,
            LegendSize::ExtraLarge => 3,
        };
        let entry_layout_idx = match self.legend_options.entry_layout {
            LegendEntryLayout::ShortcutLeading => 0,
            LegendEntryLayout::LabelLeading => 1,
        };
        let shortcut_style_idx = match self.legend_options.shortcut_style {
            LegendShortcutStyle::Compact => 0,
            LegendShortcutStyle::Text => 1,
        };

        v_flex()
            .size_full()
            .gap_3()
            .child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(secondary)
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_3()
                            .items_center()
                            .child(
                                TabBar::new("settings-legend-style")
                                    .segmented()
                                    .small()
                                    .selected_index(style_idx)
                                    .on_click(move |idx, _, cx| {
                                        let next = match *idx {
                                            0 => LegendStyle::Panel,
                                            1 => LegendStyle::Sheet,
                                            _ => LegendStyle::Embedded,
                                        };
                                        let _ = weak_style.update(cx, |this, cx| {
                                            this.legend_style = next;
                                            this.sync_legend_view(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(Tab::new().label("Panel"))
                                    .child(Tab::new().label("Sheet"))
                                    .child(Tab::new().label("Embedded")),
                            )
                            .child(
                                TabBar::new("settings-legend-cols")
                                    .segmented()
                                    .small()
                                    .selected_index(cols_idx)
                                    .on_click(move |idx, _, cx| {
                                        let next = match *idx {
                                            0 => LegendColumns::Single,
                                            1 => LegendColumns::Fixed(2),
                                            _ => LegendColumns::Auto { min_width: 220.0 },
                                        };
                                        let _ = weak_cols.update(cx, |this, cx| {
                                            this.legend_options.columns = next;
                                            this.sync_legend_view(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(Tab::new().label("1 Col"))
                                    .child(Tab::new().label("2 Cols"))
                                    .child(Tab::new().label("Auto")),
                            )
                            .child(
                                TabBar::new("settings-legend-size")
                                    .segmented()
                                    .small()
                                    .selected_index(size_idx)
                                    .on_click(move |idx, _, cx| {
                                        let next = match *idx {
                                            0 => LegendSize::Small,
                                            1 => LegendSize::Medium,
                                            2 => LegendSize::Large,
                                            _ => LegendSize::ExtraLarge,
                                        };
                                        let _ = weak_size.update(cx, |this, cx| {
                                            this.legend_options.size = next;
                                            this.sync_legend_view(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(Tab::new().label("S"))
                                    .child(Tab::new().label("M"))
                                    .child(Tab::new().label("L"))
                                    .child(Tab::new().label("XL")),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_3()
                            .items_center()
                            .child(
                                TabBar::new("settings-legend-entry-layout")
                                    .segmented()
                                    .small()
                                    .selected_index(entry_layout_idx)
                                    .on_click(move |idx, _, cx| {
                                        let next = if *idx == 0 {
                                            LegendEntryLayout::ShortcutLeading
                                        } else {
                                            LegendEntryLayout::LabelLeading
                                        };
                                        let _ = weak_layout.update(cx, |this, cx| {
                                            this.legend_options.entry_layout = next;
                                            this.sync_legend_view(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(Tab::new().label("Shortcut First"))
                                    .child(Tab::new().label("Label First")),
                            )
                            .child(
                                TabBar::new("settings-legend-shortcut-style")
                                    .segmented()
                                    .small()
                                    .selected_index(shortcut_style_idx)
                                    .on_click(move |idx, _, cx| {
                                        let next = if *idx == 0 {
                                            LegendShortcutStyle::Compact
                                        } else {
                                            LegendShortcutStyle::Text
                                        };
                                        let _ = weak_shortcut_style.update(cx, |this, cx| {
                                            this.legend_options.shortcut_style = next;
                                            this.sync_legend_view(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(Tab::new().label("Kbd Badges"))
                                    .child(Tab::new().label("Plain Text")),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().child("Compact strip"))
                                    .child(
                                        Switch::new("settings-legend-compact")
                                            .checked(self.legend_options.compact)
                                            .on_change(move |checked, _, cx| {
                                                let _ = weak_compact.update(cx, |this, cx| {
                                                    this.legend_options.compact = *checked;
                                                    this.sync_legend_view(cx);
                                                    cx.notify();
                                                });
                                            }),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .id("settings-legend-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.legend_view.clone()),
            )
            .into_any_element()
    }

    fn render_quick_setup_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mut list = v_flex()
            .id("settings-quick-setup-list")
            .size_full()
            .gap_2()
            .overflow_y_scroll()
            .child(div().text_xs().text_color(muted).child(
                "Standalone ShortcutBindingEditor rows for onboarding or focused settings panels.",
            ));
        for editor in &self.quick_editors {
            list = list.child(editor.clone());
        }
        list.into_any_element()
    }

    fn render_diagnostics_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let (store_path, registry, global_activator, global_error, conflict_seeded) = {
            let s = self.state.read(cx);
            (
                s.store_path.clone(),
                s.registry.clone(),
                s.global_activator.clone(),
                s.global_activator_error.clone(),
                s.conflict_demo_seeded,
            )
        };
        let conflicts = registry.read(cx).conflicts().to_vec();
        let global_statuses: Vec<_> = global_activator
            .read(cx)
            .status()
            .iter()
            .map(|(id, status)| (id.clone(), *status))
            .collect();

        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let secondary = cx.theme().secondary;
        let danger = cx.theme().danger;
        let warning = cx.theme().warning;

        let weak_reload = cx.weak_entity();
        let weak_clear = cx.weak_entity();
        let weak_dump = cx.weak_entity();
        let weak_toml = cx.weak_entity();
        let state_conflict = self.state.clone();

        let mut conflict_rows = v_flex().w_full().gap_1();
        if conflicts.is_empty() {
            conflict_rows = conflict_rows.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("No active shortcut conflicts."),
            );
        } else {
            let platform = Platform::current();
            for conflict in &conflicts {
                let color = match conflict.severity() {
                    ConflictSeverity::Error => danger,
                    ConflictSeverity::Warning => warning,
                };
                let badge = match conflict.severity() {
                    ConflictSeverity::Error => "ERROR",
                    ConflictSeverity::Warning => "WARN",
                };
                conflict_rows = conflict_rows.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(secondary)
                        .items_start()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .child(badge),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .child(describe_conflict(conflict, platform)),
                        ),
                );
            }
        }

        let mut global_rows = v_flex().w_full().gap_1();
        if let Some(err) = global_error {
            global_rows = global_rows.child(
                div()
                    .text_xs()
                    .text_color(warning)
                    .child(format!("Activator unavailable: {err}")),
            );
        }
        if global_statuses.is_empty() {
            global_rows = global_rows.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("No global hotkey registrations active."),
            );
        } else {
            for (binding_id, status) in global_statuses {
                let status_label = match status {
                    GlobalBindingStatus::Registered => "Registered",
                    GlobalBindingStatus::Paused => "Paused",
                    GlobalBindingStatus::UnsupportedTrigger => "Unsupported trigger",
                    GlobalBindingStatus::ShadowedBySystem => "Shadowed by system",
                    GlobalBindingStatus::Failed(reason) => match reason {
                        gpui_shortcutkit::GlobalFailureReason::RegistrationRejected => {
                            "Registration rejected"
                        }
                        gpui_shortcutkit::GlobalFailureReason::ReregistrationFailed => {
                            "Re-registration failed"
                        }
                    },
                };
                global_rows = global_rows.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(secondary)
                        .child(div().text_xs().child(format!(
                            "{}.{} [slot {}]",
                            binding_id.action_ref.context_id,
                            binding_id.action_ref.action_id,
                            binding_id.slot_index
                        )))
                        .child(div().text_xs().text_color(muted).child(status_label)),
                );
            }
        }

        v_flex()
            .id("settings-diagnostics-scroll")
            .size_full()
            .gap_3()
            .overflow_y_scroll()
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
                            .text_color(muted)
                            .child(format!("Store path: {}", store_path.display())),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("diag-reload")
                                    .small()
                                    .outline()
                                    .label("Reload")
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_reload
                                            .update(cx, |this, cx| this.reload_store(cx));
                                    }),
                            )
                            .child(
                                Button::new("diag-clear")
                                    .small()
                                    .danger()
                                    .label("Clear Store")
                                    .on_click(move |_, _, cx| {
                                        let _ =
                                            weak_clear.update(cx, |this, cx| this.clear_store(cx));
                                    }),
                            )
                            .child(
                                Button::new("diag-dump")
                                    .small()
                                    .outline()
                                    .label("Dump RawState")
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_dump
                                            .update(cx, |this, cx| this.dump_raw_state(cx));
                                    }),
                            )
                            .child(
                                Button::new("diag-toml")
                                    .small()
                                    .outline()
                                    .label("Export TOML")
                                    .on_click(move |_, _, cx| {
                                        let _ = weak_toml
                                            .update(cx, |this, cx| this.export_toml_preview(cx));
                                    }),
                            )
                            .child(
                                Button::new("diag-conflict-demo")
                                    .small()
                                    .ghost()
                                    .label(if conflict_seeded {
                                        "Clear Conflict Demo"
                                    } else {
                                        "Seed Conflict Demo"
                                    })
                                    .on_click(move |_, _, cx| {
                                        state_conflict.update(cx, |s, cx| {
                                            if s.conflict_demo_seeded {
                                                s.clear_conflict_demo(cx);
                                            } else {
                                                s.seed_conflict_demo(cx);
                                            }
                                        });
                                    }),
                            ),
                    )
                    .when_some(self.diagnostics_status.clone(), |el, msg| {
                        el.child(div().text_xs().text_color(muted).child(msg))
                    }),
            )
            .when_some(self.dump_output.clone(), |el, dump| {
                el.child(
                    v_flex()
                        .w_full()
                        .p_3()
                        .gap_1()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("RawState::debug_description"),
                        )
                        .child(
                            div()
                                .w_full()
                                .p_2()
                                .rounded_sm()
                                .bg(secondary)
                                .text_xs()
                                .child(dump),
                        ),
                )
            })
            .when_some(self.toml_preview.clone(), |el, toml| {
                el.child(
                    v_flex()
                        .w_full()
                        .p_3()
                        .gap_1()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Exported TOML Preview"),
                        )
                        .child(
                            div()
                                .w_full()
                                .p_2()
                                .rounded_sm()
                                .bg(secondary)
                                .text_xs()
                                .child(toml),
                        ),
                )
            })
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
                            .child(format!("Live Conflicts ({})", conflicts.len())),
                    )
                    .child(conflict_rows),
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
                            .child("Global Hotkey Status"),
                    )
                    .child(global_rows),
            )
            .into_any_element()
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let registry = self.state.read(cx).registry.clone();
        let border = cx.theme().border;
        let bg = cx.theme().background;
        let weak = cx.weak_entity();

        let mut tab_bar = TabBar::new("settings-window-tabs")
            .segmented()
            .small()
            .selected_index(self.selected_tab)
            .on_click(move |idx, _, cx| {
                let _ = weak.update(cx, |this, cx| this.select_tab(*idx, cx));
            });
        for title in SETTINGS_TABS {
            tab_bar = tab_bar.child(Tab::new().label(title));
        }

        let body: AnyElement = match self.selected_tab {
            0 => self.render_regular_tab(cx),
            1 => self.dense_view.clone().into_any_element(),
            2 => self.drop_in_view.clone().into_any_element(),
            3 => self.render_legend_tab(cx),
            4 => self.render_quick_setup_tab(cx),
            _ => self.render_diagnostics_tab(cx),
        };

        let content = v_flex()
            .size_full()
            .bg(bg)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(border)
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Shortcut Settings"),
                    )
                    .child(tab_bar),
            )
            .child(div().flex_1().min_h_0().p_4().child(body));

        ShortcutHost::new(registry, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext, WindowHandle};
    use gpui_component::Root;
    use gpui_shortcutkit::shortcut::Shortcut;

    fn open_settings_window(
        cx: &mut TestAppContext,
    ) -> (
        tempfile::TempDir,
        WindowHandle<Root>,
        Entity<ExampleAppState>,
        Entity<SettingsWindow>,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("shortcuts.toml");
        let state =
            cx.update(|cx| ExampleAppState::bootstrap_with_path(store_path, false, false, cx));
        let state_for_win = state.clone();
        let mut settings_slot: Option<Entity<SettingsWindow>> = None;
        let handle = cx.add_window(|window, cx| {
            let view = cx.new(|cx| SettingsWindow::new(state_for_win, window, cx));
            settings_slot = Some(view.clone());
            window.activate_window();
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        (dir, handle, state, settings_slot.unwrap())
    }

    #[gpui::test]
    fn settings_window_mounts_all_tabs_and_runs_diagnostics(cx: &mut TestAppContext) {
        let (_dir, handle, state, settings) = open_settings_window(cx);
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);

        for tab_idx in 0..SETTINGS_TABS.len() {
            vcx.update(|_, cx| {
                settings.update(cx, |this, cx| this.select_tab(tab_idx, cx));
            });
            vcx.run_until_parked();
        }

        // Customize a shortcut, dump RawState, export TOML, then clear store.
        let registry = state.read_with(&vcx, |s, _| s.registry.clone());
        let action = ActionRef::new(CTX_APP, AppAction::FireConfetti.id());
        let custom = Shortcut::parse_ascii("opt+cmd+j").unwrap();
        vcx.update(|_, cx| {
            registry.update(cx, |reg, cx| {
                reg.set_shortcuts(&action, vec![custom.clone()], cx)
                    .unwrap();
                reg.flush_pending_save_now(cx);
            });
            settings.update(cx, |this, cx| {
                this.dump_raw_state(cx);
                this.export_toml_preview(cx);
            });
        });
        vcx.run_until_parked();

        let (dump, toml) = settings.read_with(&vcx, |this, _| {
            (this.dump_output.clone(), this.toml_preview.clone())
        });
        assert!(dump.as_deref().unwrap().contains("fire_confetti"));
        assert!(toml.as_deref().unwrap().contains("fire_confetti"));

        vcx.update(|_, cx| {
            settings.update(cx, |this, cx| this.clear_store(cx));
        });
        vcx.run_until_parked();
        assert!(!registry.read_with(&vcx, |reg, _| reg.is_customized(&action)));
    }
}
