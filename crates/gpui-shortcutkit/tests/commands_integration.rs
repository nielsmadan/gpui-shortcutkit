#![cfg(feature = "commands")]

mod common;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, Keystroke, Modifiers, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window, div, point, px,
};
use gpui_component::{Root, WindowExt as _, h_flex};
use gpui_shortcutkit::action::ActionRef;
use gpui_shortcutkit::commands::{
    CommandPalette, CommandPaletteAppearance, CommandPaletteFont, CommandPalettePanel,
    CommandPalettePanelState, CommandPaletteSize, CommandPaletteView, CommandPresentationSession,
    CommandProvider, CommandSourceError, EscapeOutcome, GpuiCommand, GpuiCommandAction,
    open_command_palette_sheet,
};
use gpui_shortcutkit::context::ContextSpec;
use gpui_shortcutkit::core::define_actions;
use gpui_shortcutkit::core::headless::{Command, CommandId};
use gpui_shortcutkit::core_registry::ShortcutRegistry;
use gpui_shortcutkit::host::ShortcutHost;
use gpui_shortcutkit::registry::{GpuiShortcutRegistry, init_registry};

define_actions! {
    enum AppAction {
        NewDoc {
            id: "new_doc",
            display_name: "New Document",
            defaults: ["cmd+n"],
            search_keywords: ["create", "file"],
        },
        Alpha {
            id: "alpha",
            display_name: "Alpha Action",
            defaults: ["a"],
        },
    }
}

define_actions! {
    enum CanvasAction {
        DrawRect {
            id: "draw_rect",
            display_name: "Draw Rectangle",
            defaults: ["r"],
            search_keywords: ["shape", "box"],
        },
    }
}

struct Shell {
    registry: Entity<GpuiShortcutRegistry>,
    focus_handle: FocusHandle,
}

impl Focusable for Shell {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        ShortcutHost::new(
            self.registry.clone(),
            div().track_focus(&self.focus_handle).size_full(),
        )
    }
}

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

struct DynamicProvider {
    source_id: String,
    items: Rc<RefCell<Vec<(String, String)>>>,
    counter: Rc<Cell<usize>>,
}

impl CommandProvider for DynamicProvider {
    fn commands(&self, query: &str, _cx: &App) -> Vec<GpuiCommand> {
        let counter = Rc::clone(&self.counter);
        self.items
            .borrow()
            .iter()
            .map(|(id, name)| {
                let counter = Rc::clone(&counter);
                let subtitle = if query.is_empty() {
                    "Dynamic".to_string()
                } else {
                    format!("Query: {query}")
                };
                Command {
                    id: CommandId::Custom {
                        source_id: self.source_id.clone(),
                        command_id: id.clone(),
                    },
                    display_name: name.clone(),
                    subtitle: Some(subtitle),
                    keywords: Vec::new(),
                    shortcut: None,
                    execute: GpuiCommandAction::custom(move |_, _| {
                        counter.set(counter.get() + 1);
                    }),
                }
            })
            .collect()
    }
}

struct InvalidProvider;

impl CommandProvider for InvalidProvider {
    fn commands(&self, _query: &str, _cx: &App) -> Vec<GpuiCommand> {
        vec![Command {
            id: CommandId::Custom {
                source_id: "wrong".to_string(),
                command_id: "bad".to_string(),
            },
            display_name: "Bad Command".to_string(),
            subtitle: None,
            keywords: Vec::new(),
            shortcut: None,
            execute: GpuiCommandAction::custom(|_, _| {}),
        }]
    }
}

type CreatedPalette = (Entity<GpuiShortcutRegistry>, Entity<CommandPalette>);

