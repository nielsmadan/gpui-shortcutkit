#![cfg(feature = "ui")]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window, div,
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
