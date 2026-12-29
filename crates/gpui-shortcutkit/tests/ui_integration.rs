#![cfg(feature = "ui")]

mod common;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ParentElement, Render, Role,
    StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, Window, div,
};
use gpui_component::Root;
use gpui_component::WindowExt as _;
use gpui_shortcutkit::action::ActionRef;
use gpui_shortcutkit::context::ContextSpec;
use gpui_shortcutkit::core::define_actions;
use gpui_shortcutkit::core::persistence::HintPolicy;
use gpui_shortcutkit::core_registry::ShortcutRegistry;
use gpui_shortcutkit::host::ShortcutHost;
use gpui_shortcutkit::registry::{GpuiShortcutRegistry, init_registry};
use gpui_shortcutkit::shortcut::{Platform, Shortcut, ShortcutKind};
use gpui_shortcutkit::ui::{
    ContextLayout, ContextPickerEvent, ContextPickerItem, KeyBindingsPresentation,
    KeyBindingsStyle, KeyBindingsView, RecorderEvent, ScopePolicy, ScopedShortcutRecorder,
    ShortcutBindingEditor, ShortcutPreferencesView, ShortcutRowView,
};

define_actions! {
    enum CanvasAction {
        Palette {
            id: "palette",
            display_name: "Open Palette",
            defaults: ["cmd+k"],
            search_keywords: ["search", "command"],
        },
        Rect {
            id: "rect",
            display_name: "Rectangle Tool",
            description: "Draw rectangles on the canvas",
            defaults: ["r"],
            search_keywords: ["box", "shape"],
        },
        Duplicate {
            id: "dup",
            display_name: "Duplicate Selection",
            defaults: ["r"],
        },
    }
}

define_actions! {
    enum GlobalAction {
        Summon {
            id: "summon",
            display_name: "Summon App",
            defaults: ["ctrl+opt+space"],
        },
    }
}

define_actions! {
    enum HiddenAction {
        Secret {
            id: "secret",
            display_name: "Hidden Action",
            defaults: ["h"],
        },
    }
}

fn sc(raw: &str) -> Shortcut {
    Shortcut::parse_ascii_for(raw, Platform::MacOs).unwrap()
}

fn build_registry(cx: &mut App) -> Entity<GpuiShortcutRegistry> {
    let core = ShortcutRegistry::new(
        vec![
            ContextSpec::local::<CanvasAction>("canvas")
                .display_name("Canvas")
                .build(),
            ContextSpec::global::<GlobalAction>("global")
                .display_name("Global")
                .build(),
            ContextSpec::local::<HiddenAction>("hidden")
                .display_name("Hidden")
                .include_in_settings(false)
                .build(),
        ],
        Vec::<BTreeSet<String>>::new(),
    )
    .expect("valid registry");
    let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
    init_registry(entity.clone(), cx);
    entity
}

struct TestShell<V: Render + 'static> {
    registry: Entity<GpuiShortcutRegistry>,
    view: Entity<V>,
    other_focus: FocusHandle,
}

impl<V: Render + 'static> Render for TestShell<V> {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let inner = div()
            .size_full()
            .track_focus(&self.other_focus)
            .child(self.view.clone());
        ShortcutHost::new(self.registry.clone(), inner)
    }
}

type CreatedShell<V> = (Entity<GpuiShortcutRegistry>, Entity<V>, FocusHandle);

fn open_in_root<V: Render + 'static>(
    cx: &mut TestAppContext,
    make_registry: impl FnOnce(&mut App) -> Entity<GpuiShortcutRegistry> + 'static,
    build_view: impl FnOnce(Entity<GpuiShortcutRegistry>, &mut Window, &mut Context<V>) -> V + 'static,
) -> (
    gpui::WindowHandle<Root>,
    Entity<GpuiShortcutRegistry>,
    Entity<V>,
    FocusHandle,
) {
    let created: Rc<RefCell<Option<CreatedShell<V>>>> = Rc::new(RefCell::new(None));
    let created_clone = Rc::clone(&created);

    cx.update(gpui_component::init);
    let handle = cx.add_window(|window, cx| {
        let registry = make_registry(cx);
        let view = cx.new(|cx| build_view(registry.clone(), window, cx));
        let other_focus = cx.focus_handle();
        let shell = cx.new(|_| TestShell {
            registry: registry.clone(),
            view: view.clone(),
            other_focus: other_focus.clone(),
        });
        *created_clone.borrow_mut() = Some((registry, view, other_focus));
        window.activate_window();
        Root::new(shell, window, cx)
    });
    cx.run_until_parked();
    let (registry, view, other_focus) = created.borrow_mut().take().unwrap();
    (handle, registry, view, other_focus)
}