fn setup_window_and_palette(
    cx: &mut TestAppContext,
) -> (
    gpui::WindowHandle<Root>,
    Entity<GpuiShortcutRegistry>,
    Entity<CommandPalette>,
) {
    cx.update(gpui_component::init);
    let created: Rc<RefCell<Option<CreatedPalette>>> = Rc::new(RefCell::new(None));
    let created_cb = Rc::clone(&created);

    let handle = cx.add_window(|window, cx| {
        let core = ShortcutRegistry::new(
            vec![
                ContextSpec::global::<AppAction>("app")
                    .display_name("App")
                    .build(),
                ContextSpec::local::<CanvasAction>("canvas")
                    .display_name("Canvas")
                    .build(),
            ],
            Vec::<BTreeSet<String>>::new(),
        )
        .unwrap();
        let registry = cx.new(|_| GpuiShortcutRegistry::new(core));
        init_registry(registry.clone(), cx);
        let palette = cx.new(|cx| CommandPalette::new(registry.clone(), cx));
        let shell = cx.new(|cx| Shell {
            registry: registry.clone(),
            focus_handle: cx.focus_handle(),
        });
        *created_cb.borrow_mut() = Some((registry, palette));
        window.activate_window();
        Root::new(shell, window, cx)
    });
    cx.run_until_parked();
    let (registry, palette) = created.borrow_mut().take().unwrap();
    (handle, registry, palette)
}

#[gpui::test]
fn sheet_executes_registry_command_once_and_fires_on_dismiss_once(cx: &mut TestAppContext) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let new_doc_fired = Rc::new(Cell::new(0usize));
    let fired_cb = Rc::clone(&new_doc_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::NewDoc, move |_, _, _| {
            fired_cb.set(fired_cb.get() + 1);
        });
    });

    let dismiss_count = Rc::new(Cell::new(0usize));
    let dismiss_cb = Rc::clone(&dismiss_count);
    let window_id = window_handle.window_id();
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                move |_, _| {
                    dismiss_cb.set(dismiss_cb.get() + 1);
                },
            )
        })
        .unwrap();
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
    assert!(registry.read_with(&vcx, |r, _| r.is_window_owned(window_id)));

    vcx.update(|window, cx| window.draw(cx).clear(cx));
    view.update(&mut vcx, |v, cx| {
        assert!(
            v.session_mut()
                .select(&CommandId::Action(ActionRef::new("app", "new_doc")))
        );
        cx.notify();
    });

    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(new_doc_fired.get(), 1);
    assert_eq!(dismiss_count.get(), 1);
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_owned(window_id)));
    assert!(
        !window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
}

#[gpui::test]
fn sheet_two_step_escape_clears_query_before_dismissing(cx: &mut TestAppContext) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let window_id = window_handle.window_id();
    let dismiss_count = Rc::new(Cell::new(0usize));
    let dismiss_cb = Rc::clone(&dismiss_count);
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                move |_, _| {
                    dismiss_cb.set(dismiss_cb.get() + 1);
                },
            )
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    window_handle
        .update(&mut vcx, |_, window, cx| {
            view.update(cx, |v, cx| v.set_query("doc", window, cx));
        })
        .unwrap();
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().query().to_string()),
        "doc"
    );

    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().query().to_string()),
        ""
    );
    assert_eq!(dismiss_count.get(), 0);
    assert!(registry.read_with(&vcx, |r, _| r.is_window_owned(window_id)));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );

    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(dismiss_count.get(), 1);
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_owned(window_id)));
    assert!(
        !window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
}

#[gpui::test]
fn typing_in_palette_suppresses_local_shortcuts_until_dismissed(cx: &mut TestAppContext) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let window_id = window_handle.window_id();
    let _canvas_guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();
    let rect_fired = Rc::new(Cell::new(0usize));
    let rect_cb = Rc::clone(&rect_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::DrawRect, move |_, _, _| {
            rect_cb.set(rect_cb.get() + 1);
        });
    });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                |_, _| {},
            )
        })
        .unwrap();
    // Search input must be focused immediately upon opening without manual refocus.
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| {
                view.read(cx)
                    .search_input()
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            })
            .unwrap()
    );
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    vcx.simulate_keystrokes("r");
    vcx.run_until_parked();
    assert_eq!(rect_fired.get(), 0);
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().query().to_string()),
        "r"
    );

    // First Escape clears "r", second Escape closes palette and releases ownership.
    vcx.simulate_keystrokes("escape");
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert_eq!(rect_fired.get(), 0);

    vcx.simulate_keystrokes("r");
    vcx.run_until_parked();
    assert_eq!(rect_fired.get(), 1);
}

