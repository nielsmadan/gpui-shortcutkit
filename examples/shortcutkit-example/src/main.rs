mod actions;
mod debug_window;
mod inspector_window;
mod main_window;
mod model;
mod settings_window;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Entity, Menu, MenuItem, TitlebarOptions,
    WindowBounds, WindowOptions, actions, px, size,
};
use gpui_component::Root;
use gpui_shortcutkit::GpuiShortcutRegistry;
use gpui_shortcutkit::action::{ActionRef, ShortcutAction};

use crate::actions::{AppAction, CTX_APP};
use crate::debug_window::DebugWindow;
use crate::inspector_window::InspectorWindow;
use crate::main_window::MainWindow;
use crate::model::{CanvasMode, ExampleAppState, WindowOpeners, parse_reset_flag};
use crate::settings_window::SettingsWindow;

actions!(
    example_menu,
    [
        OpenCommandPalette,
        ToggleLegend,
        NewProject,
        FireConfetti,
        OpenSettings,
        OpenInspector,
        OpenDebug,
        OpenFloatingPanel,
        RefreshTips,
        SwitchModeSelect,
        SwitchModeFill,
        SwitchModeStroke,
        SwitchModeText,
        SwitchModeShape,
        ToggleDuplicateActivation,
        Quit,
    ]
);

#[derive(Clone, Copy, Default)]
enum SecondaryWindowSlot {
    #[default]
    Closed,
    Opening,
    Open(AnyWindowHandle),
}

impl SecondaryWindowSlot {
    #[cfg(test)]
    fn handle(self) -> Option<AnyWindowHandle> {
        match self {
            Self::Open(handle) => Some(handle),
            Self::Closed | Self::Opening => None,
        }
    }
}

#[derive(Default)]
struct SecondaryWindows {
    settings: SecondaryWindowSlot,
    inspector: SecondaryWindowSlot,
    debug: SecondaryWindowSlot,
}

#[derive(Clone, Copy)]
enum SecondaryWindowKind {
    Settings,
    Inspector,
    Debug,
}

impl SecondaryWindows {
    fn slot(&self, kind: SecondaryWindowKind) -> SecondaryWindowSlot {
        match kind {
            SecondaryWindowKind::Settings => self.settings,
            SecondaryWindowKind::Inspector => self.inspector,
            SecondaryWindowKind::Debug => self.debug,
        }
    }

    fn set_slot(&mut self, kind: SecondaryWindowKind, slot: SecondaryWindowSlot) {
        match kind {
            SecondaryWindowKind::Settings => self.settings = slot,
            SecondaryWindowKind::Inspector => self.inspector = slot,
            SecondaryWindowKind::Debug => self.debug = slot,
        }
    }

    fn clear_window_id(&mut self, window_id: gpui::WindowId) {
        if matches!(self.settings, SecondaryWindowSlot::Open(h) if h.window_id() == window_id) {
            self.settings = SecondaryWindowSlot::Closed;
        }
        if matches!(self.inspector, SecondaryWindowSlot::Open(h) if h.window_id() == window_id) {
            self.inspector = SecondaryWindowSlot::Closed;
        }
        if matches!(self.debug, SecondaryWindowSlot::Open(h) if h.window_id() == window_id) {
            self.debug = SecondaryWindowSlot::Closed;
        }
    }
}