#[gpui::test]
fn recorder_captures_single_chord_escape_clear_blur_and_drop(cx: &mut TestAppContext) {
    let (window_handle, registry, recorder, other_focus) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            ScopedShortcutRecorder::new(
                "rec",
                registry,
                ScopePolicy::Local,
                ShortcutKind::Discrete,
                Some(sc("cmd+k")),
                window,
                cx,
            )
            .platform(Platform::MacOs)
        });
    let events: Rc<RefCell<Vec<RecorderEvent>>> = Rc::new(RefCell::new(Vec::new()));
    let events_cb = Rc::clone(&events);
    let _sub = cx.update(|cx| {
        cx.subscribe(&recorder, move |_, event: &RecorderEvent, _| {
            events_cb.borrow_mut().push(event.clone());
        })
    });
    let window_id = window_handle.window_id();
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));

    vcx.simulate_keystrokes("escape");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("cmd+k"))
    );
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));
    assert!(events.borrow().is_empty());

    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.simulate_keystrokes("cmd-j");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("cmd+j"))
    );
    assert_eq!(
        events.borrow().as_slice(),
        &[RecorderEvent::Recorded(sc("cmd+j"))]
    );
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));

    // 2-step chord mode commits only after step 2 without a timer.
    events.borrow_mut().clear();
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| {
                rec.start_recording(window, cx);
                rec.set_chord_mode(true, cx);
            });
        })
        .unwrap();
    vcx.simulate_keystrokes("alt-cmd-k");
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording() && r.pending_step().is_some()));
    // Held key repeats during chord recording must be ignored rather than committing step1, step1.
    let held_first = Keystroke::parse("alt-cmd-k").unwrap();
    vcx.simulate_event(KeyDownEvent {
        keystroke: held_first,
        is_held: true,
        prefer_character_input: false,
    });
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording() && r.pending_step().is_some()));
    vcx.simulate_keystrokes("cmd-r");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(!recorder.read_with(&vcx, |r, _| r.is_chord_mode()));
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("opt+cmd+k, cmd+r"))
    );
    assert_eq!(
        events.borrow().as_slice(),
        &[RecorderEvent::Recorded(sc("opt+cmd+k, cmd+r"))]
    );

    // Cancelling chord mode also resets chord_mode to false.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| {
                rec.start_recording(window, cx);
                rec.set_chord_mode(true, cx);
            });
        })
        .unwrap();
    assert!(recorder.read_with(&vcx, |r, _| r.is_chord_mode()));
    vcx.simulate_keystrokes("escape");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(!recorder.read_with(&vcx, |r, _| r.is_chord_mode()));

    // Backspace records the Backspace key while recording (chord_mode already reset).
    events.borrow_mut().clear();
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| {
                rec.start_recording(window, cx);
            });
        })
        .unwrap();
    vcx.simulate_keystrokes("backspace");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("backspace"))
    );
    assert_eq!(
        events.borrow().as_slice(),
        &[RecorderEvent::Recorded(sc("backspace"))]
    );

    // Idle Enter enters recording and held Enter repeat does not immediately capture Enter.
    events.borrow_mut().clear();
    let enter = Keystroke::parse("enter").unwrap();
    vcx.simulate_event(KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    vcx.simulate_event(KeyDownEvent {
        keystroke: enter.clone(),
        is_held: true,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent { keystroke: enter });
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(events.borrow().is_empty());
    vcx.simulate_keystrokes("escape");
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));

    // Backspace clears when idle and focused.
    events.borrow_mut().clear();
    vcx.simulate_keystrokes("backspace");
    assert_eq!(recorder.read_with(&vcx, |r, _| r.shortcut().cloned()), None);
    assert_eq!(events.borrow().as_slice(), &[RecorderEvent::Cleared]);

    // Blur cancels recording and releases guards.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    window_handle
        .update(&mut vcx, |_, window, cx| {
            other_focus.focus(window, cx);
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));

    // Opening/activating another window deactivates this window and cancels recording.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    let _other_win = cx.add_window(|window, cx| {
        window.activate_window();
        Root::new(cx.new(|_| EmptyView), window, cx)
    });
    cx.run_until_parked();
    assert!(!recorder.read_with(cx, |r, _| r.is_recording()));
    assert!(!registry.read_with(cx, |r, _| r.is_window_suppressed(window_id)));
}

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui::test]
fn global_recorder_pauses_global_scope_and_rejects_chords_and_fn(cx: &mut TestAppContext) {
    let (window_handle, registry, recorder, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            ScopedShortcutRecorder::new(
                "global-rec",
                registry,
                ScopePolicy::Global,
                ShortcutKind::Discrete,
                Some(sc("ctrl+opt+space")),
                window,
                cx,
            )
            .platform(Platform::MacOs)
        });
    let window_id = window_handle.window_id();
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    assert!(registry.read_with(&vcx, |r, _| r.is_globally_recording()));
    assert!(registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));

    let chord_err = recorder.update(&mut vcx, |rec, cx| {
        rec.record_candidate(sc("opt+cmd+k, cmd+r"), cx)
            .unwrap_err()
    });
    assert!(chord_err.contains("Multi-step"));
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("ctrl+opt+space"))
    );
    assert!(recorder.read_with(&vcx, |r, _| r.validation_error().is_some()));

    vcx.simulate_keystrokes("fn-k");
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(
        recorder
            .read_with(&vcx, |r, _| r.validation_error().map(str::to_string))
            .unwrap()
            .contains("Fn")
    );
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("ctrl+opt+space"))
    );

    vcx.simulate_keystrokes("escape");
    assert!(recorder.read_with(&vcx, |r, _| r.validation_error().is_none()));
    assert!(!registry.read_with(&vcx, |r, _| r.is_globally_recording()));
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));
}

#[gpui::test]
fn recorder_releases_guards_when_entity_is_dropped(cx: &mut TestAppContext) {
    let (window_handle, registry, recorder, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            ScopedShortcutRecorder::new(
                "drop-rec",
                registry,
                ScopePolicy::Global,
                ShortcutKind::Discrete,
                None,
                window,
                cx,
            )
        });
    let window_id = window_handle.window_id();
    window_handle
        .update(cx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    assert!(registry.read_with(cx, |r, _| r.is_window_suppressed(window_id)));

    // Dropping the Root window releases the shell and recorder entity.
    drop(recorder);
    window_handle
        .update(cx, |_, window, _cx| {
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    assert!(!registry.read_with(cx, |r, _| r.is_globally_recording()));
    assert!(!registry.read_with(cx, |r, _| r.is_window_suppressed(window_id)));
}

#[gpui::test]
fn binding_editor_updates_registry_and_resets_to_default(cx: &mut TestAppContext) {
    let palette = ActionRef::new("canvas", "palette");
    let palette_for_view = palette.clone();
    let (window_handle, registry, editor, _) =
        open_in_root(cx, build_registry, move |registry, window, cx| {
            ShortcutBindingEditor::new(registry, palette_for_view, window, cx)
        });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    let primary = editor.read_with(&vcx, |e, cx| e.row().read(cx).primary_recorder().clone());
    let alt = editor.read_with(&vcx, |e, cx| e.row().read(cx).alt_recorder().clone());

    window_handle
        .update(&mut vcx, |_, window, cx| {
            primary.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.simulate_keystrokes("cmd-p");
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette)),
        vec![sc("cmd+p")]
    );
    assert!(registry.read_with(&vcx, |r, _| r.is_customized(&palette)));

    window_handle
        .update(&mut vcx, |_, window, cx| {
            alt.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.simulate_keystrokes("alt-cmd-p");
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette)),
        vec![sc("cmd+p"), sc("opt+cmd+p")]
    );

    editor.update(&mut vcx, |ed, cx| {
        ed.row().update(cx, |row, cx| row.reset_to_default(cx));
    });
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette)),
        vec![sc("cmd+k")]
    );
    assert!(!registry.read_with(&vcx, |r, _| r.is_customized(&palette)));
}