#[gpui::test]
fn session_rejects_stale_row_after_context_switch_and_preserves_selection_on_invalidate(
    cx: &mut TestAppContext,
) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let window_id = window_handle.window_id();
    let app_action_fired = Rc::new(Cell::new(0usize));
    let canvas_action_fired = Rc::new(Cell::new(0usize));
    let app_cb = Rc::clone(&app_action_fired);
    let canvas_cb = Rc::clone(&canvas_action_fired);

    let items = Rc::new(RefCell::new(vec![
        ("one".to_string(), "Tip One".to_string()),
        ("two".to_string(), "Tip Two".to_string()),
    ]));
    let dynamic_fired = Rc::new(Cell::new(0usize));

    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::NewDoc, move |_, _, _| {
            app_cb.set(app_cb.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::DrawRect, move |_, _, _| {
            canvas_cb.set(canvas_cb.get() + 1);
        });
    });

    let items_provider = Rc::clone(&items);
    let dynamic_cb = Rc::clone(&dynamic_fired);
    palette.update(cx, |p, cx| {
        p.add_command_provider(
            "tips",
            DynamicProvider {
                source_id: "tips".to_string(),
                items: items_provider,
                counter: dynamic_cb,
            },
            cx,
        )
        .unwrap();
        p.add_command_provider("bad", InvalidProvider, cx).unwrap();
    });

    let diagnostics = palette.read_with(cx, |p, cx| p.source_diagnostics("", cx));
    assert_eq!(
        diagnostics,
        vec![CommandSourceError::NamespaceMismatch {
            source_id: "bad".to_string(),
            found: "wrong".to_string(),
        }]
    );

    let canvas_guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();

    let mut session_a = CommandPresentationSession::new(palette.clone(), window_id);
    let mut session_b = CommandPresentationSession::new(palette.clone(), window_id);
    cx.update(|cx| {
        session_a.begin(cx);
        session_b.begin(cx);
        assert!(session_a.update_query("rect", cx));
        assert!(session_b.update_query("tip", cx));
    });
    assert_eq!(session_a.query(), "rect");
    assert_eq!(session_b.query(), "tip");

    let tip_two = CommandId::Custom {
        source_id: "tips".to_string(),
        command_id: "two".to_string(),
    };
    assert!(session_b.select(&tip_two));
    items
        .borrow_mut()
        .insert(0, ("zero".to_string(), "Tip Zero".to_string()));
    palette.update(cx, |p, cx| p.invalidate_commands(cx));
    cx.update(|cx| session_b.refresh(false, cx));
    assert_eq!(session_b.selected_id(), Some(&tip_two));

    // Deactivate canvas so DrawRect becomes stale before Enter executes session_a.
    cx.update(|cx| canvas_guard.deactivate(cx));
    let draw_rect_id = CommandId::Action(ActionRef::new("canvas", "draw_rect"));
    assert_eq!(session_a.selected_id(), Some(&draw_rect_id));
    let executed = window_handle
        .update(cx, |_, window, cx| session_a.execute_selected(window, cx))
        .unwrap();
    assert!(!executed);
    assert_eq!(canvas_action_fired.get(), 0);
    assert_eq!(app_action_fired.get(), 0);
    assert!(session_a.is_active());

    // Two-step Escape on session_b clears query then dismisses.
    cx.update(|cx| {
        assert_eq!(session_b.handle_escape(cx), EscapeOutcome::ClearedQuery);
        assert_eq!(session_b.query(), "");
        assert_eq!(session_b.handle_escape(cx), EscapeOutcome::Dismiss);
        assert!(!session_b.is_active());
    });
}

