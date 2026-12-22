use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyBinding, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, ParentElement,
    PlatformInput, Render, ScrollDelta, ScrollEvent, Styled, TestAppContext, VisualTestContext,
    Window, actions, div, point, px,
};
use gpui_shortcutkit::action::{ActionRef, ShortcutDispatch};
use gpui_shortcutkit::context::ContextSpec;
use gpui_shortcutkit::core::define_actions;
use gpui_shortcutkit::core::persistence::{
    MemoryStore, RawState, ShortcutBindingsStore, StoreError,
};
use gpui_shortcutkit::core_registry::ShortcutRegistry;
use gpui_shortcutkit::host::{ScrollZone, ShortcutHost};
use gpui_shortcutkit::registry::{
    GpuiShortcutRegistry, RegistryEvent, SAVE_DEBOUNCE_DURATION, init_registry,
};
use gpui_shortcutkit::shortcut::{Platform, Shortcut, ShortcutKind};

actions!(test_keymap, [CompetingAction]);

define_actions! {
    enum CanvasAction {
        Palette {
            id: "palette",
            display_name: "Palette",
            defaults: ["cmd+k"],
        },
        Rect {
            id: "rect",
            display_name: "Rectangle",
            defaults: ["r"],
            allows_key_repeat: false,
        },
        Cancel {
            id: "cancel",
            display_name: "Cancel",
            defaults: ["escape"],
        },
        Copy {
            id: "copy",
            display_name: "Copy",
            defaults: ["cmd+c"],
        },
        Chord {
            id: "chord",
            display_name: "Chord",
            defaults: ["opt+cmd+k, cmd+r"],
        },
        ChordTwo {
            id: "chord_two",
            display_name: "Chord Two",
            defaults: ["cmd+j, cmd+t"],
        },
        ChordCopy {
            id: "chord_copy",
            display_name: "Chord Copy",
            defaults: ["opt+cmd+c, cmd+v"],
        },
        MixedChord {
            id: "mixed_chord",
            display_name: "Mixed Chord",
            defaults: ["opt+mouse-middle, cmd+y"],
        },
        MiddleClick {
            id: "middle_click",
            display_name: "Middle Click",
            defaults: ["mouse-middle"],
        },
        BareLeft {
            id: "bare_left",
            display_name: "Bare Left",
            defaults: ["mouse-left"],
        },
        Rotate {
            id: "rotate",
            display_name: "Rotate",
            kind: ShortcutKind::Continuous,
            defaults: ["opt+scroll-up @1"],
        },
    }
}

define_actions! {
    enum ExtraAction {
        Ping {
            id: "ping",
            display_name: "Ping",
            defaults: ["p"],
        },
    }
}

define_actions! {
    enum InputAction {
        Copy {
            id: "copy",
            display_name: "Input Copy",
            defaults: ["cmd+c"],
        },
    }
}

fn build_registry(cx: &mut App) -> Entity<GpuiShortcutRegistry> {
    let core = ShortcutRegistry::new(
        vec![
            ContextSpec::local::<CanvasAction>("canvas").build(),
            ContextSpec::local::<ExtraAction>("extra").build(),
            ContextSpec::local::<InputAction>("Input").build(),
        ],
        Vec::<BTreeSet<String>>::new(),
    )
    .expect("valid registry");
    let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
    init_registry(entity.clone(), cx);
    entity
}

struct TestRoot {
    registry: Entity<GpuiShortcutRegistry>,
    focus: FocusHandle,
    key_context: Option<&'static str>,
    use_scroll_zone: bool,
    keymap_hits: Rc<Cell<usize>>,
}

impl TestRoot {
    fn new(
        registry: Entity<GpuiShortcutRegistry>,
        key_context: Option<&'static str>,
        use_scroll_zone: bool,
        keymap_hits: Rc<Cell<usize>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            registry,
            focus: cx.focus_handle(),
            key_context,
            use_scroll_zone,
            keymap_hits,
        }
    }
}

impl Focusable for TestRoot {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TestRoot {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hits = Rc::clone(&self.keymap_hits);
        let mut inner = div().size_full().track_focus(&self.focus).on_action(
            move |_: &CompetingAction, _window, _cx| {
                hits.set(hits.get() + 1);
            },
        );
        if let Some(ctx) = self.key_context {
            inner = inner.key_context(ctx);
        }
        let body = if self.use_scroll_zone {
            ScrollZone::new(self.registry.clone(), inner).into_any_element()
        } else {
            inner.into_any_element()
        };
        let _ = cx;
        ShortcutHost::new(self.registry.clone(), body)
    }
}