#[gpui::test]
fn key_bindings_view_filters_respects_settings_flag_and_resets_all(cx: &mut TestAppContext) {
    let (window_handle, registry, view, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            KeyBindingsView::new(
                registry,
                None,
                KeyBindingsPresentation::Standalone {
                    search: true,
                    layout: ContextLayout::Picker,
                },
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
        });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let initial_groups: Vec<String> = view
        .read_with(&vcx, |v, cx| v.filtered_bindings(cx))
        .groups
        .into_iter()
        .map(|g| g.context_id)
        .collect();
    assert_eq!(initial_groups, vec!["canvas", "global"]);

    let picker_items: Vec<ContextPickerItem> =
        view.read_with(&vcx, |v, cx| v.context_picker().read(cx).items().to_vec());
    assert!(picker_items[0].highest_severity.is_some());
    assert!(view.read_with(&vcx, |v, _| {
        v.row_for(&ActionRef::new("hidden", "secret")).is_none()
    }));

    // Simulate selecting Global in the picker and assert picker-driven filtering before searching.
    let picker = view.read_with(&vcx, |v, _| v.context_picker().clone());
    picker.update(&mut vcx, |_, cx| {
        cx.emit(ContextPickerEvent::Selected("global".to_string()));
    });
    assert_eq!(
        view.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("global".to_string())
    );
    let picker_displayed: Vec<String> = view
        .read_with(&vcx, |v, cx| v.displayed_groups(cx))
        .into_iter()
        .map(|g| g.context_id)
        .collect();
    assert_eq!(picker_displayed, vec!["global"]);
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    window_handle
        .update(&mut vcx, |_, window, cx| {
            view.update(cx, |v, cx| v.set_search_query("shape", window, cx));
        })
        .unwrap();
    let filtered = view.read_with(&vcx, |v, cx| v.filtered_bindings(cx));
    assert_eq!(filtered.groups.len(), 1);
    assert_eq!(filtered.groups[0].entries.len(), 1);
    assert_eq!(filtered.groups[0].entries[0].action_id, "rect");
    let searched_displayed: Vec<String> = view
        .read_with(&vcx, |v, cx| v.displayed_groups(cx))
        .into_iter()
        .map(|g| g.context_id)
        .collect();
    assert_eq!(searched_displayed, vec!["canvas"]);

    // Inline single-context mode includes contexts with include_in_settings == false.
    let (_hidden_win, _, hidden_view, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            KeyBindingsView::new(
                registry,
                Some("hidden".to_string()),
                KeyBindingsPresentation::Embedded,
                KeyBindingsStyle::Dense,
                window,
                cx,
            )
        });
    let hidden_groups = hidden_view
        .read_with(cx, |v, cx| v.filtered_bindings(cx))
        .groups;
    assert_eq!(hidden_groups.len(), 1);
    assert_eq!(hidden_groups[0].context_id, "hidden");

    // Customize, open AlertDialog via Reset All, focus OK, and confirm via Enter.
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    let palette = ActionRef::new("canvas", "palette");
    registry.update(&mut vcx, |reg, cx| {
        reg.set_shortcuts(&palette, vec![sc("cmd+shift+p")], cx)
            .unwrap();
    });
    assert!(view.read_with(&vcx, |v, cx| v.has_customizations(cx)));
    window_handle
        .update(&mut vcx, |_, window, cx| {
            window.activate_window();
            view.update(cx, |v, cx| v.open_reset_all_dialog(window, cx));
            assert!(window.has_active_dialog(cx));
        })
        .unwrap();
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.focus_next(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let enter = Keystroke::parse("enter").unwrap();
    vcx.simulate_event(KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent { keystroke: enter });
    vcx.run_until_parked();
    assert!(
        !window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette)),
        vec![sc("cmd+k")]
    );
    assert!(!view.read_with(&vcx, |v, cx| v.has_customizations(cx)));
}

#[gpui::test]
fn shortcut_preferences_view_renders_and_updates_hint_preferences(cx: &mut TestAppContext) {
    let (window_handle, registry, prefs, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            ShortcutPreferencesView::new(
                registry,
                KeyBindingsPresentation::default(),
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
        });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    assert!(prefs.read_with(&vcx, |p, cx| {
        p.hint_preferences()
            .read(cx)
            .registry()
            .read(cx)
            .hints_enabled()
    }));

    // Click "Once per session" tab via its rendered bounds.
    let tab_1 = vcx
        .debug_bounds("shortcutkit-hint-frequency-tab-1")
        .expect("frequency tab 1 bounds")
        .center();
    vcx.simulate_click(tab_1, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.hint_frequency()),
        HintPolicy::OncePerSession
    );

    // Click the hints-enabled Switch to disable hints.
    let switch_pos = vcx
        .debug_bounds("shortcutkit-hints-enabled-switch")
        .expect("hints switch bounds")
        .center();
    vcx.simulate_click(switch_pos, Modifiers::default());
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(!registry.read_with(&vcx, |r, _| r.hints_enabled()));

    // Clicking a frequency tab while hints are disabled must not mutate hint_frequency.
    let tab_0 = vcx
        .debug_bounds("shortcutkit-hint-frequency-tab-0")
        .expect("frequency tab 0 bounds")
        .center();
    vcx.simulate_click(tab_0, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.hint_frequency()),
        HintPolicy::OncePerSession
    );

    // Re-enable hints and verify clicking the timeout tab preserves a custom 60s timeout.
    vcx.simulate_click(switch_pos, Modifiers::default());
    vcx.run_until_parked();
    assert!(registry.read_with(&vcx, |r, _| r.hints_enabled()));

    registry.update(&mut vcx, |reg, cx| {
        reg.set_hint_frequency(HintPolicy::Timeout(Duration::from_secs(60)), cx);
    });
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let tab_2 = vcx
        .debug_bounds("shortcutkit-hint-frequency-tab-2")
        .expect("frequency tab 2 bounds")
        .center();
    vcx.simulate_click(tab_2, Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.hint_frequency()),
        HintPolicy::Timeout(Duration::from_secs(60))
    );
}

#[gpui::test]
fn idle_focused_recorder_clears_instead_of_firing_host_backspace_shortcut(cx: &mut TestAppContext) {
    let fired = Rc::new(RefCell::new(0usize));
    let fired_cb = Rc::clone(&fired);

    let (window_handle, registry, recorder, _) = open_in_root(
        cx,
        move |cx| {
            let reg = build_registry(cx);
            let rect = ActionRef::new("canvas", "rect");
            reg.update(cx, |r, cx| {
                r.set_shortcuts(&rect, vec![sc("backspace")], cx).unwrap();
                r.register_handler(rect, move |_, _, _| {
                    *fired_cb.borrow_mut() += 1;
                });
            });
            reg
        },
        |registry, window, cx| {
            ScopedShortcutRecorder::new(
                "host-rec",
                registry,
                ScopePolicy::Local,
                ShortcutKind::Discrete,
                Some(sc("cmd+k")),
                window,
                cx,
            )
            .platform(Platform::MacOs)
        },
    );
    let window_id = window_handle.window_id();
    let _guard = registry
        .update(cx, |r, cx| r.activate_context(window_id, "canvas", cx))
        .unwrap();
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.update(|window, cx| {
        let fh = recorder.read(cx).focus_handle(cx);
        fh.focus(window, cx);
        window.draw(cx).clear(cx);
    });

    vcx.simulate_keystrokes("backspace");
    assert_eq!(*fired.borrow(), 0);
    assert_eq!(recorder.read_with(&vcx, |r, _| r.shortcut().cloned()), None);
}