#[gpui::test]
fn panel_lifecycle_preserves_query_applies_appearance_live_and_resets_on_reopen(
    cx: &mut TestAppContext,
) {
    let (_main_window, _registry, palette) = setup_window_and_palette(cx);
    let panel = CommandPalettePanel::new(palette, CommandPaletteAppearance::default());
    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
    assert!(!panel.is_visible());

    cx.update(|cx| panel.show(cx));
    assert_eq!(panel.state(), CommandPalettePanelState::Opening);
    cx.run_until_parked();
    assert!(panel.is_visible());

    let first_handle = panel.window_handle().expect("panel window handle");
    let first_view = panel.view().expect("panel view");
    let mut vcx = VisualTestContext::from_window(first_handle.into(), cx);

    first_handle
        .update(&mut vcx, |_, window, cx| {
            first_view.update(cx, |v, cx| v.set_query("new", window, cx));
        })
        .unwrap();

    // Update appearance live while open; query and selection must stay intact.
    let updated_appearance = CommandPaletteAppearance {
        size: CommandPaletteSize::Large,
        ..CommandPaletteAppearance::default()
    };
    let selected_before = first_view.read_with(&vcx, |v, _| v.session().selected_id().cloned());
    cx.update(|cx| panel.set_appearance(updated_appearance.clone(), cx));
    assert_eq!(
        first_view.read_with(&vcx, |v, _| v.appearance().clone()),
        updated_appearance
    );
    assert_eq!(
        first_view.read_with(&vcx, |v, _| v.session().query().to_string()),
        "new"
    );
    assert_eq!(
        first_view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        selected_before
    );

    // Calling show() while already open keeps the same window and query.
    cx.update(|cx| panel.show(cx));
    assert_eq!(
        panel.window_handle().unwrap().window_id(),
        first_handle.window_id()
    );
    assert_eq!(
        first_view.read_with(&vcx, |v, _| v.session().query().to_string()),
        "new"
    );

    cx.update(|cx| panel.hide(cx));
    cx.run_until_parked();
    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
    assert!(!panel.is_visible());

    // Reopening creates a new window with a reset empty query and updated appearance.
    cx.update(|cx| panel.show(cx));
    cx.run_until_parked();
    let second_handle = panel.window_handle().expect("reopened panel handle");
    let second_view = panel.view().expect("reopened panel view");
    assert_ne!(first_handle.window_id(), second_handle.window_id());
    assert_eq!(
        second_view.read_with(cx, |v, _| v.session().query().to_string()),
        ""
    );
    assert_eq!(
        second_view.read_with(cx, |v, _| v.appearance().clone()),
        updated_appearance
    );

    cx.update(|cx| panel.hide(cx));
    cx.run_until_parked();
    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
}

#[gpui::test]
fn panel_ignores_deactivation_before_first_activation_and_closes_after(cx: &mut TestAppContext) {
    let (_main_window, _registry, palette) = setup_window_and_palette(cx);
    let panel = CommandPalettePanel::new(palette, CommandPaletteAppearance::default());

    cx.update(|cx| panel.show(cx));
    cx.run_until_parked();
    let panel_handle = panel.window_handle().expect("panel handle");

    // Simulate a focus/activation check while another window activates.
    assert!(!panel.has_activated());
    let _other = cx.add_window(|window, _cx| {
        window.activate_window();
        EmptyView
    });
    cx.run_until_parked();
    assert!(panel.is_visible());
    assert!(!panel.has_activated());

    panel_handle
        .update(cx, |_, window, _| {
            window.activate_window();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(panel.state(), CommandPalettePanelState::Open);
    assert!(panel.has_activated());

    // Now activating another window deactivates the panel and closes it.
    let _other = cx.add_window(|window, _cx| {
        window.activate_window();
        EmptyView
    });
    cx.run_until_parked();
    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
    assert!(!panel.is_visible());
}

#[gpui::test]
fn view_keyboard_navigation_and_enter_execution(cx: &mut TestAppContext) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let second_fired = Rc::new(Cell::new(0usize));
    let second_cb = Rc::clone(&second_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::Alpha, move |_, _, _| {
            second_cb.set(second_cb.get() + 1);
        });
    });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                |_, _| {},
            )
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    vcx.simulate_keystrokes("ctrl-j");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
    vcx.simulate_keystrokes("ctrl-k");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "new_doc")))
    );
    vcx.simulate_keystrokes("ctrl-j");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
    vcx.simulate_keystrokes("ctrl-k");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "new_doc")))
    );
    vcx.simulate_keystrokes("down");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
    vcx.simulate_keystrokes("up");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "new_doc")))
    );
    vcx.simulate_keystrokes("cmd-down");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
    vcx.simulate_keystrokes("cmd-up");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "new_doc")))
    );
    // Repeat navigation with is_held = true still advances selection.
    vcx.simulate_event(KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            key: "j".to_string(),
            key_char: None,
        },
        is_held: true,
        prefer_character_input: false,
    });
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );

    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(second_fired.get(), 1);
}