fn open_window(
    cx: &mut TestAppContext,
    registry: Entity<GpuiShortcutRegistry>,
    key_context: Option<&'static str>,
    use_scroll_zone: bool,
    focus_root: bool,
) -> (gpui::WindowHandle<TestRoot>, Rc<Cell<usize>>) {
    let keymap_hits = Rc::new(Cell::new(0));
    let hits_clone = Rc::clone(&keymap_hits);
    let handle = cx.add_window(|_window, cx| {
        TestRoot::new(registry, key_context, use_scroll_zone, hits_clone, cx)
    });
    if focus_root {
        handle
            .update(cx, |root, window, cx| {
                root.focus.focus(window, cx);
            })
            .unwrap();
    }
    cx.run_until_parked();
    (handle, keymap_hits)
}

#[gpui::test]
fn interceptor_overrides_gpui_keymap_and_handles_unfocused_window(cx: &mut TestAppContext) {
    let registry = cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("cmd-k", CompetingAction, None)]);
        build_registry(cx)
    });

    let fired = Rc::new(Cell::new(0usize));
    let fired_cb = Rc::clone(&fired);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, _, _| {
            fired_cb.set(fired_cb.get() + 1);
        });
    });

    let (focused_win, keymap_hits) = open_window(cx, registry.clone(), None, false, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(focused_win.window_id(), "canvas", cx)
        })
        .unwrap();

    let mut vcx = VisualTestContext::from_window(focused_win.into(), cx);
    vcx.simulate_keystrokes("cmd-k");
    assert_eq!(fired.get(), 1);
    assert_eq!(keymap_hits.get(), 0);

    // Unfocused host window uses the interceptor fallback without double-dispatching.
    let (unfocused_win, unfocused_keymap_hits) =
        open_window(cx, registry.clone(), None, false, false);
    let _guard2 = registry
        .update(cx, |reg, cx| {
            reg.activate_context(unfocused_win.window_id(), "canvas", cx)
        })
        .unwrap();
    let mut uvcx = VisualTestContext::from_window(unfocused_win.into(), cx);
    uvcx.simulate_keystrokes("cmd-k");
    assert_eq!(fired.get(), 2);
    assert_eq!(unfocused_keymap_hits.get(), 0);
}