#[gpui::test]
fn shortcut_row_propagates_platform_to_recorders(cx: &mut TestAppContext) {
    let summon = ActionRef::new("global", "summon");
    let summon_for_view = summon.clone();
    let (window_handle, _registry, row, _) =
        open_in_root(cx, build_registry, move |registry, window, cx| {
            ShortcutRowView::new(
                registry,
                summon_for_view,
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
            .platform(Platform::Windows, cx)
        });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let primary = row.read_with(&vcx, |r, _| r.primary_recorder().clone());
    let alt = row.read_with(&vcx, |r, _| r.alt_recorder().clone());
    assert_eq!(
        primary.read_with(&vcx, |r, _| r.target_platform()),
        Platform::Windows
    );
    assert_eq!(
        alt.read_with(&vcx, |r, _| r.target_platform()),
        Platform::Windows
    );
}

#[gpui::test]
fn recorder_accesskit_states_and_keyboard_operation_for_recording_chord_and_cancel(
    cx: &mut TestAppContext,
) {
    let palette_ref = ActionRef::new("canvas", "palette");
    let palette_for_view = palette_ref.clone();
    let (window_handle, registry, row, _) =
        open_in_root(cx, build_registry, move |registry, window, cx| {
            ShortcutRowView::new(
                registry,
                palette_for_view,
                KeyBindingsStyle::Regular,
                window,
                cx,
            )
            .platform(Platform::MacOs, cx)
        });
    let window_id = window_handle.window_id();
    let primary = row.read_with(cx, |r, _| r.primary_recorder().clone());
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    // Initial idle state exposes named recorder groups and button triggers.
    let idle = capture_tree(&mut vcx);
    assert!(
        idle.find_by_role_and_label("Group", "Open Palette primary shortcut")
            .is_some()
    );
    let primary_btn = idle
        .find_by_role_and_label("Button", "Open Palette primary shortcut: ⌘K")
        .expect("primary recorder button");
    assert!(primary_btn.actions.iter().any(|a| a == "Click"));
    assert!(primary_btn.actions.iter().any(|a| a == "Focus"));
    assert!(
        idle.find_by_role_and_label("Button", "Open Palette alternate shortcut: Add alt…")
            .is_some()
    );

    // Keyboard focus reaches the primary recorder trigger and moves both forward and backward when idle.
    vcx.update(|window, cx| window.focus_next(cx));
    let focused_idle = capture_tree(&mut vcx);
    let focused = focused_idle.focused_node().expect("focused node");
    assert_eq!(focused.role, "Button");
    assert_eq!(
        focused.label.as_deref(),
        Some("Open Palette primary shortcut: ⌘K")
    );
    vcx.simulate_keystrokes("tab");
    let on_alt = capture_tree(&mut vcx);
    assert_eq!(
        on_alt.focused_node().and_then(|n| n.label.as_deref()),
        Some("Open Palette alternate shortcut: Add alt…")
    );
    vcx.simulate_keystrokes("shift-tab");
    let back_on_primary = capture_tree(&mut vcx);
    assert_eq!(
        back_on_primary
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⌘K")
    );

    // Space activates recording via keyboard; chord and cancel buttons appear with useful names.
    vcx.simulate_keystrokes("space");
    assert!(primary.read_with(&vcx, |r, _| r.is_recording()));
    assert!(registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));

    let recording = capture_tree(&mut vcx);
    let rec_focus = recording.focused_node().expect("focused trigger");
    assert_eq!(
        rec_focus.label.as_deref(),
        Some("Open Palette primary shortcut: recording, press shortcut")
    );
    let chord_btn = recording
        .find_by_role_and_label("Button", "2-step chord mode")
        .expect("chord toggle button");
    assert_eq!(chord_btn.toggled.as_deref(), Some("False"));
    assert!(
        recording
            .find_by_role_and_label("Button", "Cancel recording")
            .is_some()
    );

    // Bare Tab and Shift+Tab remain recordable while actively capturing on the trigger.
    vcx.simulate_keystrokes("tab");
    let after_tab_capture = capture_tree(&mut vcx);
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette_ref)),
        vec![sc("tab")]
    );
    assert_eq!(
        after_tab_capture
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⇥")
    );

    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("shift-tab");
    let after_shift_tab_capture = capture_tree(&mut vcx);
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette_ref)),
        vec![sc("shift+tab")]
    );
    assert_eq!(
        after_shift_tab_capture
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⇧⇥")
    );

    // Shift+Enter from idle starts 2-step chord recording via keyboard and captures a Tab-prefixed chord.
    vcx.simulate_keystrokes("shift-enter");
    assert!(primary.read_with(&vcx, |r, _| r.is_recording() && r.is_chord_mode()));
    let chord_ready = capture_tree(&mut vcx);
    assert_eq!(
        chord_ready.focused_node().and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: recording 2-step chord, press step 1 of 2")
    );
    let chord_btn_on = chord_ready
        .find_by_role_and_label("Button", "2-step chord mode")
        .expect("toggled chord button");
    assert_eq!(chord_btn_on.toggled.as_deref(), Some("True"));

    vcx.simulate_keystrokes("tab");
    let after_step1 = capture_tree(&mut vcx);
    assert!(primary.read_with(&vcx, |r, _| r.is_recording() && r.pending_step().is_some()));
    assert_eq!(
        after_step1.focused_node().and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: recording 2-step chord, ⇥ pressed, press step 2")
    );
    vcx.simulate_keystrokes("cmd-r");
    let _ = capture_tree(&mut vcx);
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette_ref)),
        vec![sc("tab, cmd+r")]
    );

    // Focusing child recording controls (chord toggle / cancel) allows Space/Enter/Escape/Tab operation.
    let enter = Keystroke::parse("enter").unwrap();
    let space = Keystroke::parse("space").unwrap();
    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.update(|window, cx| window.focus_next(cx));
    let on_chord = capture_tree(&mut vcx);
    assert!(primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        on_chord.focused_node().and_then(|n| n.label.as_deref()),
        Some("2-step chord mode")
    );
    vcx.simulate_event(KeyDownEvent {
        keystroke: space.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent { keystroke: space });
    vcx.run_until_parked();
    assert!(primary.read_with(&vcx, |r, _| r.is_recording() && r.is_chord_mode()));
    let _ = capture_tree(&mut vcx);

    // Move focus to Cancel button and activate via Enter; recording cancels and focus returns to trigger.
    vcx.update(|window, cx| window.focus_next(cx)); // chord
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab"); // cancel
    let on_cancel = capture_tree(&mut vcx);
    assert!(primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        on_cancel.focused_node().and_then(|n| n.label.as_deref()),
        Some("Cancel recording")
    );
    vcx.simulate_event(KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent {
        keystroke: enter.clone(),
    });
    vcx.run_until_parked();
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));
    let after_cancel = capture_tree(&mut vcx);
    assert_eq!(
        after_cancel.focused_node().and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⇥ ⌘R")
    );

    // Escape while focused on a child recording control also cancels and restores focus to trigger.
    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.update(|window, cx| window.focus_next(cx));
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("escape");
    let after_child_escape = capture_tree(&mut vcx);
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert_eq!(
        after_child_escape
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⇥ ⌘R")
    );

    // Tabbing past the cancel button leaves the recorder group and cancels recording cleanly.
    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.update(|window, cx| window.focus_next(cx)); // chord
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab"); // cancel
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab"); // alternate recorder trigger
    let after_tab_out = capture_tree(&mut vcx);
    assert!(!primary.read_with(&vcx, |r, _| r.is_recording()));
    assert!(!registry.read_with(&vcx, |r, _| r.is_window_suppressed(window_id)));
    assert_eq!(
        after_tab_out
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette alternate shortcut: Add alt…")
    );
    vcx.simulate_keystrokes("shift-tab"); // back to primary trigger
    let _ = capture_tree(&mut vcx);

    // Tabbing to Reset and activating via Enter restores default binding and focus.
    vcx.simulate_keystrokes("tab"); // alt recorder
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab"); // reset button
    let on_reset = capture_tree(&mut vcx);
    assert_eq!(
        on_reset.focused_node().and_then(|n| n.label.as_deref()),
        Some("Reset Open Palette to default binding")
    );
    vcx.simulate_event(KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    vcx.simulate_event(KeyUpEvent { keystroke: enter });
    vcx.run_until_parked();
    let after_reset = capture_tree(&mut vcx);
    assert_eq!(
        registry.read_with(&vcx, |r, _| r.shortcuts_for(&palette_ref)),
        vec![sc("cmd+k")]
    );
    assert_eq!(
        after_reset.focused_node().and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⌘K")
    );
}