#[gpui::test]
fn sheet_backdrop_click_chains_followup_dialog_and_restores_pre_palette_focus(
    cx: &mut TestAppContext,
) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let window_id = window_handle.window_id();
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    // Focus a host handle before opening the palette sheet.
    let prior_focus = window_handle
        .update(&mut vcx, |_, window, cx| {
            let handle = cx.focus_handle();
            handle.focus(window, cx);
            handle
        })
        .unwrap();
    assert!(
        window_handle
            .update(&mut vcx, |_, window, _| prior_focus.is_focused(window))
            .unwrap()
    );

    // Opening and dismissing via Escape restores prior_focus.
    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette.clone(),
                CommandPaletteAppearance::default(),
                window,
                cx,
                |_, _| {},
            )
        })
        .unwrap();
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| {
                view.read(cx)
                    .search_input()
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            })
            .unwrap()
    );
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(
        window_handle
            .update(&mut vcx, |_, window, _| prior_focus.is_focused(window))
            .unwrap()
    );

    // Backdrop click closes the palette before running on_dismiss, so chaining a follow-up dialog
    // leaves the follow-up dialog open instead of closing it.
    let saw_active_dialog_in_on_dismiss = Rc::new(Cell::new(true));
    let saw_flag = Rc::clone(&saw_active_dialog_in_on_dismiss);
    let _view2 = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                move |window, cx| {
                    saw_flag.set(window.has_active_dialog(cx));
                    window.open_dialog(cx, |dialog, _, _| dialog.child("Follow-up modal"));
                },
            )
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    // Click left margin below the titlebar (backdrop outside the centered palette dialog).
    vcx.simulate_click(point(px(2.0), px(100.0)), Modifiers::default());
    vcx.run_until_parked();

    assert!(!saw_active_dialog_in_on_dismiss.get());
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_owned(window_id)));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
}

#[gpui::test]
fn held_escape_and_enter_are_consumed_without_dismissing_or_executing_stale_row(
    cx: &mut TestAppContext,
) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let app_fired = Rc::new(Cell::new(0usize));
    let app_cb = Rc::clone(&app_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::NewDoc, move |_, _, _| {
            app_cb.set(app_cb.get() + 1);
        });
    });

    let items = Rc::new(RefCell::new(vec![(
        "stale".to_string(),
        "Stale Dynamic Item".to_string(),
    )]));
    let dynamic_fired = Rc::new(Cell::new(0usize));
    palette.update(cx, |p, cx| {
        p.add_command_provider(
            "dyn",
            DynamicProvider {
                source_id: "dyn".to_string(),
                items: Rc::clone(&items),
                counter: Rc::clone(&dynamic_fired),
            },
            cx,
        )
        .unwrap();
    });

    let dismiss_count = Rc::new(Cell::new(0usize));
    let dismiss_cb = Rc::clone(&dismiss_count);
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                move |_, _| {
                    dismiss_cb.set(dismiss_cb.get() + 1);
                },
            )
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    // Held Escape after clearing query must not dismiss the palette.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            view.update(cx, |v, cx| v.set_query("doc", window, cx));
        })
        .unwrap();
    vcx.simulate_keystrokes("escape");
    assert_eq!(
        view.read_with(&vcx, |v, _| v.session().query().to_string()),
        ""
    );
    vcx.simulate_event(KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers::default(),
            key: "escape".to_string(),
            key_char: None,
        },
        is_held: true,
        prefer_character_input: false,
    });
    vcx.run_until_parked();
    assert_eq!(dismiss_count.get(), 0);
    assert!(view.read_with(&vcx, |v, _| v.session().is_active()));

    // Select the dynamic item, remove it from the provider without invalidating so the row is
    // stale, then press Enter (rejected + refreshes selection to row 0) + held Enter (must be
    // consumed without executing row 0).
    let stale_id = CommandId::Custom {
        source_id: "dyn".to_string(),
        command_id: "stale".to_string(),
    };
    view.update(&mut vcx, |v, cx| {
        assert!(v.session_mut().select(&stale_id));
        cx.notify();
    });
    items.borrow_mut().clear();
    vcx.simulate_keystrokes("enter");
    vcx.simulate_event(KeyDownEvent {
        keystroke: Keystroke {
            modifiers: Modifiers::default(),
            key: "enter".to_string(),
            key_char: None,
        },
        is_held: true,
        prefer_character_input: false,
    });
    vcx.run_until_parked();
    assert_eq!(dynamic_fired.get(), 0);
    assert_eq!(app_fired.get(), 0);
    assert_eq!(dismiss_count.get(), 0);
    assert!(view.read_with(&vcx, |v, _| v.session().is_active()));
}