fn open_or_focus_secondary(
    windows: &Rc<RefCell<SecondaryWindows>>,
    kind: SecondaryWindowKind,
    title: &'static str,
    width: f32,
    height: f32,
    state: &Entity<ExampleAppState>,
    cx: &mut App,
) {
    match windows.borrow().slot(kind) {
        SecondaryWindowSlot::Opening => return,
        SecondaryWindowSlot::Open(handle) => {
            if cx.windows().contains(&handle) {
                // Defer activation so re-invoking from the same window never hits a re-entrant window borrow.
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, _| {
                        window.activate_window();
                    });
                    cx.activate(true);
                });
                return;
            }
            windows
                .borrow_mut()
                .set_slot(kind, SecondaryWindowSlot::Closed);
        }
        SecondaryWindowSlot::Closed => {}
    }

    windows
        .borrow_mut()
        .set_slot(kind, SecondaryWindowSlot::Opening);

    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..Default::default()
        }),
        ..Default::default()
    };

    let state = state.clone();
    let windows = Rc::clone(windows);
    let open_task = cx.open_window(options, move |window, cx| {
        let root = match kind {
            SecondaryWindowKind::Settings => {
                let view = cx.new(|cx| SettingsWindow::new(state, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            }
            SecondaryWindowKind::Inspector => {
                let view = cx.new(|cx| InspectorWindow::new(state, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            }
            SecondaryWindowKind::Debug => {
                let view = cx.new(|cx| DebugWindow::new(state, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            }
        };
        window.activate_window();
        root
    });

    cx.spawn(async move |_| match open_task.await {
        Ok(handle) => {
            windows
                .borrow_mut()
                .set_slot(kind, SecondaryWindowSlot::Open(handle.into()));
        }
        Err(err) => {
            windows
                .borrow_mut()
                .set_slot(kind, SecondaryWindowSlot::Closed);
            eprintln!("failed to open {title} window: {err:#}");
        }
    })
    .detach();
}

fn wire_menus(state: &Entity<ExampleAppState>, cx: &mut App) {
    cx.set_menus(vec![
        Menu {
            name: "ShortcutKit Example".into(),
            items: vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Quit ShortcutKit Example", Quit),
            ],
            disabled: false,
        },
        Menu {
            name: "Actions".into(),
            items: vec![
                MenuItem::action("Open Command Palette…", OpenCommandPalette),
                MenuItem::action("Toggle Legend", ToggleLegend),
                MenuItem::action("New Project…", NewProject),
                MenuItem::action("Fire Confetti", FireConfetti),
                MenuItem::separator(),
                MenuItem::action("Switch Canvas Mode: Select", SwitchModeSelect),
                MenuItem::action("Switch Canvas Mode: Fill", SwitchModeFill),
                MenuItem::action("Switch Canvas Mode: Stroke", SwitchModeStroke),
                MenuItem::action("Switch Canvas Mode: Text", SwitchModeText),
                MenuItem::action("Switch Canvas Mode: Shape", SwitchModeShape),
                MenuItem::separator(),
                MenuItem::action("Duplicate App Activation", ToggleDuplicateActivation),
            ],
            disabled: false,
        },
        Menu {
            name: "Palette Demo".into(),
            items: vec![
                MenuItem::action("Open Command Palette…", OpenCommandPalette),
                MenuItem::action("Open Floating Panel", OpenFloatingPanel),
                MenuItem::action("Refresh Tips", RefreshTips),
            ],
            disabled: false,
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::action("Inspector", OpenInspector),
                MenuItem::action("Debug Console…", OpenDebug),
            ],
            disabled: false,
        },
    ]);

    let state_palette = state.clone();
    cx.on_action(move |_: &OpenCommandPalette, cx| {
        if let Some(main_handle) = state_palette.read(cx).main_window {
            let registry = state_palette.read(cx).registry.clone();
            cx.defer(move |cx| {
                let _ = main_handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    GpuiShortcutRegistry::dispatch_action(
                        &registry,
                        &ActionRef::new(CTX_APP, AppAction::OpenCommandPalette.id()),
                        Some(window),
                        cx,
                    );
                });
            });
        }
    });

    let dispatch_app = |action: AppAction, state: &Entity<ExampleAppState>, cx: &mut App| {
        let registry = state.read(cx).registry.clone();
        GpuiShortcutRegistry::dispatch_action(
            &registry,
            &ActionRef::new(CTX_APP, action.id()),
            None,
            cx,
        );
    };

    let state_legend = state.clone();
    cx.on_action(move |_: &ToggleLegend, cx| {
        dispatch_app(AppAction::ToggleLegend, &state_legend, cx);
    });

    let state_new_project = state.clone();
    cx.on_action(move |_: &NewProject, cx| {
        dispatch_app(AppAction::NewProject, &state_new_project, cx);
    });

    let state_confetti = state.clone();
    cx.on_action(move |_: &FireConfetti, cx| {
        dispatch_app(AppAction::FireConfetti, &state_confetti, cx);
    });

    let state_settings = state.clone();
    cx.on_action(move |_: &OpenSettings, cx| {
        dispatch_app(AppAction::OpenSettings, &state_settings, cx);
    });

    let state_inspector = state.clone();
    cx.on_action(move |_: &OpenInspector, cx| {
        dispatch_app(AppAction::OpenInspector, &state_inspector, cx);
    });

    let state_debug = state.clone();
    cx.on_action(move |_: &OpenDebug, cx| {
        dispatch_app(AppAction::OpenDebug, &state_debug, cx);
    });

    let state_panel = state.clone();
    cx.on_action(move |_: &OpenFloatingPanel, cx| {
        let panel = state_panel.read(cx).palette_panel.clone();
        panel.show(cx);
    });

    let state_tips = state.clone();
    cx.on_action(move |_: &RefreshTips, cx| {
        state_tips.update(cx, |s, cx| s.refresh_tips_revision(cx));
    });

    let state_select = state.clone();
    cx.on_action(move |_: &SwitchModeSelect, cx| {
        state_select.update(cx, |s, cx| s.set_active_mode(CanvasMode::Select, cx));
    });

    let state_fill = state.clone();
    cx.on_action(move |_: &SwitchModeFill, cx| {
        state_fill.update(cx, |s, cx| s.set_active_mode(CanvasMode::Fill, cx));
    });

    let state_stroke = state.clone();
    cx.on_action(move |_: &SwitchModeStroke, cx| {
        state_stroke.update(cx, |s, cx| s.set_active_mode(CanvasMode::Stroke, cx));
    });

    let state_text = state.clone();
    cx.on_action(move |_: &SwitchModeText, cx| {
        state_text.update(cx, |s, cx| s.set_active_mode(CanvasMode::Text, cx));
    });

    let state_shape = state.clone();
    cx.on_action(move |_: &SwitchModeShape, cx| {
        state_shape.update(cx, |s, cx| s.set_active_mode(CanvasMode::Shape, cx));
    });

    let state_dup = state.clone();
    cx.on_action(move |_: &ToggleDuplicateActivation, cx| {
        state_dup.update(cx, |s, cx| {
            s.duplicate_activation_enabled = !s.duplicate_activation_enabled;
            s.last_status_message = Some(if s.duplicate_activation_enabled {
                "Duplicate Canvas activation enabled".to_string()
            } else {
                "Duplicate Canvas activation disabled".to_string()
            });
            cx.notify();
        });
    });

    cx.on_action(|_: &Quit, cx| {
        cx.quit();
    });
}

fn build_window_openers(
    state: &Entity<ExampleAppState>,
    secondary_windows: &Rc<RefCell<SecondaryWindows>>,
) -> WindowOpeners {
    let w_settings = Rc::clone(secondary_windows);
    let s_settings = state.clone();
    let w_inspector = Rc::clone(secondary_windows);
    let s_inspector = state.clone();
    let w_debug = Rc::clone(secondary_windows);
    let s_debug = state.clone();
    WindowOpeners {
        open_settings: Some(Rc::new(move |cx| {
            open_or_focus_secondary(
                &w_settings,
                SecondaryWindowKind::Settings,
                "Shortcut Settings",
                860.0,
                640.0,
                &s_settings,
                cx,
            );
        })),
        open_inspector: Some(Rc::new(move |cx| {
            open_or_focus_secondary(
                &w_inspector,
                SecondaryWindowKind::Inspector,
                "Inspector",
                380.0,
                520.0,
                &s_inspector,
                cx,
            );
        })),
        open_debug: Some(Rc::new(move |cx| {
            open_or_focus_secondary(
                &w_debug,
                SecondaryWindowKind::Debug,
                "Shortcut Debug Console",
                680.0,
                540.0,
                &s_debug,
                cx,
            );
        })),
    }
}

fn main() {
    let reset = parse_reset_flag(std::env::args().skip(1));

    gpui_platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);

            let state = ExampleAppState::bootstrap(reset, cx);
            let secondary_windows = Rc::new(RefCell::new(SecondaryWindows::default()));

            let windows_for_close = Rc::clone(&secondary_windows);
            cx.on_window_closed(move |_cx, window_id| {
                windows_for_close.borrow_mut().clear_window_id(window_id);
            })
            .detach();

            let openers = build_window_openers(&state, &secondary_windows);
            state.update(cx, |s, _| {
                s.set_window_openers(openers);
            });
            wire_menus(&state, cx);

            let bounds = Bounds::centered(None, size(px(1180.0), px(740.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ShortcutKit Example".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let open_task = cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| MainWindow::new(state, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            });
            cx.spawn(async move |_| {
                if let Err(err) = open_task.await {
                    eprintln!("failed to open main window: {err:#}");
                }
            })
            .detach();

            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn secondary_window_openers_focus_existing_and_reopen_after_close(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("shortcuts.toml");
        let state =
            cx.update(|cx| ExampleAppState::bootstrap_with_path(store_path, false, false, cx));
        let secondary_windows = Rc::new(RefCell::new(SecondaryWindows::default()));
        let windows_for_close = Rc::clone(&secondary_windows);
        cx.update(|cx| {
            cx.on_window_closed(move |_cx, window_id| {
                windows_for_close.borrow_mut().clear_window_id(window_id);
            })
            .detach();
            let openers = build_window_openers(&state, &secondary_windows);
            state.update(cx, |s, _| s.set_window_openers(openers));
            wire_menus(&state, cx);
        });

        let main_handle = cx.add_window(|window, cx| {
            let view = cx.new(|cx| MainWindow::new(state.clone(), window, cx));
            window.activate_window();
            Root::new(view, window, cx)
        });
        cx.run_until_parked();

        // Rapid double-open before the first open_task resolves only opens a single window.
        cx.update(|cx| {
            cx.dispatch_action(&OpenInspector);
            cx.dispatch_action(&OpenInspector);
        });
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| cx.windows().len()), 2);
        let first_handle = secondary_windows
            .borrow()
            .slot(SecondaryWindowKind::Inspector)
            .handle()
            .expect("inspector window should be open");

        cx.update(|cx| cx.dispatch_action(&OpenInspector));
        cx.run_until_parked();
        let second_handle = secondary_windows
            .borrow()
            .slot(SecondaryWindowKind::Inspector)
            .handle()
            .expect("inspector window should remain tracked");
        assert_eq!(first_handle.window_id(), second_handle.window_id());

        // Closing the window clears the slot so a subsequent open creates a new window.
        cx.update(|cx| {
            first_handle
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
        });
        cx.run_until_parked();
        assert!(
            secondary_windows
                .borrow()
                .slot(SecondaryWindowKind::Inspector)
                .handle()
                .is_none()
        );

        cx.update(|cx| {
            main_handle
                .update(cx, |_, window, _| window.activate_window())
                .unwrap();
            cx.dispatch_action(&OpenInspector);
        });
        cx.run_until_parked();
        let reopened_handle = secondary_windows
            .borrow()
            .slot(SecondaryWindowKind::Inspector)
            .handle()
            .expect("inspector window should reopen after close");
        assert_ne!(first_handle.window_id(), reopened_handle.window_id());

        // Menu actions mutate ExampleAppState cleanly.
        cx.update(|cx| {
            cx.dispatch_action(&SwitchModeFill);
            cx.dispatch_action(&RefreshTips);
            cx.dispatch_action(&ToggleDuplicateActivation);
            cx.dispatch_action(&FireConfetti);
        });
        cx.run_until_parked();

        cx.read(|cx| {
            let s = state.read(cx);
            assert_eq!(s.active_mode, CanvasMode::Fill);
            assert_eq!(s.tips_provider.revision(), 2);
            assert!(s.duplicate_activation_enabled);
            assert_eq!(s.confetti_count, 1);
        });
    }
}