#[gpui::test]
fn two_phase_dispatch_allows_handler_to_mutate_registry(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let window_id = win.window_id();

    let _canvas_guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();

    let extra_guard: Rc<RefCell<Option<_>>> = Rc::new(RefCell::new(None));
    let extra_guard_cb = Rc::clone(&extra_guard);
    let reg_cb = registry.clone();
    let mutated = Rc::new(Cell::new(false));
    let mutated_cb = Rc::clone(&mutated);

    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, _, cx| {
            let new_shortcut = Shortcut::parse_ascii_for("cmd+j", Platform::MacOs).unwrap();
            let guard = reg_cb.update(cx, |r, cx| {
                r.set_shortcuts(
                    &gpui_shortcutkit::action::ActionRef::new("canvas", "palette"),
                    vec![new_shortcut],
                    cx,
                )
                .unwrap();
                r.activate_context(window_id, "extra", cx).unwrap()
            });
            *extra_guard_cb.borrow_mut() = Some(guard);
            mutated_cb.set(true);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.simulate_keystrokes("cmd-k");
    assert!(mutated.get());
    assert!(extra_guard.borrow().is_some());

    let bindings = registry.read_with(cx, |reg, _| {
        reg.shortcuts_for(&gpui_shortcutkit::action::ActionRef::new(
            "canvas", "palette",
        ))
    });
    assert_eq!(bindings[0].to_ascii(), "cmd+j");
}

#[gpui::test]
fn suppresses_held_key_repeat_when_disallowed(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let count = Rc::new(Cell::new(0usize));
    let count_cb = Rc::clone(&count);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            count_cb.set(count_cb.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.update(|window, cx| {
        let initial = KeyDownEvent {
            keystroke: Keystroke::parse("r").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        let held = KeyDownEvent {
            keystroke: Keystroke::parse("r").unwrap(),
            is_held: true,
            prefer_character_input: false,
        };
        let _ = window.dispatch_event(PlatformInput::KeyDown(initial), cx);
        let _ = window.dispatch_event(PlatformInput::KeyDown(held), cx);
    });

    assert_eq!(count.get(), 1);
}

#[gpui::test]
fn focus_gate_suppresses_bare_keys_and_defers_standard_editing_in_input(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), Some("Input"), false, true);
    let window_id = win.window_id();

    let _canvas_guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();

    let rect_hits = Rc::new(Cell::new(0usize));
    let palette_hits = Rc::new(Cell::new(0usize));
    let esc_hits = Rc::new(Cell::new(0usize));
    let canvas_copy_hits = Rc::new(Cell::new(0usize));
    let input_copy_hits = Rc::new(Cell::new(0usize));

    let r = Rc::clone(&rect_hits);
    let p = Rc::clone(&palette_hits);
    let e = Rc::clone(&esc_hits);
    let cc = Rc::clone(&canvas_copy_hits);
    let ic = Rc::clone(&input_copy_hits);

    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, _, _| {
            p.set(p.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Cancel, move |_, _, _| {
            e.set(e.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Copy, move |_, _, _| {
            cc.set(cc.get() + 1);
        });
        reg.register_action_handler("Input", InputAction::Copy, move |_, _, _| {
            ic.set(ic.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.simulate_keystrokes("r");
    vcx.simulate_keystrokes("cmd-k");
    vcx.simulate_keystrokes("escape");
    vcx.simulate_keystrokes("cmd-c");

    assert_eq!(rect_hits.get(), 0);
    assert_eq!(palette_hits.get(), 1);
    assert_eq!(esc_hits.get(), 1);
    assert_eq!(canvas_copy_hits.get(), 0);

    // When an active Input context explicitly binds cmd+c, it runs inside Input.
    let _input_guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "Input", cx))
        .unwrap();
    vcx.simulate_keystrokes("cmd-c");
    assert_eq!(input_copy_hits.get(), 1);
    assert_eq!(canvas_copy_hits.get(), 0);
}

#[gpui::test]
fn window_keyboard_ownership_isolates_windows_and_interrupts_mid_chord(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win1, _) = open_window(cx, registry.clone(), None, false, true);
    let (win2, _) = open_window(cx, registry.clone(), None, false, true);
    let id1 = win1.window_id();
    let id2 = win2.window_id();

    let _g1 = registry
        .update(cx, |reg, cx| reg.activate_context(id1, "canvas", cx))
        .unwrap();
    let _g2 = registry
        .update(cx, |reg, cx| reg.activate_context(id2, "canvas", cx))
        .unwrap();

    let rect_hits = Rc::new(Cell::new(0usize));
    let chord_hits = Rc::new(Cell::new(0usize));
    let r = Rc::clone(&rect_hits);
    let c = Rc::clone(&chord_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Chord, move |_, _, _| {
            c.set(c.get() + 1);
        });
    });

    let mut vcx1 = VisualTestContext::from_window(win1.into(), cx);
    let mut vcx2 = VisualTestContext::from_window(win2.into(), cx);

    // Start chord on win1, acquire ownership on win1 (must interrupt the chord), verify win2 unaffected.
    vcx1.simulate_keystrokes("alt-cmd-k");
    let ownership = registry.update(cx, |reg, cx| reg.acquire_keyboard_ownership(id1, cx));

    vcx1.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 0);

    vcx2.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 1);

    drop(ownership);
    // Chord started before ownership acquisition must not complete after drop.
    vcx1.simulate_keystrokes("cmd-r");
    assert_eq!(chord_hits.get(), 0);

    vcx1.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 2);
}