#[gpui::test]
fn recorder_escape_inside_dialog_cancels_recording_without_closing_dialog(cx: &mut TestAppContext) {
    let (window_handle, registry, _view, _) = open_in_root(cx, build_registry, |_, _, _| EmptyView);
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);

    let recorder = window_handle
        .update(&mut vcx, |_, window, cx| {
            let rec = cx.new(|cx| {
                ScopedShortcutRecorder::new(
                    "dialog-rec",
                    registry.clone(),
                    ScopePolicy::Local,
                    ShortcutKind::Discrete,
                    Some(sc("cmd+k")),
                    window,
                    cx,
                )
                .platform(Platform::MacOs)
            });
            let rec_for_dialog = rec.clone();
            window.open_dialog(cx, move |dialog, _, _| dialog.child(rec_for_dialog.clone()));
            rec
        })
        .unwrap();
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    // Escape from trigger cancels recording without closing the enclosing dialog.
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );

    // Escape from focused child chord button also cancels recording without closing the dialog.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.update(|window, cx| window.focus_next(cx));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
}

#[gpui::test]
fn recorder_end_to_end_keyboard_journey_inside_dialog_without_injected_focus(
    cx: &mut TestAppContext,
) {
    let (window_handle, registry, _view, _) = open_in_root(cx, build_registry, |_, _, _| EmptyView);
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let (before_focus, recorder) = window_handle
        .update(&mut vcx, |_, window, cx| {
            let before_focus = cx.focus_handle().tab_stop(true).tab_index(0);
            let rec = cx.new(|cx| {
                ScopedShortcutRecorder::new(
                    "dialog-e2e-rec",
                    registry.clone(),
                    ScopePolicy::Local,
                    ShortcutKind::Discrete,
                    Some(sc("cmd+k")),
                    window,
                    cx,
                )
                .accessibility_label("Open Palette shortcut")
                .platform(Platform::MacOs)
            });
            let before_for_dialog = before_focus.clone();
            let rec_for_dialog = rec.clone();
            window.open_dialog(cx, move |dialog, _, _| {
                dialog.child(
                    gpui_component::v_flex()
                        .gap_2()
                        .child(
                            div()
                                .id("before-rec")
                                .role(Role::Button)
                                .aria_label("Before recorder")
                                .track_focus(&before_for_dialog)
                                .child("Before recorder"),
                        )
                        .child(rec_for_dialog.clone())
                        .child(
                            gpui_component::button::Button::new("after-rec")
                                .label("After recorder"),
                        ),
                )
            });
            (before_focus, rec)
        })
        .unwrap();
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    // Fixture setup: place initial focus on the preceding control.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            before_focus.focus(window, cx);
        })
        .unwrap();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Before recorder")
    );

    // Pure keyboard user sequence: Tab to trigger, Enter + Escape (dialog stays open).
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette shortcut: ⌘K")
    );
    vcx.simulate_keystrokes("enter");
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording()));
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette shortcut: ⌘K")
    );

    // Capture bare Tab, then Shift+Tab.
    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("tab"))
    );
    let _ = capture_tree(&mut vcx);

    vcx.simulate_keystrokes("enter");
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("shift+tab"))
    );
    let _ = capture_tree(&mut vcx);

    // Shift+Enter starts chord mode; Escape cancels without dismissing dialog.
    vcx.simulate_keystrokes("shift-enter");
    assert!(recorder.read_with(&vcx, |r, _| r.is_recording() && r.is_chord_mode()));
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(!recorder.read_with(&vcx, |r, _| r.is_recording()));
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
    let _ = capture_tree(&mut vcx);

    // Shift+Enter captures a Tab-prefixed 2-step chord.
    vcx.simulate_keystrokes("shift-enter");
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("tab");
    let _ = capture_tree(&mut vcx);
    vcx.simulate_keystrokes("cmd-r");
    assert_eq!(
        recorder.read_with(&vcx, |r, _| r.shortcut().cloned()),
        Some(sc("tab, cmd+r"))
    );
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette shortcut: ⇥ ⌘R")
    );

    // Onward Tab to following control, then Shift+Tab back to trigger and preceding control.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("After recorder")
    );
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette shortcut: ⇥ ⌘R")
    );
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Before recorder")
    );
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap()
    );
}