struct DualPaletteView {
    left: Entity<CommandPaletteView>,
    right: Entity<CommandPaletteView>,
}

impl Render for DualPaletteView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .size_full()
            .child(div().flex_1().h_full().child(self.left.clone()))
            .child(div().flex_1().h_full().child(self.right.clone()))
    }
}

#[gpui::test]
fn multiple_palette_views_in_one_window_do_not_hijack_each_other(cx: &mut TestAppContext) {
    type PalettePair = (Entity<CommandPaletteView>, Entity<CommandPaletteView>);

    cx.update(gpui_component::init);
    let views: Rc<RefCell<Option<PalettePair>>> = Rc::new(RefCell::new(None));
    let views_cb = Rc::clone(&views);

    let handle = cx.add_window(|window, cx| {
        let core = ShortcutRegistry::new(
            vec![
                ContextSpec::global::<AppAction>("app")
                    .display_name("App")
                    .build(),
            ],
            Vec::<BTreeSet<String>>::new(),
        )
        .unwrap();
        let registry = cx.new(|_| GpuiShortcutRegistry::new(core));
        let palette = cx.new(|cx| CommandPalette::new(registry, cx));
        let left =
            cx.new(|cx| CommandPaletteView::new(palette.clone(), Default::default(), window, cx));
        let right = cx.new(|cx| CommandPaletteView::new(palette, Default::default(), window, cx));
        *views_cb.borrow_mut() = Some((left.clone(), right.clone()));
        window.activate_window();
        DualPaletteView { left, right }
    });
    cx.run_until_parked();
    let (left, right) = views.borrow_mut().take().unwrap();
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);

    // Focus left view's input and navigate down + escape.
    handle
        .update(&mut vcx, |_, window, cx| {
            let input = left.read(cx).search_input().clone();
            input.update(cx, |i, cx| i.focus(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let right_initial = right.read_with(&vcx, |v, _| v.session().selected_id().cloned());
    vcx.simulate_keystrokes("down");
    assert_eq!(
        left.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
    assert_eq!(
        right.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        right_initial
    );

    // Dismissing left must not affect right.
    vcx.simulate_keystrokes("escape");
    assert!(!left.read_with(&vcx, |v, _| v.session().is_active()));
    assert!(right.read_with(&vcx, |v, _| v.session().is_active()));

    // Focusing right still navigates normally while dismissed left remains mounted.
    handle
        .update(&mut vcx, |_, window, cx| {
            let input = right.read(cx).search_input().clone();
            input.update(cx, |i, cx| i.focus(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.simulate_keystrokes("down");
    assert_eq!(
        right.read_with(&vcx, |v, _| v.session().selected_id().cloned()),
        Some(CommandId::Action(ActionRef::new("app", "alpha")))
    );
}

#[gpui::test]
fn panel_hide_immediately_after_show_does_not_orphan_window(cx: &mut TestAppContext) {
    let (_main_window, _registry, palette) = setup_window_and_palette(cx);
    let initial_windows = cx.update(|cx| cx.windows().len());
    let panel = CommandPalettePanel::new(palette, CommandPaletteAppearance::default());

    cx.update(|cx| {
        panel.show(cx);
        panel.hide(cx);
    });
    cx.run_until_parked();

    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
    assert_eq!(cx.update(|cx| cx.windows().len()), initial_windows);
}

#[gpui::test]
fn palette_renders_custom_search_appearance_and_executes_row_on_click(cx: &mut TestAppContext) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let new_doc_fired = Rc::new(Cell::new(0usize));
    let fired_cb = Rc::clone(&new_doc_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::NewDoc, move |_, _, _| {
            fired_cb.set(fired_cb.get() + 1);
        });
    });

    let appearance = CommandPaletteAppearance {
        size: CommandPaletteSize::Large,
        search_font: CommandPaletteFont::default().with_size(22.0),
        text_color: Some(gpui::red()),
        ..CommandPaletteAppearance::default()
    };
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(palette, appearance.clone(), window, cx, |_, _| {})
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        view.read_with(&vcx, |v, _| v.appearance().clone()),
        appearance
    );

    // Execute the first row via CommandPaletteView::execute_id_on (the exact callback used by row on_click).
    let target_id = CommandId::Action(ActionRef::new("app", "new_doc"));
    let executed = window_handle
        .update(&mut vcx, |_, window, cx| {
            CommandPaletteView::execute_id_on(&view, &target_id, window, cx)
        })
        .unwrap();
    vcx.run_until_parked();
    assert!(executed);
    assert_eq!(new_doc_fired.get(), 1);
    assert!(!view.read_with(&vcx, |v, _| v.session().is_active()));
}

#[gpui::test]
fn panel_preserves_local_target_window_and_executes_against_it(cx: &mut TestAppContext) {
    let (main_window, registry, palette) = setup_window_and_palette(cx);
    let main_window_id = main_window.window_id();
    let _canvas_guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(main_window_id, "canvas", cx)
        })
        .unwrap();

    let executed_window_id: Rc<Cell<Option<gpui::WindowId>>> = Rc::new(Cell::new(None));
    let executed_slot = Rc::clone(&executed_window_id);
    palette.update(cx, |p, cx| {
        p.add_commands(
            "test.target",
            vec![Command {
                id: CommandId::Custom {
                    source_id: "test.target".to_string(),
                    command_id: "record-window".to_string(),
                },
                display_name: "Record Window".to_string(),
                subtitle: None,
                keywords: vec![],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |window, _| {
                    executed_slot.set(Some(window.window_handle().window_id()));
                }),
            }],
            cx,
        )
        .unwrap();
    });

    // Activate a utility window with no contexts so the active window has no local commands.
    let _utility = cx.add_window(|window, _cx| {
        window.activate_window();
        EmptyView
    });
    cx.run_until_parked();

    let panel = CommandPalettePanel::new(palette, CommandPaletteAppearance::default());
    cx.update(|cx| panel.show(cx));
    cx.run_until_parked();

    let panel_handle = panel.window_handle().expect("panel handle");
    let panel_view = panel.view().expect("panel view");
    assert_eq!(
        panel_view.read_with(cx, |v, _| v.session().window_id()),
        main_window_id
    );
    let has_canvas_cmd = panel_view.read_with(cx, |v, _| {
        v.session()
            .scored_commands()
            .iter()
            .any(|item| item.command.id == CommandId::Action(ActionRef::new("canvas", "draw_rect")))
    });
    assert!(
        has_canvas_cmd,
        "panel must retain local commands from host window"
    );
    assert!(registry.read_with(cx, |reg, _| reg.is_host_window(main_window_id)));

    let record_id = CommandId::Custom {
        source_id: "test.target".to_string(),
        command_id: "record-window".to_string(),
    };
    let mut vcx = VisualTestContext::from_window(panel_handle.into(), cx);
    let executed = panel_handle
        .update(&mut vcx, |_, window, cx| {
            CommandPaletteView::execute_id_on(&panel_view, &record_id, window, cx)
        })
        .unwrap();
    vcx.run_until_parked();
    assert!(executed);
    assert_eq!(executed_window_id.get(), Some(main_window_id));
    assert_eq!(panel.state(), CommandPalettePanelState::Closed);
}

#[gpui::test]
fn palette_exposes_accesskit_roles_names_shortcuts_and_selection_on_keyboard_navigation(
    cx: &mut TestAppContext,
) {
    let (window_handle, registry, palette) = setup_window_and_palette(cx);
    let custom_fired = Rc::new(Cell::new(0usize));
    let custom_cb = Rc::clone(&custom_fired);
    palette.update(cx, |p, cx| {
        p.add_commands(
            "a11y.custom",
            vec![Command {
                id: CommandId::Custom {
                    source_id: "a11y.custom".to_string(),
                    command_id: "zoom".to_string(),
                },
                display_name: "Zoom to Fit".to_string(),
                subtitle: Some("Fit canvas in viewport".to_string()),
                keywords: vec![],
                shortcut: None,
                execute: GpuiCommandAction::custom(move |_, _| {
                    custom_cb.set(custom_cb.get() + 1);
                }),
            }],
            cx,
        )
        .unwrap();
    });
    let alpha_fired = Rc::new(Cell::new(0usize));
    let alpha_cb = Rc::clone(&alpha_fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("app", AppAction::Alpha, move |_, _, _| {
            alpha_cb.set(alpha_cb.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let view = window_handle
        .update(&mut vcx, |_, window, cx| {
            open_command_palette_sheet(
                palette,
                CommandPaletteAppearance::default(),
                window,
                cx,
                |_, _| {},
            )
        })
        .unwrap();
    view.update(&mut vcx, |v, cx| {
        v.set_platform(gpui_shortcutkit::shortcut::Platform::MacOs, cx);
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    let tree = capture_tree(&mut vcx);
    assert!(
        tree.find_by_role_and_label("Region", "Command palette")
            .is_some()
    );
    assert!(
        tree.find_by_role_and_label("ListBox", "Command results")
            .is_some()
    );
    let focused = tree.focused_node().expect("focused node");
    assert_eq!(focused.role, "SearchInput");
    assert_eq!(focused.label.as_deref(), Some("Search commands"));

    let mut options = tree.nodes_with_role("ListBoxOption");
    options.sort_by_key(|n| n.position_in_set.unwrap_or(0));
    assert_eq!(options.len(), 3);
    assert_eq!(options[0].label.as_deref(), Some("New Document"));
    assert_eq!(options[0].keyboard_shortcut.as_deref(), Some("⌘N"));
    assert_eq!(options[0].selected, Some(true));
    assert_eq!(options[0].position_in_set, Some(0));
    assert_eq!(options[0].size_of_set, Some(3));
    assert!(options[0].actions.iter().any(|a| a == "Click"));

    assert_eq!(options[1].label.as_deref(), Some("Alpha Action"));
    assert_eq!(options[1].keyboard_shortcut.as_deref(), Some("A"));
    assert_eq!(options[1].selected, Some(false));
    assert_eq!(options[1].position_in_set, Some(1));

    assert_eq!(options[2].label.as_deref(), Some("Zoom to Fit"));
    assert_eq!(
        options[2].description.as_deref(),
        Some("Fit canvas in viewport")
    );
    assert_eq!(options[2].selected, Some(false));
    assert_eq!(options[2].position_in_set, Some(2));

    // Arrow and ctrl-j/ctrl-k navigation update aria_selected while keeping focus on SearchInput.
    vcx.simulate_keystrokes("down");
    let after_down = capture_tree(&mut vcx);
    let focused_after_down = after_down.focused_node().expect("focused node");
    assert_eq!(focused_after_down.role, "SearchInput");
    let alpha = after_down
        .find_by_role_and_label("ListBoxOption", "Alpha Action")
        .expect("Alpha Action option");
    let new_doc = after_down
        .find_by_role_and_label("ListBoxOption", "New Document")
        .expect("New Document option");
    assert_eq!(alpha.selected, Some(true));
    assert_eq!(new_doc.selected, Some(false));

    vcx.simulate_keystrokes("ctrl-j");
    let after_ctrl_j = capture_tree(&mut vcx);
    assert_eq!(
        after_ctrl_j
            .find_by_role_and_label("ListBoxOption", "Zoom to Fit")
            .and_then(|n| n.selected),
        Some(true)
    );
    vcx.simulate_keystrokes("up");
    let after_up = capture_tree(&mut vcx);
    assert_eq!(
        after_up
            .find_by_role_and_label("ListBoxOption", "Alpha Action")
            .and_then(|n| n.selected),
        Some(true)
    );
    vcx.simulate_keystrokes("ctrl-k");
    let after_ctrl_k = capture_tree(&mut vcx);
    assert_eq!(
        after_ctrl_k
            .find_by_role_and_label("ListBoxOption", "New Document")
            .and_then(|n| n.selected),
        Some(true)
    );

    // Typing a non-matching query exposes the Status empty state outside any ListBox.
    vcx.simulate_keystrokes("z z z");
    vcx.run_until_parked();
    let after_empty = capture_tree(&mut vcx);
    assert_eq!(after_empty.nodes_with_role("ListBox").len(), 0);
    assert_eq!(after_empty.nodes_with_role("ListBoxOption").len(), 0);
    assert!(
        after_empty
            .find_by_role_and_label("Status", "No matching commands")
            .is_some()
    );

    // First Escape clears the query and restores options; down + Enter executes Alpha Action.
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    let after_clear = capture_tree(&mut vcx);
    assert_eq!(after_clear.nodes_with_role("ListBoxOption").len(), 3);
    vcx.simulate_keystrokes("down");
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(alpha_fired.get(), 1);
    assert_eq!(custom_fired.get(), 0);
}