#[gpui::test]
fn dropping_active_context_guard_stops_routing_immediately(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let hits = Rc::new(Cell::new(0usize));
    let h = Rc::clone(&hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            h.set(h.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.simulate_keystrokes("r");
    assert_eq!(hits.get(), 1);

    // Drop without &mut App or executor pump.
    drop(guard);
    vcx.simulate_keystrokes("r");
    assert_eq!(hits.get(), 1);
}

#[gpui::test]
fn scroll_zone_coalesces_continuous_events_and_consumes_throttled(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, true, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let magnitudes = Rc::new(RefCell::new(Vec::new()));
    let mags = Rc::clone(&magnitudes);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rotate, move |dispatch, _, _| {
            if let ShortcutDispatch::Continuous { magnitude } = dispatch {
                mags.borrow_mut().push(magnitude);
            }
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.update(|window, cx| {
        let s1 = ScrollEvent {
            position: point(px(10.0), px(10.0)),
            delta: ScrollDelta::Lines(point(0.0, 1.5)),
            modifiers: Modifiers::alt(),
            ..Default::default()
        };
        let s2 = ScrollEvent {
            position: point(px(10.0), px(10.0)),
            delta: ScrollDelta::Lines(point(0.0, 2.5)),
            modifiers: Modifiers::alt(),
            ..Default::default()
        };
        let r1 = window.dispatch_event(PlatformInput::Scroll(s1), cx);
        let r2 = window.dispatch_event(PlatformInput::Scroll(s2), cx);
        assert!(r1.default_prevented);
        assert!(r2.default_prevented);
        assert!(magnitudes.borrow().is_empty());
        assert_eq!(window.simulate_next_frame(cx), 1);
    });
    assert_eq!(*magnitudes.borrow(), vec![4.0]);

    // Lower sensitivity to test ContinuousThrottled consumption.
    vcx.update(|_, cx| {
        registry
            .update(cx, |reg, cx| {
                reg.set_shortcuts(
                    &gpui_shortcutkit::action::ActionRef::new("canvas", "rotate"),
                    vec![Shortcut::parse_ascii("opt+scroll-up @0").unwrap()],
                    cx,
                )
            })
            .unwrap();
    });

    vcx.update(|window, cx| {
        let s = ScrollEvent {
            position: point(px(10.0), px(10.0)),
            delta: ScrollDelta::Lines(point(0.0, 1.0)),
            modifiers: Modifiers::alt(),
            ..Default::default()
        };
        let r1 = window.dispatch_event(PlatformInput::Scroll(s.clone()), cx);
        let r2 = window.dispatch_event(PlatformInput::Scroll(s), cx);
        assert!(r1.default_prevented);
        assert!(r2.default_prevented);
        assert_eq!(window.simulate_next_frame(cx), 1);
    });

    assert_eq!(*magnitudes.borrow(), vec![4.0, 1.0]);
}

#[gpui::test]
fn debounced_save_notify_action_and_window_closed_cleanup(cx: &mut TestAppContext) {
    let store = MemoryStore::new();
    let store_handle = store.clone();
    let registry = cx.update(|cx| {
        let mut core = ShortcutRegistry::new(
            vec![ContextSpec::local::<CanvasAction>("canvas").build()],
            Vec::<BTreeSet<String>>::new(),
        )
        .unwrap();
        let _ = core.attach_store(Box::new(store), Vec::new());
        let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
        init_registry(entity.clone(), cx);
        entity
    });

    let save_events = Rc::new(Cell::new(0usize));
    let action_events = Rc::new(Cell::new(0usize));
    let se = Rc::clone(&save_events);
    let ae = Rc::clone(&action_events);
    let _sub = cx.update(|cx| {
        cx.subscribe(&registry, move |_, event, _| match event {
            RegistryEvent::SaveResult(_) => se.set(se.get() + 1),
            RegistryEvent::ActionFired(_) => ae.set(ae.get() + 1),
            _ => {}
        })
    });

    let action_ref = gpui_shortcutkit::action::ActionRef::new("canvas", "palette");
    registry
        .update(cx, |reg, cx| {
            reg.set_shortcuts(
                &action_ref,
                vec![Shortcut::parse_ascii_for("cmd+p", Platform::MacOs).unwrap()],
                cx,
            )
        })
        .unwrap();
    assert_eq!(store_handle.save_count(), 0);

    cx.executor()
        .advance_clock(SAVE_DEBOUNCE_DURATION + Duration::from_millis(10));
    cx.run_until_parked();
    assert_eq!(store_handle.save_count(), 1);
    assert_eq!(save_events.get(), 1);

    cx.update(|cx| GpuiShortcutRegistry::notify_action(&registry, &action_ref, cx));
    cx.run_until_parked();
    assert_eq!(action_events.get(), 1);

    // Window close cleans up host registration and ownership state.
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let window_id = win.window_id();
    let _guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();
    let _ownership = registry.update(cx, |reg, cx| reg.acquire_keyboard_ownership(window_id, cx));
    assert!(registry.read_with(cx, |reg, _| reg.is_host_window(window_id)));
    assert!(registry.read_with(cx, |reg, _| reg.is_window_owned(window_id)));

    win.update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(!registry.read_with(cx, |reg, _| reg.is_host_window(window_id)));
    assert!(!registry.read_with(cx, |reg, _| reg.is_window_owned(window_id)));
}

struct WrappedRoot {
    registry: Entity<GpuiShortcutRegistry>,
    host_focus: FocusHandle,
    sibling_focus: FocusHandle,
    ancestor_key_hits: Rc<Cell<usize>>,
    sibling_action_hits: Rc<Cell<usize>>,
    host_action_hits: Rc<Cell<usize>>,
}

impl WrappedRoot {
    fn new(
        registry: Entity<GpuiShortcutRegistry>,
        ancestor_key_hits: Rc<Cell<usize>>,
        sibling_action_hits: Rc<Cell<usize>>,
        host_action_hits: Rc<Cell<usize>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            registry,
            host_focus: cx.focus_handle(),
            sibling_focus: cx.focus_handle(),
            ancestor_key_hits,
            sibling_action_hits,
            host_action_hits,
        }
    }
}

impl Render for WrappedRoot {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let ancestor_hits = Rc::clone(&self.ancestor_key_hits);
        let sibling_hits = Rc::clone(&self.sibling_action_hits);
        let host_hits = Rc::clone(&self.host_action_hits);

        div()
            .size_full()
            .on_key_down(move |_, _, _| {
                ancestor_hits.set(ancestor_hits.get() + 1);
            })
            .child(ShortcutHost::new(
                self.registry.clone(),
                div().size_full().track_focus(&self.host_focus).on_action(
                    move |_: &CompetingAction, _, _| {
                        host_hits.set(host_hits.get() + 1);
                    },
                ),
            ))
            .child(div().track_focus(&self.sibling_focus).on_action(
                move |_: &CompetingAction, _, _| {
                    sibling_hits.set(sibling_hits.get() + 1);
                },
            ))
    }
}

#[gpui::test]
fn ancestor_key_listener_and_non_consuming_chord_step_propagate(cx: &mut TestAppContext) {
    let registry = cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("cmd-k", CompetingAction, None)]);
        build_registry(cx)
    });

    let ancestor_key_hits = Rc::new(Cell::new(0usize));
    let sibling_action_hits = Rc::new(Cell::new(0usize));
    let host_action_hits = Rc::new(Cell::new(0usize));
    let ah = Rc::clone(&ancestor_key_hits);
    let sh = Rc::clone(&sibling_action_hits);
    let hh = Rc::clone(&host_action_hits);

    let win = cx.add_window(|_, cx| WrappedRoot::new(registry.clone(), ah, sh, hh, cx));
    win.update(cx, |root, window, cx| root.host_focus.focus(window, cx))
        .unwrap();
    cx.run_until_parked();

    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let palette_hits = Rc::new(Cell::new(0usize));
    let rect_hits = Rc::new(Cell::new(0usize));
    let chord_hits = Rc::new(Cell::new(0usize));
    let p = Rc::clone(&palette_hits);
    let r = Rc::clone(&rect_hits);
    let c = Rc::clone(&chord_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, _, _| {
            p.set(p.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Chord, move |_, _, _| {
            c.set(c.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    // Competing GPUI-keymap shortcut must still fire under an ancestor with on_key_down.
    vcx.simulate_keystrokes("cmd-k");
    assert_eq!(palette_hits.get(), 1);
    assert_eq!(host_action_hits.get(), 0);

    // Non-competing shortcut fires and stops propagation before ancestor bubble listener.
    vcx.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 1);
    assert_eq!(ancestor_key_hits.get(), 0);

    // Chord step 1 (consume_event: false) advances and propagates to bubble on_key_down.
    vcx.simulate_keystrokes("alt-cmd-k");
    assert_eq!(ancestor_key_hits.get(), 1);
    vcx.simulate_keystrokes("cmd-r");
    assert_eq!(chord_hits.get(), 1);
}

#[gpui::test]
fn sibling_focus_outside_shortcut_host_is_not_intercepted(cx: &mut TestAppContext) {
    let registry = cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("cmd-k", CompetingAction, None)]);
        build_registry(cx)
    });

    let ancestor_key_hits = Rc::new(Cell::new(0usize));
    let sibling_action_hits = Rc::new(Cell::new(0usize));
    let host_action_hits = Rc::new(Cell::new(0usize));
    let ah = Rc::clone(&ancestor_key_hits);
    let sh = Rc::clone(&sibling_action_hits);
    let hh = Rc::clone(&host_action_hits);

    let win = cx.add_window(|_, cx| WrappedRoot::new(registry.clone(), ah, sh, hh, cx));
    win.update(cx, |root, window, cx| root.sibling_focus.focus(window, cx))
        .unwrap();
    cx.run_until_parked();

    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let palette_hits = Rc::new(Cell::new(0usize));
    let rect_hits = Rc::new(Cell::new(0usize));
    let p = Rc::clone(&palette_hits);
    let r = Rc::clone(&rect_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, _, _| {
            p.set(p.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.simulate_keystrokes("cmd-k");
    vcx.simulate_keystrokes("r");

    assert_eq!(palette_hits.get(), 0);
    assert_eq!(rect_hits.get(), 0);
    assert_eq!(sibling_action_hits.get(), 1);
    assert_eq!(ancestor_key_hits.get(), 1);
}

#[gpui::test]
fn unfocused_action_focusing_host_does_not_drop_next_focused_key(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, false);
    let focus_handle = win.read_with(cx, |root, _| root.focus.clone()).unwrap();
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let palette_hits = Rc::new(Cell::new(0usize));
    let rect_hits = Rc::new(Cell::new(0usize));
    let p = Rc::clone(&palette_hits);
    let r = Rc::clone(&rect_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Palette, move |_, window, cx| {
            p.set(p.get() + 1);
            if let Some(window) = window {
                focus_handle.focus(window, cx);
            }
        });
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.update(|window, cx| {
        let _ = window.dispatch_keystroke(Keystroke::parse("cmd-k").unwrap(), cx);
        let _ = window.dispatch_keystroke(Keystroke::parse("r").unwrap(), cx);
    });

    assert_eq!(palette_hits.get(), 1);
    assert_eq!(rect_hits.get(), 1);
}

#[gpui::test]
fn prefer_character_input_without_text_handler_is_not_dropped(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let rect_hits = Rc::new(Cell::new(0usize));
    let r = Rc::clone(&rect_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.update(|window, cx| {
        let event = KeyDownEvent {
            keystroke: Keystroke::parse("r").unwrap(),
            is_held: false,
            prefer_character_input: true,
        };
        let _ = window.dispatch_event(PlatformInput::KeyDown(event), cx);
    });
    assert_eq!(rect_hits.get(), 1);
}

#[gpui::test]
fn chord_switching_max_timeout_mixed_mouse_chord_and_interrupts(cx: &mut TestAppContext) {
    let registry = cx.update(|cx| {
        cx.bind_keys([
            KeyBinding::new("cmd-t", CompetingAction, None),
            KeyBinding::new("cmd-y", CompetingAction, None),
            KeyBinding::new("cmd-s", CompetingAction, None),
        ]);
        build_registry(cx)
    });

    let (win, keymap_hits) = open_window(cx, registry.clone(), None, false, true);
    let window_id = win.window_id();
    let _guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();

    let chord_hits = Rc::new(Cell::new(0usize));
    let chord2_hits = Rc::new(Cell::new(0usize));
    let mixed_hits = Rc::new(Cell::new(0usize));
    let c1 = Rc::clone(&chord_hits);
    let c2 = Rc::clone(&chord2_hits);
    let mc = Rc::clone(&mixed_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Chord, move |_, _, _| {
            c1.set(c1.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::ChordTwo, move |_, _, _| {
            c2.set(c2.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::MixedChord, move |_, _, _| {
            mc.set(mc.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);

    // Switching from chord 1 step 1 to chord 2 step 1 must still intercept chord 2 step 2.
    vcx.simulate_keystrokes("alt-cmd-k");
    vcx.simulate_keystrokes("cmd-j");
    vcx.simulate_keystrokes("cmd-t");
    assert_eq!(chord2_hits.get(), 1);
    assert_eq!(keymap_hits.get(), 0);

    // Duration::MAX chord timeout must still intercept step 2.
    registry.update(cx, |reg, _| reg.set_chord_timeout(Duration::MAX));
    vcx.simulate_keystrokes("cmd-j");
    vcx.simulate_keystrokes("cmd-t");
    assert_eq!(chord2_hits.get(), 2);

    // Mixed mouse+key chord must intercept step 2 over GPUI Keymap.
    vcx.update(|window, cx| {
        let mouse = MouseDownEvent {
            button: MouseButton::Middle,
            position: point(px(10.0), px(10.0)),
            modifiers: Modifiers::alt(),
            click_count: 1,
            first_mouse: false,
        };
        let _ = window.dispatch_event(PlatformInput::MouseDown(mouse), cx);
    });
    vcx.simulate_keystrokes("cmd-y");
    assert_eq!(mixed_hits.get(), 1);
    assert_eq!(keymap_hits.get(), 0);

    // A GPUI Keymap action mid-chord must interrupt the in-progress chord.
    vcx.simulate_keystrokes("alt-cmd-k");
    vcx.simulate_keystrokes("cmd-s");
    assert_eq!(keymap_hits.get(), 1);
    vcx.simulate_keystrokes("cmd-r");
    assert_eq!(chord_hits.get(), 0);
}

#[gpui::test]
fn input_context_allows_chord_ending_in_cmd_c_and_resets_unrelated_chord(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), Some("Input"), false, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let chord_copy_hits = Rc::new(Cell::new(0usize));
    let chord_hits = Rc::new(Cell::new(0usize));
    let cc = Rc::clone(&chord_copy_hits);
    let ch = Rc::clone(&chord_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::ChordCopy, move |_, _, _| {
            cc.set(cc.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Chord, move |_, _, _| {
            ch.set(ch.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    // Chord finishing with a standard editing shortcut (cmd+v) completes inside focused Input.
    vcx.simulate_keystrokes("alt-cmd-c");
    vcx.simulate_keystrokes("cmd-v");
    assert_eq!(chord_copy_hits.get(), 1);

    // Native cmd+c inside focused Input resets an unrelated in-progress chord.
    vcx.simulate_keystrokes("alt-cmd-k");
    vcx.simulate_keystrokes("cmd-c");
    vcx.simulate_keystrokes("cmd-r");
    assert_eq!(chord_hits.get(), 0);
}

#[derive(Clone)]
struct FailingClearStore {
    inner: MemoryStore,
}

impl ShortcutBindingsStore for FailingClearStore {
    fn load(&self) -> Result<RawState, StoreError> {
        self.inner.load()
    }

    fn save(&self, state: &RawState) -> Result<(), StoreError> {
        self.inner.save(state)
    }

    fn clear(&self) -> Result<(), StoreError> {
        Err(StoreError::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "simulated clear failure",
        )))
    }
}

#[gpui::test]
fn clear_store_failure_preserves_dirty_save_and_quit_flushes(cx: &mut TestAppContext) {
    let backing = MemoryStore::new();
    let store = FailingClearStore {
        inner: backing.clone(),
    };
    let registry = cx.update(|cx| {
        let mut core = ShortcutRegistry::new(
            vec![ContextSpec::local::<CanvasAction>("canvas").build()],
            Vec::<BTreeSet<String>>::new(),
        )
        .unwrap();
        let _ = core.attach_store(Box::new(store), Vec::new());
        let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
        init_registry(entity.clone(), cx);
        entity
    });

    let action_ref = ActionRef::new("canvas", "palette");
    registry
        .update(cx, |reg, cx| {
            reg.set_shortcuts(
                &action_ref,
                vec![Shortcut::parse_ascii_for("cmd+p", Platform::MacOs).unwrap()],
                cx,
            )
        })
        .unwrap();
    let clear_err = registry.update(cx, |reg, cx| reg.clear_store(cx));
    assert!(clear_err.is_err());

    // Debounced save must still run after failed clear_store.
    cx.executor()
        .advance_clock(SAVE_DEBOUNCE_DURATION + Duration::from_millis(10));
    cx.run_until_parked();
    assert_eq!(backing.save_count(), 1);

    // Queue another edit and verify on_app_quit flushes without waiting for debounce.
    registry
        .update(cx, |reg, cx| {
            reg.set_shortcuts(
                &action_ref,
                vec![Shortcut::parse_ascii_for("cmd+l", Platform::MacOs).unwrap()],
                cx,
            )
        })
        .unwrap();
    assert_eq!(backing.save_count(), 1);
    cx.update(|cx| cx.shutdown());
    assert_eq!(backing.save_count(), 2);
}

#[gpui::test]
fn recording_guard_mouse_buttons_deactivate_and_window_close_is_active(cx: &mut TestAppContext) {
    let registry = cx.update(build_registry);
    let (win, _) = open_window(cx, registry.clone(), None, false, true);
    let window_id = win.window_id();
    let guard = registry
        .update(cx, |reg, cx| reg.activate_context(window_id, "canvas", cx))
        .unwrap();

    let middle_hits = Rc::new(Cell::new(0usize));
    let left_hits = Rc::new(Cell::new(0usize));
    let rect_hits = Rc::new(Cell::new(0usize));
    let m = Rc::clone(&middle_hits);
    let l = Rc::clone(&left_hits);
    let r = Rc::clone(&rect_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::MiddleClick, move |_, _, _| {
            m.set(m.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::BareLeft, move |_, _, _| {
            l.set(l.get() + 1);
        });
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    // Middle click fires; bare left click is skipped by ShortcutHost.
    vcx.update(|window, cx| {
        let mid = MouseDownEvent {
            button: MouseButton::Middle,
            position: point(px(10.0), px(10.0)),
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        };
        let left = MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(10.0), px(10.0)),
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        };
        let _ = window.dispatch_event(PlatformInput::MouseDown(mid), cx);
        let _ = window.dispatch_event(PlatformInput::MouseDown(left), cx);
    });
    assert_eq!(middle_hits.get(), 1);
    assert_eq!(left_hits.get(), 0);

    // ShortcutRecordingGuard suppresses routing while active.
    let rec = registry.update(cx, |reg, cx| reg.begin_recording(Some(window_id), cx));
    assert!(rec.is_active());
    vcx.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 0);
    cx.update(|cx| rec.release(cx));
    vcx.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 1);

    // Explicit ActiveContextGuard::deactivate stops routing.
    assert!(guard.is_active());
    cx.update(|cx| guard.deactivate(cx));
    vcx.simulate_keystrokes("r");
    assert_eq!(rect_hits.get(), 1);

    // Window close clears is_active() on still-held ownership and recording guards.
    let ownership = registry.update(cx, |reg, cx| reg.acquire_keyboard_ownership(window_id, cx));
    let win_rec = registry.update(cx, |reg, cx| reg.begin_recording(Some(window_id), cx));
    assert!(ownership.is_active());
    assert!(win_rec.is_active());
    vcx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(!ownership.is_active());
    assert!(!win_rec.is_active());
}

#[gpui::test]
fn competing_keymap_shortcut_preserves_is_held_repeat_suppression(cx: &mut TestAppContext) {
    let registry = cx.update(|cx| {
        cx.bind_keys([KeyBinding::new("r", CompetingAction, None)]);
        build_registry(cx)
    });

    let (win, keymap_hits) = open_window(cx, registry.clone(), None, false, true);
    let _guard = registry
        .update(cx, |reg, cx| {
            reg.activate_context(win.window_id(), "canvas", cx)
        })
        .unwrap();

    let rect_hits = Rc::new(Cell::new(0usize));
    let r = Rc::clone(&rect_hits);
    registry.update(cx, |reg, _| {
        reg.register_action_handler("canvas", CanvasAction::Rect, move |_, _, _| {
            r.set(r.get() + 1);
        });
    });

    let mut vcx = VisualTestContext::from_window(win.into(), cx);
    vcx.update(|window, cx| {
        let _ = window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("r").unwrap(),
                is_held: false,
                prefer_character_input: false,
            }),
            cx,
        );
        let _ = window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("r").unwrap(),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    });
    assert_eq!(rect_hits.get(), 1);
    assert_eq!(keymap_hits.get(), 0);
}

#[gpui::test]
fn failed_save_keeps_dirty_flag_for_subsequent_reload_and_retry(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    struct FlakyStore {
        fail_saves: Arc<AtomicBool>,
        saved_state: Arc<Mutex<RawState>>,
    }

    impl ShortcutBindingsStore for FlakyStore {
        fn load(&self) -> Result<RawState, StoreError> {
            Ok(self.saved_state.lock().unwrap().clone())
        }

        fn save(&self, state: &RawState) -> Result<(), StoreError> {
            if self.fail_saves.load(Ordering::Acquire) {
                return Err(StoreError::Io(std::io::Error::other("disk busy")));
            }
            *self.saved_state.lock().unwrap() = state.clone();
            Ok(())
        }

        fn clear(&self) -> Result<(), StoreError> {
            *self.saved_state.lock().unwrap() = RawState::default();
            Ok(())
        }
    }

    let fail_saves = Arc::new(AtomicBool::new(true));
    let saved_state = Arc::new(Mutex::new(RawState::default()));
    let store = FlakyStore {
        fail_saves: Arc::clone(&fail_saves),
        saved_state: Arc::clone(&saved_state),
    };

    let registry = cx.update(|cx| {
        let mut core = ShortcutRegistry::new(
            vec![ContextSpec::local::<CanvasAction>("canvas").build()],
            vec![],
        )
        .unwrap();
        let _ = core.attach_store(Box::new(store), vec![]);
        let entity = cx.new(|_| GpuiShortcutRegistry::new(core));
        init_registry(entity.clone(), cx);
        entity
    });

    let action_ref = ActionRef::new("canvas", "palette");
    let custom = Shortcut::parse_ascii_for("cmd+p", Platform::MacOs).unwrap();
    registry
        .update(cx, |reg, cx| {
            reg.set_shortcuts(&action_ref, vec![custom.clone()], cx)
        })
        .unwrap();

    // First reload fails to flush pending save, and must keep dirty state intact.
    let first = registry.update(cx, |reg, cx| reg.reload(cx));
    assert!(matches!(
        first,
        gpui_shortcutkit::core::persistence::ShortcutReloadResult::PendingSaveFailed(_)
    ));
    assert_eq!(
        registry.read_with(cx, |reg, _| reg.shortcuts_for(&action_ref)),
        vec![custom.clone()]
    );

    // Second reload while still failing must still refuse to overwrite edits with disk state.
    let second = registry.update(cx, |reg, cx| reg.reload(cx));
    assert!(matches!(
        second,
        gpui_shortcutkit::core::persistence::ShortcutReloadResult::PendingSaveFailed(_)
    ));
    assert_eq!(
        registry.read_with(cx, |reg, _| reg.shortcuts_for(&action_ref)),
        vec![custom.clone()]
    );

    // Once the store recovers, reload flushes the dirty edit and succeeds.
    fail_saves.store(false, Ordering::Release);
    let third = registry.update(cx, |reg, cx| reg.reload(cx));
    assert!(matches!(
        third,
        gpui_shortcutkit::core::persistence::ShortcutReloadResult::Reloaded
    ));
    assert_eq!(
        registry.read_with(cx, |reg, _| reg.shortcuts_for(&action_ref)),
        vec![custom]
    );
}