#[gpui::test]
fn global_recorder_exposes_validation_error_alert_in_accesskit_tree(cx: &mut TestAppContext) {
    let (window_handle, _registry, recorder, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            ScopedShortcutRecorder::new(
                "global-a11y-rec",
                registry,
                ScopePolicy::Global,
                ShortcutKind::Discrete,
                Some(sc("ctrl+opt+space")),
                window,
                cx,
            )
            .accessibility_label("Summon App shortcut")
            .platform(Platform::MacOs)
        });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    window_handle
        .update(&mut vcx, |_, window, cx| {
            recorder.update(cx, |rec, cx| rec.start_recording(window, cx));
        })
        .unwrap();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.simulate_keystrokes("fn-k");
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    let json = vcx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree captured");
    let tree = common::A11yTree::parse(&json);
    let alerts = tree.nodes_with_role("Alert");
    assert_eq!(alerts.len(), 1);
    assert!(
        alerts[0]
            .label
            .as_deref()
            .is_some_and(|msg| msg.contains("Fn"))
    );
    let focused = tree.focused_node().expect("focused trigger");
    assert!(
        focused
            .description
            .as_deref()
            .is_some_and(|msg| msg.contains("Fn"))
    );
}

struct PreferencesJourneyShell {
    before_focus: FocusHandle,
    prefs: Entity<ShortcutPreferencesView>,
}

impl Render for PreferencesJourneyShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        gpui_component::v_flex()
            .size_full()
            .gap_2()
            .child(
                div()
                    .id("before-preferences")
                    .role(Role::Button)
                    .aria_label("Before preferences")
                    .track_focus(&self.before_focus)
                    .child("Before preferences"),
            )
            .child(div().flex_1().min_h_0().child(self.prefs.clone()))
    }
}

#[gpui::test]
fn preferences_picker_keyboard_journey_and_accesskit_semantics(cx: &mut TestAppContext) {
    let (window_handle, _registry, shell, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            let before_focus = cx.focus_handle().tab_stop(true).tab_index(0);
            let prefs = cx.new(|cx| {
                ShortcutPreferencesView::new(
                    registry,
                    KeyBindingsPresentation::Standalone {
                        search: true,
                        layout: ContextLayout::Picker,
                    },
                    KeyBindingsStyle::Regular,
                    window,
                    cx,
                )
            });
            PreferencesJourneyShell {
                before_focus,
                prefs,
            }
        });
    let (before_focus, prefs) =
        shell.read_with(cx, |s, _| (s.before_focus.clone(), s.prefs.clone()));
    let key_bindings = prefs.read_with(cx, |p, _| p.key_bindings().clone());
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    // Fixture setup only: focus the preceding neighbor control once, then use only user keystrokes.
    window_handle
        .update(&mut vcx, |_, window, cx| {
            window.activate_window();
            before_focus.focus(window, cx);
        })
        .unwrap();

    let initial = capture_tree(&mut vcx);
    assert_eq!(
        initial.focused_node().and_then(|n| n.label.as_deref()),
        Some("Before preferences")
    );
    assert!(
        initial
            .find_by_role_and_label("SearchInput", "Search shortcuts")
            .is_some()
    );
    assert!(initial.nodes_with_role("Heading").is_empty());

    let picker_list = initial
        .find_by_role_and_label("TabList", "Shortcut contexts")
        .expect("context picker tablist");
    assert_eq!(picker_list.orientation.as_deref(), Some("Horizontal"));

    let canvas_tab = initial
        .find_by_role_and_label("Tab", "Canvas")
        .expect("Canvas tab");
    assert_eq!(canvas_tab.selected, Some(true));
    assert_eq!(canvas_tab.position_in_set, Some(0));
    assert_eq!(canvas_tab.size_of_set, Some(2));
    assert_eq!(
        canvas_tab.description.as_deref(),
        Some("Has shortcut conflicts")
    );

    let global_tab = initial
        .find_by_role_and_label("Tab", "Global")
        .expect("Global tab");
    assert_eq!(global_tab.selected, Some(false));
    assert_eq!(global_tab.position_in_set, Some(1));
    assert_eq!(global_tab.size_of_set, Some(2));
    assert_eq!(global_tab.description, None);

    let rect_conflict = initial
        .find_by_role_and_label("Button", "Rectangle Tool: 1 shortcut conflict")
        .expect("Rectangle Tool conflict button");
    assert_eq!(rect_conflict.expanded, Some(false));
    assert_eq!(
        rect_conflict.description.as_deref(),
        Some("Show shortcut conflicts")
    );

    // Tab from preceding neighbor through HintPreferencesView into Search shortcuts.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Show shortcut hints")
    );
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Once per session")
    );
    vcx.simulate_keystrokes("tab");
    let on_search = capture_tree(&mut vcx);
    assert_eq!(
        on_search.focused_node().map(|n| n.role.as_str()),
        Some("SearchInput")
    );
    assert_eq!(
        on_search.focused_node().and_then(|n| n.label.as_deref()),
        Some("Search shortcuts")
    );

    // Typing into Search filters bindings and exposes visible context group heading while picker hides.
    vcx.simulate_keystrokes("s h a p e");
    vcx.run_until_parked();
    let while_searching = capture_tree(&mut vcx);
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.search_query().to_string()),
        "shape"
    );
    assert!(
        while_searching
            .find_by_role_and_label("TabList", "Shortcut contexts")
            .is_none()
    );
    let search_headings = while_searching.nodes_with_role("Heading");
    assert_eq!(search_headings.len(), 1);
    assert_eq!(search_headings[0].label.as_deref(), Some("Canvas"));
    assert_eq!(search_headings[0].level, Some(3));
    assert!(
        while_searching
            .find_by_role_and_label("Button", "Rectangle Tool primary shortcut: R")
            .is_some()
    );
    assert!(
        while_searching
            .find_by_role_and_label("Button", "Open Palette primary shortcut: ⌘K")
            .is_none()
    );

    // Clear search via keyboard; picker returns and per-context heading hides again.
    vcx.simulate_keystrokes("cmd-a backspace");
    vcx.run_until_parked();
    let cleared = capture_tree(&mut vcx);
    assert!(key_bindings.read_with(&vcx, |v, _| v.search_query().is_empty()));
    assert!(
        cleared
            .find_by_role_and_label("TabList", "Shortcut contexts")
            .is_some()
    );
    assert!(cleared.nodes_with_role("Heading").is_empty());

    // Tab from Search skips disabled Reset All and lands on selected context tab (Canvas).
    vcx.simulate_keystrokes("tab");
    let on_canvas_tab = capture_tree(&mut vcx);
    assert_eq!(
        on_canvas_tab.focused_node().map(|n| n.role.as_str()),
        Some("Tab")
    );
    assert_eq!(
        on_canvas_tab
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );

    // Arrow Right moves focus to Global without changing selection until Enter activates it.
    vcx.simulate_keystrokes("right");
    let on_global_tab = capture_tree(&mut vcx);
    assert_eq!(
        on_global_tab
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Global")
    );
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("canvas".to_string())
    );

    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let after_select_global = capture_tree(&mut vcx);
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("global".to_string())
    );
    assert_eq!(
        after_select_global
            .find_by_role_and_label("Tab", "Global")
            .and_then(|n| n.selected),
        Some(true)
    );
    assert_eq!(
        after_select_global
            .find_by_role_and_label("Tab", "Canvas")
            .and_then(|n| n.selected),
        Some(false)
    );
    assert!(
        after_select_global
            .find_by_role_and_label("Button", "Open Palette primary shortcut: ⌘K")
            .is_none()
    );
    assert!(
        after_select_global
            .nodes_with_role("Button")
            .iter()
            .any(|n| n
                .label
                .as_deref()
                .is_some_and(|l| l.starts_with("Summon App primary shortcut:")))
    );

    // Home/End/Left + Space activate Canvas again.
    vcx.simulate_keystrokes("home");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );
    vcx.simulate_keystrokes("end");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Global")
    );
    vcx.simulate_keystrokes("left");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );
    vcx.simulate_keystrokes("space");
    vcx.run_until_parked();
    let back_on_canvas = capture_tree(&mut vcx);
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("canvas".to_string())
    );
    assert!(
        back_on_canvas
            .find_by_role_and_label("Button", "Open Palette primary shortcut: ⌘K")
            .is_some()
    );

    // Tab exits the single-stop TabList and reaches the conflict popover trigger button.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⌘K")
    );
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette alternate shortcut: Add alt…")
    );
    vcx.simulate_keystrokes("tab");
    let on_conflict_btn = capture_tree(&mut vcx);
    assert_eq!(
        on_conflict_btn
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Rectangle Tool: 1 shortcut conflict")
    );
    assert_eq!(
        on_conflict_btn.focused_node().and_then(|n| n.expanded),
        Some(false)
    );

    // Enter opens the conflict popover with accessible Dialog, List, and conflict description text.
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let popover_open = capture_tree(&mut vcx);
    assert_eq!(
        popover_open
            .find_by_role_and_label("Button", "Rectangle Tool: 1 shortcut conflict")
            .and_then(|n| n.expanded),
        Some(true)
    );
    assert!(!popover_open.nodes_with_role("Dialog").is_empty());
    assert!(
        popover_open
            .find_by_role_and_label("List", "Shortcut conflicts")
            .is_some()
    );
    let conflict_items = popover_open.nodes_with_role("ListItem");
    assert_eq!(conflict_items.len(), 1);
    let conflict_text = conflict_items[0].label.as_deref().unwrap_or("");
    assert!(conflict_text.contains("Duplicate shortcut"));
    assert!(conflict_text.contains("canvas.rect"));
    assert!(conflict_text.contains("canvas.dup"));

    // Escape dismisses the popover and returns focus to the conflict trigger button.
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    let popover_closed = capture_tree(&mut vcx);
    assert!(popover_closed.nodes_with_role("Dialog").is_empty());
    assert!(
        popover_closed
            .find_by_role_and_label("List", "Shortcut conflicts")
            .is_none()
    );
    assert_eq!(
        popover_closed
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Rectangle Tool: 1 shortcut conflict")
    );
    assert_eq!(
        popover_closed.focused_node().and_then(|n| n.expanded),
        Some(false)
    );

    // Space also opens the popover, and Escape dismisses and returns focus.
    vcx.simulate_keystrokes("space");
    vcx.run_until_parked();
    assert!(!capture_tree(&mut vcx).nodes_with_role("Dialog").is_empty());
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    let after_space_escape = capture_tree(&mut vcx);
    assert!(after_space_escape.nodes_with_role("Dialog").is_empty());
    assert_eq!(
        after_space_escape
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Rectangle Tool: 1 shortcut conflict")
    );

    // Shift+Tab walks cleanly backward from conflict button -> row recorders -> context picker -> Search.
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette alternate shortcut: Add alt…")
    );
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Open Palette primary shortcut: ⌘K")
    );
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Search shortcuts")
    );

    // Focus Canvas tab first, then mouse click Global tab: both selection and focus move to Global.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );
    let global_tab_pos = vcx
        .debug_bounds("shortcutkit-context-tab-1")
        .expect("Global context tab bounds")
        .center();
    vcx.simulate_click(global_tab_pos, Modifiers::default());
    vcx.run_until_parked();
    let after_mouse_select = capture_tree(&mut vcx);
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("global".to_string())
    );
    assert_eq!(
        after_mouse_select
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Global")
    );
    assert_eq!(
        after_mouse_select
            .find_by_role_and_label("Tab", "Global")
            .and_then(|n| n.selected),
        Some(true)
    );
    // Pressing Enter afterwards keeps Global selected (no stale focus on Canvas).
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("global".to_string())
    );
}

#[gpui::test]
fn preferences_stacked_exposes_visible_context_headings_and_empty_search_status(
    cx: &mut TestAppContext,
) {
    let (window_handle, _registry, shell, _) =
        open_in_root(cx, build_registry, |registry, window, cx| {
            let before_focus = cx.focus_handle().tab_stop(true).tab_index(0);
            let prefs = cx.new(|cx| {
                ShortcutPreferencesView::new(
                    registry,
                    KeyBindingsPresentation::Standalone {
                        search: true,
                        layout: ContextLayout::Stacked,
                    },
                    KeyBindingsStyle::Regular,
                    window,
                    cx,
                )
            });
            PreferencesJourneyShell {
                before_focus,
                prefs,
            }
        });
    let before_focus = shell.read_with(cx, |s, _| s.before_focus.clone());
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    window_handle
        .update(&mut vcx, |_, window, cx| {
            window.activate_window();
            before_focus.focus(window, cx);
        })
        .unwrap();

    let stacked = capture_tree(&mut vcx);
    assert!(
        stacked
            .find_by_role_and_label("SearchInput", "Search shortcuts")
            .is_some()
    );
    assert!(
        stacked
            .find_by_role_and_label("TabList", "Shortcut contexts")
            .is_none()
    );
    let headings: Vec<(&str, Option<u64>)> = stacked
        .nodes_with_role("Heading")
        .into_iter()
        .filter_map(|n| n.label.as_deref().map(|label| (label, n.level)))
        .collect();
    assert!(headings.contains(&("Canvas", Some(3))));
    assert!(headings.contains(&("Global", Some(3))));
    assert_eq!(headings.len(), 2);

    // Tab into search and enter a query with no matches; Status node announces the empty state.
    vcx.simulate_keystrokes("tab tab tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Search shortcuts")
    );
    vcx.simulate_keystrokes("z z z z");
    vcx.run_until_parked();
    let empty = capture_tree(&mut vcx);
    assert!(empty.nodes_with_role("Heading").is_empty());
    assert!(
        empty
            .find_by_role_and_label("Status", "No shortcuts match your search.")
            .is_some()
    );
}

#[gpui::test]
fn conflict_popover_warning_labels_and_mouse_click_work(cx: &mut TestAppContext) {
    use gpui_shortcutkit::core::conflicts::{Conflict, Occurrence};
    use gpui_shortcutkit::core::shortcut::KeyboardLayoutFamily;
    use gpui_shortcutkit::ui::ConflictPopover;

    struct WarningPopoverView {
        conflicts: Vec<Conflict>,
    }

    impl Render for WarningPopoverView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            gpui_component::h_flex().p_4().child(
                div()
                    .debug_selector(|| "warn-popover-trigger-wrap".to_string())
                    .child(
                        ConflictPopover::new("warn-popover", self.conflicts.clone())
                            .platform(Platform::MacOs),
                    ),
            )
        }
    }

    let conflicts = vec![
        Conflict::SystemShared {
            action: Occurrence::new("app", "spot", sc("cmd+space")),
        },
        Conflict::LayoutExclusiveKey {
            occurrence: Occurrence::new("app", "iso", sc("iso-section")),
            layout: KeyboardLayoutFamily::Iso,
        },
    ];
    let (window_handle, _registry, _view, _) = open_in_root(cx, build_registry, move |_, _, _| {
        WarningPopoverView { conflicts }
    });
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    let closed = capture_tree(&mut vcx);
    let trigger = closed
        .find_by_role_and_label("Button", "2 shortcut warnings")
        .expect("warning conflict button");
    assert_eq!(trigger.expanded, Some(false));
    assert_eq!(
        trigger.description.as_deref(),
        Some("Show shortcut warnings")
    );

    // Tab to the warning button and open with Enter; verify warning list and both items.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("2 shortcut warnings")
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    let open = capture_tree(&mut vcx);
    assert!(
        open.find_by_role_and_label("List", "Shortcut warnings")
            .is_some()
    );
    let items = open.nodes_with_role("ListItem");
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|n| {
        n.label
            .as_deref()
            .is_some_and(|l| l.contains("system shortcut"))
    }));
    assert!(
        items
            .iter()
            .any(|n| n.label.as_deref().is_some_and(|l| l.contains("ISO")))
    );
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    let closed_again = capture_tree(&mut vcx);
    assert!(closed_again.nodes_with_role("Dialog").is_empty());
    assert_eq!(
        closed_again.focused_node().and_then(|n| n.label.as_deref()),
        Some("2 shortcut warnings")
    );

    // Mouse click still opens and toggles the conflict popover.
    let trigger_pos = vcx
        .debug_bounds("warn-popover-trigger-wrap")
        .expect("warning popover trigger bounds")
        .center();
    vcx.simulate_click(trigger_pos, Modifiers::default());
    vcx.run_until_parked();
    let opened_by_mouse = capture_tree(&mut vcx);
    assert!(!opened_by_mouse.nodes_with_role("Dialog").is_empty());
    assert_eq!(
        opened_by_mouse
            .find_by_role_and_label("Button", "2 shortcut warnings")
            .and_then(|n| n.expanded),
        Some(true)
    );
    vcx.simulate_click(trigger_pos, Modifiers::default());
    vcx.run_until_parked();
    let closed_by_mouse = capture_tree(&mut vcx);
    assert!(closed_by_mouse.nodes_with_role("Dialog").is_empty());
    assert_eq!(
        closed_by_mouse
            .find_by_role_and_label("Button", "2 shortcut warnings")
            .and_then(|n| n.expanded),
        Some(false)
    );
}

#[gpui::test]
fn context_picker_enter_inside_confirm_dialog_selects_without_confirming_dialog(
    cx: &mut TestAppContext,
) {
    let confirmed = Rc::new(RefCell::new(0usize));
    let confirmed_cb = Rc::clone(&confirmed);

    let (window_handle, registry, _view, _) = open_in_root(cx, build_registry, |_, _, _| EmptyView);
    let mut vcx = VisualTestContext::from_window(window_handle.into(), cx);
    vcx.simulate_accessibility_activation();

    let (before_focus, key_bindings) = window_handle
        .update(&mut vcx, |_, window, cx| {
            let before_focus = cx.focus_handle().tab_stop(true).tab_index(0);
            let kb = cx.new(|cx| {
                KeyBindingsView::new(
                    registry.clone(),
                    None,
                    KeyBindingsPresentation::Standalone {
                        search: false,
                        layout: ContextLayout::Picker,
                    },
                    KeyBindingsStyle::Regular,
                    window,
                    cx,
                )
            });
            let before_for_dialog = before_focus.clone();
            let kb_for_dialog = kb.clone();
            window.open_dialog(cx, move |dialog, _, _| {
                let confirmed_ok = Rc::clone(&confirmed_cb);
                dialog
                    .on_ok(move |_, _, _| {
                        *confirmed_ok.borrow_mut() += 1;
                        true
                    })
                    .child(
                        gpui_component::v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("before-picker-in-dialog")
                                    .role(Role::Button)
                                    .aria_label("Before picker")
                                    .track_focus(&before_for_dialog)
                                    .child("Before picker"),
                            )
                            .child(kb_for_dialog.clone()),
                    )
            });
            (before_focus, kb)
        })
        .unwrap();
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));

    window_handle
        .update(&mut vcx, |_, window, cx| {
            window.activate_window();
            before_focus.focus(window, cx);
        })
        .unwrap();

    let capture_tree = |vcx: &mut VisualTestContext| {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        let json = vcx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a11y tree captured");
        common::A11yTree::parse(&json)
    };

    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Before picker")
    );

    // Tab from neighboring control onto Canvas tab, Right to Global, Enter to select Global.
    vcx.simulate_keystrokes("tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Canvas")
    );
    vcx.simulate_keystrokes("right");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Global")
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();

    assert_eq!(
        *confirmed.borrow(),
        0,
        "dialog must not confirm on picker Enter"
    );
    assert!(
        window_handle
            .update(&mut vcx, |_, window, cx| window.has_active_dialog(cx))
            .unwrap(),
        "dialog must remain open after picker Enter"
    );
    assert_eq!(
        key_bindings.read_with(&vcx, |v, _| v.selected_context_id().map(str::to_string)),
        Some("global".to_string())
    );

    // When focus leaves the picker (Shift+Tab back to Before picker), Dialog's Confirm still works on Enter.
    vcx.simulate_keystrokes("shift-tab");
    assert_eq!(
        capture_tree(&mut vcx)
            .focused_node()
            .and_then(|n| n.label.as_deref()),
        Some("Before picker")
    );
    vcx.simulate_keystrokes("enter");
    vcx.run_until_parked();
    assert_eq!(
        *confirmed.borrow(),
        1,
        "parent dialog Confirm must still work when focus is outside picker"
    );
}
